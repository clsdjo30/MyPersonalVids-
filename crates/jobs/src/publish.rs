//! Publication (AU-03, AU-06, ADR-011) : jamais automatique par défaut.
//!
//! Une publication ne part qu'après approbation humaine (droits vérifiés, divulgations).
//! Les connecteurs de réseaux sociaux passent uniquement par les API officielles ; tant
//! qu'aucun accès n'est fourni, le seul connecteur actif est l'export manuel (fichier +
//! légende), qui marque la publication `exported`.

use crate::repo::{self, JobRow};
use crate::{Ctx, Result, ServiceError};
use async_trait::async_trait;
use serde_json::{Value, json};
use studio_domain::JobStatus;
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct PublicationRow {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub variant_id: Option<Uuid>,
    pub render_id: Option<Uuid>,
    pub calendar_entry_id: Option<Uuid>,
    pub platform: String,
    pub caption: String,
    pub ai_disclosure: bool,
    pub affiliate_disclosure: bool,
    pub rights_checked: bool,
    pub status: String,
    pub scheduled_at: Option<chrono::DateTime<chrono::Utc>>,
    pub approved_at: Option<chrono::DateTime<chrono::Utc>>,
    pub published_at: Option<chrono::DateTime<chrono::Utc>>,
    pub external_id: Option<String>,
    pub external_url: Option<String>,
    pub error: Option<Value>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

pub const PUB_COLS: &str = "id, owner_id, variant_id, render_id, calendar_entry_id, platform, caption, ai_disclosure, affiliate_disclosure, rights_checked, status, scheduled_at, approved_at, published_at, external_id, external_url, error, created_at";

/// Connecteur de plateforme (API officielle).
#[async_trait]
pub trait Connector: Send + Sync {
    fn platform(&self) -> &str;
    fn is_configured(&self) -> bool;
    async fn publish(&self, p: &PublicationRow, video: &std::path::Path) -> Result<(String, Option<String>)>;
}

/// Connecteurs disponibles : aucun réseau social n'est configuré sans accès API fournis par
/// l'utilisateur (voir docs/SOCIAL_PUBLISHING.md).
pub fn connector(_platform: &str) -> Option<Box<dyn Connector>> {
    None
}

pub async fn get(db: &sqlx::PgPool, owner: Uuid, id: Uuid) -> Result<PublicationRow> {
    sqlx::query_as::<_, PublicationRow>(sqlx::AssertSqlSafe(format!("SELECT {PUB_COLS} FROM publications WHERE id = $1 AND owner_id = $2")))
        .bind(id)
        .bind(owner)
        .fetch_optional(db)
        .await?
        .ok_or(ServiceError::NotFound("publication"))
}

/// Approbation humaine : exige la vérification des droits et la divulgation d'affiliation
/// si la variante est affiliée (SE-11).
pub async fn approve(ctx: &Ctx, owner: Uuid, id: Uuid, rights_checked: bool) -> Result<PublicationRow> {
    let p = get(&ctx.db, owner, id).await?;
    if p.status != "draft" {
        return Err(ServiceError::Conflict(format!("publication au statut {}", p.status)));
    }
    if !rights_checked {
        return Err(ServiceError::Invalid("confirmez la vérification des droits (image, voix, musique) avant approbation".into()));
    }
    if p.render_id.is_none() {
        return Err(ServiceError::Invalid("aucun rendu associé".into()));
    }
    let affiliate: Option<(bool,)> =
        sqlx::query_as("SELECT c.is_affiliate FROM ad_variants v JOIN campaigns c ON c.id = v.campaign_id WHERE v.id = $1").bind(p.variant_id).fetch_optional(&ctx.db).await?;
    if affiliate.is_some_and(|a| a.0) && !p.affiliate_disclosure {
        return Err(ServiceError::Invalid("divulgation d'affiliation obligatoire pour cette campagne".into()));
    }
    sqlx::query("UPDATE renders SET approved_at = COALESCE(approved_at, now()) WHERE id = $1").bind(p.render_id).execute(&ctx.db).await?;
    Ok(sqlx::query_as::<_, PublicationRow>(sqlx::AssertSqlSafe(format!(
        "UPDATE publications SET status = 'approved', rights_checked = true, approved_by = $2, approved_at = now(), updated_at = now() WHERE id = $1 RETURNING {PUB_COLS}"
    )))
    .bind(id)
    .bind(owner)
    .fetch_one(&ctx.db)
    .await?)
}

/// Programme une publication approuvée. Sans connecteur configuré, la programmation sert de
/// rappel : le worker passera la publication en « à exporter manuellement ».
pub async fn schedule(ctx: &Ctx, owner: Uuid, id: Uuid, at: chrono::DateTime<chrono::Utc>) -> Result<PublicationRow> {
    let p = get(&ctx.db, owner, id).await?;
    if p.status != "approved" && p.status != "scheduled" {
        return Err(ServiceError::Conflict("seule une publication approuvée peut être programmée".into()));
    }
    if at < chrono::Utc::now() - chrono::Duration::minutes(1) {
        return Err(ServiceError::Invalid("date passée".into()));
    }
    Ok(sqlx::query_as::<_, PublicationRow>(sqlx::AssertSqlSafe(format!(
        "UPDATE publications SET status = 'scheduled', scheduled_at = $2, updated_at = now() WHERE id = $1 RETURNING {PUB_COLS}"
    )))
    .bind(id)
    .bind(at)
    .fetch_one(&ctx.db)
    .await?)
}

/// Exécution du job de publication (planifié par la maintenance à l'heure prévue).
pub async fn run(ctx: &Ctx, job: JobRow) -> Result<()> {
    let id: Uuid = job.input.get("publication_id").and_then(Value::as_str).and_then(|s| s.parse().ok()).ok_or_else(|| ServiceError::Invalid("publication_id".into()))?;
    let p = get(&ctx.db, job.owner_id, id).await?;
    if p.status != "scheduled" || !p.rights_checked || p.approved_at.is_none() {
        repo::finish(&ctx.db, &job, JobStatus::Failed, None, Some(json!({"message": "publication non approuvée ou non programmée"}))).await?;
        return Ok(());
    }
    match connector(&p.platform).filter(|c| c.is_configured()) {
        None => {
            sqlx::query("UPDATE publications SET status = 'exported', error = $2, updated_at = now() WHERE id = $1")
                .bind(id)
                .bind(json!({"message": "aucun connecteur officiel configuré : export manuel requis (fichier et légende prêts)"}))
                .execute(&ctx.db)
                .await?;
            repo::finish(&ctx.db, &job, JobStatus::Succeeded, Some(json!({"publication_id": id, "mode": "manual_export"})), None).await?;
        }
        Some(c) => {
            let render: Option<(Uuid,)> = sqlx::query_as("SELECT output_asset_id FROM renders WHERE id = $1").bind(p.render_id).fetch_optional(&ctx.db).await?;
            let asset = crate::assets::get_owned(&ctx.db, render.ok_or(ServiceError::NotFound("rendu"))?.0, job.owner_id).await?;
            let dir = tempfile::tempdir_in(crate::assets::ensure_work_dir(ctx)?)?;
            let path = crate::assets::fetch_local(ctx, &asset, dir.path()).await?;
            sqlx::query("UPDATE publications SET status = 'publishing' WHERE id = $1").bind(id).execute(&ctx.db).await?;
            match c.publish(&p, &path).await {
                Ok((ext_id, url)) => {
                    sqlx::query("UPDATE publications SET status = 'published', external_id = $2, external_url = $3, published_at = now(), updated_at = now() WHERE id = $1")
                        .bind(id)
                        .bind(&ext_id)
                        .bind(&url)
                        .execute(&ctx.db)
                        .await?;
                    repo::finish(&ctx.db, &job, JobStatus::Succeeded, Some(json!({"publication_id": id, "external_id": ext_id})), None).await?;
                }
                Err(e) => {
                    sqlx::query("UPDATE publications SET status = 'failed', error = $2, updated_at = now() WHERE id = $1")
                        .bind(id)
                        .bind(json!({"message": e.to_string()}))
                        .execute(&ctx.db)
                        .await?;
                    repo::finish(&ctx.db, &job, JobStatus::Failed, None, Some(json!({"message": e.to_string()}))).await?;
                }
            }
        }
    }
    Ok(())
}
