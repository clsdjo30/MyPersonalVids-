//! Montants en micro-unités entières (ADR-005) : 1 unité = 1 000 000 micro-unités.

use serde::{Deserialize, Serialize};
use std::fmt;

pub const MICROS: i64 = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Money {
    pub micros: i64,
    pub currency: String,
}

impl Money {
    pub fn new(micros: i64, currency: impl Into<String>) -> Self {
        Self { micros, currency: currency.into().to_uppercase() }
    }

    pub fn zero(currency: impl Into<String>) -> Self {
        Self::new(0, currency)
    }

    /// Construit depuis une valeur décimale (tarifs saisis par l'utilisateur).
    pub fn from_decimal(value: f64, currency: impl Into<String>) -> Self {
        Self::new((value * MICROS as f64).round() as i64, currency)
    }

    pub fn as_decimal(&self) -> f64 {
        self.micros as f64 / MICROS as f64
    }

    /// Convertit vers la devise de référence avec `rate` = valeur d'une unité de
    /// `self.currency` exprimée dans la devise cible. Arrondi au micro supérieur pour ne
    /// jamais sous-estimer une dépense.
    pub fn convert(&self, rate: f64, target: &str) -> Money {
        if self.currency.eq_ignore_ascii_case(target) {
            return Money::new(self.micros, target);
        }
        let v = (self.micros as f64 * rate).ceil() as i64;
        Money::new(v, target)
    }
}

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.4} {}", self.as_decimal(), self.currency)
    }
}

/// Unité de facturation d'un modèle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PriceUnit {
    /// Prix par requête / génération.
    Request,
    /// Prix par seconde de média produit (vidéo, audio).
    OutputSecond,
    /// Prix par 1 000 caractères de texte (TTS).
    KiloCharacter,
    /// Prix par million de jetons (moyenne entrée/sortie).
    MegaToken,
    /// Prix par seconde GPU facturée (RunPod).
    GpuSecond,
    /// Prix par image produite.
    Image,
    /// Gratuit (local, mock).
    Free,
}

/// Tarif configurable sans redéploiement (stocké en base, ADR-013).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pricing {
    pub unit: PriceUnit,
    #[serde(default)]
    pub price_micros: i64,
    #[serde(default = "default_currency")]
    pub currency: String,
    #[serde(default)]
    pub min_charge_micros: i64,
    /// Pour `GpuSecond` : rapport estimé secondes GPU / seconde de sortie et surcoût de
    /// démarrage à froid, utilisés pour l'estimation avant exécution.
    #[serde(default)]
    pub gpu_seconds_per_output_second: Option<f64>,
    #[serde(default)]
    pub cold_start_seconds: Option<f64>,
}

fn default_currency() -> String {
    "USD".into()
}

/// Quantités utilisées pour estimer une génération.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub requests: u32,
    pub output_seconds: f64,
    pub characters: u64,
    pub tokens: u64,
    pub images: u32,
    pub gpu_seconds: f64,
}

impl Pricing {
    pub fn free() -> Self {
        Self {
            unit: PriceUnit::Free,
            price_micros: 0,
            currency: default_currency(),
            min_charge_micros: 0,
            gpu_seconds_per_output_second: None,
            cold_start_seconds: None,
        }
    }

    /// Estimation prudente (arrondi supérieur) d'un usage.
    pub fn estimate(&self, usage: &Usage) -> Money {
        let p = self.price_micros as f64;
        let raw = match self.unit {
            PriceUnit::Free => 0.0,
            PriceUnit::Request => p * usage.requests.max(1) as f64,
            PriceUnit::OutputSecond => p * usage.output_seconds,
            PriceUnit::KiloCharacter => p * (usage.characters as f64 / 1000.0),
            PriceUnit::MegaToken => p * (usage.tokens as f64 / 1_000_000.0),
            PriceUnit::Image => p * usage.images.max(1) as f64,
            PriceUnit::GpuSecond => {
                let gpu = if usage.gpu_seconds > 0.0 {
                    usage.gpu_seconds
                } else {
                    usage.output_seconds * self.gpu_seconds_per_output_second.unwrap_or(10.0)
                };
                p * (gpu + self.cold_start_seconds.unwrap_or(0.0))
            }
        };
        let v = (raw.ceil() as i64).max(if self.unit == PriceUnit::Free { 0 } else { self.min_charge_micros });
        Money::new(v, self.currency.clone())
    }

    /// Coût réel pour une durée GPU mesurée (RunPod : exécution + démarrage).
    pub fn gpu_cost(&self, billed_ms: i64) -> Money {
        let secs = billed_ms as f64 / 1000.0;
        Money::new((self.price_micros as f64 * secs).ceil() as i64, self.currency.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_round_trip() {
        let m = Money::from_decimal(1.22, "usd");
        assert_eq!(m.micros, 1_220_000);
        assert_eq!(m.currency, "USD");
        assert!((m.as_decimal() - 1.22).abs() < 1e-9);
    }

    #[test]
    fn conversion_never_underestimates() {
        let m = Money::new(1_000_001, "USD");
        let eur = m.convert(0.92, "EUR");
        assert_eq!(eur.micros, 920_001);
        assert_eq!(eur.currency, "EUR");
        assert_eq!(m.convert(2.0, "USD").micros, 1_000_001);
    }

    #[test]
    fn estimate_by_unit() {
        let p = |unit, price| Pricing { unit, price_micros: price, ..Pricing::free() };
        let u = Usage { requests: 1, output_seconds: 20.0, characters: 2500, tokens: 500_000, images: 2, gpu_seconds: 0.0 };
        assert_eq!(p(PriceUnit::Request, 50_000).estimate(&u).micros, 50_000);
        assert_eq!(p(PriceUnit::OutputSecond, 100_000).estimate(&u).micros, 2_000_000);
        assert_eq!(p(PriceUnit::KiloCharacter, 300_000).estimate(&u).micros, 750_000);
        assert_eq!(p(PriceUnit::MegaToken, 2_000_000).estimate(&u).micros, 1_000_000);
        assert_eq!(p(PriceUnit::Image, 30_000).estimate(&u).micros, 60_000);
        assert_eq!(Pricing::free().estimate(&u).micros, 0);
    }

    #[test]
    fn gpu_second_estimate_includes_cold_start() {
        // A40 1,22 $/h = 338,89 µ$/s
        let p = Pricing {
            unit: PriceUnit::GpuSecond,
            price_micros: 339,
            gpu_seconds_per_output_second: Some(6.0),
            cold_start_seconds: Some(30.0),
            ..Pricing::free()
        };
        let u = Usage { output_seconds: 20.0, ..Default::default() };
        // (20*6 + 30) * 339 = 50 850
        assert_eq!(p.estimate(&u).micros, 50_850);
        assert_eq!(p.gpu_cost(10_000).micros, 3_390);
    }

    #[test]
    fn min_charge_applies() {
        let p = Pricing { unit: PriceUnit::OutputSecond, price_micros: 1, min_charge_micros: 10_000, ..Pricing::free() };
        assert_eq!(p.estimate(&Usage { output_seconds: 1.0, ..Default::default() }).micros, 10_000);
    }
}
