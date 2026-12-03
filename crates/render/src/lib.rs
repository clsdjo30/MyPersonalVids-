//! Moteur de montage FFmpeg (MM-01…MM-04, FMT-01…FMT-03, ADR-008).
//!
//! [`compile`] transforme une [`Timeline`] validée en arguments FFmpeg (aucun shell, textes
//! et sous-titres passés par fichiers) ; [`render`] exécute le rendu avec délai maximal ;
//! [`probe`] vérifie le résultat (recette T04).

pub mod ass;
pub mod probe;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use studio_domain::timeline::*;
use uuid::Uuid;

pub use probe::{ProbeReport, probe};

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("timeline invalide : {0}")]
    Invalid(String),
    #[error("média manquant : {0}")]
    MissingAsset(Uuid),
    #[error("échec FFmpeg : {0}")]
    Ffmpeg(String),
    #[error("délai de rendu dépassé")]
    Timeout,
    #[error("E/S : {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Video,
    Image,
    Audio,
}

/// Média local résolu pour le rendu.
#[derive(Debug, Clone)]
pub struct ResolvedMedia {
    pub path: PathBuf,
    pub kind: MediaKind,
    pub has_audio: bool,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub crf: u8,
    pub preset: String,
    pub threads: Option<u32>,
    pub timeout: Duration,
    pub font_file: String,
    pub font_name: String,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self { crf: 20, preset: "medium".into(), threads: None, timeout: Duration::from_secs(1800), font_file: default_font(), font_name: "DejaVu Sans".into() }
    }
}

pub fn default_font() -> String {
    std::env::var("STUDIO_FONT_FILE").unwrap_or_else(|_| {
        ["/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf", "/usr/share/fonts/ttf-dejavu/DejaVuSans-Bold.ttf"]
            .into_iter()
            .find(|p| Path::new(p).exists())
            .unwrap_or("DejaVuSans-Bold.ttf")
            .to_owned()
    })
}

/// Commande de rendu compilée.
#[derive(Debug, Clone)]
pub struct Compiled {
    pub args: Vec<String>,
    pub duration_ms: u64,
    /// Fichiers auxiliaires écrits dans le répertoire de travail (textes, ASS, SRT).
    pub srt_path: Option<PathBuf>,
}

fn esc_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").replace(':', "\\:").replace('\'', "\\'").replace(',', "\\,").replace('[', "\\[").replace(']', "\\]")
}

fn secs(ms: u64) -> String {
    format!("{:.3}", ms as f64 / 1000.0)
}

fn anchor_xy(anchor: Anchor, margin: f32, w_expr: &str, h_expr: &str) -> (String, String) {
    let mx = format!("W*{margin:.3}");
    let my = format!("H*{margin:.3}");
    let x = match anchor {
        Anchor::TopLeft | Anchor::Left | Anchor::BottomLeft => mx,
        Anchor::Top | Anchor::Center | Anchor::Bottom => format!("(W-{w_expr})/2"),
        Anchor::TopRight | Anchor::Right | Anchor::BottomRight => format!("W-{w_expr}-{mx}"),
    };
    let y = match anchor {
        Anchor::TopLeft | Anchor::Top | Anchor::TopRight => my,
        Anchor::Left | Anchor::Center | Anchor::Right => format!("(H-{h_expr})/2"),
        Anchor::BottomLeft | Anchor::Bottom | Anchor::BottomRight => format!("H-{h_expr}-{my}"),
    };
    (x, y)
}

