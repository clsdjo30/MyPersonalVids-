//! Couche fournisseurs IA (MIS §8, CDC02 §2-3, ADR-006).
//!
//! Chaque fournisseur implémente [`Provider`]. Le [`Registry`] les expose à l'orchestrateur
//! et applique un disjoncteur par fournisseur. Ajouter, remplacer ou désactiver un
//! fournisseur ne touche ni la logique métier ni les autres adaptateurs.

pub mod adapters;
pub mod error;
pub mod http;
pub mod media;
pub mod types;

pub use error::{ErrorKind, ProviderError};
pub use types::*;

use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use studio_domain::Capability;
use studio_domain::capability::{Maturity, ProviderKind};
use studio_domain::money::Money;

/// Contrat unique (API-04) : capabilities, estimate, submit, status, cancel, fetch_result,
/// actual_cost.
#[async_trait]
pub trait Provider: Send + Sync {
    fn id(&self) -> &str;
    fn kind(&self) -> ProviderKind;
    /// Maturité *du code* : un adaptateur réel est au mieux `Integrated` tant qu'aucun appel
    /// réel n'a été validé (la validation est consignée en base, pas dans le code).
    fn maturity(&self) -> Maturity;
    fn capabilities(&self) -> &[Capability];

    fn supports(&self, cap: Capability) -> bool {
        self.capabilities().contains(&cap)
    }

    /// La clé ou l'URL nécessaire est présente.
    fn is_configured(&self) -> bool {
        true
    }

    /// Estimation avant exécution (prudente).
    fn estimate(&self, req: &GenRequest) -> Money {
        req.model.pricing.estimate(&req.planned_usage())
    }

    async fn submit(&self, req: &GenRequest) -> Result<Submitted, ProviderError>;

    async fn status(&self, req: &GenRequest, provider_job_id: &str) -> Result<RemoteStatus, ProviderError>;

    /// Annulation si supportée ; `Ok(false)` si le fournisseur ne la propose pas.
    async fn cancel(&self, _req: &GenRequest, _provider_job_id: &str) -> Result<bool, ProviderError> {
        Ok(false)
    }

    /// Transforme la charge utile terminée en sorties normalisées.
    async fn fetch_result(&self, req: &GenRequest, payload: serde_json::Value) -> Result<ProviderOutput, ProviderError>;

    /// Coût réel (ou calculé, à confirmer) d'une exécution terminée.
    fn actual_cost(&self, req: &GenRequest, output: &ProviderOutput) -> CostReport {
        let pricing = &req.model.pricing;
        if let Some(ms) = output.billed_ms
            && pricing.unit == studio_domain::money::PriceUnit::GpuSecond
        {
            return CostReport { amount: pricing.gpu_cost(ms), confirmed: false, gpu_ms: Some(ms) };
        }
        let usage = output.usage.clone().unwrap_or_else(|| req.planned_usage());
        CostReport { amount: pricing.estimate(&usage), confirmed: false, gpu_ms: output.billed_ms }
    }

    /// En-tête `Authorization` à joindre au téléchargement d'une sortie hébergée par le
    /// fournisseur (uniquement pour ses propres domaines : jamais de fuite de jeton).
    fn download_auth(&self, _url: &str) -> Option<String> {
        None
    }

    /// Vérification légère de disponibilité (aucune dépense).
    async fn health(&self) -> Result<(), ProviderError> {
        if self.is_configured() { Ok(()) } else { Err(ProviderError::not_configured(format!("{} non configuré", self.id()))) }
    }
}

// ---------------------------------------------------------------- disjoncteur

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CircuitState {
    Closed,
    Open,
    HalfOpen,
}

#[derive(Debug)]
struct Circuit {
    failures: u32,
    opened_at: Option<Instant>,
}

/// Disjoncteur simple : `threshold` échecs consécutifs ouvrent le circuit pendant `cooldown`,
/// puis un essai est autorisé (semi-ouvert).
#[derive(Debug)]
pub struct CircuitBreaker {
    threshold: u32,
    cooldown: Duration,
    state: Mutex<HashMap<String, Circuit>>,
}

impl CircuitBreaker {
    pub fn new(threshold: u32, cooldown: Duration) -> Self {
        Self { threshold, cooldown, state: Mutex::new(HashMap::new()) }
    }

    pub fn state(&self, provider: &str) -> CircuitState {
        let map = self.state.lock().expect("verrou disjoncteur");
        match map.get(provider) {
            Some(Circuit { opened_at: Some(t), .. }) if t.elapsed() < self.cooldown => CircuitState::Open,
            Some(Circuit { opened_at: Some(_), .. }) => CircuitState::HalfOpen,
            _ => CircuitState::Closed,
        }
    }

    pub fn allows(&self, provider: &str) -> bool {
        self.state(provider) != CircuitState::Open
    }

    pub fn record_success(&self, provider: &str) {
        self.state.lock().expect("verrou disjoncteur").remove(provider);
    }

    pub fn record_failure(&self, provider: &str) {
        let mut map = self.state.lock().expect("verrou disjoncteur");
        let c = map.entry(provider.to_owned()).or_insert(Circuit { failures: 0, opened_at: None });
        c.failures += 1;
        if c.failures >= self.threshold {
            c.opened_at = Some(Instant::now());
        }
    }
}

// ---------------------------------------------------------------- registre

#[derive(Clone)]
pub struct Registry {
    providers: Arc<HashMap<String, Arc<dyn Provider>>>,
    pub circuit: Arc<CircuitBreaker>,
}

impl Registry {
    pub fn new(list: Vec<Arc<dyn Provider>>) -> Self {
        let providers = list.into_iter().map(|p| (p.id().to_owned(), p)).collect();
        Self { providers: Arc::new(providers), circuit: Arc::new(CircuitBreaker::new(5, Duration::from_secs(120))) }
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn Provider>> {
        self.providers.get(id).cloned()
    }

    pub fn ids(&self) -> Vec<String> {
        let mut v: Vec<String> = self.providers.keys().cloned().collect();
        v.sort();
        v
    }

    pub fn all(&self) -> Vec<Arc<dyn Provider>> {
        let mut v: Vec<_> = self.providers.values().cloned().collect();
        v.sort_by(|a, b| a.id().cmp(b.id()));
        v
    }

    /// Un fournisseur est utilisable s'il est connu, configuré et que son circuit n'est pas
    /// ouvert.
    pub fn usable(&self, id: &str) -> bool {
        self.get(id).is_some_and(|p| p.is_configured()) && self.circuit.allows(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circuit_opens_and_half_opens() {
        let cb = CircuitBreaker::new(2, Duration::from_millis(30));
        assert!(cb.allows("x"));
        cb.record_failure("x");
        assert_eq!(cb.state("x"), CircuitState::Closed);
        cb.record_failure("x");
        assert_eq!(cb.state("x"), CircuitState::Open);
        assert!(!cb.allows("x"));
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(cb.state("x"), CircuitState::HalfOpen);
        cb.record_success("x");
        assert_eq!(cb.state("x"), CircuitState::Closed);
        assert!(cb.allows("y"));
    }
}
