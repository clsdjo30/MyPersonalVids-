//! Configuration par variables d'environnement (12-factor). Aucun secret n'a de valeur par
//! défaut hors environnement de développement ; la configuration est validée au démarrage.

use anyhow::{Context, bail};
use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Env {
    Dev,
    Test,
    SemiProd,
}

impl Env {
    pub fn as_str(self) -> &'static str {
        match self {
            Env::Dev => "dev",
            Env::Test => "test",
            Env::SemiProd => "semi-prod",
        }
    }
}

#[derive(Clone)]
pub struct OidcConfig {
    /// Issuer tel que vu par le navigateur et inscrit dans les jetons (`iss`).
    pub issuer: String,
    /// URL d'accès interne à Keycloak depuis le backend (réseau Docker), si différente.
    pub internal_url: Option<String>,
    pub client_id: String,
    pub client_secret: String,
    pub redirect_url: String,
    /// Audience attendue des jetons Bearer de l'API externe.
    pub api_audience: String,
    pub post_logout_redirect: String,
}

impl std::fmt::Debug for OidcConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OidcConfig").field("issuer", &self.issuer).field("client_id", &self.client_id).field("client_secret", &"***").finish()
    }
}

#[derive(Clone)]
pub struct AppConfig {
    pub env: Env,
    pub database_url: String,
    pub listen: SocketAddr,
    /// Origine de l'interface (CORS, contrôle d'origine anti-CSRF), ex. `https://studio.local`.
    pub app_origin: String,
    pub public_base_url: Option<String>,
    pub storage: studio_storage::StorageConfig,
    pub signing_secret: Vec<u8>,
    pub oidc: Option<OidcConfig>,
    /// Connexion de développement sans Keycloak (refusée en semi-production).
    pub dev_login: bool,
    pub session_ttl_hours: i64,
    pub cookie_secure: bool,
    pub redis_url: Option<String>,
    pub allow_simulated: bool,
    pub work_dir: PathBuf,
    pub catalog_path: PathBuf,
    pub static_dir: Option<PathBuf>,
    pub max_upload_bytes: u64,
    pub rate_limit_per_min: u32,
    pub ai_concurrency: usize,
    pub render_concurrency: usize,
    pub reference_currency: String,
    pub trust_proxy: bool,
}

impl std::fmt::Debug for AppConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppConfig")
            .field("env", &self.env)
            .field("listen", &self.listen)
            .field("app_origin", &self.app_origin)
            .field("oidc", &self.oidc)
            .field("dev_login", &self.dev_login)
            .field("redis", &self.redis_url.is_some())
            .field("allow_simulated", &self.allow_simulated)
            .finish_non_exhaustive()
    }
}