/// Compile la timeline. `work_dir` reçoit les fichiers auxiliaires.
pub fn compile(tl: &Timeline, media: &HashMap<Uuid, ResolvedMedia>, output: &Path, work_dir: &Path, opts: &RenderOptions) -> Result<Compiled, RenderError> {
    tl.validate().map_err(|e| RenderError::Invalid(e.0))?;
    let (w, h, fps) = (tl.width, tl.height, tl.fps);
    let total = tl.duration_ms();
    let offsets = tl.clip_offsets_ms();
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into(), "-y".into()];
    let mut filters: Vec<String> = Vec::new();
    let mut input_idx = 0usize;
    let mut voice_bus: Vec<String> = Vec::new();
    let mut music_bus: Vec<(String, bool)> = Vec::new();

    // ------------------------------------------------ plans vidéo
    let mut clip_labels = Vec::new();
    for (i, c) in tl.clips.iter().enumerate() {
        let m = media.get(&c.asset_id).ok_or(RenderError::MissingAsset(c.asset_id))?;
        let speed = c.speed.unwrap_or(1.0) as f64;
        let src_dur = (c.duration_ms as f64 * speed).ceil() as u64;
        match m.kind {
            MediaKind::Image => {
                args.extend([
                    "-loop".into(),
                    "1".into(),
                    "-framerate".into(),
                    fps.to_string(),
                    "-t".into(),
                    secs(c.duration_ms + 100),
                    "-i".into(),
                    m.path.to_string_lossy().into_owned(),
                ]);
            }
            MediaKind::Video => {
                args.extend(["-ss".into(), secs(c.trim_start_ms), "-t".into(), secs(src_dur + 100), "-i".into(), m.path.to_string_lossy().into_owned()]);
            }
            MediaKind::Audio => return Err(RenderError::Invalid(format!("plan {} : un fichier audio ne peut pas être un plan vidéo", i + 1))),
        }
        let idx = input_idx;
        input_idx += 1;
        let mut chain = format!("[{idx}:v]");
        let mut steps: Vec<String> = Vec::new();
        if (speed - 1.0).abs() > 1e-3 && m.kind == MediaKind::Video {
            steps.push(format!("setpts=PTS/{speed:.4}"));
        }
        if let Some(cr) = c.crop {
            steps.push(format!("crop=iw*{:.4}:ih*{:.4}:iw*{:.4}:ih*{:.4}", cr.w, cr.h, cr.x, cr.y));
        }
        let motion = c.motion.unwrap_or(if m.kind == MediaKind::Image { Motion::ZoomIn } else { Motion::None });
        let frames = (c.duration_ms as f64 / 1000.0 * fps as f64).ceil() as u64;
        match c.fit {
            Fit::Cover => {
                if m.kind == MediaKind::Image && motion != Motion::None {
                    // zoompan travaille sur une image agrandie pour éviter le tremblement
                    steps.push(format!("scale={}:{}:force_original_aspect_ratio=increase,crop={}:{}", w * 2, h * 2, w * 2, h * 2));
                    let (z, x, y) = match motion {
                        Motion::ZoomIn => ("min(zoom+0.0010,1.15)".to_string(), "iw/2-(iw/zoom/2)".to_string(), "ih/2-(ih/zoom/2)".to_string()),
                        Motion::ZoomOut => ("if(eq(on,0),1.15,max(zoom-0.0010,1.0))".into(), "iw/2-(iw/zoom/2)".into(), "ih/2-(ih/zoom/2)".into()),
                        Motion::PanLeft => ("1.12".into(), format!("(iw-iw/zoom)*(1-on/{frames})"), "ih/2-(ih/zoom/2)".into()),
                        Motion::PanRight => ("1.12".into(), format!("(iw-iw/zoom)*on/{frames}"), "ih/2-(ih/zoom/2)".into()),
                        Motion::None => unreachable!(),
                    };
                    steps.push(format!("zoompan=z='{z}':x='{x}':y='{y}':d=1:s={w}x{h}:fps={fps}"));
                } else {
                    steps.push(format!("scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}"));
                }
                chain.push_str(&steps.join(","));
                if steps.is_empty() {
                    chain.push_str("null");
                }
                chain.push_str(&format!(",fps={fps},format=yuv420p,setsar=1,trim=duration={},setpts=PTS-STARTPTS[v{i}]", secs(c.duration_ms)));
                filters.push(chain);
            }
            Fit::Contain => {
                let pre = if steps.is_empty() { "null".to_string() } else { steps.join(",") };
                filters.push(format!("{chain}{pre},split=2[c{i}a][c{i}b]"));
                filters.push(format!("[c{i}a]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},gblur=sigma=30,eq=brightness=-0.08[c{i}bg]"));
                filters.push(format!("[c{i}b]scale={w}:{h}:force_original_aspect_ratio=decrease[c{i}fg]"));
                filters.push(format!("[c{i}bg][c{i}fg]overlay=(W-w)/2:(H-h)/2,fps={fps},format=yuv420p,setsar=1,trim=duration={},setpts=PTS-STARTPTS[v{i}]", secs(c.duration_ms)));
            }
        }
        clip_labels.push(format!("v{i}"));

        if c.keep_audio && m.has_audio && m.kind == MediaKind::Video {
            let mut a = format!("[{idx}:a]");
            if (speed - 1.0).abs() > 1e-3 {
                a.push_str(&format!("atempo={:.4},", speed.clamp(0.5, 2.0)));
            }
            a.push_str(&format!("atrim=duration={},asetpts=PTS-STARTPTS,volume={:.3},aresample=48000,adelay={}|{}[ca{i}]", secs(c.duration_ms), c.volume, offsets[i], offsets[i]));
            filters.push(a);
            voice_bus.push(format!("ca{i}"));
        }
    }

    // enchaînement : xfade quand une transition est définie, concat sinon
    let mut acc = clip_labels[0].clone();
    for (i, c) in tl.clips.iter().enumerate().skip(1) {
        let out = format!("j{i}");
        match c.transition_in {
            Some(t) => filters.push(format!("[{acc}][v{i}]xfade=transition={}:duration={}:offset={}[{out}]", t.kind.xfade_name(), secs(t.duration_ms as u64), secs(offsets[i]))),
            None => filters.push(format!("[{acc}][v{i}]concat=n=2:v=1:a=0[{out}]")),
        }
        acc = out;
    }
    let mut vlabel = acc;

    // ------------------------------------------------ incrustations
    for (k, o) in tl.overlays.iter().enumerate() {
        let (a, b) = (o.start_ms as f64 / 1000.0, o.end_ms.min(total) as f64 / 1000.0);
        let enable = format!("between(t\\,{a:.3}\\,{b:.3})");
        let fade = 0.35_f64.min((b - a) / 3.0);
        let alpha = match o.animation {
            Animation::Fade | Animation::Pop | Animation::Typewriter => {
                format!("if(lt(t\\,{a:.3}+{fade:.3})\\,(t-{a:.3})/{fade:.3}\\,if(gt(t\\,{b:.3}-{fade:.3})\\,({b:.3}-t)/{fade:.3}\\,1))")
            }
            _ => "1".into(),
        };
        let out = format!("o{k}");
        match &o.content {
            OverlayContent::Text { text, font_size, color, box_color, bold: _ } => {
                let tf = work_dir.join(format!("overlay_{k}.txt"));
                std::fs::write(&tf, text)?;
                let (x, mut y) = anchor_xy(o.anchor, o.margin, "text_w", "text_h");
                if o.animation == Animation::SlideUp {
                    y = format!("({y})+max(0\\,1-(t-{a:.3})/0.4)*H*0.05");
                }
                let mut dt = format!(
                    "drawtext=fontfile='{}':textfile='{}':fontsize={}:fontcolor={}:line_spacing=8:x={}:y={}:alpha='{}':enable='{}'",
                    esc_path(Path::new(&opts.font_file)),
                    esc_path(&tf),
                    font_size,
                    color,
                    x,
                    y,
                    alpha,
                    enable
                );
                if let Some(bc) = box_color {
                    dt.push_str(&format!(":box=1:boxcolor={bc}@0.75:boxborderw=24"));
                } else {
                    dt.push_str(":borderw=3:bordercolor=black@0.8");
                }
                filters.push(format!("[{vlabel}]{dt}[{out}]"));
            }
            OverlayContent::Image { asset_id, width_ratio, opacity } => {
                let m = media.get(asset_id).ok_or(RenderError::MissingAsset(*asset_id))?;
                args.extend(["-loop".into(), "1".into(), "-t".into(), secs(total + 100), "-i".into(), m.path.to_string_lossy().into_owned()]);
                let idx = input_idx;
                input_idx += 1;
                let lw = ((w as f32 * width_ratio.clamp(0.02, 1.0)) as u32).max(2) & !1;
                filters.push(format!("[{idx}:v]scale={lw}:-2,format=rgba,colorchannelmixer=aa={:.3}[img{k}]", opacity.clamp(0.0, 1.0)));
                let (x, y) = anchor_xy(o.anchor, o.margin, "w", "h");
                filters.push(format!("[{vlabel}][img{k}]overlay=x={x}:y={y}:enable='{enable}':shortest=0[{out}]"));
            }
        }
        vlabel = out;
    }

    // ------------------------------------------------ sous-titres
    let mut srt_path = None;
    if let Some(sub) = &tl.subtitles {
        let srt = work_dir.join("subtitles.srt");
        std::fs::write(&srt, to_srt(&sub.cues))?;
        srt_path = Some(srt);
        if sub.burn && !sub.cues.is_empty() {
            let assf = work_dir.join("subtitles.ass");
            std::fs::write(&assf, ass::build(&sub.cues, &sub.style, w, h, &opts.font_name))?;
            let fontsdir = Path::new(&opts.font_file).parent().map(|p| format!(":fontsdir='{}'", esc_path(p))).unwrap_or_default();
            filters.push(format!("[{vlabel}]ass='{}'{fontsdir}[subs]", esc_path(&assf)));
            vlabel = "subs".into();
        }
    }
    filters.push(format!("[{vlabel}]format=yuv420p[vout]"));

    // ------------------------------------------------ audio
    for (k, a) in tl.audio.iter().enumerate() {
        let m = media.get(&a.asset_id).ok_or(RenderError::MissingAsset(a.asset_id))?;
        if a.loop_to_end {
            args.extend(["-stream_loop".into(), "-1".into()]);
        }
        args.extend(["-ss".into(), secs(a.trim_start_ms), "-i".into(), m.path.to_string_lossy().into_owned()]);
        let idx = input_idx;
        input_idx += 1;
        let avail = total.saturating_sub(a.start_ms);
        let dur =
            a.duration_ms.map(|d| d.min(avail)).unwrap_or(if a.loop_to_end { avail } else { m.duration_ms.map(|d| d.saturating_sub(a.trim_start_ms).min(avail)).unwrap_or(avail) });
        let mut f = format!("[{idx}:a]atrim=duration={},asetpts=PTS-STARTPTS,aresample=48000,aformat=channel_layouts=stereo,volume={:.3}", secs(dur), a.volume);
        if a.fade_in_ms > 0 {
            f.push_str(&format!(",afade=t=in:st=0:d={}", secs(a.fade_in_ms as u64)));
        }
        if a.fade_out_ms > 0 && dur > a.fade_out_ms as u64 {
            f.push_str(&format!(",afade=t=out:st={}:d={}", secs(dur - a.fade_out_ms as u64), secs(a.fade_out_ms as u64)));
        }
        f.push_str(&format!(",adelay={}|{}[a{k}]", a.start_ms, a.start_ms));
        filters.push(f);
        match a.role {
            AudioRole::Voice => voice_bus.push(format!("a{k}")),
            AudioRole::Music | AudioRole::Sfx => music_bus.push((format!("a{k}"), a.duck_under_voice)),
        }
    }

    let mix = |labels: &[String], out: &str| -> String {
        if labels.len() == 1 {
            format!("[{}]anull[{out}]", labels[0])
        } else {
            format!("{}amix=inputs={}:duration=longest:normalize=0[{out}]", labels.iter().map(|l| format!("[{l}]")).collect::<String>(), labels.len())
        }
    };
    let mut final_parts: Vec<String> = Vec::new();
    let any_duck = music_bus.iter().any(|m| m.1) && !voice_bus.is_empty();
    if !voice_bus.is_empty() {
        filters.push(mix(&voice_bus, "voice"));
        if any_duck {
            filters.push("[voice]asplit=2[voice_main][voice_sc]".into());
            final_parts.push("voice_main".into());
        } else {
            final_parts.push("voice".into());
        }
    }
    if !music_bus.is_empty() {
        let ducked: Vec<String> = music_bus.iter().filter(|m| m.1).map(|m| m.0.clone()).collect();
        let free: Vec<String> = music_bus.iter().filter(|m| !m.1).map(|m| m.0.clone()).collect();
        if any_duck && !ducked.is_empty() {
            filters.push(mix(&ducked, "duckin"));
            filters.push("[duckin][voice_sc]sidechaincompress=threshold=0.03:ratio=8:attack=20:release=350[ducked]".into());
            final_parts.push("ducked".into());
        } else {
            final_parts.extend(ducked);
        }
        final_parts.extend(free);
    }
    let alabel = if final_parts.is_empty() {
        filters.push(format!("anullsrc=r=48000:cl=stereo,atrim=duration={}[aout0]", secs(total)));
        "aout0".to_string()
    } else {
        filters.push(mix(&final_parts, "amixed"));
        "amixed".to_string()
    };
    let mut last = format!("[{alabel}]apad,atrim=duration={},aformat=sample_rates=48000:channel_layouts=stereo", secs(total));
    if tl.loudnorm && !final_parts.is_empty() {
        last.push_str(",loudnorm=I=-14:TP=-1.5:LRA=11,aresample=48000");
    }
    last.push_str("[aout]");
    filters.push(last);

    let graph = filters.join(";\n");
    let graph_file = work_dir.join("filter_graph.txt");
    std::fs::write(&graph_file, &graph)?;
    args.extend(["-filter_complex_script".into(), graph_file.to_string_lossy().into_owned()]);
    args.extend(["-map".into(), "[vout]".into(), "-map".into(), "[aout]".into()]);
    args.extend([
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        opts.preset.clone(),
        "-crf".into(),
        opts.crf.to_string(),
        "-profile:v".into(),
        "high".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-r".into(),
        fps.to_string(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "192k".into(),
        "-ar".into(),
        "48000".into(),
        "-t".into(),
        secs(total),
        "-movflags".into(),
        "+faststart".into(),
    ]);
    if let Some(t) = opts.threads {
        args.extend(["-threads".into(), t.to_string()]);
    }
    args.push(output.to_string_lossy().into_owned());
    Ok(Compiled { args, duration_ms: total, srt_path })
}

