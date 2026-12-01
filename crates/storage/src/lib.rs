//! Stockage des médias (AR-08, ADR-007).
//!
//! - `local` : système de fichiers (développement, Mac mini) ;
//! - `s3` : tout stockage compatible S3 (semi-production : MinIO, Scaleway, OVH, AWS…).
//!
//! Les clés sont générées par l'application (`owner/<uuid>/...`) : aucune donnée fournie par
//! l'utilisateur n'entre dans un chemin, ce qui exclut la traversée de répertoires.

use bytes::Bytes;
use futures::StreamExt;
use hmac::{Hmac, Mac};
use object_store::{ObjectStore, ObjectStoreExt, PutPayload, path::Path as ObjPath};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("objet introuvable : {0}")]
    NotFound(String),
    #[error("clé de stockage invalide : {0}")]
    InvalidKey(String),
    #[error("configuration de stockage invalide : {0}")]
    Config(String),
    #[error("erreur de stockage : {0}")]
    Backend(#[from] object_store::Error),
    #[error("erreur d'E/S : {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, StorageError>;

#[derive(Debug, Clone)]
pub enum StorageConfig {
    Local { root: std::path::PathBuf },
    S3 { bucket: String, region: String, endpoint: Option<String>, access_key: String, secret_key: String, allow_http: bool },
}

#[derive(Debug, Clone)]
pub struct ObjectInfo {
    pub size: u64,
}

/// Résultat d'une écriture : taille et empreinte SHA-256 (intégrité, déduplication).
#[derive(Debug, Clone)]
pub struct Stored {
    pub key: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone)]
pub struct MediaStore {
    inner: Arc<dyn ObjectStore>,
    s3: Option<Arc<object_store::aws::AmazonS3>>,
    kind: &'static str,
}

impl std::fmt::Debug for MediaStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaStore").field("kind", &self.kind).finish()
    }
}

pub fn validate_key(key: &str) -> Result<ObjPath> {
    if key.is_empty()
        || key.len() > 512
        || key.starts_with('/')
        || key.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..")
        || !key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'))
    {
        return Err(StorageError::InvalidKey(key.to_owned()));
    }
    Ok(ObjPath::from(key))
}

impl MediaStore {
    pub fn new(cfg: &StorageConfig) -> Result<Self> {
        match cfg {
            StorageConfig::Local { root } => {
                std::fs::create_dir_all(root)?;
                let fs = object_store::local::LocalFileSystem::new_with_prefix(root)?.with_automatic_cleanup(true);
                Ok(Self { inner: Arc::new(fs), s3: None, kind: "local" })
            }
            StorageConfig::S3 { bucket, region, endpoint, access_key, secret_key, allow_http } => {
                let mut b = object_store::aws::AmazonS3Builder::new()
                    .with_bucket_name(bucket)
                    .with_region(region)
                    .with_access_key_id(access_key)
                    .with_secret_access_key(secret_key)
                    .with_allow_http(*allow_http);
                if let Some(ep) = endpoint {
                    b = b.with_endpoint(ep).with_virtual_hosted_style_request(false);
                }
                let s3 = Arc::new(b.build()?);
                Ok(Self { inner: s3.clone(), s3: Some(s3), kind: "s3" })
            }
        }
    }

