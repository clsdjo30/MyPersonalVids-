use crate::capability::Capability;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// États d'un job (CDC02 §2), plus `awaiting_confirmation` pour les dépenses au-delà du
/// seuil de confirmation (MIS §11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    AwaitingConfirmation,
    Queued,
    Running,
    WaitingProvider,
    Succeeded,
    Failed,
    Canceled,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AwaitingConfirmation => "awaiting_confirmation",
            Self::Queued => "queued",
            Self::Running => "running",
            Self::WaitingProvider => "waiting_provider",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Canceled)
    }

    /// Transitions autorisées : toute autre transition est un bug.
    pub fn can_transition_to(self, next: JobStatus) -> bool {
        use JobStatus::*;
        matches!(
            (self, next),
            (AwaitingConfirmation, Queued | Canceled)
                | (Queued, Running | Canceled | Failed)
                | (Running, WaitingProvider | Succeeded | Failed | Canceled | Queued)
                | (WaitingProvider, Running | Succeeded | Failed | Canceled | Queued)
        )
    }
}

impl fmt::Display for JobStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for JobStatus {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        use JobStatus::*;
        Ok(match s {
            "awaiting_confirmation" => AwaitingConfirmation,
            "queued" => Queued,
            "running" => Running,
            "waiting_provider" => WaitingProvider,
            "succeeded" => Succeeded,
            "failed" => Failed,
            "canceled" => Canceled,
            other => return Err(format!("statut inconnu : {other}")),
        })
    }
}

/// Types de jobs. Les jobs « IA » passent par l'orchestrateur ; `Render` va au worker FFmpeg ;
/// `Pipeline` et `Benchmark` sont des jobs parents qui créent des sous-jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    ScriptGenerate,
    HooksGenerate,
    ContentGenerate,
    Translate,
    ImageGenerate,
    ActorImage,
    Tts,
    VoiceClone,
    LipSync,
    TalkingAvatar,
    ImageToVideo,
    TextToVideo,
    ProductVideo,
    Transcribe,
    Upscale,
    RemoveBackground,
    Music,
    SoundEffect,
    QualityJudge,
    Render,
    Pipeline,
    Benchmark,
    Publish,
    Maintenance,
}

/// File de traitement d'un job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Queue {
    Ai,
    Render,
    System,
}

impl Queue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ai => "ai",
            Self::Render => "render",
            Self::System => "system",
        }
    }
}