/// Exécute FFmpeg avec délai maximal ; le processus est tué si la tâche est annulée.
pub async fn run_ffmpeg(args: &[String], timeout: Duration) -> Result<(), RenderError> {
    let bin = std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".into());
    let mut cmd = tokio::process::Command::new(bin);
    cmd.args(args).kill_on_drop(true).stdin(std::process::Stdio::null());
    let out = tokio::time::timeout(timeout, cmd.output()).await.map_err(|_| RenderError::Timeout)??;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail: Vec<&str> = err.lines().rev().take(12).collect();
        return Err(RenderError::Ffmpeg(tail.into_iter().rev().collect::<Vec<_>>().join("\n")));
    }
    Ok(())
}

pub async fn render(tl: &Timeline, media: &HashMap<Uuid, ResolvedMedia>, output: &Path, work_dir: &Path, opts: &RenderOptions) -> Result<Compiled, RenderError> {
    let compiled = compile(tl, media, output, work_dir, opts)?;
    run_ffmpeg(&compiled.args, opts.timeout).await?;
    Ok(compiled)
}

/// Vignette JPEG (aperçu dans la bibliothèque).
pub async fn thumbnail(input: &Path, output: &Path, at_ms: u64) -> Result<(), RenderError> {
    let args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-y".into(),
        "-ss".into(),
        secs(at_ms),
        "-i".into(),
        input.to_string_lossy().into_owned(),
        "-frames:v".into(),
        "1".into(),
        "-vf".into(),
        "scale=360:-2".into(),
        output.to_string_lossy().into_owned(),
    ];
    run_ffmpeg(&args, Duration::from_secs(60)).await
}

