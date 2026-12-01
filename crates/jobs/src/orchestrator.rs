//! Orchestrateur d'exécution des jobs IA (MO-02, MO-03, OR-08, API-03, T05).
//!
//! Cycle : préparation des entrées → soumission → suivi (`waiting_provider`) → récupération
//! → ingestion des sorties → coût réel → post-traitement métier. Gestion des erreurs :
//! relance bornée avec backoff pour les erreurs transitoires, bascule vers le candidat
//! suivant si le fournisseur est indisponible (sans repli plus coûteux non autorisé),
//! reprise du suivi au lieu d'une nouvelle soumission après interruption.

use crate::assets::{self, NewAsset};
use crate::content::{self, GeneratedScript};
use crate::repo::{self, JobRow};
use crate::service::Constraints;
use crate::{Ctx, Result, ServiceError, budget, catalog, events};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use studio_domain::brief::Brief;
use studio_domain::capability::ProviderKind;
use studio_domain::job::RetryPolicy;
use studio_domain::money::Money;
use studio_domain::{Capability, JobKind, JobStatus};
use studio_providers::*;
use uuid::Uuid;

/// Entrée d'un job IA telle que reçue de l'API : champs de [`GenInput`] plus références à
/// des ressources du studio (médias, voix, acteur, script). Les URLs fournies par le client
/// sont ignorées : seules les références internes sont résolues (anti-SSRF).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct JobInput {
    #[serde(flatten)]
    pub r#gen: GenInput,
    #[serde(default)]
    pub image_asset_id: Option<Uuid>,
    #[serde(default)]
    pub audio_asset_id: Option<Uuid>,
    #[serde(default)]
    pub video_asset_id: Option<Uuid>,
    #[serde(default)]
    pub reference_asset_ids: Vec<Uuid>,
    /// Voix de la bibliothèque (table `voices`).
    #[serde(default)]
    pub voice_ref: Option<Uuid>,
    #[serde(default)]
    pub actor_id: Option<Uuid>,
    #[serde(default)]
    pub script_id: Option<Uuid>,
    #[serde(default)]
    pub lineage_id: Option<Uuid>,
    #[serde(default)]
    pub brief: Option<Brief>,
    #[serde(default)]
    pub variant_hint: Option<String>,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub hooks_count: Option<u32>,
    #[serde(default)]
    pub retention: Option<String>,
    #[serde(default)]
    pub output_name: Option<String>,
    #[serde(default)]
    pub reference_view: Option<String>,
    #[serde(default)]
    pub voice_name: Option<String>,
    #[serde(default)]
    pub consent_asset_id: Option<Uuid>,
}

impl JobInput {
    pub fn parse(v: &Value) -> Result<Self> {
        let mut i: JobInput = serde_json::from_value(v.clone())?;
        // Jamais d'URL ou de chemin fournis par le client.
        i.r#gen.image = None;
        i.r#gen.audio = None;
        i.r#gen.video = None;
        i.r#gen.references.clear();
        Ok(i)
    }
}

/// Fournisseurs imposés par l'entrée (voix liée à un fournisseur) ou les contraintes.
pub async fn provider_restriction(ctx: &Ctx, owner: Uuid, input: &JobInput, c: &Constraints) -> Result<Vec<String>> {
    let mut v = c.provider_ids.clone();
    if let Some(vr) = input.voice_ref {
        let r: Option<(String,)> = sqlx::query_as("SELECT provider_id FROM voices WHERE id = $1 AND owner_id = $2").bind(vr).bind(owner).fetch_optional(&ctx.db).await?;
        let (p,) = r.ok_or(ServiceError::NotFound("voix"))?;
        v = vec![p];
    }
    Ok(v)
}

async fn asset_duration(ctx: &Ctx, owner: Uuid, id: Option<Uuid>) -> Result<Option<MediaRef>> {
    let Some(id) = id else { return Ok(None) };
    let a = assets::get_owned(&ctx.db, id, owner).await?;
    Ok(Some(MediaRef { asset_id: Some(a.id), url: None, local_path: None, mime: Some(a.mime), duration_ms: a.duration_ms.map(|d| d as u64) }))
}

