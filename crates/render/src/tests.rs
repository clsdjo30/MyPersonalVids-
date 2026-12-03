use super::*;
use std::process::Command;

fn ff(args: &[&str]) {
    let st = Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).status().expect("ffmpeg présent");
    assert!(st.success(), "génération de média de test : {args:?}");
}

struct Fixtures {
    _dir: tempfile::TempDir,
    root: PathBuf,
    media: HashMap<Uuid, ResolvedMedia>,
    video: Uuid,
    image: Uuid,
    logo: Uuid,
    voice: Uuid,
    music: Uuid,
}

fn fixtures() -> Fixtures {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let p = |n: &str| root.join(n).to_string_lossy().into_owned();
    ff(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=s=640x360:r=25:d=4",
        "-f",
        "lavfi",
        "-i",
        "sine=f=440:d=4",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-shortest",
        &p("clip.mp4"),
    ]);
    ff(&["-f", "lavfi", "-i", "testsrc=s=800x800:d=1", "-frames:v", "1", &p("photo.png")]);
    ff(&["-f", "lavfi", "-i", "color=c=red:s=200x100:d=1", "-frames:v", "1", &p("logo.png")]);
    ff(&["-f", "lavfi", "-i", "sine=f=300:d=5", &p("voice.wav")]);
    ff(&["-f", "lavfi", "-i", "sine=f=150:d=3", "-c:a", "libmp3lame", &p("music.mp3")]);
    let mut media = HashMap::new();
    let mut add = |name: &str, kind, has_audio, dur| {
        let id = Uuid::new_v4();
        media.insert(id, ResolvedMedia { path: root.join(name), kind, has_audio, duration_ms: dur });
        id
    };
    let video = add("clip.mp4", MediaKind::Video, true, Some(4000));
    let image = add("photo.png", MediaKind::Image, false, None);
    let logo = add("logo.png", MediaKind::Image, false, None);
    let voice = add("voice.wav", MediaKind::Audio, true, Some(5000));
    let music = add("music.mp3", MediaKind::Audio, true, Some(3000));
    Fixtures { _dir: dir, root, media, video, image, logo, voice, music }
}

fn clip(asset: Uuid, ms: u64) -> Clip {
    Clip { asset_id: asset, trim_start_ms: 0, duration_ms: ms, fit: Fit::Cover, crop: None, transition_in: None, keep_audio: false, volume: 1.0, motion: None, speed: None }
}