/// Extraction de la piste audio (doublage, transcription).
pub async fn extract_audio(input: &Path, output: &Path) -> Result<(), RenderError> {
    let args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-y".into(),
        "-i".into(),
        input.to_string_lossy().into_owned(),
        "-vn".into(),
        "-ac".into(),
        "1".into(),
        "-ar".into(),
        "16000".into(),
        "-c:a".into(),
        "libmp3lame".into(),
        "-b:a".into(),
        "64k".into(),
        output.to_string_lossy().into_owned(),
    ];
    run_ffmpeg(&args, Duration::from_secs(300)).await
}

/// Remplace la piste audio d'une vidéo (doublage).
pub async fn replace_audio(video: &Path, audio: &Path, output: &Path) -> Result<(), RenderError> {
    let args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-y".into(),
        "-i".into(),
        video.to_string_lossy().into_owned(),
        "-i".into(),
        audio.to_string_lossy().into_owned(),
        "-map".into(),
        "0:v:0".into(),
        "-map".into(),
        "1:a:0".into(),
        "-c:v".into(),
        "copy".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "192k".into(),
        "-shortest".into(),
        "-movflags".into(),
        "+faststart".into(),
        output.to_string_lossy().into_owned(),
    ];
    run_ffmpeg(&args, Duration::from_secs(600)).await
}

#[cfg(test)]
mod tests;
