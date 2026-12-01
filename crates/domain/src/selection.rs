//! Sélection automatique du moteur (OR-06, OR-07, OR-08).
//!
//! - **économique** : coût minimal parmi les modèles admissibles ;
//! - **équilibré** : compromis qualité / coût / temps normalisés ;
//! - **qualité maximale** : meilleur score sous le plafond autorisé ;
//! - **manuel** : modèle imposé (toujours vérifié pour l'admissibilité).
//!
//! Un modèle sans échantillons suffisants n'est jamais promu automatiquement, sauf s'il est
//! explicitement marqué `trusted` (ex. moteur local gratuit ou simulateur en développement).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SelectionMode {
    Economic,
    #[default]
    Balanced,
    Quality,
    Manual,
}

impl SelectionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Economic => "economic",
            Self::Balanced => "balanced",
            Self::Quality => "quality",
            Self::Manual => "manual",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "economic" => Self::Economic,
            "balanced" => Self::Balanced,
            "quality" => Self::Quality,
            "manual" => Self::Manual,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub model_id: Uuid,
    pub provider_id: String,
    pub label: String,
    pub enabled: bool,
    pub provider_enabled: bool,
    /// `available` ou `degraded` (circuit fermé). `unavailable` exclut le modèle.
    pub available: bool,
    pub trusted: bool,
    /// Estimation dans la devise de référence (micro-unités).
    pub estimated_cost: i64,
    pub quality_score: Option<f64>,
    pub quality_samples: u32,
    pub avg_latency_ms: Option<u64>,
    pub success_rate: Option<f64>,
    /// Le fournisseur est simulé : jamais choisi en production si `allow_simulated` est faux.
    pub simulated: bool,
    /// Licence compatible avec l'usage déclaré.
    pub license_ok: bool,
    /// Le modèle sait produire le format / la langue demandés.
    pub supports_request: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Policy {
    pub mode: SelectionMode,
    pub manual_model: Option<Uuid>,
    pub max_cost: Option<i64>,
    pub min_samples: u32,
    pub min_quality: Option<f64>,
    pub allow_simulated: bool,
}

