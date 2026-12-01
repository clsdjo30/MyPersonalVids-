//! Catalogue des fournisseurs et modèles (OR-01, ADR-013) et préparation de la sélection.

use crate::{Ctx, Result, ServiceError, budget};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::FromRow;
use studio_domain::Capability;
use studio_domain::money::Pricing;
use studio_domain::selection::Candidate;
use studio_providers::{GenRequest, ModelSpec};
use uuid::Uuid;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ProviderRow {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub enabled: bool,
    pub maturity: String,
    pub validated_at: Option<DateTime<Utc>>,
    pub validation_note: Option<String>,
    pub config: Value,
    pub secret_env: Option<String>,
    pub monthly_cap_micros: Option<i64>,
    pub currency: String,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ModelRow {
    pub id: Uuid,
    pub provider_id: String,
    pub slug: String,
    pub name: String,
    pub version: String,
    pub remote_id: String,
    pub capabilities: Vec<String>,
    pub input_formats: Vec<String>,
    pub output_formats: Vec<String>,
    pub languages: Vec<String>,
    pub license: String,
    pub commercial_use: String,
    pub pricing: Value,
    pub pricing_overridden: bool,
    pub gpu: Value,
    pub params: Value,
    pub enabled: bool,
    pub trusted: bool,
    pub availability: String,
    pub avg_latency_ms: Option<i32>,
    pub success_rate: Option<f64>,
    pub quality_score: Option<f64>,
    pub quality_samples: i32,
    pub total_runs: i32,
    pub failed_runs: i32,
    pub notes: String,
    pub updated_at: DateTime<Utc>,
}

impl ModelRow {
    pub fn pricing(&self) -> Pricing {
        serde_json::from_value(self.pricing.clone()).unwrap_or_else(|_| Pricing::free())
    }
    pub fn spec(&self) -> ModelSpec {
        ModelSpec {
            id: self.id,
            provider_id: self.provider_id.clone(),
            slug: self.slug.clone(),
            version: self.version.clone(),
            remote_id: self.remote_id.clone(),
            pricing: self.pricing(),
            params: self.params.clone(),
        }
    }
    pub fn has(&self, c: Capability) -> bool {
        self.capabilities.iter().any(|x| x == c.as_str())
    }
}

pub async fn providers(db: &sqlx::PgPool) -> Result<Vec<ProviderRow>> {
    Ok(sqlx::query_as::<_, ProviderRow>(
        "SELECT id, name, kind, enabled, maturity, validated_at, validation_note, config, secret_env, monthly_cap_micros, currency FROM providers ORDER BY kind, id",
    )
    .fetch_all(db)
    .await?)
}

const MODEL_COLS: &str = "id, provider_id, slug, name, version, remote_id, capabilities, input_formats, output_formats, languages, license, commercial_use, pricing, pricing_overridden, gpu, params, enabled, trusted, availability, avg_latency_ms, success_rate, quality_score, quality_samples, total_runs, failed_runs, notes, updated_at";

pub async fn models(db: &sqlx::PgPool, capability: Option<Capability>) -> Result<Vec<ModelRow>> {
    let sql = format!("SELECT {MODEL_COLS} FROM models WHERE ($1::text IS NULL OR $1 = ANY(capabilities)) ORDER BY provider_id, name");
    Ok(sqlx::query_as::<_, ModelRow>(sqlx::AssertSqlSafe(sql.clone())).bind(capability.map(|c| c.as_str())).fetch_all(db).await?)
}

pub async fn model(db: &sqlx::PgPool, id: Uuid) -> Result<ModelRow> {
    let sql = format!("SELECT {MODEL_COLS} FROM models WHERE id = $1");
    sqlx::query_as::<_, ModelRow>(sqlx::AssertSqlSafe(sql.clone())).bind(id).fetch_optional(db).await?.ok_or(ServiceError::NotFound("modèle"))
}

/// Usage déclaré : `personal` (défaut) ou `commercial` (exclut les licences non commerciales).
pub fn license_ok(m: &ModelRow, commercial: bool) -> bool {
    !commercial || matches!(m.commercial_use.as_str(), "yes" | "restricted")
}

/// Construit les candidats admissibles pour une requête, avec estimation en devise de
/// référence et disponibilité actuelle (circuit, configuration).
pub async fn candidates(ctx: &Ctx, capability: Capability, preview: &GenRequest, commercial: bool) -> Result<Vec<(ModelRow, Candidate)>> {
    let provs = providers(&ctx.db).await?;
    let mut out = Vec::new();
    for m in models(&ctx.db, Some(capability)).await? {
        let p = provs.iter().find(|p| p.id == m.provider_id);
        let adapter = ctx.registry.get(&m.provider_id);
        let mut req = preview.clone();
        req.model = m.spec();
        let est = match &adapter {
            Some(a) => a.estimate(&req),
            None => m.pricing().estimate(&req.planned_usage()),
        };
        let est_ref = budget::to_reference(&ctx.db, &est, &ctx.cfg.reference_currency).await.unwrap_or(i64::MAX / 4);
        let lang_ok = match preview.input.language.as_deref() {
            Some(l) if !m.languages.is_empty() => m.languages.iter().any(|x| x == l || x == "multi"),
            _ => true,
        };
        let c = Candidate {
            model_id: m.id,
            provider_id: m.provider_id.clone(),
            label: format!("{} ({})", m.name, p.map(|p| p.name.as_str()).unwrap_or(&m.provider_id)),
            enabled: m.enabled,
            provider_enabled: p.is_some_and(|p| p.enabled) && adapter.as_ref().is_some_and(|a| a.supports(capability)),
            available: m.availability != "unavailable" && ctx.registry.usable(&m.provider_id),
            trusted: m.trusted,
            estimated_cost: est_ref,
            quality_score: m.quality_score,
            quality_samples: m.quality_samples.max(0) as u32,
            avg_latency_ms: m.avg_latency_ms.map(|v| v.max(0) as u64),
            success_rate: m.success_rate,
            simulated: p.is_some_and(|p| p.kind == "mock"),
            license_ok: license_ok(&m, commercial),
            supports_request: lang_ok,
        };
        out.push((m, c));
    }
    Ok(out)
}

/// Mise à jour des statistiques d'exécution d'un modèle (temps moyen, taux de réussite).
pub async fn record_run(db: &sqlx::PgPool, model: Uuid, success: bool, latency_ms: Option<i64>) -> Result<()> {
    sqlx::query(
        "UPDATE models SET total_runs = total_runs + 1, failed_runs = failed_runs + CASE WHEN $2 THEN 0 ELSE 1 END,
            avg_latency_ms = CASE WHEN $3::bigint IS NULL THEN avg_latency_ms WHEN avg_latency_ms IS NULL THEN $3::int ELSE ((avg_latency_ms * 4 + $3) / 5)::int END,
            success_rate = (total_runs + 1 - failed_runs - CASE WHEN $2 THEN 0 ELSE 1 END)::float8 / (total_runs + 1),
            updated_at = now()
         WHERE id = $1",
    )
    .bind(model)
    .bind(success)
    .bind(latency_ms)
    .execute(db)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------- import du fichier catalogue

#[derive(Debug, Deserialize)]
pub struct CatalogFile {
    pub providers: Vec<ProviderSeed>,
    #[serde(default)]
    pub fx_rates: Vec<FxSeed>,
}

#[derive(Debug, Deserialize)]
pub struct FxSeed {
    pub currency: String,
    pub to_reference: f64,
}

#[derive(Debug, Deserialize)]
pub struct ProviderSeed {
    pub id: String,
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub secret_env: Option<String>,
    #[serde(default)]
    pub config: Value,
    #[serde(default = "usd")]
    pub currency: String,
    #[serde(default)]
    pub models: Vec<ModelSeed>,
}

fn usd() -> String {
    "USD".into()
}

#[derive(Debug, Deserialize)]
pub struct ModelSeed {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    pub remote_id: String,
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub input_formats: Vec<String>,
    #[serde(default)]
    pub output_formats: Vec<String>,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default = "unknown")]
    pub license: String,
    #[serde(default = "unknown")]
    pub commercial_use: String,
    pub pricing: Value,
    #[serde(default)]
    pub gpu: Value,
    #[serde(default)]
    pub params: Value,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub trusted: bool,
    #[serde(default)]
    pub notes: String,
}

