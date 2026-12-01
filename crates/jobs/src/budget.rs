//! Budget et grand livre des coûts (FI-01…FI-12, ADR-014).
//!
//! Engagé = réel + à confirmer + ajustements + réservations actives (réservé − libéré).
//! La réservation est atomique : verrou consultatif par propriétaire, puis évaluation et
//! écriture dans la même transaction que la création du job.

use crate::{Ctx, Result, ServiceError};
use serde::Serialize;
use sqlx::{FromRow, PgConnection, PgExecutor};
use studio_domain::budget::{self, Decision, Envelope, SpendRequest};
use studio_domain::money::Money;
use uuid::Uuid;

pub async fn fx_rate(db: impl PgExecutor<'_>, currency: &str, reference: &str) -> Result<f64> {
    if currency.eq_ignore_ascii_case(reference) {
        return Ok(1.0);
    }
    let r: Option<(f64,)> = sqlx::query_as("SELECT to_reference FROM fx_rates WHERE currency = $1").bind(currency.to_uppercase()).fetch_optional(db).await?;
    r.map(|x| x.0).ok_or_else(|| ServiceError::Invalid(format!("taux de change {currency}→{reference} non configuré (Finances › Taux)")))
}

pub async fn to_reference(db: impl PgExecutor<'_>, m: &Money, reference: &str) -> Result<i64> {
    let rate = fx_rate(db, &m.currency, reference).await?;
    Ok(m.convert(rate, reference).micros)
}

#[derive(Debug, Clone, FromRow)]
struct BudgetRow {
    scope: String,
    project_id: Option<Uuid>,
    limit_micros: i64,
    alert_ratio: f64,
    confirm_threshold_micros: Option<i64>,
}

const COMMITTED_SQL: &str = "COALESCE(SUM(CASE WHEN entry_type IN ('actual','pending_confirmation','adjustment') THEN reference_micros ELSE 0 END), 0)::bigint AS spent,
     COALESCE(SUM(CASE WHEN entry_type = 'reserved' THEN reference_micros WHEN entry_type = 'released' THEN -reference_micros ELSE 0 END), 0)::bigint AS reserved";

async fn sums(conn: &mut PgConnection, owner: Uuid, project: Option<Uuid>, monthly: bool, is_test: Option<bool>) -> Result<(i64, i64)> {
    let sql = format!(
        "SELECT {COMMITTED_SQL} FROM cost_ledger WHERE owner_id = $1 AND ($2::uuid IS NULL OR project_id = $2)
           AND (NOT $3 OR created_at >= date_trunc('month', now())) AND ($4::bool IS NULL OR is_test = $4)"
    );
    let r: (i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(sql.clone())).bind(owner).bind(project).bind(monthly).bind(is_test).fetch_one(&mut *conn).await?;
    Ok(r)
}

/// Enveloppes applicables à une dépense.
pub async fn envelopes(conn: &mut PgConnection, owner: Uuid, project: Option<Uuid>, is_test: bool) -> Result<(Vec<(String, Envelope)>, Option<i64>)> {
    let rows: Vec<BudgetRow> =
        sqlx::query_as("SELECT scope, project_id, limit_micros, alert_ratio, confirm_threshold_micros FROM budgets WHERE owner_id = $1").bind(owner).fetch_all(&mut *conn).await?;
    let mut envs = Vec::new();
    let mut threshold = None;
    for b in &rows {
        let permille = (b.alert_ratio * 1000.0).round() as u32;
        match b.scope.as_str() {
            "monthly" if !is_test => {
                let (spent, reserved) = sums(conn, owner, None, true, Some(false)).await?;
                envs.push(("mensuel".to_string(), Envelope { limit: b.limit_micros, spent, reserved, alert_ratio_permille: permille }));
            }
            "tests" if is_test => {
                let (spent, reserved) = sums(conn, owner, None, true, Some(true)).await?;
                envs.push(("tests".to_string(), Envelope { limit: b.limit_micros, spent, reserved, alert_ratio_permille: permille }));
            }
            "project" if project.is_some() && b.project_id == project => {
                let (spent, reserved) = sums(conn, owner, project, false, None).await?;
                envs.push(("projet".to_string(), Envelope { limit: b.limit_micros, spent, reserved, alert_ratio_permille: permille }));
            }
            "job_default" => threshold = b.confirm_threshold_micros,
            _ => {}
        }
        if b.scope == "monthly" && threshold.is_none() {
            threshold = b.confirm_threshold_micros;
        }
    }
    // Plafond de projet porté directement par le projet.
    if let Some(p) = project {
        let lim: Option<(Option<i64>,)> =
            sqlx::query_as("SELECT budget_limit_micros FROM projects WHERE id = $1 AND owner_id = $2").bind(p).bind(owner).fetch_optional(&mut *conn).await?;
        if let Some((Some(limit),)) = lim
            && !envs.iter().any(|e| e.0 == "projet")
        {
            let (spent, reserved) = sums(conn, owner, Some(p), false, None).await?;
            envs.push(("projet".to_string(), Envelope { limit, spent, reserved, alert_ratio_permille: 700 }));
        }
    }
    Ok((envs, threshold))
}

