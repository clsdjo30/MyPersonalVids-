//! Module contenu (MC) et personnages/voix (MP, MA) : scripts versionnés, génération de
//! scripts / accroches / contenus, acteurs récurrents (références, cohérence), voix.

use crate::auth::AuthUser;
use crate::crud::check_owned;
use crate::error::{ApiError, ApiResult};
use crate::routes::jobs::{JobRequest, build_job, submit};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use studio_domain::brief::Brief;
use studio_domain::selection::SelectionMode;
use studio_jobs::content::{self, GeneratedScript, SCRIPT_COLS, ScriptRow};
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/scripts", get(list_scripts).post(create_script))
        .route("/scripts/{id}", get(get_script))
        .route("/scripts/{id}/versions", get(versions))
        .route("/scripts/generate", post(generate_script))
        .route("/hooks/generate", post(generate_hooks))
        .route("/content/generate", post(generate_content))
        .route("/briefs/validate", post(validate_brief))
        .route("/actors/{id}/references", get(actor_refs).post(add_ref))
        .route("/actors/{id}/references/{asset_id}", delete(remove_ref))
        .route("/actors/{id}/generate-reference", post(generate_ref))
        .route("/actors/{id}/new-version", post(actor_version))
        .route("/voices/clone", post(clone_voice))
        .route("/voices/{id}/preview", post(preview_voice))
}

#[derive(Deserialize)]
struct ScriptsQ {
    project_id: Option<Uuid>,
    lineage_id: Option<Uuid>,
    limit: Option<i64>,
}

async fn list_scripts(State(st): State<AppState>, u: AuthUser, Query(q): Query<ScriptsQ>) -> ApiResult<Json<Value>> {
    // Dernière version de chaque lignée, sauf si une lignée précise est demandée.
    let sql = format!(
        "SELECT {SCRIPT_COLS} FROM scripts s WHERE owner_id = $1 AND ($2::uuid IS NULL OR project_id = $2) AND ($3::uuid IS NULL OR lineage_id = $3)
           AND ($3::uuid IS NOT NULL OR version = (SELECT max(version) FROM scripts x WHERE x.lineage_id = s.lineage_id))
         ORDER BY created_at DESC LIMIT $4"
    );
    let rows: Vec<ScriptRow> =
        sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(u.owner).bind(q.project_id).bind(q.lineage_id).bind(q.limit.unwrap_or(100).clamp(1, 500)).fetch_all(&st.ctx.db).await?;
    Ok(Json(json!({"items": rows})))
}

async fn get_script(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    let s = content::get_script(&st.ctx.db, u.owner, id).await?;
    Ok(Json(json!({"script": s, "spoken_text": s.spoken_text()})))
}

async fn versions(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    let s = content::get_script(&st.ctx.db, u.owner, id).await?;
    let rows: Vec<ScriptRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {SCRIPT_COLS} FROM scripts WHERE lineage_id = $1 AND owner_id = $2 ORDER BY version DESC")))
        .bind(s.lineage_id)
        .bind(u.owner)
        .fetch_all(&st.ctx.db)
        .await?;
    Ok(Json(json!({"items": rows})))
}

#[derive(Deserialize)]
struct NewScript {
    project_id: Uuid,
    /// Nouvelle version d'une lignée existante (édition manuelle).
    lineage_id: Option<Uuid>,
    #[serde(flatten)]
    script: GeneratedScript,
    #[serde(default)]
    brief: Option<Brief>,
}

async fn create_script(State(st): State<AppState>, u: AuthUser, Json(n): Json<NewScript>) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_write()?;
    check_owned(&st, u.owner, "projects", &[n.project_id]).await?;
    if let Some(l) = n.lineage_id {
        let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM scripts WHERE lineage_id = $1 AND owner_id = $2)").bind(l).bind(u.owner).fetch_one(&st.ctx.db).await?;
        if !ok {
            return Err(ApiError::not_found("script"));
        }
    }
    if n.script.hook.trim().is_empty() && n.script.body.trim().is_empty() {
        return Err(ApiError::invalid("script vide"));
    }
    let brief = n.brief.unwrap_or_default();
    let mut s = n.script;
    content::enforce_disclosure(&mut s, brief.affiliate || brief.template.as_deref() == Some("affiliate"));
    let row = content::save_script(&st.ctx.db, u.owner, n.project_id, n.lineage_id, &s, &brief, "manual", None).await?;
    Ok((StatusCode::CREATED, Json(json!({"script": row}))))
}

