//! Inspection FFprobe et contrôles de conformité (recette T04).

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ProbeReport {
    pub format: String,
    pub duration_ms: u64,
    pub size_bytes: u64,
    pub video_codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub pix_fmt: Option<String>,
    pub audio_codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
}

#[derive(Debug, thiserror::Error)]
#[error("ffprobe : {0}")]
pub struct ProbeError(pub String);

fn parse_rate(s: &str) -> Option<f64> {
    let (a, b) = s.split_once('/')?;
    let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
    (b > 0.0).then_some(a / b)
}

pub fn parse(json: &serde_json::Value) -> ProbeReport {
    let mut r = ProbeReport {
        format: json.pointer("/format/format_name").and_then(|v| v.as_str()).unwrap_or("").to_owned(),
        duration_ms: json.pointer("/format/duration").and_then(|v| v.as_str()).and_then(|s| s.parse::<f64>().ok()).map(|d| (d * 1000.0).round() as u64).unwrap_or(0),
        size_bytes: json.pointer("/format/size").and_then(|v| v.as_str()).and_then(|s| s.parse().ok()).unwrap_or(0),
        ..Default::default()
    };
    for s in json["streams"].as_array().into_iter().flatten() {
        match s["codec_type"].as_str() {
            Some("video") if r.video_codec.is_none() => {
                r.video_codec = s["codec_name"].as_str().map(str::to_owned);
                r.width = s["width"].as_u64().map(|v| v as u32);
                r.height = s["height"].as_u64().map(|v| v as u32);
                r.fps = s["avg_frame_rate"].as_str().and_then(parse_rate).or_else(|| s["r_frame_rate"].as_str().and_then(parse_rate));
                r.pix_fmt = s["pix_fmt"].as_str().map(str::to_owned);
            }
            Some("audio") if r.audio_codec.is_none() => {
                r.audio_codec = s["codec_name"].as_str().map(str::to_owned);
                r.sample_rate = s["sample_rate"].as_str().and_then(|v| v.parse().ok());
                r.channels = s["channels"].as_u64().map(|v| v as u32);
            }
            _ => {}
        }
    }
    r
}

pub async fn probe(path: &Path) -> Result<ProbeReport, ProbeError> {
    let bin = std::env::var("FFPROBE_BIN").unwrap_or_else(|_| "ffprobe".into());
    let mut cmd = tokio::process::Command::new(bin);
    cmd.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]).arg(path).kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(60), cmd.output()).await.map_err(|_| ProbeError("délai dépassé".into()))?.map_err(|e| ProbeError(e.to_string()))?;
    if !out.status.success() {
        return Err(ProbeError(String::from_utf8_lossy(&out.stderr).into_owned()));
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| ProbeError(e.to_string()))?;
    Ok(parse(&v))
}

/// Vérifie qu'un export respecte les exigences (H.264/AAC, dimensions, durée ± tolérance).
pub fn check_export(r: &ProbeReport, width: u32, height: u32, duration_ms: u64, tolerance_ms: u64) -> Vec<String> {
    let mut issues = Vec::new();
    if r.video_codec.as_deref() != Some("h264") {
        issues.push(format!("codec vidéo {:?} (H.264 attendu)", r.video_codec));
    }
    if r.audio_codec.as_deref() != Some("aac") {
        issues.push(format!("codec audio {:?} (AAC attendu)", r.audio_codec));
    }
    if r.width != Some(width) || r.height != Some(height) {
        issues.push(format!("résolution {:?}×{:?} ({width}×{height} attendu)", r.width, r.height));
    }
    if r.pix_fmt.as_deref() != Some("yuv420p") {
        issues.push(format!("format de pixels {:?} (yuv420p attendu)", r.pix_fmt));
    }
    if r.duration_ms.abs_diff(duration_ms) > tolerance_ms {
        issues.push(format!("durée {} ms ({duration_ms} ms attendu)", r.duration_ms));
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_report() {
        let v = serde_json::json!({
            "format": {"format_name": "mov,mp4", "duration": "12.345", "size": "1000"},
            "streams": [
                {"codec_type": "video", "codec_name": "h264", "width": 1080, "height": 1920, "avg_frame_rate": "30/1", "pix_fmt": "yuv420p"},
                {"codec_type": "audio", "codec_name": "aac", "sample_rate": "48000", "channels": 2}
            ]
        });
        let r = parse(&v);
        assert_eq!(r.duration_ms, 12_345);
        assert_eq!(r.fps, Some(30.0));
        assert!(check_export(&r, 1080, 1920, 12_300, 100).is_empty());
        assert_eq!(check_export(&r, 1080, 1080, 20_000, 100).len(), 2);
    }
}
