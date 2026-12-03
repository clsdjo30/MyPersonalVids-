//! Client OpenID Connect minimal (Keycloak) : découverte, PKCE S256, échange de code,
//! validation des jetons par JWKS (issuer, audience, signature, expiration, nonce).
//!
//! Implémenté directement sur `reqwest` + `jsonwebtoken` pour maîtriser chaque contrôle
//! (SE-03, SE-04) ; aucun mot de passe ne transite par le backend (SE-05).

use crate::config::OidcConfig;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

#[derive(Debug, Clone, Deserialize)]
pub struct Discovery {
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub jwks_uri: String,
    #[serde(default)]
    pub end_session_endpoint: Option<String>,
}

pub struct Oidc {
    pub cfg: OidcConfig,
    http: reqwest::Client,
    discovery: RwLock<Option<(Discovery, Instant)>>,
    jwks: RwLock<Option<(JwkSet, Instant)>>,
}

#[derive(Debug, thiserror::Error)]
pub enum OidcError {
    #[error("fournisseur d'identité injoignable : {0}")]
    Unavailable(String),
    #[error("jeton invalide : {0}")]
    InvalidToken(String),
    #[error("échange de code refusé : {0}")]
    Exchange(String),
}

#[derive(Debug, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub id_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
}

/// Valeur aléatoire URL-safe (state, nonce, vérificateur PKCE, identifiant de session).
pub fn random_token(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    rand::fill(&mut b[..]);
    URL_SAFE_NO_PAD.encode(b)
}

pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

impl Oidc {
    pub fn new(cfg: OidcConfig, http: reqwest::Client) -> Self {
        Self { cfg, http, discovery: RwLock::new(None), jwks: RwLock::new(None) }
    }

    /// URL joignable depuis le backend : l'issuer public est remplacé par l'URL interne.
    fn internal(&self, url: &str) -> String {
        match &self.cfg.internal_url {
            Some(i) if url.starts_with(&self.cfg.issuer) => {
                // issuer = https://auth.exemple/realms/studio ; interne = http://keycloak:8080/realms/studio
                format!("{i}{}", &url[self.cfg.issuer.len()..])
            }
            _ => url.to_owned(),
        }
    }

