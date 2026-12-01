//! Historique des événements de jobs et réveils (PostgreSQL NOTIFY, transactionnel).

use crate::Result;
use serde_json::Value;
use sqlx::PgExecutor;
use uuid::Uuid;

pub const CHANNEL_EVENTS: &str = "studio_job_events";
pub const CHANNEL_WAKE: &str = "studio_job_wake";

pub async fn record(db: impl PgExecutor<'_>, job: Uuid, owner: Uuid, kind: &str, data: Value) -> Result<()> {
    sqlx::query(
        "WITH e AS (INSERT INTO job_events (job_id, owner_id, kind, data) VALUES ($1, $2, $3, $4) RETURNING id)
         SELECT pg_notify($5, json_build_object('id', e.id, 'job_id', $1::text, 'owner_id', $2::text, 'kind', $3)::text) FROM e",
    )
    .bind(job)
    .bind(owner)
    .bind(kind)
    .bind(data)
    .bind(CHANNEL_EVENTS)
    .execute(db)
    .await?;
    Ok(())
}

/// Réveille les workers d'une file (évite d'attendre le prochain polling).
pub async fn wake(db: impl PgExecutor<'_>, queue: &str) {
    let _ = sqlx::query("SELECT pg_notify($1, $2)").bind(CHANNEL_WAKE).bind(queue).execute(db).await;
}

#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
pub struct EventRow {
    pub id: i64,
    pub job_id: Uuid,
    pub at: chrono::DateTime<chrono::Utc>,
    pub kind: String,
    pub data: Value,
}

pub async fn since(db: impl PgExecutor<'_>, owner: Uuid, after_id: i64, limit: i64) -> Result<Vec<EventRow>> {
    Ok(sqlx::query_as::<_, EventRow>("SELECT id, job_id, at, kind, data FROM job_events WHERE owner_id = $1 AND id > $2 ORDER BY id LIMIT $3")
        .bind(owner)
        .bind(after_id)
        .bind(limit)
        .fetch_all(db)
        .await?)
}

pub async fn for_job(db: impl PgExecutor<'_>, job: Uuid) -> Result<Vec<EventRow>> {
    Ok(sqlx::query_as::<_, EventRow>("SELECT id, job_id, at, kind, data FROM job_events WHERE job_id = $1 ORDER BY id").bind(job).fetch_all(db).await?)
}
