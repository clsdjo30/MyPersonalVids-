//! RunPod Serverless (MIS §8B, CDC02 §3, ADR-017).
//!
//! Exécution : `POST /v2/{endpoint}/run`, suivi `GET /status/{id}`, annulation
//! `POST /cancel/{id}`, santé `GET /health`. Le modèle du catalogue porte l'id d'endpoint dans
//! `remote_id`. Le worker (voir `workers/runpod`) reçoit des URLs pré-signées en lecture pour
//! les entrées et en écriture pour les sorties : aucune clé de stockage ne quitte le serveur.
//!
//! Coût : `(delayTime + executionTime) × tarif GPU/s`, majorant prudent marqué « à
//! confirmer » jusqu'au rapprochement avec la facture RunPod (FI-04, FI-08).
//!
//! Gestion (`RunpodAdmin`) : liste/création/mise à jour d'endpoints via l'API REST v1, avec
//! `workersMin = 0` imposé (aucun worker permanent par défaut).

use super::common;
use crate::error::{ErrorKind, ProviderError};
use crate::types::*;
use crate::{Provider, RemoteStatus, http};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use studio_domain::Capability;
use studio_domain::capability::{Maturity, ProviderKind};

pub struct RunpodProvider {
    base: String,
    key: Option<String>,
    client: reqwest::Client,
    caps: Vec<Capability>,
}

impl RunpodProvider {
    pub fn new(base: Option<String>, key: Option<String>) -> Self {
        Self {
            base: base.unwrap_or_else(|| "https://api.runpod.ai/v2".into()).trim_end_matches('/').to_owned(),
            key,
            client: http::client(std::time::Duration::from_secs(60)),
            caps: vec![
                Capability::ImageGeneration,
                Capability::ImageEdit,
                Capability::TextToSpeech,
                Capability::VoiceClone,
                Capability::LipSync,
                Capability::TalkingAvatar,
                Capability::ImageToVideo,
                Capability::TextToVideo,
                Capability::Transcription,
                Capability::Upscale,
                Capability::BackgroundRemoval,
                Capability::Music,
                Capability::TextGeneration,
            ],
        }
    }

    fn key(&self) -> Result<&str, ProviderError> {
        self.key.as_deref().ok_or_else(|| ProviderError::not_configured("RUNPOD_API_KEY absent"))
    }

    fn endpoint<'a>(&self, req: &'a GenRequest) -> Result<&'a str, ProviderError> {
        let e = req.model.remote_id.as_str();
        if e.is_empty() || !e.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(ProviderError::not_configured(format!("endpoint RunPod invalide pour {}", req.model.slug)));
        }
        Ok(e)
    }

    /// Charge utile normalisée attendue par les handlers `workers/runpod/*`.
    pub fn payload(req: &GenRequest) -> Value {
        let i = &req.input;
        let media = |m: &Option<MediaRef>| m.as_ref().and_then(|x| x.url.clone());
        json!({
            "input": {
                "task": req.capability.as_str(),
                "job_id": req.job_id,
                "attempt": req.attempt,
                "model": { "slug": req.model.slug, "version": req.model.version, "params": req.model.params.get("defaults").cloned().unwrap_or(Value::Null) },
                "prompt": i.prompt, "negative_prompt": i.negative_prompt, "text": i.text,
                "language": i.language, "voice_id": i.voice_id, "speed": i.speed, "emotion": i.emotion,
                "width": i.width, "height": i.height, "aspect": i.aspect, "duration_s": i.duration_s,
                "seed": i.seed, "scale": i.scale,
                "image_url": media(&i.image), "audio_url": media(&i.audio), "video_url": media(&i.video),
                "reference_urls": i.references.iter().filter_map(|r| r.url.clone()).collect::<Vec<_>>(),
                "extra": i.extra,
                "outputs": req.upload_targets,
            }
        })
    }

    fn map_status(&self, v: &Value) -> RemoteStatus {
        match v["status"].as_str().unwrap_or("") {
            "IN_QUEUE" => RemoteStatus::Pending { progress: Some(0), detail: Some("en file RunPod".into()) },
            "IN_PROGRESS" => {
                RemoteStatus::Pending { progress: v.pointer("/output/progress").and_then(Value::as_u64).map(|p| p.min(99) as u8), detail: Some("en cours sur GPU".into()) }
            }
            "COMPLETED" => RemoteStatus::Completed(v.clone()),
            "CANCELLED" => RemoteStatus::Canceled,
            "TIMED_OUT" => {
                let mut e = ProviderError::new(ErrorKind::Timeout, "délai d'exécution RunPod dépassé");
                e.possibly_billed = true;
                RemoteStatus::Failed(e)
            }
            "FAILED" => {
                let msg = v["error"]
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| v.pointer("/output/error").and_then(Value::as_str).map(str::to_owned))
                    .unwrap_or_else(|| "échec du worker".into());
                let mut e = ProviderError::new(if msg.contains("invalid") || msg.contains("validation") { ErrorKind::InvalidRequest } else { ErrorKind::Unavailable }, msg);
                e.possibly_billed = true;
                RemoteStatus::Failed(e)
            }
            other => RemoteStatus::Pending { progress: None, detail: Some(format!("état RunPod : {other}")) },
        }
    }
}

