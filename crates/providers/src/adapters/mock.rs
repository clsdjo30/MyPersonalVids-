//! Fournisseur simulé (ADR-016). Produit de vrais fichiers (FFmpeg, espeak-ng si présent)
//! pour tester toute la chaîne sans dépense, et permet d'injecter des pannes (recette T05).
//!
//! Les sorties sont marquées `simulated` : elles ne prouvent rien sur la qualité réelle d'un
//! fournisseur.
//!
//! Injection de pannes : `input.extra.simulate` =
//! `timeout` | `rate_limit` | `server_error` | `bad_request` | `content_rejected`, éventuellement
//! suffixé par `_once` (échec seulement à la première tentative).

use crate::error::{ErrorKind, ProviderError};
use crate::media::{self, s};
use crate::types::*;
use crate::{Provider, RemoteStatus};
use async_trait::async_trait;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use studio_domain::Capability;
use studio_domain::capability::{Maturity, ProviderKind};

pub struct MockProvider {
    work_dir: PathBuf,
    /// Délai simulé avant que `status` ne renvoie « terminé ».
    pub latency_ms: u64,
}

impl MockProvider {
    pub fn new(work_dir: PathBuf, latency_ms: u64) -> Self {
        Self { work_dir, latency_ms }
    }

    fn simulate_failure(&self, req: &GenRequest) -> Option<ProviderError> {
        let mode = req.input.extra.get("simulate").and_then(Value::as_str)?;
        let (base, once) = match mode.strip_suffix("_once") {
            Some(b) => (b, true),
            None => (mode, false),
        };
        if once && req.attempt > 1 {
            return None;
        }
        Some(match base {
            "timeout" => {
                let mut e = ProviderError::new(ErrorKind::Timeout, "délai simulé dépassé");
                e.possibly_billed = true;
                e
            }
            "rate_limit" => ProviderError::from_status(429, "rate limit simulé", Some(std::time::Duration::from_millis(50))),
            "server_error" => ProviderError::from_status(503, "panne simulée", None),
            "bad_request" => ProviderError::from_status(422, "requête invalide simulée", None),
            "content_rejected" => ProviderError::new(ErrorKind::ContentRejected, "contenu refusé (simulation)"),
            _ => return None,
        })
    }

    fn seed(req: &GenRequest) -> u64 {
        let mut h = Sha256::new();
        h.update(req.model.slug.as_bytes());
        h.update(serde_json::to_vec(&req.input).unwrap_or_default());
        let d = h.finalize();
        u64::from_le_bytes(d[..8].try_into().expect("8 octets"))
    }

    fn job_dir(&self, req: &GenRequest) -> Result<PathBuf, ProviderError> {
        let d = self.work_dir.join(format!("mock-{}-{}", req.job_id, req.attempt));
        std::fs::create_dir_all(&d).map_err(|e| ProviderError::internal(e.to_string()))?;
        Ok(d)
    }

    fn dims(req: &GenRequest) -> (u32, u32) {
        if let (Some(w), Some(h)) = (req.input.width, req.input.height) {
            return (w - w % 2, h - h % 2);
        }
        req.input.aspect.as_deref().and_then(studio_domain::brief::dimensions_for_aspect).unwrap_or((1080, 1920))
    }

    fn label(req: &GenRequest) -> String {
        let p = req.input.prompt.as_deref().or(req.input.text.as_deref()).unwrap_or("");
        media::wrap(&format!("SIMULATION · {}\n{}", req.model.slug, p), 28, 8)
    }

