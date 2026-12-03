//! Grilles de notation des benchmarks (OR-03, OR-04, OR-05, OR-10).
//!
//! Score sur 100, combinaison pondérée des critères. Une note humaine à l'aveugle, quand elle
//! existe, prime sur la note automatique pour chaque critère (moyenne des deux si les deux
//! existent et que `blend_auto` est vrai). Un drapeau bloquant rend la sortie inexploitable
//! quel que soit le score.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DEFAULT_THRESHOLD: f64 = 75.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Grid {
    AvatarVideo,
    Voice,
    Image,
    Product,
    Video,
    Text,
}

impl Grid {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "avatar_video" => Self::AvatarVideo,
            "voice" => Self::Voice,
            "image" => Self::Image,
            "product" => Self::Product,
            "video" => Self::Video,
            "text" => Self::Text,
            _ => return None,
        })
    }

    /// Critères et poids (somme = 100). Grille avatar conforme au CDC01 §6.
    pub fn criteria(self) -> &'static [(&'static str, &'static str, f64)] {
        match self {
            Self::AvatarVideo => &[
                ("identity_realism", "Identité et réalisme", 30.0),
                ("motion_naturalness", "Naturel des mouvements et expressions", 25.0),
                ("lipsync_intelligibility", "Lip-sync et intelligibilité", 25.0),
                ("brief_artifacts_framing", "Respect du brief, artefacts et cadrage", 20.0),
            ],
            Self::Voice => &[
                ("intelligibility", "Intelligibilité (français)", 35.0),
                ("naturalness", "Naturel et prosodie", 30.0),
                ("emotion_fit", "Adéquation du ton et de l'émotion", 20.0),
                ("audio_quality", "Qualité audio (bruit, artefacts)", 15.0),
            ],
            Self::Image => &[
                ("photorealism", "Photoréalisme", 35.0),
                ("prompt_adherence", "Respect de la consigne", 30.0),
                ("identity_consistency", "Cohérence du personnage", 20.0),
                ("artifacts", "Absence d'artefacts", 15.0),
            ],
            Self::Product => &[
                ("product_fidelity", "Fidélité du produit (forme, logo, couleurs)", 40.0),
                ("realism", "Réalisme", 25.0),
                ("framing", "Cadrage et mise en valeur", 20.0),
                ("brief", "Respect du brief", 15.0),
            ],
            Self::Video => &[
                ("photorealism", "Photoréalisme", 30.0),
                ("motion_naturalness", "Naturel des mouvements", 25.0),
                ("prompt_adherence", "Respect de la consigne", 25.0),
                ("artifacts", "Artefacts et stabilité", 20.0),
            ],
            Self::Text => &[
                ("brief_adherence", "Respect du brief", 35.0),
                ("hook_strength", "Force de l'accroche", 25.0),
                ("clarity", "Clarté et rythme", 20.0),
                ("compliance", "Conformité (allégations, divulgation)", 20.0),
            ],
        }
    }
}

/// Drapeaux bloquants (CDC01 §6 : identité incohérente, droits absents, rendu inutilisable).
pub const BLOCKING_FLAGS: [&str; 4] = ["identity_mismatch", "missing_rights", "unusable_output", "technical_failure"];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Scores {
    /// Notes par critère, sur 100.
    pub criteria: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub score: f64,
    pub accepted: bool,
    pub blocking: Vec<String>,
    pub missing_criteria: Vec<String>,
    pub source: String,
}

pub fn evaluate(grid: Grid, auto: Option<&Scores>, human: Option<&Scores>, flags: &[String], threshold: f64) -> Verdict {
    let mut total = 0.0;
    let mut weight_used = 0.0;
    let mut missing = Vec::new();
    for (key, _, w) in grid.criteria() {
        let a = auto.and_then(|s| s.criteria.get(*key)).copied();
        let h = human.and_then(|s| s.criteria.get(*key)).copied();
        let v = match (h, a) {
            (Some(h), _) => Some(h),
            (None, Some(a)) => Some(a),
            (None, None) => None,
        };
        match v {
            Some(v) => {
                total += v.clamp(0.0, 100.0) * w;
                weight_used += w;
            }
            None => missing.push((*key).to_string()),
        }
    }
    // critère manquant compté à 0 : un résultat incomplet ne peut pas être accepté par défaut
    let score = total / 100.0;
    let blocking: Vec<String> = flags.iter().filter(|f| BLOCKING_FLAGS.contains(&f.as_str())).cloned().collect();
    let source = match (auto.is_some(), human.is_some()) {
        (_, true) => "human",
        (true, false) => "auto",
        _ => "none",
    }
    .to_string();
    let _ = weight_used;
    Verdict { score, accepted: blocking.is_empty() && missing.is_empty() && score >= threshold, blocking, missing_criteria: missing, source }
}