/// Complète l'entrée avec les données métier (script, voix, acteur, brief → consigne).
async fn enrich(ctx: &Ctx, owner: Uuid, project: Option<Uuid>, kind: JobKind, input: &JobInput) -> Result<GenInput> {
    let mut g = input.r#gen.clone();
    if g.language.is_none() {
        g.language = Some("fr".into());
    }
    if let Some(sid) = input.script_id
        && g.text.is_none()
        && matches!(kind, JobKind::Tts | JobKind::Translate | JobKind::TalkingAvatar)
    {
        g.text = Some(content::get_script(&ctx.db, owner, sid).await?.spoken_text());
    }
    if let Some(vr) = input.voice_ref {
        let r: Option<(String, Value)> = sqlx::query_as("SELECT provider_voice_id, settings FROM voices WHERE id = $1 AND owner_id = $2 AND consent_status <> 'revoked'")
            .bind(vr)
            .bind(owner)
            .fetch_optional(&ctx.db)
            .await?;
        let (pv, settings) = r.ok_or(ServiceError::NotFound("voix (ou consentement révoqué)"))?;
        g.voice_id = Some(pv);
        if g.speed.is_none() {
            g.speed = settings.get("speed").and_then(Value::as_f64).map(|v| v as f32);
        }
        if g.stability.is_none() {
            g.stability = settings.get("stability").and_then(Value::as_f64).map(|v| v as f32);
        }
    }
    if let Some(aid) = input.actor_id {
        let r: Option<(String, String, Option<i64>)> =
            sqlx::query_as("SELECT identity_prompt, negative_prompt, seed FROM actors WHERE id = $1 AND owner_id = $2").bind(aid).bind(owner).fetch_optional(&ctx.db).await?;
        let (identity, negative, seed) = r.ok_or(ServiceError::NotFound("acteur"))?;
        if matches!(kind, JobKind::ActorImage | JobKind::ImageGenerate | JobKind::ImageToVideo | JobKind::TextToVideo) && !identity.is_empty() {
            g.prompt = Some(match g.prompt.take() {
                Some(p) if !p.is_empty() => format!("{identity}. {p}"),
                _ => identity,
            });
            if g.negative_prompt.is_none() && !negative.is_empty() {
                g.negative_prompt = Some(negative);
            }
            if g.seed.is_none() {
                g.seed = seed;
            }
        }
    }
    match kind {
        JobKind::ScriptGenerate | JobKind::HooksGenerate | JobKind::ContentGenerate => {
            let brief = input.brief.clone().ok_or_else(|| ServiceError::Invalid("brief requis".into()))?;
            brief.validate().map_err(|e| ServiceError::Invalid(e.join(", ")))?;
            let brand = content::brand_context(ctx, owner, project).await?;
            g.system = Some(content::SYSTEM_PROMPT.into());
            g.json_output = true;
            let (task, prompt) = match kind {
                JobKind::ScriptGenerate => ("script", content::script_prompt(&brief, brand.as_ref(), input.variant_hint.as_deref())),
                JobKind::HooksGenerate => ("hooks", content::hooks_prompt(&brief, brand.as_ref(), input.hooks_count.unwrap_or(5).clamp(1, 20))),
                _ => ("content", content::content_prompt(input.content_type.as_deref().unwrap_or("description"), &brief, brand.as_ref(), g.prompt.as_deref().unwrap_or(""))),
            };
            g.prompt = Some(prompt);
            g.extra.insert("task".into(), json!(task));
            g.extra.insert("brief".into(), serde_json::to_value(&brief)?);
        }
        _ => {}
    }
    Ok(g)
}

/// Requête de prévisualisation (estimation, sélection) sans URL ni téléchargement.
pub async fn preview_request(ctx: &Ctx, owner: Uuid, kind: JobKind, input: &JobInput) -> Result<GenRequest> {
    let cap = kind.capability().ok_or_else(|| ServiceError::Invalid("type de job non IA".into()))?;
    let mut g = enrich(ctx, owner, None, kind, input).await?;
    g.image = asset_duration(ctx, owner, input.image_asset_id).await?;
    g.audio = asset_duration(ctx, owner, input.audio_asset_id).await?;
    g.video = asset_duration(ctx, owner, input.video_asset_id).await?;
    Ok(GenRequest {
        job_id: Uuid::nil(),
        attempt: 1,
        kind,
        capability: cap,
        model: ModelSpec {
            id: Uuid::nil(),
            provider_id: String::new(),
            slug: String::new(),
            version: String::new(),
            remote_id: String::new(),
            pricing: studio_domain::money::Pricing::free(),
            params: Value::Null,
        },
        input: g,
        upload_targets: vec![],
        idempotency_key: String::new(),
    })
}

fn needs_remote_urls(kind: ProviderKind) -> bool {
    matches!(kind, ProviderKind::Runpod | ProviderKind::Commercial)
}