#[tokio::test]
async fn full_timeline_renders_and_probes() {
    let f = fixtures();
    let mut c2 = clip(f.image, 2500);
    c2.transition_in = Some(Transition { kind: TransitionKind::Fade, duration_ms: 500 });
    c2.motion = Some(Motion::ZoomIn);
    let mut c3 = clip(f.video, 2000);
    c3.fit = Fit::Contain;
    c3.trim_start_ms = 1000;
    c3.keep_audio = true;
    c3.volume = 0.5;
    let mut c1 = clip(f.video, 2000);
    c1.keep_audio = true;
    c1.crop = Some(Crop { x: 0.25, y: 0.0, w: 0.5, h: 1.0 });
    let tl = Timeline {
        width: 360,
        height: 640,
        fps: 30,
        background: "black".into(),
        clips: vec![c1, c2, c3],
        audio: vec![
            AudioTrack {
                asset_id: f.voice,
                role: AudioRole::Voice,
                start_ms: 200,
                trim_start_ms: 0,
                duration_ms: None,
                volume: 1.0,
                fade_in_ms: 0,
                fade_out_ms: 0,
                duck_under_voice: false,
                loop_to_end: false,
            },
            AudioTrack {
                asset_id: f.music,
                role: AudioRole::Music,
                start_ms: 0,
                trim_start_ms: 0,
                duration_ms: None,
                volume: 0.6,
                fade_in_ms: 300,
                fade_out_ms: 500,
                duck_under_voice: true,
                loop_to_end: true,
            },
        ],
        overlays: vec![
            Overlay {
                content: OverlayContent::Text { text: "Accroche : 50 % !\nL'offre'".into(), font_size: 32, color: "white".into(), box_color: Some("#000000".into()), bold: true },
                start_ms: 0,
                end_ms: 2000,
                anchor: Anchor::Top,
                margin: 0.08,
                animation: Animation::SlideUp,
            },
            Overlay {
                content: OverlayContent::Image { asset_id: f.logo, width_ratio: 0.2, opacity: 0.9 },
                start_ms: 0,
                end_ms: 6000,
                anchor: Anchor::TopRight,
                margin: 0.04,
                animation: Animation::None,
            },
            Overlay {
                content: OverlayContent::Text { text: "Clique sur le lien".into(), font_size: 28, color: "yellow".into(), box_color: None, bold: true },
                start_ms: 4500,
                end_ms: 6000,
                anchor: Anchor::Bottom,
                margin: 0.1,
                animation: Animation::Fade,
            },
        ],
        subtitles: Some(Subtitles {
            cues: auto_cues("Bonjour, voici un test de sous-titres incrustés avec accents : été, à, ça.", 0, 6000, 30),
            burn: true,
            style: SubtitleStyle { font_size: 26, ..Default::default() },
        }),
        loudnorm: true,
    };
    assert_eq!(tl.duration_ms(), 6000);
    let out = f.root.join("out.mp4");
    let work = f.root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let opts = RenderOptions { preset: "ultrafast".into(), crf: 30, ..Default::default() };
    let compiled =
        render(&tl, &f.media, &out, &work, &opts).await.unwrap_or_else(|e| panic!("{e}\n{}", std::fs::read_to_string(work.join("filter_graph.txt")).unwrap_or_default()));
    assert!(compiled.srt_path.as_ref().unwrap().exists());
    let r = probe(&out).await.unwrap();
    let issues = probe::check_export(&r, 360, 640, 6000, 120);
    assert!(issues.is_empty(), "{issues:?} {r:?}");
    assert_eq!(r.sample_rate, Some(48000));

    // vignette
    let thumb = f.root.join("t.jpg");
    thumbnail(&out, &thumb, 1000).await.unwrap();
    assert!(thumb.exists());
}

#[tokio::test]
async fn multiformat_export_square_and_landscape() {
    let f = fixtures();
    for (w, h) in [(480u32, 480u32), (640, 360)] {
        let tl = Timeline {
            width: w,
            height: h,
            fps: 25,
            background: "black".into(),
            clips: vec![clip(f.video, 1500), clip(f.image, 1000)],
            audio: vec![],
            overlays: vec![],
            subtitles: None,
            loudnorm: false,
        };
        let out = f.root.join(format!("o{w}.mp4"));
        let work = f.root.join(format!("w{w}"));
        std::fs::create_dir_all(&work).unwrap();
        render(&tl, &f.media, &out, &work, &RenderOptions { preset: "ultrafast".into(), ..Default::default() }).await.unwrap();
        let r = probe(&out).await.unwrap();
        assert!(probe::check_export(&r, w, h, 2500, 120).is_empty(), "{r:?}");
        assert_eq!(r.fps, Some(25.0));
    }
}

#[test]
fn compile_rejects_missing_asset_and_audio_as_clip() {
    let f = fixtures();
    let dir = tempfile::tempdir().unwrap();
    let tl = Timeline {
        width: 360,
        height: 640,
        fps: 30,
        background: "black".into(),
        clips: vec![clip(Uuid::new_v4(), 1000)],
        audio: vec![],
        overlays: vec![],
        subtitles: None,
        loudnorm: false,
    };
    assert!(matches!(compile(&tl, &f.media, &dir.path().join("o.mp4"), dir.path(), &RenderOptions::default()), Err(RenderError::MissingAsset(_))));
    let tl = Timeline { clips: vec![clip(f.voice, 1000)], ..tl };
    assert!(matches!(compile(&tl, &f.media, &dir.path().join("o.mp4"), dir.path(), &RenderOptions::default()), Err(RenderError::Invalid(_))));
}

#[tokio::test]
async fn audio_replacement_for_dubbing() {
    let f = fixtures();
    let out = f.root.join("dub.mp4");
    replace_audio(&f.root.join("clip.mp4"), &f.root.join("voice.wav"), &out).await.unwrap();
    let r = probe(&out).await.unwrap();
    assert_eq!(r.audio_codec.as_deref(), Some("aac"));
    let a = f.root.join("a.mp3");
    extract_audio(&out, &a).await.unwrap();
    assert!(probe(&a).await.unwrap().duration_ms > 1000);
}