    async fn image(&self, req: &GenRequest, dir: &std::path::Path) -> Result<Artifact, ProviderError> {
        let (w, h) = Self::dims(req);
        let seed = Self::seed(req);
        let hue = (seed % 360) as i64;
        let txt = media::write_text_file(dir, "label.txt", &Self::label(req))?;
        let out = dir.join("image.png");
        let mut filter = format!(
            "hue=h={hue}:s=1.2,drawtext=fontfile='{}':textfile='{}':fontcolor=white:fontsize={}:x=(w-text_w)/2:y=(h-text_h)/2:box=1:boxcolor=black@0.45:boxborderw=24",
            media::filter_path(std::path::Path::new(&media::font_file())),
            media::filter_path(&txt),
            (w / 22).max(16)
        );
        let mut inputs = vec![s("-f"), s("lavfi"), s("-i"), format!("gradients=s={w}x{h}:c0=0x2a1b5e:c1=0xd0567a:x0=0:y0=0:x1={w}:y1={h}:seed={}:d=1", seed % 1000)];
        if let Some(r) = req.input.image.as_ref().or(req.input.references.first())
            && let Some(p) = &r.local_path
        {
            // ImageEdit : on réutilise la référence (cohérence du personnage simulée)
            inputs = vec![s("-i"), p.to_string_lossy().into_owned()];
            filter = format!("scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},{filter}");
        }
        let mut args = inputs;
        args.extend([s("-vf"), filter, s("-frames:v"), s("1"), out.to_string_lossy().into_owned()]);
        media::ffmpeg(args).await?;
        Ok(Artifact { kind: ArtifactKind::Image, mime: "image/png".into(), data: ArtifactData::File(out), name: Some("image.png".into()) })
    }

    async fn speech(&self, req: &GenRequest, dir: &std::path::Path) -> Result<(Artifact, u64), ProviderError> {
        let text =
            req.input.text.as_deref().or(req.input.prompt.as_deref()).filter(|t| !t.trim().is_empty()).ok_or_else(|| ProviderError::invalid("texte à synthétiser manquant"))?;
        let out = dir.join("speech.wav");
        let espeak = std::env::var("ESPEAK_BIN").unwrap_or_else(|_| "espeak-ng".into());
        let speed = (175.0 * req.input.speed.unwrap_or(1.0)).round() as i32;
        let txt = media::write_text_file(dir, "speech.txt", text)?;
        let voice = format!("{}+m3", req.input.language.as_deref().unwrap_or("fr"));
        let ok = media::run(
            &espeak,
            &[s("-v"), voice, s("-s"), s(speed), s("-f"), txt.to_string_lossy().into_owned(), s("-w"), out.to_string_lossy().into_owned()],
            std::time::Duration::from_secs(60),
        )
        .await
        .is_ok();
        if !ok {
            // Repli sans espeak : tonalité modulée de durée proportionnelle au texte.
            let secs = (text.chars().count() as f64 / 15.0).clamp(1.0, 120.0);
            media::ffmpeg(vec![
                s("-f"),
                s("lavfi"),
                s("-i"),
                format!("sine=frequency=220:duration={secs:.2}"),
                s("-af"),
                s("volume=0.3,tremolo=f=5:d=0.7"),
                s("-ar"),
                s("44100"),
                out.to_string_lossy().into_owned(),
            ])
            .await?;
        }
        let dur = media::probe_duration_ms(&out).await?;
        Ok((Artifact { kind: ArtifactKind::Audio, mime: "audio/wav".into(), data: ArtifactData::File(out), name: Some("speech.wav".into()) }, dur))
    }

    async fn video(&self, req: &GenRequest, dir: &std::path::Path, audio: Option<&std::path::Path>) -> Result<(Artifact, u64), ProviderError> {
        let (w, h) = Self::dims(req);
        let dur_s = match audio {
            Some(a) => media::probe_duration_ms(a).await? as f64 / 1000.0,
            None => req.input.duration_s.map(f64::from).unwrap_or(5.0).clamp(1.0, 60.0),
        };
        let fps = 30;
        let frames = (dur_s * fps as f64).ceil() as u64;
        let source_img = match req.input.image.as_ref().and_then(|i| i.local_path.clone()) {
            Some(p) => p,
            None => match self.image(req, dir).await?.data {
                ArtifactData::File(p) => p,
                _ => unreachable!(),
            },
        };
        let out = dir.join("video.mp4");
        // Mouvement lent (zoom) pour simuler l'animation ; respiration légère pour l'avatar.
        let vf = format!(
            "scale={sw}:{sh}:force_original_aspect_ratio=increase,crop={sw}:{sh},zoompan=z='min(zoom+0.0008,1.12)':x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':d={frames}:s={w}x{h}:fps={fps},format=yuv420p",
            sw = w * 2,
            sh = h * 2
        );
        let mut args = vec![s("-loop"), s("1"), s("-i"), source_img.to_string_lossy().into_owned()];
        if let Some(a) = audio {
            args.extend([s("-i"), a.to_string_lossy().into_owned()]);
        } else {
            args.extend([s("-f"), s("lavfi"), s("-i"), "anullsrc=r=44100:cl=stereo".to_string()]);
        }
        args.extend([
            s("-vf"),
            vf,
            s("-t"),
            format!("{dur_s:.3}"),
            s("-c:v"),
            s("libx264"),
            s("-preset"),
            s("veryfast"),
            s("-crf"),
            s("26"),
            s("-c:a"),
            s("aac"),
            s("-b:a"),
            s("128k"),
            s("-shortest"),
            s("-movflags"),
            s("+faststart"),
            out.to_string_lossy().into_owned(),
        ]);
        media::ffmpeg(args).await?;
        let d = media::probe_duration_ms(&out).await?;
        Ok((Artifact { kind: ArtifactKind::Video, mime: "video/mp4".into(), data: ArtifactData::File(out), name: Some("video.mp4".into()) }, d))
    }

