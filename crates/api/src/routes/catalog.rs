//! Catalogue central (OR-01…OR-03, AI-01…AI-05) : fournisseurs, modèles, tarifs modifiables
//! sans redéploiement (FI-12), taux de change, gestion des endpoints RunPod (ADR-017).

use crate::auth::{AuthUser, audit};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use studio_domain::Capability;
use studio_domain::money::Pricing;
use studio_jobs::catalog;
use studio_providers::adapters::runpod::{EndpointConfig, RunpodAdmin};
use studio_providers::http::secret_from_env;
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/providers", get(list_providers))
        .route("/providers/{id}", axum::routing::patch(patch_provider))
        .route("/providers/{id}/health", post(provider_health))
        .route("/models", get(list_models))
        .route("/models/{id}", get(get_model).patch(patch_model))
        .route("/fx-rates", get(list_fx).put(put_fx))
        .route("/catalog/reload", post(reload))
        .route("/runpod/endpoints", get(runpod_list).post(runpod_create))
        .route("/runpod/endpoints/{id}", axum::routing::patch(runpod_update))
        .route("/runpod/endpoints/{id}/health", get(runpod_health))
}

async fn list_providers(State(st): State<AppState>, _u: AuthUser) -> ApiResult<Json<Value>> {
    let rows = catalog::providers(&st.ctx.db).await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|p| {
            let adapter = st.ctx.registry.get(&p.id);
            let configured = adapter.as_ref().is_some_and(|a| a.is_configured());
            let circuit = format!("{:?}", st.ctx.registry.circuit.state(&p.id)).to_lowercase();
            let mut v = serde_json::to_value(&p).unwrap_or(Value::Null);
            // Le nom de la variable est utile, la valeur n'est jamais exposée.
            v["adapter"] = json!(adapter.is_some());
            v["configured"] = json!(configured);
            v["key_present"] = json!(p.secret_env.as_deref().map(|e| secret_from_env(e).is_some()));
            v["circuit"] = json!(circuit);
            v["usable"] = json!(p.enabled && st.ctx.registry.usable(&p.id));
            v
        })
        .collect();
    Ok(Json(json!({"items": items})))
}

#[derive(Deserialize)]
struct ProviderPatch {
    enabled: Option<bool>,
    monthly_cap_micros: Option<Option<i64>>,
    validation_note: Option<String>,
    /// Passage explicite en « validé réellement » (après un essai payant autorisé).
    mark_validated: Option<bool>,
}

async fn patch_provider(State(st): State<AppState>, u: AuthUser, Path(id): Path<String>, Json(p): Json<ProviderPatch>) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM providers WHERE id = $1)").bind(&id).fetch_one(&st.ctx.db).await?;
    if !exists {
        return Err(ApiError::not_found("fournisseur"));
    }
    if p.enabled == Some(true) && !st.ctx.registry.get(&id).is_some_and(|a| a.is_configured()) {
        return Err(ApiError::invalid("fournisseur non configuré : ajoutez sa clé dans l'environnement du serveur puis redémarrez"));
    }
    if let Some(Some(c)) = p.monthly_cap_micros
        && c < 0
    {
        return Err(ApiError::invalid("plafond négatif"));
    }
    sqlx::query(
        "UPDATE providers SET enabled = COALESCE($2, enabled), monthly_cap_micros = CASE WHEN $3 THEN $4 ELSE monthly_cap_micros END,
            validation_note = COALESCE($5, validation_note),
            maturity = CASE WHEN $6 AND kind <> 'mock' THEN 'validated' ELSE maturity END,
            validated_at = CASE WHEN $6 AND kind <> 'mock' THEN now() ELSE validated_at END, updated_at = now()
         WHERE id = $1",
    )
    .bind(&id)
    .bind(p.enabled)
    .bind(p.monthly_cap_micros.is_some())
    .bind(p.monthly_cap_micros.flatten())
    .bind(&p.validation_note)
    .bind(p.mark_validated.unwrap_or(false))
    .execute(&st.ctx.db)
    .await?;
    audit(
        &st.ctx.db,
        Some(u.user_id),
        "provider.update",
        Some(("provider", id.clone())),
        "success",
        u.ip.as_deref(),
        json!({"enabled": p.enabled, "cap": p.monthly_cap_micros, "validated": p.mark_validated}),
    )
    .await;
    list_providers(State(st), u).await
}

/// Contrôle de disponibilité sans dépense (aucune génération lancée).
async fn provider_health(State(st): State<AppState>, u: AuthUser, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    let p = st.ctx.registry.get(&id).ok_or_else(|| ApiError::not_found("fournisseur"))?;
    let res = p.health().await;
    let ok = res.is_ok();
    Ok(Json(json!({"provider": id, "ok": ok, "error": res.err().map(|e| e.to_string())})))
}