#[derive(Debug, Clone)]
pub struct Reservation<'a> {
    pub owner: Uuid,
    pub project: Option<Uuid>,
    pub job: Uuid,
    pub provider: Option<&'a str>,
    pub model: Option<Uuid>,
    pub production_type: &'a str,
    pub amount_ref: i64,
    pub job_cap: Option<i64>,
    pub confirmed: bool,
    pub is_test: bool,
    /// `false` pour un job parent (pipeline, benchmark) : ses sous-jobs réservent eux-mêmes.
    pub reserve: bool,
}

/// Évalue et, si accepté, réserve. À appeler dans la transaction de création du job.
pub async fn evaluate_and_reserve(ctx: &Ctx, conn: &mut PgConnection, r: &Reservation<'_>) -> Result<Decision> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1::text))").bind(r.owner).execute(&mut *conn).await?;
    let (envs, threshold) = envelopes(conn, r.owner, r.project, r.is_test).await?;
    let env_refs: Vec<(&str, Envelope)> = envs.iter().map(|(s, e)| (s.as_str(), *e)).collect();
    let decision = budget::evaluate(&SpendRequest {
        amount: r.amount_ref,
        envelopes: &env_refs,
        job_cap: r.job_cap,
        confirm_threshold: threshold.or(ctx.cfg.default_confirm_threshold),
        confirmed: r.confirmed,
    });
    match &decision {
        Decision::Deny { scope, limit, committed, requested } => {
            return Err(ServiceError::BudgetExceeded { scope: scope.clone(), limit: *limit, committed: *committed, requested: *requested });
        }
        Decision::Allow { .. } if r.amount_ref > 0 && r.reserve => {
            sqlx::query(
                "INSERT INTO cost_ledger (owner_id, project_id, job_id, provider_id, model_id, production_type, entry_type, amount_micros, currency, reference_micros, is_test, note)
                 VALUES ($1, $2, $3, $4, $5, $6, 'reserved', $7, $8, $7, $9, 'réservation avant génération')",
            )
            .bind(r.owner)
            .bind(r.project)
            .bind(r.job)
            .bind(r.provider)
            .bind(r.model)
            .bind(r.production_type)
            .bind(r.amount_ref)
            .bind(&ctx.cfg.reference_currency)
            .bind(r.is_test)
            .execute(&mut *conn)
            .await?;
        }
        _ => {}
    }
    Ok(decision)
}

/// Libère la réservation restante d'un job (fin, échec, annulation).
pub async fn release_reservation(conn: &mut PgConnection, job: Uuid) -> Result<()> {
    sqlx::query(
        "INSERT INTO cost_ledger (owner_id, project_id, job_id, provider_id, model_id, production_type, entry_type, amount_micros, currency, reference_micros, is_test, note)
         SELECT owner_id, project_id, job_id, provider_id, model_id, production_type, 'released', rem, currency, rem, is_test, 'libération de la réservation'
         FROM (SELECT owner_id, project_id, job_id, max(provider_id) provider_id, (array_agg(model_id))[1] model_id, max(production_type) production_type, max(currency) currency, bool_or(is_test) is_test,
                      SUM(CASE WHEN entry_type = 'reserved' THEN reference_micros ELSE -reference_micros END) rem
               FROM cost_ledger WHERE job_id = $1 AND entry_type IN ('reserved','released')
               GROUP BY owner_id, project_id, job_id) s
         WHERE rem > 0",
    )
    .bind(job)
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Spend<'a> {
    pub owner: Uuid,
    pub project: Option<Uuid>,
    pub job: Uuid,
    pub attempt: Option<Uuid>,
    pub provider: &'a str,
    pub model: Option<Uuid>,
    pub production_type: &'a str,
    pub amount: Money,
    pub confirmed: bool,
    pub gpu_ms: Option<i64>,
    pub is_test: bool,
    pub note: &'a str,
}