fn unknown() -> String {
    "unknown".into()
}
fn yes() -> bool {
    true
}

/// Importe le catalogue sans écraser les tarifs modifiés dans l'interface ni l'état
/// d'activation choisi par l'utilisateur.
pub async fn import(db: &sqlx::PgPool, file: &CatalogFile) -> Result<(usize, usize)> {
    let mut tx = db.begin().await?;
    let mut nm = 0;
    for p in &file.providers {
        for c in &p.models {
            for cap in &c.capabilities {
                cap.parse::<Capability>().map_err(|e| ServiceError::Invalid(format!("{} : {e}", c.slug)))?;
            }
            serde_json::from_value::<Pricing>(c.pricing.clone()).map_err(|e| ServiceError::Invalid(format!("tarif {} : {e}", c.slug)))?;
        }
        sqlx::query(
            "INSERT INTO providers (id, name, kind, enabled, secret_env, config, currency, maturity)
             VALUES ($1,$2,$3,$4,$5,$6,$7, CASE WHEN $3 = 'mock' THEN 'simulated' ELSE 'integrated' END)
             ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, kind = EXCLUDED.kind, secret_env = EXCLUDED.secret_env,
                 config = providers.config || EXCLUDED.config, currency = EXCLUDED.currency, updated_at = now()",
        )
        .bind(&p.id)
        .bind(&p.name)
        .bind(&p.kind)
        .bind(p.enabled)
        .bind(&p.secret_env)
        .bind(if p.config.is_null() { serde_json::json!({}) } else { p.config.clone() })
        .bind(&p.currency)
        .execute(&mut *tx)
        .await?;
        for m in &p.models {
            sqlx::query(
                "INSERT INTO models (provider_id, slug, name, version, remote_id, capabilities, input_formats, output_formats, languages, license, commercial_use, pricing, gpu, params, enabled, trusted, notes)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17)
                 ON CONFLICT (provider_id, slug, version) DO UPDATE SET name = EXCLUDED.name, remote_id = EXCLUDED.remote_id,
                     capabilities = EXCLUDED.capabilities, input_formats = EXCLUDED.input_formats, output_formats = EXCLUDED.output_formats,
                     languages = EXCLUDED.languages, license = EXCLUDED.license, commercial_use = EXCLUDED.commercial_use,
                     pricing = CASE WHEN models.pricing_overridden THEN models.pricing ELSE EXCLUDED.pricing END,
                     gpu = EXCLUDED.gpu, params = EXCLUDED.params, notes = EXCLUDED.notes, trusted = EXCLUDED.trusted, updated_at = now()",
            )
            .bind(&p.id)
            .bind(&m.slug)
            .bind(&m.name)
            .bind(&m.version)
            .bind(&m.remote_id)
            .bind(&m.capabilities)
            .bind(&m.input_formats)
            .bind(&m.output_formats)
            .bind(&m.languages)
            .bind(&m.license)
            .bind(&m.commercial_use)
            .bind(&m.pricing)
            .bind(if m.gpu.is_null() { serde_json::json!({}) } else { m.gpu.clone() })
            .bind(if m.params.is_null() { serde_json::json!({}) } else { m.params.clone() })
            .bind(m.enabled)
            .bind(m.trusted)
            .bind(&m.notes)
            .execute(&mut *tx)
            .await?;
            nm += 1;
        }
    }
    for fx in &file.fx_rates {
        sqlx::query("INSERT INTO fx_rates (currency, to_reference) VALUES ($1, $2) ON CONFLICT (currency) DO NOTHING")
            .bind(fx.currency.to_uppercase())
            .bind(fx.to_reference)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok((file.providers.len(), nm))
}

/// Lit un catalogue YAML (`config/catalog.yaml`).
pub fn parse_yaml(s: &str) -> Result<CatalogFile> {
    serde_yaml::from_str(s).map_err(|e| ServiceError::Invalid(format!("catalogue YAML : {e}")))
}
