//! Domaine du studio : types et règles métier purs, sans entrée/sortie.
//!
//! Ce crate ne dépend d'aucun fournisseur, d'aucune base de données ni d'aucun framework
//! web : il peut être testé intégralement en isolation.

pub mod brief;
pub mod budget;
pub mod capability;
pub mod job;
pub mod money;
pub mod scoring;
pub mod selection;
pub mod timeline;

pub use capability::Capability;
pub use job::{JobKind, JobStatus};
pub use money::Money;