#[derive(Deserialize)]
struct ModelsQ {
    capability: Option<String>,
}

async fn list_models(State(st): State<AppState>, _u: AuthUser, Query(q): Query<ModelsQ>) -> ApiResult<Json<Value>> {
    let cap = match q.capability.as_deref() {
        Some(c) => Some(c.parse::<Capability>().map_err(|_| ApiError::invalid("capacité inconnue"))?),
        None => None,
    };
    let rows = catalog::models(&st.ctx.db, cap).await?;
    let enabled: std::collections::HashMap<String, (bool, String)> = catalog::providers(&st.ctx.db).await?.into_iter().map(|p| (p.id, (p.enabled, p.maturity))).collect();
    let items: Vec<Value> = rows
        .into_iter()
        .map(|m| {
            let (pe, maturity) = enabled.get(&m.provider_id).cloned().unwrap_or((false, "simulated".into()));
            let mut v = serde_json::to_value(&m).unwrap_or(Value::Null);
            v["provider_enabled"] = json!(pe);
            v["provider_usable"] = json!(pe && st.ctx.registry.usable(&m.provider_id));
            v["maturity"] = json!(maturity);
            v
        })
        .collect();
    Ok(Json(json!({"items": items})))
}

async fn get_model(State(st): State<AppState>, _u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    let m = catalog::model(&st.ctx.db, id).await?;
    let recent: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('job_id', a.job_id, 'status', a.status, 'started_at', a.started_at, 'finished_at', a.finished_at, 'cost_micros', a.cost_micros, 'billed_ms', a.billed_ms)
         FROM job_attempts a JOIN jobs j ON j.id = a.job_id WHERE a.model_id = $1 AND j.owner_id = $2 ORDER BY a.started_at DESC LIMIT 20",
    )
    .bind(id)
    .bind(_u.owner)
    .fetch_all(&st.ctx.db)
    .await?;
    Ok(Json(json!({"model": m, "recent_attempts": recent})))
}

#[derive(Deserialize)]
struct ModelPatch {
    enabled: Option<bool>,
    trusted: Option<bool>,
    pricing: Option<Value>,
    params: Option<Value>,
    remote_id: Option<String>,
    gpu: Option<Value>,
    notes: Option<String>,
}

async fn patch_model(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(p): Json<ModelPatch>) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    let before = catalog::model(&st.ctx.db, id).await?;
    if let Some(pr) = &p.pricing {
        let parsed: Pricing = serde_json::from_value(pr.clone()).map_err(|e| ApiError::invalid(format!("tarif invalide : {e}")))?;
        if parsed.price_micros < 0 || parsed.min_charge_micros < 0 {
            return Err(ApiError::invalid("tarif négatif"));
        }
        let known: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM fx_rates WHERE currency = $1)").bind(&parsed.currency).fetch_one(&st.ctx.db).await?;
        if !known {
            return Err(ApiError::invalid(format!("devise sans taux de change : {}", parsed.currency)));
        }
    }
    if let Some(r) = &p.remote_id
        && (r.len() > 200 || r.chars().any(|c| c.is_whitespace() || c.is_control()))
    {
        return Err(ApiError::invalid("identifiant distant invalide"));
    }
    if let Some(Value::Object(g)) = &p.gpu
        && g.get("workers_min").and_then(Value::as_u64).unwrap_or(0) > 0
    {
        return Err(ApiError::invalid("workers_min > 0 interdit (coût permanent) : utilisez la gestion RunPod avec autorisation explicite"));
    }
    sqlx::query(
        "UPDATE models SET enabled = COALESCE($2, enabled), trusted = COALESCE($3, trusted),
            pricing = COALESCE($4, pricing), pricing_overridden = pricing_overridden OR $4 IS NOT NULL,
            params = COALESCE($5, params), remote_id = COALESCE($6, remote_id), gpu = COALESCE($7, gpu), notes = COALESCE($8, notes), updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(p.enabled)
    .bind(p.trusted)
    .bind(&p.pricing)
    .bind(&p.params)
    .bind(&p.remote_id)
    .bind(&p.gpu)
    .bind(&p.notes)
    .execute(&st.ctx.db)
    .await?;
    audit(
        &st.ctx.db,
        Some(u.user_id),
        "model.update",
        Some(("model", id.to_string())),
        "success",
        u.ip.as_deref(),
        json!({"slug": before.slug, "pricing_before": before.pricing, "pricing_after": p.pricing, "enabled": p.enabled, "trusted": p.trusted}),
    )
    .await;
    Ok(Json(json!({"model": catalog::model(&st.ctx.db, id).await?})))
}

