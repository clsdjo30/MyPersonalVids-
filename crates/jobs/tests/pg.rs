//! Tests d'intégration PostgreSQL du moteur de jobs (T05, FI-01…FI-09, AR-13, AR-14).
//!
//! Requiert `STUDIO_TEST_DATABASE_URL` (URL d'administration, ex.
//! `postgres://studio:studio-dev@localhost:5432/postgres`). Chaque test crée sa propre base
//! éphémère et la supprime ensuite. Sans la variable, les tests sont ignorés (message).
//! Aucun appel réseau : seul le fournisseur simulé (médias réels FFmpeg) est utilisé.

use serde_json::json;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, Executor, PgPool};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use studio_domain::{JobKind, JobStatus};
use studio_jobs::service::{self, NewJob};
use studio_jobs::{Config, Ctx, ServiceError, catalog, repo, worker};
use studio_providers::Registry;
use studio_providers::adapters::{local::LocalProvider, mock::MockProvider};
use studio_storage::{MediaStore, StorageConfig, UrlSigner};
use uuid::Uuid;

struct TestDb {
    admin: String,
    name: String,
    pool: PgPool,
}

impl TestDb {
    async fn drop_db(self) {
        self.pool.close().await;
        let mut c = PgConnectOptions::from_str(&self.admin).unwrap().connect().await.unwrap();
        let _ = c.execute(sqlx::AssertSqlSafe(format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", self.name))).await;
    }
}

async fn test_db() -> Option<TestDb> {
    let Ok(admin) = std::env::var("STUDIO_TEST_DATABASE_URL") else {
        eprintln!("STUDIO_TEST_DATABASE_URL absent : test PostgreSQL ignoré");
        return None;
    };
    let name = format!("studio_test_{}", Uuid::new_v4().simple());
    let mut c = PgConnectOptions::from_str(&admin).expect("url").connect().await.expect("connexion admin");
    c.execute(sqlx::AssertSqlSafe(format!("CREATE DATABASE \"{name}\""))).await.expect("création base");
    let opts = PgConnectOptions::from_str(&admin).unwrap().database(&name);
    let pool = PgPoolOptions::new().max_connections(20).connect_with(opts).await.expect("pool");
    let migrator = sqlx::migrate::Migrator::new(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../migrations"))).await.expect("migrations");
    migrator.run(&pool).await.expect("application des migrations");
    Some(TestDb { admin, name, pool })
}

async fn ctx(db: &TestDb, work: &std::path::Path) -> Ctx {
    let yaml = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../config/catalog.yaml")).unwrap();
    catalog::import(&db.pool, &catalog::parse_yaml(&yaml).unwrap()).await.expect("import catalogue");
    let store = MediaStore::new(&StorageConfig::Local { root: work.join("media") }).unwrap();
    let registry = Registry::new(vec![Arc::new(MockProvider::new(work.join("mock"), 0)), Arc::new(LocalProvider::new(work.join("local")))]);
    let cfg = Config { work_dir: work.join("work"), lease_secs: 30, poll_interval_ms: 100, ..Default::default() };
    Ctx { db: db.pool.clone(), store, signer: UrlSigner::new(b"test-secret-not-used-in-prod-000"), registry, cfg: Arc::new(cfg), http: reqwest::Client::new() }
}

async fn user(db: &PgPool) -> Uuid {
    sqlx::query_scalar("INSERT INTO users (oidc_sub, email, roles) VALUES ($1, 'test@example.invalid', '{admin}') RETURNING id")
        .bind(Uuid::new_v4().to_string())
        .fetch_one(db)
        .await
        .unwrap()
}

fn tts(owner: Uuid, text: &str) -> NewJob {
    NewJob::new(owner, JobKind::Tts, json!({"text": text, "language": "fr"}))
}

/// Exécute les jobs prêts d'une file jusqu'à épuisement (worker synchrone de test).
async fn drain(ctx: &Ctx, queue: &str, max: usize) -> usize {
    let mut n = 0;
    for _ in 0..max {
        match repo::claim(&ctx.db, queue, "test-worker", ctx.cfg.lease_secs).await.unwrap() {
            Some(j) => {
                worker::execute(ctx, j, "test-worker").await;
                n += 1;
            }
            None => break,
        }
    }
    n
}

macro_rules! db_or_skip {
    () => {
        match test_db().await {
            Some(d) => d,
            None => return,
        }
    };
}

#[tokio::test]
async fn migrations_and_catalog_import_are_idempotent() {
    let db = db_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let c = ctx(&db, dir.path()).await;
    // Un tarif modifié dans l'interface survit au réimport (FI-12).
    let (id,): (Uuid,) = sqlx::query_as("SELECT id FROM models WHERE slug = 'mock-voice'").fetch_one(&c.db).await.unwrap();
    sqlx::query("UPDATE models SET pricing = jsonb_set(pricing, '{price_micros}', '7'), pricing_overridden = true WHERE id = $1").bind(id).execute(&c.db).await.unwrap();
    let yaml = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../config/catalog.yaml")).unwrap();
    catalog::import(&c.db, &catalog::parse_yaml(&yaml).unwrap()).await.unwrap();
    let (p,): (i64,) = sqlx::query_as("SELECT (pricing->>'price_micros')::bigint FROM models WHERE id = $1").bind(id).fetch_one(&c.db).await.unwrap();
    assert_eq!(p, 7);
    // Les fournisseurs commerciaux restent désactivés par défaut.
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM providers WHERE kind IN ('commercial','runpod') AND enabled").fetch_one(&c.db).await.unwrap();
    assert_eq!(n, 0);
    db.drop_db().await;
}

#[tokio::test]
async fn claim_never_hands_the_same_job_twice() {
    let db = db_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let c = ctx(&db, dir.path()).await;
    let owner = user(&c.db).await;
    for i in 0..12 {
        service::create(&c, tts(owner, &format!("phrase {i}"))).await.unwrap();
    }
    let mut set = tokio::task::JoinSet::new();
    for w in 0..6 {
        let db = c.db.clone();
        set.spawn(async move {
            let mut got = vec![];
            while let Some(j) = repo::claim(&db, "ai", &format!("w{w}"), 30).await.unwrap() {
                got.push(j.id);
            }
            got
        });
    }
    let mut all = vec![];
    while let Some(r) = set.join_next().await {
        all.extend(r.unwrap());
    }
    let n = all.len();
    all.sort();
    all.dedup();
    assert_eq!(n, 12);
    assert_eq!(all.len(), 12, "un job a été réservé deux fois");
    db.drop_db().await;
}

#[tokio::test]
async fn tts_job_runs_end_to_end_with_cost_and_asset() {
    let db = db_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let c = ctx(&db, dir.path()).await;
    let owner = user(&c.db).await;
    let created = service::create(&c, tts(owner, "Bonjour, ceci est un test de bout en bout.")).await.unwrap();
    assert!(created.created);
    assert!(created.job.estimated_micros > 0, "estimation avant génération (FI-01)");
    assert_eq!(created.job.status(), JobStatus::Queued);
    assert_eq!(drain(&c, "ai", 5).await, 1);
    let job = repo::get(&c.db, created.job.id).await.unwrap();
    assert_eq!(job.status(), JobStatus::Succeeded, "erreur : {:?}", job.error);
    let asset: Uuid = job.output.as_ref().and_then(|o| o["primary_asset_id"].as_str()).unwrap().parse().unwrap();
    let (kind, simulated, size): (String, bool, i64) =
        sqlx::query_as("SELECT kind, maturity = 'simulated', size_bytes FROM assets WHERE id = $1").bind(asset).fetch_one(&c.db).await.unwrap();
    assert_eq!(kind, "audio");
    assert!(simulated, "les sorties simulées sont marquées comme telles");
    assert!(size > 1000);
    // Réservation libérée, coût réel enregistré.
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT entry_type, reference_micros FROM cost_ledger WHERE job_id = $1 ORDER BY created_at").bind(job.id).fetch_all(&c.db).await.unwrap();
    let kinds: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    assert!(kinds.contains(&"reserved") && kinds.contains(&"released") && (kinds.contains(&"actual") || kinds.contains(&"pending_confirmation")), "{kinds:?}");
    let reserved: i64 = rows.iter().filter(|r| r.0 == "reserved" || r.0 == "released").map(|r| if r.0 == "reserved" { r.1 } else { -r.1.abs() }).sum();
    assert_eq!(reserved, 0, "réservation non soldée");
    // Idempotence : même clé → même job.
    let mut nj = tts(owner, "x");
    nj.idempotency_key = Some("cle-1".into());
    let a = service::create(&c, nj.clone()).await.unwrap();
    let b = service::create(&c, nj).await.unwrap();
    assert_eq!(a.job.id, b.job.id);
    assert!(!b.created);
    db.drop_db().await;
}

#[tokio::test]
async fn budget_is_never_exceeded_under_concurrency() {
    let db = db_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let c = ctx(&db, dir.path()).await;
    let owner = user(&c.db).await;
    let (est,) = {
        let s = service::preview(&c, &tts(owner, &"a".repeat(400))).await.unwrap();
        (s.1,)
    };
    assert!(est > 0);
    // Budget mensuel = 3 estimations et demie ; seuil de confirmation au-dessus.
    let limit = est * 7 / 2;
    sqlx::query("INSERT INTO budgets (owner_id, scope, limit_micros, confirm_threshold_micros) VALUES ($1, 'monthly', $2, $3)")
        .bind(owner)
        .bind(limit)
        .bind(limit * 10)
        .execute(&c.db)
        .await
        .unwrap();
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let c = c.clone();
        set.spawn(async move { service::create(&c, tts(owner, &"a".repeat(400))).await });
    }
    let (mut ok, mut denied) = (0, 0);
    while let Some(r) = set.join_next().await {
        match r.unwrap() {
            Ok(_) => ok += 1,
            Err(ServiceError::BudgetExceeded { .. }) => denied += 1,
            Err(e) => panic!("erreur inattendue {e}"),
        }
    }
    assert_eq!(ok, 3, "réservations acceptées");
    assert_eq!(denied, 7);
    db.drop_db().await;
}

#[tokio::test]
async fn confirmation_required_above_threshold() {
    let db = db_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let c = ctx(&db, dir.path()).await;
    let owner = user(&c.db).await;
    sqlx::query("INSERT INTO budgets (owner_id, scope, limit_micros, confirm_threshold_micros) VALUES ($1, 'monthly', 100000000, 1)").bind(owner).execute(&c.db).await.unwrap();
    let created = service::create(&c, tts(owner, "Texte assez long pour dépasser le seuil.")).await.unwrap();
    assert!(created.needs_confirmation);
    assert_eq!(created.job.status(), JobStatus::AwaitingConfirmation);
    assert!(repo::claim(&c.db, "ai", "w", 30).await.unwrap().is_none(), "un job non confirmé ne doit pas partir");
    let j = service::confirm(&c, owner, created.job.id).await.unwrap();
    assert_eq!(j.status(), JobStatus::Queued);
    assert!(service::confirm(&c, owner, created.job.id).await.is_err(), "double confirmation refusée");
    db.drop_db().await;
}

#[tokio::test]
async fn cancel_queued_job_releases_reservation() {
    let db = db_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let c = ctx(&db, dir.path()).await;
    let owner = user(&c.db).await;
    let created = service::create(&c, tts(owner, "annule-moi")).await.unwrap();
    let j = service::cancel(&c, owner, created.job.id).await.unwrap();
    assert_eq!(j.status(), JobStatus::Canceled);
    let (net,): (Option<i64>,) = sqlx::query_as(
        "SELECT sum(CASE WHEN entry_type = 'reserved' THEN reference_micros WHEN entry_type = 'released' THEN -abs(reference_micros) ELSE 0 END)::bigint FROM cost_ledger WHERE job_id = $1",
    )
    .bind(j.id)
    .fetch_one(&c.db)
    .await
    .unwrap();
    assert_eq!(net.unwrap_or(0), 0);
    // Un autre propriétaire ne peut ni voir ni annuler le job.
    let other = user(&c.db).await;
    assert!(matches!(service::cancel(&c, other, j.id).await, Err(ServiceError::NotFound(_))));
    db.drop_db().await;
}

#[tokio::test]
async fn interrupted_job_is_recovered_without_resubmission() {
    // T05 : un worker meurt pendant le suivi d'un job distant.
    let db = db_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let c = ctx(&db, dir.path()).await;
    let owner = user(&c.db).await;
    let created = service::create(&c, tts(owner, "reprise après coupure")).await.unwrap();
    let j = repo::claim(&c.db, "ai", "worker-mort", 30).await.unwrap().unwrap();
    sqlx::query("UPDATE jobs SET status = 'waiting_provider', provider_job_id = 'mock-ancien', lease_until = now() - interval '1 second' WHERE id = $1")
        .bind(j.id)
        .execute(&c.db)
        .await
        .unwrap();
    assert!(repo::heartbeat(&c.db, j.id, "autre", 30).await.is_err(), "bail d'un autre worker");
    assert_eq!(repo::recover_expired(&c.db).await.unwrap(), 1);
    let j = repo::get(&c.db, created.job.id).await.unwrap();
    assert_eq!(j.status(), JobStatus::Queued);
    assert_eq!(j.provider_job_id.as_deref(), Some("mock-ancien"), "le suivi distant est conservé");
    let ev: Vec<(String,)> = sqlx::query_as("SELECT kind FROM job_events WHERE job_id = $1").bind(j.id).fetch_all(&c.db).await.unwrap();
    assert!(ev.iter().any(|e| e.0 == "recovered"));
    db.drop_db().await;
}

#[tokio::test]
async fn transient_provider_failure_retries_then_succeeds() {
    let db = db_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let c = ctx(&db, dir.path()).await;
    let owner = user(&c.db).await;
    let nj = NewJob::new(owner, JobKind::Tts, json!({"text": "erreur puis succès", "extra": {"simulate": "server_error_once"}}));
    let created = service::create(&c, nj).await.unwrap();
    for _ in 0..6 {
        drain(&c, "ai", 3).await;
        sqlx::query("UPDATE jobs SET run_after = now() WHERE id = $1 AND status = 'queued'").bind(created.job.id).execute(&c.db).await.unwrap();
        if repo::get(&c.db, created.job.id).await.unwrap().status().is_terminal() {
            break;
        }
    }
    let j = repo::get(&c.db, created.job.id).await.unwrap();
    assert_eq!(j.status(), JobStatus::Succeeded, "{:?}", j.error);
    let (attempts,): (i64,) = sqlx::query_as("SELECT count(*) FROM job_attempts WHERE job_id = $1").bind(j.id).fetch_one(&c.db).await.unwrap();
    assert!(attempts >= 2, "au moins une relance ({attempts})");
    db.drop_db().await;
}

#[tokio::test]
async fn non_retryable_failure_fails_cleanly() {
    let db = db_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let c = ctx(&db, dir.path()).await;
    let owner = user(&c.db).await;
    let mut nj = NewJob::new(owner, JobKind::Tts, json!({"text": "contenu refusé", "extra": {"simulate": "content_rejected"}}));
    nj.constraints.allow_fallback = false;
    let created = service::create(&c, nj).await.unwrap();
    for _ in 0..4 {
        drain(&c, "ai", 3).await;
        sqlx::query("UPDATE jobs SET run_after = now() WHERE id = $1 AND status = 'queued'").bind(created.job.id).execute(&c.db).await.unwrap();
    }
    let j = repo::get(&c.db, created.job.id).await.unwrap();
    assert_eq!(j.status(), JobStatus::Failed);
    assert!(j.error.is_some());
    db.drop_db().await;
}

#[tokio::test]
async fn worker_loop_processes_and_stops_gracefully() {
    let db = db_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let c = ctx(&db, dir.path()).await;
    let owner = user(&c.db).await;
    let ids: Vec<Uuid> = {
        let mut v = vec![];
        for i in 0..3 {
            v.push(service::create(&c, tts(owner, &format!("boucle {i}"))).await.unwrap().job.id);
        }
        v
    };
    let sd = tokio_util::sync::CancellationToken::new();
    let h = tokio::spawn(worker::run(c.clone(), worker::WorkerOptions { maintenance: false, ..Default::default() }, sd.clone()));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM jobs WHERE id = ANY($1) AND status = 'succeeded'").bind(&ids).fetch_one(&c.db).await.unwrap();
        if n == 3 {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "le worker n'a pas traité les jobs");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    sd.cancel();
    tokio::time::timeout(Duration::from_secs(10), h).await.expect("arrêt propre").unwrap().unwrap();
    db.drop_db().await;
}

#[tokio::test]
async fn ad_pipeline_produces_a_valid_export() {
    // PARC-01 : brief → script → voix → avatar → plan produit → montage → export (simulé).
    let db = db_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let c = ctx(&db, dir.path()).await;
    let owner = user(&c.db).await;
    let project: Uuid = sqlx::query_scalar("INSERT INTO projects (owner_id, name) VALUES ($1, 'Projet test') RETURNING id").bind(owner).fetch_one(&c.db).await.unwrap();
    let portrait = dir.path().join("portrait.png");
    let st =
        tokio::process::Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=720x1280", "-frames:v", "1", "-y"]).arg(&portrait).status().await.unwrap();
    assert!(st.success());
    let na = studio_jobs::assets::NewAsset {
        owner,
        project: Some(project),
        name: "portrait",
        source: "upload",
        simulated: false,
        job: None,
        retention: "keep",
        metadata: json!({}),
        tags: vec![],
    };
    let photo = studio_jobs::assets::ingest_file(&c, &portrait, &na).await.unwrap();
    let input = studio_jobs::pipeline::AdPipelineInput {
        avatar_image_asset_id: Some(photo.id),
        brief: serde_json::from_value(json!({"brand": "Maison Test", "product": "gourde isotherme", "audience": "sportifs", "template": "ugc", "duration_s": 8, "tone": "enthousiaste", "cta": "Découvrez-la", "affiliate": true})).unwrap(),
        broll: true,
        ai_label: true,
        ..Default::default()
    };
    let (est, details) = studio_jobs::pipeline::estimate(&c, owner, Some(project), &input).await.unwrap();
    assert!(est > 0, "{details:?}");
    let mut nj = NewJob::new(owner, JobKind::Pipeline, json!({"pipeline": input}));
    nj.project = Some(project);
    nj.estimate_override = Some(est);
    nj.confirmed = true;
    let created = service::create(&c, nj).await.unwrap();
    let sd = tokio_util::sync::CancellationToken::new();
    let h = tokio::spawn(worker::run(c.clone(), worker::WorkerOptions { maintenance: false, ..Default::default() }, sd.clone()));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(240);
    let job = loop {
        let j = repo::get(&c.db, created.job.id).await.unwrap();
        if j.status().is_terminal() {
            break j;
        }
        assert!(tokio::time::Instant::now() < deadline, "pipeline bloqué : {:?}", j.output);
        tokio::time::sleep(Duration::from_millis(300)).await;
    };
    sd.cancel();
    let _ = tokio::time::timeout(Duration::from_secs(30), h).await;
    assert_eq!(job.status(), JobStatus::Succeeded, "{:?} / {:?}", job.error, job.output);
    let out = job.output.unwrap();
    assert_eq!(out["simulated"], json!(true), "le résultat doit être signalé comme simulé");
    let export: Uuid = out["export_asset_id"].as_str().unwrap().parse().unwrap();
    let a = studio_jobs::assets::get_owned(&c.db, export, owner).await.unwrap();
    let local = dir.path().join("export.mp4");
    c.store.download_to(&a.storage_key, &local).await.unwrap();
    let report = studio_render::probe(&local).await.unwrap();
    assert_eq!((report.width, report.height), (Some(1080), Some(1920)));
    assert!(report.audio_codec.is_some());
    assert!(report.duration_ms > 3000);
    // Script affilié : divulgation présente ; sous-titres SRT produits.
    let (spoken,): (String,) = sqlx::query_as("SELECT hook || ' ' || body || ' ' || cta FROM scripts WHERE id = $1")
        .bind(out["script_id"].as_str().unwrap().parse::<Uuid>().unwrap())
        .fetch_one(&c.db)
        .await
        .unwrap();
    let l = spoken.to_lowercase();
    assert!(l.contains("affili") || l.contains("partenariat") || l.contains("#ad"), "divulgation absente : {spoken}");
    db.drop_db().await;
}

#[tokio::test]
async fn concurrent_remote_jobs_and_local_encoding_stay_within_limits() {
    // T10 (simulé) : deux jobs « distants » en attente fournisseur en parallèle pendant
    // qu'un troisième encode localement avec FFmpeg ; pas de sérialisation ni d'emballement mémoire.
    let db = db_or_skip!();
    let dir = tempfile::tempdir().unwrap();
    let mut c = ctx(&db, dir.path()).await;
    const LATENCY_MS: u64 = 3000;
    c.registry = Registry::new(vec![Arc::new(MockProvider::new(dir.path().join("mock"), LATENCY_MS)), Arc::new(LocalProvider::new(dir.path().join("local")))]);
    let owner = user(&c.db).await;
    let started = std::time::Instant::now();
    let mut ids = vec![];
    for i in 0..2 {
        ids.push(service::create(&c, tts(owner, &format!("distant {i}"))).await.unwrap().job.id);
    }
    let video = NewJob::new(owner, JobKind::TextToVideo, json!({"prompt": "plan produit", "duration_s": 4, "aspect": "9:16"}));
    ids.push(service::create(&c, video).await.unwrap().job.id);
    let sd = tokio_util::sync::CancellationToken::new();
    let h = tokio::spawn(worker::run(c.clone(), worker::WorkerOptions { maintenance: false, ..Default::default() }, sd.clone()));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(90);
    loop {
        let (n, failed): (i64, i64) = sqlx::query_as("SELECT count(*) FILTER (WHERE status = 'succeeded'), count(*) FILTER (WHERE status = 'failed') FROM jobs WHERE id = ANY($1)")
            .bind(&ids)
            .fetch_one(&c.db)
            .await
            .unwrap();
        assert_eq!(failed, 0, "aucun job ne doit échouer sous charge");
        if n == 3 {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "jobs non terminés");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let elapsed = started.elapsed();
    sd.cancel();
    tokio::time::timeout(Duration::from_secs(10), h).await.expect("arrêt propre").unwrap().unwrap();
    // En série, les trois attentes simulées dureraient au moins 3 × 3 s.
    assert!(elapsed < Duration::from_millis(3 * LATENCY_MS - 500), "exécution sérialisée : {elapsed:?}");
    // Les trois tentatives se sont chevauchées dans le temps.
    let (overlap,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM job_attempts a JOIN job_attempts b ON a.id < b.id AND a.job_id <> b.job_id
         WHERE a.job_id = ANY($1) AND b.job_id = ANY($1) AND a.started_at < COALESCE(b.finished_at, now()) AND b.started_at < COALESCE(a.finished_at, now())",
    )
    .bind(&ids)
    .fetch_one(&c.db)
    .await
    .unwrap();
    assert!(overlap >= 2, "tentatives non simultanées ({overlap} chevauchements)");
    // Pic mémoire du processus de test (API + worker + ffmpeg sont séparés ; ici worker seul).
    if let Ok(s) = std::fs::read_to_string("/proc/self/status")
        && let Some(kb) = s.lines().find(|l| l.starts_with("VmHWM:")).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<u64>().ok())
    {
        eprintln!("pic mémoire du worker : {} Mo, durée {elapsed:?}", kb / 1024);
        assert!(kb < 1024 * 1024, "pic mémoire excessif : {kb} Ko");
    }
    db.drop_db().await;
}
