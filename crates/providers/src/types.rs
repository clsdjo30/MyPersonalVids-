//! Types du contrat fournisseur (API-04). Aucun type propre à un fournisseur ne sort de
//! ce crate : la logique métier ne voit que ces structures.

use bytes::Bytes;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use studio_domain::money::{Money, Pricing, Usage};
use studio_domain::{Capability, JobKind};
use uuid::Uuid;

/// Description d'un modèle du catalogue telle que transmise à l'adaptateur.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelSpec {
    pub id: Uuid,
    pub provider_id: String,
    pub slug: String,
    pub version: String,
    /// Identifiant côté fournisseur (nom de modèle, id d'endpoint RunPod, chemin fal…).
    pub remote_id: String,
    pub pricing: Pricing,
    /// Paramètres par défaut (fusionnés avec ceux de la requête) et options d'adaptateur
    /// (ex. `field_map` pour renommer les champs d'entrée d'un modèle fal/Replicate).
    #[serde(default)]
    pub params: serde_json::Value,
}

/// Média d'entrée : URL accessible par le fournisseur (pré-signée) et/ou chemin local pour
/// les traitements locaux.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaRef {
    pub asset_id: Option<Uuid>,
    pub url: Option<String>,
    #[serde(skip)]
    pub local_path: Option<PathBuf>,
    pub mime: Option<String>,
    pub duration_ms: Option<u64>,
}

/// Entrée normalisée d'une génération. Champs facultatifs : chaque capacité utilise ceux qui
/// la concernent ; les adaptateurs refusent les requêtes incomplètes (`InvalidRequest`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GenInput {
    pub system: Option<String>,
    pub prompt: Option<String>,
    pub negative_prompt: Option<String>,
    /// Texte à dire (TTS), à traduire ou à transcrire.
    pub text: Option<String>,
    pub language: Option<String>,
    pub target_language: Option<String>,
    pub voice_id: Option<String>,
    pub speed: Option<f32>,
    pub emotion: Option<String>,
    pub stability: Option<f32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub aspect: Option<String>,
    pub duration_s: Option<f32>,
    pub seed: Option<i64>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    /// Exiger une réponse JSON (génération de scripts structurés).
    #[serde(default)]
    pub json_output: bool,
    pub scale: Option<u32>,
    pub image: Option<MediaRef>,
    pub audio: Option<MediaRef>,
    pub video: Option<MediaRef>,
    #[serde(default)]
    pub references: Vec<MediaRef>,
    /// Paramètres libres transmis tels quels (après fusion avec `ModelSpec::params`).
    #[serde(default)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Destination pré-signée pour les sorties (workers RunPod : PUT direct vers le stockage).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadTarget {
    pub key: String,
    pub put_url: String,
    pub mime: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenRequest {
    pub job_id: Uuid,
    pub attempt: u32,
    pub kind: JobKind,
    pub capability: Capability,
    pub model: ModelSpec,
    pub input: GenInput,
    #[serde(default)]
    pub upload_targets: Vec<UploadTarget>,
    /// Clé d'idempotence envoyée aux fournisseurs qui la supportent.
    pub idempotency_key: String,
}

impl GenRequest {
    /// Usage prévisionnel pour l'estimation du coût.
    pub fn planned_usage(&self) -> Usage {
        let i = &self.input;
        let text_len = i.text.as_deref().or(i.prompt.as_deref()).map(|t| t.chars().count()).unwrap_or(0) as u64;
        let output_seconds = match self.capability {
            Capability::TextToSpeech | Capability::VoiceClone => (text_len as f64 / 15.0).max(1.0),
            Capability::LipSync | Capability::TalkingAvatar | Capability::Transcription => {
                i.audio.as_ref().and_then(|a| a.duration_ms).map(|ms| ms as f64 / 1000.0).or(i.duration_s.map(f64::from)).unwrap_or(15.0)
            }
            Capability::Upscale | Capability::BackgroundRemoval => {
                i.video.as_ref().and_then(|v| v.duration_ms).map(|ms| ms as f64 / 1000.0).unwrap_or(0.0)
            }
            _ => i.duration_s.map(f64::from).unwrap_or(5.0),
        };
        Usage {
            requests: 1,
            output_seconds,
            characters: text_len,
            tokens: (text_len / 3 + u64::from(i.max_tokens.unwrap_or(1200))).max(1),
            images: 1,
            gpu_seconds: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactKind {
    Image,
    Video,
    Audio,
    Subtitle,
    Document,
}

impl ArtifactKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Subtitle => "subtitle",
            Self::Document => "document",
        }
    }
}

#[derive(Debug, Clone)]
pub enum ArtifactData {
    Bytes(Bytes),
    /// URL distante (validée anti-SSRF avant téléchargement).
    Url(String),
    /// Fichier local temporaire.
    File(PathBuf),
    /// Déjà déposé dans le stockage privé par le worker (clé pré-signée).
    StoredKey(String),
}

#[derive(Debug, Clone)]
pub struct Artifact {
    pub kind: ArtifactKind,
    pub mime: String,
    pub data: ArtifactData,
    pub name: Option<String>,
}

/// Segment horodaté (transcription, sous-titres).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Segment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct ProviderOutput {
    pub text: Option<String>,
    pub json: Option<serde_json::Value>,
    pub segments: Vec<Segment>,
    pub artifacts: Vec<Artifact>,
    /// Usage réellement mesuré (jetons, caractères, secondes GPU…).
    pub usage: Option<Usage>,
    pub billed_ms: Option<i64>,
    /// Métadonnées de traçabilité (seed effective, version exacte, ids distants…).
    pub meta: serde_json::Map<String, serde_json::Value>,
}

/// Résultat d'une soumission.
#[derive(Debug)]
pub enum Submitted {
    /// Le fournisseur a répondu de façon synchrone.
    Completed(ProviderOutput),
    /// Travail asynchrone : à suivre par `status`.
    Pending { provider_job_id: String },
}

#[derive(Debug)]
pub enum RemoteStatus {
    Pending { progress: Option<u8>, detail: Option<String> },
    /// Terminé : charge utile brute à passer à `fetch_result`.
    Completed(serde_json::Value),
    Failed(crate::ProviderError),
    Canceled,
}

/// Coût réel ou à confirmer.
#[derive(Debug, Clone)]
pub struct CostReport {
    pub amount: Money,
    /// `true` si le montant est confirmé par le fournisseur (facturation exacte) ; `false` si
    /// calculé localement (à rapprocher des factures, statut `pending_confirmation`).
    pub confirmed: bool,
    pub gpu_ms: Option<i64>,
}
