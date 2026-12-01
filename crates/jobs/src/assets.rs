//! Bibliothèque de médias : ingestion (contrôle MIME réel, taille, durée), métadonnées,
//! accès temporaires et rétention (AR-08, SE-08, DP-03).

use crate::{Ctx, Result, ServiceError};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::FromRow;
use std::path::{Path, PathBuf};
use std::time::Duration;
use uuid::Uuid;

pub const MAX_UPLOAD_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const MAX_MEDIA_DURATION_MS: u64 = 15 * 60 * 1000;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct AssetRow {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub project_id: Option<Uuid>,
    pub kind: String,
    pub name: String,
    #[serde(skip)]
    pub storage_key: String,
    pub mime: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub duration_ms: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub source: String,
    pub maturity: String,
    pub job_id: Option<Uuid>,
    pub retention: String,
    pub expires_at: Option<DateTime<Utc>>,
    pub tags: Vec<String>,
    pub metadata: Value,
    pub created_at: DateTime<Utc>,
}

const COLS: &str = "id, owner_id, project_id, kind, name, storage_key, mime, size_bytes, sha256, duration_ms, width, height, source, maturity, job_id, retention, expires_at, tags, metadata, created_at";

pub async fn get_owned(db: &sqlx::PgPool, id: Uuid, owner: Uuid) -> Result<AssetRow> {
    sqlx::query_as::<_, AssetRow>(sqlx::AssertSqlSafe(format!("SELECT {COLS} FROM assets WHERE id = $1 AND owner_id = $2 AND deleted_at IS NULL")))
        .bind(id)
        .bind(owner)
        .fetch_optional(db)
        .await?
        .ok_or(ServiceError::NotFound("média"))
}

pub async fn list(db: &sqlx::PgPool, owner: Uuid, project: Option<Uuid>, kind: Option<&str>, q: Option<&str>, limit: i64, offset: i64) -> Result<Vec<AssetRow>> {
    Ok(sqlx::query_as::<_, AssetRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM assets WHERE owner_id = $1 AND deleted_at IS NULL AND ($2::uuid IS NULL OR project_id = $2) AND ($3::text IS NULL OR kind = $3)
           AND ($4::text IS NULL OR name ILIKE '%' || $4 || '%' OR $4 = ANY(tags)) ORDER BY created_at DESC LIMIT $5 OFFSET $6"
    )))
    .bind(owner)
    .bind(project)
    .bind(kind)
    .bind(q)
    .bind(limit.clamp(1, 200))
    .bind(offset.max(0))
    .fetch_all(db)
    .await?)
}

/// Type réel déterminé par les octets (jamais par l'extension ou l'en-tête client).
pub fn sniff(path: &Path) -> Result<(String, &'static str, &'static str)> {
    let kind = infer::get_from_path(path).map_err(|e| ServiceError::Internal(e.to_string()))?;
    let text_like = || -> Option<(String, &'static str, &'static str)> {
        let head = std::fs::read(path).ok()?;
        let s = String::from_utf8_lossy(&head[..head.len().min(4096)]);
        if s.contains("-->") && !s.trim_end_matches('\u{FFFD}').contains('\u{FFFD}') {
            Some(("application/x-subrip".into(), "subtitle", "srt"))
        } else {
            None
        }
    };
    let Some(k) = kind else {
        return text_like().ok_or_else(|| ServiceError::Invalid("type de fichier non reconnu".into()));
    };
    let mime = k.mime_type().to_owned();
    let (cat, ext) = match mime.as_str() {
        "image/png" => ("image", "png"),
        "image/jpeg" => ("image", "jpg"),
        "image/webp" => ("image", "webp"),
        "video/mp4" => ("video", "mp4"),
        "video/quicktime" => ("video", "mov"),
        "video/webm" => ("video", "webm"),
        "audio/mpeg" => ("audio", "mp3"),
        "audio/x-wav" | "audio/wav" => ("audio", "wav"),
        "audio/m4a" | "audio/x-m4a" | "audio/aac" => ("audio", "m4a"),
        "audio/ogg" => ("audio", "ogg"),
        "application/pdf" => ("document", "pdf"),
        other => return Err(ServiceError::Invalid(format!("type de fichier refusé : {other}"))),
    };
    Ok((mime.replace("audio/x-wav", "audio/wav"), cat, ext))
}

