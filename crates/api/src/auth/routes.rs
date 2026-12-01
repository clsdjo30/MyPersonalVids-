//! Routes du flux de connexion (BFF) : login → Keycloak → callback → session.

use super::{AuthUser, audit, client_ip, create_session, oidc, session_cookie, upsert_user};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::SocketAddr;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/login", get(login))
        .route("/auth/callback", get(callback))
        .route("/auth/logout", post(logout))
        .route("/auth/me", get(me))
        .route("/auth/dev-login", post(dev_login))
}

/// N'accepte qu'un chemin relatif interne (pas de redirection ouverte).
pub fn safe_return_to(r: Option<&str>) -> String {
    match r {
        Some(p) if p.starts_with('/') && !p.starts_with("//") && !p.contains('\\') && !p.contains("://") && p.len() < 500 => p.to_owned(),
        _ => "/".into(),
    }
}

#[derive(Deserialize)]
struct LoginQ {
    return_to: Option<String>,
}

async fn login(State(st): State<AppState>, Query(q): Query<LoginQ>) -> ApiResult<Redirect> {
    let oidc = st.oidc.as_ref().ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "oidc_disabled", "Keycloak n'est pas configuré"))?;
    let (state, nonce, verifier) = (oidc::random_token(24), oidc::random_token(24), oidc::random_token(48));
    sqlx::query("INSERT INTO oidc_login_states (state, nonce, pkce_verifier, return_to) VALUES ($1,$2,$3,$4)")
        .bind(&state)
        .bind(&nonce)
        .bind(&verifier)
        .bind(safe_return_to(q.return_to.as_deref()))
        .execute(&st.ctx.db)
        .await?;
    let url = oidc.authorize_url(&state, &nonce, &verifier).await.map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "idp_unavailable", e.to_string()))?;
    Ok(Redirect::to(&url))
}

#[derive(Deserialize)]
struct CallbackQ {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

async fn callback(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Query(q): Query<CallbackQ>) -> Response {
    let ip = client_ip(&headers, Some(peer), st.cfg.trust_proxy);
    match do_callback(&st, &headers, q, ip.as_deref()).await {
        Ok(r) => r,
        Err(e) => {
            audit(&st.ctx.db, None, "auth.login", None, "failure", ip.as_deref(), json!({"reason": e.message})).await;
            Redirect::to(&format!("/connexion?erreur={}", e.code)).into_response()
        }
    }
}

async fn do_callback(st: &AppState, headers: &HeaderMap, q: CallbackQ, ip: Option<&str>) -> ApiResult<Response> {
    let oidc = st.oidc.as_ref().ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "oidc_disabled", "Keycloak n'est pas configuré"))?;
    if let Some(e) = q.error {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "idp_error", e));
    }
    let (code, state) = (q.code.ok_or_else(|| ApiError::bad_request("code absent"))?, q.state.ok_or_else(|| ApiError::bad_request("state absent"))?);
    // Usage unique et durée de vie de 10 minutes.
    let row: Option<(String, String, String)> =
        sqlx::query_as("DELETE FROM oidc_login_states WHERE state = $1 AND created_at > now() - interval '10 minutes' RETURNING nonce, pkce_verifier, return_to")
            .bind(&state)
            .fetch_optional(&st.ctx.db)
            .await?;
    let (nonce, verifier, return_to) = row.ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "state_invalid", "état de connexion inconnu ou expiré"))?;
    let tokens = oidc.exchange(&code, &verifier).await.map_err(|e| ApiError::new(StatusCode::UNAUTHORIZED, "exchange_failed", e.to_string()))?;
    let id = oidc.verify(&tokens.id_token, Some(&oidc.cfg.client_id)).await.map_err(|e| ApiError::new(StatusCode::UNAUTHORIZED, "id_token_invalid", e.to_string()))?;
    if id.get("nonce").and_then(Value::as_str) != Some(nonce.as_str()) {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "nonce_mismatch", "nonce invalide"));
    }
    // Rôles portés par le jeton d'accès (signature et issuer vérifiés, audience Keycloak variable).
    let access = oidc.verify(&tokens.access_token, None).await.map_err(|e| ApiError::new(StatusCode::UNAUTHORIZED, "access_token_invalid", e.to_string()))?;
    if access.get("azp").and_then(Value::as_str) != Some(oidc.cfg.client_id.as_str()) {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "azp_mismatch", "jeton émis pour un autre client"));
    }
    let sub = id.get("sub").and_then(Value::as_str).ok_or_else(ApiError::unauthorized)?;
    let roles = oidc::roles_from_claims(&access, &oidc.cfg.client_id);
    let email = id.get("email").and_then(Value::as_str);
    let name = id.get("name").or(id.get("preferred_username")).and_then(Value::as_str);
    let user = upsert_user(&st.ctx.db, sub, email, name, &roles, false).await?;
    let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok());
    let (sid, _) = create_session(st, user, Some(&tokens.id_token), ua, ip).await?;
    audit(&st.ctx.db, Some(user), "auth.login", None, "success", ip, json!({"roles": roles, "mfa": id.get("acr")})).await;
    let mut resp = Redirect::to(&return_to).into_response();
    resp.headers_mut().insert(header::SET_COOKIE, session_cookie(st, &sid, st.cfg.session_ttl_hours * 3600).parse().map_err(ApiError::internal)?);
    Ok(resp)
}

