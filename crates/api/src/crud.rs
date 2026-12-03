//! CRUD générique pour les ressources simples (marques, produits, projets, acteurs…).
//!
//! Les colonnes modifiables sont listées statiquement (aucun nom de colonne ne vient de la
//! requête) ; les valeurs sont converties par PostgreSQL via `jsonb_populate_record`, ce qui
//! garantit le typage. Chaque requête filtre par propriétaire (ADR-010, T01) et les clés
//! étrangères vers des ressources possédées sont vérifiées.

use crate::auth::{AuthUser, audit};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use uuid::Uuid;

pub type Validator = fn(&Map<String, Value>, bool) -> Result<(), String>;

pub struct Resource {
    pub path: &'static str,
    pub table: &'static str,
    pub label: &'static str,
    pub writable: &'static [&'static str],
    pub required: &'static [&'static str],
    /// (colonne, table possédée) ; une colonne `uuid[]` est vérifiée élément par élément.
    pub owned_fks: &'static [(&'static str, &'static str)],
    pub array_fks: &'static [&'static str],
    pub filters: &'static [&'static str],
    pub search: Option<&'static str>,
    pub order: &'static str,
    pub has_updated_at: bool,
    pub admin_write: bool,
    /// Condition SQL statique supplémentaire pour la modification (ex. `status = 'draft'`).
    pub editable_when: Option<&'static str>,
    pub validate: Option<Validator>,
}

#[derive(Deserialize)]
pub struct ListQ {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub q: Option<String>,
    #[serde(flatten)]
    pub rest: HashMap<String, String>,
}

pub fn router(res: &'static Resource) -> Router<AppState> {
    let item = format!("{}/{{id}}", res.path);
    Router::new()
        .route(
            res.path,
            get(move |st: State<AppState>, u: AuthUser, q: Query<ListQ>| list(st, u, q, res)).post(move |st: State<AppState>, u: AuthUser, b: Json<Value>| create(st, u, b, res)),
        )
        .route(
            &item,
            get(move |st: State<AppState>, u: AuthUser, p: Path<Uuid>| get_one(st, u, p, res))
                .patch(move |st: State<AppState>, u: AuthUser, p: Path<Uuid>, b: Json<Value>| update(st, u, p, b, res))
                .delete(move |st: State<AppState>, u: AuthUser, p: Path<Uuid>| remove(st, u, p, res)),
        )
}

fn body_map(v: Value) -> ApiResult<Map<String, Value>> {
    match v {
        Value::Object(m) => Ok(m),
        _ => Err(ApiError::invalid("objet JSON attendu")),
    }
}

fn check_keys(res: &Resource, m: &Map<String, Value>) -> ApiResult<()> {
    if let Some(k) = m.keys().find(|k| !res.writable.contains(&k.as_str())) {
        return Err(ApiError::invalid(format!("champ non modifiable ou inconnu : {k}")));
    }
    Ok(())
}

pub async fn check_owned(st: &AppState, owner: Uuid, table: &str, ids: &[Uuid]) -> ApiResult<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let extra = if table == "assets" { " AND deleted_at IS NULL" } else { "" };
    let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(DISTINCT id) FROM {table} WHERE id = ANY($1) AND owner_id = $2{extra}")))
        .bind(ids)
        .bind(owner)
        .fetch_one(&st.ctx.db)
        .await?;
    let mut uniq = ids.to_vec();
    uniq.sort();
    uniq.dedup();
    if n as usize != uniq.len() { Err(ApiError::invalid(format!("référence invalide ({table})"))) } else { Ok(()) }
}

async fn check_fks(st: &AppState, owner: Uuid, res: &Resource, m: &Map<String, Value>) -> ApiResult<()> {
    for (col, table) in res.owned_fks {
        let Some(v) = m.get(*col) else { continue };
        let ids: Vec<Uuid> = if res.array_fks.contains(col) {
            serde_json::from_value(v.clone()).map_err(|_| ApiError::invalid(format!("{col} : liste d'identifiants attendue")))?
        } else if v.is_null() {
            vec![]
        } else {
            vec![serde_json::from_value(v.clone()).map_err(|_| ApiError::invalid(format!("{col} : identifiant attendu")))?]
        };
        check_owned(st, owner, table, &ids).await?;
    }
    Ok(())
}

