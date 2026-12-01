//! Benchmarks (OR-04…OR-09) et tableau de bord financier (FI-01…FI-12).

use crate::auth::{AuthUser, audit};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use studio_jobs::{benchmark, budget};
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/benchmarks", get(list_benchmarks).post(create_benchmark))
        .route("/benchmarks/{id}", get(get_benchmark))
        .route("/benchmarks/{id}/runs/{run}/score", post(score_run))
        .route("/finance/dashboard", get(dashboard))
        .route("/finance/ledger", get(ledger))
        .route("/finance/ledger.csv", get(ledger_csv))
        .route("/finance/anomalies", get(anomalies))
        .route("/finance/invoices", post(record_invoice))
}

async fn list_benchmarks(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    let rows: Vec<Value> =
        sqlx::query_scalar("SELECT to_jsonb(b) - 'inputs' FROM benchmarks b WHERE owner_id = $1 ORDER BY created_at DESC LIMIT 200").bind(u.owner).fetch_all(&st.ctx.db).await?;
    Ok(Json(json!({"items": rows})))
}

async fn create_benchmark(State(st): State<AppState>, u: AuthUser, Json(nb): Json<benchmark::NewBenchmark>) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_admin()?;
    if nb.budget_cap_micros <= 0 {
        return Err(ApiError::invalid("plafond de dépense explicite requis (OR-09)"));
    }
    let (row, created) = benchmark::create(&st.ctx, u.owner, nb).await?;
    audit(
        &st.ctx.db,
        Some(u.user_id),
        "benchmark.create",
        Some(("benchmark", row.id.to_string())),
        "success",
        u.ip.as_deref(),
        json!({"cap": row.budget_cap_micros, "models": row.model_ids.len()}),
    )
    .await;
    Ok((StatusCode::ACCEPTED, Json(json!({"benchmark": row, "job": created.job, "needs_confirmation": created.needs_confirmation}))))
}

#[derive(Deserialize)]
struct BenchQ {
    /// Révéler les modèles avant la fin de la notation (rompt l'aveugle).
    #[serde(default)]
    reveal: bool,
}

async fn get_benchmark(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Query(q): Query<BenchQ>) -> ApiResult<Json<Value>> {
    let b = benchmark::get(&st.ctx.db, u.owner, id).await?;
    let runs = benchmark::runs(&st.ctx.db, id).await?;
    let all_scored = !runs.is_empty() && runs.iter().all(|r| r.human_scores.is_some() || r.status == "failed");
    let reveal = q.reveal || all_scored || b.status == "canceled";
    let items: Vec<Value> = runs
        .iter()
        .map(|r| {
            let mut v = serde_json::to_value(r).unwrap_or(Value::Null);
            if !reveal {
                // Notation à l'aveugle : le modèle et le coût ne sont pas montrés.
                if let Value::Object(m) = &mut v {
                    m.remove("model_id");
                    m.remove("cost_micros");
                }
            }
            v
        })
        .collect();
    let mut bv = serde_json::to_value(&b)?;
    if !reveal && let Value::Object(m) = &mut bv {
        m.remove("summary");
    }
    let grid = studio_domain::scoring::Grid::parse(&b.grid).unwrap_or(studio_domain::scoring::Grid::Video);
    Ok(Json(json!({
        "benchmark": bv,
        "runs": items,
        "revealed": reveal,
        "criteria": grid.criteria().iter().map(|c| json!({"key": c.0, "label": c.1, "weight": c.2})).collect::<Vec<_>>(),
        "blocking_flags": studio_domain::scoring::BLOCKING_FLAGS,
    })))
}

#[derive(Deserialize)]
struct ScoreReq {
    criteria: BTreeMap<String, f64>,
    #[serde(default)]
    flags: Vec<String>,
    #[serde(default)]
    comment: Option<String>,
}

