//! Santé, informations d'instance, réglages, journal d'audit, export des données (T09) et
//! flux d'événements temps réel (SSE, API-02).

use crate::auth::{AuthUser, audit};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::Stream;
use serde::Deserialize;
use serde_json::{Value, json};
use std::convert::Infallible;
use std::time::Duration;

pub fn public_router() -> Router<AppState> {
    Router::new().route("/healthz", get(healthz)).route("/readyz", get(readyz)).route("/openapi.yaml", get(openapi))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/info", get(info))
        .route("/settings", get(list_settings))
        .route("/settings/{key}", get(get_setting).put(put_setting))
        .route("/audit", get(audit_log))
        .route("/export", get(export_data))
        .route("/admin/maintenance", post(run_maintenance))
        .route("/events", get(events))
}

async fn healthz() -> Json<Value> {
    Json(json!({"status": "ok", "version": env!("CARGO_PKG_VERSION")}))
}

async fn readyz(State(st): State<AppState>) -> Response {
    let db = sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&st.ctx.db).await.is_ok();
    let storage = st.ctx.store.healthcheck().await.is_ok();
    let ok = db && storage;
    let status = if ok { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    (status, Json(json!({"status": if ok { "ready" } else { "degraded" }, "database": db, "storage": storage}))).into_response()
}

static OPENAPI: &str = include_str!("../../../../docs/openapi.yaml");

async fn openapi() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "application/yaml; charset=utf-8")], OPENAPI)
}

async fn info(State(st): State<AppState>, _u: AuthUser) -> ApiResult<Json<Value>> {
    let queue: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('queue', queue, 'status', status, 'count', count(*)) FROM jobs WHERE status IN ('queued','running','waiting_provider','awaiting_confirmation') GROUP BY queue, status")
        .fetch_all(&st.ctx.db)
        .await?;
    let workers: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('worker', lease_owner, 'jobs', count(*), 'last_heartbeat', max(heartbeat_at)) FROM jobs WHERE lease_owner IS NOT NULL GROUP BY lease_owner",
    )
    .fetch_all(&st.ctx.db)
    .await?;
    Ok(Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "env": st.cfg.env.as_str(),
        "storage": st.ctx.store.kind(),
        "redis": st.cfg.redis_url.is_some(),
        "rate_limit_backend": st.limiter.backend(),
        "allow_simulated": st.cfg.allow_simulated,
        "reference_currency": st.ctx.cfg.reference_currency,
        "disk_usage_ratio": studio_jobs::maintenance::disk_usage(&st.ctx.cfg.work_dir),
        "queues": queue,
        "workers": workers,
    })))
}

/// Réglages utilisateur autorisés (clé → description). Aucune clé secrète ici.
const SETTINGS: &[(&str, &str)] = &[
    ("default_selection_mode", "Mode de sélection par défaut : economic, balanced, quality, manual"),
    ("default_language", "Langue par défaut des contenus"),
    ("default_platform", "Plateforme par défaut des briefs"),
    ("commercial_use", "Usage commercial des sorties (exclut les licences non commerciales)"),
    ("ui", "Préférences d'interface (thème, densité)"),
    ("notifications", "Préférences de notification"),
    ("brand_defaults", "Valeurs par défaut des marques (couleurs, polices)"),
];

async fn list_settings(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    let rows: Vec<(String, Value)> = sqlx::query_as("SELECT key, value FROM settings WHERE owner_id = $1").bind(u.owner).fetch_all(&st.ctx.db).await?;
    let values: serde_json::Map<String, Value> = rows.into_iter().collect();
    Ok(Json(json!({"values": values, "known": SETTINGS.iter().map(|(k, d)| json!({"key": k, "description": d})).collect::<Vec<_>>()})))
}

async fn get_setting(State(st): State<AppState>, u: AuthUser, Path(key): Path<String>) -> ApiResult<Json<Value>> {
    let v: Option<Value> = sqlx::query_scalar("SELECT value FROM settings WHERE owner_id = $1 AND key = $2").bind(u.owner).bind(&key).fetch_optional(&st.ctx.db).await?;
    Ok(Json(json!({"key": key, "value": v})))
}

async fn put_setting(State(st): State<AppState>, u: AuthUser, Path(key): Path<String>, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    u.require_write()?;
    if !SETTINGS.iter().any(|(k, _)| *k == key) {
        return Err(ApiError::invalid("réglage inconnu"));
    }
    if v.to_string().len() > 16_384 {
        return Err(ApiError::invalid("valeur trop volumineuse"));
    }
    if key == "default_selection_mode" && !matches!(v.as_str(), Some("economic" | "balanced" | "quality" | "manual")) {
        return Err(ApiError::invalid("mode inconnu"));
    }
    sqlx::query("INSERT INTO settings (owner_id, key, value) VALUES ($1,$2,$3) ON CONFLICT (owner_id, key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()")
        .bind(u.owner)
        .bind(&key)
        .bind(&v)
        .execute(&st.ctx.db)
        .await?;
    Ok(Json(json!({"key": key, "value": v})))
}

#[derive(Deserialize)]
struct AuditQ {
    limit: Option<i64>,
    action: Option<String>,
}

