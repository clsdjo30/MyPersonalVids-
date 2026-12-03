//! ElevenLabs : TTS multilingue (français), clonage vocal instantané (consentement vérifié
//! en amont), bruitages et musique. API synchrone renvoyant directement l'audio.

use crate::error::ProviderError;
use crate::types::*;
use crate::{Provider, RemoteStatus, http};
use async_trait::async_trait;
use bytes::Bytes;
use serde_json::{Value, json};
use studio_domain::Capability;
use studio_domain::capability::{Maturity, ProviderKind};

pub struct ElevenLabsProvider {
    base: String,
    key: Option<String>,
    client: reqwest::Client,
}

impl ElevenLabsProvider {
    pub fn new(base: Option<String>, key: Option<String>) -> Self {
        Self { base: base.unwrap_or_else(|| "https://api.elevenlabs.io".into()).trim_end_matches('/').to_owned(), key, client: http::client(std::time::Duration::from_secs(300)) }
    }
    fn key(&self) -> Result<&str, ProviderError> {
        self.key.as_deref().ok_or_else(|| ProviderError::not_configured("ELEVENLABS_API_KEY absent"))
    }

    async fn audio(&self, url: String, body: Value) -> Result<Bytes, ProviderError> {
        let resp = http::send(self.client.post(url).header("xi-api-key", self.key()?).json(&body)).await?;
        Ok(resp.bytes().await?)
    }

    async fn run(&self, req: &GenRequest) -> Result<ProviderOutput, ProviderError> {
        let i = &req.input;
        let mut out = ProviderOutput::default();
        match req.capability {
            Capability::TextToSpeech => {
                let text = i.text.as_deref().filter(|t| !t.trim().is_empty()).ok_or_else(|| ProviderError::invalid("texte manquant"))?;
                let voice = i.voice_id.as_deref().ok_or_else(|| ProviderError::invalid("voice_id requis"))?;
                if !voice.chars().all(|c| c.is_ascii_alphanumeric()) {
                    return Err(ProviderError::invalid("voice_id invalide"));
                }
                let mut settings = json!({ "stability": i.stability.unwrap_or(0.5), "similarity_boost": 0.75, "use_speaker_boost": true });
                if let Some(sp) = i.speed {
                    settings["speed"] = json!(sp.clamp(0.7, 1.2));
                }
                if let Some(style) = i.extra.get("style") {
                    settings["style"] = style.clone();
                }
                let mut body = json!({ "text": text, "model_id": req.model.remote_id, "voice_settings": settings });
                if let Some(l) = &i.language {
                    body["language_code"] = json!(l);
                }
                if let Some(seed) = i.seed {
                    body["seed"] = json!(seed);
                }
                let bytes = self.audio(format!("{}/v1/text-to-speech/{voice}?output_format=mp3_44100_128", self.base), body).await?;
                out.usage = Some(studio_domain::money::Usage { characters: text.chars().count() as u64, requests: 1, ..Default::default() });
                out.artifacts.push(Artifact { kind: ArtifactKind::Audio, mime: "audio/mpeg".into(), data: ArtifactData::Bytes(bytes), name: Some("speech.mp3".into()) });
            }
            Capability::SoundEffects => {
                let prompt = i.prompt.as_deref().ok_or_else(|| ProviderError::invalid("description du bruitage requise"))?;
                let body = json!({ "text": prompt, "duration_seconds": i.duration_s.map(|d| d.clamp(0.5, 30.0)), "model_id": req.model.remote_id });
                let bytes = self.audio(format!("{}/v1/sound-generation", self.base), body).await?;
                out.artifacts.push(Artifact { kind: ArtifactKind::Audio, mime: "audio/mpeg".into(), data: ArtifactData::Bytes(bytes), name: Some("sfx.mp3".into()) });
            }
            Capability::Music => {
                let prompt = i.prompt.as_deref().ok_or_else(|| ProviderError::invalid("description musicale requise"))?;
                let ms = (i.duration_s.unwrap_or(30.0).clamp(3.0, 600.0) * 1000.0) as u64;
                let body = json!({ "prompt": prompt, "music_length_ms": ms, "model_id": req.model.remote_id, "force_instrumental": true });
                let bytes = self.audio(format!("{}/v1/music", self.base), body).await?;
                out.artifacts.push(Artifact { kind: ArtifactKind::Audio, mime: "audio/mpeg".into(), data: ArtifactData::Bytes(bytes), name: Some("music.mp3".into()) });
            }
            Capability::VoiceClone => {
                let sample = i.audio.as_ref().and_then(|a| a.local_path.clone()).ok_or_else(|| ProviderError::invalid("échantillon vocal requis"))?;
                let name = i.extra.get("voice_name").and_then(Value::as_str).unwrap_or("Voix studio").to_owned();
                let data = tokio::fs::read(&sample).await.map_err(|e| ProviderError::internal(e.to_string()))?;
                let part = reqwest::multipart::Part::bytes(data)
                    .file_name("sample.mp3")
                    .mime_str(i.audio.as_ref().and_then(|a| a.mime.clone()).as_deref().unwrap_or("audio/mpeg"))
                    .map_err(|e| ProviderError::internal(e.to_string()))?;
                let form = reqwest::multipart::Form::new().text("name", name).text("remove_background_noise", "true").part("files", part);
                let v = http::send_json(self.client.post(format!("{}/v1/voices/add", self.base)).header("xi-api-key", self.key()?).multipart(form)).await?;
                let voice_id = v["voice_id"].as_str().ok_or_else(|| ProviderError::bad_response("voice_id absent"))?;
                out.json = Some(json!({ "voice_id": voice_id, "requires_verification": v["requires_verification"] }));
            }
            c => return Err(ProviderError::new(crate::ErrorKind::NotSupported, format!("{c} non proposé par ElevenLabs"))),
        }
        Ok(out)
    }
}