async fn list(State(st): State<AppState>, u: AuthUser, Query(q): Query<ListQ>, res: &'static Resource) -> ApiResult<Json<Value>> {
    let mut filter = Map::new();
    let mut conds = String::new();
    for (k, v) in &q.rest {
        if let Some(col) = res.filters.iter().find(|c| **c == k.as_str()) {
            filter.insert((*col).to_owned(), Value::String(v.clone()));
            conds.push_str(&format!(" AND t.{col} = f.{col}"));
        }
    }
    match (res.search, q.q.as_ref()) {
        (Some(col), Some(_)) => conds.push_str(&format!(" AND t.{col} ILIKE '%' || $3 || '%'")),
        _ => conds.push_str(" AND $3::text IS NOT NULL"),
    }
    let sql = format!(
        "SELECT to_jsonb(t) FROM {table} t, jsonb_populate_record(NULL::{table}, $2) f WHERE t.owner_id = $1{conds} ORDER BY {order} LIMIT $4 OFFSET $5",
        table = res.table,
        order = res.order
    );
    let rows: Vec<Value> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(u.owner)
        .bind(Value::Object(filter))
        .bind(q.q.clone().unwrap_or_default().replace(['%', '_'], ""))
        .bind(q.limit.unwrap_or(100).clamp(1, 500))
        .bind(q.offset.unwrap_or(0).max(0))
        .fetch_all(&st.ctx.db)
        .await
        .map_err(|e| match e {
            sqlx::Error::Database(d) if d.code().as_deref() == Some("22P02") => ApiError::invalid("filtre invalide"),
            e => e.into(),
        })?;
    Ok(Json(json!({"items": rows})))
}

pub async fn fetch(st: &AppState, owner: Uuid, table: &str, id: Uuid) -> ApiResult<Option<Value>> {
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT to_jsonb(t) FROM {table} t WHERE t.id = $1 AND t.owner_id = $2")))
        .bind(id)
        .bind(owner)
        .fetch_optional(&st.ctx.db)
        .await?)
}

async fn get_one(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, res: &'static Resource) -> ApiResult<Json<Value>> {
    fetch(&st, u.owner, res.table, id).await?.map(Json).ok_or_else(|| ApiError::not_found(res.label))
}

async fn create(State(st): State<AppState>, u: AuthUser, Json(b): Json<Value>, res: &'static Resource) -> ApiResult<(StatusCode, Json<Value>)> {
    if res.admin_write {
        u.require_admin()?
    } else {
        u.require_write()?
    }
    let m = body_map(b)?;
    check_keys(res, &m)?;
    for r in res.required {
        if m.get(*r).is_none_or(|v| v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty())) {
            return Err(ApiError::invalid(format!("champ requis : {r}")));
        }
    }
    if let Some(v) = res.validate {
        v(&m, true).map_err(ApiError::invalid)?;
    }
    check_fks(&st, u.owner, res, &m).await?;
    let cols: Vec<&str> = m.keys().map(|k| res.writable.iter().find(|w| **w == k.as_str()).copied().unwrap_or("")).collect();
    let (names, sels): (Vec<String>, Vec<String>) = cols.iter().map(|c| ((*c).to_owned(), format!("r.{c}"))).unzip();
    let sql = format!(
        "INSERT INTO {table} (owner_id{sep}{names}) SELECT $1{sep}{sels} FROM jsonb_populate_record(NULL::{table}, $2) r RETURNING to_jsonb({table}.*)",
        table = res.table,
        sep = if names.is_empty() { "" } else { ", " },
        names = names.join(", "),
        sels = sels.join(", ")
    );
    let row: Value = sqlx::query_scalar(sqlx::AssertSqlSafe(sql)).bind(u.owner).bind(Value::Object(m)).fetch_one(&st.ctx.db).await?;
    Ok((StatusCode::CREATED, Json(row)))
}