#[derive(Debug, Clone, Default)]
pub struct Probe {
    pub duration_ms: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub has_audio: bool,
}

pub async fn probe_media(path: &Path, cat: &str) -> Probe {
    if !matches!(cat, "video" | "audio" | "image") {
        return Probe::default();
    }
    match studio_render::probe(path).await {
        Ok(r) => Probe {
            duration_ms: (cat != "image" && r.duration_ms > 0).then_some(r.duration_ms as i32),
            width: r.width.map(|v| v as i32),
            height: r.height.map(|v| v as i32),
            has_audio: r.audio_codec.is_some(),
        },
        Err(e) => {
            tracing::warn!(error = %e, "ffprobe indisponible ou média illisible");
            Probe::default()
        }
    }
}

#[derive(Debug, Clone)]
pub struct NewAsset<'a> {
    pub owner: Uuid,
    pub project: Option<Uuid>,
    pub name: &'a str,
    pub source: &'a str,
    pub simulated: bool,
    pub job: Option<Uuid>,
    pub retention: &'a str,
    pub metadata: Value,
    pub tags: Vec<String>,
}

fn expiry(retention: &str) -> Option<DateTime<Utc>> {
    match retention {
        "draft" => Some(Utc::now() + chrono::Duration::days(30)),
        "intermediate" => Some(Utc::now() + chrono::Duration::days(7)),
        _ => None,
    }
}

/// Ingestion d'un fichier local : contrôle, sondage, téléversement, enregistrement.
pub async fn ingest_file(ctx: &Ctx, path: &Path, a: &NewAsset<'_>) -> Result<AssetRow> {
    let meta = tokio::fs::metadata(path).await?;
    if meta.len() == 0 {
        return Err(ServiceError::Invalid("fichier vide".into()));
    }
    if meta.len() > MAX_UPLOAD_BYTES {
        return Err(ServiceError::Invalid("fichier trop volumineux (2 Go max)".into()));
    }
    let (mime, cat, ext) = sniff(path)?;
    let probe = probe_media(path, cat).await;
    if probe.duration_ms.is_some_and(|d| d as u64 > MAX_MEDIA_DURATION_MS) {
        return Err(ServiceError::Invalid("média trop long (15 min max)".into()));
    }
    let id = Uuid::new_v4();
    let key = studio_storage::asset_key(a.owner, id, ext);
    let stored = ctx.store.put_file(&key, path).await?;
    let mut metadata = a.metadata.clone();
    if let Value::Object(m) = &mut metadata {
        m.insert("has_audio".into(), json!(probe.has_audio));
    }
    let row = sqlx::query_as::<_, AssetRow>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO assets (id, owner_id, project_id, kind, name, storage_key, mime, size_bytes, sha256, duration_ms, width, height, source, maturity, job_id, retention, expires_at, tags, metadata)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19) RETURNING {COLS}"
    )))
    .bind(id)
    .bind(a.owner)
    .bind(a.project)
    .bind(cat)
    .bind(sanitize_name(a.name, ext))
    .bind(&key)
    .bind(&mime)
    .bind(stored.size as i64)
    .bind(&stored.sha256)
    .bind(probe.duration_ms)
    .bind(probe.width)
    .bind(probe.height)
    .bind(a.source)
    .bind(if a.simulated { "simulated" } else { "real" })
    .bind(a.job)
    .bind(a.retention)
    .bind(expiry(a.retention))
    .bind(&a.tags)
    .bind(&metadata)
    .fetch_one(&ctx.db)
    .await;
    match row {
        Ok(r) => Ok(r),
        Err(e) => {
            let _ = ctx.store.delete(&key).await;
            Err(e.into())
        }
    }
}

pub async fn ingest_bytes(ctx: &Ctx, bytes: &[u8], a: &NewAsset<'_>) -> Result<AssetRow> {
    let dir = tempfile::tempdir_in(ensure_work_dir(ctx)?)?;
    let p = dir.path().join("upload.bin");
    tokio::fs::write(&p, bytes).await?;
    ingest_file(ctx, &p, a).await
}