const CAPS: [Capability; 4] = [Capability::TextToSpeech, Capability::VoiceClone, Capability::SoundEffects, Capability::Music];

#[async_trait]
impl Provider for ElevenLabsProvider {
    fn id(&self) -> &str {
        "elevenlabs"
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
        Err(ProviderError::invalid("ElevenLabs est synchrone"))
    }
    async fn fetch_result(&self, req: &GenRequest, _payload: Value) -> Result<ProviderOutput, ProviderError> {
        self.run(req).await
    }
}

impl ElevenLabsProvider {
    /// Liste des voix disponibles (bibliothèque de voix, aucun coût).
    pub async fn list_voices(&self) -> Result<Value, ProviderError> {
        http::send_json(self.client.get(format!("{}/v1/voices", self.base)).header("xi-api-key", self.key()?)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_domain::JobKind;
    use studio_domain::money::{PriceUnit, Pricing};
    use uuid::Uuid;
    use wiremock::matchers::{body_partial_json, header, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn tts_returns_audio_and_char_usage() {
        let s = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/text-to-speech/abc123"))
            .and(query_param("output_format", "mp3_44100_128"))
            .and(header("xi-api-key", "xk"))
            .and(body_partial_json(json!({"model_id": "eleven_multilingual_v2", "voice_settings": {"speed": 0.75}})))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![0xFFu8, 0xFB, 1, 2]))
            .mount(&s)
            .await;
        let p = ElevenLabsProvider::new(Some(s.uri()), Some("xk".into()));
        let r = GenRequest {
            job_id: Uuid::new_v4(),
            attempt: 1,
            kind: JobKind::Tts,
            capability: Capability::TextToSpeech,
            model: ModelSpec {
                id: Uuid::new_v4(),
                provider_id: "elevenlabs".into(),
                slug: "multilingual-v2".into(),
                version: "".into(),
                remote_id: "eleven_multilingual_v2".into(),
                pricing: Pricing { unit: PriceUnit::KiloCharacter, price_micros: 300_000, ..Pricing::free() },
                params: Value::Null,
            },
            input: GenInput { text: Some("Bonjour".repeat(100)), voice_id: Some("abc123".into()), speed: Some(0.75), ..Default::default() },
            upload_targets: vec![],
            idempotency_key: "k".into(),
        };
        let Submitted::Completed(o) = p.submit(&r).await.unwrap() else { panic!() };
        assert!(matches!(&o.artifacts[0].data, ArtifactData::Bytes(b) if b.len() == 4));
        assert_eq!(p.actual_cost(&r, &o).amount.micros, 210_000);
        let mut bad = r.clone();
        bad.input.voice_id = Some("../x".into());
        assert!(p.submit(&bad).await.is_err());
    }
}