async fn score_run(State(st): State<AppState>, u: AuthUser, Path((id, run)): Path<(Uuid, Uuid)>, Json(s): Json<ScoreReq>) -> ApiResult<StatusCode> {
    u.require_write()?;
    for f in &s.flags {
        if !studio_domain::scoring::BLOCKING_FLAGS.contains(&f.as_str()) {
            return Err(ApiError::invalid(format!("drapeau inconnu : {f}")));
        }
    }
    benchmark::human_score(&st.ctx, u.owner, id, run, s.criteria, s.flags, s.comment.map(|c| c.chars().take(2000).collect())).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Period {
    from: Option<chrono::DateTime<chrono::Utc>>,
    to: Option<chrono::DateTime<chrono::Utc>>,
}

fn period(p: &Period) -> (chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>) {
    use chrono::Datelike;
    let now = chrono::Utc::now();
    let start = now.date_naive().with_day(1).and_then(|d| d.and_hms_opt(0, 0, 0)).map(|d| d.and_utc()).unwrap_or(now);
    (p.from.unwrap_or(start), p.to.unwrap_or(now + chrono::Duration::minutes(1)))
}

async fn dashboard(State(st): State<AppState>, u: AuthUser, Query(p): Query<Period>) -> ApiResult<Json<Value>> {
    let (from, to) = period(&p);
    let d = budget::dashboard(&st.ctx, u.owner, from, to).await?;
    let budgets: Vec<Value> = sqlx::query_scalar("SELECT to_jsonb(b) FROM budgets b WHERE owner_id = $1 ORDER BY scope").bind(u.owner).fetch_all(&st.ctx.db).await?;
    let awaiting: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE owner_id = $1 AND status = 'awaiting_confirmation'").bind(u.owner).fetch_one(&st.ctx.db).await?;
    let runpod_gpu_ms: i64 = sqlx::query_scalar("SELECT COALESCE(sum(gpu_ms), 0)::bigint FROM cost_ledger WHERE owner_id = $1 AND provider_id = 'runpod' AND entry_type IN ('actual','pending_confirmation') AND created_at >= $2 AND created_at < $3")
        .bind(u.owner)
        .bind(from)
        .bind(to)
        .fetch_one(&st.ctx.db)
        .await?;
    Ok(Json(json!({"period": {"from": from, "to": to}, "dashboard": d, "budgets": budgets, "awaiting_confirmation": awaiting, "runpod_gpu_ms": runpod_gpu_ms,
        "legend": {"actual": "coût réel confirmé par le fournisseur", "pending": "coût calculé depuis les tarifs, en attente de rapprochement", "reserved": "montant réservé par les jobs en cours"}})))
}

#[derive(Deserialize)]
struct LedgerQ {
    from: Option<chrono::DateTime<chrono::Utc>>,
    to: Option<chrono::DateTime<chrono::Utc>>,
    provider_id: Option<String>,
    project_id: Option<Uuid>,
    limit: Option<i64>,
    offset: Option<i64>,
}

const LEDGER_SQL: &str =
    "SELECT jsonb_build_object('id', l.id, 'created_at', l.created_at, 'entry_type', l.entry_type, 'provider_id', l.provider_id, 'model', m.slug, 'project', p.name,
        'job_id', l.job_id, 'production_type', l.production_type, 'amount_micros', l.amount_micros, 'currency', l.currency, 'reference_micros', l.reference_micros,
        'gpu_ms', l.gpu_ms, 'is_test', l.is_test, 'note', l.note, 'invoice_ref', l.invoice_ref)
     FROM cost_ledger l LEFT JOIN models m ON m.id = l.model_id LEFT JOIN projects p ON p.id = l.project_id
     WHERE l.owner_id = $1 AND l.created_at >= $2 AND l.created_at < $3 AND ($4::text IS NULL OR l.provider_id = $4) AND ($5::uuid IS NULL OR l.project_id = $5)
     ORDER BY l.created_at DESC LIMIT $6 OFFSET $7";

async fn ledger_rows(st: &AppState, u: &AuthUser, q: &LedgerQ, max: i64) -> ApiResult<Vec<Value>> {
    let (from, to) = period(&Period { from: q.from, to: q.to });
    Ok(sqlx::query_scalar(LEDGER_SQL)
        .bind(u.owner)
        .bind(from)
        .bind(to)
        .bind(&q.provider_id)
        .bind(q.project_id)
        .bind(q.limit.unwrap_or(200).clamp(1, max))
        .bind(q.offset.unwrap_or(0).max(0))
        .fetch_all(&st.ctx.db)
        .await?)
}

