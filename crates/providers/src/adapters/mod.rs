//! Adaptateurs : un module par fournisseur, aucune dépendance croisée hors `common`.

pub mod common;
pub mod elevenlabs;
pub mod fal;
pub mod heygen;
pub mod local;
pub mod mock;
pub mod openai;
pub mod replicate;
pub mod runpod;
