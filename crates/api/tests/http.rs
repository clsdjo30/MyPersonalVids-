//! Tests d'intégration HTTP de l'API (sécurité, isolation des données, flux principaux).
//!
//! Requiert `STUDIO_TEST_DATABASE_URL` (voir crates/jobs/tests/pg.rs) ; ignorés sinon.
//! L'authentification utilise la connexion de développement (Keycloak est testé à part).

use axum::Router;
use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, Executor, PgPool};
use std::net::SocketAddr;
use std::str::FromStr;
use studio_api::config::{AppConfig, Env};
use studio_api::state::{self, AppState};
use tower::ServiceExt;
use uuid::Uuid;

struct T {
    app: Router,
    db: PgPool,
    admin: String,
    name: String,
    _dir: tempfile::TempDir,
}

impl T {
    async fn drop_db(self) {
        self.db.close().await;
        let mut c = PgConnectOptions::from_str(&self.admin).unwrap().connect().await.unwrap();
        let _ = c.execute(sqlx::AssertSqlSafe(format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", self.name))).await;
    }
}

async fn setup() -> Option<T> {
    let admin = std::env::var("STUDIO_TEST_DATABASE_URL").ok()?;
    let name = format!("studio_http_{}", Uuid::new_v4().simple());
    let mut c = PgConnectOptions::from_str(&admin).unwrap().connect().await.unwrap();
    c.execute(sqlx::AssertSqlSafe(format!("CREATE DATABASE \"{name}\""))).await.unwrap();
    let db = PgPoolOptions::new().max_connections(10).connect_with(PgConnectOptions::from_str(&admin).unwrap().database(&name)).await.unwrap();
    state::migrator().run(&db).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let cfg = AppConfig {
        env: Env::Test,
        database_url: String::new(),
        listen: "127.0.0.1:0".parse().unwrap(),
        app_origin: "http://localhost:5173".into(),
        public_base_url: None,
        storage: studio_storage::StorageConfig::Local { root: dir.path().join("media") },
        signing_secret: b"0123456789abcdef0123456789abcdef".to_vec(),
        oidc: None,
        dev_login: true,
        session_ttl_hours: 1,
        cookie_secure: false,
        redis_url: None,
        allow_simulated: true,
        work_dir: dir.path().join("work"),
        catalog_path: format!("{root}/config/catalog.yaml").into(),
        static_dir: None,
        max_upload_bytes: 20 * 1024 * 1024,
        rate_limit_per_min: 10_000,
        ai_concurrency: 2,
        render_concurrency: 1,
        reference_currency: "EUR".into(),
        trust_proxy: true,
    };
    let yaml = std::fs::read_to_string(&cfg.catalog_path).unwrap();
    studio_jobs::catalog::import(&db, &studio_jobs::catalog::parse_yaml(&yaml).unwrap()).await.unwrap();
    let ctx = state::build_ctx(&cfg, db.clone()).await.unwrap();
    let st = AppState::new(cfg, ctx).await.unwrap();
    let app = studio_api::app(st).layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 4000))));
    Some(T { app, db, admin, name, _dir: dir })
}

#[derive(Clone)]
struct Session {
    cookie: String,
    csrf: String,
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let r = app.clone().oneshot(req).await.unwrap();
    let (p, b) = r.into_parts();
    (p.status, p.headers, b.collect().await.unwrap().to_bytes().to_vec())
}

fn json_of(b: &[u8]) -> Value {
    serde_json::from_slice(b).unwrap_or(Value::Null)
}

async fn login(app: &Router, role: &str) -> Session {
    let req = Request::post("/api/v1/auth/dev-login")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, "http://localhost:5173")
        .body(Body::from(json!({"role": role}).to_string()))
        .unwrap();
    let (s, h, b) = call(app, req).await;
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    let set = h.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(set.contains("HttpOnly") && set.contains("SameSite=Lax"));
    Session { cookie: set.split(';').next().unwrap().to_owned(), csrf: json_of(&b)["csrf_token"].as_str().unwrap().to_owned() }
}

fn req(method: &str, uri: &str, s: Option<&Session>, body: Option<Value>) -> Request<Body> {
    let mut r = Request::builder().method(method).uri(uri).header(header::ORIGIN, "http://localhost:5173");
    if let Some(s) = s {
        r = r.header(header::COOKIE, &s.cookie).header("x-csrf-token", &s.csrf);
    }
    match body {
        Some(b) => r.header(header::CONTENT_TYPE, "application/json").body(Body::from(b.to_string())).unwrap(),
        None => r.body(Body::empty()).unwrap(),
    }
}

