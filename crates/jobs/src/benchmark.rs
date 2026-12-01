//! Benchmarks comparatifs (OR-02…OR-10, T07).
//!
//! Mêmes entrées, plusieurs répétitions, modèles évalués à l'aveugle. Évaluation
//! automatique : contrôles techniques (FFprobe) + juge IA facultatif (modèle `quality_judge`
//! recevant des images clés) ; évaluation humaine via l'API, prioritaire. Le budget est
//! plafonné explicitement et imputé au budget de tests.

use crate::assets::{self, NewAsset};
use crate::repo::{self, JobRow};
use crate::service::{self, Constraints, NewJob};
use crate::{Ctx, Result, ServiceError, catalog};
use chrono::{DateTime, Utc};
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::FromRow;
use std::collections::BTreeMap;
use studio_domain::scoring::{self, Grid, Scores};
use studio_domain::selection::SelectionMode;
use studio_domain::{Capability, JobKind, JobStatus};
use uuid::Uuid;

#[derive(Debug, Clone, Deserialize)]
pub struct NewBenchmark {
    pub name: String,
    pub capability: Capability,
    #[serde(default)]
    pub grid: Option<String>,
    /// Jeux d'entrées identiques pour tous les modèles (format `JobInput`).
    pub inputs: Vec<Value>,
    pub model_ids: Vec<Uuid>,
    #[serde(default = "one")]
    pub repetitions: i32,
    pub budget_cap_micros: i64,
    #[serde(default)]
    pub judge_model_id: Option<Uuid>,
}