    fn text_output(req: &GenRequest, seed: u64) -> ProviderOutput {
        let task = req.input.extra.get("task").and_then(Value::as_str).unwrap_or("");
        let brief = req.input.extra.get("brief").cloned().unwrap_or(Value::Null);
        let product = brief.get("product").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("ce produit");
        let audience = brief.get("audience").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("toi");
        let cta = brief.get("cta").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("Clique sur le lien pour en profiter");
        let benefits: Vec<String> = brief
            .get("benefits")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .filter(|v: &Vec<String>| !v.is_empty())
            .unwrap_or_else(|| vec!["simple à utiliser".into(), "résultats visibles rapidement".into()]);
        let affiliate = brief.get("affiliate").and_then(Value::as_bool).unwrap_or(false);
        let n = (seed % 3) as usize;
        let hooks = [
            format!("Personne ne m'avait parlé de {product} avant…"),
            format!("Si tu es {audience}, arrête de scroller deux secondes."),
            format!("J'ai testé {product} pendant deux semaines, voilà la vérité."),
        ];
        let json = match task {
            "hooks" => json!({ "hooks": hooks.iter().map(|h| json!({"text": h, "angle": "curiosité", "platform_fit": "tiktok"})).collect::<Vec<_>>() }),
            "judge" => {
                let base = 62.0 + (seed % 25) as f64;
                let criteria: serde_json::Map<String, Value> = req
                    .input
                    .extra
                    .get("criteria")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).enumerate().map(|(i, k)| (k.to_owned(), json!(base + (i as f64 * 3.0) % 10.0))).collect())
                    .unwrap_or_default();
                json!({ "criteria": criteria, "flags": [], "comment": "évaluation simulée" })
            }
            "script" | "" => {
                let disclosure = if affiliate { "Lien affilié : je touche une commission si tu achètes. " } else { "" };
                let body = format!(
                    "{disclosure}Franchement, {product} a changé ma routine. Ce que j'aime : {}. Et en plus, {}.",
                    benefits[0],
                    benefits.get(1).cloned().unwrap_or_else(|| "c'est vraiment pratique".into())
                );
                json!({
                    "title": format!("UGC – {product}"),
                    "hook": hooks[n],
                    "body": body,
                    "cta": cta,
                    "scenes": [
                        {"visual": "Face caméra, gros plan, lumière naturelle", "voiceover": hooks[n], "duration_s": 3},
                        {"visual": format!("Démonstration de {product} en main"), "voiceover": body, "duration_s": 12},
                        {"visual": "Face caméra, sourire, produit visible", "voiceover": cta, "duration_s": 4}
                    ],
                    "hashtags": ["#ugc", "#avis", "#test"],
                    "caption": format!("Mon avis honnête sur {product} 👇"),
                    "disclosure": if affiliate { "Lien affilié" } else { "" }
                })
            }
            _ => json!({ "text": format!("Contenu simulé pour : {}", req.input.prompt.as_deref().unwrap_or("")) }),
        };
        let text = serde_json::to_string(&json).unwrap_or_default();
        ProviderOutput {
            text: Some(text.clone()),
            json: Some(json),
            usage: Some(studio_domain::money::Usage { requests: 1, tokens: text.len() as u64 / 3, ..Default::default() }),
            ..Default::default()
        }
    }

    async fn produce(&self, req: &GenRequest) -> Result<ProviderOutput, ProviderError> {
        let dir = self.job_dir(req)?;
        let seed = Self::seed(req);
        let mut out = ProviderOutput::default();
        out.meta.insert("simulated".into(), json!(true));
        out.meta.insert("seed".into(), json!(req.input.seed.unwrap_or(seed as i64 & 0xffff_ffff)));
        match req.capability {
            Capability::TextGeneration | Capability::QualityJudge => {
                let mut o = Self::text_output(req, seed);
                o.meta = out.meta;
                return Ok(o);
            }
            Capability::Translation => {
                let text = req.input.text.clone().ok_or_else(|| ProviderError::invalid("texte à traduire manquant"))?;
                out.text = Some(format!("[{}] {}", req.input.target_language.as_deref().unwrap_or("en"), text));
            }
            Capability::TextToSpeech => {
                let (a, d) = self.speech(req, &dir).await?;
                out.usage = Some(studio_domain::money::Usage {
                    characters: req.input.text.as_deref().map(|t| t.chars().count() as u64).unwrap_or(0),
                    output_seconds: d as f64 / 1000.0,
                    requests: 1,
                    ..Default::default()
                });
                out.artifacts.push(a);
            }
            Capability::VoiceClone => {
                let sample = req.input.audio.as_ref().ok_or_else(|| ProviderError::invalid("échantillon vocal manquant"))?;
                let _ = sample;
                out.json = Some(json!({ "voice_id": format!("mock-voice-{:x}", seed & 0xffffff) }));
            }
            Capability::ImageGeneration | Capability::ImageEdit => {
                out.artifacts.push(self.image(req, &dir).await?);
            }
            Capability::ImageToVideo | Capability::TextToVideo => {
                let (v, d) = self.video(req, &dir, None).await?;
                out.usage = Some(studio_domain::money::Usage { output_seconds: d as f64 / 1000.0, requests: 1, ..Default::default() });
                out.artifacts.push(v);
            }
            Capability::TalkingAvatar | Capability::LipSync => {
                let audio = req.input.audio.as_ref().and_then(|a| a.local_path.clone()).ok_or_else(|| ProviderError::invalid("audio requis pour l'avatar parlant / lip-sync"))?;
                if req.input.image.is_none() && req.input.video.is_none() {
                    return Err(ProviderError::invalid("image ou vidéo source requise"));
                }
                let mut r = req.clone();
                if r.input.image.is_none()
                    && let Some(v) = &req.input.video
                    && let Some(p) = &v.local_path
                {
                    // première image de la vidéo source
                    let frame = dir.join("frame.png");
                    media::ffmpeg(vec![s("-i"), p.to_string_lossy().into_owned(), s("-frames:v"), s("1"), frame.to_string_lossy().into_owned()]).await?;
                    r.input.image = Some(MediaRef { local_path: Some(frame), ..Default::default() });
                }
                let (v, d) = self.video(&r, &dir, Some(&audio)).await?;
                out.usage = Some(studio_domain::money::Usage { output_seconds: d as f64 / 1000.0, requests: 1, ..Default::default() });
                out.artifacts.push(v);
            }
            Capability::Transcription => {
                let dur = match req.input.audio.as_ref().and_then(|a| a.local_path.as_ref()) {
                    Some(p) => media::probe_duration_ms(p).await.unwrap_or(5000),
                    None => 5000,
                };
                let text = req.input.text.clone().unwrap_or_else(|| "Transcription simulée.".into());
                out.segments =
                    studio_domain::timeline::auto_cues(&text, 0, dur, 42).into_iter().map(|c| Segment { start_ms: c.start_ms, end_ms: c.end_ms, text: c.text }).collect();
                out.text = Some(text);
            }
            Capability::Upscale | Capability::BackgroundRemoval => {
                let src = req.input.image.as_ref().or(req.input.video.as_ref()).and_then(|m| m.local_path.clone()).ok_or_else(|| ProviderError::invalid("média source requis"))?;
                let is_video = req.input.video.is_some();
                let (vf, name, mime, kind) = if req.capability == Capability::Upscale {
                    let k = req.input.scale.unwrap_or(2).clamp(2, 4);
                    (
                        format!("scale=iw*{k}:ih*{k}:flags=lanczos"),
                        if is_video { "upscaled.mp4" } else { "upscaled.png" },
                        if is_video { "video/mp4" } else { "image/png" },
                        if is_video { ArtifactKind::Video } else { ArtifactKind::Image },
                    )
                } else {
                    (s("format=rgba,colorkey=0x00FF00:0.3:0.1"), "cutout.png", "image/png", ArtifactKind::Image)
                };
                let dest = dir.join(name);
                let mut args = vec![s("-i"), src.to_string_lossy().into_owned(), s("-vf"), vf];
                if !is_video || kind == ArtifactKind::Image {
                    args.extend([s("-frames:v"), s("1")]);
                } else {
                    args.extend([s("-c:v"), s("libx264"), s("-pix_fmt"), s("yuv420p"), s("-c:a"), s("copy")]);
                }
                args.push(dest.to_string_lossy().into_owned());
                media::ffmpeg(args).await?;
                out.artifacts.push(Artifact { kind, mime: mime.into(), data: ArtifactData::File(dest), name: Some(name.into()) });
            }
            Capability::Music | Capability::SoundEffects => {
                let secs = req.input.duration_s.unwrap_or(if req.capability == Capability::Music { 20.0 } else { 2.0 }).clamp(0.5, 300.0);
                let dest = dir.join("audio.mp3");
                let src = if req.capability == Capability::Music { format!("sine=frequency=261.63:duration={secs}") } else { format!("anoisesrc=d={secs}:c=pink:a=0.3") };
                media::ffmpeg(vec![
                    s("-f"),
                    s("lavfi"),
                    s("-i"),
                    src,
                    s("-af"),
                    format!("afade=t=out:st={}:d=0.5,volume=0.4", (secs - 0.5).max(0.0)),
                    s("-c:a"),
                    s("libmp3lame"),
                    dest.to_string_lossy().into_owned(),
                ])
                .await?;
                out.artifacts.push(Artifact { kind: ArtifactKind::Audio, mime: "audio/mpeg".into(), data: ArtifactData::File(dest), name: Some("audio.mp3".into()) });
            }
        }
        Ok(out)
    }
}

