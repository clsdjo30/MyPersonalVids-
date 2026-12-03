//! API HTTP du studio (Axum) : BFF pour l'interface web et API authentifiée pour les
//! intégrations (F13, F14). Toutes les routes sont sous `/api/v1`.

pub mod auth;
pub mod config;
pub mod crud;
pub mod error;
pub mod ratelimit;
pub mod routes;
pub mod state;

use axum::Router;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use state::AppState;
use std::net::SocketAddr;
use std::time::Duration;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

/// Limitation de débit par IP (et plus stricte sur l'authentification).
async fn rate_limit(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let peer = req.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0);
    let ip = auth::client_ip(req.headers(), peer, st.cfg.trust_proxy).unwrap_or_else(|| "inconnu".into());
    let path = req.uri().path();
    // Limite stricte sur les seuls points d'entrée de connexion ; `/auth/me` (appelé à chaque
    // chargement de l'interface) et `/auth/logout` relèvent de la limite générale.
    let login_path = matches!(path, "/api/v1/auth/login" | "/api/v1/auth/callback" | "/api/v1/auth/dev-login");
    let (bucket, limit) = if login_path {
        ("auth", 30)
    } else if path.starts_with("/api/v1/public/") {
        ("public", st.cfg.rate_limit_per_min.saturating_mul(4))
    } else {
        ("api", st.cfg.rate_limit_per_min)
    };
    if !st.limiter.check(&format!("{bucket}:{ip}"), limit).await {
        if bucket == "auth" {
            auth::audit(&st.ctx.db, None, "auth.rate_limited", None, "failure", Some(&ip), serde_json::json!({"path": path})).await;
        }
        let mut r = (StatusCode::TOO_MANY_REQUESTS, axum::Json(serde_json::json!({"error": {"code": "rate_limited", "message": "trop de requêtes, réessayez dans une minute"}})))
            .into_response();
        r.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        return r;
    }
    next.run(req).await
}

pub fn app(st: AppState) -> Router {
    let origin = st.cfg.app_origin.clone();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::exact(HeaderValue::from_str(&origin).unwrap_or(HeaderValue::from_static("http://localhost"))))
        .allow_credentials(true)
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::PATCH, Method::DELETE])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            HeaderName::from_static("x-csrf-token"),
            HeaderName::from_static("idempotency-key"),
            HeaderName::from_static("last-event-id"),
        ])
        .max_age(Duration::from_secs(600));
    let body_limit = (st.cfg.max_upload_bytes as usize).saturating_add(1024 * 1024);
    let x_request_id = HeaderName::from_static("x-request-id");
    let mut router = Router::new().nest("/api/v1", routes::api());
    if let Some(dir) = st.cfg.static_dir.clone() {
        // Interface compilée servie par le binaire (sinon Caddy s'en charge).
        let index = dir.join("index.html");
        router = router.fallback_service(tower_http::services::ServeDir::new(dir).fallback(tower_http::services::ServeFile::new(index)));
    }
    router
        .layer(middleware::from_fn_with_state(st.clone(), rate_limit))
        .layer(RequestBodyLimitLayer::new(body_limit))
        .layer(cors)
        .layer(SetResponseHeaderLayer::if_not_present(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")))
        .layer(SetResponseHeaderLayer::if_not_present(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY")))
        .layer(SetResponseHeaderLayer::if_not_present(header::REFERRER_POLICY, HeaderValue::from_static("strict-origin-when-cross-origin")))
        .layer(SetResponseHeaderLayer::if_not_present(header::CACHE_CONTROL, HeaderValue::from_static("no-store")))
        .layer(TraceLayer::new_for_http().make_span_with(|req: &Request| {
            let id = req.headers().get("x-request-id").and_then(|v| v.to_str().ok()).unwrap_or("");
            // Pas de chaîne de requête dans les journaux (signatures, jetons).
            tracing::info_span!("http", method = %req.method(), path = %req.uri().path(), request_id = %id)
        }))
        .layer(PropagateRequestIdLayer::new(x_request_id.clone()))
        .layer(SetRequestIdLayer::new(x_request_id, MakeRequestUuid))
        .with_state(st)
}