fn one() -> i32 {
    1
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct BenchmarkRow {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub name: String,
    pub capability: String,
    pub grid: String,
    pub inputs: Value,
    pub model_ids: Vec<Uuid>,
    pub repetitions: i32,
    pub budget_cap_micros: i64,
    pub status: String,
    pub summary: Option<Value>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct RunRow {
    pub id: Uuid,
    pub benchmark_id: Uuid,
    pub model_id: Uuid,
    pub input_index: i32,
    pub repetition: i32,
    pub blind_label: String,
    pub job_id: Option<Uuid>,
    pub output_asset_id: Option<Uuid>,
    pub status: String,
    pub duration_ms: Option<i64>,
    pub cost_micros: Option<i64>,
    pub auto_scores: Option<Value>,
    pub human_scores: Option<Value>,
    pub blocking_flags: Vec<String>,
    pub final_score: Option<f64>,
}

pub fn kind_for(cap: Capability) -> Result<JobKind> {
    Ok(match cap {
        Capability::TextGeneration => JobKind::ScriptGenerate,
        Capability::ImageGeneration => JobKind::ImageGenerate,
        Capability::ImageEdit => JobKind::ActorImage,
        Capability::TextToSpeech => JobKind::Tts,
        Capability::LipSync => JobKind::LipSync,
        Capability::TalkingAvatar => JobKind::TalkingAvatar,
        Capability::ImageToVideo => JobKind::ImageToVideo,
        Capability::TextToVideo => JobKind::TextToVideo,
        Capability::Transcription => JobKind::Transcribe,
        Capability::Upscale => JobKind::Upscale,
        Capability::BackgroundRemoval => JobKind::RemoveBackground,
        Capability::Music => JobKind::Music,
        c => return Err(ServiceError::Invalid(format!("benchmark non prévu pour {c}"))),
    })
}

pub fn default_grid(cap: Capability) -> Grid {
    match cap {
        Capability::TalkingAvatar | Capability::LipSync => Grid::AvatarVideo,
        Capability::TextToSpeech | Capability::VoiceClone => Grid::Voice,
        Capability::ImageGeneration | Capability::ImageEdit | Capability::Upscale | Capability::BackgroundRemoval => Grid::Image,
        Capability::ImageToVideo | Capability::TextToVideo => Grid::Video,
        Capability::TextGeneration => Grid::Text,
        _ => Grid::Video,
    }
}

/// Création : estimation totale bornée par le plafond explicite (OR-09), puis job parent.
pub async fn create(ctx: &Ctx, owner: Uuid, nb: NewBenchmark) -> Result<(BenchmarkRow, service::Created)> {
    if nb.model_ids.is_empty() || nb.inputs.is_empty() {
        return Err(ServiceError::Invalid("au moins un modèle et un jeu d'entrées".into()));
    }
    if nb.model_ids.len() > 8 || nb.inputs.len() > 10 || !(1..=10).contains(&nb.repetitions) {
        return Err(ServiceError::Invalid("limites : 8 modèles, 10 entrées, 10 répétitions".into()));
    }
    let kind = kind_for(nb.capability)?;
    let grid = nb.grid.as_deref().and_then(Grid::parse).unwrap_or_else(|| default_grid(nb.capability));
    let mut total = 0i64;
    for m in &nb.model_ids {
        let model = catalog::model(&ctx.db, *m).await?;
        if !model.has(nb.capability) {
            return Err(ServiceError::Invalid(format!("{} ne propose pas {}", model.name, nb.capability)));
        }
        for inp in &nb.inputs {
            let mut nj = NewJob::new(owner, kind, inp.clone());
            nj.mode = SelectionMode::Manual;
            nj.model_id = Some(*m);
            let (_, est) = service::preview(ctx, &nj).await?;
            total += est * nb.repetitions as i64;
        }
    }
    if total > nb.budget_cap_micros {
        return Err(ServiceError::BudgetExceeded { scope: "benchmark".into(), limit: nb.budget_cap_micros, committed: 0, requested: total });
    }
    let row: BenchmarkRow = sqlx::query_as(
        "INSERT INTO benchmarks (owner_id, name, capability, grid, inputs, model_ids, repetitions, budget_cap_micros, status, summary)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,'running', $9) RETURNING id, owner_id, name, capability, grid, inputs, model_ids, repetitions, budget_cap_micros, status, summary, created_at",
    )
    .bind(owner)
    .bind(&nb.name)
    .bind(nb.capability.as_str())
    .bind(format!("{grid:?}").to_lowercase().replace("avatarvideo", "avatar_video"))
    .bind(Value::from(nb.inputs.clone()))
    .bind(&nb.model_ids)
    .bind(nb.repetitions)
    .bind(nb.budget_cap_micros)
    .bind(json!({"estimate": total, "judge_model_id": nb.judge_model_id}))
    .fetch_one(&ctx.db)
    .await?;
    // étiquettes aveugles mélangées
    let mut slots: Vec<(Uuid, i32, i32)> = Vec::new();
    for m in &nb.model_ids {
        for (i, _) in nb.inputs.iter().enumerate() {
            for r in 0..nb.repetitions {
                slots.push((*m, i as i32, r));
            }
        }
    }
    let mut order: Vec<usize> = (0..slots.len()).collect();
    order.shuffle(&mut rand::rng());
    for (label_idx, slot_idx) in order.into_iter().enumerate() {
        let (m, i, r) = slots[slot_idx];
        sqlx::query("INSERT INTO benchmark_runs (benchmark_id, model_id, input_index, repetition, blind_label) VALUES ($1,$2,$3,$4,$5)")
            .bind(row.id)
            .bind(m)
            .bind(i)
            .bind(r)
            .bind(scoring::blind_label(label_idx))
            .execute(&ctx.db)
            .await?;
    }
    let mut nj = NewJob::new(owner, JobKind::Benchmark, json!({"benchmark_id": row.id}));
    nj.estimate_override = Some(total);
    nj.constraints = Constraints { is_test: true, max_cost_micros: Some(nb.budget_cap_micros), allow_fallback: false, ..Default::default() };
    let created = service::create(ctx, nj).await?;
    Ok((row, created))
}

pub async fn get(db: &sqlx::PgPool, owner: Uuid, id: Uuid) -> Result<BenchmarkRow> {
    sqlx::query_as::<_, BenchmarkRow>("SELECT id, owner_id, name, capability, grid, inputs, model_ids, repetitions, budget_cap_micros, status, summary, created_at FROM benchmarks WHERE id = $1 AND owner_id = $2")
        .bind(id)
        .bind(owner)
        .fetch_optional(db)
        .await?
        .ok_or(ServiceError::NotFound("benchmark"))
}

pub async fn runs(db: &sqlx::PgPool, bench: Uuid) -> Result<Vec<RunRow>> {
    Ok(sqlx::query_as::<_, RunRow>(
        "SELECT id, benchmark_id, model_id, input_index, repetition, blind_label, job_id, output_asset_id, status, duration_ms, cost_micros, auto_scores, human_scores, blocking_flags, final_score
         FROM benchmark_runs WHERE benchmark_id = $1 ORDER BY blind_label",
    )
    .bind(bench)
    .fetch_all(db)
    .await?)
}

const MAX_IN_FLIGHT: usize = 2;

/// Job parent : lance les exécutions par lots, collecte, note, résume.
pub async fn run(ctx: &Ctx, job: JobRow) -> Result<()> {
    let bench_id: Uuid = job.input.get("benchmark_id").and_then(Value::as_str).and_then(|s| s.parse().ok()).ok_or_else(|| ServiceError::Invalid("benchmark_id".into()))?;
    let b = get(&ctx.db, job.owner_id, bench_id).await?;
    let cap: Capability = b.capability.parse().map_err(|_| ServiceError::Invalid("capacité".into()))?;
    let kind = kind_for(cap)?;
    let grid = Grid::parse(&b.grid).unwrap_or(Grid::Video);
    let judge = b.summary.as_ref().and_then(|s| s.get("judge_model_id")).and_then(Value::as_str).and_then(|s| s.parse::<Uuid>().ok());
    if job.cancel_requested {
        sqlx::query("UPDATE benchmarks SET status = 'canceled', updated_at = now() WHERE id = $1").bind(b.id).execute(&ctx.db).await?;
        repo::finish(&ctx.db, &job, JobStatus::Canceled, None, None).await?;
        return Ok(());
    }
    let all = runs(&ctx.db, b.id).await?;
    let mut in_flight = 0;
    for r in &all {
        match (r.status.as_str(), r.job_id) {
            ("pending", None) => {}
            ("running", Some(jid)) => {
                let child = repo::get(&ctx.db, jid).await?;
                match child.status() {
                    JobStatus::Succeeded => collect(ctx, &job, r, &child, grid, judge).await?,
                    JobStatus::Failed | JobStatus::Canceled => {
                        let cost = job_cost(ctx, jid).await?;
                        sqlx::query("UPDATE benchmark_runs SET status = 'failed', cost_micros = $2, blocking_flags = ARRAY['technical_failure'], final_score = 0 WHERE id = $1")
                            .bind(r.id)
                            .bind(cost)
                            .execute(&ctx.db)
                            .await?;
                    }
                    _ => in_flight += 1,
                }
            }
            ("judging", Some(_)) => {
                let jj: Option<Uuid> = r.auto_scores.as_ref().and_then(|a| a.get("judge_job_id")).and_then(Value::as_str).and_then(|s| s.parse().ok());
                if let Some(jj) = jj {
                    let jr = repo::get(&ctx.db, jj).await?;
                    match jr.status() {
                        s if s.is_terminal() => finish_judging(ctx, r, &jr, grid).await?,
                        _ => in_flight += 1,
                    }
                }
            }
            _ => {}
        }
    }
    // lancer les suivants
    let all = runs(&ctx.db, b.id).await?;
    for r in all.iter().filter(|r| r.status == "pending" && r.job_id.is_none()) {
        if in_flight >= MAX_IN_FLIGHT {
            break;
        }
        let input = b.inputs.get(r.input_index as usize).cloned().unwrap_or(Value::Null);
        let mut nj = NewJob::new(job.owner_id, kind, input);
        nj.parent = Some(job.id);
        nj.mode = SelectionMode::Manual;
        nj.model_id = Some(r.model_id);
        nj.confirmed = true;
        nj.max_attempts = 1; // on mesure aussi le taux d'échec : pas de relance masquée
        nj.constraints = Constraints { is_test: true, allow_fallback: false, ..Default::default() };
        nj.idempotency_key = Some(format!("bench-{}-{}", b.id, r.id));
        if let Value::Object(m) = &mut nj.input {
            m.insert("retention".into(), json!("draft"));
            m.entry("seed").or_insert(json!(1000 + r.repetition));
        }
        let created = service::create(ctx, nj).await?;
        sqlx::query("UPDATE benchmark_runs SET status = 'running', job_id = $2 WHERE id = $1").bind(r.id).bind(created.job.id).execute(&ctx.db).await?;
        in_flight += 1;
    }
    let all = runs(&ctx.db, b.id).await?;
    let done = all.iter().filter(|r| matches!(r.status.as_str(), "scored" | "failed" | "awaiting_human")).count();
    repo::set_progress(&ctx.db, job.id, job.owner_id, JobStatus::Running, ((done * 95) / all.len().max(1)) as i16, Some(&format!("{done}/{} exécutions", all.len()))).await?;
    if done == all.len() {
        let summary = summarize(ctx, &b, &all, grid).await?;
        sqlx::query("UPDATE benchmarks SET status = 'completed', summary = $2, updated_at = now() WHERE id = $1").bind(b.id).bind(&summary).execute(&ctx.db).await?;
        repo::finish(&ctx.db, &job, JobStatus::Succeeded, Some(json!({"benchmark_id": b.id, "summary": summary})), None).await?;
    } else {
        repo::requeue_waiting(&ctx.db, &job, 2500, None).await?;
    }
    Ok(())
}

async fn job_cost(ctx: &Ctx, job: Uuid) -> Result<i64> {
    let (c,): (i64,) =
        sqlx::query_as("SELECT COALESCE(SUM(reference_micros),0)::bigint FROM cost_ledger WHERE job_id = $1 AND entry_type IN ('actual','pending_confirmation','adjustment')")
            .bind(job)
            .fetch_one(&ctx.db)
            .await?;
    Ok(c)
}

/// Contrôles techniques automatiques → notes partielles.
async fn technical_scores(
    ctx: &Ctx,
    owner: Uuid,
    asset: Option<Uuid>,
    grid: Grid,
    expected: &Value,
) -> Result<(BTreeMap<String, f64>, Vec<String>, Option<std::path::PathBuf>, Option<tempfile::TempDir>)> {
    let mut m = BTreeMap::new();
    let mut flags = Vec::new();
    let Some(aid) = asset else {
        if grid != Grid::Text {
            flags.push("unusable_output".into());
        }
        return Ok((m, flags, None, None));
    };
    let a = assets::get_owned(&ctx.db, aid, owner).await?;
    let dir = tempfile::tempdir_in(assets::ensure_work_dir(ctx)?)?;
    let p = assets::fetch_local(ctx, &a, dir.path()).await?;
    if a.kind == "video" || a.kind == "audio" {
        match studio_render::probe(&p).await {
            Ok(pr) => {
                let mut tech: f64 = 100.0;
                if pr.duration_ms < 500 {
                    flags.push("unusable_output".into());
                    tech = 0.0;
                }
                if a.kind == "video" {
                    if pr.audio_codec.is_none() && matches!(grid, Grid::AvatarVideo) {
                        tech -= 40.0;
                    }
                    if let (Some(w), Some(h)) = (expected.get("width").and_then(Value::as_u64), expected.get("height").and_then(Value::as_u64))
                        && (pr.width != Some(w as u32) || pr.height != Some(h as u32))
                    {
                        tech -= 15.0;
                    }
                }
                m.insert("technical".into(), tech.max(0.0));
            }
            Err(_) => flags.push("unusable_output".into()),
        }
    }
    Ok((m, flags, Some(p), Some(dir)))
}

async fn collect(ctx: &Ctx, parent: &JobRow, r: &RunRow, child: &JobRow, grid: Grid, judge: Option<Uuid>) -> Result<()> {
    let out = child.output.clone().unwrap_or(Value::Null);
    let asset = out.get("primary_asset_id").and_then(Value::as_str).and_then(|s| s.parse::<Uuid>().ok());
    let duration = child.finished_at.zip(child.started_at).map(|(f, s)| (f - s).num_milliseconds());
    let cost = job_cost(ctx, child.id).await?;
    let (tech, flags, local, _dir) = technical_scores(ctx, parent.owner_id, asset, grid, &child.input).await?;
    let mut auto = json!({"technical": tech, "simulated": out.get("simulated")});
    let mut status = "awaiting_human";
    if let (Some(jm), Some(path)) = (judge, local.as_ref())
        && flags.is_empty()
    {
        // images clés pour le juge IA
        let mut keyframes = Vec::new();
        let is_video = studio_render::probe(path).await.is_ok_and(|p| p.video_codec.is_some() && p.duration_ms > 500);
        if is_video {
            let dur = studio_render::probe(path).await.map(|p| p.duration_ms).unwrap_or(3000);
            for (i, pct) in [25u64, 50, 75].into_iter().enumerate() {
                let kf = path.with_file_name(format!("kf{i}.jpg"));
                if studio_render::thumbnail(path, &kf, dur * pct / 100).await.is_ok()
                    && let Ok(row) = assets::ingest_file(
                        ctx,
                        &kf,
                        &NewAsset {
                            owner: parent.owner_id,
                            project: None,
                            name: &format!("{} image clé {i}", r.blind_label),
                            source: "render",
                            simulated: false,
                            job: Some(child.id),
                            retention: "intermediate",
                            metadata: json!({}),
                            tags: vec!["benchmark".into()],
                        },
                    )
                    .await
                {
                    keyframes.push(row.id);
                }
            }
        } else if let Some(a) = asset {
            keyframes.push(a);
        }
        let criteria: Vec<&str> = grid.criteria().iter().map(|c| c.0).collect();
        let prompt = format!(
            "Évalue objectivement ce résultat de génération ({} ; consigne : {}). Note chaque critère de 0 à 100 : {}. Signale les drapeaux bloquants éventuels parmi : identity_mismatch, unusable_output. \
Réponds en JSON {{\"criteria\": {{critère: note}}, \"flags\": [..], \"comment\": str}}",
            r.blind_label,
            child.input.get("prompt").and_then(Value::as_str).or(child.input.get("text").and_then(Value::as_str)).unwrap_or("non précisée"),
            criteria.join(", ")
        );
        let mut nj = NewJob::new(
            parent.owner_id,
            JobKind::QualityJudge,
            json!({"prompt": prompt, "json_output": true, "reference_asset_ids": keyframes, "extra": {"task": "judge", "criteria": criteria}}),
        );
        nj.parent = Some(parent.id);
        nj.mode = SelectionMode::Manual;
        nj.model_id = Some(jm);
        nj.confirmed = true;
        nj.constraints = Constraints { is_test: true, allow_fallback: false, ..Default::default() };
        nj.idempotency_key = Some(format!("judge-{}", r.id));
        let created = service::create(ctx, nj).await?;
        auto["judge_job_id"] = json!(created.job.id);
        status = "judging";
    }
    sqlx::query("UPDATE benchmark_runs SET status = $2, output_asset_id = $3, duration_ms = $4, cost_micros = $5, auto_scores = $6, blocking_flags = $7 WHERE id = $1")
        .bind(r.id)
        .bind(status)
        .bind(asset)
        .bind(duration)
        .bind(cost)
        .bind(&auto)
        .bind(&flags)
        .execute(&ctx.db)
        .await?;
    rescore(ctx, r.id, grid).await
}

async fn finish_judging(ctx: &Ctx, r: &RunRow, judge_job: &JobRow, grid: Grid) -> Result<()> {
    let mut auto = r.auto_scores.clone().unwrap_or(json!({}));
    let mut flags = r.blocking_flags.clone();
    if let Some(res) = judge_job.output.as_ref().and_then(|o| o.get("result")) {
        auto["criteria"] = res.get("criteria").cloned().unwrap_or(json!({}));
        auto["comment"] = res.get("comment").cloned().unwrap_or(Value::Null);
        for f in res.get("flags").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            if scoring::BLOCKING_FLAGS.contains(&f) && !flags.iter().any(|x| x == f) {
                flags.push(f.to_owned());
            }
        }
    } else {
        auto["judge_error"] = judge_job.error.clone().unwrap_or(Value::Null);
    }
    auto["judge_cost"] = json!(job_cost(ctx, judge_job.id).await?);
    sqlx::query("UPDATE benchmark_runs SET status = 'awaiting_human', auto_scores = $2, blocking_flags = $3 WHERE id = $1")
        .bind(r.id)
        .bind(&auto)
        .bind(&flags)
        .execute(&ctx.db)
        .await?;
    rescore(ctx, r.id, grid).await
}

fn scores_from(v: Option<&Value>) -> Option<Scores> {
    let crit = v?.get("criteria")?.as_object()?;
    let criteria: BTreeMap<String, f64> = crit.iter().filter_map(|(k, v)| v.as_f64().map(|f| (k.clone(), f))).collect();
    (!criteria.is_empty()).then_some(Scores { criteria })
}

/// Recalcule la note finale d'une exécution (humain prioritaire sur l'automatique).
pub async fn rescore(ctx: &Ctx, run: Uuid, grid: Grid) -> Result<()> {
    let r: RunRow = sqlx::query_as(
        "SELECT id, benchmark_id, model_id, input_index, repetition, blind_label, job_id, output_asset_id, status, duration_ms, cost_micros, auto_scores, human_scores, blocking_flags, final_score FROM benchmark_runs WHERE id = $1",
    )
    .bind(run)
    .fetch_one(&ctx.db)
    .await?;
    let auto = scores_from(r.auto_scores.as_ref());
    let human = scores_from(r.human_scores.as_ref());
    let mut flags = r.blocking_flags.clone();
    if let Some(h) = r.human_scores.as_ref().and_then(|h| h.get("flags")).and_then(Value::as_array) {
        flags.extend(h.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    let verdict = scoring::evaluate(grid, auto.as_ref(), human.as_ref(), &flags, scoring::DEFAULT_THRESHOLD);
    let status = if human.is_some() { "scored" } else { r.status.as_str() };
    let score = if auto.is_none() && human.is_none() && verdict.blocking.is_empty() { None } else { Some(verdict.score) };
    sqlx::query("UPDATE benchmark_runs SET final_score = $2, status = $3 WHERE id = $1").bind(run).bind(score).bind(status).execute(&ctx.db).await?;
    Ok(())
}

/// Note humaine à l'aveugle (OR-04).
pub async fn human_score(ctx: &Ctx, owner: Uuid, bench: Uuid, run: Uuid, criteria: BTreeMap<String, f64>, flags: Vec<String>, comment: Option<String>) -> Result<()> {
    let b = get(&ctx.db, owner, bench).await?;
    let grid = Grid::parse(&b.grid).unwrap_or(Grid::Video);
    let allowed: Vec<&str> = grid.criteria().iter().map(|c| c.0).collect();
    for (k, v) in &criteria {
        if !allowed.contains(&k.as_str()) || !(0.0..=100.0).contains(v) {
            return Err(ServiceError::Invalid(format!("critère invalide : {k}")));
        }
    }
    let res = sqlx::query("UPDATE benchmark_runs SET human_scores = $3 WHERE id = $1 AND benchmark_id = $2")
        .bind(run)
        .bind(bench)
        .bind(json!({"criteria": criteria, "flags": flags, "comment": comment, "at": Utc::now()}))
        .execute(&ctx.db)
        .await?;
    if res.rows_affected() == 0 {
        return Err(ServiceError::NotFound("exécution"));
    }
    rescore(ctx, run, grid).await?;
    let all = runs(&ctx.db, bench).await?;
    let summary = summarize(ctx, &b, &all, grid).await?;
    sqlx::query("UPDATE benchmarks SET summary = $2, updated_at = now() WHERE id = $1").bind(bench).bind(summary).execute(&ctx.db).await?;
    Ok(())
}

async fn summarize(ctx: &Ctx, b: &BenchmarkRow, all: &[RunRow], grid: Grid) -> Result<Value> {
    let mut per_model = Vec::new();
    for m in &b.model_ids {
        let rs: Vec<&RunRow> = all.iter().filter(|r| r.model_id == *m).collect();
        let tuples: Vec<(Option<f64>, bool, bool, Option<i64>, i64)> = rs
            .iter()
            .map(|r| {
                let ok = r.status != "failed";
                let accepted = ok && r.blocking_flags.is_empty() && r.final_score.is_some_and(|s| s >= scoring::DEFAULT_THRESHOLD) && r.human_scores.is_some();
                (r.final_score, ok, accepted, r.duration_ms, r.cost_micros.unwrap_or(0))
            })
            .collect();
        let agg = scoring::aggregate(&tuples);
        let model = catalog::model(&ctx.db, *m).await?;
        let human_scored = rs.iter().filter(|r| r.human_scores.is_some()).count() as i32;
        // Mise à jour du catalogue : la note qualité n'est retenue qu'avec des notes humaines.
        if human_scored > 0
            && let Some(mean) = agg.mean_score
        {
            sqlx::query("UPDATE models SET quality_score = $2, quality_samples = GREATEST(quality_samples, $3), updated_at = now() WHERE id = $1")
                .bind(m)
                .bind(mean)
                .bind(human_scored)
                .execute(&ctx.db)
                .await?;
        }
        per_model.push(json!({"model_id": m, "model": model.name, "provider": model.provider_id, "aggregate": agg, "human_scored": human_scored}));
    }
    let best = |key: &str| -> Option<Value> {
        per_model
            .iter()
            .filter(|p| p["aggregate"]["mean_score"].is_number())
            .max_by(|a, b| {
                let f = |v: &Value| match key {
                    "quality" => v["aggregate"]["mean_score"].as_f64().unwrap_or(0.0),
                    _ => -(v["aggregate"]["cost_per_usable"].as_f64().unwrap_or(f64::MAX)),
                };
                f(a).partial_cmp(&f(b)).unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|p| json!({"model_id": p["model_id"], "model": p["model"]}))
    };
    Ok(json!({
        "estimate": b.summary.as_ref().and_then(|s| s.get("estimate")),
        "judge_model_id": b.summary.as_ref().and_then(|s| s.get("judge_model_id")),
        "grid": grid.criteria().iter().map(|c| json!({"key": c.0, "label": c.1, "weight": c.2})).collect::<Vec<_>>(),
        "threshold": scoring::DEFAULT_THRESHOLD,
        "models": per_model,
        "best_quality": best("quality"),
        "best_cost_per_usable": best("cost"),
        "total_cost": all.iter().filter_map(|r| r.cost_micros).sum::<i64>(),
        "note": "La note qualité d'un modèle n'est mise à jour qu'à partir de notes humaines ; les notes automatiques sont indicatives."
    }))
}