async fn update(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(b): Json<Value>, res: &'static Resource) -> ApiResult<Json<Value>> {
    if res.admin_write {
        u.require_admin()?
    } else {
        u.require_write()?
    }
    let m = body_map(b)?;
    if m.is_empty() {
        return Err(ApiError::invalid("aucun champ à modifier"));
    }
    check_keys(res, &m)?;
    for r in res.required {
        if m.get(*r).is_some_and(|v| v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty())) {
            return Err(ApiError::invalid(format!("champ requis : {r}")));
        }
    }
    if let Some(v) = res.validate {
        v(&m, false).map_err(ApiError::invalid)?;
    }
    check_fks(&st, u.owner, res, &m).await?;
    let mut sets: Vec<String> = m.keys().filter_map(|k| res.writable.iter().find(|w| **w == k.as_str())).map(|c| format!("{c} = r.{c}")).collect();
    if res.has_updated_at {
        sets.push("updated_at = now()".into());
    }
    let extra = res.editable_when.map(|c| format!(" AND t.{c}")).unwrap_or_default();
    let sql = format!(
        "UPDATE {table} t SET {sets} FROM jsonb_populate_record(NULL::{table}, $3) r WHERE t.id = $1 AND t.owner_id = $2{extra} RETURNING to_jsonb(t.*)",
        table = res.table,
        sets = sets.join(", ")
    );
    let row: Option<Value> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql)).bind(id).bind(u.owner).bind(Value::Object(m)).fetch_optional(&st.ctx.db).await?;
    match row {
        Some(r) => Ok(Json(r)),
        None if fetch(&st, u.owner, res.table, id).await?.is_some() => Err(ApiError::conflict(format!("{} non modifiable dans son état actuel", res.label))),
        None => Err(ApiError::not_found(res.label)),
    }
}

async fn remove(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, res: &'static Resource) -> ApiResult<StatusCode> {
    if res.admin_write {
        u.require_admin()?
    } else {
        u.require_write()?
    }
    let r = sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {} WHERE id = $1 AND owner_id = $2", res.table))).bind(id).bind(u.owner).execute(&st.ctx.db).await?;
    if r.rows_affected() == 0 {
        return Err(ApiError::not_found(res.label));
    }
    audit(&st.ctx.db, Some(u.user_id), &format!("{}.delete", res.table), Some((res.table, id.to_string())), "success", u.ip.as_deref(), json!({})).await;
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------------ ressources

fn v_actor(m: &Map<String, Value>, create: bool) -> Result<(), String> {
    if m.get("kind").and_then(Value::as_str) == Some("real_person") && (create || m.contains_key("kind")) && m.get("consent_asset_id").is_none_or(Value::is_null) {
        return Err("un acteur basé sur une personne réelle exige un justificatif de consentement (consent_asset_id)".into());
    }
    if m.get("consent_status").and_then(Value::as_str) == Some("granted") && m.get("consent_asset_id").is_none_or(Value::is_null) && create {
        return Err("consentement « accordé » sans justificatif".into());
    }
    Ok(())
}

fn v_voice(m: &Map<String, Value>, create: bool) -> Result<(), String> {
    if create && m.get("is_cloned").and_then(Value::as_bool) == Some(true) && m.get("consent_asset_id").is_none_or(Value::is_null) {
        return Err("une voix clonée exige un justificatif de consentement (consent_asset_id)".into());
    }
    Ok(())
}

fn v_edit(m: &Map<String, Value>, _create: bool) -> Result<(), String> {
    if let Some(t) = m.get("timeline") {
        let tl: studio_domain::timeline::Timeline = serde_json::from_value(t.clone()).map_err(|e| format!("timeline : {e}"))?;
        tl.validate().map_err(|e| format!("timeline : {}", e.0))?;
    }
    Ok(())
}

fn v_budget(m: &Map<String, Value>, _create: bool) -> Result<(), String> {
    if m.get("scope").and_then(Value::as_str) == Some("project") && m.get("project_id").is_none_or(Value::is_null) {
        return Err("un budget de projet exige project_id".into());
    }
    Ok(())
}

fn v_url(m: &Map<String, Value>, _create: bool) -> Result<(), String> {
    for k in ["url", "affiliate_url", "website"] {
        if let Some(u) = m.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()) {
            let p = url::Url::parse(u).map_err(|_| format!("{k} : URL invalide"))?;
            if !matches!(p.scheme(), "http" | "https") {
                return Err(format!("{k} : schéma non autorisé"));
            }
        }
    }
    Ok(())
}

