//! Brief publicitaire, plateformes et gabarits (MC-01, MAD-01, FMT-01).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Tiktok,
    InstagramReels,
    InstagramFeed,
    FacebookFeed,
    FacebookReels,
    FacebookStories,
    YoutubeShorts,
    Youtube,
    Generic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormatPreset {
    pub aspect: &'static str,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub min_s: u32,
    pub max_s: u32,
    /// Zone de sécurité haute/basse en pixels (interfaces des applis).
    pub safe_top: u32,
    pub safe_bottom: u32,
}

impl Platform {
    pub const ALL: [Platform; 9] = [
        Self::Tiktok,
        Self::InstagramReels,
        Self::InstagramFeed,
        Self::FacebookFeed,
        Self::FacebookReels,
        Self::FacebookStories,
        Self::YoutubeShorts,
        Self::Youtube,
        Self::Generic,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tiktok => "tiktok",
            Self::InstagramReels => "instagram_reels",
            Self::InstagramFeed => "instagram_feed",
            Self::FacebookFeed => "facebook_feed",
            Self::FacebookReels => "facebook_reels",
            Self::FacebookStories => "facebook_stories",
            Self::YoutubeShorts => "youtube_shorts",
            Self::Youtube => "youtube",
            Self::Generic => "generic",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == s)
    }

    /// Préréglages : 9:16 1080×1920 par défaut (CDC01 §5), 1:1 et 16:9 en option.
    pub fn preset(self) -> FormatPreset {
        const V: FormatPreset = FormatPreset { aspect: "9:16", width: 1080, height: 1920, fps: 30, min_s: 5, max_s: 60, safe_top: 220, safe_bottom: 420 };
        match self {
            Self::Tiktok => V,
            Self::InstagramReels | Self::FacebookReels | Self::FacebookStories => FormatPreset { max_s: 90, ..V },
            Self::YoutubeShorts => FormatPreset { safe_bottom: 360, ..V },
            Self::InstagramFeed | Self::FacebookFeed => FormatPreset { aspect: "1:1", width: 1080, height: 1080, fps: 30, min_s: 5, max_s: 60, safe_top: 0, safe_bottom: 0 },
            Self::Youtube => FormatPreset { aspect: "16:9", width: 1920, height: 1080, fps: 30, min_s: 5, max_s: 600, safe_top: 0, safe_bottom: 0 },
            Self::Generic => V,
        }
    }
}

/// Résolution d'un ratio demandé.
pub fn dimensions_for_aspect(aspect: &str) -> Option<(u32, u32)> {
    Some(match aspect {
        "9:16" => (1080, 1920),
        "1:1" => (1080, 1080),
        "16:9" => (1920, 1080),
        "4:5" => (1080, 1350),
        _ => return None,
    })
}

/// Gabarits publicitaires (Studio publicitaire, F01, F04, F05, F11, F15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum AdTemplate {
    Ugc,
    FacebookFeed,
    Tiktok,
    InstagramReels,
    YoutubeShorts,
    Affiliate,
    ProductShowcase,
}

