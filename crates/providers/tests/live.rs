//! Tests **payants** contre les vrais fournisseurs (TESTING.md § Tests payants).
//!
//! Jamais exécutés par défaut (`#[ignore]`) ni en CI automatique. Pour les lancer, il faut
//! TOUT à la fois :
//!   - `STUDIO_LIVE_TESTS=i-accept-costs` (consentement explicite) ;
//!   - la clé du fournisseur visé dans l'environnement ;
//!   - `cargo test -p studio-providers --test live -- --ignored <nom>`.
//!
//! Chaque test estime son coût avant l'appel et refuse de partir au-delà de
//! `STUDIO_LIVE_MAX_MICROS` (défaut : 50 000 micro-unités, soit 0,05 USD/EUR).

use studio_domain::money::{PriceUnit, Pricing};
use studio_domain::{Capability, JobKind};
use studio_providers::adapters::{elevenlabs::ElevenLabsProvider, openai::OpenAiProvider, runpod::RunpodProvider};
use studio_providers::{GenInput, GenRequest, ModelSpec, Provider, RemoteStatus, Submitted};
use uuid::Uuid;

fn guard(key_env: &str) -> Option<String> {
    if std::env::var("STUDIO_LIVE_TESTS").as_deref() != Ok("i-accept-costs") {
        eprintln!("STUDIO_LIVE_TESTS=i-accept-costs absent : test payant non exécuté");
        return None;
    }
    let key = std::env::var(key_env).ok().filter(|k| !k.is_empty());
    if key.is_none() {
        eprintln!("{key_env} absent : test payant non exécuté");
    }
    key
}

fn cap_micros() -> i64 {
    std::env::var("STUDIO_LIVE_MAX_MICROS").ok().and_then(|v| v.parse().ok()).unwrap_or(50_000)
}

fn request(kind: JobKind, cap: Capability, provider: &str, remote_id: &str, pricing: Pricing, input: GenInput) -> GenRequest {
    GenRequest {
        job_id: Uuid::new_v4(),
        attempt: 1,
        kind,
        capability: cap,
        model: ModelSpec {
            id: Uuid::new_v4(),
            provider_id: provider.into(),
            slug: format!("live-{remote_id}"),
            version: "live".into(),
            remote_id: remote_id.into(),
            pricing,
            params: serde_json::Value::Null,
        },
        input,
        upload_targets: vec![],
        idempotency_key: Uuid::new_v4().to_string(),
    }
}

async fn run_capped(p: &dyn Provider, req: &GenRequest) -> studio_providers::ProviderOutput {
    let est = p.estimate(req);
    assert!(est.micros <= cap_micros(), "estimation {} µ{} au-delà du plafond {}", est.micros, est.currency, cap_micros());
    eprintln!("appel réel {} (estimation {} µ{})", p.id(), est.micros, est.currency);
    match p.submit(req).await.expect("soumission") {
        Submitted::Completed(o) => o,
        Submitted::Pending { provider_job_id } => {
            for _ in 0..60 {
                match p.status(req, &provider_job_id).await.expect("statut") {
                    RemoteStatus::Completed(v) => return p.fetch_result(req, v).await.expect("résultat"),
                    RemoteStatus::Failed(e) => panic!("échec fournisseur : {e}"),
                    RemoteStatus::Canceled => panic!("annulé"),
                    RemoteStatus::Pending { .. } => tokio::time::sleep(std::time::Duration::from_secs(5)).await,
                }
            }
            let _ = p.cancel(req, &provider_job_id).await;
            panic!("délai dépassé : travail annulé");
        }
    }
}

/// ≈ 0,0002 USD : une phrase générée par le modèle texte le moins cher du catalogue.
#[tokio::test]
#[ignore = "payant : STUDIO_LIVE_TESTS=i-accept-costs requis"]
async fn live_openai_text() {
    let Some(key) = guard("OPENAI_API_KEY") else { return };
    let p = OpenAiProvider::new(None, Some(key));
    let pricing = Pricing { unit: PriceUnit::MegaToken, price_micros: 2_000_000, currency: "USD".into(), ..Pricing::free() };
    let input = GenInput { prompt: Some("Réponds par un seul mot : bonjour.".into()), max_tokens: Some(16), ..Default::default() };
    let out = run_capped(&p, &request(JobKind::Translate, Capability::TextGeneration, "openai", "gpt-5-mini", pricing, input)).await;
    assert!(out.text.as_deref().is_some_and(|t| !t.trim().is_empty()));
}

/// ≈ 0,004 USD : 27 caractères de synthèse (voix fournie par `ELEVENLABS_LIVE_VOICE_ID`).
#[tokio::test]
#[ignore = "payant : STUDIO_LIVE_TESTS=i-accept-costs requis"]
async fn live_elevenlabs_tts() {
    let Some(key) = guard("ELEVENLABS_API_KEY") else { return };
    let Ok(voice) = std::env::var("ELEVENLABS_LIVE_VOICE_ID") else {
        eprintln!("ELEVENLABS_LIVE_VOICE_ID absent : test non exécuté");
        return;
    };
    let p = ElevenLabsProvider::new(None, Some(key));
    let pricing = Pricing { unit: PriceUnit::KiloCharacter, price_micros: 150_000, currency: "USD".into(), ..Pricing::free() };
    let input = GenInput { text: Some("Bonjour, ceci est un essai.".into()), voice_id: Some(voice), language: Some("fr".into()), ..Default::default() };
    let out = run_capped(&p, &request(JobKind::Tts, Capability::TextToSpeech, "elevenlabs", "eleven_flash_v2_5", pricing, input)).await;
    assert!(!out.artifacts.is_empty());
}

/// Gratuit : état d'un endpoint RunPod (`RUNPOD_LIVE_ENDPOINT`), aucun worker démarré.
#[tokio::test]
#[ignore = "accès externe : STUDIO_LIVE_TESTS=i-accept-costs requis"]
async fn live_runpod_endpoint_health() {
    let Some(key) = guard("RUNPOD_API_KEY") else { return };
    let Ok(ep) = std::env::var("RUNPOD_LIVE_ENDPOINT") else {
        eprintln!("RUNPOD_LIVE_ENDPOINT absent : test non exécuté");
        return;
    };
    let p = RunpodProvider::new(None, Some(key));
    let h = p.endpoint_health(&ep).await.expect("santé de l'endpoint");
    assert!(h.get("workers").is_some(), "réponse inattendue : {h}");
}
