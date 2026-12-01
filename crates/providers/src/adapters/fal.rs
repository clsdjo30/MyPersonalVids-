//! fal.ai (file d'attente). Accès aux modèles FLUX.2, Kling, Veo, Seedance, InfiniteTalk,
//! sync-lipsync… : chaque modèle est une entrée du catalogue (`remote_id` = id fal), les
//! différences de champs sont décrites par `params.field_map` (ADR-006).

use super::common;
use crate::error::{ErrorKind, ProviderError};
use crate::types::*;
use crate::{Provider, RemoteStatus, http};
use async_trait::async_trait;
use serde_json::{Value, json};
use studio_domain::Capability;
use studio_domain::capability::{Maturity, ProviderKind};

pub struct FalProvider {
    base: String,
    key: Option<String>,
    client: reqwest::Client,
}

impl FalProvider {
    pub fn new(base: Option<String>, key: Option<String>) -> Self {
        Self { base: base.unwrap_or_else(|| "https://queue.fal.run".into()).trim_end_matches('/').to_owned(), key, client: http::client(std::time::Duration::from_secs(60)) }
    }

    fn auth(&self) -> Result<String, ProviderError> {
        Ok(format!("Key {}", self.key.as_deref().ok_or_else(|| ProviderError::not_configured("FAL_KEY absent"))?))
    }

    /// `provider_job_id` encode les URLs renvoyées (status|response|cancel) : fal exige
    /// le chemin `{owner}/{app}` et non l'id complet du modèle.
    fn split(id: &str) -> Result<(String, String, String), ProviderError> {
        let v: Value = serde_json::from_str(id).map_err(|_| ProviderError::invalid("identifiant fal invalide"))?;
        let g = |k: &str| v[k].as_str().map(str::to_owned).ok_or_else(|| ProviderError::invalid("identifiant fal incomplet"));
        Ok((g("status_url")?, g("response_url")?, g("cancel_url")?))
    }

    fn check_same_host(&self, url: &str) -> Result<(), ProviderError> {
        // Empêche qu'une réponse altérée nous fasse envoyer la clé ailleurs.
        let host = |u: &str| url::Url::parse(u).ok().and_then(|x| x.host_str().map(str::to_owned));
        if host(url) != host(&self.base) {
            return Err(ProviderError::bad_response("URL de suivi fal sur un hôte inattendu"));
        }
        Ok(())
    }
}

const CAPS: [Capability; 9] = [
    Capability::ImageGeneration,
    Capability::ImageEdit,
    Capability::ImageToVideo,
    Capability::TextToVideo,
    Capability::TalkingAvatar,
    Capability::LipSync,
    Capability::Upscale,
    Capability::BackgroundRemoval,
    Capability::Music,
];

