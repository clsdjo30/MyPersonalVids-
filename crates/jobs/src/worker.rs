//! Workers (AR-05, AR-13, AR-14) : une boucle par file, concurrence bornée par sémaphore,
//! bail prolongé par heartbeat, réveil immédiat via `LISTEN studio_job_wake`, et
//! maintenance périodique. Un arrêt (SIGTERM) laisse les jobs en cours finir ou, à défaut,
//! leur bail expire et ils sont repris par un autre worker sans perte.

use crate::orchestrator::{self, Exec};
use crate::repo::{self, JobRow};
use crate::{Ctx, ServiceError, benchmark, events, maintenance, pipeline, publish, render_job};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use studio_domain::job::RetryPolicy;
use studio_domain::job::Queue;
use studio_domain::{JobKind, JobStatus};
use tokio::sync::{Notify, Semaphore};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone)]
pub struct WorkerOptions {
    pub queues: Vec<Queue>,
    /// Exécuter la maintenance périodique dans ce processus.
    pub maintenance: bool,
    pub maintenance_every: Duration,
}

impl Default for WorkerOptions {
    fn default() -> Self {
        Self { queues: vec![Queue::Ai, Queue::Render, Queue::System], maintenance: true, maintenance_every: Duration::from_secs(60) }
    }
}

pub fn worker_id() -> String {
    let host = std::env::var("HOSTNAME").unwrap_or_else(|_| "local".into());
    format!("{host}-{}-{}", std::process::id(), &uuid::Uuid::new_v4().simple().to_string()[..8])
}

/// Lance les boucles de travail jusqu'à l'annulation du jeton.
pub async fn run(ctx: Ctx, opts: WorkerOptions, shutdown: CancellationToken) -> anyhow::Result<()> {
    let id = worker_id();
    tracing::info!(worker = %id, queues = ?opts.queues, "worker démarré");
    // Reprise immédiate des jobs orphelins d'un arrêt brutal (T05).
    match repo::recover_expired(&ctx.db).await {
        Ok(n) if n > 0 => tracing::warn!(n, "jobs repris après interruption"),
        Ok(_) => {}
        Err(e) => tracing::error!(error = %e, "reprise des baux"),
    }

    let notifiers: Arc<HashMap<&'static str, Arc<Notify>>> = Arc::new(opts.queues.iter().map(|q| (q.as_str(), Arc::new(Notify::new()))).collect());
    let mut tasks = tokio::task::JoinSet::new();

    {
        let ctx = ctx.clone();
        let n = notifiers.clone();
        let sd = shutdown.clone();
        tasks.spawn(async move { listen(ctx, n, sd).await });
    }
    for q in &opts.queues {
        let limit = match q {
            Queue::Ai => ctx.cfg.ai_concurrency,
            Queue::Render => ctx.cfg.render_concurrency,
            Queue::System => ctx.cfg.system_concurrency,
        }
        .max(1);
        let (ctx, sd, id) = (ctx.clone(), shutdown.clone(), id.clone());
        let notify = notifiers[q.as_str()].clone();
        let q = *q;
        tasks.spawn(async move { queue_loop(ctx, q, limit, id, notify, sd).await });
    }
    if opts.maintenance {
        let (ctx, sd, every) = (ctx.clone(), shutdown.clone(), opts.maintenance_every);
        tasks.spawn(async move {
            let mut t = tokio::time::interval(every);
            loop {
                tokio::select! {
                    _ = sd.cancelled() => break,
                    _ = t.tick() => match maintenance::tick(&ctx).await {
                        Ok(r) => tracing::debug!(report = ?r, "maintenance"),
                        Err(e) => tracing::error!(error = %e, "maintenance"),
                    }
                }
            }
        });
    }
    while tasks.join_next().await.is_some() {}
    tracing::info!(worker = %id, "worker arrêté");
    Ok(())
}

async fn listen(ctx: Ctx, notifiers: Arc<HashMap<&'static str, Arc<Notify>>>, sd: CancellationToken) {
    loop {
        let mut l = match sqlx::postgres::PgListener::connect_with(&ctx.db).await {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!(error = %e, "LISTEN indisponible, polling seul");
                tokio::select! { _ = sd.cancelled() => return, _ = tokio::time::sleep(Duration::from_secs(5)) => continue }
            }
        };
        if let Err(e) = l.listen(events::CHANNEL_WAKE).await {
            tracing::warn!(error = %e, "LISTEN");
            tokio::select! { _ = sd.cancelled() => return, _ = tokio::time::sleep(Duration::from_secs(5)) => continue }
        }
        loop {
            tokio::select! {
                _ = sd.cancelled() => return,
                m = l.recv() => match m {
                    Ok(n) => if let Some(x) = notifiers.get(n.payload()) { x.notify_one() },
                    Err(_) => break,
                }
            }
        }
    }
}

