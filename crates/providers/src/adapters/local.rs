//! Moteurs locaux (MIS §8A, ADR-015) : aucun coût, aucune dépendance GPU.
//!
//! - `local` : synthèse vocale espeak-ng (français, qualité robotique mais réelle) et
//!   agrandissement classique FFmpeg (lanczos) ;
//! - `ollama` : LLM local facultatif (`OLLAMA_URL`), pour scripts, accroches, traductions et
//!   pré-évaluation.

use crate::error::ProviderError;
use crate::media::{self, s};
use crate::types::*;
use crate::{Provider, RemoteStatus, http};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::path::PathBuf;
use studio_domain::Capability;
use studio_domain::capability::{Maturity, ProviderKind};

pub struct LocalProvider {
    work_dir: PathBuf,
}

impl LocalProvider {
    pub fn new(work_dir: PathBuf) -> Self {
        Self { work_dir }
    }

    async fn run_local(&self, req: &GenRequest) -> Result<ProviderOutput, ProviderError> {
        let dir = self.work_dir.join(format!("local-{}-{}", req.job_id, req.attempt));
        std::fs::create_dir_all(&dir).map_err(|e| ProviderError::internal(e.to_string()))?;
        let mut out = ProviderOutput::default();
        match req.capability {
            Capability::TextToSpeech => {
                let text = req.input.text.as_deref().filter(|t| !t.trim().is_empty()).ok_or_else(|| ProviderError::invalid("texte manquant"))?;
                let txt = media::write_text_file(&dir, "tts.txt", text)?;
                let wav = dir.join("speech.wav");
                let voice = req.input.voice_id.clone().unwrap_or_else(|| format!("{}+m3", req.input.language.as_deref().unwrap_or("fr")));
                if !voice.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '_')) {
                    return Err(ProviderError::invalid("identifiant de voix espeak invalide"));
                }
                let speed = (165.0 * req.input.speed.unwrap_or(1.0).clamp(0.5, 2.0)).round() as i32;
                let bin = std::env::var("ESPEAK_BIN").unwrap_or_else(|_| "espeak-ng".into());
                media::run(
                    &bin,
                    &[s("-v"), voice, s("-s"), s(speed), s("-f"), txt.to_string_lossy().into_owned(), s("-w"), wav.to_string_lossy().into_owned()],
                    std::time::Duration::from_secs(120),
                )
                .await?;
                let d = media::probe_duration_ms(&wav).await?;
                out.usage = Some(studio_domain::money::Usage { characters: text.chars().count() as u64, output_seconds: d as f64 / 1000.0, requests: 1, ..Default::default() });
                out.artifacts.push(Artifact { kind: ArtifactKind::Audio, mime: "audio/wav".into(), data: ArtifactData::File(wav), name: Some("speech.wav".into()) });
            }
            Capability::Upscale => {
                let (src, is_video) = match (&req.input.image, &req.input.video) {
                    (Some(i), _) => (i.local_path.clone(), false),
                    (None, Some(v)) => (v.local_path.clone(), true),
                    _ => (None, false),
                };
                let src = src.ok_or_else(|| ProviderError::invalid("média source requis"))?;
                let k = req.input.scale.unwrap_or(2).clamp(2, 4);
                let dest = dir.join(if is_video { "upscaled.mp4" } else { "upscaled.png" });
                let mut args = vec![s("-i"), src.to_string_lossy().into_owned(), s("-vf"), format!("scale=iw*{k}:ih*{k}:flags=lanczos,unsharp=5:5:0.6")];
                if is_video {
                    args.extend([s("-c:v"), s("libx264"), s("-crf"), s("18"), s("-pix_fmt"), s("yuv420p"), s("-c:a"), s("copy")]);
                } else {
                    args.extend([s("-frames:v"), s("1")]);
                }
                args.push(dest.to_string_lossy().into_owned());
                media::ffmpeg(args).await?;
                out.artifacts.push(Artifact {
                    kind: if is_video { ArtifactKind::Video } else { ArtifactKind::Image },
                    mime: if is_video { "video/mp4".into() } else { "image/png".into() },
                    data: ArtifactData::File(dest),
                    name: None,
                });
            }
            c => return Err(ProviderError::new(crate::ErrorKind::NotSupported, format!("capacité {c} non disponible en local"))),
        }
        Ok(out)
    }
}