#[async_trait]
impl Provider for RunpodProvider {
    fn id(&self) -> &str {
        "runpod"
    }
    fn kind(&self) -> ProviderKind {
        ProviderKind::Runpod
    }
    fn maturity(&self) -> Maturity {
        Maturity::Integrated
    }
    fn capabilities(&self) -> &[Capability] {
        &self.caps
    }
    fn is_configured(&self) -> bool {
        self.key.is_some()
    }

    async fn submit(&self, req: &GenRequest) -> Result<Submitted, ProviderError> {
        let ep = self.endpoint(req)?;
        let v = http::send_json(self.client.post(format!("{}/{ep}/run", self.base)).header("authorization", self.key()?).json(&Self::payload(req))).await?;
        let id = v["id"].as_str().ok_or_else(|| ProviderError::bad_response("réponse /run sans id"))?;
        Ok(Submitted::Pending { provider_job_id: id.to_owned() })
    }

    async fn status(&self, req: &GenRequest, id: &str) -> Result<RemoteStatus, ProviderError> {
        let ep = self.endpoint(req)?;
        let v = http::send_json(self.client.get(format!("{}/{ep}/status/{id}", self.base)).header("authorization", self.key()?)).await?;
        Ok(self.map_status(&v))
    }

    async fn cancel(&self, req: &GenRequest, id: &str) -> Result<bool, ProviderError> {
        let ep = self.endpoint(req)?;
        http::send(self.client.post(format!("{}/{ep}/cancel/{id}", self.base)).header("authorization", self.key()?)).await?;
        Ok(true)
    }

    async fn fetch_result(&self, _req: &GenRequest, v: Value) -> Result<ProviderOutput, ProviderError> {
        let o = &v["output"];
        if let Some(err) = o.get("error").and_then(Value::as_str) {
            return Err(ProviderError::new(ErrorKind::InvalidRequest, err.to_owned()));
        }
        let mut out = ProviderOutput { text: o["text"].as_str().map(str::to_owned), json: o.get("json").cloned().filter(|j| !j.is_null()), ..Default::default() };
        if let Some(arts) = o["artifacts"].as_array() {
            for a in arts {
                let mime = a["mime"].as_str().unwrap_or("application/octet-stream").to_owned();
                let data = if let Some(k) = a["key"].as_str() {
                    ArtifactData::StoredKey(k.to_owned())
                } else if let Some(u) = a["url"].as_str() {
                    ArtifactData::Url(u.to_owned())
                } else {
                    continue;
                };
                out.artifacts.push(Artifact { kind: common::guess_kind(&mime), mime, data, name: a["name"].as_str().map(str::to_owned) });
            }
        }
        if let Some(segs) = o["segments"].as_array() {
            out.segments = segs
                .iter()
                .filter_map(|s| {
                    Some(Segment { start_ms: (s["start"].as_f64()? * 1000.0) as u64, end_ms: (s["end"].as_f64()? * 1000.0) as u64, text: s["text"].as_str()?.trim().to_owned() })
                })
                .collect();
        }
        if let Some(meta) = o["meta"].as_object() {
            out.meta = meta.clone();
        }
        let delay = v["delayTime"].as_i64().unwrap_or(0);
        let exec = v["executionTime"].as_i64().unwrap_or(0);
        out.billed_ms = Some(delay + exec);
        out.meta.insert("runpod_delay_ms".into(), json!(delay));
        out.meta.insert("runpod_execution_ms".into(), json!(exec));
        if out.artifacts.is_empty() && out.text.is_none() && out.json.is_none() && out.segments.is_empty() {
            return Err(ProviderError::bad_response("le worker RunPod n'a renvoyé aucune sortie"));
        }
        Ok(out)
    }