async fn validate_brief(Json(b): Json<Brief>) -> Json<Value> {
    match b.validate() {
        Ok(()) => Json(json!({"valid": true, "target_words": b.target_words()})),
        Err(errors) => Json(json!({"valid": false, "errors": errors})),
    }
}

#[derive(Deserialize)]
struct GenReq {
    project_id: Option<Uuid>,
    brief: Brief,
    #[serde(default)]
    lineage_id: Option<Uuid>,
    #[serde(default)]
    variant_hint: Option<String>,
    #[serde(default)]
    count: Option<u32>,
    /// Type de contenu (`caption`, `description`, `calendar`, `ab_ideas`…) pour `/content/generate`.
    #[serde(default)]
    content_type: Option<String>,
    #[serde(default)]
    instructions: Option<String>,
    #[serde(default)]
    model_id: Option<Uuid>,
    #[serde(default)]
    mode: Option<SelectionMode>,
    #[serde(default)]
    confirmed: bool,
}

async fn gen_job(st: &AppState, u: &AuthUser, kind: &str, g: GenReq, extra: Value) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_write()?;
    if let Err(e) = g.brief.validate() {
        return Err(ApiError::invalid(e.join(" ; ")));
    }
    let mut input = json!({"brief": g.brief, "lineage_id": g.lineage_id, "variant_hint": g.variant_hint, "hooks_count": g.count, "content_type": g.content_type, "prompt": g.instructions, "json_output": true});
    if let (Value::Object(a), Value::Object(b)) = (&mut input, extra) {
        a.extend(b);
    }
    let r = JobRequest {
        kind: kind.into(),
        input,
        constraints: None,
        mode: g.mode,
        model_id: g.model_id,
        project_id: g.project_id,
        priority: Some(2),
        confirmed: g.confirmed,
        idempotency_key: None,
    };
    let nj = build_job(st, u, r, None).await?;
    submit(st, u, nj).await
}

async fn generate_script(State(st): State<AppState>, u: AuthUser, Json(g): Json<GenReq>) -> ApiResult<(StatusCode, Json<Value>)> {
    if g.project_id.is_none() {
        return Err(ApiError::invalid("project_id requis pour enregistrer le script"));
    }
    gen_job(&st, &u, "script_generate", g, json!({})).await
}

async fn generate_hooks(State(st): State<AppState>, u: AuthUser, Json(g): Json<GenReq>) -> ApiResult<(StatusCode, Json<Value>)> {
    gen_job(&st, &u, "hooks_generate", g, json!({})).await
}

async fn generate_content(State(st): State<AppState>, u: AuthUser, Json(g): Json<GenReq>) -> ApiResult<(StatusCode, Json<Value>)> {
    if g.content_type.is_none() {
        return Err(ApiError::invalid("content_type requis"));
    }
    gen_job(&st, &u, "content_generate", g, json!({})).await
}

// ------------------------------------------------------------------ acteurs

async fn actor_owned(st: &AppState, owner: Uuid, id: Uuid) -> ApiResult<Value> {
    crate::crud::fetch(st, owner, "actors", id).await?.ok_or_else(|| ApiError::not_found("acteur"))
}

async fn actor_refs(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    actor_owned(&st, u.owner, id).await?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('asset_id', r.asset_id, 'view', r.view, 'is_primary', r.is_primary, 'name', a.name, 'mime', a.mime, 'maturity', a.maturity, 'created_at', r.created_at)
         FROM actor_references r JOIN assets a ON a.id = r.asset_id AND a.deleted_at IS NULL WHERE r.actor_id = $1 ORDER BY r.is_primary DESC, r.created_at",
    )
    .bind(id)
    .fetch_all(&st.ctx.db)
    .await?;
    Ok(Json(json!({"items": rows})))
}