const LOCAL_CAPS: [Capability; 2] = [Capability::TextToSpeech, Capability::Upscale];

#[async_trait]
impl Provider for LocalProvider {
    fn id(&self) -> &str {
        "local"
    }
    fn kind(&self) -> ProviderKind {
        ProviderKind::Local
    }
    fn maturity(&self) -> Maturity {
        Maturity::Integrated
    }
    fn capabilities(&self) -> &[Capability] {
        &LOCAL_CAPS
    }
    async fn submit(&self, req: &GenRequest) -> Result<Submitted, ProviderError> {
        Ok(Submitted::Completed(self.run_local(req).await?))
    }
    async fn status(&self, _req: &GenRequest, _id: &str) -> Result<RemoteStatus, ProviderError> {
        Err(ProviderError::invalid("traitement local synchrone"))
    }
    async fn fetch_result(&self, req: &GenRequest, _payload: Value) -> Result<ProviderOutput, ProviderError> {
        self.run_local(req).await
    }
}

// ---------------------------------------------------------------- Ollama

pub struct OllamaProvider {
    base: Option<String>,
    client: reqwest::Client,
}

impl OllamaProvider {
    pub fn new(base: Option<String>) -> Self {
        Self { base: base.map(|b| b.trim_end_matches('/').to_owned()), client: http::client(std::time::Duration::from_secs(600)) }
    }
}

const OLLAMA_CAPS: [Capability; 3] = [Capability::TextGeneration, Capability::Translation, Capability::QualityJudge];

/// Construit le message utilisateur commun aux LLM (scripts, traduction, évaluation).
pub fn llm_messages(req: &GenRequest) -> Result<Vec<Value>, ProviderError> {
    let mut msgs = Vec::new();
    if let Some(sys) = &req.input.system {
        msgs.push(json!({"role": "system", "content": sys}));
    }
    let user = match req.capability {
        Capability::Translation => {
            let text = req.input.text.as_deref().ok_or_else(|| ProviderError::invalid("texte à traduire manquant"))?;
            let target = req.input.target_language.as_deref().unwrap_or("en");
            format!("Traduis fidèlement le texte suivant en langue « {target} ». Conserve le ton publicitaire et la longueur. Réponds uniquement avec la traduction.\n\n{text}")
        }
        _ => req.input.prompt.clone().ok_or_else(|| ProviderError::invalid("consigne manquante"))?,
    };
    msgs.push(json!({"role": "user", "content": user}));
    Ok(msgs)
}

/// Interprète une réponse texte de LLM : extrait l'objet JSON si demandé.
pub fn parse_llm_text(text: String, want_json: bool) -> Result<ProviderOutput, ProviderError> {
    let mut out = ProviderOutput { text: Some(text.clone()), ..Default::default() };
    if want_json {
        let start = text.find('{');
        let end = text.rfind('}');
        let slice = match (start, end) {
            (Some(a), Some(b)) if b > a => &text[a..=b],
            _ => return Err(ProviderError::bad_response("réponse JSON attendue")),
        };
        out.json = Some(serde_json::from_str(slice).map_err(|e| ProviderError::bad_response(format!("JSON invalide : {e}")))?);
    }
    Ok(out)
}

#[async_trait]
impl Provider for OllamaProvider {
    fn id(&self) -> &str {
        "ollama"
    }
    fn kind(&self) -> ProviderKind {
        ProviderKind::Local
    }
    fn maturity(&self) -> Maturity {
        Maturity::Integrated
    }
    fn capabilities(&self) -> &[Capability] {
        &OLLAMA_CAPS
    }
    fn is_configured(&self) -> bool {
        self.base.is_some()
    }

