//! OpenAI : scripts et accroches (Chat Completions, sortie JSON), évaluation automatique,
//! traduction, TTS, transcription horodatée (whisper-1 / verbose_json) et images.
//! ⚠ Dates de fin de vie relevées : TTS 2027-01-06, whisper-1 2027-02-26 (docs/PROVIDER_CONTRACTS.md).

use super::local::{llm_messages, parse_llm_text};
use crate::error::ProviderError;
use crate::types::*;
use crate::{Provider, RemoteStatus, http};
use async_trait::async_trait;
use base64::Engine;
use serde_json::{Value, json};
use studio_domain::Capability;
use studio_domain::capability::{Maturity, ProviderKind};

pub struct OpenAiProvider {
    base: String,
    key: Option<String>,
    client: reqwest::Client,
}

impl OpenAiProvider {
    pub fn new(base: Option<String>, key: Option<String>) -> Self {
        Self { base: base.unwrap_or_else(|| "https://api.openai.com/v1".into()).trim_end_matches('/').to_owned(), key, client: http::client(std::time::Duration::from_secs(300)) }
    }
    fn auth(&self) -> Result<String, ProviderError> {
        Ok(format!("Bearer {}", self.key.as_deref().ok_or_else(|| ProviderError::not_configured("OPENAI_API_KEY absent"))?))
    }