impl JobKind {
    pub const ALL: [JobKind; 24] = [
        Self::ScriptGenerate,
        Self::HooksGenerate,
        Self::ContentGenerate,
        Self::Translate,
        Self::ImageGenerate,
        Self::ActorImage,
        Self::Tts,
        Self::VoiceClone,
        Self::LipSync,
        Self::TalkingAvatar,
        Self::ImageToVideo,
        Self::TextToVideo,
        Self::ProductVideo,
        Self::Transcribe,
        Self::Upscale,
        Self::RemoveBackground,
        Self::Music,
        Self::SoundEffect,
        Self::QualityJudge,
        Self::Render,
        Self::Pipeline,
        Self::Benchmark,
        Self::Publish,
        Self::Maintenance,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ScriptGenerate => "script_generate",
            Self::HooksGenerate => "hooks_generate",
            Self::ContentGenerate => "content_generate",
            Self::Translate => "translate",
            Self::ImageGenerate => "image_generate",
            Self::ActorImage => "actor_image",
            Self::Tts => "tts",
            Self::VoiceClone => "voice_clone",
            Self::LipSync => "lip_sync",
            Self::TalkingAvatar => "talking_avatar",
            Self::ImageToVideo => "image_to_video",
            Self::TextToVideo => "text_to_video",
            Self::ProductVideo => "product_video",
            Self::Transcribe => "transcribe",
            Self::Upscale => "upscale",
            Self::RemoveBackground => "remove_background",
            Self::Music => "music",
            Self::SoundEffect => "sound_effect",
            Self::QualityJudge => "quality_judge",
            Self::Render => "render",
            Self::Pipeline => "pipeline",
            Self::Benchmark => "benchmark",
            Self::Publish => "publish",
            Self::Maintenance => "maintenance",
        }
    }

    /// Capacité requise pour les jobs exécutés par un fournisseur IA.
    pub fn capability(self) -> Option<Capability> {
        use Capability as C;
        Some(match self {
            Self::ScriptGenerate | Self::HooksGenerate | Self::ContentGenerate => C::TextGeneration,
            Self::Translate => C::Translation,
            Self::ImageGenerate => C::ImageGeneration,
            Self::ActorImage => C::ImageEdit,
            Self::Tts => C::TextToSpeech,
            Self::VoiceClone => C::VoiceClone,
            Self::LipSync => C::LipSync,
            Self::TalkingAvatar => C::TalkingAvatar,
            Self::ImageToVideo | Self::ProductVideo => C::ImageToVideo,
            Self::TextToVideo => C::TextToVideo,
            Self::Transcribe => C::Transcription,
            Self::Upscale => C::Upscale,
            Self::RemoveBackground => C::BackgroundRemoval,
            Self::Music => C::Music,
            Self::SoundEffect => C::SoundEffects,
            Self::QualityJudge => C::QualityJudge,
            Self::Render | Self::Pipeline | Self::Benchmark | Self::Publish | Self::Maintenance => return None,
        })
    }

    pub fn queue(self) -> Queue {
        match self {
            Self::Render => Queue::Render,
            Self::Pipeline | Self::Benchmark | Self::Publish | Self::Maintenance => Queue::System,
            _ => Queue::Ai,
        }
    }

    /// Type de production utilisé pour la ventilation des coûts (MIS §11).
    pub fn production_type(self) -> &'static str {
        match self {
            Self::ScriptGenerate | Self::HooksGenerate | Self::ContentGenerate | Self::Translate | Self::QualityJudge => "text",
            Self::ImageGenerate | Self::ActorImage | Self::Upscale | Self::RemoveBackground => "image",
            Self::Tts | Self::VoiceClone | Self::Music | Self::SoundEffect | Self::Transcribe => "audio",
            Self::LipSync | Self::TalkingAvatar => "avatar_video",
            Self::ImageToVideo | Self::TextToVideo | Self::ProductVideo => "video",
            Self::Render => "render",
            Self::Pipeline | Self::Benchmark | Self::Publish | Self::Maintenance => "system",
        }
    }
}

impl fmt::Display for JobKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for JobKind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|k| k.as_str() == s)
            .ok_or_else(|| format!("type de job inconnu : {s}"))
    }
}

/// Politique de relance bornée avec backoff exponentiel et gigue (CDC02 §2).
#[derive(Debug, Clone, Copy)]
pub struct RetryPolicy {
    pub base_ms: u64,
    pub max_ms: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self { base_ms: 2_000, max_ms: 120_000 }
    }
}

impl RetryPolicy {
    /// Délai avant la tentative `attempt` (1 = première relance). `jitter` ∈ [0,1).
    pub fn delay_ms(&self, attempt: u32, jitter: f64) -> u64 {
        let exp = self.base_ms.saturating_mul(1u64 << attempt.saturating_sub(1).min(16));
        let capped = exp.min(self.max_ms);
        // gigue « égale » : moitié fixe + moitié aléatoire
        capped / 2 + ((capped / 2) as f64 * jitter.clamp(0.0, 1.0)) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transitions() {
        use JobStatus::*;
        assert!(Queued.can_transition_to(Running));
        assert!(Running.can_transition_to(WaitingProvider));
        assert!(WaitingProvider.can_transition_to(Succeeded));
        assert!(AwaitingConfirmation.can_transition_to(Queued));
        assert!(!Succeeded.can_transition_to(Running));
        assert!(!Canceled.can_transition_to(Queued));
        assert!(!AwaitingConfirmation.can_transition_to(Running));
        for s in [Succeeded, Failed, Canceled] {
            assert!(s.is_terminal());
        }
    }

    #[test]
    fn kinds_round_trip_and_route() {
        for k in JobKind::ALL {
            assert_eq!(k.as_str().parse::<JobKind>().unwrap(), k);
            match k.queue() {
                Queue::Ai => assert!(k.capability().is_some(), "{k} doit avoir une capacité"),
                _ => assert!(k.capability().is_none()),
            }
        }
    }

    #[test]
    fn backoff_is_bounded_and_grows() {
        let p = RetryPolicy::default();
        assert_eq!(p.delay_ms(1, 0.0), 1_000);
        assert_eq!(p.delay_ms(2, 0.0), 2_000);
        assert!(p.delay_ms(3, 1.0) <= 8_000);
        assert!(p.delay_ms(40, 1.0) <= p.max_ms);
    }
}
