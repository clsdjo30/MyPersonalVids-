//! Jobs de rendu (Studio de montage, export multiformat, doublage) exécutés par le
//! render-worker FFmpeg.

use crate::assets::{self, NewAsset};
use crate::repo::{self, JobRow};
use crate::{Ctx, Result, ServiceError};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use studio_domain::JobStatus;
use studio_domain::timeline::Timeline;
use studio_render::{MediaKind, RenderOptions, ResolvedMedia};
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct RenderInput {
    #[serde(default)]
    pub edit_id: Option<Uuid>,
    #[serde(default)]
    pub timeline: Option<Timeline>,
    #[serde(default)]
    pub name: Option<String>,
    /// Export dans un autre ratio que celui de la timeline (recadrage automatique).
    #[serde(default)]
    pub aspect: Option<String>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub quality: Option<String>,
    /// Opération spéciale : `dub` (remplacer l'audio d'une vidéo).
    #[serde(default)]
    pub operation: Option<String>,
    #[serde(default)]
    pub video_asset_id: Option<Uuid>,
    #[serde(default)]
    pub audio_asset_id: Option<Uuid>,
    #[serde(default)]
    pub retention: Option<String>,
}

pub async fn resolve_timeline(ctx: &Ctx, owner: Uuid, input: &RenderInput) -> Result<(Timeline, Option<Uuid>)> {
    let (mut tl, edit) = match (&input.timeline, input.edit_id) {
        (Some(t), _) => (t.clone(), input.edit_id),
        (None, Some(e)) => {
            let r: Option<(Value,)> = sqlx::query_as("SELECT timeline FROM edits WHERE id = $1 AND owner_id = $2").bind(e).bind(owner).fetch_optional(&ctx.db).await?;
            let (v,) = r.ok_or(ServiceError::NotFound("montage"))?;
            (serde_json::from_value(v)?, Some(e))
        }
        _ => return Err(ServiceError::Invalid("timeline ou montage requis".into())),
    };
    if let Some(a) = &input.aspect {
        let (w, h) = studio_domain::brief::dimensions_for_aspect(a).ok_or_else(|| ServiceError::Invalid(format!("ratio inconnu : {a}")))?;
        tl.width = w;
        tl.height = h;
    }
    tl.validate().map_err(|e| ServiceError::Invalid(e.0))?;
    Ok((tl, edit))
}

pub async fn run(ctx: &Ctx, job: JobRow) -> Result<()> {
    let res = execute(ctx, &job).await;
    match res {
        Ok(out) => {
            repo::finish(&ctx.db, &job, JobStatus::Succeeded, Some(out), None).await?;
        }
        Err(e) => {
            repo::finish(&ctx.db, &job, JobStatus::Failed, None, Some(json!({"message": e.to_string()}))).await?;
        }
    }
    Ok(())
}