#[derive(Deserialize)]
struct AddRef {
    asset_id: Uuid,
    #[serde(default)]
    view: Option<String>,
    #[serde(default)]
    is_primary: bool,
}

async fn add_ref(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(r): Json<AddRef>) -> ApiResult<StatusCode> {
    u.require_write()?;
    actor_owned(&st, u.owner, id).await?;
    let a = studio_jobs::assets::get_owned(&st.ctx.db, r.asset_id, u.owner).await?;
    if a.kind != "image" {
        return Err(ApiError::invalid("une référence d'acteur doit être une image"));
    }
    let view = r.view.unwrap_or_else(|| "face".into());
    if !["face", "profile", "three_quarter", "full_body", "other"].contains(&view.as_str()) {
        return Err(ApiError::invalid("vue inconnue"));
    }
    let mut tx = st.ctx.db.begin().await?;
    if r.is_primary {
        sqlx::query("UPDATE actor_references SET is_primary = false WHERE actor_id = $1").bind(id).execute(&mut *tx).await?;
    }
    sqlx::query(
        "INSERT INTO actor_references (actor_id, asset_id, view, is_primary) VALUES ($1,$2,$3, $4 OR NOT EXISTS (SELECT 1 FROM actor_references WHERE actor_id = $1))
         ON CONFLICT (actor_id, asset_id) DO UPDATE SET view = EXCLUDED.view, is_primary = EXCLUDED.is_primary",
    )
    .bind(id)
    .bind(r.asset_id)
    .bind(view)
    .bind(r.is_primary)
    .execute(&mut *tx)
    .await?;
    // Une référence durable n'expire jamais.
    sqlx::query("UPDATE assets SET retention = 'keep', expires_at = NULL WHERE id = $1").bind(r.asset_id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_ref(State(st): State<AppState>, u: AuthUser, Path((id, asset)): Path<(Uuid, Uuid)>) -> ApiResult<StatusCode> {
    u.require_write()?;
    actor_owned(&st, u.owner, id).await?;
    sqlx::query("DELETE FROM actor_references WHERE actor_id = $1 AND asset_id = $2").bind(id).bind(asset).execute(&st.ctx.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct GenRef {
    #[serde(default)]
    view: Option<String>,
    #[serde(default)]
    scene: Option<String>,
    #[serde(default)]
    model_id: Option<Uuid>,
    #[serde(default)]
    confirmed: bool,
    #[serde(default)]
    count: Option<u32>,
}

/// Génère une image de référence cohérente (identité, seed, références existantes).
async fn generate_ref(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(g): Json<GenRef>) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_write()?;
    let a = actor_owned(&st, u.owner, id).await?;
    if a["consent_status"] == "revoked" {
        return Err(ApiError::conflict("consentement révoqué : cet acteur ne peut plus être utilisé"));
    }
    let view = g.view.unwrap_or_else(|| "face".into());
    let input = json!({"actor_id": id, "reference_view": view, "prompt": g.scene, "output_name": format!("{} – {view}", a["name"].as_str().unwrap_or("acteur")), "extra": {"count": g.count.unwrap_or(1).clamp(1, 4)}});
    let r = JobRequest {
        kind: "actor_image".into(),
        input,
        constraints: None,
        mode: None,
        model_id: g.model_id,
        project_id: None,
        priority: Some(1),
        confirmed: g.confirmed,
        idempotency_key: None,
    };
    let nj = build_job(&st, &u, r, None).await?;
    submit(&st, &u, nj).await
}

/// Nouvelle version d'un acteur (modification de l'identité) : l'ancienne reste consultable.
async fn actor_version(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_write()?;
    actor_owned(&st, u.owner, id).await?;
    let mut tx = st.ctx.db.begin().await?;
    let new: Value = sqlx::query_scalar(
        "INSERT INTO actors (owner_id, name, description, persona, traits, identity_prompt, negative_prompt, seed, default_voice_id, kind, consent_status, consent_asset_id, rights_notes, version)
         SELECT owner_id, name, description, persona, traits || jsonb_build_object('previous_version_id', id), identity_prompt, negative_prompt, seed, default_voice_id, kind, consent_status, consent_asset_id, rights_notes, version + 1
         FROM actors WHERE id = $1 AND owner_id = $2 RETURNING to_jsonb(actors.*)",
    )
    .bind(id)
    .bind(u.owner)
    .fetch_one(&mut *tx)
    .await?;
    let nid: Uuid = serde_json::from_value(new["id"].clone())?;
    sqlx::query("INSERT INTO actor_references (actor_id, asset_id, view, is_primary) SELECT $2, asset_id, view, is_primary FROM actor_references WHERE actor_id = $1")
        .bind(id)
        .bind(nid)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(new)))
}

// ------------------------------------------------------------------ voix

#[derive(Deserialize)]
struct CloneReq {
    name: String,
    sample_asset_id: Uuid,
    consent_asset_id: Uuid,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    model_id: Option<Uuid>,
    #[serde(default)]
    confirmed: bool,
    /// Confirmation explicite que la personne enregistrée a autorisé le clonage (SE-11).
    #[serde(default)]
    consent_confirmed: bool,
}

async fn clone_voice(State(st): State<AppState>, u: AuthUser, Json(c): Json<CloneReq>) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_write()?;
    if !c.consent_confirmed {
        return Err(ApiError::invalid("confirmez que la personne enregistrée a donné son consentement au clonage"));
    }
    let sample = studio_jobs::assets::get_owned(&st.ctx.db, c.sample_asset_id, u.owner).await?;
    if sample.kind != "audio" && sample.kind != "video" {
        return Err(ApiError::invalid("l'échantillon doit être un fichier audio"));
    }
    studio_jobs::assets::get_owned(&st.ctx.db, c.consent_asset_id, u.owner).await?;
    for id in [c.sample_asset_id, c.consent_asset_id] {
        sqlx::query("UPDATE assets SET retention = 'keep', expires_at = NULL WHERE id = $1").bind(id).execute(&st.ctx.db).await?;
    }
    let input = json!({"audio_asset_id": c.sample_asset_id, "consent_asset_id": c.consent_asset_id, "voice_name": c.name, "language": c.language.unwrap_or_else(|| "fr".into())});
    let r = JobRequest {
        kind: "voice_clone".into(),
        input,
        constraints: None,
        mode: None,
        model_id: c.model_id,
        project_id: None,
        priority: Some(1),
        confirmed: c.confirmed,
        idempotency_key: None,
    };
    let nj = build_job(&st, &u, r, None).await?;
    submit(&st, &u, nj).await
}

#[derive(Deserialize)]
struct PreviewReq {
    text: String,
    #[serde(default)]
    speed: Option<f32>,
    #[serde(default)]
    emotion: Option<String>,
    #[serde(default)]
    confirmed: bool,
}

async fn preview_voice(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(p): Json<PreviewReq>) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_write()?;
    let v = crate::crud::fetch(&st, u.owner, "voices", id).await?.ok_or_else(|| ApiError::not_found("voix"))?;
    if v["consent_status"] == "revoked" {
        return Err(ApiError::conflict("consentement révoqué"));
    }
    let text: String = p.text.chars().take(500).collect();
    let input = json!({"text": text, "voice_ref": id, "speed": p.speed, "emotion": p.emotion, "retention": "draft", "language": v["language"]});
    let r =
        JobRequest { kind: "tts".into(), input, constraints: None, mode: None, model_id: None, project_id: None, priority: Some(3), confirmed: p.confirmed, idempotency_key: None };
    let nj = build_job(&st, &u, r, None).await?;
    submit(&st, &u, nj).await
}