async fn queue_loop(ctx: Ctx, q: Queue, limit: usize, worker: String, notify: Arc<Notify>, sd: CancellationToken) {
    let sem = Arc::new(Semaphore::new(limit));
    let mut running = tokio::task::JoinSet::new();
    let poll = Duration::from_millis(ctx.cfg.poll_interval_ms.max(100));
    loop {
        while running.try_join_next().is_some() {}
        let permit = tokio::select! {
            _ = sd.cancelled() => break,
            p = sem.clone().acquire_owned() => match p { Ok(p) => p, Err(_) => break },
        };
        match repo::claim(&ctx.db, q.as_str(), &worker, ctx.cfg.lease_secs).await {
            Ok(Some(job)) => {
                let (ctx, worker) = (ctx.clone(), worker.clone());
                running.spawn(async move {
                    execute(&ctx, job, &worker).await;
                    drop(permit);
                });
                continue; // tenter de réserver le suivant immédiatement
            }
            Ok(None) => drop(permit),
            Err(e) => {
                drop(permit);
                tracing::error!(queue = q.as_str(), error = %e, "réservation de job");
            }
        }
        tokio::select! {
            _ = sd.cancelled() => break,
            _ = notify.notified() => {},
            _ = tokio::time::sleep(poll) => {},
        }
    }
    // Arrêt propre : laisser les jobs en cours se terminer (bornés par le délai du conteneur).
    while running.join_next().await.is_some() {}
}

/// Exécute un job réservé : heartbeat, dispatch, gestion d'erreur.
pub async fn execute(ctx: &Ctx, job: JobRow, worker: &str) {
    let cancel = Arc::new(AtomicBool::new(job.cancel_requested));
    let hb_stop = CancellationToken::new();
    let hb = {
        let (db, id, w, lease, cancel, stop) = (ctx.db.clone(), job.id, worker.to_string(), ctx.cfg.lease_secs, cancel.clone(), hb_stop.clone());
        tokio::spawn(async move {
            let every = Duration::from_secs((lease / 3).max(1) as u64);
            loop {
                tokio::select! {
                    _ = stop.cancelled() => break,
                    _ = tokio::time::sleep(every) => match repo::heartbeat(&db, id, &w, lease).await {
                        Ok(c) => if c { cancel.store(true, Ordering::SeqCst) },
                        Err(ServiceError::Conflict(_)) => { cancel.store(true, Ordering::SeqCst); break }
                        Err(e) => tracing::warn!(job = %id, error = %e, "heartbeat"),
                    }
                }
            }
        })
    };
    let span = tracing::info_span!("job", id = %job.id, kind = %job.kind);
    let _g = span.enter();
    let res = dispatch(ctx, job.clone(), worker, cancel).await;
    hb_stop.cancel();
    let _ = hb.await;
    if let Err(e) = res {
        tracing::warn!(error = %e, "échec du job");
        handle_error(ctx, &job, e).await;
    }
}

async fn dispatch(ctx: &Ctx, job: JobRow, worker: &str, cancel: Arc<AtomicBool>) -> crate::Result<()> {
    let Some(kind) = job.kind() else {
        repo::finish(&ctx.db, &job, JobStatus::Failed, None, Some(json!({"message": format!("type de job inconnu : {}", job.kind)}))).await?;
        return Ok(());
    };
    if job.cancel_requested && !matches!(kind, JobKind::Pipeline | JobKind::Benchmark) && job.provider_job_id.is_none() {
        repo::finish(&ctx.db, &job, JobStatus::Canceled, None, Some(json!({"message": "annulé par l'utilisateur"}))).await?;
        return Ok(());
    }
    match kind {
        JobKind::Render => render_job::run(ctx, job).await,
        JobKind::Pipeline => pipeline::run(ctx, job).await,
        JobKind::Benchmark => benchmark::run(ctx, job).await,
        JobKind::Publish => publish::run(ctx, job).await,
        JobKind::Maintenance => {
            let r = maintenance::tick(ctx).await?;
            repo::finish(&ctx.db, &job, JobStatus::Succeeded, Some(serde_json::to_value(&r)?), None).await?;
            Ok(())
        }
        _ => orchestrator::run(ctx, job, &Exec { worker: worker.to_string(), cancel }).await,
    }
}

/// Erreurs non gérées par le handler : transitoires (base, E/S) → relance avec backoff ;
/// sinon échec définitif. Les erreurs fournisseur sont déjà traitées par l'orchestrateur.
async fn handle_error(ctx: &Ctx, job: &JobRow, e: ServiceError) {
    let transient = matches!(e, ServiceError::Db(_) | ServiceError::Storage(_) | ServiceError::Internal(_));
    let cur = repo::get(&ctx.db, job.id).await.ok();
    let attempts = match cur.as_ref() {
        Some(j) if j.status().is_terminal() => return,
        Some(j) => j.attempts,
        None => return,
    };
    let msg = json!({"message": e.to_string()});
    let r = if transient && attempts < job.max_attempts {
        let n = repo::increment_attempt(&ctx.db, job.id).await.unwrap_or(attempts + 1);
        let delay = RetryPolicy::default().delay_ms(n as u32, rand::random::<f64>());
        repo::retry_later(&ctx.db, job, delay, msg).await
    } else {
        repo::finish(&ctx.db, job, JobStatus::Failed, None, Some(msg)).await.map(|_| ())
    };
    if let Err(e2) = r {
        tracing::error!(error = %e2, "impossible d'enregistrer l'échec (le bail expirera et le job sera repris)");
    }
}
