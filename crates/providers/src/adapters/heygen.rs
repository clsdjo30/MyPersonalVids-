//! HeyGen (avatar parlant à partir d'une image et d'un audio) — API v3 `POST /v3/videos`.

use crate::error::{ErrorKind, ProviderError};
use crate::types::*;
use crate::{Provider, RemoteStatus, http};
use async_trait::async_trait;
use serde_json::{Value, json};
use studio_domain::Capability;
use studio_domain::capability::{Maturity, ProviderKind};

pub struct HeygenProvider {
    base: String,
    key: Option<String>,
    client: reqwest::Client,
}

impl HeygenProvider {
    pub fn new(base: Option<String>, key: Option<String>) -> Self {
        Self { base: base.unwrap_or_else(|| "https://api.heygen.com".into()).trim_end_matches('/').to_owned(), key, client: http::client(std::time::Duration::from_secs(60)) }
    }
    fn key(&self) -> Result<&str, ProviderError> {
        self.key.as_deref().ok_or_else(|| ProviderError::not_configured("HEYGEN_API_KEY absent"))
    }
}

const CAPS: [Capability; 2] = [Capability::TalkingAvatar, Capability::LipSync];

#[async_trait]
impl Provider for HeygenProvider {
    fn id(&self) -> &str {
        "heygen"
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
        let image = req.input.image.as_ref().and_then(|i| i.url.clone()).ok_or_else(|| ProviderError::invalid("URL d'image requise"))?;
        let mut body = json!({ "type": "image", "image": { "type": "url", "url": image } });
        if let Some(a) = req.input.audio.as_ref().and_then(|a| a.url.clone()) {
            body["audio_url"] = json!(a);
        } else if let (Some(text), Some(voice)) = (&req.input.text, &req.input.voice_id) {
            body["script"] = json!(text);
            body["voice_id"] = json!(voice);
        } else {
            return Err(ProviderError::invalid("audio ou texte + voix requis"));
        }
        if let Some(a) = &req.input.aspect {
            body["aspect_ratio"] = json!(a);
        }
        let v = http::send_json(self.client.post(format!("{}/v3/videos", self.base)).header("x-api-key", self.key()?).json(&body)).await?;
        let id = v.pointer("/data/video_id").and_then(Value::as_str).ok_or_else(|| ProviderError::bad_response("réponse HeyGen sans video_id"))?;
        Ok(Submitted::Pending { provider_job_id: id.to_owned() })
    }

    async fn status(&self, _req: &GenRequest, id: &str) -> Result<RemoteStatus, ProviderError> {
        if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(ProviderError::invalid("id HeyGen invalide"));
        }
        let v = http::send_json(self.client.get(format!("{}/v3/videos/{id}", self.base)).header("x-api-key", self.key()?)).await?;
        let d = v.get("data").unwrap_or(&v);
        Ok(match d["status"].as_str().unwrap_or("") {
            "completed" => RemoteStatus::Completed(d.clone()),
            "failed" => {
                let msg = d["failure_message"].as_str().or(d["error"].as_str()).unwrap_or("échec HeyGen");
                RemoteStatus::Failed(ProviderError::new(ErrorKind::Unavailable, msg.to_owned()))
            }
            s => RemoteStatus::Pending { progress: None, detail: Some(format!("HeyGen : {s}")) },
        })
    }

    async fn fetch_result(&self, _req: &GenRequest, d: Value) -> Result<ProviderOutput, ProviderError> {
        let url = d["video_url"].as_str().ok_or_else(|| ProviderError::bad_response("video_url absent"))?;
        let mut out = ProviderOutput {
            artifacts: vec![Artifact { kind: ArtifactKind::Video, mime: "video/mp4".into(), data: ArtifactData::Url(url.to_owned()), name: None }],
            ..Default::default()
        };
        if let Some(dur) = d["duration"].as_f64() {
            out.usage = Some(studio_domain::money::Usage { output_seconds: dur, requests: 1, ..Default::default() });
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
    async fn video_flow_and_cost_from_duration() {
        let s = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v3/videos"))
            .and(header("x-api-key", "hk"))
            .and(body_partial_json(json!({"type": "image", "audio_url": "https://s3/a.mp3"})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": {"video_id": "v1", "status": "pending"}})))
            .mount(&s)
            .await;
        Mock::given(method("GET"))
            .and(path("/v3/videos/v1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": {"status": "completed", "video_url": "https://cdn.heygen/v.mp4", "duration": 20.0}})))
            .mount(&s)
            .await;
        let p = HeygenProvider::new(Some(s.uri()), Some("hk".into()));
        let r = GenRequest {
            job_id: Uuid::new_v4(),
            attempt: 1,
            kind: JobKind::TalkingAvatar,
            capability: Capability::TalkingAvatar,
            model: ModelSpec {
                id: Uuid::new_v4(),
                provider_id: "heygen".into(),
                slug: "heygen-photo".into(),
                version: "v3".into(),
                remote_id: "v3".into(),
                pricing: Pricing { unit: PriceUnit::OutputSecond, price_micros: 16_667, ..Pricing::free() },
                params: Value::Null,
            },
            input: GenInput {
                image: Some(MediaRef { url: Some("https://s3/i.png".into()), ..Default::default() }),
                audio: Some(MediaRef { url: Some("https://s3/a.mp3".into()), ..Default::default() }),
                ..Default::default()
            },
            upload_targets: vec![],
            idempotency_key: "k".into(),
        };
        let Submitted::Pending { provider_job_id } = p.submit(&r).await.unwrap() else { panic!() };
        let RemoteStatus::Completed(d) = p.status(&r, &provider_job_id).await.unwrap() else { panic!() };
        let o = p.fetch_result(&r, d).await.unwrap();
        assert_eq!(p.actual_cost(&r, &o).amount.micros, 333_340);
    }
}
