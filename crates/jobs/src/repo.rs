//! Accès aux jobs : file PostgreSQL (`FOR UPDATE SKIP LOCKED`), baux, heartbeat, relances.

use crate::{Result, ServiceError, events};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{FromRow, PgExecutor, PgPool};
use studio_domain::JobStatus;
use uuid::Uuid;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct JobRow {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub project_id: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub kind: String,
    pub queue: String,
    pub status: String,
    pub priority: i16,
    pub input: Value,
    pub constraints: Value,
    pub output: Option<Value>,
    pub error: Option<Value>,
    pub selection_mode: String,
    pub model_id: Option<Uuid>,
    pub candidates: Vec<Uuid>,
    pub provider_job_id: Option<String>,
    pub idempotency_key: Option<String>,
    pub cost_cap_micros: Option<i64>,
    pub estimated_micros: i64,
    pub currency: String,
    pub progress: i16,
    pub attempts: i32,
    pub max_attempts: i32,
    pub run_after: DateTime<Utc>,
    pub lease_owner: Option<String>,
    pub lease_until: Option<DateTime<Utc>>,
    pub heartbeat_at: Option<DateTime<Utc>>,
    pub cancel_requested: bool,
    pub production_type: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

impl JobRow {
    pub fn status(&self) -> JobStatus {
        self.status.parse().unwrap_or(JobStatus::Failed)
    }
    pub fn kind(&self) -> Option<studio_domain::JobKind> {
        self.kind.parse().ok()
    }
}

pub async fn get(db: impl PgExecutor<'_>, id: Uuid) -> Result<JobRow> {
    sqlx::query_as::<_, JobRow>("SELECT * FROM jobs WHERE id = $1").bind(id).fetch_optional(db).await?.ok_or(ServiceError::NotFound("job"))
}

pub async fn get_owned(db: impl PgExecutor<'_>, id: Uuid, owner: Uuid) -> Result<JobRow> {
    sqlx::query_as::<_, JobRow>("SELECT * FROM jobs WHERE id = $1 AND owner_id = $2").bind(id).bind(owner).fetch_optional(db).await?.ok_or(ServiceError::NotFound("job"))
}

/// Réserve le prochain job prêt d'une file (`SKIP LOCKED` : plusieurs workers sans doublon).
pub async fn claim(db: &PgPool, queue: &str, worker: &str, lease_secs: i64) -> Result<Option<JobRow>> {
    let row = sqlx::query_as::<_, JobRow>(
        "WITH c AS (
            SELECT id FROM jobs
            WHERE queue = $1 AND status = 'queued' AND run_after <= now()
            ORDER BY priority DESC, run_after, created_at
            FOR UPDATE SKIP LOCKED LIMIT 1)
         UPDATE jobs j SET status = 'running', lease_owner = $2, lease_until = now() + make_interval(secs => $3),
             heartbeat_at = now(), started_at = COALESCE(j.started_at, now()), updated_at = now()
         FROM c WHERE j.id = c.id RETURNING j.*",
    )
    .bind(queue)
    .bind(worker)
    .bind(lease_secs as f64)
    .fetch_optional(db)
    .await?;
    if let Some(j) = &row {
        events::record(db, j.id, j.owner_id, "running", serde_json::json!({"worker": worker})).await?;
    }
    Ok(row)
}

/// Prolonge le bail ; renvoie `cancel_requested`. Échoue si le bail a été perdu.
pub async fn heartbeat(db: &PgPool, id: Uuid, worker: &str, lease_secs: i64) -> Result<bool> {
    let r: Option<(bool,)> = sqlx::query_as(
        "UPDATE jobs SET lease_until = now() + make_interval(secs => $3), heartbeat_at = now()
         WHERE id = $1 AND lease_owner = $2 AND status IN ('running','waiting_provider') RETURNING cancel_requested",
    )
    .bind(id)
    .bind(worker)
    .bind(lease_secs as f64)
    .fetch_optional(db)
    .await?;
    r.map(|x| x.0).ok_or_else(|| ServiceError::Conflict("bail perdu".into()))
}

pub async fn set_progress(db: &PgPool, id: Uuid, owner: Uuid, status: JobStatus, progress: i16, detail: Option<&str>) -> Result<()> {
    sqlx::query("UPDATE jobs SET status = $2, progress = GREATEST(progress, $3), updated_at = now() WHERE id = $1 AND status IN ('running','waiting_provider')")
        .bind(id)
        .bind(status.as_str())
        .bind(progress.clamp(0, 100))
        .execute(db)
        .await?;
    events::record(db, id, owner, "progress", serde_json::json!({"status": status.as_str(), "progress": progress, "detail": detail})).await
}

pub async fn set_provider_job(db: &PgPool, id: Uuid, model: Uuid, provider_job_id: Option<&str>) -> Result<()> {
    sqlx::query("UPDATE jobs SET model_id = $2, provider_job_id = $3, updated_at = now() WHERE id = $1").bind(id).bind(model).bind(provider_job_id).execute(db).await?;
    Ok(())
}

