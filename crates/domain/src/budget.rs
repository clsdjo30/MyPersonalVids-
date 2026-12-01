//! Règles budgétaires pures (FI-01…FI-11). La réservation atomique elle-même est réalisée en
//! base (verrou + transaction) en appliquant [`evaluate`].

use serde::{Deserialize, Serialize};

/// État d'une enveloppe budgétaire, en micro-unités de la devise de référence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    pub limit: i64,
    /// Dépenses réelles + en attente de confirmation de la période.
    pub spent: i64,
    /// Réservations encore actives (jobs non terminés).
    pub reserved: i64,
    /// Seuil d'alerte (0.7 par défaut, CDC03 §4).
    pub alert_ratio_permille: u32,
}

impl Envelope {
    pub fn committed(&self) -> i64 {
        self.spent.saturating_add(self.reserved)
    }

    pub fn remaining(&self) -> i64 {
        (self.limit - self.committed()).max(0)
    }

    pub fn usage_ratio(&self) -> f64 {
        if self.limit <= 0 {
            return if self.committed() > 0 { f64::INFINITY } else { 0.0 };
        }
        self.committed() as f64 / self.limit as f64
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum Decision {
    /// Dépense acceptée.
    Allow { alert: bool },
    /// Dépense acceptable mais au-delà du seuil de confirmation explicite.
    NeedsConfirmation { alert: bool },
    /// Refus : plafond atteint.
    Deny { scope: String, limit: i64, committed: i64, requested: i64 },
}

/// Demande de dépense évaluée contre toutes les enveloppes applicables (mensuelle, projet,
/// plafond du job, budget de tests…).
#[derive(Debug, Clone)]
pub struct SpendRequest<'a> {
    pub amount: i64,
    pub envelopes: &'a [(&'a str, Envelope)],
    /// Plafond explicite fourni avec le job.
    pub job_cap: Option<i64>,
    /// Seuil au-delà duquel une confirmation est exigée.
    pub confirm_threshold: Option<i64>,
    /// L'utilisateur a déjà confirmé (ou plafond préapprouvé).
    pub confirmed: bool,
}

pub fn evaluate(req: &SpendRequest<'_>) -> Decision {
    if let Some(cap) = req.job_cap
        && req.amount > cap
    {
        return Decision::Deny { scope: "job".into(), limit: cap, committed: 0, requested: req.amount };
    }
    let mut alert = false;
    for (scope, env) in req.envelopes {
        let after = env.committed().saturating_add(req.amount);
        if after > env.limit {
            return Decision::Deny {
                scope: (*scope).to_string(),
                limit: env.limit,
                committed: env.committed(),
                requested: req.amount,
            };
        }
        let threshold = env.limit as i128 * env.alert_ratio_permille as i128 / 1000;
        if after as i128 >= threshold {
            alert = true;
        }
    }
    match req.confirm_threshold {
        Some(t) if req.amount > t && !req.confirmed => Decision::NeedsConfirmation { alert },
        _ => Decision::Allow { alert },
    }
}

/// Un repli vers un modèle plus coûteux n'est permis que s'il reste sous le montant
/// préapprouvé (FI-06).
pub fn fallback_allowed(original_estimate: i64, fallback_estimate: i64, preapproved_cap: Option<i64>) -> bool {
    fallback_estimate <= original_estimate || preapproved_cap.is_some_and(|cap| fallback_estimate <= cap)
}

/// Coût par production exploitable (CDC03 §4) : dépenses totales / sorties acceptées.
pub fn cost_per_usable(total_spent: i64, accepted: u32) -> Option<i64> {
    (accepted > 0).then(|| (total_spent as f64 / accepted as f64).ceil() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(limit: i64, spent: i64, reserved: i64) -> Envelope {
        Envelope { limit, spent, reserved, alert_ratio_permille: 700 }
    }

    #[test]
    fn allows_under_limit() {
        let e = [("monthly", env(100, 10, 10))];
        let d = evaluate(&SpendRequest { amount: 20, envelopes: &e, job_cap: None, confirm_threshold: None, confirmed: false });
        assert_eq!(d, Decision::Allow { alert: false });
    }

    #[test]
    fn alerts_at_70_percent() {
        let e = [("monthly", env(100, 50, 0))];
        let d = evaluate(&SpendRequest { amount: 20, envelopes: &e, job_cap: None, confirm_threshold: None, confirmed: false });
        assert_eq!(d, Decision::Allow { alert: true });
    }

    #[test]
    fn blocks_at_100_percent_including_reservations() {
        let e = [("monthly", env(100, 40, 50))];
        let d = evaluate(&SpendRequest { amount: 11, envelopes: &e, job_cap: None, confirm_threshold: None, confirmed: false });
        assert!(matches!(d, Decision::Deny { ref scope, committed: 90, .. } if scope == "monthly"));
        // exactement à la limite : accepté
        let d = evaluate(&SpendRequest { amount: 10, envelopes: &e, job_cap: None, confirm_threshold: None, confirmed: false });
        assert!(matches!(d, Decision::Allow { alert: true }));
    }

    #[test]
    fn most_restrictive_envelope_wins() {
        let e = [("monthly", env(1000, 0, 0)), ("project", env(50, 45, 0))];
        let d = evaluate(&SpendRequest { amount: 10, envelopes: &e, job_cap: None, confirm_threshold: None, confirmed: false });
        assert!(matches!(d, Decision::Deny { ref scope, .. } if scope == "project"));
    }

    #[test]
    fn job_cap_and_confirmation() {
        let e = [("monthly", env(1000, 0, 0))];
        let d = evaluate(&SpendRequest { amount: 30, envelopes: &e, job_cap: Some(20), confirm_threshold: None, confirmed: false });
        assert!(matches!(d, Decision::Deny { ref scope, .. } if scope == "job"));
        let d = evaluate(&SpendRequest { amount: 30, envelopes: &e, job_cap: None, confirm_threshold: Some(25), confirmed: false });
        assert_eq!(d, Decision::NeedsConfirmation { alert: false });
        let d = evaluate(&SpendRequest { amount: 30, envelopes: &e, job_cap: None, confirm_threshold: Some(25), confirmed: true });
        assert_eq!(d, Decision::Allow { alert: false });
    }

    #[test]
    fn zero_limit_blocks_paid_but_not_free() {
        let e = [("tests", env(0, 0, 0))];
        assert!(matches!(
            evaluate(&SpendRequest { amount: 1, envelopes: &e, job_cap: None, confirm_threshold: None, confirmed: false }),
            Decision::Deny { .. }
        ));
        assert!(matches!(
            evaluate(&SpendRequest { amount: 0, envelopes: &e, job_cap: None, confirm_threshold: None, confirmed: false }),
            Decision::Allow { .. }
        ));
    }

    #[test]
    fn fallback_rules() {
        assert!(fallback_allowed(100, 80, None));
        assert!(!fallback_allowed(100, 120, None));
        assert!(fallback_allowed(100, 120, Some(150)));
        assert!(!fallback_allowed(100, 200, Some(150)));
    }

    #[test]
    fn usable_cost() {
        assert_eq!(cost_per_usable(1000, 3), Some(334));
        assert_eq!(cost_per_usable(1000, 0), None);
    }
}
