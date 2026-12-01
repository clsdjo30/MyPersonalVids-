//! Génération d'un fichier ASS stylé pour l'incrustation des sous-titres (résolution native,
//! taille de police exprimée en pixels de la vidéo finale).

use studio_domain::timeline::{Cue, SubtitleStyle};

/// Couleur nommée ou hexadécimale → `&HAABBGGRR` (alpha 00 = opaque).
pub fn ass_color(c: &str) -> String {
    let hex = match c.trim().to_lowercase().as_str() {
        "white" => "FFFFFF".to_string(),
        "black" => "000000".to_string(),
        "yellow" => "FFE600".to_string(),
        "red" => "FF3B30".to_string(),
        "green" => "34C759".to_string(),
        "blue" => "0A84FF".to_string(),
        "orange" => "FF9500".to_string(),
        "pink" => "FF2D92".to_string(),
        other => other.trim_start_matches('#').chars().take(6).collect::<String>().to_uppercase(),
    };
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return "&H00FFFFFF".into();
    }
    format!("&H00{}{}{}", &hex[4..6], &hex[2..4], &hex[0..2])
}

fn ts(ms: u64) -> String {
    let cs = ms / 10;
    format!("{}:{:02}:{:02}.{:02}", cs / 360_000, (cs / 6000) % 60, (cs / 100) % 60, cs % 100)
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('{', "\\{").replace('}', "\\}").replace("\r\n", "\\N").replace('\n', "\\N")
}

pub fn build(cues: &[Cue], style: &SubtitleStyle, width: u32, height: u32, font: &str) -> String {
    let margin_v = (height as f32 * style.bottom_margin) as u32;
    let mut s = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {width}\nPlayResY: {height}\nWrapStyle: 0\nScaledBorderAndShadow: yes\n\n\
[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
Style: Default,{font},{size},{primary},&H000000FF,{outline},&H80000000,-1,0,0,0,100,100,0,0,1,{bw},1,2,{ml},{ml},{margin_v},1\n\n\
[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        size = style.font_size,
        primary = ass_color(&style.color),
        outline = ass_color(&style.outline_color),
        bw = (style.font_size / 12).max(2),
        ml = width / 12,
    );
    for c in cues {
        let text = if style.uppercase { c.text.to_uppercase() } else { c.text.clone() };
        s.push_str(&format!("Dialogue: 0,{},{},Default,,0,0,0,,{}\n", ts(c.start_ms), ts(c.end_ms), escape(&text)));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_and_escape() {
        assert_eq!(ass_color("white"), "&H00FFFFFF");
        assert_eq!(ass_color("#FF0000"), "&H000000FF");
        assert_eq!(ass_color("nope!"), "&H00FFFFFF");
        let a = build(&[Cue { start_ms: 1230, end_ms: 61_000, text: "Salut {\\b1}\nça va".into() }], &SubtitleStyle::default(), 1080, 1920, "DejaVu Sans");
        assert!(a.contains("PlayResY: 1920"));
        assert!(a.contains("0:00:01.23,0:01:01.00"));
        assert!(a.contains("Salut \\{\\\\b1\\}\\Nça va"));
    }
}
