//! Petits utilitaires FFmpeg partagés par le simulateur et les traitements locaux.
//! Les arguments sont toujours passés sans shell ; les textes passent par des fichiers
//! (`textfile=`) pour éviter toute injection dans les graphes de filtres.

use crate::error::ProviderError;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::process::Command;

pub fn ffmpeg_bin() -> String {
    std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".into())
}

pub fn ffprobe_bin() -> String {
    std::env::var("FFPROBE_BIN").unwrap_or_else(|_| "ffprobe".into())
}

/// Police utilisée pour le texte incrusté (installée dans les images Docker).
pub fn font_file() -> String {
    std::env::var("STUDIO_FONT_FILE").unwrap_or_else(|_| {
        for candidate in [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/ttf-dejavu/DejaVuSans-Bold.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        ] {
            if Path::new(candidate).exists() {
                return candidate.to_owned();
            }
        }
        "DejaVuSans-Bold.ttf".into()
    })
}

/// Échappe un chemin pour une option de filtre FFmpeg (`textfile=`, `fontfile=`).
pub fn filter_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").replace(':', "\\:").replace('\'', "\\'").replace(',', "\\,")
}

pub async fn run(bin: &str, args: &[String], timeout: Duration) -> Result<std::process::Output, ProviderError> {
    let mut cmd = Command::new(bin);
    cmd.args(args).kill_on_drop(true).stdin(std::process::Stdio::null());
    let out = tokio::time::timeout(timeout, cmd.output())
        .await
        .map_err(|_| ProviderError::new(crate::ErrorKind::Timeout, format!("{bin} : délai dépassé")))?
        .map_err(|e| ProviderError::internal(format!("{bin} introuvable ou non exécutable : {e}")))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail: String = err.lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
        return Err(ProviderError::internal(format!("{bin} a échoué : {tail}")));
    }
    Ok(out)
}

pub async fn ffmpeg(args: Vec<String>) -> Result<(), ProviderError> {
    let mut full = vec!["-hide_banner".to_string(), "-loglevel".into(), "error".into(), "-y".into()];
    full.extend(args);
    run(&ffmpeg_bin(), &full, Duration::from_secs(600)).await.map(|_| ())
}

/// Durée d'un média en millisecondes.
pub async fn probe_duration_ms(path: &Path) -> Result<u64, ProviderError> {
    let out = run(
        &ffprobe_bin(),
        &["-v".into(), "error".into(), "-show_entries".into(), "format=duration".into(), "-of".into(), "default=nw=1:nk=1".into(), path.to_string_lossy().into_owned()],
        Duration::from_secs(60),
    )
    .await?;
    let s = String::from_utf8_lossy(&out.stdout);
    let secs: f64 = s.trim().parse().map_err(|_| ProviderError::internal(format!("durée illisible : {s}")))?;
    Ok((secs * 1000.0).round() as u64)
}

pub fn s(v: impl ToString) -> String {
    v.to_string()
}

/// Fichier texte temporaire pour `drawtext=textfile=`.
pub fn write_text_file(dir: &Path, name: &str, text: &str) -> Result<PathBuf, ProviderError> {
    let p = dir.join(name);
    std::fs::write(&p, text).map_err(|e| ProviderError::internal(e.to_string()))?;
    Ok(p)
}

/// Coupe un texte en lignes de `width` caractères maximum (affichage drawtext).
pub fn wrap(text: &str, width: usize, max_lines: usize) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for w in text.split_whitespace() {
        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > width {
            lines.push(std::mem::take(&mut cur));
            if lines.len() == max_lines {
                break;
            }
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(cur);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping() {
        assert_eq!(wrap("un deux trois quatre", 9, 5), "un deux\ntrois\nquatre");
        assert_eq!(wrap("un deux trois quatre", 9, 2), "un deux\ntrois");
    }

    #[test]
    fn path_escaping() {
        assert_eq!(filter_path(Path::new("/tmp/a:b,c'd")), "/tmp/a\\:b\\,c\\'d");
    }
}