const CAPS: [Capability; 16] = Capability::ALL;

#[async_trait]
impl Provider for MockProvider {
    fn id(&self) -> &str {
        "mock"
    }
    fn kind(&self) -> ProviderKind {
        ProviderKind::Mock
    }
    fn maturity(&self) -> Maturity {
        Maturity::Simulated
    }
    fn capabilities(&self) -> &[Capability] {
        &CAPS
    }

    async fn submit(&self, req: &GenRequest) -> Result<Submitted, ProviderError> {
        if let Some(e) = self.simulate_failure(req) {
            return Err(e);
        }
        let ts = chrono::Utc::now().timestamp_millis();
        Ok(Submitted::Pending { provider_job_id: format!("mock-{}-{}-{}", req.job_id, req.attempt, ts) })
    }

    async fn status(&self, _req: &GenRequest, provider_job_id: &str) -> Result<RemoteStatus, ProviderError> {
        let ts: i64 = provider_job_id.rsplit('-').next().and_then(|t| t.parse().ok()).ok_or_else(|| ProviderError::invalid("identifiant simulé invalide"))?;
        let elapsed = chrono::Utc::now().timestamp_millis() - ts;
        if elapsed < self.latency_ms as i64 {
            let progress = ((elapsed as f64 / self.latency_ms.max(1) as f64) * 100.0).clamp(0.0, 99.0) as u8;
            return Ok(RemoteStatus::Pending { progress: Some(progress), detail: Some("génération simulée".into()) });
        }
        Ok(RemoteStatus::Completed(json!({ "mock": true, "id": provider_job_id })))
    }

