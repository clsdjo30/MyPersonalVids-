use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Capacité technique offerte par un modèle. Un même modèle peut en offrir plusieurs et
/// une fonctionnalité Arcads (F01…F16) combine souvent plusieurs capacités.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// Scripts, accroches, descriptions (LLM).
    TextGeneration,
    /// Évaluation automatique d'une sortie (LLM/VLM juge).
    QualityJudge,
    ImageGeneration,
    /// Édition d'image avec références (cohérence de personnage, produit).
    ImageEdit,
    TextToSpeech,
    VoiceClone,
    LipSync,
    TalkingAvatar,
    ImageToVideo,
    TextToVideo,
    Transcription,
    Translation,
    Upscale,
    BackgroundRemoval,
    Music,
    SoundEffects,
}

impl Capability {
    pub const ALL: [Capability; 16] = [
        Self::TextGeneration,
        Self::QualityJudge,
        Self::ImageGeneration,
        Self::ImageEdit,
        Self::TextToSpeech,
        Self::VoiceClone,
        Self::LipSync,
        Self::TalkingAvatar,
        Self::ImageToVideo,
        Self::TextToVideo,
        Self::Transcription,
        Self::Translation,
        Self::Upscale,
        Self::BackgroundRemoval,
        Self::Music,
        Self::SoundEffects,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TextGeneration => "text_generation",
            Self::QualityJudge => "quality_judge",
            Self::ImageGeneration => "image_generation",
            Self::ImageEdit => "image_edit",
            Self::TextToSpeech => "text_to_speech",
            Self::VoiceClone => "voice_clone",
            Self::LipSync => "lip_sync",
            Self::TalkingAvatar => "talking_avatar",
            Self::ImageToVideo => "image_to_video",
            Self::TextToVideo => "text_to_video",
            Self::Transcription => "transcription",
            Self::Translation => "translation",
            Self::Upscale => "upscale",
            Self::BackgroundRemoval => "background_removal",
            Self::Music => "music",
            Self::SoundEffects => "sound_effects",
        }
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, thiserror::Error)]
#[error("capacité inconnue : {0}")]
pub struct UnknownCapability(pub String);

impl FromStr for Capability {
    type Err = UnknownCapability;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|c| c.as_str() == s)
            .ok_or_else(|| UnknownCapability(s.to_owned()))
    }
}

/// Maturité d'un fournisseur (ADR-006). Une intégration n'est jamais considérée comme
/// fonctionnelle sur la seule base d'une simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Maturity {
    Simulated,
    Integrated,
    Validated,
}

impl Maturity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Simulated => "simulated",
            Self::Integrated => "integrated",
            Self::Validated => "validated",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Local,
    Runpod,
    Commercial,
    Mock,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_all_capabilities() {
        for c in Capability::ALL {
            assert_eq!(c.as_str().parse::<Capability>().unwrap(), c);
            let json = serde_json::to_string(&c).unwrap();
            assert_eq!(json, format!("\"{}\"", c.as_str()));
        }
        assert!("nope".parse::<Capability>().is_err());
    }
}