/// Enregistre un coût réel (confirmé) ou calculé (à confirmer), y compris pour un échec
/// facturable (FI-05).
pub async fn record_spend(ctx: &Ctx, s: &Spend<'_>) -> Result<i64> {
    if s.amount.micros == 0 {
        return Ok(0);
    }
    let reference = to_reference(&ctx.db, &s.amount, &ctx.cfg.reference_currency).await?;
    sqlx::query(
        "INSERT INTO cost_ledger (owner_id, project_id, job_id, attempt_id, provider_id, model_id, production_type, entry_type, amount_micros, currency, reference_micros, gpu_ms, is_test, note)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
    )
    .bind(s.owner)
    .bind(s.project)
    .bind(s.job)
    .bind(s.attempt)
    .bind(s.provider)
    .bind(s.model)
    .bind(s.production_type)
    .bind(if s.confirmed { "actual" } else { "pending_confirmation" })
    .bind(s.amount.micros)
    .bind(&s.amount.currency)
    .bind(reference)
    .bind(s.gpu_ms)
    .bind(s.is_test)
    .bind(s.note)
    .execute(&ctx.db)
    .await?;
    Ok(reference)
}

// ---------------------------------------------------------------- tableau de bord

#[derive(Debug, Serialize, FromRow)]
pub struct Breakdown {
    pub key: Option<String>,
    pub label: Option<String>,
    pub actual: i64,
    pub pending: i64,
    pub reserved: i64,
    pub gpu_ms: i64,
    pub entries: i64,
}

#[derive(Debug, Serialize)]
pub struct Dashboard {
    pub currency: String,
    pub month_actual: i64,
    pub month_pending: i64,
    pub month_reserved: i64,
    pub monthly_limit: Option<i64>,
    pub usage_ratio: Option<f64>,
    pub alert: bool,
    pub by_provider: Vec<Breakdown>,
    pub by_model: Vec<Breakdown>,
    pub by_project: Vec<Breakdown>,
    pub by_production_type: Vec<Breakdown>,
    pub daily: Vec<Breakdown>,
    pub tests_actual: i64,
}

fn breakdown_sql(key: &str, label: &str, join: &str) -> String {
    format!(
        "SELECT {key} AS key, {label} AS label,
            COALESCE(SUM(CASE WHEN l.entry_type IN ('actual','adjustment') THEN l.reference_micros ELSE 0 END),0)::bigint actual,
            COALESCE(SUM(CASE WHEN l.entry_type = 'pending_confirmation' THEN l.reference_micros ELSE 0 END),0)::bigint pending,
            COALESCE(SUM(CASE WHEN l.entry_type = 'reserved' THEN l.reference_micros WHEN l.entry_type = 'released' THEN -l.reference_micros ELSE 0 END),0)::bigint reserved,
            COALESCE(SUM(l.gpu_ms),0)::bigint gpu_ms, COUNT(*) entries
         FROM cost_ledger l {join}
         WHERE l.owner_id = $1 AND l.created_at >= $2 AND l.created_at < $3
         GROUP BY 1, 2 ORDER BY 3 DESC, 4 DESC"
    )
}

