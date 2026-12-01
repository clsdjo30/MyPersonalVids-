//! Production : chaîne publicitaire complète (PARC-01), montages et rendus (MM), variantes
//! A/B (MAD), publications avec validation humaine (AU-03, AU-06, ADR-011).

use crate::auth::{AuthUser, audit};
use crate::crud::check_owned;
use crate::error::{ApiError, ApiResult};
use crate::routes::jobs::submit;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use studio_domain::JobKind;
use studio_domain::brief::AdTemplate;
use studio_jobs::pipeline::{self, AdPipelineInput};
use studio_jobs::publish;
use studio_jobs::service::NewJob;
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/pipelines/estimate", post(estimate))
        .route("/pipelines", post(start))
        .route("/edits/{id}/render", post(render_edit))
        .route("/renders", get(list_renders))
        .route("/renders/{id}", get(get_render))
        .route("/renders/{id}/approve", post(approve_render))
        .route("/renders/{id}/reframe", post(reframe))
        .route("/campaigns/{id}/variants/generate", post(generate_variants))
        .route("/campaigns/{id}/report", get(ab_report))
        .route("/publications/{id}/approve", post(approve_pub))
        .route("/publications/{id}/schedule", post(schedule_pub))
        .route("/publications/{id}/cancel", post(cancel_pub))
        .route("/publications/{id}/export", post(export_pub))
}

#[derive(Deserialize)]
struct PipelineReq {
    project_id: Uuid,
    #[serde(flatten)]
    input: AdPipelineInput,
    #[serde(default)]
    confirmed: bool,
    #[serde(default)]
    idempotency_key: Option<String>,
}

async fn validate_pipeline(st: &AppState, u: &AuthUser, p: &PipelineReq) -> ApiResult<()> {
    check_owned(st, u.owner, "projects", &[p.project_id]).await?;
    if let Err(e) = p.input.brief.validate() {
        return Err(ApiError::invalid(e.join(" ; ")));
    }
    let i = &p.input;
    let assets: Vec<Uuid> = [i.avatar_image_asset_id, i.product_image_asset_id, i.music_asset_id, i.logo_asset_id].into_iter().flatten().collect();
    check_owned(st, u.owner, "assets", &assets).await?;
    if let Some(a) = i.actor_id {
        check_owned(st, u.owner, "actors", &[a]).await?;
    }
    if let Some(v) = i.voice_ref {
        check_owned(st, u.owner, "voices", &[v]).await?;
    }
    if let Some(s) = i.script_id {
        check_owned(st, u.owner, "scripts", &[s]).await?;
    }
    if let Some(v) = i.variant_id {
        check_owned(st, u.owner, "ad_variants", &[v]).await?;
    }
    if i.avatar_image_asset_id.is_none() && i.actor_id.is_none() {
        return Err(ApiError::invalid("choisissez un acteur récurrent ou une photo d'avatar"));
    }
    Ok(())
}

async fn estimate(State(st): State<AppState>, u: AuthUser, Json(p): Json<PipelineReq>) -> ApiResult<Json<Value>> {
    validate_pipeline(&st, &u, &p).await?;
    let (total, steps) = pipeline::estimate(&st.ctx, u.owner, Some(p.project_id), &p.input).await?;
    Ok(Json(json!({"estimate_micros": total, "currency": st.ctx.cfg.reference_currency, "steps": steps})))
}

pub async fn pipeline_job(st: &AppState, u: &AuthUser, project: Uuid, input: AdPipelineInput, confirmed: bool, idem: Option<String>) -> ApiResult<NewJob> {
    let (total, _) = pipeline::estimate(&st.ctx, u.owner, Some(project), &input).await?;
    let mut nj = NewJob::new(u.owner, JobKind::Pipeline, json!({"pipeline": input}));
    nj.project = Some(project);
    nj.estimate_override = Some(total);
    nj.confirmed = confirmed;
    nj.idempotency_key = idem;
    nj.max_attempts = 1;
    Ok(nj)
}