    async fn health(&self) -> Result<(), ProviderError> {
        self.key()?;
        Ok(())
    }
}

impl RunpodProvider {
    /// État d'un endpoint (`/health`) : workers et file. Gratuit.
    pub async fn endpoint_health(&self, endpoint: &str) -> Result<Value, ProviderError> {
        http::send_json(self.client.get(format!("{}/{endpoint}/health", self.base)).header("authorization", self.key()?)).await
    }
}

// ---------------------------------------------------------------- gestion des endpoints

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EndpointConfig {
    pub name: String,
    pub template_id: String,
    pub gpu_type_ids: Vec<String>,
    #[serde(default)]
    pub workers_min: u32,
    pub workers_max: u32,
    pub idle_timeout: u32,
    pub execution_timeout_ms: u64,
    #[serde(default)]
    pub flashboot: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_volume_id: Option<String>,
}

impl EndpointConfig {
    /// Garde-fous : aucun worker actif permanent, plafond de 2 workers par défaut, timeouts bornés.
    pub fn validate(&self, allow_active_workers: bool) -> Result<(), ProviderError> {
        if self.workers_min > 0 && !allow_active_workers {
            return Err(ProviderError::invalid("workersMin > 0 interdit sans autorisation explicite (coût permanent)"));
        }
        if self.workers_max == 0 || self.workers_max > 5 {
            return Err(ProviderError::invalid("workersMax doit être entre 1 et 5"));
        }
        if !(1..=3600).contains(&self.idle_timeout) {
            return Err(ProviderError::invalid("idleTimeout entre 1 et 3600 s"));
        }
        if !(10_000..=3_600_000).contains(&self.execution_timeout_ms) {
            return Err(ProviderError::invalid("executionTimeoutMs entre 10 s et 1 h"));
        }
        if self.gpu_type_ids.is_empty() {
            return Err(ProviderError::invalid("au moins un type de GPU"));
        }
        Ok(())
    }
}

pub struct RunpodAdmin {
    base: String,
    key: Option<String>,
    client: reqwest::Client,
}

impl RunpodAdmin {
    pub fn new(base: Option<String>, key: Option<String>) -> Self {
        Self { base: base.unwrap_or_else(|| "https://rest.runpod.io/v1".into()).trim_end_matches('/').to_owned(), key, client: http::client(std::time::Duration::from_secs(30)) }
    }

    fn auth(&self) -> Result<String, ProviderError> {
        Ok(format!("Bearer {}", self.key.as_deref().ok_or_else(|| ProviderError::not_configured("RUNPOD_API_KEY absent"))?))
    }

    pub async fn list_endpoints(&self) -> Result<Value, ProviderError> {
        http::send_json(self.client.get(format!("{}/endpoints", self.base)).header("authorization", self.auth()?)).await
    }

    /// Création d'un endpoint : action engageant potentiellement des coûts, appelée seulement
    /// depuis l'administration après confirmation explicite.
    pub async fn create_endpoint(&self, cfg: &EndpointConfig) -> Result<Value, ProviderError> {
        cfg.validate(false)?;
        http::send_json(self.client.post(format!("{}/endpoints", self.base)).header("authorization", self.auth()?).json(cfg)).await
    }

