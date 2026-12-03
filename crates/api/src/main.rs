//! Binaire unique `studio` (ADR-001).
//!
//! ```text
//! studio migrate        applique les migrations
//! studio seed           importe config/catalog.yaml (idempotent)
//! studio serve          API HTTP
//! studio worker         workers (files ai, render, system) + maintenance
//! studio all            API + workers dans un seul processus (développement, petit hôte)
//! studio check-config   valide la configuration sans démarrer
//! ```

use clap::{Parser, Subcommand};
use std::net::SocketAddr;
use studio_api::config::AppConfig;
use studio_api::state::{self, AppState};
use studio_domain::job::Queue;
use studio_jobs::worker::{self, WorkerOptions};
use tokio_util::sync::CancellationToken;

#[derive(Parser)]
#[command(name = "studio", version, about = "Studio de production audiovisuelle IA")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    Migrate,
    Seed,
    Serve,
    Worker {
        /// Files traitées (ai, render, system), séparées par des virgules.
        #[arg(long, default_value = "ai,render,system")]
        queues: String,
        #[arg(long, default_value_t = true)]
        maintenance: bool,
    },
    All,
    CheckConfig,
}

fn init_tracing() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,tower_http=info"));
    if std::env::var("LOG_FORMAT").as_deref() == Ok("json") {
        tracing_subscriber::fmt().json().with_env_filter(filter).init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }
}

fn shutdown_token() -> CancellationToken {
    let t = CancellationToken::new();
    let c = t.clone();
    tokio::spawn(async move {
        let ctrl_c = tokio::signal::ctrl_c();
        #[cfg(unix)]
        {
            let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM");
            tokio::select! { _ = ctrl_c => {}, _ = term.recv() => {} }
        }
        #[cfg(not(unix))]
        let _ = ctrl_c.await;
        tracing::info!("arrêt demandé");
        c.cancel();
    });
    t
}

fn parse_queues(s: &str) -> anyhow::Result<Vec<Queue>> {
    s.split(',')
        .map(|q| match q.trim() {
            "ai" => Ok(Queue::Ai),
            "render" => Ok(Queue::Render),
            "system" => Ok(Queue::System),
            o => anyhow::bail!("file inconnue : {o}"),
        })
        .collect()
}

async fn seed(cfg: &AppConfig, db: &sqlx::PgPool) -> anyhow::Result<()> {
    let s = std::fs::read_to_string(&cfg.catalog_path).map_err(|e| anyhow::anyhow!("{} : {e}", cfg.catalog_path.display()))?;
    let (p, m) = studio_jobs::catalog::import(db, &studio_jobs::catalog::parse_yaml(&s)?).await?;
    tracing::info!(providers = p, models = m, "catalogue importé");
    Ok(())
}

async fn serve(st: AppState, sd: CancellationToken) -> anyhow::Result<()> {
    st.spawn_event_relay(sd.clone());
    let addr = st.cfg.listen;
    let app = studio_api::app(st);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, "API en écoute");
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).with_graceful_shutdown(async move { sd.cancelled().await }).await?;
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_tracing();
    let cli = Cli::parse();
    let cfg = AppConfig::from_env()?;
    tracing::info!(config = ?cfg, "configuration chargée");
    if matches!(cli.cmd, Cmd::CheckConfig) {
        println!("configuration valide ({})", cfg.env.as_str());
        return Ok(());
    }
    let db = state::connect_db(&cfg.database_url, 20).await?;
    match cli.cmd {
        Cmd::Migrate => {
            state::migrator().run(&db).await?;
            tracing::info!("migrations appliquées");
        }
        Cmd::Seed => seed(&cfg, &db).await?,
        Cmd::Serve => {
            let ctx = state::build_ctx(&cfg, db).await?;
            let st = AppState::new(cfg, ctx).await?;
            serve(st, shutdown_token()).await?;
        }
        Cmd::Worker { queues, maintenance } => {
            let ctx = state::build_ctx(&cfg, db).await?;
            worker::run(ctx, WorkerOptions { queues: parse_queues(&queues)?, maintenance, ..Default::default() }, shutdown_token()).await?;
        }
        Cmd::All => {
            if std::env::var("AUTO_MIGRATE").map(|v| v == "true" || v == "1").unwrap_or(cfg.env != studio_api::config::Env::SemiProd) {
                state::migrator().run(&db).await?;
                seed(&cfg, &db).await?;
            }
            let ctx = state::build_ctx(&cfg, db).await?;
            let sd = shutdown_token();
            let w = tokio::spawn(worker::run(ctx.clone(), WorkerOptions::default(), sd.clone()));
            let st = AppState::new(cfg, ctx).await?;
            serve(st, sd).await?;
            let _ = w.await;
        }
        Cmd::CheckConfig => unreachable!(),
    }
    Ok(())
}
