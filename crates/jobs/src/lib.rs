//! Services applicatifs du studio : file durable, budget, orchestrateur, pipelines,
//! benchmarks, rendu, publication et maintenance.
//!
//! PostgreSQL est la source de vérité (ADR-002) : jobs, réservations budgétaires et
//! événements sont écrits dans la même transaction.

pub mod assets;
pub mod benchmark;
pub mod budget;
pub mod catalog;
pub mod content;
pub mod events;
pub mod maintenance;
pub mod orchestrator;
pub mod pipeline;
pub mod publish;
pub mod render_job;
pub mod repo;
pub mod service;
pub mod worker;

use std::path::PathBuf;
use std::sync::Arc;
use studio_providers::Registry;
use studio_providers::http::UrlPolicy;
use studio_storage::{MediaStore, UrlSigner};

#[derive(Debug, Clone)]
pub struct Config {
    /// Devise de référence des budgets (ADR-005).
    pub reference_currency: String,
    /// Autoriser la sélection automatique des fournisseurs simulés (dev/test uniquement).
    pub allow_simulated: bool,
    /// Échantillons de benchmark requis avant promotion automatique d'un modèle (OR-07).
    pub min_samples: u32,
    /// Seuil de confirmation par défaut (micro-unités de référence), si aucun budget ne le précise.
    pub default_confirm_threshold: Option<i64>,
    /// URL publique de l'API (liens signés pour les workers distants quand le stockage est local).
    pub public_base_url: Option<String>,
    pub work_dir: PathBuf,
    pub url_policy: UrlPolicy,
    pub ai_concurrency: usize,
    pub render_concurrency: usize,
    pub system_concurrency: usize,
    pub provider_concurrency: usize,
    pub lease_secs: i64,
    pub poll_interval_ms: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            reference_currency: "EUR".into(),
            allow_simulated: true,
            min_samples: 3,
            default_confirm_threshold: Some(2_000_000),
            public_base_url: None,
            work_dir: std::env::temp_dir().join("studio-work"),
            url_policy: UrlPolicy::default(),
            ai_concurrency: 4,
            render_concurrency: 1,
            system_concurrency: 4,
            provider_concurrency: 2,
            lease_secs: 90,
            poll_interval_ms: 1000,
        }
    }
}

/// Contexte partagé (pool, stockage, fournisseurs, configuration).
#[derive(Clone)]
pub struct Ctx {
    pub db: sqlx::PgPool,
    pub store: MediaStore,
    pub signer: UrlSigner,
    pub registry: Registry,
    pub cfg: Arc<Config>,
    pub http: reqwest::Client,
}

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("{0} introuvable")]
    NotFound(&'static str),
    #[error("accès refusé")]
    Forbidden,
    #[error("requête invalide : {0}")]
    Invalid(String),
    #[error("conflit : {0}")]
    Conflict(String),
    #[error("budget dépassé ({scope}) : engagé {committed}, demandé {requested}, plafond {limit}")]
    BudgetExceeded { scope: String, limit: i64, committed: i64, requested: i64 },
    #[error("sélection impossible : {0}")]
    Selection(#[from] studio_domain::selection::SelectionError),
    #[error("fournisseur : {0}")]
    Provider(#[from] studio_providers::ProviderError),
    #[error("stockage : {0}")]
    Storage(#[from] studio_storage::StorageError),
    #[error("base de données : {0}")]
    Db(#[from] sqlx::Error),
    #[error("rendu : {0}")]
    Render(#[from] studio_render::RenderError),
    #[error("erreur interne : {0}")]
    Internal(String),
}

impl From<std::io::Error> for ServiceError {
    fn from(e: std::io::Error) -> Self {
        Self::Internal(e.to_string())
    }
}

impl From<serde_json::Error> for ServiceError {
    fn from(e: serde_json::Error) -> Self {
        Self::Invalid(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, ServiceError>;

pub fn now() -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now()
}