async fn start(State(st): State<AppState>, u: AuthUser, Json(p): Json<PipelineReq>) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_write()?;
    validate_pipeline(&st, &u, &p).await?;
    let nj = pipeline_job(&st, &u, p.project_id, p.input, p.confirmed, p.idempotency_key).await?;
    submit(&st, &u, nj).await
}

#[derive(Deserialize)]
struct RenderReq {
    #[serde(default)]
    aspect: Option<String>,
    #[serde(default)]
    quality: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

async fn render_edit(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(r): Json<RenderReq>) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_write()?;
    let e = crate::crud::fetch(&st, u.owner, "edits", id).await?.ok_or_else(|| ApiError::not_found("montage"))?;
    let project: Option<Uuid> = serde_json::from_value(e["project_id"].clone()).ok();
    let input = json!({"edit_id": id, "aspect": r.aspect, "quality": r.quality, "name": r.name.or_else(|| e["name"].as_str().map(String::from))});
    let ri: studio_jobs::render_job::RenderInput = serde_json::from_value(input.clone())?;
    studio_jobs::render_job::resolve_timeline(&st.ctx, u.owner, &ri).await?;
    let mut nj = NewJob::new(u.owner, JobKind::Render, input);
    nj.project = project;
    nj.estimate_override = Some(0);
    nj.priority = 1;
    submit(&st, &u, nj).await
}

#[derive(Deserialize)]
struct RendersQ {
    project_id: Option<Uuid>,
    limit: Option<i64>,
}

async fn list_renders(State(st): State<AppState>, u: AuthUser, Query(q): Query<RendersQ>) -> ApiResult<Json<Value>> {
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(r) - 'timeline' || jsonb_build_object('asset', jsonb_build_object('id', a.id, 'name', a.name, 'maturity', a.maturity, 'duration_ms', a.duration_ms, 'width', a.width, 'height', a.height, 'size_bytes', a.size_bytes))
         FROM renders r LEFT JOIN assets a ON a.id = r.output_asset_id WHERE r.owner_id = $1 AND ($2::uuid IS NULL OR r.project_id = $2) ORDER BY r.created_at DESC LIMIT $3",
    )
    .bind(u.owner)
    .bind(q.project_id)
    .bind(q.limit.unwrap_or(100).clamp(1, 500))
    .fetch_all(&st.ctx.db)
    .await?;
    Ok(Json(json!({"items": rows})))
}

async fn get_render(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    crate::crud::fetch(&st, u.owner, "renders", id).await?.map(Json).ok_or_else(|| ApiError::not_found("rendu"))
}

/// Validation humaine d'un rendu (préalable à toute publication).
async fn approve_render(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    u.require_write()?;
    let r: Option<Value> =
        sqlx::query_scalar("UPDATE renders SET approved_at = COALESCE(approved_at, now()) WHERE id = $1 AND owner_id = $2 RETURNING to_jsonb(renders.*) - 'timeline'")
            .bind(id)
            .bind(u.owner)
            .fetch_optional(&st.ctx.db)
            .await?;
    let r = r.ok_or_else(|| ApiError::not_found("rendu"))?;
    audit(&st.ctx.db, Some(u.user_id), "render.approve", Some(("render", id.to_string())), "success", u.ip.as_deref(), json!({})).await;
    Ok(Json(r))
}

#[derive(Deserialize)]
struct ReframeReq {
    aspect: String,
    #[serde(default)]
    quality: Option<String>,
}

/// Variation de cadrage (AU-05) : nouveau rendu du même montage dans un autre ratio.
async fn reframe(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(r): Json<ReframeReq>) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_write()?;
    let row: Option<(Value, Option<Uuid>)> =
        sqlx::query_as("SELECT timeline, project_id FROM renders WHERE id = $1 AND owner_id = $2").bind(id).bind(u.owner).fetch_optional(&st.ctx.db).await?;
    let (tl, project) = row.ok_or_else(|| ApiError::not_found("rendu"))?;
    let input = json!({"timeline": tl, "aspect": r.aspect, "quality": r.quality, "name": format!("Recadrage {}", r.aspect)});
    let ri: studio_jobs::render_job::RenderInput = serde_json::from_value(input.clone())?;
    studio_jobs::render_job::resolve_timeline(&st.ctx, u.owner, &ri).await?;
    let mut nj = NewJob::new(u.owner, JobKind::Render, input);
    nj.project = project;
    nj.estimate_override = Some(0);
    submit(&st, &u, nj).await
}