    pub fn kind(&self) -> &'static str {
        self.kind
    }

    pub async fn put_bytes(&self, key: &str, data: Bytes) -> Result<Stored> {
        let path = validate_key(key)?;
        let sha = hex::encode(Sha256::digest(&data));
        let size = data.len() as u64;
        self.inner.put(&path, PutPayload::from_bytes(data)).await?;
        Ok(Stored { key: key.to_owned(), size, sha256: sha })
    }

    /// Téléverse un fichier local par morceaux (multipart) sans le charger en mémoire.
    pub async fn put_file(&self, key: &str, file: &Path) -> Result<Stored> {
        use tokio::io::AsyncReadExt;
        let path = validate_key(key)?;
        let mut f = tokio::fs::File::open(file).await?;
        let mut hasher = Sha256::new();
        let mut size = 0u64;
        let mut upload = self.inner.put_multipart(&path).await?;
        let mut buf = vec![0u8; 8 * 1024 * 1024];
        loop {
            let mut filled = 0;
            while filled < buf.len() {
                let n = f.read(&mut buf[filled..]).await?;
                if n == 0 {
                    break;
                }
                filled += n;
            }
            if filled == 0 {
                break;
            }
            hasher.update(&buf[..filled]);
            size += filled as u64;
            if let Err(e) = upload.put_part(PutPayload::from(Bytes::copy_from_slice(&buf[..filled]))).await {
                let _ = upload.abort().await;
                return Err(e.into());
            }
            if filled < buf.len() {
                break;
            }
        }
        upload.complete().await?;
        Ok(Stored { key: key.to_owned(), size, sha256: hex::encode(hasher.finalize()) })
    }

    pub async fn get_bytes(&self, key: &str) -> Result<Bytes> {
        let path = validate_key(key)?;
        match self.inner.get(&path).await {
            Ok(r) => Ok(r.bytes().await?),
            Err(object_store::Error::NotFound { .. }) => Err(StorageError::NotFound(key.into())),
            Err(e) => Err(e.into()),
        }
    }

    /// Lecture d'une plage d'octets (streaming vidéo avec `Range`).
    pub async fn get_range(&self, key: &str, range: std::ops::Range<u64>) -> Result<Bytes> {
        let path = validate_key(key)?;
        Ok(self.inner.get_range(&path, range).await?)
    }

    /// Flux de lecture (éventuellement partiel) sans charger le fichier en mémoire.
    /// Renvoie la taille totale de l'objet et le flux d'octets de la plage demandée.
    pub async fn open_stream(&self, key: &str, range: Option<std::ops::Range<u64>>) -> Result<(u64, futures::stream::BoxStream<'static, Result<Bytes>>)> {
        let path = validate_key(key)?;
        let opts = object_store::GetOptions { range: range.map(object_store::GetRange::Bounded), ..Default::default() };
        match self.inner.get_opts(&path, opts).await {
            Ok(r) => {
                let size = r.meta.size;
                Ok((size, r.into_stream().map(|c| c.map_err(StorageError::from)).boxed()))
            }
            Err(object_store::Error::NotFound { .. }) => Err(StorageError::NotFound(key.into())),
            Err(e) => Err(e.into()),
        }
    }

    pub async fn download_to(&self, key: &str, dest: &Path) -> Result<u64> {
        let path = validate_key(key)?;
        let r = match self.inner.get(&path).await {
            Ok(r) => r,
            Err(object_store::Error::NotFound { .. }) => return Err(StorageError::NotFound(key.into())),
            Err(e) => return Err(e.into()),
        };
        let mut stream = r.into_stream();
        let mut f = tokio::fs::File::create(dest).await?;
        let mut n = 0u64;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            n += chunk.len() as u64;
            f.write_all(&chunk).await?;
        }
        f.flush().await?;
        Ok(n)
    }

    pub async fn head(&self, key: &str) -> Result<ObjectInfo> {
        let path = validate_key(key)?;
        match self.inner.head(&path).await {
            Ok(m) => Ok(ObjectInfo { size: m.size }),
            Err(object_store::Error::NotFound { .. }) => Err(StorageError::NotFound(key.into())),
            Err(e) => Err(e.into()),
        }
    }

    pub async fn delete(&self, key: &str) -> Result<()> {
        let path = validate_key(key)?;
        match self.inner.delete(&path).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    /// URL pré-signée S3 (GET ou PUT). `None` pour le stockage local : l'appelant utilise
    /// alors une URL de l'API signée par [`UrlSigner`].
    pub async fn presign(&self, key: &str, put: bool, ttl: Duration) -> Result<Option<url::Url>> {
        use object_store::signer::Signer;
        let Some(s3) = &self.s3 else { return Ok(None) };
        let path = validate_key(key)?;
        let method = if put { object_store::signer::Method::PUT } else { object_store::signer::Method::GET };
        Ok(Some(s3.signed_url(method, &path, ttl).await?))
    }

    pub async fn healthcheck(&self) -> Result<()> {
        let key = "health/probe.txt";
        self.put_bytes(key, Bytes::from_static(b"ok")).await?;
        let b = self.get_bytes(key).await?;
        if &b[..] != b"ok" {
            return Err(StorageError::Config("lecture de contrôle incohérente".into()));
        }
        Ok(())
    }
}

/// Signature HMAC d'URLs temporaires servies par l'API (lecture média dans `<video>`,
/// échanges avec les workers quand le stockage est local).
#[derive(Clone)]
pub struct UrlSigner {
    key: Vec<u8>,
}

impl UrlSigner {
    pub fn new(secret: &[u8]) -> Self {
        Self { key: secret.to_vec() }
    }