#[async_trait]
impl Provider for FalProvider {
    fn id(&self) -> &str {
        "fal"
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
        if model.is_empty() || model.contains("..") || !model.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.')) {
            return Err(ProviderError::not_configured("id de modèle fal invalide"));
        }
        let body = Value::Object(common::generic_input(req));
        let v = http::send_json(self.client.post(format!("{}/{model}", self.base)).header("authorization", self.auth()?).json(&body)).await?;
        let id = json!({
            "request_id": v["request_id"],
            "status_url": v["status_url"],
            "response_url": v["response_url"],
            "cancel_url": v["cancel_url"],
        });
        Self::split(&id.to_string())?;
        Ok(Submitted::Pending { provider_job_id: id.to_string() })
    }

    async fn status(&self, _req: &GenRequest, id: &str) -> Result<RemoteStatus, ProviderError> {
        let (status_url, response_url, _) = Self::split(id)?;
        self.check_same_host(&status_url)?;
        self.check_same_host(&response_url)?;
        let v = http::send_json(self.client.get(&status_url).header("authorization", self.auth()?)).await?;
        Ok(match v["status"].as_str().unwrap_or("") {
            "IN_QUEUE" => RemoteStatus::Pending { progress: Some(0), detail: v["queue_position"].as_u64().map(|p| format!("position {p} dans la file fal")) },
            "IN_PROGRESS" => RemoteStatus::Pending { progress: None, detail: Some("génération en cours".into()) },
            "COMPLETED" => {
                if let Some(err) = v["error"].as_str() {
                    let kind = match v["error_type"].as_str().unwrap_or("") {
                        t if t.contains("content") || t.contains("policy") => ErrorKind::ContentRejected,
                        t if t.contains("validation") || t.contains("input") => ErrorKind::InvalidRequest,
                        _ => ErrorKind::Unavailable,
                    };
                    RemoteStatus::Failed(ProviderError::new(kind, err.to_owned()))
                } else {
                    let result = http::send_json(self.client.get(&response_url).header("authorization", self.auth()?)).await?;
                    let mut payload = json!({"result": result});
                    payload["inference_time"] = v.pointer("/metrics/inference_time").cloned().unwrap_or(Value::Null);
                    RemoteStatus::Completed(payload)
                }
            }
            other => RemoteStatus::Pending { progress: None, detail: Some(format!("état fal : {other}")) },
        })
    }

    async fn cancel(&self, _req: &GenRequest, id: &str) -> Result<bool, ProviderError> {
        let (_, _, cancel_url) = Self::split(id)?;
        self.check_same_host(&cancel_url)?;
        match http::send(self.client.put(&cancel_url).header("authorization", self.auth()?)).await {
            Ok(_) => Ok(true),
            Err(e) if e.http_status == Some(400) => Ok(false), // déjà terminé
            Err(e) => Err(e),
        }
    }

    async fn fetch_result(&self, _req: &GenRequest, payload: Value) -> Result<ProviderOutput, ProviderError> {
        let result = &payload["result"];
        let artifacts = common::url_artifacts(result);
        if artifacts.is_empty() {
            return Err(ProviderError::bad_response("aucun média dans la réponse fal"));
        }
        let mut out = ProviderOutput { artifacts, ..Default::default() };
        if let Some(seed) = result.get("seed") {
            out.meta.insert("seed".into(), seed.clone());
        }
        if let Some(t) = payload["inference_time"].as_f64() {
            out.billed_ms = Some((t * 1000.0) as i64);
        }
        Ok(out)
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

    #[tokio::test]
    async fn queue_flow_with_field_map() {
        let s = MockServer::start().await;
        let base = s.uri();
        Mock::given(method("POST"))
            .and(path("/fal-ai/kling-video/v4/image-to-video"))
            .and(header("authorization", "Key fk"))
            .and(body_partial_json(json!({"start_image_url": "https://s3/i.png", "duration": 5, "prompt": "danse"})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "request_id": "r1",
                "status_url": format!("{base}/fal-ai/kling-video/requests/r1/status"),
                "response_url": format!("{base}/fal-ai/kling-video/requests/r1"),
                "cancel_url": format!("{base}/fal-ai/kling-video/requests/r1/cancel"),
            })))
            .mount(&s)
            .await;
        Mock::given(method("GET"))
            .and(path("/fal-ai/kling-video/requests/r1/status"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"status": "COMPLETED", "metrics": {"inference_time": 41.5}})))
            .mount(&s)
            .await;
        Mock::given(method("GET"))
            .and(path("/fal-ai/kling-video/requests/r1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"video": {"url": "https://cdn.fal/v.mp4", "content_type": "video/mp4"}})))
            .mount(&s)
            .await;
        let p = FalProvider::new(Some(base.clone()), Some("fk".into()));
        let r = GenRequest {
            job_id: Uuid::new_v4(),
            attempt: 1,
            kind: JobKind::ImageToVideo,
            capability: Capability::ImageToVideo,
            model: ModelSpec {
                id: Uuid::new_v4(),
                provider_id: "fal".into(),
                slug: "kling-v4-i2v".into(),
                version: "v4".into(),
                remote_id: "fal-ai/kling-video/v4/image-to-video".into(),
                pricing: Pricing { unit: PriceUnit::OutputSecond, price_micros: 70_000, ..Pricing::free() },
                params: json!({"field_map": {"image_url": "start_image_url"}, "drop_fields": ["aspect_ratio"]}),
            },
            input: GenInput {
                prompt: Some("danse".into()),
                duration_s: Some(5.0),
                aspect: Some("9:16".into()),
                image: Some(MediaRef { url: Some("https://s3/i.png".into()), ..Default::default() }),
                ..Default::default()
            },
            upload_targets: vec![],
            idempotency_key: "k".into(),
        };
        assert_eq!(p.estimate(&r).micros, 350_000);
        let Submitted::Pending { provider_job_id } = p.submit(&r).await.unwrap() else { panic!() };
        let RemoteStatus::Completed(v) = p.status(&r, &provider_job_id).await.unwrap() else { panic!() };
        let out = p.fetch_result(&r, v).await.unwrap();
        assert!(matches!(&out.artifacts[0].data, ArtifactData::Url(u) if u == "https://cdn.fal/v.mp4"));
        assert_eq!(out.artifacts[0].kind, ArtifactKind::Video);
        assert_eq!(out.billed_ms, Some(41_500));
    }

    #[tokio::test]
    async fn completed_with_error_and_foreign_host() {
        let s = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/x/requests/r/status"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"status": "COMPLETED", "error": "nsfw", "error_type": "content_policy_violation"})))
            .mount(&s)
            .await;
        let p = FalProvider::new(Some(s.uri()), Some("k".into()));
        let id = json!({"status_url": format!("{}/x/requests/r/status", s.uri()), "response_url": format!("{}/x/requests/r", s.uri()), "cancel_url": format!("{}/x/requests/r/cancel", s.uri())}).to_string();
        let r = GenRequest {
            job_id: Uuid::new_v4(),
            attempt: 1,
            kind: JobKind::ImageGenerate,
            capability: Capability::ImageGeneration,
            model: ModelSpec {
                id: Uuid::new_v4(),
                provider_id: "fal".into(),
                slug: "x".into(),
                version: "".into(),
                remote_id: "x".into(),
                pricing: Pricing::free(),
                params: Value::Null,
            },
            input: GenInput::default(),
            upload_targets: vec![],
            idempotency_key: "k".into(),
        };
        assert!(matches!(p.status(&r, &id).await.unwrap(), RemoteStatus::Failed(e) if e.kind == ErrorKind::ContentRejected));
        let evil = json!({"status_url": "https://evil.example/s", "response_url": "https://evil.example/r", "cancel_url": "https://evil.example/c"}).to_string();
        assert!(p.status(&r, &evil).await.is_err());
    }
}