async fn audit_log(State(st): State<AppState>, u: AuthUser, Query(q): Query<AuditQ>) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(a) || jsonb_build_object('user_email', u.email) FROM audit_events a LEFT JOIN users u ON u.id = a.user_id
         WHERE ($1::text IS NULL OR a.action LIKE $1 || '%') ORDER BY a.at DESC LIMIT $2",
    )
    .bind(&q.action)
    .bind(q.limit.unwrap_or(200).clamp(1, 1000))
    .fetch_all(&st.ctx.db)
    .await?;
    Ok(Json(json!({"items": rows})))
}

/// Export JSON des données de l'utilisateur (portabilité, T09). Les médias sont listés
/// avec leurs métadonnées ; leur contenu se télécharge via `/assets/{id}/content`.
async fn export_data(State(st): State<AppState>, u: AuthUser) -> ApiResult<Response> {
    u.require_admin()?;
    let mut out = serde_json::Map::new();
    for t in [
        "brands",
        "products",
        "projects",
        "scripts",
        "voices",
        "actors",
        "edits",
        "renders",
        "campaigns",
        "ad_variants",
        "calendar_entries",
        "publications",
        "performance_metrics",
        "budgets",
        "benchmarks",
        "settings",
    ] {
        let rows: Vec<Value> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT to_jsonb(t) FROM {t} t WHERE owner_id = $1"))).bind(u.owner).fetch_all(&st.ctx.db).await?;
        out.insert(t.into(), Value::from(rows));
    }
    let assets: Vec<Value> =
        sqlx::query_scalar("SELECT to_jsonb(a) - 'storage_key' FROM assets a WHERE owner_id = $1 AND deleted_at IS NULL").bind(u.owner).fetch_all(&st.ctx.db).await?;
    out.insert("assets".into(), Value::from(assets));
    let ledger: Vec<Value> = sqlx::query_scalar("SELECT to_jsonb(l) FROM cost_ledger l WHERE owner_id = $1").bind(u.owner).fetch_all(&st.ctx.db).await?;
    out.insert("cost_ledger".into(), Value::from(ledger));
    out.insert("exported_at".into(), json!(chrono::Utc::now()));
    audit(&st.ctx.db, Some(u.user_id), "data.export", None, "success", u.ip.as_deref(), json!({})).await;
    Ok(([(header::CONTENT_TYPE, "application/json"), (header::CONTENT_DISPOSITION, "attachment; filename=\"studio-export.json\"")], Json(Value::Object(out))).into_response())
}

async fn run_maintenance(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    let r = studio_jobs::maintenance::tick(&st.ctx).await?;
    audit(&st.ctx.db, Some(u.user_id), "admin.maintenance", None, "success", u.ip.as_deref(), serde_json::to_value(&r)?).await;
    Ok(Json(serde_json::to_value(r)?))
}

/// Flux SSE des événements de jobs du propriétaire. `Last-Event-ID` permet de reprendre
/// après une coupure sans perte (événements relus depuis la base).
async fn events(State(st): State<AppState>, u: AuthUser, headers: HeaderMap) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let last: i64 = headers.get("last-event-id").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(-1);
    let mut rx = st.events.subscribe();
    let owner = u.owner.to_string();
    let db = st.ctx.db.clone();
    let owner_id = u.owner;
    let stream = async_stream(move |tx| async move {
        let mut cursor = last;
        if cursor < 0 {
            cursor = sqlx::query_scalar::<_, Option<i64>>("SELECT max(id) FROM job_events WHERE owner_id = $1").bind(owner_id).fetch_one(&db).await.ok().flatten().unwrap_or(0);
        }
        loop {
            // Rattrapage depuis la base (reprise ou retard), puis attente d'une notification.
            if let Ok(rows) = studio_jobs::events::since(&db, owner_id, cursor, 200).await {
                for e in rows {
                    cursor = cursor.max(e.id);
                    let ev = Event::default().id(e.id.to_string()).event("job").json_data(json!({"id": e.id, "job_id": e.job_id, "kind": e.kind, "data": e.data, "at": e.at}));
                    if let Ok(ev) = ev
                        && tx.send(ev).await.is_err()
                    {
                        return;
                    }
                }
            }
            match tokio::time::timeout(Duration::from_secs(20), async {
                loop {
                    match rx.recv().await {
                        Ok(n) if n.owner_id == owner && n.id > cursor => return true,
                        Ok(_) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => return true,
                        Err(_) => return false,
                    }
                }
            })
            .await
            {
                Ok(false) => return,
                _ => continue,
            }
        }
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

/// Petit adaptateur canal → flux, sans dépendance supplémentaire.
fn async_stream<F, Fut>(f: F) -> impl Stream<Item = Result<Event, Infallible>>
where
    F: FnOnce(tokio::sync::mpsc::Sender<Event>) -> Fut,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let (tx, rx) = tokio::sync::mpsc::channel(64);
    tokio::spawn(f(tx));
    tokio_stream::wrappers::ReceiverStream::new(rx).map_ok()
}

trait MapOk: Stream<Item = Event> + Sized {
    fn map_ok(self) -> futures::stream::Map<Self, fn(Event) -> Result<Event, Infallible>> {
        futures::StreamExt::map(self, Ok)
    }
}
impl<S: Stream<Item = Event>> MapOk for S {}
