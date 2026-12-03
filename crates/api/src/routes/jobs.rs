//! API des jobs (API-01, API-02, MAPI-01, F13, F14) : création asynchrone (202 + id),
//! prévisualisation du coût, confirmation, annulation, suivi.

use crate::auth::{AuthUser, audit};
use crate::crud::check_owned;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use studio_domain::JobKind;
use studio_domain::selection::SelectionMode;
use studio_jobs::render_job::{self, RenderInput};
use studio_jobs::service::{self, Constraints, NewJob};
use studio_jobs::{events, repo};
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/jobs", get(list).post(create))
        .route("/jobs/preview", post(preview))
        .route("/jobs/{id}", get(get_one))
        .route("/jobs/{id}/confirm", post(confirm))
        .route("/jobs/{id}/cancel", post(cancel))
        .route("/jobs/{id}/events", get(job_events))
        .route("/video/jobs", post(video_job))
        .route("/lipsync/jobs", post(lipsync_job))
}

#[derive(Debug, Deserialize)]
pub struct JobRequest {
    pub kind: String,
    #[serde(default)]
    pub input: Value,
    #[serde(default)]
    pub constraints: Option<Constraints>,
    #[serde(default)]
    pub mode: Option<SelectionMode>,
    #[serde(default)]
    pub model_id: Option<Uuid>,
    #[serde(default)]
    pub project_id: Option<Uuid>,
    #[serde(default)]
    pub priority: Option<i16>,
    #[serde(default)]
    pub confirmed: bool,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

/// Construit un job à partir d'une requête API, en refusant les types internes.
pub async fn build_job(st: &AppState, u: &AuthUser, r: JobRequest, idem: Option<String>) -> ApiResult<NewJob> {
    let kind: JobKind = r.kind.parse().map_err(|_| ApiError::invalid(format!("type de job inconnu : {}", r.kind)))?;
    if kind.capability().is_none() && kind != JobKind::Render {
        return Err(ApiError::invalid("ce type de job se crée via sa route dédiée (pipelines, benchmarks, publications)"));
    }
    let input = if r.input.is_null() { json!({}) } else { r.input };
    if !input.is_object() {
        return Err(ApiError::invalid("input doit être un objet"));
    }
    if let Some(p) = r.project_id {
        check_owned(st, u.owner, "projects", &[p]).await?;
    }
    let mut nj = NewJob::new(u.owner, kind, input);
    nj.project = r.project_id;
    nj.constraints = r.constraints.unwrap_or(Constraints { allow_fallback: true, ..Default::default() });
    if nj.constraints.is_test && !u.is_admin() {
        return Err(ApiError::forbidden("seul un administrateur peut imputer au budget de tests"));
    }
    nj.mode = r.mode.unwrap_or(if r.model_id.is_some() { SelectionMode::Manual } else { SelectionMode::Balanced });
    nj.model_id = r.model_id;
    nj.priority = r.priority.unwrap_or(0).clamp(-10, 10);
    nj.confirmed = r.confirmed;
    nj.idempotency_key = idem.or(r.idempotency_key);
    if kind == JobKind::Render {
        let ri: RenderInput = serde_json::from_value(nj.input.clone())?;
        render_job::resolve_timeline(&st.ctx, u.owner, &ri).await?;
        nj.estimate_override = Some(0);
    }
    Ok(nj)
}

fn idem_header(h: &HeaderMap) -> Option<String> {
    h.get("idempotency-key").and_then(|v| v.to_str().ok()).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

async fn create(State(st): State<AppState>, u: AuthUser, headers: HeaderMap, Json(r): Json<JobRequest>) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_write()?;
    let nj = build_job(&st, &u, r, idem_header(&headers)).await?;
    submit(&st, &u, nj).await
}

pub async fn submit(st: &AppState, u: &AuthUser, nj: NewJob) -> ApiResult<(StatusCode, Json<Value>)> {
    let kind = nj.kind;
    let c = service::create(&st.ctx, nj).await?;
    if c.created {
        audit(
            &st.ctx.db,
            Some(u.user_id),
            "job.create",
            Some(("job", c.job.id.to_string())),
            "success",
            u.ip.as_deref(),
            json!({"kind": kind.as_str(), "estimate": c.job.estimated_micros, "needs_confirmation": c.needs_confirmation}),
        )
        .await;
    }
    let code = if c.created { StatusCode::ACCEPTED } else { StatusCode::OK };
    Ok((code, Json(serde_json::to_value(&c)?)))
}

async fn preview(State(st): State<AppState>, u: AuthUser, Json(r): Json<JobRequest>) -> ApiResult<Json<Value>> {
    let nj = build_job(&st, &u, r, None).await?;
    let (sel, estimate) = service::preview(&st.ctx, &nj).await?;
    // Seuil de confirmation applicable (FI-09).
    let threshold: Option<i64> =
        sqlx::query_scalar("SELECT confirm_threshold_micros FROM budgets WHERE owner_id = $1 AND scope = 'monthly'").bind(u.owner).fetch_optional(&st.ctx.db).await?.flatten();
    let threshold = threshold.or(st.ctx.cfg.default_confirm_threshold);
    Ok(Json(json!({
        "estimate_micros": estimate,
        "currency": st.ctx.cfg.reference_currency,
        "needs_confirmation": threshold.is_some_and(|t| estimate > t),
        "confirm_threshold_micros": threshold,
        "selection": sel,
    })))
}

#[derive(Deserialize)]
struct ListQ {
    project_id: Option<Uuid>,
    status: Option<String>,
    kind: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

async fn list(State(st): State<AppState>, u: AuthUser, Query(q): Query<ListQ>) -> ApiResult<Json<Value>> {
    let rows = repo::list(&st.ctx.db, u.owner, q.project_id, q.status.as_deref(), q.kind.as_deref(), q.limit.unwrap_or(50).clamp(1, 200), q.offset.unwrap_or(0).max(0)).await?;
    Ok(Json(json!({"items": rows})))
}

async fn get_one(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    let job = repo::get_owned(&st.ctx.db, id, u.owner).await?;
    let children = repo::children(&st.ctx.db, id).await?;
    let attempts: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(a) - 'request' || jsonb_build_object('model_slug', m.slug, 'provider_id', m.provider_id) FROM job_attempts a LEFT JOIN models m ON m.id = a.model_id WHERE a.job_id = $1 ORDER BY a.attempt_no",
    )
    .bind(id)
    .fetch_all(&st.ctx.db)
    .await?;
    let costs: Vec<Value> = sqlx::query_scalar("SELECT jsonb_build_object('entry_type', entry_type, 'amount_micros', amount_micros, 'currency', currency, 'reference_micros', reference_micros, 'gpu_ms', gpu_ms, 'note', note, 'created_at', created_at) FROM cost_ledger WHERE job_id = $1 ORDER BY created_at")
        .bind(id)
        .fetch_all(&st.ctx.db)
        .await?;
    let model: Option<Value> = match job.model_id {
        Some(m) => {
            sqlx::query_scalar("SELECT jsonb_build_object('id', id, 'slug', slug, 'name', name, 'provider_id', provider_id, 'version', version) FROM models WHERE id = $1")
                .bind(m)
                .fetch_optional(&st.ctx.db)
                .await?
        }
        None => None,
    };
    Ok(Json(json!({"job": job, "model": model, "children": children, "attempts": attempts, "costs": costs})))
}

async fn confirm(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    u.require_write()?;
    let j = service::confirm(&st.ctx, u.owner, id).await?;
    audit(&st.ctx.db, Some(u.user_id), "job.confirm_spend", Some(("job", id.to_string())), "success", u.ip.as_deref(), json!({"estimate": j.estimated_micros})).await;
    Ok(Json(json!({"job": j})))
}

async fn cancel(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    u.require_write()?;
    let j = service::cancel(&st.ctx, u.owner, id).await?;
    Ok(Json(json!({"job": j})))
}

async fn job_events(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    repo::get_owned(&st.ctx.db, id, u.owner).await?;
    Ok(Json(json!({"items": events::for_job(&st.ctx.db, id).await?})))
}

// ------------------------------------------------------------------ F13 / F14

#[derive(Deserialize)]
struct VideoReq {
    /// `image_to_video` (défaut si image fournie), `text_to_video`, `talking_avatar`, `product_video`.
    #[serde(default)]
    mode: Option<String>,
    #[serde(flatten)]
    rest: serde_json::Map<String, Value>,
}

/// F13 : API vidéo simplifiée ; s'appuie sur le même moteur (sélection, budget, file).
async fn video_job(State(st): State<AppState>, u: AuthUser, headers: HeaderMap, Json(v): Json<VideoReq>) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_write()?;
    let has_image = v.rest.get("image_asset_id").is_some_and(|x| !x.is_null());
    let kind = match v.mode.as_deref() {
        Some("text_to_video") => "text_to_video",
        Some("talking_avatar") => "talking_avatar",
        Some("product_video") => "product_video",
        Some("image_to_video") => "image_to_video",
        None if has_image => "image_to_video",
        None => "text_to_video",
        Some(m) => return Err(ApiError::invalid(format!("mode vidéo inconnu : {m}"))),
    };
    let r = job_request(kind, v.rest)?;
    let nj = build_job(&st, &u, r, idem_header(&headers)).await?;
    submit(&st, &u, nj).await
}