pub static BRANDS: Resource = Resource {
    path: "/brands",
    table: "brands",
    label: "marque",
    writable: &["name", "description", "tone", "audience", "colors", "fonts", "logo_asset_id", "guidelines", "website"],
    required: &["name"],
    owned_fks: &[("logo_asset_id", "assets")],
    array_fks: &[],
    filters: &[],
    search: Some("name"),
    order: "t.name",
    has_updated_at: true,
    admin_write: false,
    editable_when: None,
    validate: Some(v_url),
};

pub static PRODUCTS: Resource = Resource {
    path: "/products",
    table: "products",
    label: "produit",
    writable: &["brand_id", "name", "description", "benefits", "price_text", "url", "affiliate_url", "reference_asset_ids"],
    required: &["name"],
    owned_fks: &[("brand_id", "brands"), ("reference_asset_ids", "assets")],
    array_fks: &["reference_asset_ids"],
    filters: &["brand_id"],
    search: Some("name"),
    order: "t.name",
    has_updated_at: true,
    admin_write: false,
    editable_when: None,
    validate: Some(v_url),
};

pub static PROJECTS: Resource = Resource {
    path: "/projects",
    table: "projects",
    label: "projet",
    writable: &["brand_id", "name", "description", "status", "budget_limit_micros"],
    required: &["name"],
    owned_fks: &[("brand_id", "brands")],
    array_fks: &[],
    filters: &["brand_id", "status"],
    search: Some("name"),
    order: "t.updated_at DESC",
    has_updated_at: true,
    admin_write: false,
    editable_when: None,
    validate: None,
};

pub static VOICES: Resource = Resource {
    path: "/voices",
    table: "voices",
    label: "voix",
    writable: &["name", "provider_id", "provider_voice_id", "language", "gender", "description", "settings", "is_cloned", "consent_status", "consent_asset_id", "sample_asset_id"],
    required: &["name", "provider_id", "provider_voice_id"],
    owned_fks: &[("consent_asset_id", "assets"), ("sample_asset_id", "assets")],
    array_fks: &[],
    filters: &["provider_id", "language"],
    search: Some("name"),
    order: "t.name",
    has_updated_at: true,
    admin_write: false,
    editable_when: None,
    validate: Some(v_voice),
};

pub static ACTORS: Resource = Resource {
    path: "/actors",
    table: "actors",
    label: "acteur",
    writable: &[
        "name",
        "description",
        "persona",
        "traits",
        "identity_prompt",
        "negative_prompt",
        "seed",
        "default_voice_id",
        "kind",
        "consent_status",
        "consent_asset_id",
        "rights_notes",
    ],
    required: &["name"],
    owned_fks: &[("default_voice_id", "voices"), ("consent_asset_id", "assets")],
    array_fks: &[],
    filters: &["kind"],
    search: Some("name"),
    order: "t.name",
    has_updated_at: true,
    admin_write: false,
    editable_when: None,
    validate: Some(v_actor),
};

pub static EDITS: Resource = Resource {
    path: "/edits",
    table: "edits",
    label: "montage",
    writable: &["project_id", "name", "timeline"],
    required: &["project_id", "name", "timeline"],
    owned_fks: &[("project_id", "projects")],
    array_fks: &[],
    filters: &["project_id"],
    search: Some("name"),
    order: "t.updated_at DESC",
    has_updated_at: true,
    admin_write: false,
    editable_when: None,
    validate: Some(v_edit),
};

