//! Création, confirmation et annulation des jobs (API-01, API-02, FI-01…FI-09).

use crate::orchestrator::{self, JobInput};
use crate::repo::{self, JobRow};
use crate::{Ctx, Result, ServiceError, budget, catalog, events};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use studio_domain::budget::Decision;
use studio_domain::selection::{self, Policy, Selection, SelectionMode};
use studio_domain::{JobKind, JobStatus};
use uuid::Uuid;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Constraints {
    /// Plafond explicite pour ce job (devise de référence, micro-unités).
    #[serde(default)]
    pub max_cost_micros: Option<i64>,
    /// Usage commercial des sorties : exclut les licences non commerciales.
    #[serde(default)]
    pub commercial_use: bool,
    #[serde(default)]
    pub min_quality: Option<f64>,
    /// Montant préapprouvé pour un repli plus coûteux (FI-06).
    #[serde(default)]
    pub preapproved_cap: Option<i64>,
    #[serde(default = "yes")]
    pub allow_fallback: bool,
    /// Dépense imputée au budget de tests (benchmarks, essais payants).
    #[serde(default)]
    pub is_test: bool,
    /// Restreint à certains fournisseurs (voix liée à un fournisseur, choix utilisateur).
    #[serde(default)]
    pub provider_ids: Vec<String>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone)]
pub struct NewJob {
    pub owner: Uuid,
    pub project: Option<Uuid>,
    pub parent: Option<Uuid>,
    pub kind: JobKind,
    pub input: Value,
    pub constraints: Constraints,
    pub mode: SelectionMode,
    pub model_id: Option<Uuid>,
    pub priority: i16,
    pub idempotency_key: Option<String>,
    pub confirmed: bool,
    /// Estimation fournie par l'appelant pour les jobs non IA (pipeline, benchmark, rendu).
    pub estimate_override: Option<i64>,
    pub max_attempts: i32,
}