impl AdTemplate {
    pub const ALL: [AdTemplate; 7] = [Self::Ugc, Self::FacebookFeed, Self::Tiktok, Self::InstagramReels, Self::YoutubeShorts, Self::Affiliate, Self::ProductShowcase];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ugc => "ugc",
            Self::FacebookFeed => "facebook_feed",
            Self::Tiktok => "tiktok",
            Self::InstagramReels => "instagram_reels",
            Self::YoutubeShorts => "youtube_shorts",
            Self::Affiliate => "affiliate",
            Self::ProductShowcase => "product_showcase",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.as_str() == s)
    }

    pub fn platform(self) -> Platform {
        match self {
            Self::Ugc | Self::Tiktok | Self::Affiliate | Self::ProductShowcase => Platform::Tiktok,
            Self::FacebookFeed => Platform::FacebookFeed,
            Self::InstagramReels => Platform::InstagramReels,
            Self::YoutubeShorts => Platform::YoutubeShorts,
        }
    }

    /// Consignes de style injectées dans la génération de script.
    pub fn style_guide(self) -> &'static str {
        match self {
            Self::Ugc => {
                "Vidéo face caméra, style créateur authentique, tutoiement possible, phrases courtes, accroche dans les 2 premières secondes, témoignage d'usage réaliste sans fausse promesse."
            }
            Self::FacebookFeed => "Format carré lisible sans le son, bénéfice principal dès le début, sous-titres indispensables, CTA explicite.",
            Self::Tiktok => "Vertical, rythme rapide, accroche visuelle et verbale immédiate, ton natif TikTok, CTA final court.",
            Self::InstagramReels => "Vertical esthétique, rythme dynamique, texte à l'écran, CTA vers le profil ou le lien.",
            Self::YoutubeShorts => "Vertical, narration claire, boucle possible, CTA d'abonnement ou de lien.",
            Self::Affiliate => "Recommandation sincère, divulgation explicite du lien affilié dès le début (#ad / lien affilié), bénéfices vérifiables, CTA vers le lien.",
            Self::ProductShowcase => "Mise en valeur du produit : gros plans, usage, bénéfices concrets, prix ou offre si fournis.",
        }
    }

    pub fn requires_affiliate_disclosure(self) -> bool {
        matches!(self, Self::Affiliate)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Brief {
    #[serde(default)]
    pub brand: String,
    #[serde(default)]
    pub product: String,
    #[serde(default)]
    pub audience: String,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub duration_s: Option<u32>,
    #[serde(default)]
    pub tone: String,
    #[serde(default)]
    pub hook: String,
    #[serde(default)]
    pub benefits: Vec<String>,
    #[serde(default)]
    pub cta: String,
    #[serde(default)]
    pub offer: String,
    #[serde(default)]
    pub angle: String,
    #[serde(default = "default_lang")]
    pub language: String,
    #[serde(default)]
    pub constraints: String,
    #[serde(default)]
    pub affiliate: bool,
}

fn default_lang() -> String {
    "fr".into()
}

impl Brief {
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut errs = Vec::new();
        if self.product.trim().is_empty() && self.brand.trim().is_empty() {
            errs.push("indiquer au moins une marque ou un produit".into());
        }
        if let Some(d) = self.duration_s
            && !(5..=180).contains(&d)
        {
            errs.push("durée entre 5 et 180 secondes".into());
        }
        if let Some(p) = &self.platform
            && Platform::parse(p).is_none()
        {
            errs.push(format!("plateforme inconnue : {p}"));
        }
        if let Some(t) = &self.template
            && AdTemplate::parse(t).is_none()
        {
            errs.push(format!("gabarit inconnu : {t}"));
        }
        if errs.is_empty() { Ok(()) } else { Err(errs) }
    }

    /// Nombre de mots cible pour une voix française (~2,5 mots/s).
    pub fn target_words(&self) -> u32 {
        (self.duration_s.unwrap_or(30) as f64 * 2.5).round() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets() {
        assert_eq!(Platform::Tiktok.preset().width, 1080);
        assert_eq!(Platform::Tiktok.preset().height, 1920);
        assert_eq!(Platform::FacebookFeed.preset().aspect, "1:1");
        assert_eq!(Platform::Youtube.preset().aspect, "16:9");
        for p in Platform::ALL {
            assert_eq!(Platform::parse(p.as_str()), Some(p));
        }
        assert_eq!(dimensions_for_aspect("4:5"), Some((1080, 1350)));
    }

    #[test]
    fn brief_validation() {
        assert!(Brief::default().validate().is_err());
        let b = Brief { product: "Sérum".into(), duration_s: Some(30), platform: Some("tiktok".into()), ..Default::default() };
        assert!(b.validate().is_ok());
        assert_eq!(b.target_words(), 75);
        let b = Brief { product: "x".into(), platform: Some("myspace".into()), ..Default::default() };
        assert!(b.validate().is_err());
    }

    #[test]
    fn affiliate_requires_disclosure() {
        assert!(AdTemplate::Affiliate.requires_affiliate_disclosure());
        assert!(!AdTemplate::Ugc.requires_affiliate_disclosure());
    }
}
