//! Replicate : prédictions asynchrones sur modèles officiels (`owner/name`).
//! Les fichiers de sortie exigent l'en-tête d'authentification et sont supprimés après 1 h :
//! le moteur de jobs les rapatrie immédiatement dans le stockage privé.

use super::common;
use crate::error::{ErrorKind, ProviderError};
use crate::types::*;
use crate::{Provider, RemoteStatus, http};
use async_trait::async_trait;
use serde_json::{Value, json};
use studio_domain::Capability;
use studio_domain::capability::{Maturity, ProviderKind};

pub struct ReplicateProvider {
    base: String,
    key: Option<String>,
    client: reqwest::Client,
}

impl ReplicateProvider {
    pub fn new(base: Option<String>, key: Option<String>) -> Self {
        Self { base: base.unwrap_or_else(|| "https://api.replicate.com/v1".into()).trim_end_matches('/').to_owned(), key, client: http::client(std::time::Duration::from_secs(60)) }
    }
    fn auth(&self) -> Result<String, ProviderError> {
        Ok(format!("Bearer {}", self.key.as_deref().ok_or_else(|| ProviderError::not_configured("REPLICATE_API_TOKEN absent"))?))
    }
    fn valid_id(id: &str) -> bool {
        !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric())
    }
}

const CAPS: [Capability; 12] = [
    Capability::ImageGeneration,
    Capability::ImageEdit,
    Capability::ImageToVideo,
    Capability::TextToVideo,
    Capability::TalkingAvatar,
    Capability::LipSync,
    Capability::TextToSpeech,
    Capability::Transcription,
    Capability::Upscale,
    Capability::BackgroundRemoval,
    Capability::Music,
    Capability::TextGeneration,
];

#[async_trait]
impl Provider for ReplicateProvider {
    fn id(&self) -> &str {
        "replicate"
    }
    fn kind(&self) -> ProviderKind {
        ProviderKind::Commercial
    }
    fn maturity(&self) -> Maturity {
        Maturity::Integrated
    }
    fn capabilities(&self) -> &[Capability] {
        &CAPS
    }
    fn is_configured(&self) -> bool {
        self.key.is_some()
    }

    async fn submit(&self, req: &GenRequest) -> Result<Submitted, ProviderError> {
        let model = &req.model.remote_id;
        let mut parts = model.split('/');
        let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(ProviderError::not_configured("remote_id Replicate attendu : owner/name"));
        };
        let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if !ok(owner) || !ok(name) {
            return Err(ProviderError::not_configured("remote_id Replicate invalide"));
        }
        let body = json!({ "input": Value::Object(common::generic_input(req)) });
        let v = http::send_json(
            self.client.post(format!("{}/models/{owner}/{name}/predictions", self.base)).header("authorization", self.auth()?).header("Cancel-After", "30m").json(&body),
        )
        .await?;
        let id = v["id"].as_str().ok_or_else(|| ProviderError::bad_response("prédiction sans id"))?;
        Ok(Submitted::Pending { provider_job_id: id.to_owned() })
    }

    async fn status(&self, _req: &GenRequest, id: &str) -> Result<RemoteStatus, ProviderError> {
        if !Self::valid_id(id) {
            return Err(ProviderError::invalid("id de prédiction invalide"));
        }
        let v = http::send_json(self.client.get(format!("{}/predictions/{id}", self.base)).header("authorization", self.auth()?)).await?;
        Ok(match v["status"].as_str().unwrap_or("") {
            "starting" => RemoteStatus::Pending { progress: Some(0), detail: Some("démarrage".into()) },
            "processing" => RemoteStatus::Pending { progress: None, detail: Some("traitement".into()) },
            "succeeded" => RemoteStatus::Completed(v),
            "canceled" => RemoteStatus::Canceled,
            "failed" => {
                let mut e = ProviderError::new(ErrorKind::Unavailable, v["error"].as_str().unwrap_or("échec Replicate").to_owned());
                e.possibly_billed = true;
                RemoteStatus::Failed(e)
            }
            other => RemoteStatus::Pending { progress: None, detail: Some(format!("état : {other}")) },
        })
    }

    async fn cancel(&self, _req: &GenRequest, id: &str) -> Result<bool, ProviderError> {
        if !Self::valid_id(id) {
            return Err(ProviderError::invalid("id de prédiction invalide"));
        }
        http::send(self.client.post(format!("{}/predictions/{id}/cancel", self.base)).header("authorization", self.auth()?)).await?;
        Ok(true)
    }

    async fn fetch_result(&self, _req: &GenRequest, v: Value) -> Result<ProviderOutput, ProviderError> {
        let output = &v["output"];
        let mut out = ProviderOutput::default();
        match output {
            Value::String(s) if !s.starts_with("http") => out.text = Some(s.clone()),
            Value::Array(a) if a.iter().all(|x| x.as_str().is_some_and(|s| !s.starts_with("http"))) && !a.is_empty() => {
                out.text = Some(a.iter().filter_map(Value::as_str).collect::<String>())
            }
            _ => out.artifacts = common::url_artifacts(output),
        }
        if out.artifacts.is_empty() && out.text.is_none() {
            return Err(ProviderError::bad_response("sortie Replicate vide (expirée après 1 h ?)"));
        }
        if let Some(t) = v.pointer("/metrics/predict_time").and_then(Value::as_f64) {
            out.billed_ms = Some((t * 1000.0) as i64);
        }
        // Les fichiers Replicate exigent l'authentification au téléchargement.
        Ok(out)
    }

    fn download_auth(&self, url: &str) -> Option<String> {
        let host = reqwest::Url::parse(url).ok()?.host_str()?.to_ascii_lowercase();
        let ours = host == "replicate.delivery" || host.ends_with(".replicate.delivery") || host == "api.replicate.com";
        if ours { self.auth().ok() } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_domain::JobKind;
    use studio_domain::money::Pricing;
    use uuid::Uuid;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn prediction_flow() {
        let s = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/models/black-forest-labs/flux-schnell/predictions"))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({"id": "abc123", "status": "starting"})))
            .mount(&s)
            .await;
        Mock::given(method("GET"))
            .and(path("/predictions/abc123"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"id": "abc123", "status": "succeeded", "output": ["https://replicate.delivery/x/out.webp"], "metrics": {"predict_time": 1.25}})),
            )
            .mount(&s)
            .await;
        let p = ReplicateProvider::new(Some(s.uri()), Some("r8_x".into()));
        let r = GenRequest {
            job_id: Uuid::new_v4(),
            attempt: 1,
            kind: JobKind::ImageGenerate,
            capability: Capability::ImageGeneration,
            model: ModelSpec {
                id: Uuid::new_v4(),
                provider_id: "replicate".into(),
                slug: "flux-schnell".into(),
                version: "".into(),
                remote_id: "black-forest-labs/flux-schnell".into(),
                pricing: Pricing::free(),
                params: Value::Null,
            },
            input: GenInput { prompt: Some("portrait".into()), ..Default::default() },
            upload_targets: vec![],
            idempotency_key: "k".into(),
        };
        let Submitted::Pending { provider_job_id } = p.submit(&r).await.unwrap() else { panic!() };
        let RemoteStatus::Completed(v) = p.status(&r, &provider_job_id).await.unwrap() else { panic!() };
        let o = p.fetch_result(&r, v).await.unwrap();
        assert_eq!(o.artifacts[0].kind, ArtifactKind::Image);
        assert_eq!(o.billed_ms, Some(1250));
        assert!(p.status(&r, "../x").await.is_err());
    }
}