pub async fn dashboard(ctx: &Ctx, owner: Uuid, from: chrono::DateTime<chrono::Utc>, to: chrono::DateTime<chrono::Utc>) -> Result<Dashboard> {
    let db = &ctx.db;
    let q = |sql: String| async move { sqlx::query_as::<_, Breakdown>(sqlx::AssertSqlSafe(sql.clone())).bind(owner).bind(from).bind(to).fetch_all(db).await };
    let by_provider = q(breakdown_sql("l.provider_id", "COALESCE(p.name, l.provider_id)", "LEFT JOIN providers p ON p.id = l.provider_id")).await?;
    let by_model = q(breakdown_sql("l.model_id::text", "m.name", "LEFT JOIN models m ON m.id = l.model_id")).await?;
    let by_project = q(breakdown_sql("l.project_id::text", "pr.name", "LEFT JOIN projects pr ON pr.id = l.project_id")).await?;
    let by_production_type = q(breakdown_sql("l.production_type", "l.production_type", "")).await?;
    let daily = q(breakdown_sql("to_char(l.created_at, 'YYYY-MM-DD')", "to_char(l.created_at, 'YYYY-MM-DD')", "")).await?;
    let mut conn = db.acquire().await?;
    let (spent, reserved) = sums(&mut conn, owner, None, true, Some(false)).await?;
    let pending: (i64,) = sqlx::query_as("SELECT COALESCE(SUM(reference_micros),0)::bigint FROM cost_ledger WHERE owner_id = $1 AND entry_type = 'pending_confirmation' AND NOT is_test AND created_at >= date_trunc('month', now())")
        .bind(owner)
        .fetch_one(&mut *conn)
        .await?;
    let tests: (i64,) = sqlx::query_as("SELECT COALESCE(SUM(reference_micros),0)::bigint FROM cost_ledger WHERE owner_id = $1 AND entry_type IN ('actual','pending_confirmation') AND is_test AND created_at >= date_trunc('month', now())")
        .bind(owner)
        .fetch_one(&mut *conn)
        .await?;
    let limit: Option<(i64, f64)> =
        sqlx::query_as("SELECT limit_micros, alert_ratio FROM budgets WHERE owner_id = $1 AND scope = 'monthly'").bind(owner).fetch_optional(&mut *conn).await?;
    let committed = spent + reserved;
    let ratio = limit.map(|(l, _)| if l > 0 { committed as f64 / l as f64 } else { f64::INFINITY });
    Ok(Dashboard {
        currency: ctx.cfg.reference_currency.clone(),
        month_actual: spent - pending.0,
        month_pending: pending.0,
        month_reserved: reserved,
        monthly_limit: limit.map(|l| l.0),
        usage_ratio: ratio,
        alert: matches!((ratio, limit), (Some(r), Some((_, a))) if r >= a),
        by_provider,
        by_model,
        by_project,
        by_production_type,
        daily,
        tests_actual: tests.0,
    })
}

/// Anomalies de facturation (T06) : coûts réels nettement supérieurs à l'estimation, ou
/// coûts à confirmer anciens jamais rapprochés.
#[derive(Debug, Serialize, FromRow)]
pub struct Anomaly {
    pub job_id: Option<Uuid>,
    pub kind: String,
    pub estimated: i64,
    pub actual: i64,
    pub detail: String,
}

pub async fn anomalies(db: &sqlx::PgPool, owner: Uuid) -> Result<Vec<Anomaly>> {
    Ok(sqlx::query_as::<_, Anomaly>(
        "SELECT j.id job_id, 'depassement_estimation' kind, j.estimated_micros estimated, SUM(l.reference_micros)::bigint actual,
                'coût réel > 150 % de l''estimation' detail
         FROM jobs j JOIN cost_ledger l ON l.job_id = j.id AND l.entry_type IN ('actual','pending_confirmation')
         WHERE j.owner_id = $1 AND j.estimated_micros > 0
         GROUP BY j.id HAVING SUM(l.reference_micros) > j.estimated_micros * 3 / 2
         UNION ALL
         SELECT l.job_id, 'a_confirmer_ancien', 0, l.reference_micros, 'coût non rapproché depuis plus de 7 jours'
         FROM cost_ledger l WHERE l.owner_id = $1 AND l.entry_type = 'pending_confirmation' AND l.created_at < now() - interval '7 days' AND l.invoice_ref IS NULL
         LIMIT 200",
    )
    .bind(owner)
    .fetch_all(db)
    .await?)
}