    async fn submit(&self, req: &GenRequest) -> Result<Submitted, ProviderError> {
        let base = self.base.as_deref().ok_or_else(|| ProviderError::not_configured("OLLAMA_URL absent"))?;
        let mut body = json!({
            "model": req.model.remote_id,
            "messages": llm_messages(req)?,
            "stream": false,
            "options": { "temperature": req.input.temperature.unwrap_or(0.8) }
        });
        if req.input.json_output {
            body["format"] = json!("json");
        }
        if let Some(seed) = req.input.seed {
            body["options"]["seed"] = json!(seed);
        }
        let v = http::send_json(self.client.post(format!("{base}/api/chat")).json(&body)).await?;
        Ok(Submitted::Completed(self.fetch_result(req, v).await?))
    }

    async fn status(&self, _req: &GenRequest, _id: &str) -> Result<RemoteStatus, ProviderError> {
        Err(ProviderError::invalid("Ollama est synchrone"))
    }

    async fn fetch_result(&self, req: &GenRequest, v: Value) -> Result<ProviderOutput, ProviderError> {
        let text = v.pointer("/message/content").and_then(Value::as_str).ok_or_else(|| ProviderError::bad_response("réponse Ollama sans contenu"))?.to_owned();
        let mut out = parse_llm_text(text, req.input.json_output)?;
        let tokens = v["eval_count"].as_u64().unwrap_or(0) + v["prompt_eval_count"].as_u64().unwrap_or(0);
        out.usage = Some(studio_domain::money::Usage { tokens, requests: 1, ..Default::default() });
        Ok(out)
    }

    async fn health(&self) -> Result<(), ProviderError> {
        let base = self.base.as_deref().ok_or_else(|| ProviderError::not_configured("OLLAMA_URL absent"))?;
        http::send(self.client.get(format!("{base}/api/tags"))).await.map(|_| ())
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

    fn req(cap: Capability, input: GenInput) -> GenRequest {
        GenRequest {
            job_id: Uuid::new_v4(),
            attempt: 1,
            kind: JobKind::ScriptGenerate,
            capability: cap,
            model: ModelSpec {
                id: Uuid::new_v4(),
                provider_id: "ollama".into(),
                slug: "llama".into(),
                version: "".into(),
                remote_id: "llama3.2:3b".into(),
                pricing: Pricing::free(),
                params: Value::Null,
            },
            input,
            upload_targets: vec![],
            idempotency_key: "k".into(),
        }
    }

    #[tokio::test]
    async fn ollama_chat_json() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/chat"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"message": {"role": "assistant", "content": "Voici : {\"hook\": \"Salut\"}"}, "eval_count": 10, "prompt_eval_count": 5})),
            )
            .mount(&server)
            .await;
        let p = OllamaProvider::new(Some(server.uri()));
        let r = req(Capability::TextGeneration, GenInput { prompt: Some("écris".into()), json_output: true, ..Default::default() });
        let Submitted::Completed(o) = p.submit(&r).await.unwrap() else { panic!() };
        assert_eq!(o.json.unwrap()["hook"], "Salut");
        assert_eq!(o.usage.unwrap().tokens, 15);
    }

    #[tokio::test]
    async fn ollama_not_configured() {
        let p = OllamaProvider::new(None);
        assert!(!p.is_configured());
        let e = p.submit(&req(Capability::TextGeneration, GenInput { prompt: Some("x".into()), ..Default::default() })).await.unwrap_err();
        assert_eq!(e.kind, crate::ErrorKind::NotConfigured);
    }

    #[tokio::test]
    async fn espeak_tts_is_real() {
        if which("espeak-ng").is_none() {
            eprintln!("espeak-ng absent : test ignoré");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let p = LocalProvider::new(dir.path().to_path_buf());
        let r = req(Capability::TextToSpeech, GenInput { text: Some("Bonjour et bienvenue dans le studio.".into()), ..Default::default() });
        let Submitted::Completed(o) = p.submit(&r).await.unwrap() else { panic!() };
        assert!(o.usage.unwrap().output_seconds > 1.0);
        let bad = req(Capability::TextToSpeech, GenInput { text: Some("x".into()), voice_id: Some("fr; rm -rf".into()), ..Default::default() });
        assert!(p.submit(&bad).await.is_err());
    }

    fn which(bin: &str) -> Option<PathBuf> {
        std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|d| d.join(bin)).find(|p| p.exists()))
    }
}