fn output_mime(cap: Capability) -> (&'static str, &'static str) {
    match cap {
        Capability::ImageGeneration | Capability::ImageEdit | Capability::BackgroundRemoval => ("image/png", "png"),
        Capability::TextToSpeech | Capability::Music | Capability::SoundEffects => ("audio/wav", "wav"),
        Capability::Transcription | Capability::TextGeneration | Capability::Translation | Capability::QualityJudge | Capability::VoiceClone => ("application/json", "json"),
        _ => ("video/mp4", "mp4"),
    }
}

/// Résout les médias (copie locale + URL publique si le fournisseur en a besoin).
async fn resolve_media(ctx: &Ctx, owner: Uuid, id: Option<Uuid>, dir: &Path, remote: bool) -> Result<Option<MediaRef>> {
    let Some(id) = id else { return Ok(None) };
    let a = assets::get_owned(&ctx.db, id, owner).await?;
    let local = assets::fetch_local(ctx, &a, dir).await?;
    let url = if remote {
        let u = assets::public_url(ctx, &a.storage_key, Duration::from_secs(6 * 3600)).await?;
        if u.is_none() {
            return Err(ServiceError::Provider(ProviderError::not_configured("le fournisseur distant doit lire les médias : configurer un stockage S3 ou PUBLIC_BASE_URL")));
        }
        u
    } else {
        None
    };
    Ok(Some(MediaRef { asset_id: Some(a.id), url, local_path: Some(local), mime: Some(a.mime), duration_ms: a.duration_ms.map(|d| d as u64) }))
}

pub async fn build_request(ctx: &Ctx, job: &JobRow, model: &catalog::ModelRow, provider: &Arc<dyn Provider>, attempt: u32, dir: &Path) -> Result<GenRequest> {
    let kind = job.kind().ok_or_else(|| ServiceError::Invalid("type de job inconnu".into()))?;
    let cap = kind.capability().ok_or_else(|| ServiceError::Invalid("job non IA".into()))?;
    let input = JobInput::parse(&job.input)?;
    let remote = needs_remote_urls(provider.kind());
    let mut g = enrich(ctx, job.owner_id, job.project_id, kind, &input).await?;
    g.image = resolve_media(ctx, job.owner_id, input.image_asset_id, dir, remote).await?;
    g.audio = resolve_media(ctx, job.owner_id, input.audio_asset_id, dir, remote).await?;
    g.video = resolve_media(ctx, job.owner_id, input.video_asset_id, dir, remote).await?;
    // Workers RunPod sans état (clonage « zero-shot ») : l'échantillon consenti de la voix est
    // transmis comme référence audio à chaque synthèse.
    if matches!(kind, JobKind::Tts)
        && g.audio.is_none()
        && provider.kind() == ProviderKind::Runpod
        && let Some(vr) = input.voice_ref
    {
        let s: Option<(Option<Uuid>,)> = sqlx::query_as("SELECT sample_asset_id FROM voices WHERE id = $1 AND owner_id = $2 AND consent_status = 'granted'")
            .bind(vr)
            .bind(job.owner_id)
            .fetch_optional(&ctx.db)
            .await?;
        if let Some((Some(sample),)) = s {
            g.audio = resolve_media(ctx, job.owner_id, Some(sample), dir, remote).await?;
        }
    }
    let mut refs = input.reference_asset_ids.clone();
    if let Some(aid) = input.actor_id
        && refs.is_empty()
    {
        let rows: Vec<(Uuid,)> =
            sqlx::query_as("SELECT asset_id FROM actor_references WHERE actor_id = $1 ORDER BY is_primary DESC, created_at LIMIT 4").bind(aid).fetch_all(&ctx.db).await?;
        refs = rows.into_iter().map(|r| r.0).collect();
        if g.image.is_none()
            && matches!(kind, JobKind::TalkingAvatar | JobKind::LipSync | JobKind::ImageToVideo)
            && let Some(first) = refs.first()
        {
            g.image = resolve_media(ctx, job.owner_id, Some(*first), dir, remote).await?;
        }
    }
    for r in refs {
        if let Some(m) = resolve_media(ctx, job.owner_id, Some(r), dir, remote).await? {
            g.references.push(m);
        }
    }
    // Paramètres par défaut du modèle (seed, steps…) sans écraser ceux de la requête.
    if let Some(def) = model.params.get("defaults").and_then(Value::as_object) {
        for (k, v) in def {
            g.extra.entry(k.clone()).or_insert(v.clone());
        }
    }
    let mut upload_targets = Vec::new();
    if provider.kind() == ProviderKind::Runpod {
        let (mime, ext) = output_mime(cap);
        if mime != "application/json" {
            let key = studio_storage::asset_key(job.owner_id, Uuid::new_v4(), ext);
            let put = assets::upload_url(ctx, &key, Duration::from_secs(6 * 3600))
                .await?
                .ok_or_else(|| ServiceError::Provider(ProviderError::not_configured("RunPod doit écrire les sorties : configurer S3 ou PUBLIC_BASE_URL")))?;
            upload_targets.push(UploadTarget { key, put_url: put, mime: mime.into() });
        }
    }
    Ok(GenRequest { job_id: job.id, attempt, kind, capability: cap, model: model.spec(), input: g, upload_targets, idempotency_key: format!("{}-{}", job.id, attempt) })
}