// ------------------------------------------------------------------ variantes A/B

#[derive(Deserialize)]
struct VariantsReq {
    /// Gabarits à produire (ugc, facebook_feed, tiktok, reels, shorts, affiliate).
    templates: Vec<String>,
    #[serde(default)]
    angles: Vec<String>,
    #[serde(default)]
    actor_id: Option<Uuid>,
    #[serde(default)]
    avatar_image_asset_id: Option<Uuid>,
    #[serde(default)]
    product_image_asset_id: Option<Uuid>,
    #[serde(default)]
    voice_ref: Option<Uuid>,
    #[serde(default)]
    broll: bool,
    #[serde(default)]
    duration_s: Option<u32>,
    #[serde(default)]
    confirmed: bool,
}

/// Génère un lot de variantes (une chaîne complète par variante), étiquetées A, B, C…
async fn generate_variants(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(r): Json<VariantsReq>) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_write()?;
    let c = crate::crud::fetch(&st, u.owner, "campaigns", id).await?.ok_or_else(|| ApiError::not_found("campagne"))?;
    let project: Uuid = serde_json::from_value(c["project_id"].clone()).map_err(|_| ApiError::invalid("associez d'abord un projet à la campagne"))?;
    if r.templates.is_empty() || r.templates.len() > 6 {
        return Err(ApiError::invalid("1 à 6 gabarits"));
    }
    for t in &r.templates {
        AdTemplate::parse(t).ok_or_else(|| ApiError::invalid(format!("gabarit inconnu : {t}")))?;
    }
    if r.avatar_image_asset_id.is_none() && r.actor_id.is_none() {
        return Err(ApiError::invalid("choisissez un acteur récurrent ou une photo d'avatar"));
    }
    check_owned(&st, u.owner, "assets", &[r.avatar_image_asset_id, r.product_image_asset_id].into_iter().flatten().collect::<Vec<_>>()).await?;
    if let Some(a) = r.actor_id {
        check_owned(&st, u.owner, "actors", &[a]).await?;
    }
    let (brand, product): (Option<String>, Option<(String, String, Vec<String>)>) = (
        match c["brand_id"].as_str() {
            Some(b) => sqlx::query_scalar("SELECT name FROM brands WHERE id = $1::uuid AND owner_id = $2").bind(b).bind(u.owner).fetch_optional(&st.ctx.db).await?,
            None => None,
        },
        match c["product_id"].as_str() {
            Some(p) => {
                sqlx::query_as("SELECT name, description, benefits FROM products WHERE id = $1::uuid AND owner_id = $2").bind(p).bind(u.owner).fetch_optional(&st.ctx.db).await?
            }
            None => None,
        },
    );
    let existing: i64 = sqlx::query_scalar("SELECT count(*) FROM ad_variants WHERE campaign_id = $1").bind(id).fetch_one(&st.ctx.db).await?;
    let mut out = vec![];
    let mut total_estimate = 0i64;
    for (i, t) in r.templates.iter().enumerate() {
        let label = ((b'A' + ((existing as usize + i) % 26) as u8) as char).to_string();
        let angle = r.angles.get(i).cloned().unwrap_or_default();
        let brief = studio_domain::brief::Brief {
            brand: brand.clone().unwrap_or_default(),
            product: product.as_ref().map(|p| p.0.clone()).unwrap_or_else(|| c["name"].as_str().unwrap_or_default().to_owned()),
            audience: c["audience"].as_str().unwrap_or_default().to_owned(),
            template: Some(t.clone()),
            duration_s: r.duration_s,
            benefits: product.as_ref().map(|p| p.2.clone()).unwrap_or_default(),
            offer: c["offer"].as_str().unwrap_or_default().to_owned(),
            angle: angle.clone(),
            affiliate: c["is_affiliate"].as_bool().unwrap_or(false),
            ..Default::default()
        };
        let variant: Uuid = sqlx::query_scalar(
            "INSERT INTO ad_variants (owner_id, campaign_id, label, template, angle, audience, format, status) VALUES ($1,$2,$3,$4,$5,$6,$7,'producing') RETURNING id",
        )
        .bind(u.owner)
        .bind(id)
        .bind(&label)
        .bind(t)
        .bind(&angle)
        .bind(&brief.audience)
        .bind(AdTemplate::parse(t).map(|x| x.platform().preset().aspect).unwrap_or("9:16"))
        .fetch_one(&st.ctx.db)
        .await?;
        let input = AdPipelineInput {
            brief,
            variant_hint: Some(format!("variante {label} – angle : {angle}")),
            actor_id: r.actor_id,
            voice_ref: r.voice_ref,
            avatar_image_asset_id: r.avatar_image_asset_id,
            product_image_asset_id: r.product_image_asset_id,
            broll: r.broll,
            ai_label: true,
            subtitles: true,
            name: Some(format!("{} – variante {label}", c["name"].as_str().unwrap_or("Campagne"))),
            variant_id: Some(variant),
            ..Default::default()
        };
        let nj = pipeline_job(&st, &u, project, input, r.confirmed, Some(format!("variant-{variant}"))).await?;
        total_estimate += nj.estimate_override.unwrap_or(0);
        let created = studio_jobs::service::create(&st.ctx, nj).await?;
        sqlx::query("UPDATE ad_variants SET job_id = $2 WHERE id = $1").bind(variant).bind(created.job.id).execute(&st.ctx.db).await?;
        out.push(json!({"variant_id": variant, "label": label, "template": t, "job": created.job, "needs_confirmation": created.needs_confirmation}));
    }
    audit(
        &st.ctx.db,
        Some(u.user_id),
        "campaign.generate_variants",
        Some(("campaign", id.to_string())),
        "success",
        u.ip.as_deref(),
        json!({"count": out.len(), "estimate": total_estimate}),
    )
    .await;
    Ok((StatusCode::ACCEPTED, Json(json!({"items": out, "estimate_micros": total_estimate}))))
}

