//! Outils HTTP communs : client avec délais, normalisation des erreurs, protection SSRF et
//! téléchargement borné des résultats.

use crate::error::{ErrorKind, ProviderError};
use bytes::Bytes;
use futures::StreamExt;
use std::net::IpAddr;
use std::time::Duration;
use url::Url;

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);
/// Taille maximale d'un résultat téléchargé (vidéo 60 s haute qualité incluse).
pub const MAX_DOWNLOAD_BYTES: u64 = 1024 * 1024 * 1024;

pub fn client(timeout: Duration) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(15))
        .user_agent(concat!("studio-ia/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::limited(3))
        .build()
        .expect("client HTTP")
}

fn retry_after(resp: &reqwest::Response) -> Option<Duration> {
    resp.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok()).map(Duration::from_secs)
}

/// Envoie la requête et convertit tout statut non 2xx en erreur normalisée.
pub async fn send(rb: reqwest::RequestBuilder) -> Result<reqwest::Response, ProviderError> {
    let resp = rb.send().await?;
    if resp.status().is_success() {
        return Ok(resp);
    }
    let status = resp.status().as_u16();
    let ra = retry_after(&resp);
    let body = resp.text().await.unwrap_or_default();
    Err(ProviderError::from_status(status, &redact(&body), ra))
}

pub async fn send_json(rb: reqwest::RequestBuilder) -> Result<serde_json::Value, ProviderError> {
    let resp = send(rb).await?;
    resp.json::<serde_json::Value>().await.map_err(|e| ProviderError::bad_response(format!("JSON invalide : {e}")))
}

/// Masque d'éventuels secrets renvoyés dans un message d'erreur (SE-07 : pas de secrets dans
/// les journaux).
pub fn redact(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for token in s.split_inclusive(|c: char| c.is_whitespace() || c == '"' || c == '\'') {
        let core = token.trim_end_matches(|c: char| c.is_whitespace() || c == '"' || c == '\'');
        let looks_secret = core.len() >= 24
            && (core.starts_with("sk-")
                || core.starts_with("rpa_")
                || core.starts_with("r8_")
                || core.starts_with("Bearer")
                || core.chars().filter(|c| c.is_ascii_alphanumeric()).count() >= 32 && !core.contains('/'));
        if looks_secret {
            out.push_str("[masqué]");
            out.push_str(&token[core.len()..]);
        } else {
            out.push_str(token);
        }
    }
    out
}

/// Politique de validation des URLs renvoyées par les fournisseurs (anti-SSRF, SE-09).
#[derive(Debug, Clone, Default)]
pub struct UrlPolicy {
    /// Hôtes autorisés même s'ils résolvent vers une adresse privée (serveur simulé local,
    /// MinIO interne…). Vide en production sauf besoin explicite.
    pub allow_hosts: Vec<String>,
    /// Autoriser `http://` (développement uniquement).
    pub allow_http: bool,
}

fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_private() || v4.is_loopback() || v4.is_link_local() || v4.is_unspecified() || v4.is_broadcast() || v4.is_documentation()
                // 100.64.0.0/10 (CGNAT) et 169.254.169.254 (métadonnées cloud) inclus
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0xC0) == 64)
                || v4.octets()[0] == 0
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
                || v6.to_ipv4_mapped().is_some_and(|v4| is_private(IpAddr::V4(v4)))
        }
    }
}