/// Contexte d'exécution fourni par le worker.
pub struct Exec {
    pub worker: String,
    pub cancel: Arc<AtomicBool>,
}

enum Outcome {
    Done,
    /// Erreur : relancer plus tard (même candidat).
    Retry(ProviderError),
    /// Erreur : passer au candidat suivant.
    Fallback(ProviderError),
    Fatal(ProviderError),
}

/// Exécute un job IA déjà réservé par le worker.
pub async fn run(ctx: &Ctx, job: JobRow, exec: &Exec) -> Result<()> {
    let candidates = if job.candidates.is_empty() { job.model_id.into_iter().collect::<Vec<_>>() } else { job.candidates.clone() };
    if candidates.is_empty() {
        repo::finish(&ctx.db, &job, JobStatus::Failed, None, Some(json!({"message": "aucun modèle sélectionné"}))).await?;
        return Ok(());
    }
    let constraints: Constraints = serde_json::from_value(job.constraints.clone()).unwrap_or_default();
    let start = job.model_id.and_then(|m| candidates.iter().position(|c| *c == m)).unwrap_or(0);
    let work = assets::ensure_work_dir(ctx)?.join(format!("job-{}", job.id));
    std::fs::create_dir_all(&work)?;
    let mut last_err: Option<ProviderError> = None;

    for (idx, model_id) in candidates.iter().enumerate().skip(start) {
        let job = repo::get(&ctx.db, job.id).await?;
        if job.status().is_terminal() {
            break;
        }
        let model = match catalog::model(&ctx.db, *model_id).await {
            Ok(m) => m,
            Err(_) => continue,
        };
        let Some(provider) = ctx.registry.get(&model.provider_id) else { continue };
        if !ctx.registry.usable(&model.provider_id) || !model.enabled {
            events::record(&ctx.db, job.id, job.owner_id, "fallback_skip", json!({"model": model.name, "reason": "fournisseur indisponible ou non configuré"})).await?;
            continue;
        }
        if idx > start {
            // Repli : jamais plus coûteux sans montant préapprouvé (FI-06).
            let preview = preview_request(ctx, job.owner_id, job.kind().unwrap_or(JobKind::Tts), &JobInput::parse(&job.input)?).await;
            let est = match preview {
                Ok(mut r) => {
                    r.model = model.spec();
                    budget::to_reference(&ctx.db, &provider.estimate(&r), &ctx.cfg.reference_currency).await.unwrap_or(i64::MAX)
                }
                Err(_) => i64::MAX,
            };
            if !studio_domain::budget::fallback_allowed(job.estimated_micros, est, constraints.preapproved_cap) {
                events::record(&ctx.db, job.id, job.owner_id, "fallback_skip", json!({"model": model.name, "reason": "repli plus coûteux non autorisé", "estimate": est})).await?;
                continue;
            }
            events::record(&ctx.db, job.id, job.owner_id, "fallback", json!({"model": model.name, "after": last_err.as_ref().map(|e| e.message.clone())})).await?;
        }
        match attempt(ctx, &job, &model, &provider, exec, &work, &constraints).await? {
            Outcome::Done => {
                let _ = std::fs::remove_dir_all(&work);
                return Ok(());
            }
            Outcome::Retry(e) => {
                let delay = e.retry_after_ms.unwrap_or_else(|| RetryPolicy::default().delay_ms(job.attempts.max(1) as u32, rand::random::<f64>()));
                repo::retry_later(&ctx.db, &job, delay, serde_json::to_value(&e)?).await?;
                return Ok(());
            }
            Outcome::Fallback(e) => {
                last_err = Some(e);
                continue;
            }
            Outcome::Fatal(e) => {
                let _ = std::fs::remove_dir_all(&work);
                repo::finish(&ctx.db, &job, JobStatus::Failed, None, Some(serde_json::to_value(&e)?)).await?;
                return Ok(());
            }
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    let job = repo::get(&ctx.db, job.id).await?;
    if !job.status().is_terminal() {
        let msg = last_err.map(|e| e.message).unwrap_or_else(|| "aucun fournisseur disponible".into());
        repo::finish(&ctx.db, &job, JobStatus::Failed, None, Some(json!({"kind": "unavailable", "message": format!("échec après tous les replis : {msg}")}))).await?;
    }
    Ok(())
}

async fn attempt(ctx: &Ctx, job: &JobRow, model: &catalog::ModelRow, provider: &Arc<dyn Provider>, exec: &Exec, work: &Path, constraints: &Constraints) -> Result<Outcome> {
    let resuming = job.provider_job_id.is_some() && job.model_id == Some(model.id);
    let attempt_no = if resuming { job.attempts.max(1) } else { repo::increment_attempt(&ctx.db, job.id).await? };
    if !resuming && attempt_no > job.max_attempts + 1 {
        return Ok(Outcome::Fatal(ProviderError::new(ErrorKind::Internal, format!("nombre maximal de tentatives atteint ({})", job.max_attempts))));
    }
    let req = match build_request(ctx, job, model, provider, attempt_no as u32, work).await {
        Ok(r) => r,
        Err(ServiceError::Provider(e)) => return Ok(if e.should_fallback() { Outcome::Fallback(e) } else { Outcome::Fatal(e) }),
        Err(e) => return Ok(Outcome::Fatal(ProviderError::invalid(e.to_string()))),
    };
    let attempt_id: Uuid = sqlx::query_scalar(
        "INSERT INTO job_attempts (job_id, attempt_no, model_id, status, worker, request) VALUES ($1,$2,$3,'running',$4,$5)
         ON CONFLICT (job_id, attempt_no) DO UPDATE SET worker = EXCLUDED.worker RETURNING id",
    )
    .bind(job.id)
    .bind(attempt_no)
    .bind(model.id)
    .bind(&exec.worker)
    .bind(json!({"model": model.slug, "version": model.version, "prompt": req.input.prompt, "seed": req.input.seed, "params": req.input.extra, "resumed": resuming}))
    .fetch_one(&ctx.db)
    .await?;
    let started = Instant::now();
    let result = drive(ctx, job, model, provider, &req, exec, resuming).await;
    let latency = started.elapsed().as_millis() as i64;
    match result {
        Ok(Some(output)) => {
            let cost = provider.actual_cost(&req, &output);
            let simulated = provider.kind() == ProviderKind::Mock || output.meta.get("simulated").and_then(Value::as_bool).unwrap_or(false);
            let ingested = ingest_outputs(ctx, job, provider, &req, &output, simulated, work).await;
            let asset_ids = match ingested {
                Ok(a) => a,
                Err(e) => {
                    finish_attempt(ctx, attempt_id, "failed", Some(&cost), Some(json!({"message": e.to_string()}))).await?;
                    record_cost(ctx, job, attempt_id, model, &cost, constraints, "sorties non récupérables").await?;
                    return Ok(Outcome::Fatal(ProviderError::bad_response(format!("ingestion des sorties : {e}"))));
                }
            };
            let cost_ref = record_cost(ctx, job, attempt_id, model, &cost, constraints, "génération").await?;
            finish_attempt(ctx, attempt_id, "succeeded", Some(&cost), None).await?;
            catalog::record_run(&ctx.db, model.id, true, Some(latency)).await?;
            ctx.registry.circuit.record_success(&model.provider_id);
            let mut out = post_process(ctx, job, &req, &output, &asset_ids).await?;
            if let Value::Object(m) = &mut out {
                m.insert("model".into(), json!({"id": model.id, "name": model.name, "provider": model.provider_id, "version": model.version}));
                m.insert("simulated".into(), json!(simulated));
                m.insert("cost_reference_micros".into(), json!(cost_ref));
                m.insert("cost_confirmed".into(), json!(cost.confirmed));
                m.insert("latency_ms".into(), json!(latency));
                m.insert("meta".into(), Value::Object(output.meta.clone()));
            }
            repo::finish(&ctx.db, job, JobStatus::Succeeded, Some(out), None).await?;
            Ok(Outcome::Done)
        }
        Ok(None) => {
            // Annulé
            finish_attempt(ctx, attempt_id, "canceled", None, None).await?;
            if job.provider_job_id.is_some() || resuming {
                let est = provider.estimate(&req);
                record_cost(
                    ctx,
                    job,
                    attempt_id,
                    model,
                    &CostReport { amount: est, confirmed: false, gpu_ms: None },
                    constraints,
                    "annulé après soumission : coût éventuel à confirmer",
                )
                .await?;
            }
            let j = repo::get(&ctx.db, job.id).await?;
            repo::finish(&ctx.db, &j, JobStatus::Canceled, None, Some(json!({"message": "annulé"}))).await?;
            Ok(Outcome::Done)
        }
        Err(e) => {
            finish_attempt(ctx, attempt_id, "failed", None, Some(serde_json::to_value(&e)?)).await?;
            catalog::record_run(&ctx.db, model.id, false, None).await?;
            if e.counts_for_circuit() {
                ctx.registry.circuit.record_failure(&model.provider_id);
            }
            if e.possibly_billed {
                // Échec potentiellement facturé : imputé à confirmer (FI-05).
                let est = provider.estimate(&req);
                record_cost(ctx, job, attempt_id, model, &CostReport { amount: est, confirmed: false, gpu_ms: None }, constraints, "échec potentiellement facturé").await?;
            }
            // Le suivi distant est abandonné : la prochaine tentative resoumettra.
            repo::set_provider_job(&ctx.db, job.id, model.id, None).await?;
            let j = repo::get(&ctx.db, job.id).await?;
            if e.is_retryable() && j.attempts < j.max_attempts {
                Ok(Outcome::Retry(e))
            } else if e.should_fallback() || e.is_retryable() {
                Ok(Outcome::Fallback(e))
            } else {
                Ok(Outcome::Fatal(e))
            }
        }
    }
}

/// Soumission puis suivi. `Ok(None)` = annulé.
async fn drive(
    ctx: &Ctx,
    job: &JobRow,
    model: &catalog::ModelRow,
    provider: &Arc<dyn Provider>,
    req: &GenRequest,
    exec: &Exec,
    resuming: bool,
) -> std::result::Result<Option<ProviderOutput>, ProviderError> {
    let to_pe = |e: ServiceError| ProviderError::internal(e.to_string());
    let pid = if resuming {
        let id = job.provider_job_id.clone().unwrap_or_default();
        events::record(&ctx.db, job.id, job.owner_id, "resumed", json!({"provider_job_id": id, "message": "reprise du suivi sans nouvelle soumission"})).await.map_err(to_pe)?;
        id
    } else {
        if exec.cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        repo::set_progress(&ctx.db, job.id, job.owner_id, JobStatus::Running, 5, Some(&format!("soumission à {}", model.name))).await.map_err(to_pe)?;
        match provider.submit(req).await? {
            Submitted::Completed(out) => return Ok(Some(out)),
            Submitted::Pending { provider_job_id } => {
                repo::set_provider_job(&ctx.db, job.id, model.id, Some(&provider_job_id)).await.map_err(to_pe)?;
                sqlx::query("UPDATE job_attempts SET provider_job_id = $3 WHERE job_id = $1 AND attempt_no = $2")
                    .bind(job.id)
                    .bind(req.attempt as i32)
                    .bind(&provider_job_id)
                    .execute(&ctx.db)
                    .await
                    .map_err(|e| ProviderError::internal(e.to_string()))?;
                provider_job_id
            }
        }
    };
    let mut delay = Duration::from_millis(ctx.cfg.poll_interval_ms.max(200));
    let deadline = Instant::now() + Duration::from_secs(3 * 3600);
    loop {
        if exec.cancel.load(Ordering::Relaxed) {
            let _ = provider.cancel(req, &pid).await;
            return Ok(None);
        }
        if Instant::now() > deadline {
            let mut e = ProviderError::new(ErrorKind::Timeout, "suivi abandonné après 3 h");
            e.possibly_billed = true;
            let _ = provider.cancel(req, &pid).await;
            return Err(e);
        }
        match provider.status(req, &pid).await {
            Ok(RemoteStatus::Pending { progress, detail }) => {
                let p = progress.map(|p| 10 + (p as i16) * 8 / 10).unwrap_or(30);
                repo::set_progress(&ctx.db, job.id, job.owner_id, JobStatus::WaitingProvider, p, detail.as_deref()).await.map_err(to_pe)?;
            }
            Ok(RemoteStatus::Completed(v)) => {
                repo::set_progress(&ctx.db, job.id, job.owner_id, JobStatus::Running, 92, Some("récupération des résultats")).await.map_err(to_pe)?;
                return provider.fetch_result(req, v).await.map(Some);
            }
            Ok(RemoteStatus::Failed(e)) => return Err(e),
            Ok(RemoteStatus::Canceled) => return Ok(None),
            Err(e) if e.is_retryable() => {
                // erreur de suivi transitoire : on attend sans resoumettre
                tracing::warn!(job = %job.id, error = %e, "suivi fournisseur en échec temporaire");
            }
            Err(e) => return Err(e),
        }
        tokio::time::sleep(delay).await;
        delay = (delay * 3 / 2).min(Duration::from_secs(15));
    }
}

async fn finish_attempt(ctx: &Ctx, attempt: Uuid, status: &str, cost: Option<&CostReport>, error: Option<Value>) -> Result<()> {
    sqlx::query("UPDATE job_attempts SET status = $2, finished_at = now(), cost_micros = $3, currency = $4, billed_ms = $5, error = $6 WHERE id = $1")
        .bind(attempt)
        .bind(status)
        .bind(cost.map(|c| c.amount.micros))
        .bind(cost.map(|c| c.amount.currency.clone()))
        .bind(cost.and_then(|c| c.gpu_ms))
        .bind(error)
        .execute(&ctx.db)
        .await?;
    Ok(())
}

async fn record_cost(ctx: &Ctx, job: &JobRow, attempt: Uuid, model: &catalog::ModelRow, cost: &CostReport, c: &Constraints, note: &str) -> Result<i64> {
    budget::record_spend(
        ctx,
        &budget::Spend {
            owner: job.owner_id,
            project: job.project_id,
            job: job.id,
            attempt: Some(attempt),
            provider: &model.provider_id,
            model: Some(model.id),
            production_type: job.production_type.as_deref().unwrap_or("other"),
            amount: Money::new(cost.amount.micros, cost.amount.currency.clone()),
            confirmed: cost.confirmed,
            gpu_ms: cost.gpu_ms,
            is_test: c.is_test,
            note,
        },
    )
    .await
}

/// Rapatrie les sorties dans le stockage privé et la bibliothèque.
async fn ingest_outputs(ctx: &Ctx, job: &JobRow, provider: &Arc<dyn Provider>, req: &GenRequest, out: &ProviderOutput, simulated: bool, work: &Path) -> Result<Vec<Uuid>> {
    let input = JobInput::parse(&job.input)?;
    let retention = input.retention.as_deref().filter(|r| matches!(*r, "keep" | "draft" | "intermediate")).unwrap_or("keep");
    let base_name = input.output_name.clone().unwrap_or_else(|| format!("{} – {}", job.kind, req.model.slug));
    let mut ids = Vec::new();
    for (i, a) in out.artifacts.iter().enumerate() {
        let name = a.name.clone().map(|n| format!("{base_name} – {n}")).unwrap_or_else(|| format!("{base_name} {}", i + 1));
        let na = NewAsset {
            owner: job.owner_id,
            project: job.project_id,
            name: &name,
            source: "generated",
            simulated,
            job: Some(job.id),
            retention,
            metadata: json!({"model": req.model.slug, "provider": req.model.provider_id, "seed": out.meta.get("seed"), "prompt": req.input.prompt}),
            tags: vec![job.kind.clone()],
        };
        let path: PathBuf = match &a.data {
            ArtifactData::File(p) => p.clone(),
            ArtifactData::Bytes(b) => {
                let p = work.join(format!("out-{i}.bin"));
                tokio::fs::write(&p, b).await?;
                p
            }
            ArtifactData::Url(u) => {
                let p = work.join(format!("dl-{i}.bin"));
                let auth = provider.download_auth(u);
                studio_providers::http::download_to_file(&ctx.http, &ctx.cfg.url_policy, u, auth.as_deref(), &p, studio_providers::http::MAX_DOWNLOAD_BYTES).await?;
                p
            }
            ArtifactData::StoredKey(k) => {
                if !req.upload_targets.iter().any(|t| &t.key == k) {
                    return Err(ServiceError::Invalid("clé de sortie inattendue renvoyée par le worker".into()));
                }
                let p = work.join(format!("stored-{i}.bin"));
                ctx.store.download_to(k, &p).await?;
                let row = assets::ingest_file(ctx, &p, &na).await?;
                let _ = ctx.store.delete(k).await;
                ids.push(row.id);
                continue;
            }
        };
        let row = assets::ingest_file(ctx, &path, &na).await?;
        ids.push(row.id);
    }
    Ok(ids)
}

/// Post-traitement métier selon le type de job.
async fn post_process(ctx: &Ctx, job: &JobRow, req: &GenRequest, out: &ProviderOutput, asset_ids: &[Uuid]) -> Result<Value> {
    let kind = job.kind().unwrap_or(JobKind::Tts);
    let input = JobInput::parse(&job.input)?;
    let mut res = json!({ "asset_ids": asset_ids, "primary_asset_id": asset_ids.first() });
    match kind {
        JobKind::ScriptGenerate => {
            let project = job.project_id.ok_or_else(|| ServiceError::Invalid("un script doit appartenir à un projet".into()))?;
            let json_v = out.json.clone().ok_or_else(|| ServiceError::Invalid("réponse non structurée".into()))?;
            let mut s: GeneratedScript = serde_json::from_value(json_v)?;
            if s.hook.trim().is_empty() && s.body.trim().is_empty() {
                return Err(ServiceError::Invalid("script vide renvoyé par le modèle".into()));
            }
            let brief = input.brief.clone().unwrap_or_default();
            let affiliate = brief.affiliate || brief.template.as_deref() == Some("affiliate");
            content::enforce_disclosure(&mut s, affiliate);
            let row = content::save_script(&ctx.db, job.owner_id, project, input.lineage_id, &s, &brief, "generated", Some(job.id)).await?;
            res["script_id"] = json!(row.id);
            res["script"] = serde_json::to_value(&row)?;
        }
        JobKind::HooksGenerate | JobKind::ContentGenerate | JobKind::QualityJudge => {
            res["result"] = out.json.clone().unwrap_or_else(|| json!({"text": out.text}));
        }
        JobKind::Translate => {
            res["text"] = json!(out.text);
        }
        JobKind::VoiceClone => {
            let pv = out.json.as_ref().and_then(|j| j["voice_id"].as_str()).ok_or_else(|| ServiceError::Invalid("identifiant de voix absent".into()))?;
            let name = input.voice_name.clone().unwrap_or_else(|| "Voix clonée".into());
            let (vid,): (Uuid,) = sqlx::query_as(
                "INSERT INTO voices (owner_id, name, provider_id, provider_voice_id, language, is_cloned, consent_status, consent_asset_id, sample_asset_id)
                 VALUES ($1,$2,$3,$4,$5,true,'granted',$6,$7) RETURNING id",
            )
            .bind(job.owner_id)
            .bind(&name)
            .bind(&req.model.provider_id)
            .bind(pv)
            .bind(req.input.language.as_deref().unwrap_or("fr"))
            .bind(input.consent_asset_id)
            .bind(input.audio_asset_id)
            .fetch_one(&ctx.db)
            .await?;
            res["voice_id"] = json!(vid);
        }
        JobKind::Transcribe => {
            res["text"] = json!(out.text);
            res["segments"] = serde_json::to_value(&out.segments)?;
            if !out.segments.is_empty() {
                let cues: Vec<studio_domain::timeline::Cue> =
                    out.segments.iter().map(|s| studio_domain::timeline::Cue { start_ms: s.start_ms, end_ms: s.end_ms, text: s.text.clone() }).collect();
                let srt = studio_domain::timeline::to_srt(&cues);
                let a = assets::ingest_text(
                    ctx,
                    &srt,
                    "srt",
                    "application/x-subrip",
                    "subtitle",
                    &NewAsset {
                        owner: job.owner_id,
                        project: job.project_id,
                        name: "Sous-titres.srt",
                        source: "generated",
                        simulated: false,
                        job: Some(job.id),
                        retention: "keep",
                        metadata: json!({}),
                        tags: vec!["subtitles".into()],
                    },
                )
                .await?;
                res["subtitle_asset_id"] = json!(a.id);
            }
        }
        JobKind::ActorImage | JobKind::ImageGenerate => {
            if let Some(actor) = input.actor_id {
                let view = input.reference_view.as_deref().unwrap_or("face");
                for id in asset_ids {
                    sqlx::query(
                        "INSERT INTO actor_references (actor_id, asset_id, view, is_primary)
                         SELECT $1, $2, $3, NOT EXISTS (SELECT 1 FROM actor_references WHERE actor_id = $1) FROM actors WHERE id = $1 AND owner_id = $4 ON CONFLICT DO NOTHING",
                    )
                    .bind(actor)
                    .bind(id)
                    .bind(if ["face", "profile", "three_quarter", "full_body", "other"].contains(&view) { view } else { "other" })
                    .bind(job.owner_id)
                    .execute(&ctx.db)
                    .await?;
                }
                res["actor_id"] = json!(actor);
            }
        }
        _ => {}
    }
    if let Some(t) = &out.text
        && res.get("text").is_none()
        && kind.capability() == Some(Capability::TextGeneration)
    {
        res["text"] = json!(t);
    }
    Ok(res)
}