/// Rapport A/B (AU-04) : mesures organiques, payantes et qualité intrinsèque séparées.
async fn ab_report(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    crate::crud::fetch(&st, u.owner, "campaigns", id).await?.ok_or_else(|| ApiError::not_found("campagne"))?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('variant_id', v.id, 'label', v.label, 'template', v.template, 'angle', v.angle, 'status', v.status, 'render_id', v.render_id,
            'measures', COALESCE((SELECT jsonb_object_agg(measure_type, agg) FROM (
                SELECT m.measure_type, jsonb_build_object('impressions', sum(m.impressions), 'views', sum(m.views), 'clicks', sum(m.clicks), 'conversions', sum(m.conversions),
                    'spend_micros', sum(m.spend_micros), 'watch_time_ms', sum(m.watch_time_ms),
                    'ctr', CASE WHEN sum(m.impressions) > 0 THEN sum(m.clicks)::float / sum(m.impressions) END,
                    'cvr', CASE WHEN sum(m.clicks) > 0 THEN sum(m.conversions)::float / sum(m.clicks) END,
                    'cpa_micros', CASE WHEN sum(m.conversions) > 0 THEN sum(m.spend_micros) / sum(m.conversions) END) AS agg
                FROM performance_metrics m LEFT JOIN publications p ON p.id = m.publication_id
                WHERE m.owner_id = $2 AND (m.variant_id = v.id OR p.variant_id = v.id) GROUP BY m.measure_type) x), '{}'::jsonb),
            'production_cost_micros', COALESCE((SELECT sum(l.reference_micros) FROM cost_ledger l JOIN jobs j ON j.id = l.job_id
                WHERE l.entry_type IN ('actual','pending_confirmation') AND (j.id = v.job_id OR j.parent_id = v.job_id)), 0))
         FROM ad_variants v WHERE v.campaign_id = $1 AND v.owner_id = $2 ORDER BY v.label",
    )
    .bind(id)
    .bind(u.owner)
    .fetch_all(&st.ctx.db)
    .await?;
    Ok(Json(json!({"items": rows, "note": "Les mesures organiques, payantes et de qualité intrinsèque ne sont jamais additionnées entre elles."})))
}