impl NewJob {
    pub fn new(owner: Uuid, kind: JobKind, input: Value) -> Self {
        Self {
            owner,
            project: None,
            parent: None,
            kind,
            input,
            constraints: Constraints { allow_fallback: true, ..Default::default() },
            mode: SelectionMode::Balanced,
            model_id: None,
            priority: 0,
            idempotency_key: None,
            confirmed: false,
            estimate_override: None,
            max_attempts: 3,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Created {
    pub job: JobRow,
    /// `false` si la clé d'idempotence correspondait à un job existant.
    pub created: bool,
    pub selection: Option<Selection>,
    pub needs_confirmation: bool,
    pub budget_alert: bool,
}

/// Prévisualisation de la sélection et du coût (FI-01) sans rien créer.
pub async fn preview(ctx: &Ctx, nj: &NewJob) -> Result<(Option<Selection>, i64)> {
    if let Some(e) = nj.estimate_override {
        return Ok((None, e));
    }
    let Some(cap) = nj.kind.capability() else { return Ok((None, 0)) };
    let input: JobInput = serde_json::from_value(nj.input.clone())?;
    let preview_req = orchestrator::preview_request(ctx, nj.owner, nj.kind, &input).await?;
    let mut cands = catalog::candidates(ctx, cap, &preview_req, nj.constraints.commercial_use).await?;
    let allowed_providers = orchestrator::provider_restriction(ctx, nj.owner, &input, &nj.constraints).await?;
    if !allowed_providers.is_empty() {
        for (_, c) in cands.iter_mut() {
            if !allowed_providers.contains(&c.provider_id) {
                c.provider_enabled = false;
            }
        }
    }
    let policy = Policy {
        mode: nj.mode,
        manual_model: nj.model_id,
        max_cost: nj.constraints.max_cost_micros,
        min_samples: ctx.cfg.min_samples,
        min_quality: nj.constraints.min_quality,
        allow_simulated: ctx.cfg.allow_simulated,
    };
    let only: Vec<_> = cands.into_iter().map(|(_, c)| c).collect();
    let sel = selection::select(&only, &policy)?;
    let est = sel.ranked.first().map(|r| r.estimated_cost).unwrap_or(0);
    Ok((Some(sel), est))
}

pub async fn create(ctx: &Ctx, nj: NewJob) -> Result<Created> {
    if let Some(k) = &nj.idempotency_key {
        if k.is_empty() || k.len() > 200 {
            return Err(ServiceError::Invalid("clé d'idempotence invalide".into()));
        }
        let existing: Option<JobRow> = sqlx::query_as("SELECT * FROM jobs WHERE owner_id = $1 AND idempotency_key = $2").bind(nj.owner).bind(k).fetch_optional(&ctx.db).await?;
        if let Some(job) = existing {
            return Ok(Created { job, created: false, selection: None, needs_confirmation: false, budget_alert: false });
        }
    }
    if let Some(p) = nj.project {
        let ok: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM projects WHERE id = $1 AND owner_id = $2").bind(p).bind(nj.owner).fetch_optional(&ctx.db).await?;
        if ok.is_none() {
            return Err(ServiceError::NotFound("projet"));
        }
    }
    let (sel, estimate) = preview(ctx, &nj).await?;
    let (model_id, candidates, provider) = match &sel {
        Some(s) => {
            let first = s.ranked[0].model_id;
            let cands: Vec<Uuid> = if nj.constraints.allow_fallback { s.ranked.iter().map(|r| r.model_id).collect() } else { vec![first] };
            let prov: Option<(String,)> = sqlx::query_as("SELECT provider_id FROM models WHERE id = $1").bind(first).fetch_optional(&ctx.db).await?;
            (Some(first), cands, prov.map(|p| p.0))
        }
        None => (None, vec![], None),
    };
    let id = Uuid::new_v4();
    let mut tx = ctx.db.begin().await?;
    let decision = budget::evaluate_and_reserve(
        ctx,
        &mut tx,
        &budget::Reservation {
            owner: nj.owner,
            project: nj.project,
            job: id,
            provider: provider.as_deref(),
            model: model_id,
            production_type: nj.kind.production_type(),
            amount_ref: estimate,
            job_cap: nj.constraints.max_cost_micros,
            confirmed: nj.confirmed,
            is_test: nj.constraints.is_test,
            reserve: !matches!(nj.kind, JobKind::Pipeline | JobKind::Benchmark),
        },
    )
    .await?;
    let (status, alert) = match decision {
        Decision::Allow { alert } => (JobStatus::Queued, alert),
        Decision::NeedsConfirmation { alert } => (JobStatus::AwaitingConfirmation, alert),
        Decision::Deny { .. } => unreachable!("refus converti en erreur"),
    };
    let job: JobRow = sqlx::query_as(
        "INSERT INTO jobs (id, owner_id, project_id, parent_id, kind, queue, status, priority, input, constraints, selection_mode, model_id, candidates,
                           idempotency_key, cost_cap_micros, estimated_micros, currency, max_attempts, production_type)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19) RETURNING *",
    )
    .bind(id)
    .bind(nj.owner)
    .bind(nj.project)
    .bind(nj.parent)
    .bind(nj.kind.as_str())
    .bind(nj.kind.queue().as_str())
    .bind(status.as_str())
    .bind(nj.priority)
    .bind(&nj.input)
    .bind(serde_json::to_value(&nj.constraints)?)
    .bind(nj.mode.as_str())
    .bind(model_id)
    .bind(&candidates)
    .bind(&nj.idempotency_key)
    .bind(nj.constraints.max_cost_micros)
    .bind(estimate)
    .bind(&ctx.cfg.reference_currency)
    .bind(nj.max_attempts.clamp(1, 10))
    .bind(nj.kind.production_type())
    .fetch_one(&mut *tx)
    .await?;
    events::record(&mut *tx, id, nj.owner, "created", json!({"status": status.as_str(), "estimate": estimate, "selection": sel.as_ref().map(|s| &s.explanation)})).await?;
    if alert {
        events::record(&mut *tx, id, nj.owner, "budget_alert", json!({"message": "seuil d'alerte budgétaire atteint (70 %)"})).await?;
    }
    tx.commit().await?;
    if status == JobStatus::Queued {
        events::wake(&ctx.db, nj.kind.queue().as_str()).await;
    }
    Ok(Created { job, created: true, needs_confirmation: status == JobStatus::AwaitingConfirmation, selection: sel, budget_alert: alert })
}

/// Confirmation explicite d'une dépense au-delà du seuil (FI-09).
pub async fn confirm(ctx: &Ctx, owner: Uuid, id: Uuid) -> Result<JobRow> {
    let job = repo::get_owned(&ctx.db, id, owner).await?;
    if job.status() != JobStatus::AwaitingConfirmation {
        return Err(ServiceError::Conflict("ce job n'attend pas de confirmation".into()));
    }
    let constraints: Constraints = serde_json::from_value(job.constraints.clone()).unwrap_or_default();
    let provider: Option<(String,)> = match job.model_id {
        Some(m) => sqlx::query_as("SELECT provider_id FROM models WHERE id = $1").bind(m).fetch_optional(&ctx.db).await?,
        None => None,
    };
    let mut tx = ctx.db.begin().await?;
    budget::evaluate_and_reserve(
        ctx,
        &mut tx,
        &budget::Reservation {
            owner,
            project: job.project_id,
            job: job.id,
            provider: provider.as_ref().map(|p| p.0.as_str()),
            model: job.model_id,
            production_type: job.production_type.as_deref().unwrap_or("other"),
            amount_ref: job.estimated_micros,
            job_cap: job.cost_cap_micros,
            confirmed: true,
            is_test: constraints.is_test,
            reserve: !matches!(job.kind(), Some(JobKind::Pipeline | JobKind::Benchmark)),
        },
    )
    .await?;
    let updated: JobRow = sqlx::query_as("UPDATE jobs SET status = 'queued', run_after = now(), updated_at = now() WHERE id = $1 AND status = 'awaiting_confirmation' RETURNING *")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ServiceError::Conflict("déjà confirmé".into()))?;
    events::record(&mut *tx, id, owner, "confirmed", json!({"estimate": job.estimated_micros})).await?;
    tx.commit().await?;
    events::wake(&ctx.db, &updated.queue).await;
    Ok(updated)
}