    async fn cancel(&self, _req: &GenRequest, _id: &str) -> Result<bool, ProviderError> {
        Ok(true)
    }

    async fn fetch_result(&self, req: &GenRequest, _payload: Value) -> Result<ProviderOutput, ProviderError> {
        self.produce(req).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_domain::JobKind;
    use studio_domain::money::Pricing;
    use uuid::Uuid;

    pub fn req(cap: Capability, input: GenInput) -> GenRequest {
        GenRequest {
            job_id: Uuid::new_v4(),
            attempt: 1,
            kind: JobKind::Tts,
            capability: cap,
            model: ModelSpec {
                id: Uuid::new_v4(),
                provider_id: "mock".into(),
                slug: "mock-any".into(),
                version: "1".into(),
                remote_id: "mock".into(),
                pricing: Pricing::free(),
                params: Value::Null,
            },
            input,
            upload_targets: vec![],
            idempotency_key: "k".into(),
        }
    }

    async fn run(p: &MockProvider, r: &GenRequest) -> ProviderOutput {
        let Submitted::Pending { provider_job_id } = p.submit(r).await.unwrap() else { panic!() };
        let RemoteStatus::Completed(v) = p.status(r, &provider_job_id).await.unwrap() else { panic!() };
        p.fetch_result(r, v).await.unwrap()
    }

    #[tokio::test]
    async fn full_avatar_chain_produces_real_media() {
        let dir = tempfile::tempdir().unwrap();
        let p = MockProvider::new(dir.path().to_path_buf(), 0);
        // TTS
        let tts = run(&p, &req(Capability::TextToSpeech, GenInput { text: Some("Bonjour, ceci est un test de voix.".into()), ..Default::default() })).await;
        let ArtifactData::File(audio) = &tts.artifacts[0].data else { panic!() };
        let ad = media::probe_duration_ms(audio).await.unwrap();
        assert!(ad > 500, "audio {ad} ms");
        // image
        let img = run(&p, &req(Capability::ImageGeneration, GenInput { prompt: Some("portrait".into()), width: Some(360), height: Some(640), ..Default::default() })).await;
        let ArtifactData::File(img_path) = &img.artifacts[0].data else { panic!() };
        // avatar parlant
        let av = run(
            &p,
            &req(
                Capability::TalkingAvatar,
                GenInput {
                    width: Some(360),
                    height: Some(640),
                    image: Some(MediaRef { local_path: Some(img_path.clone()), ..Default::default() }),
                    audio: Some(MediaRef { local_path: Some(audio.clone()), ..Default::default() }),
                    ..Default::default()
                },
            ),
        )
        .await;
        let ArtifactData::File(v) = &av.artifacts[0].data else { panic!() };
        let vd = media::probe_duration_ms(v).await.unwrap();
        assert!((vd as i64 - ad as i64).abs() < 300, "vidéo {vd} ms vs audio {ad} ms");
    }

    #[tokio::test]
    async fn script_json_and_affiliate_disclosure() {
        let dir = tempfile::tempdir().unwrap();
        let p = MockProvider::new(dir.path().to_path_buf(), 0);
        let mut extra = serde_json::Map::new();
        extra.insert("task".into(), json!("script"));
        extra.insert("brief".into(), json!({"product": "Sérum Iris", "affiliate": true}));
        let o = run(&p, &req(Capability::TextGeneration, GenInput { prompt: Some("x".into()), json_output: true, extra, ..Default::default() })).await;
        let j = o.json.unwrap();
        assert!(j["hook"].as_str().unwrap().len() > 5);
        assert!(j["body"].as_str().unwrap().contains("Lien affilié"));
        assert_eq!(j["scenes"].as_array().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn failure_injection() {
        let dir = tempfile::tempdir().unwrap();
        let p = MockProvider::new(dir.path().to_path_buf(), 0);
        let mut extra = serde_json::Map::new();
        extra.insert("simulate".into(), json!("rate_limit_once"));
        let mut r = req(Capability::TextGeneration, GenInput { extra, ..Default::default() });
        let e = p.submit(&r).await.unwrap_err();
        assert_eq!(e.kind, ErrorKind::RateLimited);
        r.attempt = 2;
        assert!(p.submit(&r).await.is_ok());
        r.input.extra.insert("simulate".into(), json!("server_error"));
        assert!(p.submit(&r).await.unwrap_err().should_fallback());
    }

    #[tokio::test]
    async fn pending_until_latency() {
        let dir = tempfile::tempdir().unwrap();
        let p = MockProvider::new(dir.path().to_path_buf(), 60_000);
        let r = req(Capability::TextGeneration, GenInput::default());
        let Submitted::Pending { provider_job_id } = p.submit(&r).await.unwrap() else { panic!() };
        assert!(matches!(p.status(&r, &provider_job_id).await.unwrap(), RemoteStatus::Pending { .. }));
    }
}
