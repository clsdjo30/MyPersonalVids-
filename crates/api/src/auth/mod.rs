//! Authentification et autorisation (ADR-003, SE-03…SE-06).
//!
//! * Navigateur : session serveur (cookie HttpOnly/Secure/SameSite=Lax, identifiant haché
//!   en base), jeton CSRF exigé dans l'en-tête `X-CSRF-Token` pour toute requête d'écriture,
//!   et contrôle de l'en-tête `Origin`.
//! * API externe (F13, F14) : `Authorization: Bearer <jeton Keycloak>` validé par JWKS.

pub mod oidc;
pub mod routes;

use crate::error::ApiError;
use crate::state::AppState;
use axum::extract::{FromRequestParts, OptionalFromRequestParts};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, header};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Via {
    Session,
    Bearer,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthUser {
    /// Utilisateur authentifié.
    pub user_id: Uuid,
    /// Propriétaire des données (lui-même, ou l'utilisateur pour lequel agit un compte de service).
    pub owner: Uuid,
    pub roles: Vec<String>,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub via: Via,
    #[serde(skip)]
    pub csrf: Option<String>,
    #[serde(skip)]
    pub ip: Option<String>,
}

impl AuthUser {
    pub fn has(&self, role: &str) -> bool {
        self.roles.iter().any(|r| r == role)
    }
    pub fn is_admin(&self) -> bool {
        self.has("admin")
    }
    pub fn can_write(&self) -> bool {
        self.is_admin() || self.has("operator")
    }
    pub fn require_admin(&self) -> Result<(), ApiError> {
        if self.is_admin() { Ok(()) } else { Err(ApiError::forbidden("rôle administrateur requis")) }
    }
    pub fn require_write(&self) -> Result<(), ApiError> {
        if self.can_write() { Ok(()) } else { Err(ApiError::forbidden("rôle opérateur ou administrateur requis")) }
    }
}

pub fn hash_session_id(id: &str) -> Vec<u8> {
    Sha256::digest(id.as_bytes()).to_vec()
}

pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|s| s.split(';')).find_map(|kv| {
        let (k, v) = kv.trim().split_once('=')?;
        (k == name).then(|| v.to_owned())
    })
}

pub fn client_ip(parts_headers: &HeaderMap, peer: Option<std::net::SocketAddr>, trust_proxy: bool) -> Option<String> {
    if trust_proxy
        && let Some(xff) = parts_headers.get("x-forwarded-for").and_then(|v| v.to_str().ok())
        && let Some(first) = xff.split(',').next().map(str::trim).filter(|s| !s.is_empty())
    {
        return Some(first.to_owned());
    }
    peer.map(|p| p.ip().to_string())
}

fn ct_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Journal d'audit des événements de sécurité et des opérations sensibles (SE-06).
pub async fn audit(db: &sqlx::PgPool, user: Option<Uuid>, action: &str, target: Option<(&str, String)>, outcome: &str, ip: Option<&str>, details: Value) {
    let (tt, tid) = target.map(|(t, i)| (Some(t.to_owned()), Some(i))).unwrap_or((None, None));
    let r = sqlx::query("INSERT INTO audit_events (user_id, action, target_type, target_id, outcome, ip, details) VALUES ($1,$2,$3,$4,$5,$6,$7)")
        .bind(user)
        .bind(action)
        .bind(tt)
        .bind(tid)
        .bind(outcome)
        .bind(ip)
        .bind(details)
        .execute(db)
        .await;
    if let Err(e) = r {
        tracing::error!(error = %e, action, "audit non enregistré");
    }
}

