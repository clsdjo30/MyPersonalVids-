//! Studio de contenu (MC-01…MC-04, F12) : construction des consignes LLM et enregistrement
//! des scripts versionnés.

use crate::{Ctx, Result, ServiceError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use studio_domain::brief::{AdTemplate, Brief};
use uuid::Uuid;

pub const SYSTEM_PROMPT: &str = "Tu es un concepteur-rédacteur publicitaire francophone expert des formats courts (UGC, TikTok, Reels, Shorts, Facebook). \
Tu écris des scripts oraux naturels, rythmés, sans promesses mensongères ni allégations de santé non prouvées, sans faux témoignage présenté comme réel. \
Tu respectes strictement la durée cible (environ 2,5 mots par seconde). Tu réponds uniquement en JSON valide.";

#[derive(Debug, Clone, Default)]
pub struct BrandContext {
    pub name: String,
    pub tone: String,
    pub audience: String,
    pub guidelines: String,
}

pub async fn brand_context(ctx: &Ctx, owner: Uuid, project: Option<Uuid>) -> Result<Option<BrandContext>> {
    let Some(p) = project else { return Ok(None) };
    let r: Option<(String, String, String, String)> =
        sqlx::query_as("SELECT b.name, b.tone, b.audience, b.guidelines FROM projects p JOIN brands b ON b.id = p.brand_id WHERE p.id = $1 AND p.owner_id = $2")
            .bind(p)
            .bind(owner)
            .fetch_optional(&ctx.db)
            .await?;
    Ok(r.map(|(name, tone, audience, guidelines)| BrandContext { name, tone, audience, guidelines }))
}

fn brief_block(b: &Brief, brand: Option<&BrandContext>) -> String {
    let mut s = String::new();
    let line = |s: &mut String, k: &str, v: &str| {
        if !v.trim().is_empty() {
            s.push_str(&format!("- {k} : {}\n", v.trim()));
        }
    };
    if let Some(br) = brand {
        line(&mut s, "Marque", &br.name);
        line(&mut s, "Ton de marque", &br.tone);
        line(&mut s, "Charte", &br.guidelines);
        if b.audience.is_empty() {
            line(&mut s, "Audience", &br.audience);
        }
    }
    line(&mut s, "Marque (brief)", &b.brand);
    line(&mut s, "Produit", &b.product);
    line(&mut s, "Audience", &b.audience);
    line(&mut s, "Plateforme", b.platform.as_deref().unwrap_or("tiktok"));
    line(&mut s, "Ton", &b.tone);
    line(&mut s, "Angle", &b.angle);
    line(&mut s, "Accroche souhaitée", &b.hook);
    line(&mut s, "Bénéfices", &b.benefits.join(" ; "));
    line(&mut s, "Offre", &b.offer);
    line(&mut s, "Appel à l'action", &b.cta);
    line(&mut s, "Contraintes", &b.constraints);
    s.push_str(&format!("- Durée cible : {} s (~{} mots)\n- Langue : {}\n", b.duration_s.unwrap_or(30), b.target_words(), b.language));
    s
}

/// Consigne de génération de script structuré (F01, F10, F12, F15).
pub fn script_prompt(b: &Brief, brand: Option<&BrandContext>, variant_hint: Option<&str>) -> String {
    let template = b.template.as_deref().and_then(AdTemplate::parse).unwrap_or(AdTemplate::Ugc);
    let mut p = format!("Rédige un script publicitaire vidéo.\n\nBrief :\n{}\nStyle « {} » : {}\n", brief_block(b, brand), template.as_str(), template.style_guide());
    if b.affiliate || template.requires_affiliate_disclosure() {
        p.push_str("Obligatoire : mentionne clairement dès le début qu'il s'agit d'un lien affilié / d'une collaboration commerciale.\n");
    }
    if let Some(v) = variant_hint {
        p.push_str(&format!("Variante demandée : {v}\n"));
    }
    p.push_str(
        "\nRéponds en JSON : {\"title\": str, \"hook\": str (≤ 12 mots, 2 premières secondes), \"body\": str, \"cta\": str, \
\"scenes\": [{\"visual\": str, \"voiceover\": str, \"duration_s\": number, \"on_screen_text\": str}], \
\"caption\": str, \"hashtags\": [str], \"disclosure\": str}",
    );
    p
}

/// Consigne d'accroches multiples (MC-03).
pub fn hooks_prompt(b: &Brief, brand: Option<&BrandContext>, count: u32) -> String {
    format!(
        "Propose {count} accroches différentes (≤ 12 mots) pour une publicité vidéo, chacune avec un angle distinct (curiosité, problème, preuve sociale, chiffre, contre-intuitif…).\n\nBrief :\n{}\n\
Réponds en JSON : {{\"hooks\": [{{\"text\": str, \"angle\": str, \"platform_fit\": str}}]}}",
        brief_block(b, brand)
    )
}

/// Consigne libre (descriptions, scénarios, idées de calendrier).
pub fn content_prompt(kind: &str, b: &Brief, brand: Option<&BrandContext>, instructions: &str) -> String {
    let what = match kind {
        "description" => "une description produit pour la légende de la publication et une description longue pour la page produit",
        "scenario" => "un scénario de storytelling en 3 actes adapté à une vidéo courte",
        "calendar" => "un plan éditorial de 4 semaines (thèmes, accroches, formats, jours conseillés)",
        "strategy" => "une stratégie de communication synthétique (cibles, messages clés, piliers de contenu, KPI)",
        _ => "le contenu demandé",
    };
    format!("Rédige {what}.\n\nBrief :\n{}\nInstructions : {instructions}\nRéponds en JSON avec une structure claire et explicite.", brief_block(b, brand))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GeneratedScript {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub hook: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub cta: String,
    #[serde(default)]
    pub scenes: Value,
    #[serde(default)]
    pub caption: String,
    #[serde(default)]
    pub hashtags: Vec<String>,
    #[serde(default)]
    pub disclosure: String,
}

impl GeneratedScript {
    pub fn spoken_text(&self) -> String {
        [self.hook.trim(), self.body.trim(), self.cta.trim()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ")
    }
}

/// Garantit la divulgation d'affiliation (F15, SE-11) même si le modèle l'a omise.
pub fn enforce_disclosure(s: &mut GeneratedScript, affiliate: bool) {
    if !affiliate {
        return;
    }
    let all = format!("{} {} {}", s.hook, s.body, s.disclosure).to_lowercase();
    if !(all.contains("affili") || all.contains("partenariat") || all.contains("collaboration commerciale") || all.contains("#ad")) {
        s.body = format!("Lien affilié : je peux toucher une commission. {}", s.body);
    }
    if s.disclosure.trim().is_empty() {
        s.disclosure = "Lien affilié".into();
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ScriptRow {
    pub id: Uuid,
    pub project_id: Uuid,
    pub lineage_id: Uuid,
    pub version: i32,
    pub title: String,
    pub brief: Value,
    pub hook: String,
    pub body: String,
    pub cta: String,
    pub scenes: Value,
    pub language: String,
    pub platform: Option<String>,
    pub duration_s: Option<i32>,
    pub source: String,
    pub job_id: Option<Uuid>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

pub const SCRIPT_COLS: &str = "id, project_id, lineage_id, version, title, brief, hook, body, cta, scenes, language, platform, duration_s, source, job_id, created_at";

#[allow(clippy::too_many_arguments)]
pub async fn save_script(
    db: &sqlx::PgPool,
    owner: Uuid,
    project: Uuid,
    lineage: Option<Uuid>,
    s: &GeneratedScript,
    brief: &Brief,
    source: &str,
    job: Option<Uuid>,
) -> Result<ScriptRow> {
    let lineage = lineage.unwrap_or_else(Uuid::new_v4);
    let mut tx = db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1::text))").bind(lineage).execute(&mut *tx).await?;
    let (next,): (i32,) =
        sqlx::query_as("SELECT COALESCE(MAX(version), 0) + 1 FROM scripts WHERE lineage_id = $1 AND owner_id = $2").bind(lineage).bind(owner).fetch_one(&mut *tx).await?;
    let mut scenes = s.scenes.clone();
    if scenes.is_null() {
        scenes = json!([]);
    }
    let meta = json!({"caption": s.caption, "hashtags": s.hashtags, "disclosure": s.disclosure});
    let row = sqlx::query_as::<_, ScriptRow>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO scripts (owner_id, project_id, lineage_id, version, title, brief, hook, body, cta, scenes, language, platform, duration_s, source, job_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15) RETURNING {SCRIPT_COLS}"
    )))
    .bind(owner)
    .bind(project)
    .bind(lineage)
    .bind(next)
    .bind(if s.title.trim().is_empty() { "Script sans titre" } else { s.title.trim() })
    .bind(json!({"brief": brief, "meta": meta}))
    .bind(&s.hook)
    .bind(&s.body)
    .bind(&s.cta)
    .bind(scenes)
    .bind(&brief.language)
    .bind(&brief.platform)
    .bind(brief.duration_s.map(|d| d as i32))
    .bind(source)
    .bind(job)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(row)
}

pub async fn get_script(db: &sqlx::PgPool, owner: Uuid, id: Uuid) -> Result<ScriptRow> {
    sqlx::query_as::<_, ScriptRow>(sqlx::AssertSqlSafe(format!("SELECT {SCRIPT_COLS} FROM scripts WHERE id = $1 AND owner_id = $2")))
        .bind(id)
        .bind(owner)
        .fetch_optional(db)
        .await?
        .ok_or(ServiceError::NotFound("script"))
}

impl ScriptRow {
    pub fn spoken_text(&self) -> String {
        [self.hook.trim(), self.body.trim(), self.cta.trim()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_contains_brief_and_disclosure() {
        let b = Brief { product: "Sérum Iris".into(), audience: "femmes 30-45".into(), duration_s: Some(20), template: Some("affiliate".into()), ..Default::default() };
        let p = script_prompt(&b, Some(&BrandContext { name: "Iris Claire".into(), ..Default::default() }), None);
        assert!(p.contains("Sérum Iris"));
        assert!(p.contains("Iris Claire"));
        assert!(p.contains("~50 mots"));
        assert!(p.contains("lien affilié"));
    }

    #[test]
    fn disclosure_enforced() {
        let mut s = GeneratedScript { body: "Super produit".into(), ..Default::default() };
        enforce_disclosure(&mut s, true);
        assert!(s.body.starts_with("Lien affilié"));
        let mut s2 = GeneratedScript { body: "En partenariat avec X".into(), ..Default::default() };
        enforce_disclosure(&mut s2, true);
        assert_eq!(s2.body, "En partenariat avec X");
    }
}