pub static CAMPAIGNS: Resource = Resource {
    path: "/campaigns",
    table: "campaigns",
    label: "campagne",
    writable: &["brand_id", "project_id", "product_id", "name", "objective", "audience", "offer", "platforms", "is_affiliate", "starts_on", "ends_on", "status"],
    required: &["name"],
    owned_fks: &[("brand_id", "brands"), ("project_id", "projects"), ("product_id", "products")],
    array_fks: &[],
    filters: &["brand_id", "project_id", "status"],
    search: Some("name"),
    order: "t.updated_at DESC",
    has_updated_at: true,
    admin_write: false,
    editable_when: None,
    validate: None,
};

pub static VARIANTS: Resource = Resource {
    path: "/ad-variants",
    table: "ad_variants",
    label: "variante",
    writable: &["campaign_id", "label", "template", "angle", "audience", "hook", "cta", "format", "script_id", "status"],
    required: &["campaign_id", "label", "template"],
    owned_fks: &[("campaign_id", "campaigns"), ("script_id", "scripts")],
    array_fks: &[],
    filters: &["campaign_id", "status"],
    search: None,
    order: "t.label",
    has_updated_at: false,
    admin_write: false,
    editable_when: None,
    validate: None,
};

pub static CALENDAR: Resource = Resource {
    path: "/calendar",
    table: "calendar_entries",
    label: "entrée de calendrier",
    writable: &["brand_id", "campaign_id", "title", "notes", "platform", "planned_for", "status"],
    required: &["title", "planned_for"],
    owned_fks: &[("brand_id", "brands"), ("campaign_id", "campaigns")],
    array_fks: &[],
    filters: &["brand_id", "campaign_id", "status", "platform"],
    search: Some("title"),
    order: "t.planned_for",
    has_updated_at: false,
    admin_write: false,
    editable_when: None,
    validate: None,
};

pub static PUBLICATIONS: Resource = Resource {
    path: "/publications",
    table: "publications",
    label: "publication",
    writable: &["variant_id", "render_id", "calendar_entry_id", "platform", "caption", "ai_disclosure", "affiliate_disclosure"],
    required: &["platform", "render_id"],
    owned_fks: &[("variant_id", "ad_variants"), ("render_id", "renders"), ("calendar_entry_id", "calendar_entries")],
    array_fks: &[],
    filters: &["status", "platform", "variant_id"],
    search: Some("caption"),
    order: "t.created_at DESC",
    has_updated_at: true,
    admin_write: false,
    editable_when: Some("status = 'draft'"),
    validate: None,
};

pub static METRICS: Resource = Resource {
    path: "/metrics",
    table: "performance_metrics",
    label: "mesure",
    writable: &[
        "publication_id",
        "variant_id",
        "measure_type",
        "source",
        "captured_at",
        "impressions",
        "views",
        "clicks",
        "conversions",
        "spend_micros",
        "currency",
        "watch_time_ms",
        "raw",
    ],
    required: &["measure_type"],
    owned_fks: &[("publication_id", "publications"), ("variant_id", "ad_variants")],
    array_fks: &[],
    filters: &["publication_id", "variant_id", "measure_type"],
    search: None,
    order: "t.captured_at DESC",
    has_updated_at: false,
    admin_write: false,
    editable_when: None,
    validate: None,
};

pub static BUDGETS: Resource = Resource {
    path: "/budgets",
    table: "budgets",
    label: "budget",
    writable: &["scope", "project_id", "limit_micros", "alert_ratio", "confirm_threshold_micros", "currency"],
    required: &["scope", "limit_micros"],
    owned_fks: &[("project_id", "projects")],
    array_fks: &[],
    filters: &["scope", "project_id"],
    search: None,
    order: "t.scope",
    has_updated_at: true,
    admin_write: true,
    editable_when: None,
    validate: Some(v_budget),
};

pub static ALL: [&Resource; 12] = [&BRANDS, &PRODUCTS, &PROJECTS, &VOICES, &ACTORS, &EDITS, &CAMPAIGNS, &VARIANTS, &CALENDAR, &PUBLICATIONS, &METRICS, &BUDGETS];