impl Default for Policy {
    fn default() -> Self {
        Self { mode: SelectionMode::Balanced, manual_model: None, max_cost: None, min_samples: 3, min_quality: None, allow_simulated: false }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rejection {
    pub model_id: Uuid,
    pub label: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ranked {
    pub model_id: Uuid,
    pub label: String,
    pub score: f64,
    pub estimated_cost: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Selection {
    /// Candidats ordonnés : le premier est choisi, les suivants servent de repli.
    pub ranked: Vec<Ranked>,
    pub rejected: Vec<Rejection>,
    pub explanation: String,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize, Deserialize)]
pub enum SelectionError {
    #[error("aucun modèle admissible pour cette tâche")]
    NoEligibleModel { rejected: Vec<Rejection> },
    #[error("le modèle demandé n'est pas admissible : {reason}")]
    ManualModelRejected { reason: String },
}

fn rejection_reason(c: &Candidate, p: &Policy, automatic: bool) -> Option<String> {
    if !c.enabled || !c.provider_enabled {
        return Some("désactivé".into());
    }
    if !c.available {
        return Some("indisponible (circuit ouvert ou panne)".into());
    }
    if c.simulated && !p.allow_simulated {
        return Some("fournisseur simulé non autorisé dans cet environnement".into());
    }
    if !c.license_ok {
        return Some("licence incompatible avec l'usage".into());
    }
    if !c.supports_request {
        return Some("format ou langue non pris en charge".into());
    }
    if let Some(max) = p.max_cost
        && c.estimated_cost > max
    {
        return Some(format!("coût estimé {} > plafond {}", c.estimated_cost, max));
    }
    if automatic {
        if !c.trusted && c.quality_samples < p.min_samples {
            return Some(format!(
                "échantillons insuffisants ({} < {}) : à évaluer par benchmark",
                c.quality_samples, p.min_samples
            ));
        }
        if let (Some(min), Some(q)) = (p.min_quality, c.quality_score)
            && q < min
        {
            return Some(format!("score qualité {q:.1} < {min:.1}"));
        }
    }
    None
}

pub fn select(candidates: &[Candidate], policy: &Policy) -> Result<Selection, SelectionError> {
    let automatic = policy.mode != SelectionMode::Manual;
    let mut rejected = Vec::new();
    let mut eligible: Vec<&Candidate> = Vec::new();

    if !automatic {
        let wanted = policy
            .manual_model
            .ok_or_else(|| SelectionError::ManualModelRejected { reason: "aucun modèle indiqué".into() })?;
        let c = candidates
            .iter()
            .find(|c| c.model_id == wanted)
            .ok_or_else(|| SelectionError::ManualModelRejected { reason: "modèle absent du catalogue pour cette tâche".into() })?;
        if let Some(reason) = rejection_reason(c, policy, false) {
            return Err(SelectionError::ManualModelRejected { reason });
        }
        return Ok(Selection {
            ranked: vec![Ranked { model_id: c.model_id, label: c.label.clone(), score: 1.0, estimated_cost: c.estimated_cost }],
            rejected,
            explanation: format!("sélection manuelle : {}", c.label),
        });
    }

    for c in candidates {
        match rejection_reason(c, policy, true) {
            Some(reason) => rejected.push(Rejection { model_id: c.model_id, label: c.label.clone(), reason }),
            None => eligible.push(c),
        }
    }
    if eligible.is_empty() {
        return Err(SelectionError::NoEligibleModel { rejected });
    }

    let max_cost = eligible.iter().map(|c| c.estimated_cost).max().unwrap_or(0).max(1) as f64;
    let min_cost = eligible.iter().map(|c| c.estimated_cost).min().unwrap_or(0) as f64;
    let max_lat = eligible.iter().filter_map(|c| c.avg_latency_ms).max().unwrap_or(1).max(1) as f64;
    // Qualité inconnue (modèle de confiance sans échantillon) : valeur neutre 60/100.
    let quality = |c: &Candidate| c.quality_score.unwrap_or(60.0).clamp(0.0, 100.0) / 100.0;
    let reliability = |c: &Candidate| c.success_rate.unwrap_or(0.9).clamp(0.0, 1.0);

    let mut ranked: Vec<Ranked> = eligible
        .iter()
        .map(|c| {
            let cost_norm = if max_cost > min_cost {
                (c.estimated_cost as f64 - min_cost) / (max_cost - min_cost)
            } else {
                0.0
            };
            let lat_norm = c.avg_latency_ms.map(|l| l as f64 / max_lat).unwrap_or(0.5);
            let score = match policy.mode {
                SelectionMode::Economic => 1.0 - cost_norm + 0.001 * quality(c),
                SelectionMode::Quality => quality(c) * reliability(c) + 0.001 * (1.0 - cost_norm),
                SelectionMode::Balanced => {
                    0.5 * quality(c) * reliability(c) + 0.3 * (1.0 - cost_norm) + 0.2 * (1.0 - lat_norm)
                }
                SelectionMode::Manual => unreachable!(),
            };
            Ranked { model_id: c.model_id, label: c.label.clone(), score, estimated_cost: c.estimated_cost }
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.estimated_cost.cmp(&b.estimated_cost))
    });

    let explanation = format!(
        "mode {} : {} retenu parmi {} admissible(s), {} écarté(s)",
        policy.mode.as_str(),
        ranked[0].label,
        ranked.len(),
        rejected.len()
    );
    Ok(Selection { ranked, rejected, explanation })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(label: &str, cost: i64, q: Option<f64>, samples: u32, lat: u64) -> Candidate {
        Candidate {
            model_id: Uuid::new_v4(),
            provider_id: "p".into(),
            label: label.into(),
            enabled: true,
            provider_enabled: true,
            available: true,
            trusted: false,
            estimated_cost: cost,
            quality_score: q,
            quality_samples: samples,
            avg_latency_ms: Some(lat),
            success_rate: Some(0.95),
            simulated: false,
            license_ok: true,
            supports_request: true,
        }
    }

    fn pol(mode: SelectionMode) -> Policy {
        Policy { mode, ..Default::default() }
    }

    #[test]
    fn economic_picks_cheapest() {
        let c = [cand("cher", 1000, Some(90.0), 5, 10), cand("bon marché", 100, Some(70.0), 5, 50)];
        let s = select(&c, &pol(SelectionMode::Economic)).unwrap();
        assert_eq!(s.ranked[0].label, "bon marché");
        assert_eq!(s.ranked.len(), 2, "le second sert de repli");
    }

    #[test]
    fn quality_picks_best_under_cap() {
        let c = [cand("top", 5000, Some(95.0), 5, 10), cand("moyen", 1000, Some(80.0), 5, 10), cand("faible", 100, Some(50.0), 5, 10)];
        let s = select(&c, &pol(SelectionMode::Quality)).unwrap();
        assert_eq!(s.ranked[0].label, "top");
        let s = select(&c, &Policy { max_cost: Some(2000), ..pol(SelectionMode::Quality) }).unwrap();
        assert_eq!(s.ranked[0].label, "moyen");
        assert!(s.rejected.iter().any(|r| r.label == "top"));
    }

    #[test]
    fn balanced_trades_off() {
        let c = [cand("excellent mais très cher et lent", 10_000, Some(92.0), 5, 300_000), cand("bon et abordable", 1_000, Some(85.0), 5, 60_000)];
        let s = select(&c, &pol(SelectionMode::Balanced)).unwrap();
        assert_eq!(s.ranked[0].label, "bon et abordable");
    }

    #[test]
    fn unknown_model_never_auto_promoted() {
        let mut unknown = cand("nouveau", 1, Some(99.0), 0, 1);
        let known = cand("connu", 1000, Some(70.0), 4, 10);
        let s = select(&[unknown.clone(), known.clone()], &pol(SelectionMode::Economic)).unwrap();
        assert_eq!(s.ranked[0].label, "connu");
        assert!(s.rejected[0].reason.contains("échantillons"));
        // seul et inconnu : aucun modèle admissible
        assert!(matches!(select(&[unknown.clone()], &pol(SelectionMode::Quality)), Err(SelectionError::NoEligibleModel { .. })));
        // mais sélection manuelle autorisée (test explicite)
        let m = Policy { manual_model: Some(unknown.model_id), ..pol(SelectionMode::Manual) };
        assert_eq!(select(&[unknown.clone()], &m).unwrap().ranked[0].label, "nouveau");
        // un modèle de confiance passe
        unknown.trusted = true;
        assert!(select(&[unknown], &pol(SelectionMode::Economic)).is_ok());
    }

    #[test]
    fn unavailable_disabled_simulated_excluded() {
        let mut a = cand("panne", 1, Some(90.0), 5, 1);
        a.available = false;
        let mut b = cand("off", 1, Some(90.0), 5, 1);
        b.provider_enabled = false;
        let mut c = cand("mock", 1, Some(90.0), 5, 1);
        c.simulated = true;
        let d = cand("ok", 50, Some(70.0), 5, 1);
        let s = select(&[a, b, c.clone(), d], &pol(SelectionMode::Economic)).unwrap();
        assert_eq!(s.ranked.len(), 1);
        assert_eq!(s.ranked[0].label, "ok");
        assert_eq!(s.rejected.len(), 3);
        let s = select(&[c], &Policy { allow_simulated: true, ..pol(SelectionMode::Economic) }).unwrap();
        assert_eq!(s.ranked[0].label, "mock");
    }

    #[test]
    fn manual_rejected_when_ineligible() {
        let mut a = cand("x", 10, None, 0, 1);
        a.license_ok = false;
        let p = Policy { manual_model: Some(a.model_id), ..pol(SelectionMode::Manual) };
        assert!(matches!(select(&[a], &p), Err(SelectionError::ManualModelRejected { .. })));
    }
}