impl UrlPolicy {
    pub async fn check(&self, raw: &str) -> Result<Url, ProviderError> {
        let url = Url::parse(raw).map_err(|e| ProviderError::bad_response(format!("URL invalide : {e}")))?;
        let host = url.host_str().ok_or_else(|| ProviderError::bad_response("URL sans hôte"))?.to_lowercase();
        let allowed_host = self.allow_hosts.iter().any(|h| h.eq_ignore_ascii_case(&host));
        match url.scheme() {
            "https" => {}
            "http" if self.allow_http || allowed_host => {}
            s => return Err(ProviderError::new(ErrorKind::BadResponse, format!("schéma refusé : {s}"))),
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(ProviderError::bad_response("identifiants dans l'URL refusés"));
        }
        if allowed_host {
            return Ok(url);
        }
        let port = url.port_or_known_default().unwrap_or(443);
        let addrs =
            tokio::net::lookup_host((host.as_str(), port)).await.map_err(|e| ProviderError::new(ErrorKind::Unavailable, format!("résolution DNS impossible pour {host} : {e}")))?;
        let mut any = false;
        for a in addrs {
            any = true;
            if is_private(a.ip()) {
                return Err(ProviderError::new(ErrorKind::BadResponse, format!("adresse interne refusée pour {host}")));
            }
        }
        if !any {
            return Err(ProviderError::new(ErrorKind::Unavailable, format!("aucune adresse pour {host}")));
        }
        Ok(url)
    }
}

/// Télécharge une URL validée vers un fichier, en refusant tout dépassement de taille.
pub async fn download_to_file(client: &reqwest::Client, policy: &UrlPolicy, raw: &str, auth: Option<&str>, dest: &std::path::Path, max: u64) -> Result<u64, ProviderError> {
    use tokio::io::AsyncWriteExt;
    let url = policy.check(raw).await?;
    let mut rb = client.get(url);
    if let Some(a) = auth {
        rb = rb.header(reqwest::header::AUTHORIZATION, a);
    }
    let resp = send(rb).await?;
    if let Some(len) = resp.content_length()
        && len > max
    {
        return Err(ProviderError::bad_response(format!("résultat trop volumineux ({len} octets)")));
    }
    let mut stream = resp.bytes_stream();
    let mut f = tokio::fs::File::create(dest).await.map_err(|e| ProviderError::internal(e.to_string()))?;
    let mut total = 0u64;
    while let Some(chunk) = stream.next().await {
        let chunk: Bytes = chunk?;
        total += chunk.len() as u64;
        if total > max {
            return Err(ProviderError::bad_response("résultat trop volumineux"));
        }
        f.write_all(&chunk).await.map_err(|e| ProviderError::internal(e.to_string()))?;
    }
    f.flush().await.map_err(|e| ProviderError::internal(e.to_string()))?;
    Ok(total)
}

/// Lit une clé secrète dans l'environnement (jamais stockée en base, ADR-003/AR-12).
pub fn secret_from_env(var: &str) -> Option<String> {
    std::env::var(var).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn ssrf_rules() {
        let p = UrlPolicy::default();
        assert!(p.check("http://example.com/a").await.is_err(), "http refusé");
        assert!(p.check("https://127.0.0.1/a").await.is_err());
        assert!(p.check("https://169.254.169.254/latest/meta-data").await.is_err());
        assert!(p.check("https://10.0.0.2/x").await.is_err());
        assert!(p.check("https://[::1]/x").await.is_err());
        assert!(p.check("https://user:pw@example.com/").await.is_err());
        assert!(p.check("file:///etc/passwd").await.is_err());
        let dev = UrlPolicy { allow_hosts: vec!["127.0.0.1".into()], allow_http: false };
        assert!(dev.check("http://127.0.0.1:9000/x").await.is_ok());
    }

    #[test]
    fn private_ranges() {
        for ip in ["10.1.2.3", "172.16.0.1", "192.168.1.1", "127.0.0.1", "100.64.1.1", "0.0.0.0", "169.254.169.254"] {
            assert!(is_private(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "1.1.1.1", "2606:4700::1111"] {
            assert!(!is_private(ip.parse().unwrap()), "{ip}");
        }
        assert!(is_private("::ffff:10.0.0.1".parse().unwrap()));
        assert!(is_private("fd00::1".parse().unwrap()));
    }

    #[test]
    fn redaction() {
        let r = redact("invalid key sk-abcdefghijklmnopqrstuvwxyz123456 provided");
        assert!(!r.contains("sk-abc"));
        assert!(r.contains("[masqué]"));
        assert_eq!(redact("simple message"), "simple message");
    }
}