/// Crée ou met à jour l'utilisateur local correspondant à un sujet OIDC.
pub async fn upsert_user(db: &sqlx::PgPool, sub: &str, email: Option<&str>, name: Option<&str>, roles: &[String], is_service: bool) -> Result<Uuid, ApiError> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (oidc_sub, email, display_name, roles, is_service, last_seen_at) VALUES ($1,$2,$3,$4,$5, now())
         ON CONFLICT (oidc_sub) DO UPDATE SET email = COALESCE(EXCLUDED.email, users.email), display_name = COALESCE(EXCLUDED.display_name, users.display_name),
             roles = EXCLUDED.roles, last_seen_at = now()
         RETURNING id",
    )
    .bind(sub)
    .bind(email)
    .bind(name)
    .bind(roles)
    .bind(is_service)
    .fetch_one(db)
    .await?;
    Ok(id)
}

/// Propriétaire des données d'un compte de service : `acts_for`, sinon le premier
/// administrateur humain (instance personnelle, ADR-010).
async fn service_owner(db: &sqlx::PgPool, user: Uuid) -> Result<Uuid, ApiError> {
    let r: Option<(Option<Uuid>,)> = sqlx::query_as("SELECT acts_for FROM users WHERE id = $1").bind(user).fetch_optional(db).await?;
    if let Some((Some(o),)) = r {
        return Ok(o);
    }
    let admin: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM users WHERE NOT is_service AND 'admin' = ANY(roles) ORDER BY created_at LIMIT 1").fetch_optional(db).await?;
    admin.map(|a| a.0).ok_or_else(|| ApiError::forbidden("aucun administrateur humain : connectez-vous une première fois à l'interface"))
}

async fn from_bearer(st: &AppState, token: &str, ip: Option<String>) -> Result<AuthUser, ApiError> {
    let oidc = st.oidc.as_ref().ok_or_else(ApiError::unauthorized)?;
    let claims = match oidc.verify(token, Some(&oidc.cfg.api_audience)).await {
        Ok(c) => c,
        Err(e) => {
            audit(&st.ctx.db, None, "auth.bearer", None, "failure", ip.as_deref(), json!({"reason": e.to_string()})).await;
            return Err(ApiError::unauthorized());
        }
    };
    let sub = claims.get("sub").and_then(Value::as_str).ok_or_else(ApiError::unauthorized)?;
    let roles = oidc::roles_from_claims(&claims, &oidc.cfg.client_id);
    let username = claims.get("preferred_username").and_then(Value::as_str).unwrap_or("");
    let is_service = username.starts_with("service-account-");
    let email = claims.get("email").and_then(Value::as_str);
    let user_id = upsert_user(&st.ctx.db, sub, email, Some(username).filter(|s| !s.is_empty()), &roles, is_service).await?;
    let owner = if is_service { service_owner(&st.ctx.db, user_id).await? } else { user_id };
    Ok(AuthUser { user_id, owner, roles, email: email.map(Into::into), display_name: Some(username.to_owned()), via: Via::Bearer, csrf: None, ip })
}

#[derive(sqlx::FromRow)]
struct SessionRow {
    user_id: Uuid,
    csrf_token: String,
    roles: Vec<String>,
    email: Option<String>,
    display_name: Option<String>,
    is_service: bool,
}

async fn from_session(st: &AppState, sid: &str, ip: Option<String>) -> Result<Option<AuthUser>, ApiError> {
    let row: Option<SessionRow> = sqlx::query_as(
        "UPDATE web_sessions s SET last_seen_at = now() FROM users u
         WHERE s.id_hash = $1 AND s.expires_at > now() AND u.id = s.user_id
         RETURNING s.user_id, s.csrf_token, u.roles, u.email, u.display_name, u.is_service",
    )
    .bind(hash_session_id(sid))
    .fetch_optional(&st.ctx.db)
    .await?;
    Ok(row.filter(|r| !r.is_service).map(|r| AuthUser {
        user_id: r.user_id,
        owner: r.user_id,
        roles: r.roles,
        email: r.email,
        display_name: r.display_name,
        via: Via::Session,
        csrf: Some(r.csrf_token),
        ip,
    }))
}