/// Annulation : immédiate si le job n'a pas démarré, sinon demandée au worker qui annule
/// chez le fournisseur lorsque c'est possible.
pub async fn cancel(ctx: &Ctx, owner: Uuid, id: Uuid) -> Result<JobRow> {
    let job = repo::get_owned(&ctx.db, id, owner).await?;
    match job.status() {
        s if s.is_terminal() => Err(ServiceError::Conflict(format!("job déjà terminé ({s})"))),
        JobStatus::Queued | JobStatus::AwaitingConfirmation => {
            repo::finish(&ctx.db, &job, JobStatus::Canceled, None, Some(json!({"message": "annulé par l'utilisateur"}))).await?;
            cancel_children(ctx, &job).await?;
            repo::get(&ctx.db, id).await
        }
        _ => {
            sqlx::query("UPDATE jobs SET cancel_requested = true, updated_at = now() WHERE id = $1").bind(id).execute(&ctx.db).await?;
            events::record(&ctx.db, id, owner, "cancel_requested", json!({})).await?;
            cancel_children(ctx, &job).await?;
            repo::get(&ctx.db, id).await
        }
    }
}

async fn cancel_children(ctx: &Ctx, job: &JobRow) -> Result<()> {
    for c in repo::children(&ctx.db, job.id).await? {
        if !c.status().is_terminal() {
            Box::pin(cancel(ctx, job.owner_id, c.id)).await.ok();
        }
    }
    Ok(())
}