fn var(k: &str) -> Option<String> {
    std::env::var(k).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

fn flag(k: &str, default: bool) -> bool {
    var(k).map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")).unwrap_or(default)
}

fn num<T: std::str::FromStr>(k: &str, default: T) -> anyhow::Result<T> {
    match var(k) {
        Some(v) => v.parse().map_err(|_| anyhow::anyhow!("{k} invalide")),
        None => Ok(default),
    }
}

impl AppConfig {
    pub fn from_env() -> anyhow::Result<Self> {
        let env = match var("STUDIO_ENV").as_deref().unwrap_or("dev") {
            "dev" | "development" => Env::Dev,
            "test" => Env::Test,
            "semi-prod" | "semiprod" | "prod" | "production" => Env::SemiProd,
            other => bail!("STUDIO_ENV inconnu : {other}"),
        };
        let strict = env == Env::SemiProd;
        let database_url = var("DATABASE_URL").context("DATABASE_URL requis")?;
        let storage = match var("STORAGE_BACKEND").as_deref().unwrap_or("local") {
            "local" => studio_storage::StorageConfig::Local { root: var("STORAGE_LOCAL_ROOT").unwrap_or_else(|| "./data/media".into()).into() },
            "s3" => studio_storage::StorageConfig::S3 {
                bucket: var("S3_BUCKET").context("S3_BUCKET requis")?,
                region: var("S3_REGION").unwrap_or_else(|| "us-east-1".into()),
                endpoint: var("S3_ENDPOINT"),
                access_key: var("S3_ACCESS_KEY_ID").context("S3_ACCESS_KEY_ID requis")?,
                secret_key: var("S3_SECRET_ACCESS_KEY").context("S3_SECRET_ACCESS_KEY requis")?,
                allow_http: flag("S3_ALLOW_HTTP", false),
            },
            other => bail!("STORAGE_BACKEND inconnu : {other}"),
        };
        let signing_secret = match var("SIGNING_SECRET") {
            Some(s) if s.len() >= 32 => s.into_bytes(),
            Some(_) => bail!("SIGNING_SECRET doit faire au moins 32 caractères"),
            None if !strict => {
                tracing::warn!("SIGNING_SECRET absent : secret aléatoire éphémère (liens signés invalidés au redémarrage)");
                let mut b = [0u8; 32];
                rand::fill(&mut b);
                b.to_vec()
            }
            None => bail!("SIGNING_SECRET requis en semi-production"),
        };
        let oidc = match var("OIDC_ISSUER_URL") {
            Some(issuer) => Some(OidcConfig {
                issuer: issuer.trim_end_matches('/').to_owned(),
                internal_url: var("OIDC_INTERNAL_URL").map(|u| u.trim_end_matches('/').to_owned()),
                client_id: var("OIDC_CLIENT_ID").context("OIDC_CLIENT_ID requis")?,
                client_secret: var("OIDC_CLIENT_SECRET").context("OIDC_CLIENT_SECRET requis")?,
                redirect_url: var("OIDC_REDIRECT_URL").context("OIDC_REDIRECT_URL requis")?,
                api_audience: var("OIDC_API_AUDIENCE").unwrap_or_else(|| "studio-api".into()),
                post_logout_redirect: var("OIDC_POST_LOGOUT_REDIRECT").unwrap_or_else(|| "/".into()),
            }),
            None => None,
        };
        let dev_login = flag("AUTH_DEV_LOGIN", false);
        if strict && dev_login {
            bail!("AUTH_DEV_LOGIN est interdit en semi-production");
        }
        if strict && oidc.is_none() {
            bail!("OIDC_ISSUER_URL requis en semi-production (Keycloak)");
        }
        if oidc.is_none() && !dev_login {
            tracing::warn!("aucune méthode de connexion configurée : seules les routes publiques répondront");
        }
        let app_origin = var("APP_ORIGIN").unwrap_or_else(|| "http://localhost:5173".into());
        let cookie_secure = flag("COOKIE_SECURE", strict || app_origin.starts_with("https://"));
        if strict && !cookie_secure {
            bail!("COOKIE_SECURE=false interdit en semi-production");
        }
        Ok(Self {
            env,
            database_url,
            listen: var("LISTEN_ADDR").unwrap_or_else(|| "0.0.0.0:8080".into()).parse().context("LISTEN_ADDR invalide")?,
            app_origin: app_origin.trim_end_matches('/').to_owned(),
            public_base_url: var("PUBLIC_BASE_URL").map(|u| u.trim_end_matches('/').to_owned()),
            storage,
            signing_secret,
            oidc,
            dev_login,
            session_ttl_hours: num("SESSION_TTL_HOURS", 12)?,
            cookie_secure,
            redis_url: var("REDIS_URL"),
            allow_simulated: flag("ALLOW_SIMULATED", !strict),
            work_dir: var("WORK_DIR").unwrap_or_else(|| std::env::temp_dir().join("studio-work").display().to_string()).into(),
            catalog_path: var("CATALOG_PATH").unwrap_or_else(|| "config/catalog.yaml".into()).into(),
            static_dir: var("STATIC_DIR").map(Into::into),
            max_upload_bytes: num::<u64>("MAX_UPLOAD_MB", 2048)? * 1024 * 1024,
            rate_limit_per_min: num("RATE_LIMIT_PER_MIN", 600)?,
            ai_concurrency: num("AI_CONCURRENCY", 4)?,
            render_concurrency: num("RENDER_CONCURRENCY", 1)?,
            reference_currency: var("REFERENCE_CURRENCY").unwrap_or_else(|| "EUR".into()),
            trust_proxy: flag("TRUST_PROXY", true),
        })
    }

    /// Nom du cookie de session : préfixe `__Host-` (Secure, Path=/, sans Domain) dès que possible.
    pub fn session_cookie(&self) -> &'static str {
        if self.cookie_secure { "__Host-studio_session" } else { "studio_session" }
    }

    pub fn jobs_config(&self) -> studio_jobs::Config {
        studio_jobs::Config {
            reference_currency: self.reference_currency.clone(),
            allow_simulated: self.allow_simulated,
            public_base_url: self.public_base_url.clone(),
            work_dir: self.work_dir.clone(),
            ai_concurrency: self.ai_concurrency,
            render_concurrency: self.render_concurrency,
            ..Default::default()
        }
    }
}