/// Texte (sous-titres SRT) : non détectable par signature binaire.
pub async fn ingest_text(ctx: &Ctx, text: &str, ext: &str, mime: &str, kind: &str, a: &NewAsset<'_>) -> Result<AssetRow> {
    let id = Uuid::new_v4();
    let key = studio_storage::asset_key(a.owner, id, ext);
    let stored = ctx.store.put_bytes(&key, bytes::Bytes::from(text.to_owned())).await?;
    Ok(sqlx::query_as::<_, AssetRow>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO assets (id, owner_id, project_id, kind, name, storage_key, mime, size_bytes, sha256, source, maturity, job_id, retention, expires_at, tags, metadata)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16) RETURNING {COLS}"
    )))
    .bind(id)
    .bind(a.owner)
    .bind(a.project)
    .bind(kind)
    .bind(sanitize_name(a.name, ext))
    .bind(&key)
    .bind(mime)
    .bind(stored.size as i64)
    .bind(&stored.sha256)
    .bind(a.source)
    .bind(if a.simulated { "simulated" } else { "real" })
    .bind(a.job)
    .bind(a.retention)
    .bind(expiry(a.retention))
    .bind(&a.tags)
    .bind(&a.metadata)
    .fetch_one(&ctx.db)
    .await?)
}

fn sanitize_name(name: &str, ext: &str) -> String {
    let base: String = name.chars().filter(|c| !c.is_control() && !matches!(c, '/' | '\\')).take(120).collect();
    let base = base.trim();
    if base.is_empty() { format!("média.{ext}") } else { base.to_owned() }
}

pub fn ensure_work_dir(ctx: &Ctx) -> Result<PathBuf> {
    std::fs::create_dir_all(&ctx.cfg.work_dir)?;
    Ok(ctx.cfg.work_dir.clone())
}

/// Copie locale d'un média (rendu, traitements locaux).
pub async fn fetch_local(ctx: &Ctx, asset: &AssetRow, dir: &Path) -> Result<PathBuf> {
    let ext = asset.storage_key.rsplit('.').next().unwrap_or("bin");
    let p = dir.join(format!("{}.{ext}", asset.id));
    if !p.exists() {
        ctx.store.download_to(&asset.storage_key, &p).await?;
    }
    Ok(p)
}

/// URL accessible par un fournisseur distant : S3 pré-signée, ou lien signé de l'API si
/// `PUBLIC_BASE_URL` est défini. `None` si aucun accès public n'est possible.
pub async fn public_url(ctx: &Ctx, key: &str, ttl: Duration) -> Result<Option<String>> {
    if let Some(u) = ctx.store.presign(key, false, ttl).await? {
        return Ok(Some(u.to_string()));
    }
    Ok(ctx.cfg.public_base_url.as_ref().map(|base| {
        let (exp, sig) = ctx.signer.sign("public-get", key, ttl);
        format!("{}/api/v1/public/media/{key}?exp={exp}&sig={sig}", base.trim_end_matches('/'))
    }))
}

/// URL d'écriture pour un worker distant (RunPod).
pub async fn upload_url(ctx: &Ctx, key: &str, ttl: Duration) -> Result<Option<String>> {
    if let Some(u) = ctx.store.presign(key, true, ttl).await? {
        return Ok(Some(u.to_string()));
    }
    Ok(ctx.cfg.public_base_url.as_ref().map(|base| {
        let (exp, sig) = ctx.signer.sign("public-put", key, ttl);
        format!("{}/api/v1/public/upload/{key}?exp={exp}&sig={sig}", base.trim_end_matches('/'))
    }))
}

/// Suppression logique puis physique (droit à l'effacement, SE-12).
pub async fn delete(ctx: &Ctx, asset: &AssetRow) -> Result<()> {
    sqlx::query("UPDATE assets SET deleted_at = now() WHERE id = $1").bind(asset.id).execute(&ctx.db).await?;
    ctx.store.delete(&asset.storage_key).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffing_rejects_disguised_files() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("evil.png");
        std::fs::write(&p, b"#!/bin/sh\necho pwned").unwrap();
        assert!(sniff(&p).is_err());
        let png = d.path().join("ok.bin");
        std::fs::write(&png, [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0]).unwrap();
        assert_eq!(sniff(&png).unwrap().1, "image");
        let srt = d.path().join("s.txt");
        std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nSalut\n").unwrap();
        assert_eq!(sniff(&srt).unwrap().1, "subtitle");
    }

    #[test]
    fn names() {
        assert_eq!(sanitize_name("../../etc/passwd", "png"), "....etcpasswd");
        assert_eq!(sanitize_name("  ", "mp4"), "média.mp4");
    }
}