async fn execute(ctx: &Ctx, job: &JobRow) -> Result<Value> {
    let input: RenderInput = serde_json::from_value(job.input.clone())?;
    let work = tempfile::tempdir_in(assets::ensure_work_dir(ctx)?)?;
    let retention = input.retention.clone().unwrap_or_else(|| "keep".into());
    if input.operation.as_deref() == Some("dub") {
        let v = assets::get_owned(&ctx.db, input.video_asset_id.ok_or_else(|| ServiceError::Invalid("vidéo requise".into()))?, job.owner_id).await?;
        let a = assets::get_owned(&ctx.db, input.audio_asset_id.ok_or_else(|| ServiceError::Invalid("audio requis".into()))?, job.owner_id).await?;
        let vp = assets::fetch_local(ctx, &v, work.path()).await?;
        let ap = assets::fetch_local(ctx, &a, work.path()).await?;
        let out = work.path().join("dub.mp4");
        studio_render::replace_audio(&vp, &ap, &out).await?;
        let row = assets::ingest_file(
            ctx,
            &out,
            &NewAsset {
                owner: job.owner_id,
                project: job.project_id,
                name: &format!("{} (doublage)", v.name),
                source: "render",
                simulated: v.maturity == "simulated" || a.maturity == "simulated",
                job: Some(job.id),
                retention: &retention,
                metadata: json!({"operation": "dub"}),
                tags: vec!["dub".into()],
            },
        )
        .await?;
        return Ok(json!({"asset_ids": [row.id], "primary_asset_id": row.id}));
    }

    let (tl, edit) = resolve_timeline(ctx, job.owner_id, &input).await?;
    let mut media = HashMap::new();
    let mut simulated = false;
    for id in tl.referenced_assets() {
        let a = assets::get_owned(&ctx.db, id, job.owner_id).await?;
        simulated |= a.maturity == "simulated";
        let path = assets::fetch_local(ctx, &a, work.path()).await?;
        let kind = match a.kind.as_str() {
            "video" => MediaKind::Video,
            "image" => MediaKind::Image,
            "audio" => MediaKind::Audio,
            k => return Err(ServiceError::Invalid(format!("média {id} de type {k} inutilisable dans un montage"))),
        };
        let has_audio = a.metadata.get("has_audio").and_then(Value::as_bool).unwrap_or(kind != MediaKind::Image);
        media.insert(id, ResolvedMedia { path, kind, has_audio, duration_ms: a.duration_ms.map(|d| d as u64) });
    }
    repo::set_progress(&ctx.db, job.id, job.owner_id, JobStatus::Running, 10, Some("rendu FFmpeg en cours")).await?;
    let out = work.path().join("export.mp4");
    let aux = work.path().join("aux");
    std::fs::create_dir_all(&aux)?;
    let opts = RenderOptions {
        preset: match input.quality.as_deref() {
            Some("draft") => "ultrafast".into(),
            Some("high") => "slow".into(),
            _ => std::env::var("RENDER_PRESET").unwrap_or_else(|_| "medium".into()),
        },
        crf: if input.quality.as_deref() == Some("draft") { 28 } else { 20 },
        threads: std::env::var("RENDER_THREADS").ok().and_then(|v| v.parse().ok()),
        ..Default::default()
    };
    let compiled = studio_render::render(&tl, &media, &out, &aux, &opts).await?;
    let probe = studio_render::probe(&out).await.map_err(|e| ServiceError::Internal(e.to_string()))?;
    let issues = studio_render::probe::check_export(&probe, tl.width, tl.height, compiled.duration_ms, 150);
    if !issues.is_empty() {
        return Err(ServiceError::Internal(format!("export non conforme : {}", issues.join(" ; "))));
    }
    let name = input.name.clone().unwrap_or_else(|| format!("Export {}x{}", tl.width, tl.height));
    let row = assets::ingest_file(
        ctx,
        &out,
        &NewAsset {
            owner: job.owner_id,
            project: job.project_id,
            name: &format!("{name}.mp4"),
            source: "render",
            simulated,
            job: Some(job.id),
            retention: &retention,
            metadata: json!({"probe": probe}),
            tags: vec!["export".into()],
        },
    )
    .await?;
    let mut srt_id = None;
    if let Some(p) = compiled.srt_path {
        let text = tokio::fs::read_to_string(&p).await?;
        let s = assets::ingest_text(
            ctx,
            &text,
            "srt",
            "application/x-subrip",
            "subtitle",
            &NewAsset {
                owner: job.owner_id,
                project: job.project_id,
                name: &format!("{name}.srt"),
                source: "render",
                simulated: false,
                job: Some(job.id),
                retention: &retention,
                metadata: json!({}),
                tags: vec!["subtitles".into()],
            },
        )
        .await?;
        srt_id = Some(s.id);
    }
    // vignette
    let thumb = work.path().join("thumb.jpg");
    let mut thumb_id = None;
    if studio_render::thumbnail(&out, &thumb, (compiled.duration_ms / 3).min(2000)).await.is_ok()
        && let Ok(t) = assets::ingest_file(
            ctx,
            &thumb,
            &NewAsset {
                owner: job.owner_id,
                project: job.project_id,
                name: &format!("{name} – vignette.jpg"),
                source: "render",
                simulated,
                job: Some(job.id),
                retention: &retention,
                metadata: json!({"thumbnail_of": row.id}),
                tags: vec!["thumbnail".into()],
            },
        )
        .await
    {
        thumb_id = Some(t.id);
        sqlx::query("UPDATE assets SET metadata = metadata || jsonb_build_object('thumbnail_asset_id', $2::text) WHERE id = $1").bind(row.id).bind(t.id).execute(&ctx.db).await?;
    }
    let (render_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO renders (owner_id, project_id, edit_id, job_id, format, timeline, output_asset_id, subtitle_asset_id, probe) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING id",
    )
    .bind(job.owner_id)
    .bind(job.project_id)
    .bind(edit)
    .bind(job.id)
    .bind(format!("{}x{}", tl.width, tl.height))
    .bind(serde_json::to_value(&tl)?)
    .bind(row.id)
    .bind(srt_id)
    .bind(serde_json::to_value(&probe)?)
    .fetch_one(&ctx.db)
    .await?;
    Ok(
        json!({"render_id": render_id, "asset_ids": [row.id], "primary_asset_id": row.id, "subtitle_asset_id": srt_id, "thumbnail_asset_id": thumb_id, "probe": probe, "simulated": simulated}),
    )
}
