//! Outils partagés par les adaptateurs distants.

use crate::types::*;
use serde_json::Value;

pub fn guess_kind(mime: &str) -> ArtifactKind {
    match mime.split('/').next().unwrap_or("") {
        "image" => ArtifactKind::Image,
        "video" => ArtifactKind::Video,
        "audio" => ArtifactKind::Audio,
        _ if mime.contains("srt") || mime.contains("vtt") => ArtifactKind::Subtitle,
        _ => ArtifactKind::Document,
    }
}

pub fn mime_from_url(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or("").to_lowercase();
    let ext = path.rsplit('.').next().unwrap_or("");
    match ext {
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" | "aac" => "audio/aac",
        "srt" => "application/x-subrip",
        _ => "application/octet-stream",
    }
    .to_owned()
}

/// Cherche récursivement les URLs de médias dans une réponse JSON (`video.url`,
/// `images[].url`, `audio.url`, `output` chaîne ou tableau…).
pub fn collect_media_urls(v: &Value, out: &mut Vec<(String, Option<String>)>) {
    match v {
        Value::String(s) if s.starts_with("https://") || s.starts_with("http://") => {
            let m = mime_from_url(s);
            if m != "application/octet-stream" || s.contains("/files/") || s.contains("delivery") {
                out.push((s.clone(), None));
            }
        }
        Value::Array(a) => a.iter().for_each(|x| collect_media_urls(x, out)),
        Value::Object(o) => {
            if let Some(Value::String(u)) = o.get("url") {
                let ct = o.get("content_type").and_then(Value::as_str).map(str::to_owned);
                out.push((u.clone(), ct));
                return;
            }
            for (k, x) in o {
                if matches!(k.as_str(), "logs" | "metrics" | "timings" | "urls" | "input") {
                    continue;
                }
                collect_media_urls(x, out);
            }
        }
        _ => {}
    }
}

pub fn url_artifacts(v: &Value) -> Vec<Artifact> {
    let mut urls = Vec::new();
    collect_media_urls(v, &mut urls);
    urls.dedup_by(|a, b| a.0 == b.0);
    urls.into_iter()
        .map(|(u, ct)| {
            let mime = ct.unwrap_or_else(|| mime_from_url(&u));
            Artifact { kind: guess_kind(&mime), mime, data: ArtifactData::Url(u), name: None }
        })
        .collect()
}

/// Applique `params.field_map` du catalogue : renomme les champs standard vers ceux d'un
/// modèle particulier (ex. `image_url` → `start_image_url` pour Kling).
pub fn apply_field_map(body: &mut serde_json::Map<String, Value>, params: &Value) {
    if let Some(map) = params.get("field_map").and_then(Value::as_object) {
        for (from, to) in map {
            if let (Some(to), Some(val)) = (to.as_str(), body.remove(from)) {
                body.insert(to.to_owned(), val);
            }
        }
    }
    if let Some(drop) = params.get("drop_fields").and_then(Value::as_array) {
        for f in drop.iter().filter_map(Value::as_str) {
            body.remove(f);
        }
    }
}

/// Corps d'entrée générique pour les agrégateurs (fal, Replicate) à partir de `GenInput`.
pub fn generic_input(req: &GenRequest) -> serde_json::Map<String, Value> {
    let i = &req.input;
    let mut m = serde_json::Map::new();
    let put = |m: &mut serde_json::Map<String, Value>, k: &str, v: Option<Value>| {
        if let Some(v) = v {
            m.insert(k.to_owned(), v);
        }
    };
    put(&mut m, "prompt", i.prompt.clone().or_else(|| i.text.clone()).map(Value::from));
    put(&mut m, "negative_prompt", i.negative_prompt.clone().map(Value::from));
    put(&mut m, "seed", i.seed.map(Value::from));
    put(&mut m, "aspect_ratio", i.aspect.clone().map(Value::from));
    put(&mut m, "duration", i.duration_s.map(|d| Value::from(d.round() as i64)));
    put(&mut m, "image_url", i.image.as_ref().and_then(|x| x.url.clone()).map(Value::from));
    put(&mut m, "audio_url", i.audio.as_ref().and_then(|x| x.url.clone()).map(Value::from));
    put(&mut m, "video_url", i.video.as_ref().and_then(|x| x.url.clone()).map(Value::from));
    if !i.references.is_empty() {
        m.insert("image_urls".into(), Value::from(i.references.iter().filter_map(|r| r.url.clone()).collect::<Vec<_>>()));
    }
    if let (Some(w), Some(h)) = (i.width, i.height) {
        m.insert("image_size".into(), serde_json::json!({"width": w, "height": h}));
    }
    // Paramètres par défaut du catalogue puis paramètres libres de la requête.
    if let Some(defaults) = req.model.params.get("defaults").and_then(Value::as_object) {
        for (k, v) in defaults {
            m.entry(k.clone()).or_insert(v.clone());
        }
    }
    for (k, v) in &i.extra {
        if !matches!(k.as_str(), "task" | "brief" | "criteria" | "simulate") {
            m.insert(k.clone(), v.clone());
        }
    }
    apply_field_map(&mut m, &req.model.params);
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn collects_urls() {
        let v =
            json!({"video": {"url": "https://x/a.mp4", "content_type": "video/mp4"}, "images": [{"url": "https://x/b.png"}], "logs": [{"url": "https://x/log.txt"}], "seed": 3});
        let a = url_artifacts(&v);
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].kind, ArtifactKind::Image);
        assert_eq!(a[1].kind, ArtifactKind::Video);
        let a = url_artifacts(&json!(["https://r/out.mp3"]));
        assert_eq!(a[0].kind, ArtifactKind::Audio);
    }

    #[test]
    fn field_map() {
        let mut m = serde_json::Map::new();
        m.insert("image_url".into(), json!("u"));
        m.insert("aspect_ratio".into(), json!("9:16"));
        apply_field_map(&mut m, &json!({"field_map": {"image_url": "start_image_url"}, "drop_fields": ["aspect_ratio"]}));
        assert_eq!(m.get("start_image_url"), Some(&json!("u")));
        assert!(!m.contains_key("aspect_ratio"));
    }
}