    pub async fn discovery(&self) -> Result<Discovery, OidcError> {
        if let Some((d, at)) = self.discovery.read().await.as_ref()
            && at.elapsed() < Duration::from_secs(3600)
        {
            return Ok(d.clone());
        }
        let url = self.internal(&format!("{}/.well-known/openid-configuration", self.cfg.issuer));
        let d: Discovery = self
            .http
            .get(&url)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| OidcError::Unavailable(e.without_url().to_string()))?
            .json()
            .await
            .map_err(|e| OidcError::Unavailable(e.to_string()))?;
        *self.discovery.write().await = Some((d.clone(), Instant::now()));
        Ok(d)
    }

    async fn jwks(&self, force: bool) -> Result<JwkSet, OidcError> {
        if let Some((k, at)) = self.jwks.read().await.as_ref() {
            // rafraîchissement forcé (clé inconnue) limité à une fois par minute
            if !force || at.elapsed() < Duration::from_secs(60) {
                return Ok(k.clone());
            }
        }
        let d = self.discovery().await?;
        let set: JwkSet = self
            .http
            .get(self.internal(&d.jwks_uri))
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| OidcError::Unavailable(e.without_url().to_string()))?
            .json()
            .await
            .map_err(|e| OidcError::Unavailable(e.to_string()))?;
        *self.jwks.write().await = Some((set.clone(), Instant::now()));
        Ok(set)
    }

    pub async fn authorize_url(&self, state: &str, nonce: &str, verifier: &str) -> Result<String, OidcError> {
        let d = self.discovery().await?;
        let mut u = url::Url::parse(&d.authorization_endpoint).map_err(|e| OidcError::Unavailable(e.to_string()))?;
        u.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &self.cfg.client_id)
            .append_pair("redirect_uri", &self.cfg.redirect_url)
            .append_pair("scope", "openid profile email")
            .append_pair("state", state)
            .append_pair("nonce", nonce)
            .append_pair("code_challenge", &pkce_challenge(verifier))
            .append_pair("code_challenge_method", "S256");
        Ok(u.to_string())
    }

    pub async fn exchange(&self, code: &str, verifier: &str) -> Result<TokenResponse, OidcError> {
        let d = self.discovery().await?;
        let resp = self
            .http
            .post(self.internal(&d.token_endpoint))
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", &self.cfg.redirect_url),
                ("client_id", &self.cfg.client_id),
                ("client_secret", &self.cfg.client_secret),
                ("code_verifier", verifier),
            ])
            .send()
            .await
            .map_err(|e| OidcError::Unavailable(e.without_url().to_string()))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            return Err(OidcError::Exchange(format!("{status} {}", body.get("error").and_then(Value::as_str).unwrap_or(""))));
        }
        resp.json().await.map_err(|e| OidcError::Exchange(e.to_string()))
    }

    pub async fn end_session_url(&self, id_token: Option<&str>) -> Option<String> {
        let d = self.discovery().await.ok()?;
        let mut u = url::Url::parse(d.end_session_endpoint.as_deref()?).ok()?;
        {
            let mut q = u.query_pairs_mut();
            q.append_pair("client_id", &self.cfg.client_id).append_pair("post_logout_redirect_uri", &self.cfg.post_logout_redirect);
            if let Some(t) = id_token {
                q.append_pair("id_token_hint", t);
            }
        }
        Some(u.to_string())
    }

    /// Vérifie signature (RS/ES/PS), issuer, expiration et, si fourni, l'audience.
    pub async fn verify(&self, token: &str, audience: Option<&str>) -> Result<Value, OidcError> {
        let header = decode_header(token).map_err(|e| OidcError::InvalidToken(e.to_string()))?;
        if !matches!(header.alg, Algorithm::RS256 | Algorithm::RS384 | Algorithm::RS512 | Algorithm::PS256 | Algorithm::ES256 | Algorithm::ES384) {
            return Err(OidcError::InvalidToken("algorithme non autorisé".into()));
        }
        let kid = header.kid.clone().ok_or_else(|| OidcError::InvalidToken("kid absent".into()))?;
        let mut set = self.jwks(false).await?;
        if set.find(&kid).is_none() {
            set = self.jwks(true).await?;
        }
        let jwk = set.find(&kid).ok_or_else(|| OidcError::InvalidToken("clé de signature inconnue".into()))?;
        let key = DecodingKey::from_jwk(jwk).map_err(|e| OidcError::InvalidToken(e.to_string()))?;
        let mut v = Validation::new(header.alg);
        v.set_issuer(&[&self.cfg.issuer]);
        v.leeway = 30;
        v.validate_exp = true;
        v.validate_nbf = true;
        v.set_required_spec_claims(&["exp", "iss", "sub"]);
        match audience {
            Some(a) => v.set_audience(&[a]),
            None => v.validate_aud = false,
        }
        decode::<Value>(token, &key, &v).map(|d| d.claims).map_err(|e| OidcError::InvalidToken(e.to_string()))
    }
}

/// Rôles applicatifs extraits des revendications Keycloak (realm et client).
pub fn roles_from_claims(claims: &Value, client_id: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut take = |v: Option<&Value>| {
        if let Some(a) = v.and_then(Value::as_array) {
            for r in a.iter().filter_map(Value::as_str) {
                if matches!(r, "admin" | "operator" | "viewer") && !out.iter().any(|x| x == r) {
                    out.push(r.to_owned());
                }
            }
        }
    };
    take(claims.pointer("/realm_access/roles"));
    take(claims.get("resource_access").and_then(|r| r.get(client_id)).and_then(|c| c.get("roles")));
    take(claims.get("roles"));
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pkce_rfc7636_vector() {
        assert_eq!(pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn roles_are_filtered() {
        let c = json!({"realm_access": {"roles": ["offline_access", "operator"]}, "resource_access": {"studio": {"roles": ["admin"]}}});
        assert_eq!(roles_from_claims(&c, "studio"), vec!["admin", "operator"]);
        assert!(roles_from_claims(&json!({}), "studio").is_empty());
    }

    #[test]
    fn random_tokens_are_unique_and_long() {
        let a = random_token(32);
        assert!(a.len() >= 43);
        assert_ne!(a, random_token(32));
    }
}