// ------------------------------------------------------------------ publications

#[derive(Deserialize)]
struct ApproveReq {
    rights_checked: bool,
}

async fn approve_pub(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(a): Json<ApproveReq>) -> ApiResult<Json<Value>> {
    u.require_write()?;
    let p = publish::approve(&st.ctx, u.owner, id, a.rights_checked).await?;
    audit(&st.ctx.db, Some(u.user_id), "publication.approve", Some(("publication", id.to_string())), "success", u.ip.as_deref(), json!({"platform": p.platform})).await;
    Ok(Json(serde_json::to_value(p)?))
}

#[derive(Deserialize)]
struct ScheduleReq {
    at: chrono::DateTime<chrono::Utc>,
}

async fn schedule_pub(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(s): Json<ScheduleReq>) -> ApiResult<Json<Value>> {
    u.require_write()?;
    let p = publish::schedule(&st.ctx, u.owner, id, s.at).await?;
    audit(&st.ctx.db, Some(u.user_id), "publication.schedule", Some(("publication", id.to_string())), "success", u.ip.as_deref(), json!({"at": s.at})).await;
    Ok(Json(serde_json::to_value(p)?))
}

async fn cancel_pub(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    u.require_write()?;
    let r: Option<Value> = sqlx::query_scalar(
        "UPDATE publications SET status = 'canceled', updated_at = now() WHERE id = $1 AND owner_id = $2 AND status IN ('draft','approved','scheduled','failed') RETURNING to_jsonb(publications.*)",
    )
    .bind(id)
    .bind(u.owner)
    .fetch_optional(&st.ctx.db)
    .await?;
    r.map(Json).ok_or_else(|| ApiError::conflict("publication introuvable ou déjà publiée"))
}

/// Export manuel (seul connecteur actif sans API officielle) : lien de téléchargement
/// temporaire de la vidéo, légende et mentions prêtes à copier.
async fn export_pub(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    u.require_write()?;
    let p = publish::get(&st.ctx.db, u.owner, id).await?;
    if !matches!(p.status.as_str(), "approved" | "scheduled" | "exported") {
        return Err(ApiError::conflict("approuvez la publication (droits vérifiés) avant l'export"));
    }
    let asset: Option<(Uuid,)> = sqlx::query_as("SELECT output_asset_id FROM renders WHERE id = $1 AND owner_id = $2 AND output_asset_id IS NOT NULL")
        .bind(p.render_id)
        .bind(u.owner)
        .fetch_optional(&st.ctx.db)
        .await?;
    let a = studio_jobs::assets::get_owned(&st.ctx.db, asset.ok_or_else(|| ApiError::not_found("rendu"))?.0, u.owner).await?;
    let mut caption = p.caption.clone();
    if p.affiliate_disclosure && !caption.to_lowercase().contains("affili") {
        caption.push_str("\n\nLien affilié : je peux toucher une commission.");
    }
    if p.ai_disclosure && !caption.to_lowercase().contains("ia") {
        caption.push_str("\nContenu créé avec l'aide de l'IA.");
    }
    let ttl = std::time::Duration::from_secs(24 * 3600);
    let (exp, sig) = st.ctx.signer.sign("public-get", &a.storage_key, ttl);
    sqlx::query("UPDATE publications SET status = 'exported', updated_at = now() WHERE id = $1").bind(id).execute(&st.ctx.db).await?;
    audit(&st.ctx.db, Some(u.user_id), "publication.export", Some(("publication", id.to_string())), "success", u.ip.as_deref(), json!({"platform": p.platform})).await;
    Ok(Json(json!({
        "download_url": format!("/api/v1/public/media/{}?exp={exp}&sig={sig}", a.storage_key),
        "file_name": a.name,
        "caption": caption,
        "platform": p.platform,
        "simulated": a.maturity == "simulated",
        "instructions": "Téléversez le fichier sur la plateforme puis collez la légende. Aucune publication n'est effectuée automatiquement.",
    })))
}