async fn logout(State(st): State<AppState>, user: AuthUser, headers: HeaderMap) -> ApiResult<Response> {
    let sid = super::cookie_value(&headers, st.cfg.session_cookie()).ok_or_else(ApiError::unauthorized)?;
    let id_token: Option<(Option<String>,)> =
        sqlx::query_as("DELETE FROM web_sessions WHERE id_hash = $1 RETURNING id_token").bind(super::hash_session_id(&sid)).fetch_optional(&st.ctx.db).await?;
    audit(&st.ctx.db, Some(user.user_id), "auth.logout", None, "success", user.ip.as_deref(), json!({})).await;
    let logout_url = match (&st.oidc, id_token.and_then(|t| t.0)) {
        (Some(o), t) => o.end_session_url(t.as_deref()).await,
        _ => None,
    };
    let mut resp = Json(json!({"logout_url": logout_url})).into_response();
    resp.headers_mut().insert(header::SET_COOKIE, session_cookie(&st, "", 0).parse().map_err(ApiError::internal)?);
    Ok(resp)
}

async fn me(State(st): State<AppState>, user: Option<AuthUser>) -> ApiResult<Json<Value>> {
    let methods = json!({"oidc": st.oidc.is_some(), "dev_login": st.cfg.dev_login});
    Ok(Json(match user {
        Some(u) => json!({"authenticated": true, "user": u, "csrf_token": u.csrf, "env": st.cfg.env.as_str(), "methods": methods}),
        None => json!({"authenticated": false, "env": st.cfg.env.as_str(), "methods": methods}),
    }))
}

#[derive(Deserialize, Default)]
struct DevLogin {
    #[serde(default)]
    role: Option<String>,
}

/// Connexion de développement sans Keycloak (uniquement si `AUTH_DEV_LOGIN=true`, refusé
/// en semi-production au démarrage). Sert aux tests E2E et au premier lancement local.
async fn dev_login(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, body: Option<Json<DevLogin>>) -> ApiResult<Response> {
    if !st.cfg.dev_login {
        return Err(ApiError::not_found("route"));
    }
    if let Some(o) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok())
        && o != st.cfg.app_origin
    {
        return Err(ApiError::forbidden("origine non autorisée"));
    }
    let role = body.and_then(|b| b.0.role).unwrap_or_else(|| "admin".into());
    if !matches!(role.as_str(), "admin" | "operator" | "viewer") {
        return Err(ApiError::invalid("rôle inconnu"));
    }
    let ip = client_ip(&headers, Some(peer), st.cfg.trust_proxy);
    let user = upsert_user(&st.ctx.db, &format!("dev:{role}"), Some(&format!("{role}@studio.local")), Some(&format!("Développement ({role})")), std::slice::from_ref(&role), false)
        .await?;
    let (sid, csrf) = create_session(&st, user, None, None, ip.as_deref()).await?;
    audit(&st.ctx.db, Some(user), "auth.dev_login", None, "success", ip.as_deref(), json!({"role": role})).await;
    let mut resp = Json(json!({"csrf_token": csrf})).into_response();
    resp.headers_mut().insert(header::SET_COOKIE, session_cookie(&st, &sid, st.cfg.session_ttl_hours * 3600).parse().map_err(ApiError::internal)?);
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::safe_return_to;

    #[test]
    fn no_open_redirect() {
        assert_eq!(safe_return_to(Some("/projets/1")), "/projets/1");
        for bad in ["//evil.com", "https://evil.com", "/\\evil.com", "evil", "/a://b"] {
            assert_eq!(safe_return_to(Some(bad)), "/", "{bad}");
        }
        assert_eq!(safe_return_to(None), "/");
    }
}