    fn mac(&self, scope: &str, subject: &str, exp: i64) -> String {
        let mut m = Hmac::<Sha256>::new_from_slice(&self.key).expect("clé HMAC");
        m.update(scope.as_bytes());
        m.update(b"\n");
        m.update(subject.as_bytes());
        m.update(b"\n");
        m.update(exp.to_string().as_bytes());
        hex::encode(m.finalize().into_bytes())
    }

    /// Retourne `(exp, signature)`.
    pub fn sign(&self, scope: &str, subject: &str, ttl: Duration) -> (i64, String) {
        let exp = chrono::Utc::now().timestamp() + ttl.as_secs() as i64;
        (exp, self.mac(scope, subject, exp))
    }

    pub fn verify(&self, scope: &str, subject: &str, exp: i64, sig: &str) -> bool {
        if exp < chrono::Utc::now().timestamp() {
            return false;
        }
        let Ok(sig_bytes) = hex::decode(sig) else { return false };
        let mut m = Hmac::<Sha256>::new_from_slice(&self.key).expect("clé HMAC");
        m.update(scope.as_bytes());
        m.update(b"\n");
        m.update(subject.as_bytes());
        m.update(b"\n");
        m.update(exp.to_string().as_bytes());
        m.verify_slice(&sig_bytes).is_ok()
    }
}

/// Clé de stockage normalisée pour un média.
pub fn asset_key(owner: uuid::Uuid, asset: uuid::Uuid, ext: &str) -> String {
    let ext: String = ext.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect::<String>().to_lowercase();
    let ext = if ext.is_empty() { "bin".to_string() } else { ext };
    format!("media/{owner}/{asset}.{ext}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_validated() {
        assert!(validate_key("media/a/b.mp4").is_ok());
        for bad in ["", "/abs", "a/../b", "a//b", "a/./b", "a b", "a/é", "a\\b"] {
            assert!(validate_key(bad).is_err(), "{bad}");
        }
        let k = asset_key(uuid::Uuid::nil(), uuid::Uuid::nil(), "M P4/..");
        assert!(validate_key(&k).is_ok());
        assert!(k.ends_with(".mp4"));
    }

    #[tokio::test]
    async fn local_round_trip_and_file_upload() {
        let dir = tempfile::tempdir().unwrap();
        let store = MediaStore::new(&StorageConfig::Local { root: dir.path().to_path_buf() }).unwrap();
        let s = store.put_bytes("media/x/a.txt", Bytes::from_static(b"hello")).await.unwrap();
        assert_eq!(s.size, 5);
        assert_eq!(s.sha256, "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824");
        assert_eq!(&store.get_bytes("media/x/a.txt").await.unwrap()[..], b"hello");
        assert_eq!(&store.get_range("media/x/a.txt", 1..3).await.unwrap()[..], b"el");
        assert_eq!(store.head("media/x/a.txt").await.unwrap().size, 5);

        let src = dir.path().join("src.bin");
        let big = vec![7u8; 9 * 1024 * 1024 + 3];
        std::fs::write(&src, &big).unwrap();
        let s = store.put_file("media/x/big.bin", &src).await.unwrap();
        assert_eq!(s.size, big.len() as u64);
        let dest = dir.path().join("dest.bin");
        assert_eq!(store.download_to("media/x/big.bin", &dest).await.unwrap(), big.len() as u64);
        assert_eq!(std::fs::read(&dest).unwrap(), big);

        store.delete("media/x/a.txt").await.unwrap();
        assert!(matches!(store.get_bytes("media/x/a.txt").await, Err(StorageError::NotFound(_))));
        store.delete("media/x/a.txt").await.unwrap();
        assert!(store.presign("media/x/big.bin", false, Duration::from_secs(60)).await.unwrap().is_none());
        store.healthcheck().await.unwrap();
    }

    #[test]
    fn signer() {
        let s = UrlSigner::new(b"secret-de-test-suffisamment-long");
        let (exp, sig) = s.sign("media", "media/a.mp4", Duration::from_secs(60));
        assert!(s.verify("media", "media/a.mp4", exp, &sig));
        assert!(!s.verify("media", "media/b.mp4", exp, &sig));
        assert!(!s.verify("upload", "media/a.mp4", exp, &sig));
        assert!(!s.verify("media", "media/a.mp4", exp + 1, &sig));
        assert!(!s.verify("media", "media/a.mp4", chrono::Utc::now().timestamp() - 1, &s.mac("media", "media/a.mp4", chrono::Utc::now().timestamp() - 1)));
        assert!(!s.verify("media", "media/a.mp4", exp, "zz"));
    }
}
