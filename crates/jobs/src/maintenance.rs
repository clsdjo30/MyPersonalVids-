//! Tâches périodiques (AR-13, DP-03, DP-07) : reprise des baux expirés, rétention des
//! médias, nettoyage des temporaires, sessions expirées, publications programmées,
//! surveillance disque.

use crate::service::{self, NewJob};
use crate::{Ctx, Result, assets, repo};
use serde_json::json;
use std::time::{Duration, SystemTime};
use studio_domain::JobKind;
use uuid::Uuid;

#[derive(Debug, Default, serde::Serialize)]
pub struct Report {
    pub recovered_jobs: u64,
    pub expired_assets: u64,
    pub temp_entries_removed: u64,
    pub sessions_removed: u64,
    pub publications_triggered: u64,
    pub disk_usage_ratio: Option<f64>,
}

pub async fn tick(ctx: &Ctx) -> Result<Report> {
    let mut r = Report { recovered_jobs: repo::recover_expired(&ctx.db).await?, ..Default::default() };

    // Rétention : brouillons 30 j, intermédiaires 7 j (jamais les exports « keep »).
    let expired: Vec<(Uuid, Uuid)> =
        sqlx::query_as("SELECT id, owner_id FROM assets WHERE deleted_at IS NULL AND expires_at IS NOT NULL AND expires_at < now() AND retention <> 'keep' LIMIT 500")
            .fetch_all(&ctx.db)
            .await?;
    for (id, owner) in expired {
        if let Ok(a) = assets::get_owned(&ctx.db, id, owner).await {
            // ne pas supprimer un média encore référencé par un acteur, une voix ou un rendu
            let used: (bool,) = sqlx::query_as(
                "SELECT EXISTS (SELECT 1 FROM actor_references WHERE asset_id = $1) OR EXISTS (SELECT 1 FROM renders WHERE output_asset_id = $1)
                 OR EXISTS (SELECT 1 FROM voices WHERE consent_asset_id = $1 OR sample_asset_id = $1) OR EXISTS (SELECT 1 FROM actors WHERE consent_asset_id = $1)",
            )
            .bind(id)
            .fetch_one(&ctx.db)
            .await?;
            if used.0 {
                sqlx::query("UPDATE assets SET retention = 'keep', expires_at = NULL WHERE id = $1").bind(id).execute(&ctx.db).await?;
            } else if assets::delete(ctx, &a).await.is_ok() {
                r.expired_assets += 1;
            }
        }
    }

    // Répertoire de travail : entrées de plus de 24 h.
    if let Ok(rd) = std::fs::read_dir(&ctx.cfg.work_dir) {
        for e in rd.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|d| d > Duration::from_secs(24 * 3600));
            if old {
                let p = e.path();
                let ok = if p.is_dir() { std::fs::remove_dir_all(&p).is_ok() } else { std::fs::remove_file(&p).is_ok() };
                if ok {
                    r.temp_entries_removed += 1;
                }
            }
        }
    }

    let s = sqlx::query("DELETE FROM web_sessions WHERE expires_at < now()").execute(&ctx.db).await?;
    sqlx::query("DELETE FROM oidc_login_states WHERE created_at < now() - interval '15 minutes'").execute(&ctx.db).await?;
    r.sessions_removed = s.rows_affected();

    // Publications programmées arrivées à échéance → job de publication (idempotent).
    let due: Vec<(Uuid, Uuid)> = sqlx::query_as("SELECT id, owner_id FROM publications WHERE status = 'scheduled' AND scheduled_at <= now() LIMIT 50").fetch_all(&ctx.db).await?;
    for (id, owner) in due {
        let mut nj = NewJob::new(owner, JobKind::Publish, json!({"publication_id": id}));
        nj.estimate_override = Some(0);
        nj.idempotency_key = Some(format!("publish-{id}"));
        if service::create(ctx, nj).await.is_ok() {
            r.publications_triggered += 1;
        }
    }

    r.disk_usage_ratio = disk_usage(&ctx.cfg.work_dir);
    if let Some(ratio) = r.disk_usage_ratio {
        if ratio >= 0.85 {
            tracing::error!(ratio, "disque au-delà de 85 % : nettoyage nécessaire");
        } else if ratio >= 0.70 {
            tracing::warn!(ratio, "disque au-delà de 70 %");
        }
    }
    Ok(r)
}

/// Taux d'occupation du système de fichiers (via `df -P`, portable Linux/macOS).
pub fn disk_usage(path: &std::path::Path) -> Option<f64> {
    let out = std::process::Command::new("df").arg("-P").arg(path).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let line = s.lines().nth(1)?;
    let cols: Vec<&str> = line.split_whitespace().collect();
    let used: f64 = cols.get(2)?.parse().ok()?;
    let avail: f64 = cols.get(3)?.parse().ok()?;
    (used + avail > 0.0).then(|| used / (used + avail))
}