async fn ledger(State(st): State<AppState>, u: AuthUser, Query(q): Query<LedgerQ>) -> ApiResult<Json<Value>> {
    Ok(Json(json!({"items": ledger_rows(&st, &u, &q, 1000).await?})))
}

fn csv_cell(v: &Value) -> String {
    let s = match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    // Neutralise l'injection de formules dans les tableurs.
    let s = if s.starts_with(['=', '+', '-', '@']) && !s.parse::<f64>().is_ok() { format!("'{s}") } else { s };
    if s.contains([',', '"', '\n', ';']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

async fn ledger_csv(State(st): State<AppState>, u: AuthUser, Query(q): Query<LedgerQ>) -> ApiResult<Response> {
    let rows = ledger_rows(&st, &u, &LedgerQ { limit: Some(q.limit.unwrap_or(100_000)), ..q }, 100_000).await?;
    let cols = [
        "created_at",
        "entry_type",
        "provider_id",
        "model",
        "project",
        "job_id",
        "production_type",
        "amount_micros",
        "currency",
        "reference_micros",
        "gpu_ms",
        "is_test",
        "note",
        "invoice_ref",
    ];
    let mut out = cols.join(",");
    out.push('\n');
    for r in rows {
        out.push_str(&cols.iter().map(|c| csv_cell(&r[*c])).collect::<Vec<_>>().join(","));
        out.push('\n');
    }
    Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8"), (header::CONTENT_DISPOSITION, "attachment; filename=\"couts.csv\"")], out).into_response())
}

async fn anomalies(State(st): State<AppState>, u: AuthUser) -> ApiResult<Json<Value>> {
    Ok(Json(json!({"items": budget::anomalies(&st.ctx.db, u.owner).await?})))
}

#[derive(Deserialize)]
struct Invoice {
    provider_id: String,
    amount_micros: i64,
    currency: String,
    invoice_ref: String,
    #[serde(default)]
    note: Option<String>,
}

/// Rapprochement : ajustement issu d'une facture fournisseur (FI-03, distinction réel/estimé).
async fn record_invoice(State(st): State<AppState>, u: AuthUser, Json(i): Json<Invoice>) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_admin()?;
    if i.invoice_ref.trim().is_empty() || i.invoice_ref.len() > 120 {
        return Err(ApiError::invalid("référence de facture requise"));
    }
    let reference = budget::to_reference(&st.ctx.db, &studio_domain::Money::new(i.amount_micros, i.currency.clone()), &st.ctx.cfg.reference_currency).await?;
    let row: Value = sqlx::query_scalar(
        "INSERT INTO cost_ledger (owner_id, provider_id, entry_type, amount_micros, currency, reference_micros, note, invoice_ref) VALUES ($1,$2,'adjustment',$3,$4,$5,$6,$7) RETURNING to_jsonb(cost_ledger.*)",
    )
    .bind(u.owner)
    .bind(&i.provider_id)
    .bind(i.amount_micros)
    .bind(&i.currency)
    .bind(reference)
    .bind(&i.note)
    .bind(&i.invoice_ref)
    .fetch_one(&st.ctx.db)
    .await?;
    audit(&st.ctx.db, Some(u.user_id), "finance.invoice", None, "success", u.ip.as_deref(), json!({"provider": i.provider_id, "amount": i.amount_micros, "currency": i.currency}))
        .await;
    Ok((StatusCode::CREATED, Json(row)))
}

#[cfg(test)]
mod tests {
    use super::csv_cell;
    use serde_json::json;

    #[test]
    fn csv_escaping() {
        assert_eq!(csv_cell(&json!("a,b")), "\"a,b\"");
        assert_eq!(csv_cell(&json!("=HYPERLINK(1)")), "'=HYPERLINK(1)");
        assert_eq!(csv_cell(&json!(-12)), "-12");
        assert_eq!(csv_cell(&json!(null)), "");
    }
}