    async fn run(&self, req: &GenRequest) -> Result<ProviderOutput, ProviderError> {
        let i = &req.input;
        let model = &req.model.remote_id;
        match req.capability {
            Capability::TextGeneration | Capability::QualityJudge | Capability::Translation => {
                let mut body = json!({ "model": model, "messages": llm_messages(req)? });
                if let Some(t) = i.temperature {
                    body["temperature"] = json!(t);
                }
                if let Some(m) = i.max_tokens {
                    body["max_completion_tokens"] = json!(m);
                }
                if i.json_output {
                    body["response_format"] = json!({"type": "json_object"});
                }
                if let Some(seed) = i.seed {
                    body["seed"] = json!(seed);
                }
                let v = http::send_json(self.client.post(format!("{}/chat/completions", self.base)).header("authorization", self.auth()?).json(&body)).await?;
                let text = v.pointer("/choices/0/message/content").and_then(Value::as_str).ok_or_else(|| ProviderError::bad_response("réponse sans contenu"))?.to_owned();
                let mut out = parse_llm_text(text, i.json_output)?;
                // Tarif MegaToken appliqué au total (entrée + sortie) ; ventilation dans meta.
                let pt = v.pointer("/usage/prompt_tokens").and_then(Value::as_u64).unwrap_or(0);
                let ct = v.pointer("/usage/completion_tokens").and_then(Value::as_u64).unwrap_or(0);
                out.usage = Some(studio_domain::money::Usage { tokens: pt + ct, requests: 1, ..Default::default() });
                out.meta.insert("prompt_tokens".into(), json!(pt));
                out.meta.insert("completion_tokens".into(), json!(ct));
                Ok(out)
            }
            Capability::TextToSpeech => {
                let text = i.text.as_deref().filter(|t| !t.trim().is_empty()).ok_or_else(|| ProviderError::invalid("texte manquant"))?;
                if text.chars().count() > 4096 {
                    return Err(ProviderError::invalid("4096 caractères maximum par requête TTS"));
                }
                let mut body = json!({ "model": model, "input": text, "voice": i.voice_id.as_deref().unwrap_or("alloy"), "response_format": "mp3", "speed": i.speed.unwrap_or(1.0).clamp(0.25, 4.0) });
                if let Some(e) = &i.emotion {
                    body["instructions"] = json!(format!("Parle en français avec une intonation {e}."));
                }
                let resp = http::send(self.client.post(format!("{}/audio/speech", self.base)).header("authorization", self.auth()?).json(&body)).await?;
                let bytes = resp.bytes().await?;
                Ok(ProviderOutput {
                    artifacts: vec![Artifact { kind: ArtifactKind::Audio, mime: "audio/mpeg".into(), data: ArtifactData::Bytes(bytes), name: Some("speech.mp3".into()) }],
                    usage: Some(studio_domain::money::Usage { characters: text.chars().count() as u64, requests: 1, ..Default::default() }),
                    ..Default::default()
                })
            }
            Capability::Transcription => {
                let audio = i.audio.as_ref().and_then(|a| a.local_path.clone()).ok_or_else(|| ProviderError::invalid("audio local requis"))?;
                let data = tokio::fs::read(&audio).await.map_err(|e| ProviderError::internal(e.to_string()))?;
                if data.len() > 25 * 1024 * 1024 {
                    return Err(ProviderError::invalid("fichier audio > 25 Mo"));
                }
                let fname = audio.file_name().and_then(|f| f.to_str()).unwrap_or("audio.mp3").to_owned();
                let mut form = reqwest::multipart::Form::new()
                    .part("file", reqwest::multipart::Part::bytes(data).file_name(fname))
                    .text("model", model.clone())
                    .text("response_format", "verbose_json")
                    .text("timestamp_granularities[]", "segment");
                if let Some(l) = &i.language {
                    form = form.text("language", l.clone());
                }
                let v = http::send_json(self.client.post(format!("{}/audio/transcriptions", self.base)).header("authorization", self.auth()?).multipart(form)).await?;
                let segments = v["segments"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|s| {
                                Some(Segment {
                                    start_ms: (s["start"].as_f64()? * 1000.0) as u64,
                                    end_ms: (s["end"].as_f64()? * 1000.0) as u64,
                                    text: s["text"].as_str()?.trim().to_owned(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let secs = v["duration"].as_f64().unwrap_or(0.0);
                Ok(ProviderOutput {
                    text: v["text"].as_str().map(str::to_owned),
                    segments,
                    usage: Some(studio_domain::money::Usage { output_seconds: secs, requests: 1, ..Default::default() }),
                    ..Default::default()
                })
            }
            Capability::ImageGeneration => {
                let prompt = i.prompt.as_deref().ok_or_else(|| ProviderError::invalid("consigne manquante"))?;
                let size = match (i.width, i.height) {
                    (Some(w), Some(h)) if h > w => "1024x1536",
                    (Some(w), Some(h)) if w > h => "1536x1024",
                    _ => "1024x1024",
                };
                let body = json!({ "model": model, "prompt": prompt, "size": size, "n": 1, "output_format": "png" });
                let v = http::send_json(self.client.post(format!("{}/images/generations", self.base)).header("authorization", self.auth()?).json(&body)).await?;
                let b64 = v.pointer("/data/0/b64_json").and_then(Value::as_str).ok_or_else(|| ProviderError::bad_response("image absente"))?;
                let bytes = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|e| ProviderError::bad_response(e.to_string()))?;
                Ok(ProviderOutput {
                    artifacts: vec![Artifact { kind: ArtifactKind::Image, mime: "image/png".into(), data: ArtifactData::Bytes(bytes.into()), name: Some("image.png".into()) }],
                    usage: Some(studio_domain::money::Usage {
                        images: 1,
                        requests: 1,
                        tokens: v.pointer("/usage/total_tokens").and_then(Value::as_u64).unwrap_or(0),
                        ..Default::default()
                    }),
                    ..Default::default()
                })
            }
            c => Err(ProviderError::new(crate::ErrorKind::NotSupported, format!("{c} non proposé par OpenAI"))),
        }
    }
}

const CAPS: [Capability; 6] =
    [Capability::TextGeneration, Capability::QualityJudge, Capability::Translation, Capability::TextToSpeech, Capability::Transcription, Capability::ImageGeneration];

#[async_trait]
impl Provider for OpenAiProvider {
    fn id(&self) -> &str {
        "openai"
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
        Ok(Submitted::Completed(self.run(req).await?))
    }
    async fn status(&self, _req: &GenRequest, _id: &str) -> Result<RemoteStatus, ProviderError> {
        Err(ProviderError::invalid("appels OpenAI synchrones"))
    }
    async fn fetch_result(&self, req: &GenRequest, _payload: Value) -> Result<ProviderOutput, ProviderError> {
        self.run(req).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_domain::JobKind;
    use studio_domain::money::{PriceUnit, Pricing};
    use uuid::Uuid;
    use wiremock::matchers::{body_partial_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn req(cap: Capability, input: GenInput, model: &str) -> GenRequest {
        GenRequest {
            job_id: Uuid::new_v4(),
            attempt: 1,
            kind: JobKind::ScriptGenerate,
            capability: cap,
            model: ModelSpec {
                id: Uuid::new_v4(),
                provider_id: "openai".into(),
                slug: model.into(),
                version: "".into(),
                remote_id: model.into(),
                pricing: Pricing { unit: PriceUnit::MegaToken, price_micros: 1_000_000, ..Pricing::free() },
                params: Value::Null,
            },
            input,
            upload_targets: vec![],
            idempotency_key: "k".into(),
        }
    }

    #[tokio::test]
    async fn chat_json_and_usage() {
        let s = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .and(body_partial_json(json!({"response_format": {"type": "json_object"}})))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"choices": [{"message": {"content": "{\"hook\":\"Stop !\"}"}}], "usage": {"prompt_tokens": 300, "completion_tokens": 200}})),
            )
            .mount(&s)
            .await;
        let p = OpenAiProvider::new(Some(s.uri()), Some("sk-test".into()));
        let r = req(Capability::TextGeneration, GenInput { prompt: Some("script".into()), json_output: true, ..Default::default() }, "gpt-5-mini");
        let Submitted::Completed(o) = p.submit(&r).await.unwrap() else { panic!() };
        assert_eq!(o.json.as_ref().unwrap()["hook"], "Stop !");
        assert_eq!(p.actual_cost(&r, &o).amount.micros, 500);
    }

    #[tokio::test]
    async fn image_b64() {
        let s = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/images/generations"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [{"b64_json": "iVBORw0KGgo="}]})))
            .mount(&s)
            .await;
        let p = OpenAiProvider::new(Some(s.uri()), Some("sk".into()));
        let Submitted::Completed(o) = p
            .submit(&req(Capability::ImageGeneration, GenInput { prompt: Some("p".into()), width: Some(1080), height: Some(1920), ..Default::default() }, "gpt-image-2"))
            .await
            .unwrap()
        else {
            panic!()
        };
        assert!(matches!(&o.artifacts[0].data, ArtifactData::Bytes(b) if b.starts_with(&[0x89, b'P', b'N', b'G'])));
    }

    #[tokio::test]
    async fn auth_error_is_normalized() {
        let s = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/chat/completions"))
            .respond_with(ResponseTemplate::new(401).set_body_string("Incorrect API key provided: sk-abcdefghijklmnopqrstuvwxyz0123456789"))
            .mount(&s)
            .await;
        let p = OpenAiProvider::new(Some(s.uri()), Some("sk".into()));
        let e = p.submit(&req(Capability::TextGeneration, GenInput { prompt: Some("x".into()), ..Default::default() }, "m")).await.unwrap_err();
        assert_eq!(e.kind, crate::ErrorKind::Auth);
        assert!(!e.message.contains("sk-abcdef"), "secret masqué : {}", e.message);
    }
}
