use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Erreurs normalisées (API-04). Le moteur de jobs décide des relances à partir de `kind`
/// uniquement, jamais à partir d'un message propre à un fournisseur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Timeout,
    RateLimited,
    Unavailable,
    InvalidRequest,
    Auth,
    QuotaExceeded,
    ContentRejected,
    NotSupported,
    NotConfigured,
    BadResponse,
    Internal,
}

#[derive(Debug, Clone, thiserror::Error, Serialize, Deserialize)]
#[error("{kind:?} : {message}")]
pub struct ProviderError {
    pub kind: ErrorKind,
    pub message: String,
    #[serde(default)]
    pub retry_after_ms: Option<u64>,
    #[serde(default)]
    pub http_status: Option<u16>,
    /// La requête a pu être facturée malgré l'échec (ex. timeout après exécution).
    #[serde(default)]
    pub possibly_billed: bool,
}

impl ProviderError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into(), retry_after_ms: None, http_status: None, possibly_billed: false }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::InvalidRequest, message)
    }

    pub fn not_configured(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotConfigured, message)
    }

    pub fn bad_response(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::BadResponse, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Internal, message)
    }

    /// Erreur transitoire pouvant être relancée (avec backoff).
    pub fn is_retryable(&self) -> bool {
        matches!(self.kind, ErrorKind::Timeout | ErrorKind::RateLimited | ErrorKind::Unavailable)
    }

    /// Erreur qui doit faire basculer vers un autre fournisseur (repli) plutôt que relancer.
    pub fn should_fallback(&self) -> bool {
        matches!(self.kind, ErrorKind::Unavailable | ErrorKind::QuotaExceeded | ErrorKind::NotConfigured | ErrorKind::Auth | ErrorKind::NotSupported)
    }

    /// Compte pour le disjoncteur (panne du fournisseur, pas erreur de la requête).
    pub fn counts_for_circuit(&self) -> bool {
        matches!(self.kind, ErrorKind::Timeout | ErrorKind::Unavailable | ErrorKind::BadResponse)
    }

    pub fn from_status(status: u16, body: &str, retry_after: Option<Duration>) -> Self {
        let snippet: String = body.chars().take(500).collect();
        let kind = match status {
            400 | 404 | 409 | 413 | 415 | 422 => ErrorKind::InvalidRequest,
            401 | 403 => ErrorKind::Auth,
            402 => ErrorKind::QuotaExceeded,
            408 | 504 => ErrorKind::Timeout,
            429 => ErrorKind::RateLimited,
            451 => ErrorKind::ContentRejected,
            500..=599 => ErrorKind::Unavailable,
            _ => ErrorKind::BadResponse,
        };
        let mut e = Self::new(kind, format!("HTTP {status} : {snippet}"));
        e.http_status = Some(status);
        e.retry_after_ms = retry_after.map(|d| d.as_millis() as u64);
        e.possibly_billed = matches!(kind, ErrorKind::Timeout);
        e
    }
}

impl From<reqwest::Error> for ProviderError {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            let mut err = Self::new(ErrorKind::Timeout, format!("délai dépassé : {e}"));
            err.possibly_billed = true;
            err
        } else if e.is_connect() {
            Self::new(ErrorKind::Unavailable, format!("connexion impossible : {e}"))
        } else if e.is_decode() {
            Self::new(ErrorKind::BadResponse, format!("réponse illisible : {e}"))
        } else {
            Self::new(ErrorKind::Unavailable, format!("erreur réseau : {e}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_mapping() {
        assert_eq!(ProviderError::from_status(429, "", None).kind, ErrorKind::RateLimited);
        assert!(ProviderError::from_status(429, "", None).is_retryable());
        assert!(ProviderError::from_status(503, "", None).is_retryable());
        assert!(ProviderError::from_status(503, "", None).should_fallback());
        assert!(!ProviderError::from_status(400, "", None).is_retryable());
        assert_eq!(ProviderError::from_status(401, "", None).kind, ErrorKind::Auth);
        assert!(ProviderError::from_status(504, "", None).possibly_billed);
        let e = ProviderError::from_status(429, &"x".repeat(2000), Some(Duration::from_secs(3)));
        assert_eq!(e.retry_after_ms, Some(3000));
        assert!(e.message.len() < 600);
    }
}
