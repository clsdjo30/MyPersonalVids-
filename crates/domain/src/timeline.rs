//! Timeline de montage (MM-01…MM-04) et sous-titres (MM-03, FMT-02).
//!
//! Format déclaratif sérialisable en JSON, rendu par le worker FFmpeg. Une piste vidéo
//! principale (plans séquentiels avec transitions), des pistes audio, des incrustations
//! (texte, logo, image) animées et des sous-titres éditables.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MAX_DURATION_MS: u64 = 10 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub width: u32,
    pub height: u32,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default = "default_bg")]
    pub background: String,
    pub clips: Vec<Clip>,
    #[serde(default)]
    pub audio: Vec<AudioTrack>,
    #[serde(default)]
    pub overlays: Vec<Overlay>,
    #[serde(default)]
    pub subtitles: Option<Subtitles>,
    /// Normalisation du volume final (EBU R128, -14 LUFS pour les réseaux sociaux).
    #[serde(default = "default_true")]
    pub loudnorm: bool,
}

fn default_fps() -> u32 {
    30
}
fn default_bg() -> String {
    "black".into()
}
fn default_true() -> bool {
    true
}
fn default_volume() -> f32 {
    1.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// Remplit le cadre en recadrant (par défaut pour la vidéo verticale).
    #[default]
    Cover,
    /// Affiche tout le plan avec bandes (fond flouté).
    Contain,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Crop {
    /// Fractions 0..1 du cadre source.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    Fade,
    Dissolve,
    WipeLeft,
    WipeRight,
    SlideUp,
    SlideLeft,
    CircleOpen,
    ZoomIn,
}

impl TransitionKind {
    /// Nom du filtre `xfade` FFmpeg correspondant.
    pub fn xfade_name(self) -> &'static str {
        match self {
            Self::Fade => "fade",
            Self::Dissolve => "dissolve",
            Self::WipeLeft => "wipeleft",
            Self::WipeRight => "wiperight",
            Self::SlideUp => "slideup",
            Self::SlideLeft => "slideleft",
            Self::CircleOpen => "circleopen",
            Self::ZoomIn => "zoomin",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub kind: TransitionKind,
    pub duration_ms: u32,
}

/// Mouvement de caméra virtuel (motion design sur images fixes et plans).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    None,
    ZoomIn,
    ZoomOut,
    PanLeft,
    PanRight,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub asset_id: Uuid,
    /// Début dans le média source.
    #[serde(default)]
    pub trim_start_ms: u64,
    /// Durée du plan dans la timeline.
    pub duration_ms: u64,
    #[serde(default)]
    pub fit: Fit,
    #[serde(default)]
    pub crop: Option<Crop>,
    /// Transition depuis le plan précédent.
    #[serde(default)]
    pub transition_in: Option<Transition>,
    /// Conserver l'audio du plan (ex. avatar parlant).
    #[serde(default)]
    pub keep_audio: bool,
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default)]
    pub motion: Option<Motion>,
    #[serde(default)]
    pub speed: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioRole {
    Voice,
    Music,
    Sfx,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioTrack {
    pub asset_id: Uuid,
    pub role: AudioRole,
    #[serde(default)]
    pub start_ms: u64,
    #[serde(default)]
    pub trim_start_ms: u64,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default)]
    pub fade_in_ms: u32,
    #[serde(default)]
    pub fade_out_ms: u32,
    /// Atténuer cette piste sous la voix (sidechain).
    #[serde(default)]
    pub duck_under_voice: bool,
    #[serde(default)]
    pub loop_to_end: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    #[default]
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Animation {
    #[default]
    None,
    Fade,
    SlideUp,
    Pop,
    Typewriter,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OverlayContent {
    Text {
        text: String,
        #[serde(default = "default_font_size")]
        font_size: u32,
        #[serde(default = "default_color")]
        color: String,
        #[serde(default)]
        box_color: Option<String>,
        #[serde(default)]
        bold: bool,
    },
    Image {
        asset_id: Uuid,
        /// Largeur en fraction de la largeur de la vidéo.
        #[serde(default = "default_img_width")]
        width_ratio: f32,
        #[serde(default = "default_volume")]
        opacity: f32,
    },
}

fn default_font_size() -> u32 {
    64
}
fn default_color() -> String {
    "white".into()
}
fn default_img_width() -> f32 {
    0.25
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Overlay {
    pub content: OverlayContent,
    pub start_ms: u64,
    pub end_ms: u64,
    #[serde(default)]
    pub anchor: Anchor,
    /// Marge depuis le bord, en fraction de la hauteur.
    #[serde(default = "default_margin")]
    pub margin: f32,
    #[serde(default)]
    pub animation: Animation,
}

fn default_margin() -> f32 {
    0.06
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubtitleStyle {
    #[serde(default = "default_sub_size")]
    pub font_size: u32,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default = "default_outline")]
    pub outline_color: String,
    #[serde(default)]
    pub uppercase: bool,
    /// Position verticale depuis le bas, en fraction de la hauteur.
    #[serde(default = "default_sub_margin")]
    pub bottom_margin: f32,
}

fn default_sub_size() -> u32 {
    58
}
fn default_outline() -> String {
    "black".into()
}
fn default_sub_margin() -> f32 {
    0.22
}

impl Default for SubtitleStyle {
    fn default() -> Self {
        Self { font_size: default_sub_size(), color: default_color(), outline_color: default_outline(), uppercase: false, bottom_margin: default_sub_margin() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Subtitles {
    pub cues: Vec<Cue>,
    /// Incruster dans l'image ; un fichier SRT est toujours produit en plus.
    #[serde(default = "default_true")]
    pub burn: bool,
    #[serde(default)]
    pub style: SubtitleStyle,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{0}")]
pub struct TimelineError(pub String);

impl Timeline {
    /// Durée totale : somme des plans moins les chevauchements des transitions.
    pub fn duration_ms(&self) -> u64 {
        let mut total: u64 = 0;
        for (i, c) in self.clips.iter().enumerate() {
            total += c.duration_ms;
            if i > 0
                && let Some(t) = c.transition_in
            {
                total = total.saturating_sub(t.duration_ms as u64);
            }
        }
        total
    }

    /// Instants de début de chaque plan dans la timeline.
    pub fn clip_offsets_ms(&self) -> Vec<u64> {
        let mut offsets = Vec::with_capacity(self.clips.len());
        let mut cursor: u64 = 0;
        for (i, c) in self.clips.iter().enumerate() {
            if i > 0
                && let Some(t) = c.transition_in
            {
                cursor = cursor.saturating_sub(t.duration_ms as u64);
            }
            offsets.push(cursor);
            cursor += c.duration_ms;
        }
        offsets
    }

    pub fn referenced_assets(&self) -> Vec<Uuid> {
        let mut ids: Vec<Uuid> = self.clips.iter().map(|c| c.asset_id).collect();
        ids.extend(self.audio.iter().map(|a| a.asset_id));
        ids.extend(self.overlays.iter().filter_map(|o| match &o.content {
            OverlayContent::Image { asset_id, .. } => Some(*asset_id),
            _ => None,
        }));
        ids.sort();
        ids.dedup();
        ids
    }

    pub fn validate(&self) -> Result<(), TimelineError> {
        let err = |m: String| Err(TimelineError(m));
        if !(144..=4096).contains(&self.width) || !(144..=4096).contains(&self.height) {
            return err("résolution hors limites (144–4096 px)".into());
        }
        if !self.width.is_multiple_of(2) || !self.height.is_multiple_of(2) {
            return err("largeur et hauteur doivent être paires (H.264)".into());
        }
        if ![24, 25, 30, 50, 60].contains(&self.fps) {
            return err("fréquence d'images autorisée : 24, 25, 30, 50 ou 60".into());
        }
        if self.clips.is_empty() {
            return err("la timeline doit contenir au moins un plan".into());
        }
        for (i, c) in self.clips.iter().enumerate() {
            if c.duration_ms < 200 {
                return err(format!("plan {} : durée minimale 200 ms", i + 1));
            }
            if let Some(t) = c.transition_in {
                if i == 0 {
                    return err("le premier plan ne peut pas avoir de transition d'entrée".into());
                }
                let prev = self.clips[i - 1].duration_ms;
                if t.duration_ms as u64 >= c.duration_ms.min(prev) {
                    return err(format!("plan {} : transition plus longue que les plans adjacents", i + 1));
                }
            }
            if let Some(cr) = c.crop
                && (cr.w <= 0.0 || cr.h <= 0.0 || cr.x < 0.0 || cr.y < 0.0 || cr.x + cr.w > 1.0001 || cr.y + cr.h > 1.0001)
            {
                return err(format!("plan {} : recadrage invalide", i + 1));
            }
            if let Some(s) = c.speed
                && !(0.25..=4.0).contains(&s)
            {
                return err(format!("plan {} : vitesse entre 0,25 et 4", i + 1));
            }
            if !(0.0..=4.0).contains(&c.volume) {
                return err(format!("plan {} : volume entre 0 et 4", i + 1));
            }
        }
        let total = self.duration_ms();
        if total > MAX_DURATION_MS {
            return err("durée maximale 10 minutes ; assembler plusieurs exports".into());
        }
        for (i, a) in self.audio.iter().enumerate() {
            if !(0.0..=4.0).contains(&a.volume) {
                return err(format!("piste audio {} : volume entre 0 et 4", i + 1));
            }
            if a.start_ms >= total {
                return err(format!("piste audio {} : commence après la fin", i + 1));
            }
        }
        for (i, o) in self.overlays.iter().enumerate() {
            if o.end_ms <= o.start_ms || o.start_ms >= total {
                return err(format!("incrustation {} : intervalle invalide", i + 1));
            }
            if let OverlayContent::Text { text, font_size, .. } = &o.content {
                if text.trim().is_empty() || text.chars().count() > 300 {
                    return err(format!("incrustation {} : texte vide ou trop long", i + 1));
                }
                if !(8..=300).contains(font_size) {
                    return err(format!("incrustation {} : taille de police invalide", i + 1));
                }
                if let OverlayContent::Text { color, box_color, .. } = &o.content {
                    for c in std::iter::once(color).chain(box_color.iter()) {
                        if !is_safe_color(c) {
                            return err(format!("incrustation {} : couleur invalide", i + 1));
                        }
                    }
                }
            }
        }
        if let Some(s) = &self.subtitles {
            for (i, c) in s.cues.iter().enumerate() {
                if c.end_ms <= c.start_ms {
                    return err(format!("sous-titre {} : fin avant début", i + 1));
                }
            }
            if !is_safe_color(&s.style.color) || !is_safe_color(&s.style.outline_color) {
                return err("sous-titres : couleur invalide".into());
            }
        }
        if !is_safe_color(&self.background) {
            return err("couleur de fond invalide".into());
        }
        Ok(())
    }
}

/// Couleur nommée ou hexadécimale : empêche l'injection dans les filtres FFmpeg.
pub fn is_safe_color(c: &str) -> bool {
    let c = c.trim();
    if let Some(hex) = c.strip_prefix('#') {
        return matches!(hex.len(), 6 | 8) && hex.chars().all(|ch| ch.is_ascii_hexdigit());
    }
    !c.is_empty() && c.len() <= 20 && c.chars().all(|ch| ch.is_ascii_alphabetic())
}

// ------------------------------------------------------------------ SRT

fn fmt_ts(ms: u64) -> String {
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, (ms / 60_000) % 60, (ms / 1000) % 60, ms % 1000)
}

pub fn to_srt(cues: &[Cue]) -> String {
    let mut out = String::new();
    for (i, c) in cues.iter().enumerate() {
        out.push_str(&format!("{}\n{} --> {}\n{}\n\n", i + 1, fmt_ts(c.start_ms), fmt_ts(c.end_ms), c.text.trim()));
    }
    out
}

fn parse_ts(s: &str) -> Option<u64> {
    let s = s.trim().replace('.', ",");
    let (hms, ms) = s.split_once(',')?;
    let mut parts = hms.split(':');
    let h: u64 = parts.next()?.parse().ok()?;
    let m: u64 = parts.next()?.parse().ok()?;
    let sec: u64 = parts.next()?.parse().ok()?;
    Some(h * 3_600_000 + m * 60_000 + sec * 1000 + ms.trim().parse::<u64>().ok()?)
}

pub fn parse_srt(input: &str) -> Result<Vec<Cue>, TimelineError> {
    let mut cues = Vec::new();
    let normalized = input.replace("\r\n", "\n");
    for block in normalized.split("\n\n").map(str::trim).filter(|b| !b.is_empty()) {
        let mut lines = block.lines();
        let mut first = lines.next().unwrap_or_default();
        if !first.contains("-->") {
            first = lines.next().unwrap_or_default();
        }
        let (a, b) = first.split_once("-->").ok_or_else(|| TimelineError(format!("bloc SRT invalide : {block}")))?;
        let start = parse_ts(a).ok_or_else(|| TimelineError(format!("horodatage invalide : {a}")))?;
        let end = parse_ts(b).ok_or_else(|| TimelineError(format!("horodatage invalide : {b}")))?;
        let text: Vec<&str> = lines.collect();
        cues.push(Cue { start_ms: start, end_ms: end, text: text.join("\n") });
    }
    Ok(cues)
}

/// Découpe un texte en sous-titres répartis proportionnellement au nombre de caractères sur
/// la durée de l'audio (utilisé quand aucune transcription horodatée n'est disponible).
/// Au plus `max_chars` caractères par sous-titre, coupure aux frontières de mots et de phrases.
pub fn auto_cues(text: &str, start_ms: u64, duration_ms: u64, max_chars: usize) -> Vec<Cue> {
    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate_len = current.chars().count() + word.chars().count() + usize::from(!current.is_empty());
        if !current.is_empty() && candidate_len > max_chars {
            chunks.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
        if word.ends_with(['.', '!', '?']) && current.chars().count() >= max_chars / 2 {
            chunks.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    let total_chars: usize = chunks.iter().map(|c| c.chars().count().max(1)).sum();
    if total_chars == 0 || duration_ms == 0 {
        return Vec::new();
    }
    let mut cues = Vec::with_capacity(chunks.len());
    let mut cursor = start_ms;
    let n = chunks.len();
    for (i, chunk) in chunks.into_iter().enumerate() {
        let share = chunk.chars().count().max(1) as f64 / total_chars as f64;
        let mut end = cursor + (duration_ms as f64 * share).round() as u64;
        if i == n - 1 {
            end = start_ms + duration_ms;
        }
        cues.push(Cue { start_ms: cursor, end_ms: end.max(cursor + 1), text: chunk });
        cursor = end;
    }
    cues
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(ms: u64) -> Clip {
        Clip {
            asset_id: Uuid::new_v4(),
            trim_start_ms: 0,
            duration_ms: ms,
            fit: Fit::Cover,
            crop: None,
            transition_in: None,
            keep_audio: false,
            volume: 1.0,
            motion: None,
            speed: None,
        }
    }

    fn tl(clips: Vec<Clip>) -> Timeline {
        Timeline { width: 1080, height: 1920, fps: 30, background: "black".into(), clips, audio: vec![], overlays: vec![], subtitles: None, loudnorm: true }
    }

    #[test]
    fn duration_with_transitions() {
        let mut c2 = clip(5000);
        c2.transition_in = Some(Transition { kind: TransitionKind::Fade, duration_ms: 500 });
        let t = tl(vec![clip(4000), c2]);
        assert_eq!(t.duration_ms(), 8500);
        assert_eq!(t.clip_offsets_ms(), vec![0, 3500]);
        t.validate().unwrap();
    }

    #[test]
    fn validation_errors() {
        assert!(tl(vec![]).validate().is_err());
        let mut c = clip(4000);
        c.transition_in = Some(Transition { kind: TransitionKind::Fade, duration_ms: 500 });
        assert!(tl(vec![c]).validate().is_err(), "transition sur premier plan");
        let mut t = tl(vec![clip(1000)]);
        t.width = 1081;
        assert!(t.validate().is_err());
        let mut t = tl(vec![clip(1000)]);
        t.background = "red;drawtext".into();
        assert!(t.validate().is_err(), "injection de filtre refusée");
    }

    #[test]
    fn colors() {
        assert!(is_safe_color("#FFAA00"));
        assert!(is_safe_color("white"));
        assert!(!is_safe_color("#GGG"));
        assert!(!is_safe_color("white:x=1"));
    }

    #[test]
    fn srt_round_trip() {
        let cues = vec![Cue { start_ms: 0, end_ms: 1500, text: "Bonjour à tous".into() }, Cue { start_ms: 1500, end_ms: 3_723_004, text: "Deux\nlignes".into() }];
        let srt = to_srt(&cues);
        assert!(srt.contains("01:02:03,004"));
        assert_eq!(parse_srt(&srt).unwrap(), cues);
    }

    #[test]
    fn auto_cues_cover_duration() {
        let text = "Tu cherches un sérum qui hydrate vraiment ? J'ai testé celui-ci pendant trois semaines. Résultat : une peau plus douce et lumineuse. Clique sur le lien !";
        let cues = auto_cues(text, 0, 12_000, 42);
        assert!(cues.len() >= 4);
        assert_eq!(cues.first().unwrap().start_ms, 0);
        assert_eq!(cues.last().unwrap().end_ms, 12_000);
        for w in cues.windows(2) {
            assert_eq!(w[0].end_ms, w[1].start_ms);
        }
        assert!(cues.iter().all(|c| c.text.chars().count() <= 42 || !c.text.contains(' ')));
    }
}