macro_rules! setup_or_skip {
    () => {
        match setup().await {
            Some(t) => t,
            None => {
                eprintln!("STUDIO_TEST_DATABASE_URL absent : test ignoré");
                return;
            }
        }
    };
}

#[tokio::test]
async fn authentication_csrf_and_roles() {
    let t = setup_or_skip!();
    let (s, _, _) = call(&t.app, req("GET", "/api/v1/healthz", None, None)).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = call(&t.app, req("GET", "/api/v1/readyz", None, None)).await;
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    let (s, _, _) = call(&t.app, req("GET", "/api/v1/projects", None, None)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let admin = login(&t.app, "admin").await;
    // Écriture sans jeton CSRF : refusée.
    let mut no_csrf = req("POST", "/api/v1/projects", None, Some(json!({"name": "P"})));
    no_csrf.headers_mut().insert(header::COOKIE, admin.cookie.parse().unwrap());
    assert_eq!(call(&t.app, no_csrf).await.0, StatusCode::FORBIDDEN);
    // Mauvaise origine : refusée.
    let mut bad_origin = req("POST", "/api/v1/projects", Some(&admin), Some(json!({"name": "P"})));
    bad_origin.headers_mut().insert(header::ORIGIN, "https://evil.example".parse().unwrap());
    assert_eq!(call(&t.app, bad_origin).await.0, StatusCode::FORBIDDEN);
    // Requête valide.
    let (s, _, b) = call(&t.app, req("POST", "/api/v1/projects", Some(&admin), Some(json!({"name": "Lancement été"})))).await;
    assert_eq!(s, StatusCode::CREATED, "{}", String::from_utf8_lossy(&b));
    // Champ inconnu ou protégé : refusé.
    let (s, _, _) = call(&t.app, req("POST", "/api/v1/projects", Some(&admin), Some(json!({"name": "X", "owner_id": Uuid::new_v4()})))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Lecteur : lecture seule.
    let viewer = login(&t.app, "viewer").await;
    assert_eq!(call(&t.app, req("GET", "/api/v1/projects", Some(&viewer), None)).await.0, StatusCode::OK);
    assert_eq!(call(&t.app, req("POST", "/api/v1/brands", Some(&viewer), Some(json!({"name": "B"})))).await.0, StatusCode::FORBIDDEN);
    // Fonctions d'administration réservées.
    let op = login(&t.app, "operator").await;
    assert_eq!(call(&t.app, req("POST", "/api/v1/budgets", Some(&op), Some(json!({"scope": "monthly", "limit_micros": 1})))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call(&t.app, req("GET", "/api/v1/audit", Some(&op), None)).await.0, StatusCode::FORBIDDEN);
    let (s, _, b) = call(&t.app, req("GET", "/api/v1/audit", Some(&admin), None)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(json_of(&b)["items"].as_array().unwrap().iter().any(|e| e["action"] == "auth.dev_login"));

    // Déconnexion : la session est détruite.
    let (s, _, _) = call(&t.app, req("POST", "/api/v1/auth/logout", Some(&admin), None)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(call(&t.app, req("GET", "/api/v1/projects", Some(&admin), None)).await.0, StatusCode::UNAUTHORIZED);
    t.drop_db().await;
}

#[tokio::test]
async fn data_is_isolated_between_owners() {
    // T01 : pas d'accès à un projet étranger.
    let t = setup_or_skip!();
    let a = login(&t.app, "admin").await;
    let b = login(&t.app, "operator").await;
    let (_, _, body) = call(&t.app, req("POST", "/api/v1/projects", Some(&a), Some(json!({"name": "Secret"})))).await;
    let pid = json_of(&body)["id"].as_str().unwrap().to_owned();
    assert_eq!(call(&t.app, req("GET", &format!("/api/v1/projects/{pid}"), Some(&b), None)).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&t.app, req("PATCH", &format!("/api/v1/projects/{pid}"), Some(&b), Some(json!({"name": "pwn"})))).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&t.app, req("DELETE", &format!("/api/v1/projects/{pid}"), Some(&b), None)).await.0, StatusCode::NOT_FOUND);
    let (_, _, lb) = call(&t.app, req("GET", "/api/v1/projects", Some(&b), None)).await;
    assert!(json_of(&lb)["items"].as_array().unwrap().is_empty());
    // Référencer la ressource d'autrui dans une autre ressource est refusé.
    let (s, _, _) =
        call(&t.app, req("POST", "/api/v1/edits", Some(&b), Some(json!({"project_id": pid, "name": "x", "timeline": {"width": 1080, "height": 1920, "clips": []}})))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) = call(&t.app, req("POST", "/api/v1/jobs", Some(&b), Some(json!({"kind": "tts", "project_id": pid, "input": {"text": "x"}})))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    t.drop_db().await;
}

#[tokio::test]
async fn job_lifecycle_through_api() {
    let t = setup_or_skip!();
    let a = login(&t.app, "admin").await;
    let body = json!({"kind": "tts", "input": {"text": "Bonjour depuis l'API.", "language": "fr"}});
    let (s, _, b) = call(&t.app, req("POST", "/api/v1/jobs/preview", Some(&a), Some(body.clone()))).await;
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    let p = json_of(&b);
    assert!(p["estimate_micros"].as_i64().unwrap() > 0);
    assert!(p["selection"]["explanation"].as_str().is_some());

    let mut r = req("POST", "/api/v1/jobs", Some(&a), Some(body.clone()));
    r.headers_mut().insert("idempotency-key", "essai-1".parse().unwrap());
    let (s, _, b) = call(&t.app, r).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{}", String::from_utf8_lossy(&b));
    let id = json_of(&b)["job"]["id"].as_str().unwrap().to_owned();
    let mut r = req("POST", "/api/v1/jobs", Some(&a), Some(body));
    r.headers_mut().insert("idempotency-key", "essai-1".parse().unwrap());
    let (s, _, b) = call(&t.app, r).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(json_of(&b)["job"]["id"].as_str().unwrap(), id);

    let (s, _, b) = call(&t.app, req("GET", &format!("/api/v1/jobs/{id}"), Some(&a), None)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(json_of(&b)["job"]["status"], "queued");
    // Types internes refusés via /jobs.
    let (s, _, _) = call(&t.app, req("POST", "/api/v1/jobs", Some(&a), Some(json!({"kind": "maintenance"})))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // Annulation avant démarrage.
    let (s, _, b) = call(&t.app, req("POST", &format!("/api/v1/jobs/{id}/cancel"), Some(&a), None)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(json_of(&b)["job"]["status"], "canceled");
    let (s, _, _) = call(&t.app, req("POST", &format!("/api/v1/jobs/{id}/cancel"), Some(&a), None)).await;
    assert_eq!(s, StatusCode::CONFLICT);

    // Seuil de confirmation (FI-09).
    let (s, _, _) = call(&t.app, req("POST", "/api/v1/budgets", Some(&a), Some(json!({"scope": "monthly", "limit_micros": 50_000_000, "confirm_threshold_micros": 1})))).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _, b) = call(&t.app, req("POST", "/api/v1/jobs", Some(&a), Some(json!({"kind": "tts", "input": {"text": "Au-delà du seuil."}})))).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    let j = json_of(&b);
    assert_eq!(j["needs_confirmation"], true);
    let cid = j["job"]["id"].as_str().unwrap();
    let (s, _, b) = call(&t.app, req("POST", &format!("/api/v1/jobs/{cid}/confirm"), Some(&a), None)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(json_of(&b)["job"]["status"], "queued");
    // Budget dépassé : refus explicite.
    let (s, _, b) = call(
        &t.app,
        req(
            "PATCH",
            &format!("/api/v1/budgets/{}", json_of(&call(&t.app, req("GET", "/api/v1/budgets", Some(&a), None)).await.2)["items"][0]["id"].as_str().unwrap()),
            Some(&a),
            Some(json!({"limit_micros": 1})),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    let (s, _, b) = call(&t.app, req("POST", "/api/v1/jobs", Some(&a), Some(json!({"kind": "tts", "input": {"text": "Trop cher."}})))).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(json_of(&b)["error"]["code"], "budget_exceeded");

    // Tableau de bord financier.
    let (s, _, b) = call(&t.app, req("GET", "/api/v1/finance/dashboard", Some(&a), None)).await;
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    assert!(json_of(&b)["dashboard"]["month_reserved"].as_i64().unwrap() > 0);
    let (s, h, _) = call(&t.app, req("GET", "/api/v1/finance/ledger.csv", Some(&a), None)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(h.get(header::CONTENT_TYPE).unwrap().to_str().unwrap().starts_with("text/csv"));
    t.drop_db().await;
}

fn multipart(name: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----studio-test-boundary";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[tokio::test]
async fn upload_stream_and_signed_links() {
    let t = setup_or_skip!();
    let a = login(&t.app, "admin").await;
    let png = t._dir.path().join("x.png");
    let st = std::process::Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "color=c=red:s=64x64", "-frames:v", "1", "-y"]).arg(&png).status().unwrap();
    assert!(st.success());
    let bytes = std::fs::read(&png).unwrap();
    let (ct, body) = multipart("photo.png", &bytes);
    let mut r = req("POST", "/api/v1/assets", Some(&a), None);
    r.headers_mut().insert(header::CONTENT_TYPE, ct.parse().unwrap());
    *r.body_mut() = Body::from(body);
    let (s, _, b) = call(&t.app, r).await;
    assert_eq!(s, StatusCode::CREATED, "{}", String::from_utf8_lossy(&b));
    let asset = json_of(&b)["items"][0].clone();
    assert_eq!(asset["kind"], "image");
    assert_eq!(asset["width"], 64);
    assert!(asset.get("storage_key").is_none(), "la clé de stockage n'est jamais exposée");
    let id = asset["id"].as_str().unwrap();

    // Faux fichier : le type réel est contrôlé, pas l'extension.
    let (ct, body) = multipart("virus.png", b"MZ\x90\x00 not really a png");
    let mut r = req("POST", "/api/v1/assets", Some(&a), None);
    r.headers_mut().insert(header::CONTENT_TYPE, ct.parse().unwrap());
    *r.body_mut() = Body::from(body);
    assert_eq!(call(&t.app, r).await.0, StatusCode::UNPROCESSABLE_ENTITY);

    // Lecture partielle (Range).
    let mut r = req("GET", &format!("/api/v1/assets/{id}/content"), Some(&a), None);
    r.headers_mut().insert(header::RANGE, "bytes=0-7".parse().unwrap());
    let (s, h, b) = call(&t.app, r).await;
    assert_eq!(s, StatusCode::PARTIAL_CONTENT);
    assert_eq!(b, &bytes[..8]);
    assert_eq!(h.get(header::CONTENT_RANGE).unwrap(), &format!("bytes 0-7/{}", bytes.len()));

    // Lien signé : accessible sans session, refusé si altéré.
    let (s, _, b) = call(&t.app, req("POST", &format!("/api/v1/assets/{id}/share"), Some(&a), None)).await;
    assert_eq!(s, StatusCode::OK);
    let url = json_of(&b)["url"].as_str().unwrap().to_owned();
    let (s, _, b) = call(&t.app, req("GET", &url, None, None)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b, bytes);
    let tampered = format!("{}0", url);
    assert_eq!(call(&t.app, req("GET", &tampered, None, None)).await.0, StatusCode::FORBIDDEN);
    // Un autre propriétaire ne peut pas lire le média.
    let other = login(&t.app, "operator").await;
    assert_eq!(call(&t.app, req("GET", &format!("/api/v1/assets/{id}/content"), Some(&other), None)).await.0, StatusCode::NOT_FOUND);
    t.drop_db().await;
}

#[tokio::test]
async fn consent_and_publication_rules() {
    let t = setup_or_skip!();
    let a = login(&t.app, "admin").await;
    // SE-11 : personne réelle sans justificatif refusée.
    let (s, _, _) = call(&t.app, req("POST", "/api/v1/actors", Some(&a), Some(json!({"name": "Julie", "kind": "real_person"})))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) =
        call(&t.app, req("POST", "/api/v1/actors", Some(&a), Some(json!({"name": "Léa", "kind": "synthetic", "identity_prompt": "femme 30 ans, cheveux châtains"})))).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _, _) =
        call(&t.app, req("POST", "/api/v1/voices/clone", Some(&a), Some(json!({"name": "v", "sample_asset_id": Uuid::new_v4(), "consent_asset_id": Uuid::new_v4()})))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "consentement explicite exigé");
    // Publication : jamais sans validation humaine des droits.
    let (s, _, b) = call(&t.app, req("POST", "/api/v1/publications", Some(&a), Some(json!({"platform": "tiktok", "render_id": Uuid::new_v4()})))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{}", String::from_utf8_lossy(&b));
    t.drop_db().await;
}

#[tokio::test]
async fn auth_endpoints_are_rate_limited() {
    let t = setup_or_skip!();
    // Points d'entrée de connexion : limite stricte par IP (la réponse sans Keycloak est 503).
    let mut last = StatusCode::OK;
    for _ in 0..35 {
        let mut r = req("GET", "/api/v1/auth/login", None, None);
        r.headers_mut().insert("x-forwarded-for", "198.51.100.7".parse().unwrap());
        last = call(&t.app, r).await.0;
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
    let mut r = req("GET", "/api/v1/auth/login", None, None);
    r.headers_mut().insert("x-forwarded-for", "198.51.100.8".parse().unwrap());
    assert_ne!(call(&t.app, r).await.0, StatusCode::TOO_MANY_REQUESTS, "une autre IP n'est pas bloquée");
    // L'état de session, appelé à chaque chargement de l'interface, relève de la limite générale.
    for _ in 0..35 {
        let mut r = req("GET", "/api/v1/auth/me", None, None);
        r.headers_mut().insert("x-forwarded-for", "198.51.100.9".parse().unwrap());
        assert_eq!(call(&t.app, r).await.0, StatusCode::OK);
    }
    t.drop_db().await;
}