async fn authenticate(parts: &mut Parts, st: &AppState) -> Result<Option<AuthUser>, ApiError> {
    if let Some(u) = parts.extensions.get::<AuthUser>() {
        return Ok(Some(u.clone()));
    }
    let peer = parts.extensions.get::<axum::extract::ConnectInfo<std::net::SocketAddr>>().map(|c| c.0);
    let ip = client_ip(&parts.headers, peer, st.cfg.trust_proxy);
    let user = if let Some(h) = parts.headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        let token = h.strip_prefix("Bearer ").ok_or_else(ApiError::unauthorized)?.trim();
        Some(from_bearer(st, token, ip).await?)
    } else if let Some(sid) = cookie_value(&parts.headers, st.cfg.session_cookie()) {
        let u = from_session(st, &sid, ip).await?;
        if let Some(u) = &u
            && !matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS)
        {
            // Anti-CSRF : jeton synchronisé + origine attendue.
            let sent = parts.headers.get("x-csrf-token").and_then(|v| v.to_str().ok()).unwrap_or("");
            if !u.csrf.as_deref().is_some_and(|c| ct_eq(c, sent)) {
                return Err(ApiError::forbidden("jeton CSRF manquant ou invalide"));
            }
            if let Some(o) = parts.headers.get(header::ORIGIN).and_then(|v| v.to_str().ok())
                && o != st.cfg.app_origin
                && Some(o) != st.cfg.public_base_url.as_deref()
            {
                return Err(ApiError::forbidden("origine non autorisée"));
            }
        }
        u
    } else {
        None
    };
    if let Some(u) = &user {
        parts.extensions.insert(u.clone());
    }
    Ok(user)
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, Self::Rejection> {
        let u = authenticate(parts, st).await?.ok_or_else(ApiError::unauthorized)?;
        if u.roles.is_empty() {
            return Err(ApiError::forbidden("aucun rôle attribué à ce compte (admin, operator ou viewer)"));
        }
        Ok(u)
    }
}

impl OptionalFromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Option<Self>, Self::Rejection> {
        authenticate(parts, st).await
    }
}

/// Crée une session serveur et renvoie (identifiant brut pour le cookie, jeton CSRF).
pub async fn create_session(st: &AppState, user: Uuid, id_token: Option<&str>, ua: Option<&str>, ip: Option<&str>) -> Result<(String, String), ApiError> {
    let sid = oidc::random_token(32);
    let csrf = oidc::random_token(32);
    sqlx::query("INSERT INTO web_sessions (id_hash, user_id, csrf_token, id_token, expires_at, user_agent, ip) VALUES ($1,$2,$3,$4, now() + make_interval(hours => $5), $6, $7)")
        .bind(hash_session_id(&sid))
        .bind(user)
        .bind(&csrf)
        .bind(id_token)
        .bind(st.cfg.session_ttl_hours as i32)
        .bind(ua.map(|s| s.chars().take(300).collect::<String>()))
        .bind(ip)
        .execute(&st.ctx.db)
        .await?;
    Ok((sid, csrf))
}

pub fn session_cookie(st: &AppState, sid: &str, max_age_secs: i64) -> String {
    let secure = if st.cfg.cookie_secure { "; Secure" } else { "" };
    format!("{}={sid}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}{secure}", st.cfg.session_cookie())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn cookie_parsing() {
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, HeaderValue::from_static("a=1; __Host-studio_session=abc; b=2"));
        assert_eq!(cookie_value(&h, "__Host-studio_session").as_deref(), Some("abc"));
        assert_eq!(cookie_value(&h, "studio_session"), None);
    }

    #[test]
    fn forwarded_ip() {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", HeaderValue::from_static("203.0.113.9, 10.0.0.1"));
        assert_eq!(client_ip(&h, None, true).as_deref(), Some("203.0.113.9"));
        assert_eq!(client_ip(&h, Some("10.0.0.2:1".parse().unwrap()), false).as_deref(), Some("10.0.0.2"));
    }

    #[test]
    fn constant_time_eq() {
        assert!(ct_eq("abc", "abc"));
        assert!(!ct_eq("abc", "abd"));
        assert!(!ct_eq("abc", "ab"));
    }
}