pub async fn increment_attempt(db: &PgPool, id: Uuid) -> Result<i32> {
    let (n,): (i32,) = sqlx::query_as("UPDATE jobs SET attempts = attempts + 1 WHERE id = $1 RETURNING attempts").bind(id).fetch_one(db).await?;
    Ok(n)
}

/// Termine un job (succès / échec / annulation). Idempotent : sans effet si déjà terminal.
pub async fn finish(db: &PgPool, job: &JobRow, status: JobStatus, output: Option<Value>, error: Option<Value>) -> Result<bool> {
    let mut tx = db.begin().await?;
    let r = sqlx::query(
        "UPDATE jobs SET status = $2, output = COALESCE($3, output), error = $4, progress = CASE WHEN $2 = 'succeeded' THEN 100 ELSE progress END,
            lease_owner = NULL, lease_until = NULL, finished_at = now(), updated_at = now()
         WHERE id = $1 AND status NOT IN ('succeeded','failed','canceled')",
    )
    .bind(job.id)
    .bind(status.as_str())
    .bind(&output)
    .bind(&error)
    .execute(&mut *tx)
    .await?;
    if r.rows_affected() == 0 {
        tx.rollback().await?;
        return Ok(false);
    }
    crate::budget::release_reservation(&mut tx, job.id).await?;
    events::record(&mut *tx, job.id, job.owner_id, status.as_str(), serde_json::json!({"output": output, "error": error})).await?;
    // Réveille le parent (pipeline, benchmark) pour qu'il passe à l'étape suivante.
    if let Some(parent) = job.parent_id {
        sqlx::query("UPDATE jobs SET run_after = now() WHERE id = $1 AND status = 'queued'").bind(parent).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    events::wake(db, &job.queue).await;
    Ok(true)
}

/// Remet en file avec backoff (erreur transitoire) ou échoue définitivement si le nombre
/// maximal de tentatives est atteint.
pub async fn retry_later(db: &PgPool, job: &JobRow, delay_ms: u64, error: Value) -> Result<()> {
    sqlx::query(
        "UPDATE jobs SET status = 'queued', run_after = now() + make_interval(secs => $2), error = $3, lease_owner = NULL, lease_until = NULL, updated_at = now()
         WHERE id = $1 AND status IN ('running','waiting_provider')",
    )
    .bind(job.id)
    .bind(delay_ms as f64 / 1000.0)
    .bind(&error)
    .execute(db)
    .await?;
    events::record(db, job.id, job.owner_id, "retry_scheduled", serde_json::json!({"delay_ms": delay_ms, "error": error})).await
}

/// Remet en file sans consommer de tentative (parent en attente de ses enfants).
pub async fn requeue_waiting(db: &PgPool, job: &JobRow, delay_ms: u64, output: Option<Value>) -> Result<()> {
    sqlx::query(
        "UPDATE jobs SET status = 'queued', run_after = now() + make_interval(secs => $2), output = COALESCE($3, output), lease_owner = NULL, lease_until = NULL, updated_at = now()
         WHERE id = $1 AND status IN ('running','waiting_provider')",
    )
    .bind(job.id)
    .bind(delay_ms as f64 / 1000.0)
    .bind(output)
    .execute(db)
    .await?;
    Ok(())
}

/// Reprise après interruption (AR-14, T05) : les jobs dont le bail a expiré repartent en
/// file. Le `provider_job_id` est conservé : le worker reprendra le suivi au lieu de
/// resoumettre (pas de double facturation).
pub async fn recover_expired(db: &PgPool) -> Result<u64> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE jobs SET status = 'queued', lease_owner = NULL, lease_until = NULL, run_after = now(), updated_at = now()
         WHERE status IN ('running','waiting_provider') AND lease_until < now() RETURNING id, owner_id",
    )
    .fetch_all(db)
    .await?;
    for (id, owner) in &rows {
        events::record(db, *id, *owner, "recovered", serde_json::json!({"reason": "bail expiré (worker interrompu)"})).await?;
    }
    Ok(rows.len() as u64)
}

pub async fn children(db: &PgPool, parent: Uuid) -> Result<Vec<JobRow>> {
    Ok(sqlx::query_as::<_, JobRow>("SELECT * FROM jobs WHERE parent_id = $1 ORDER BY created_at").bind(parent).fetch_all(db).await?)
}

pub async fn list(db: &PgPool, owner: Uuid, project: Option<Uuid>, status: Option<&str>, kind: Option<&str>, limit: i64, offset: i64) -> Result<Vec<JobRow>> {
    Ok(sqlx::query_as::<_, JobRow>(
        "SELECT * FROM jobs WHERE owner_id = $1 AND ($2::uuid IS NULL OR project_id = $2) AND ($3::text IS NULL OR status = $3) AND ($4::text IS NULL OR kind = $4)
         ORDER BY created_at DESC LIMIT $5 OFFSET $6",
    )
    .bind(owner)
    .bind(project)
    .bind(status)
    .bind(kind)
    .bind(limit.clamp(1, 200))
    .bind(offset.max(0))
    .fetch_all(db)
    .await?)
}