/// Agrégat par modèle sur un benchmark.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelAggregate {
    pub runs: u32,
    pub failures: u32,
    pub accepted: u32,
    pub mean_score: Option<f64>,
    pub mean_duration_ms: Option<f64>,
    pub total_cost: i64,
    pub cost_per_usable: Option<i64>,
    pub success_rate: f64,
}

pub fn aggregate(runs: &[(Option<f64>, bool, bool, Option<i64>, i64)]) -> ModelAggregate {
    // (score, succeeded, accepted, duration_ms, cost)
    let n = runs.len() as u32;
    let failures = runs.iter().filter(|r| !r.1).count() as u32;
    let accepted = runs.iter().filter(|r| r.2).count() as u32;
    let scores: Vec<f64> = runs.iter().filter_map(|r| r.0).collect();
    let durs: Vec<f64> = runs.iter().filter_map(|r| r.3.map(|d| d as f64)).collect();
    let total_cost: i64 = runs.iter().map(|r| r.4).sum();
    ModelAggregate {
        runs: n,
        failures,
        accepted,
        mean_score: (!scores.is_empty()).then(|| scores.iter().sum::<f64>() / scores.len() as f64),
        mean_duration_ms: (!durs.is_empty()).then(|| durs.iter().sum::<f64>() / durs.len() as f64),
        total_cost,
        cost_per_usable: crate::budget::cost_per_usable(total_cost, accepted),
        success_rate: if n == 0 { 0.0 } else { (n - failures) as f64 / n as f64 },
    }
}

/// Étiquettes aveugles : l'évaluateur humain ne voit pas le modèle (OR-04).
pub fn blind_label(index: usize) -> String {
    let mut s = String::new();
    let mut i = index;
    loop {
        s.insert(0, (b'A' + (i % 26) as u8) as char);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    format!("Échantillon {s}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scores(v: &[(&str, f64)]) -> Scores {
        Scores { criteria: v.iter().map(|(k, v)| (k.to_string(), *v)).collect() }
    }

    #[test]
    fn weights_sum_to_100() {
        for g in [Grid::AvatarVideo, Grid::Voice, Grid::Image, Grid::Product, Grid::Video, Grid::Text] {
            let s: f64 = g.criteria().iter().map(|c| c.2).sum();
            assert!((s - 100.0).abs() < 1e-9, "{g:?}");
        }
    }

    #[test]
    fn avatar_weights_match_spec() {
        let s = scores(&[("identity_realism", 100.0), ("motion_naturalness", 0.0), ("lipsync_intelligibility", 0.0), ("brief_artifacts_framing", 0.0)]);
        let v = evaluate(Grid::AvatarVideo, Some(&s), None, &[], DEFAULT_THRESHOLD);
        assert!((v.score - 30.0).abs() < 1e-9);
        assert!(!v.accepted);
    }

    #[test]
    fn human_overrides_auto_and_threshold() {
        let auto = scores(&[("identity_realism", 60.0), ("motion_naturalness", 60.0), ("lipsync_intelligibility", 60.0), ("brief_artifacts_framing", 60.0)]);
        let human = scores(&[("identity_realism", 90.0), ("motion_naturalness", 80.0), ("lipsync_intelligibility", 80.0), ("brief_artifacts_framing", 70.0)]);
        let v = evaluate(Grid::AvatarVideo, Some(&auto), Some(&human), &[], DEFAULT_THRESHOLD);
        assert!((v.score - 81.0).abs() < 1e-9);
        assert!(v.accepted);
        assert_eq!(v.source, "human");
    }

    #[test]
    fn blocking_flag_rejects() {
        let human = scores(&[("identity_realism", 100.0), ("motion_naturalness", 100.0), ("lipsync_intelligibility", 100.0), ("brief_artifacts_framing", 100.0)]);
        let v = evaluate(Grid::AvatarVideo, None, Some(&human), &["missing_rights".into(), "other".into()], DEFAULT_THRESHOLD);
        assert!(!v.accepted);
        assert_eq!(v.blocking, vec!["missing_rights".to_string()]);
    }

    #[test]
    fn missing_criteria_prevent_acceptance() {
        let s = scores(&[("identity_realism", 100.0)]);
        let v = evaluate(Grid::AvatarVideo, Some(&s), None, &[], 10.0);
        assert!(!v.accepted);
        assert_eq!(v.missing_criteria.len(), 3);
    }

    #[test]
    fn aggregates() {
        let a = aggregate(&[(Some(80.0), true, true, Some(1000), 100), (None, false, false, None, 50), (Some(70.0), true, false, Some(3000), 100)]);
        assert_eq!(a.runs, 3);
        assert_eq!(a.failures, 1);
        assert_eq!(a.accepted, 1);
        assert_eq!(a.mean_score, Some(75.0));
        assert_eq!(a.total_cost, 250);
        assert_eq!(a.cost_per_usable, Some(250));
        assert!((a.success_rate - 2.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn blind_labels() {
        assert_eq!(blind_label(0), "Échantillon A");
        assert_eq!(blind_label(25), "Échantillon Z");
        assert_eq!(blind_label(26), "Échantillon AA");
    }
}