/// F14 : synchronisation labiale d'une vidéo (ou d'une photo) sur une piste audio.
async fn lipsync_job(State(st): State<AppState>, u: AuthUser, headers: HeaderMap, Json(mut m): Json<serde_json::Map<String, Value>>) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_write()?;
    if m.get("audio_asset_id").is_none_or(Value::is_null) {
        return Err(ApiError::invalid("audio_asset_id requis (générez d'abord la voix avec un job tts)"));
    }
    let has_video = m.get("video_asset_id").is_some_and(|x| !x.is_null());
    let has_image = m.get("image_asset_id").is_some_and(|x| !x.is_null()) || m.get("actor_id").is_some_and(|x| !x.is_null());
    if !has_video && !has_image {
        return Err(ApiError::invalid("video_asset_id, image_asset_id ou actor_id requis"));
    }
    m.remove("mode");
    let r = job_request(if has_video { "lip_sync" } else { "talking_avatar" }, m)?;
    let nj = build_job(&st, &u, r, idem_header(&headers)).await?;
    submit(&st, &u, nj).await
}

fn job_request(kind: &str, mut m: serde_json::Map<String, Value>) -> ApiResult<JobRequest> {
    let take = |m: &mut serde_json::Map<String, Value>, k: &str| m.remove(k).filter(|v| !v.is_null());
    let constraints = take(&mut m, "constraints").map(serde_json::from_value).transpose()?;
    let mode = take(&mut m, "selection_mode").map(serde_json::from_value).transpose()?;
    let model_id = take(&mut m, "model_id").map(serde_json::from_value).transpose()?;
    let project_id = take(&mut m, "project_id").map(serde_json::from_value).transpose()?;
    let confirmed = take(&mut m, "confirmed").and_then(|v| v.as_bool()).unwrap_or(false);
    let idempotency_key = take(&mut m, "idempotency_key").and_then(|v| v.as_str().map(String::from));
    Ok(JobRequest { kind: kind.into(), input: Value::Object(m), constraints, mode, model_id, project_id, priority: None, confirmed, idempotency_key })
}
