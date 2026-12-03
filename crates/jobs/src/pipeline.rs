//! Chaîne de production publicitaire P0 (PARC-01, F01, F10, F16) :
//! brief → script → voix → avatar parlant → plans complémentaires → montage → export.
//!
//! Le job parent orchestre des sous-jobs ; son état (étape courante, identifiants) est
//! persisté dans `output` : un redémarrage reprend à l'étape en cours.

use crate::content;
use crate::repo::{self, JobRow};
use crate::service::{self, Constraints, NewJob};
use crate::{Ctx, Result, ServiceError, assets};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use studio_domain::brief::{AdTemplate, Brief, Platform, dimensions_for_aspect};
use studio_domain::selection::SelectionMode;
use studio_domain::timeline::*;
use studio_domain::{JobKind, JobStatus};
use uuid::Uuid;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StepEngine {
    #[serde(default)]
    pub mode: Option<SelectionMode>,
    #[serde(default)]
    pub model_id: Option<Uuid>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AdPipelineInput {
    pub brief: Brief,
    #[serde(default)]
    pub script_id: Option<Uuid>,
    #[serde(default)]
    pub lineage_id: Option<Uuid>,
    #[serde(default)]
    pub variant_hint: Option<String>,
    #[serde(default)]
    pub actor_id: Option<Uuid>,
    #[serde(default)]
    pub voice_ref: Option<Uuid>,
    #[serde(default)]
    pub avatar_image_asset_id: Option<Uuid>,
    #[serde(default)]
    pub product_image_asset_id: Option<Uuid>,
    #[serde(default)]
    pub broll: bool,
    #[serde(default)]
    pub broll_prompt: Option<String>,
    #[serde(default)]
    pub aspect: Option<String>,
    #[serde(default)]
    pub music_asset_id: Option<Uuid>,
    #[serde(default)]
    pub logo_asset_id: Option<Uuid>,
    #[serde(default = "yes")]
    pub subtitles: bool,
    #[serde(default)]
    pub ai_label: bool,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub text: StepEngine,
    #[serde(default)]
    pub tts: StepEngine,
    #[serde(default)]
    pub avatar: StepEngine,
    #[serde(default)]
    pub video: StepEngine,
    #[serde(default)]
    pub voice_speed: Option<f32>,
    #[serde(default)]
    pub voice_emotion: Option<String>,
    #[serde(default)]
    pub commercial_use: bool,
    #[serde(default)]
    pub variant_id: Option<Uuid>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PipelineState {
    pub step: String,
    #[serde(default)]
    pub children: serde_json::Map<String, Value>,
    #[serde(default)]
    pub script_id: Option<Uuid>,
    #[serde(default)]
    pub spoken_text: Option<String>,
    #[serde(default)]
    pub hook: Option<String>,
    #[serde(default)]
    pub cta: Option<String>,
    #[serde(default)]
    pub audio_asset_id: Option<Uuid>,
    #[serde(default)]
    pub audio_ms: Option<u64>,
    #[serde(default)]
    pub avatar_asset_id: Option<Uuid>,
    #[serde(default)]
    pub broll_asset_id: Option<Uuid>,
    #[serde(default)]
    pub render_id: Option<Uuid>,
    #[serde(default)]
    pub export_asset_id: Option<Uuid>,
    #[serde(default)]
    pub simulated_steps: Vec<String>,
}

const STEPS: [&str; 6] = ["script", "tts", "avatar", "broll", "render", "done"];

fn child_job(owner: Uuid, project: Option<Uuid>, parent: Uuid, kind: JobKind, input: Value, engine: &StepEngine, commercial: bool, is_test: bool) -> NewJob {
    let mut nj = NewJob::new(owner, kind, input);
    nj.project = project;
    nj.parent = Some(parent);
    nj.mode = engine.mode.unwrap_or(if engine.model_id.is_some() { SelectionMode::Manual } else { SelectionMode::Balanced });
    nj.model_id = engine.model_id;
    nj.confirmed = true;
    nj.constraints = Constraints { commercial_use: commercial, is_test, allow_fallback: true, ..Default::default() };
    nj.idempotency_key = Some(format!("pipeline-{parent}-{}", kind.as_str()));
    nj
}

/// Estimation de toute la chaîne avant validation (FI-01, PARC-01 étape 5).
pub async fn estimate(ctx: &Ctx, owner: Uuid, project: Option<Uuid>, input: &AdPipelineInput) -> Result<(i64, Vec<Value>)> {
    let secs = input.brief.duration_s.unwrap_or(30) as f32;
    let chars = (secs * 15.0) as usize;
    let fake_text = "x".repeat(chars);
    let mut details = Vec::new();
    let mut total = 0;
    let mut steps: Vec<(JobKind, Value, &StepEngine)> = Vec::new();
    if input.script_id.is_none() {
        steps.push((JobKind::ScriptGenerate, json!({"brief": input.brief}), &input.text));
    }
    steps.push((JobKind::Tts, json!({"text": fake_text, "voice_ref": input.voice_ref}), &input.tts));
    steps.push((JobKind::TalkingAvatar, json!({"duration_s": secs}), &input.avatar));
    if input.broll {
        steps.push((JobKind::ImageToVideo, json!({"duration_s": 5.0, "prompt": "b-roll"}), &input.video));
    }
    for (kind, inp, eng) in steps {
        let nj = child_job(owner, project, Uuid::nil(), kind, inp, eng, input.commercial_use, false);
        match service::preview(ctx, &nj).await {
            Ok((sel, est)) => {
                total += est;
                details.push(json!({"step": kind.as_str(), "estimate": est, "model": sel.as_ref().and_then(|s| s.ranked.first()).map(|r| r.label.clone())}));
            }
            Err(e) => details.push(json!({"step": kind.as_str(), "error": e.to_string()})),
        }
    }
    Ok((total, details))
}

pub async fn run(ctx: &Ctx, job: JobRow) -> Result<()> {
    match advance(ctx, &job).await {
        Ok(()) => Ok(()),
        Err(e) => {
            let j = repo::get(&ctx.db, job.id).await?;
            repo::finish(&ctx.db, &j, JobStatus::Failed, None, Some(json!({"message": e.to_string()}))).await?;
            Ok(())
        }
    }
}

async fn child_status(ctx: &Ctx, state: &PipelineState, step: &str) -> Result<Option<JobRow>> {
    match state.children.get(step).and_then(Value::as_str).and_then(|s| s.parse::<Uuid>().ok()) {
        Some(id) => Ok(Some(repo::get(&ctx.db, id).await?)),
        None => Ok(None),
    }
}

async fn advance(ctx: &Ctx, job: &JobRow) -> Result<()> {
    let input: AdPipelineInput = serde_json::from_value(job.input.get("pipeline").cloned().unwrap_or_else(|| job.input.clone()))?;
    let is_test = job.constraints.get("is_test").and_then(Value::as_bool).unwrap_or(false);
    let mut st: PipelineState = job.output.clone().and_then(|o| serde_json::from_value(o).ok()).unwrap_or_default();
    if st.step.is_empty() {
        if input.avatar_image_asset_id.is_none() && input.actor_id.is_none() {
            return Err(ServiceError::Invalid("choisissez un acteur récurrent ou une photo d'avatar avant de lancer la production".into()));
        }
        st.step = if input.script_id.is_some() { "tts".into() } else { "script".into() };
        if let Some(sid) = input.script_id {
            let s = content::get_script(&ctx.db, job.owner_id, sid).await?;
            st.script_id = Some(sid);
            st.spoken_text = Some(s.spoken_text());
            st.hook = Some(s.hook);
            st.cta = Some(s.cta);
        }
    }
    let new = |kind, input_v: Value, eng: &StepEngine| child_job(job.owner_id, job.project_id, job.id, kind, input_v, eng, input.commercial_use, is_test);
    loop {
        if job.cancel_requested {
            repo::finish(&ctx.db, job, JobStatus::Canceled, Some(serde_json::to_value(&st)?), None).await?;
            return Ok(());
        }
        let step = st.step.clone();
        if step == "done" {
            break;
        }
        let progress = (STEPS.iter().position(|s| *s == step).unwrap_or(0) as i16) * 18 + 5;
        repo::set_progress(&ctx.db, job.id, job.owner_id, JobStatus::Running, progress, Some(&format!("étape : {step}"))).await?;
        let child = child_status(ctx, &st, &step).await?;
        let Some(child) = child else {
            // créer le sous-job de l'étape
            let nj = match step.as_str() {
                "script" => {
                    let mut nj = new(JobKind::ScriptGenerate, json!({"brief": input.brief, "lineage_id": input.lineage_id, "variant_hint": input.variant_hint}), &input.text);
                    nj.max_attempts = 3;
                    nj
                }
                "tts" => {
                    let text = st.spoken_text.clone().ok_or_else(|| ServiceError::Invalid("texte du script manquant".into()))?;
                    new(
                        JobKind::Tts,
                        json!({"text": text, "voice_ref": input.voice_ref, "speed": input.voice_speed, "emotion": input.voice_emotion, "retention": "intermediate", "language": input.brief.language}),
                        &input.tts,
                    )
                }
                "avatar" => {
                    let dims = dims(&input);
                    new(
                        JobKind::TalkingAvatar,
                        json!({"audio_asset_id": st.audio_asset_id, "image_asset_id": input.avatar_image_asset_id, "actor_id": input.actor_id, "width": dims.0, "height": dims.1, "aspect": aspect(&input), "prompt": "personne qui parle face caméra, naturelle, style UGC", "retention": "intermediate"}),
                        &input.avatar,
                    )
                }
                "broll" => {
                    if !input.broll {
                        st.step = "render".into();
                        continue;
                    }
                    let dims = dims(&input);
                    let prompt = input.broll_prompt.clone().unwrap_or_else(|| format!("plan produit en mouvement lent, mise en valeur de {}", input.brief.product));
                    new(
                        JobKind::ImageToVideo,
                        json!({"image_asset_id": input.product_image_asset_id.or(input.avatar_image_asset_id), "prompt": prompt, "duration_s": 5.0, "width": dims.0, "height": dims.1, "aspect": aspect(&input), "retention": "intermediate"}),
                        &input.video,
                    )
                }
                "render" => {
                    let tl = build_timeline(ctx, job.owner_id, &input, &st).await?;
                    let mut nj =
                        NewJob::new(job.owner_id, JobKind::Render, json!({"timeline": tl, "name": input.name.clone().unwrap_or_else(|| format!("Pub {}", input.brief.product))}));
                    nj.project = job.project_id;
                    nj.parent = Some(job.id);
                    nj.estimate_override = Some(0);
                    nj.confirmed = true;
                    nj.idempotency_key = Some(format!("pipeline-{}-render", job.id));
                    nj
                }
                _ => return Err(ServiceError::Internal(format!("étape inconnue {step}"))),
            };
            let created = service::create(ctx, nj).await?;
            st.children.insert(step.clone(), json!(created.job.id));
            repo::requeue_waiting(&ctx.db, job, 1500, Some(serde_json::to_value(&st)?)).await?;
            return Ok(());
        };
        match child.status() {
            JobStatus::Succeeded => {
                let out = child.output.clone().unwrap_or(Value::Null);
                if out.get("simulated").and_then(Value::as_bool).unwrap_or(false) {
                    st.simulated_steps.push(step.clone());
                }
                let primary = out.get("primary_asset_id").and_then(Value::as_str).and_then(|s| s.parse::<Uuid>().ok());
                match step.as_str() {
                    "script" => {
                        let sid: Uuid =
                            out.get("script_id").and_then(Value::as_str).and_then(|s| s.parse().ok()).ok_or_else(|| ServiceError::Internal("script_id manquant".into()))?;
                        let s = content::get_script(&ctx.db, job.owner_id, sid).await?;
                        st.script_id = Some(sid);
                        st.spoken_text = Some(s.spoken_text());
                        st.hook = Some(s.hook);
                        st.cta = Some(s.cta);
                        st.step = "tts".into();
                    }
                    "tts" => {
                        let a = assets::get_owned(&ctx.db, primary.ok_or_else(|| ServiceError::Internal("audio manquant".into()))?, job.owner_id).await?;
                        st.audio_asset_id = Some(a.id);
                        st.audio_ms = a.duration_ms.map(|d| d as u64);
                        st.step = "avatar".into();
                    }
                    "avatar" => {
                        st.avatar_asset_id = primary;
                        st.step = "broll".into();
                    }
                    "broll" => {
                        st.broll_asset_id = primary;
                        st.step = "render".into();
                    }
                    "render" => {
                        st.render_id = out.get("render_id").and_then(Value::as_str).and_then(|s| s.parse().ok());
                        st.export_asset_id = primary;
                        st.step = "done".into();
                        if let (Some(v), Some(r)) = (input.variant_id, st.render_id) {
                            sqlx::query("UPDATE ad_variants SET render_id = $2, script_id = COALESCE(script_id, $3), status = 'ready' WHERE id = $1 AND owner_id = $4")
                                .bind(v)
                                .bind(r)
                                .bind(st.script_id)
                                .bind(job.owner_id)
                                .execute(&ctx.db)
                                .await?;
                        }
                    }
                    _ => {}
                }
            }
            JobStatus::Failed | JobStatus::Canceled => {
                if step == "broll" {
                    // plan complémentaire facultatif : on continue sans
                    st.children.insert("broll_error".into(), child.error.clone().unwrap_or(Value::Null));
                    st.step = "render".into();
                    continue;
                }
                let msg = child.error.as_ref().and_then(|e| e.get("message")).and_then(Value::as_str).unwrap_or("échec").to_owned();
                repo::finish(
                    &ctx.db,
                    job,
                    JobStatus::Failed,
                    Some(serde_json::to_value(&st)?),
                    Some(json!({"message": format!("étape « {step} » : {msg}"), "child_job_id": child.id})),
                )
                .await?;
                return Ok(());
            }
            JobStatus::AwaitingConfirmation => {
                return Err(ServiceError::Conflict("un sous-job attend une confirmation de dépense".into()));
            }
            _ => {
                repo::requeue_waiting(&ctx.db, job, 2000, Some(serde_json::to_value(&st)?)).await?;
                return Ok(());
            }
        }
    }
    let mut out = serde_json::to_value(&st)?;
    out["primary_asset_id"] = json!(st.export_asset_id);
    out["asset_ids"] = json!(st.export_asset_id.into_iter().collect::<Vec<_>>());
    out["simulated"] = json!(!st.simulated_steps.is_empty());
    repo::finish(&ctx.db, job, JobStatus::Succeeded, Some(out), None).await?;
    Ok(())
}

fn aspect(input: &AdPipelineInput) -> String {
    input.aspect.clone().unwrap_or_else(|| {
        let platform = input
            .brief
            .platform
            .as_deref()
            .and_then(Platform::parse)
            .or_else(|| input.brief.template.as_deref().and_then(AdTemplate::parse).map(|t| t.platform()))
            .unwrap_or(Platform::Tiktok);
        platform.preset().aspect.to_string()
    })
}

fn dims(input: &AdPipelineInput) -> (u32, u32) {
    dimensions_for_aspect(&aspect(input)).unwrap_or((1080, 1920))
}

/// Montage automatique du gabarit publicitaire (MM-01…MM-04, F04, F05, F10, F11).
pub async fn build_timeline(ctx: &Ctx, owner: Uuid, input: &AdPipelineInput, st: &PipelineState) -> Result<Timeline> {
    let (w, h) = dims(input);
    let avatar = st.avatar_asset_id.ok_or_else(|| ServiceError::Invalid("vidéo d'avatar manquante".into()))?;
    let avatar_row = assets::get_owned(&ctx.db, avatar, owner).await?;
    let voice = st.audio_asset_id.ok_or_else(|| ServiceError::Invalid("voix manquante".into()))?;
    let audio_ms = st.audio_ms.unwrap_or(15_000).max(1000);
    let avatar_ms = avatar_row.duration_ms.map(|d| d as u64).unwrap_or(audio_ms);
    let total = audio_ms.min(avatar_ms.max(audio_ms));
    let base_clip = |trim: u64, dur: u64| Clip {
        asset_id: avatar,
        trim_start_ms: trim,
        duration_ms: dur,
        fit: Fit::Cover,
        crop: None,
        transition_in: None,
        keep_audio: false,
        volume: 1.0,
        motion: Some(Motion::None),
        speed: None,
    };
    let mut clips = Vec::new();
    match st.broll_asset_id {
        Some(b) if total > 9_000 => {
            let broll = assets::get_owned(&ctx.db, b, owner).await?;
            let bdur = broll.duration_ms.map(|d| d as u64).unwrap_or(4000).clamp(1500, 5000).min(total / 3);
            let t1 = (total * 2 / 5).max(2500);
            let fade = 300;
            clips.push(base_clip(0, t1));
            let mut bc = Clip {
                asset_id: b,
                trim_start_ms: 0,
                duration_ms: bdur + fade,
                fit: Fit::Cover,
                crop: None,
                transition_in: Some(Transition { kind: TransitionKind::Dissolve, duration_ms: fade as u32 }),
                keep_audio: false,
                volume: 1.0,
                motion: None,
                speed: None,
            };
            if broll.kind == "image" {
                bc.motion = Some(Motion::ZoomIn);
            }
            clips.push(bc);
            let rest_start = t1 + bdur;
            let mut c3 = base_clip(rest_start.min(avatar_ms.saturating_sub(1000)), total.saturating_sub(rest_start) + fade);
            c3.transition_in = Some(Transition { kind: TransitionKind::Dissolve, duration_ms: fade as u32 });
            clips.push(c3);
        }
        _ => clips.push(base_clip(0, total)),
    }
    let mut overlays = Vec::new();
    if let Some(hook) = st.hook.as_deref().filter(|s| !s.trim().is_empty()) {
        overlays.push(Overlay {
            content: OverlayContent::Text { text: wrap(hook, 22), font_size: (w / 15).max(24), color: "white".into(), box_color: Some("#111111".into()), bold: true },
            start_ms: 0,
            end_ms: 2800.min(total),
            anchor: Anchor::Top,
            margin: 0.12,
            animation: Animation::SlideUp,
        });
    }
    if let Some(cta) = st.cta.as_deref().filter(|s| !s.trim().is_empty()) {
        let start = total.saturating_sub(3500);
        overlays.push(Overlay {
            content: OverlayContent::Text { text: wrap(cta, 24), font_size: (w / 17).max(22), color: "white".into(), box_color: Some("#E4405F".into()), bold: true },
            start_ms: start,
            end_ms: total,
            anchor: Anchor::Center,
            margin: 0.1,
            animation: Animation::Pop,
        });
    }
    let affiliate = input.brief.affiliate || input.brief.template.as_deref() == Some("affiliate");
    if affiliate || input.ai_label {
        let label = match (affiliate, input.ai_label) {
            (true, true) => "Lien affilié · Contenu généré par IA",
            (true, false) => "Lien affilié",
            _ => "Contenu généré par IA",
        };
        overlays.push(Overlay {
            content: OverlayContent::Text { text: label.into(), font_size: (w / 40).max(14), color: "white".into(), box_color: Some("#000000".into()), bold: false },
            start_ms: 0,
            end_ms: total,
            anchor: Anchor::TopLeft,
            margin: 0.03,
            animation: Animation::None,
        });
    }
    if let Some(logo) = input.logo_asset_id {
        assets::get_owned(&ctx.db, logo, owner).await?;
        overlays.push(Overlay {
            content: OverlayContent::Image { asset_id: logo, width_ratio: 0.18, opacity: 0.95 },
            start_ms: 0,
            end_ms: total,
            anchor: Anchor::TopRight,
            margin: 0.03,
            animation: Animation::None,
        });
    }
    let mut audio = vec![AudioTrack {
        asset_id: voice,
        role: AudioRole::Voice,
        start_ms: 0,
        trim_start_ms: 0,
        duration_ms: Some(total),
        volume: 1.0,
        fade_in_ms: 0,
        fade_out_ms: 0,
        duck_under_voice: false,
        loop_to_end: false,
    }];
    if let Some(m) = input.music_asset_id {
        assets::get_owned(&ctx.db, m, owner).await?;
        audio.push(AudioTrack {
            asset_id: m,
            role: AudioRole::Music,
            start_ms: 0,
            trim_start_ms: 0,
            duration_ms: None,
            volume: 0.35,
            fade_in_ms: 500,
            fade_out_ms: 1200,
            duck_under_voice: true,
            loop_to_end: true,
        });
    }
    let subtitles = if input.subtitles {
        let text = st.spoken_text.clone().unwrap_or_default();
        Some(Subtitles { cues: auto_cues(&text, 0, total, 32), burn: true, style: SubtitleStyle { font_size: (w / 19).max(18), bottom_margin: 0.2, ..Default::default() } })
    } else {
        None
    };
    let tl = Timeline { width: w, height: h, fps: 30, background: "black".into(), clips, audio, overlays, subtitles, loudnorm: true };
    tl.validate().map_err(|e| ServiceError::Invalid(e.0))?;
    Ok(tl)
}

fn wrap(s: &str, width: usize) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for w in s.split_whitespace() {
        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > width {
            lines.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines.join("\n")
}
