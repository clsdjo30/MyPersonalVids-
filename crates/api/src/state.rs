//! État partagé de l'application et construction des dépendances.

use crate::auth::oidc::Oidc;
use crate::config::AppConfig;
use crate::ratelimit::RateLimiter;
use std::sync::Arc;
use studio_jobs::Ctx;
use studio_providers::adapters::{elevenlabs, fal, heygen, local, mock, openai, replicate, runpod};
use studio_providers::http::secret_from_env;
use studio_providers::{Provider, Registry};
use tokio::sync::broadcast;

/// Événement de job diffusé au flux SSE (issu de `pg_notify`).
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct JobEvent {
    pub id: i64,
    pub job_id: String,
    pub owner_id: String,
    pub kind: String,
}

#[derive(Clone)]
pub struct AppState {
    pub ctx: Ctx,
    pub cfg: Arc<AppConfig>,
    pub oidc: Option<Arc<Oidc>>,
    pub limiter: Arc<RateLimiter>,
    pub events: broadcast::Sender<JobEvent>,
}

fn base(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.trim().is_empty())
}

/// Registre des fournisseurs. Les clés viennent de l'environnement (jamais de la base) ;
/// un fournisseur sans clé reste « non configuré » et n'est jamais appelé.
pub fn build_registry(cfg: &AppConfig) -> Registry {
    let wd = cfg.work_dir.join("providers");
    let list: Vec<Arc<dyn Provider>> = vec![
        Arc::new(mock::MockProvider::new(wd.join("mock"), std::env::var("MOCK_LATENCY_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(300))),
        Arc::new(local::LocalProvider::new(wd.join("local"))),
        Arc::new(local::OllamaProvider::new(base("OLLAMA_BASE_URL"))),
        Arc::new(runpod::RunpodProvider::new(base("RUNPOD_BASE_URL"), secret_from_env("RUNPOD_API_KEY"))),
        Arc::new(fal::FalProvider::new(base("FAL_BASE_URL"), secret_from_env("FAL_KEY"))),
        Arc::new(replicate::ReplicateProvider::new(base("REPLICATE_BASE_URL"), secret_from_env("REPLICATE_API_TOKEN"))),
        Arc::new(heygen::HeygenProvider::new(base("HEYGEN_BASE_URL"), secret_from_env("HEYGEN_API_KEY"))),
        Arc::new(elevenlabs::ElevenLabsProvider::new(base("ELEVENLABS_BASE_URL"), secret_from_env("ELEVENLABS_API_KEY"))),
        Arc::new(openai::OpenAiProvider::new(base("OPENAI_BASE_URL"), secret_from_env("OPENAI_API_KEY"))),
    ];
    Registry::new(list)
}

pub async fn connect_db(url: &str, max: u32) -> anyhow::Result<sqlx::PgPool> {
    Ok(sqlx::postgres::PgPoolOptions::new().max_connections(max).acquire_timeout(std::time::Duration::from_secs(10)).connect(url).await?)
}

pub fn migrator() -> sqlx::migrate::Migrator {
    sqlx::migrate!("../../migrations")
}

pub async fn build_ctx(cfg: &AppConfig, db: sqlx::PgPool) -> anyhow::Result<Ctx> {
    let store = studio_storage::MediaStore::new(&cfg.storage)?;
    std::fs::create_dir_all(&cfg.work_dir)?;
    let http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(120)).connect_timeout(std::time::Duration::from_secs(10)).build()?;
    Ok(Ctx { db, store, signer: studio_storage::UrlSigner::new(&cfg.signing_secret), registry: build_registry(cfg), cfg: Arc::new(cfg.jobs_config()), http })
}

impl AppState {
    pub async fn new(cfg: AppConfig, ctx: Ctx) -> anyhow::Result<Self> {
        let oidc = cfg.oidc.clone().map(|o| Arc::new(Oidc::new(o, ctx.http.clone())));
        let limiter = Arc::new(RateLimiter::new(cfg.redis_url.as_deref()).await);
        let (tx, _) = broadcast::channel(1024);
        Ok(Self { ctx, cfg: Arc::new(cfg), oidc, limiter, events: tx })
    }

    /// Relaye `studio_job_events` (PostgreSQL NOTIFY) vers les abonnés SSE.
    pub fn spawn_event_relay(&self, shutdown: tokio_util::sync::CancellationToken) {
        let (db, tx) = (self.ctx.db.clone(), self.events.clone());
        tokio::spawn(async move {
            loop {
                let mut l = match sqlx::postgres::PgListener::connect_with(&db).await {
                    Ok(l) => l,
                    Err(e) => {
                        tracing::warn!(error = %e, "relais d'événements : connexion");
                        tokio::select! { _ = shutdown.cancelled() => return, _ = tokio::time::sleep(std::time::Duration::from_secs(3)) => continue }
                    }
                };
                if l.listen(studio_jobs::events::CHANNEL_EVENTS).await.is_err() {
                    continue;
                }
                loop {
                    tokio::select! {
                        _ = shutdown.cancelled() => return,
                        m = l.recv() => match m {
                            Ok(n) => if let Ok(ev) = serde_json::from_str::<JobEvent>(n.payload()) { let _ = tx.send(ev); },
                            Err(_) => break,
                        }
                    }
                }
            }
        });
    }
}