    pub async fn update_endpoint(&self, id: &str, cfg: &EndpointConfig) -> Result<Value, ProviderError> {
        cfg.validate(false)?;
        if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(ProviderError::invalid("identifiant d'endpoint invalide"));
        }
        http::send_json(self.client.patch(format!("{}/endpoints/{id}", self.base)).header("authorization", self.auth()?).json(cfg)).await
    }

    pub async fn create_template(&self, name: &str, image: &str, env: &serde_json::Map<String, Value>) -> Result<Value, ProviderError> {
        let body = json!({"name": name, "imageName": image, "isServerless": true, "containerDiskInGb": 30, "env": env});
        http::send_json(self.client.post(format!("{}/templates", self.base)).header("authorization", self.auth()?).json(&body)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_domain::JobKind;
    use studio_domain::money::{PriceUnit, Pricing};
    use uuid::Uuid;
    use wiremock::matchers::{body_partial_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn req() -> GenRequest {
        GenRequest {
            job_id: Uuid::new_v4(),
            attempt: 1,
            kind: JobKind::TalkingAvatar,
            capability: Capability::TalkingAvatar,
            model: ModelSpec {
                id: Uuid::new_v4(),
                provider_id: "runpod".into(),
                slug: "infinitetalk".into(),
                version: "1".into(),
                remote_id: "ep123".into(),
                pricing: Pricing { unit: PriceUnit::GpuSecond, price_micros: 339, ..Pricing::free() },
                params: Value::Null,
            },
            input: GenInput {
                prompt: Some("parle".into()),
                image: Some(MediaRef { url: Some("https://s3/img.png".into()), ..Default::default() }),
                audio: Some(MediaRef { url: Some("https://s3/a.wav".into()), ..Default::default() }),
                ..Default::default()
            },
            upload_targets: vec![UploadTarget { key: "media/o/out.mp4".into(), put_url: "https://s3/put".into(), mime: "video/mp4".into() }],
            idempotency_key: "k".into(),
        }
    }

    #[tokio::test]
    async fn run_status_result_cost() {
        let s = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/ep123/run"))
            .and(header("authorization", "rpa_test"))
            .and(body_partial_json(json!({"input": {"task": "talking_avatar", "image_url": "https://s3/img.png", "outputs": [{"key": "media/o/out.mp4"}]}})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "job-1", "status": "IN_QUEUE"})))
            .mount(&s)
            .await;
        Mock::given(method("GET"))
            .and(path("/ep123/status/job-1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "job-1", "status": "COMPLETED", "delayTime": 12000, "executionTime": 48000,
                "output": {"artifacts": [{"key": "media/o/out.mp4", "mime": "video/mp4"}], "meta": {"seed": 42}}
            })))
            .mount(&s)
            .await;
        let p = RunpodProvider::new(Some(s.uri()), Some("rpa_test".into()));
        let r = req();
        let Submitted::Pending { provider_job_id } = p.submit(&r).await.unwrap() else { panic!() };
        let RemoteStatus::Completed(v) = p.status(&r, &provider_job_id).await.unwrap() else { panic!() };
        let out = p.fetch_result(&r, v).await.unwrap();
        assert!(matches!(&out.artifacts[0].data, ArtifactData::StoredKey(k) if k == "media/o/out.mp4"));
        assert_eq!(out.billed_ms, Some(60_000));
        let cost = p.actual_cost(&r, &out);
        assert_eq!(cost.amount.micros, 339 * 60);
        assert!(!cost.confirmed);
    }

    #[tokio::test]
    async fn failure_states() {
        let s = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/ep123/status/a"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"status": "FAILED", "error": "CUDA out of memory"})))
            .mount(&s)
            .await;
        Mock::given(method("GET")).and(path("/ep123/status/b")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"status": "TIMED_OUT"}))).mount(&s).await;
        Mock::given(method("POST")).and(path("/ep123/run")).respond_with(ResponseTemplate::new(429).insert_header("retry-after", "7")).mount(&s).await;
        let p = RunpodProvider::new(Some(s.uri()), Some("k".into()));
        let r = req();
        assert!(matches!(p.status(&r, "a").await.unwrap(), RemoteStatus::Failed(e) if e.possibly_billed));
        assert!(matches!(p.status(&r, "b").await.unwrap(), RemoteStatus::Failed(e) if e.kind == ErrorKind::Timeout));
        let e = p.submit(&r).await.unwrap_err();
        assert_eq!(e.kind, ErrorKind::RateLimited);
        assert_eq!(e.retry_after_ms, Some(7000));
        let unconfigured = RunpodProvider::new(Some(s.uri()), None);
        assert_eq!(unconfigured.submit(&r).await.unwrap_err().kind, ErrorKind::NotConfigured);
    }

    #[test]
    fn endpoint_guardrails() {
        let mut c = EndpointConfig {
            name: "x".into(),
            template_id: "t".into(),
            gpu_type_ids: vec!["NVIDIA A40".into()],
            workers_min: 0,
            workers_max: 1,
            idle_timeout: 5,
            execution_timeout_ms: 600_000,
            flashboot: true,
            network_volume_id: None,
        };
        assert!(c.validate(false).is_ok());
        c.workers_min = 1;
        assert!(c.validate(false).is_err(), "aucun worker permanent par défaut");
        c.workers_min = 0;
        c.workers_max = 50;
        assert!(c.validate(false).is_err());
        let j = serde_json::to_value(EndpointConfig { workers_max: 2, ..c }).unwrap();
        assert_eq!(j["workersMin"], 0);
        assert_eq!(j["gpuTypeIds"][0], "NVIDIA A40");
    }
}