async fn list_fx(State(st): State<AppState>, _u: AuthUser) -> ApiResult<Json<Value>> {
    let rows: Vec<Value> = sqlx::query_scalar("SELECT to_jsonb(f) FROM fx_rates f ORDER BY currency").fetch_all(&st.ctx.db).await?;
    Ok(Json(json!({"reference_currency": st.ctx.cfg.reference_currency, "items": rows})))
}

#[derive(Deserialize)]
struct FxPut {
    currency: String,
    to_reference: f64,
}

async fn put_fx(State(st): State<AppState>, u: AuthUser, Json(f): Json<FxPut>) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    if f.currency.len() != 3 || !f.currency.chars().all(|c| c.is_ascii_uppercase()) || !(f.to_reference > 0.0 && f.to_reference < 1e6) {
        return Err(ApiError::invalid("devise ISO 4217 (3 lettres majuscules) et taux positif attendus"));
    }
    sqlx::query("INSERT INTO fx_rates (currency, to_reference) VALUES ($1,$2) ON CONFLICT (currency) DO UPDATE SET to_reference = EXCLUDED.to_reference, updated_at = now()")
        .bind(&f.currency)
        .bind(f.to_reference)
        .execute(&st.ctx.db)
        .await?;
    audit(&st.ctx.db, Some(u.user_id), "fx.update", Some(("fx", f.currency.clone())), "success", u.ip.as_deref(), json!({"rate": f.to_reference})).await;
    list_fx(State(st), u).await
}

/// Réimport du catalogue YAML (nouveaux modèles) sans écraser les tarifs modifiés.
async fn reload(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    let s = tokio::fs::read_to_string(&st.cfg.catalog_path).await.map_err(|e| ApiError::invalid(format!("catalogue illisible : {e}")))?;
    let (p, m) = catalog::import(&st.ctx.db, &catalog::parse_yaml(&s)?).await?;
    audit(&st.ctx.db, Some(u.user_id), "catalog.reload", None, "success", u.ip.as_deref(), json!({"providers": p, "models": m})).await;
    Ok(Json(json!({"providers": p, "models": m})))
}

// ------------------------------------------------------------------ RunPod (gestion)

fn runpod_admin() -> RunpodAdmin {
    RunpodAdmin::new(std::env::var("RUNPOD_REST_URL").ok(), secret_from_env("RUNPOD_API_KEY"))
}

async fn runpod_list(_st: State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    Ok(Json(runpod_admin().list_endpoints().await.map_err(studio_jobs::ServiceError::from)?))
}

#[derive(Deserialize)]
struct EndpointReq {
    #[serde(flatten)]
    cfg: EndpointConfig,
    /// Confirmation explicite : la création d'un endpoint est une action distante.
    #[serde(default)]
    confirm: bool,
    /// Autoriser des workers actifs permanents (coût continu) : refusé sauf mention explicite.
    #[serde(default)]
    allow_active_workers: bool,
}

async fn runpod_create(State(st): State<AppState>, u: AuthUser, Json(r): Json<EndpointReq>) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    r.cfg.validate(r.allow_active_workers).map_err(studio_jobs::ServiceError::from)?;
    if !r.confirm {
        return Err(ApiError::invalid("action distante : renvoyez la requête avec \"confirm\": true"));
    }
    let res = runpod_admin().create_endpoint(&r.cfg).await.map_err(studio_jobs::ServiceError::from)?;
    audit(
        &st.ctx.db,
        Some(u.user_id),
        "runpod.endpoint_create",
        None,
        "success",
        u.ip.as_deref(),
        json!({"name": r.cfg.name, "workers_max": r.cfg.workers_max, "workers_min": r.cfg.workers_min}),
    )
    .await;
    Ok(Json(res))
}

async fn runpod_update(State(st): State<AppState>, u: AuthUser, Path(id): Path<String>, Json(r): Json<EndpointReq>) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    r.cfg.validate(r.allow_active_workers).map_err(studio_jobs::ServiceError::from)?;
    if !r.confirm {
        return Err(ApiError::invalid("action distante : renvoyez la requête avec \"confirm\": true"));
    }
    let res = runpod_admin().update_endpoint(&id, &r.cfg).await.map_err(studio_jobs::ServiceError::from)?;
    audit(
        &st.ctx.db,
        Some(u.user_id),
        "runpod.endpoint_update",
        Some(("runpod_endpoint", id)),
        "success",
        u.ip.as_deref(),
        json!({"workers_max": r.cfg.workers_max, "workers_min": r.cfg.workers_min}),
    )
    .await;
    Ok(Json(res))
}

async fn runpod_health(_st: State<AppState>, u: AuthUser, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    u.require_admin()?;
    let p = studio_providers::adapters::runpod::RunpodProvider::new(std::env::var("RUNPOD_BASE_URL").ok(), secret_from_env("RUNPOD_API_KEY"));
    Ok(Json(p.endpoint_health(&id).await.map_err(studio_jobs::ServiceError::from)?))
}
