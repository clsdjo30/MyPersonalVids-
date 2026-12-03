//! Bibliothèque de médias (AR-08, SE-08) : téléversement contrôlé, consultation en flux
//! avec `Range` (lecture vidéo), liens signés temporaires pour les workers distants.

use crate::auth::{AuthUser, audit};
use crate::crud::check_owned;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use axum::body::Body;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use axum::routing::{get, put};
use axum::{Json, Router};
use futures::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use studio_jobs::assets::{self, NewAsset};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/assets", get(list).post(upload))
        .route("/assets/{id}", get(get_one).patch(update).delete(remove))
        .route("/assets/{id}/content", get(content))
        .route("/assets/{id}/share", axum::routing::post(share))
}

/// Routes sans session, protégées par signature HMAC à durée limitée.
pub fn public_router() -> Router<AppState> {
    Router::new().route("/public/media/{*key}", get(public_media)).route("/public/upload/{*key}", put(public_upload))
}

#[derive(Deserialize)]
struct ListQ {
    project_id: Option<Uuid>,
    kind: Option<String>,
    q: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

async fn list(State(st): State<AppState>, u: AuthUser, Query(q): Query<ListQ>) -> ApiResult<Json<Value>> {
    let rows = assets::list(&st.ctx.db, u.owner, q.project_id, q.kind.as_deref(), q.q.as_deref(), q.limit.unwrap_or(60).clamp(1, 500), q.offset.unwrap_or(0).max(0)).await?;
    Ok(Json(json!({"items": rows})))
}

async fn get_one(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<Json<Value>> {
    let a = assets::get_owned(&st.ctx.db, id, u.owner).await?;
    let usage: Value = sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'actors', (SELECT count(*) FROM actor_references WHERE asset_id = $1) + (SELECT count(*) FROM actors WHERE consent_asset_id = $1),
            'voices', (SELECT count(*) FROM voices WHERE consent_asset_id = $1 OR sample_asset_id = $1),
            'renders', (SELECT count(*) FROM renders WHERE output_asset_id = $1))",
    )
    .bind(id)
    .fetch_one(&st.ctx.db)
    .await?;
    Ok(Json(json!({"asset": a, "usage": usage})))
}

/// Téléversement multipart : flux écrit sur disque avec plafond, puis contrôle du type
/// réel (signature binaire), de la taille et de la durée avant enregistrement.
async fn upload(State(st): State<AppState>, u: AuthUser, mut mp: Multipart) -> ApiResult<(StatusCode, Json<Value>)> {
    u.require_write()?;
    let dir = tempfile::tempdir_in(assets::ensure_work_dir(&st.ctx)?).map_err(ApiError::internal)?;
    let mut project: Option<Uuid> = None;
    let mut tags: Vec<String> = vec![];
    let mut retention = "keep".to_owned();
    let mut created = vec![];
    while let Some(mut field) = mp.next_field().await.map_err(|e| ApiError::bad_request(e.body_text()))? {
        match field.name().unwrap_or("") {
            "project_id" => {
                let v = field.text().await.map_err(|e| ApiError::bad_request(e.body_text()))?;
                let p: Uuid = v.trim().parse().map_err(|_| ApiError::invalid("project_id invalide"))?;
                check_owned(&st, u.owner, "projects", &[p]).await?;
                project = Some(p);
            }
            "tags" => {
                tags = field
                    .text()
                    .await
                    .map_err(|e| ApiError::bad_request(e.body_text()))?
                    .split(',')
                    .map(|t| t.trim().chars().take(40).collect())
                    .filter(|t: &String| !t.is_empty())
                    .take(20)
                    .collect()
            }
            "retention" => {
                let r = field.text().await.map_err(|e| ApiError::bad_request(e.body_text()))?;
                if !matches!(r.as_str(), "keep" | "draft" | "intermediate") {
                    return Err(ApiError::invalid("rétention inconnue"));
                }
                retention = r;
            }
            "file" | "files" => {
                let name = field.file_name().unwrap_or("média").to_owned();
                let path = dir.path().join(format!("u{}", created.len()));
                let mut f = tokio::fs::File::create(&path).await.map_err(ApiError::internal)?;
                let mut total: u64 = 0;
                while let Some(chunk) = field.chunk().await.map_err(|e| ApiError::bad_request(e.body_text()))? {
                    total += chunk.len() as u64;
                    if total > st.cfg.max_upload_bytes {
                        return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large", "fichier trop volumineux"));
                    }
                    f.write_all(&chunk).await.map_err(ApiError::internal)?;
                }
                f.flush().await.map_err(ApiError::internal)?;
                drop(f);
                let na = NewAsset {
                    owner: u.owner,
                    project,
                    name: &name,
                    source: "upload",
                    simulated: false,
                    job: None,
                    retention: &retention,
                    metadata: json!({"original_name": name}),
                    tags: tags.clone(),
                };
                let row = assets::ingest_file(&st.ctx, &path, &na).await?;
                let _ = tokio::fs::remove_file(&path).await;
                created.push(row);
            }
            _ => {}
        }
    }
    if created.is_empty() {
        return Err(ApiError::invalid("aucun fichier reçu (champ « file »)"));
    }
    audit(&st.ctx.db, Some(u.user_id), "asset.upload", None, "success", u.ip.as_deref(), json!({"count": created.len(), "ids": created.iter().map(|a| a.id).collect::<Vec<_>>()}))
        .await;
    Ok((StatusCode::CREATED, Json(json!({"items": created}))))
}

#[derive(Deserialize)]
struct Patch {
    name: Option<String>,
    tags: Option<Vec<String>>,
    retention: Option<String>,
    project_id: Option<Option<Uuid>>,
}

async fn update(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Json(p): Json<Patch>) -> ApiResult<Json<Value>> {
    u.require_write()?;
    assets::get_owned(&st.ctx.db, id, u.owner).await?;
    if let Some(r) = &p.retention
        && !matches!(r.as_str(), "keep" | "draft" | "intermediate")
    {
        return Err(ApiError::invalid("rétention inconnue"));
    }
    if let Some(Some(pid)) = p.project_id {
        check_owned(&st, u.owner, "projects", &[pid]).await?;
    }
    let name = p.name.map(|n| n.chars().filter(|c| !c.is_control()).take(120).collect::<String>()).filter(|n| !n.trim().is_empty());
    sqlx::query(
        "UPDATE assets SET name = COALESCE($3, name), tags = COALESCE($4, tags),
            retention = COALESCE($5, retention),
            expires_at = CASE WHEN $5 IS NULL THEN expires_at WHEN $5 = 'keep' THEN NULL WHEN $5 = 'draft' THEN now() + interval '30 days' ELSE now() + interval '7 days' END,
            project_id = CASE WHEN $6 THEN $7 ELSE project_id END
         WHERE id = $1 AND owner_id = $2",
    )
    .bind(id)
    .bind(u.owner)
    .bind(name)
    .bind(p.tags)
    .bind(p.retention)
    .bind(p.project_id.is_some())
    .bind(p.project_id.flatten())
    .execute(&st.ctx.db)
    .await?;
    Ok(Json(json!({"asset": assets::get_owned(&st.ctx.db, id, u.owner).await?})))
}

async fn remove(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    u.require_write()?;
    let a = assets::get_owned(&st.ctx.db, id, u.owner).await?;
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM actor_references WHERE asset_id = $1) OR EXISTS (SELECT 1 FROM actors WHERE consent_asset_id = $1)
            OR EXISTS (SELECT 1 FROM voices WHERE consent_asset_id = $1 OR sample_asset_id = $1)",
    )
    .bind(id)
    .fetch_one(&st.ctx.db)
    .await?;
    if used {
        return Err(ApiError::conflict("média utilisé par un acteur ou une voix : retirez-le d'abord"));
    }
    assets::delete(&st.ctx, &a).await?;
    audit(&st.ctx.db, Some(u.user_id), "asset.delete", Some(("asset", id.to_string())), "success", u.ip.as_deref(), json!({"name": a.name})).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Analyse un en-tête `Range: bytes=a-b` (une seule plage).
#[allow(clippy::result_unit_err)]
pub fn parse_range(h: Option<&HeaderValue>, size: u64) -> Result<Option<std::ops::Range<u64>>, ()> {
    let Some(v) = h.and_then(|v| v.to_str().ok()) else { return Ok(None) };
    let spec = v.strip_prefix("bytes=").ok_or(())?;
    if spec.contains(',') || size == 0 {
        return Err(());
    }
    let (a, b) = spec.split_once('-').ok_or(())?;
    let (start, end) = match (a.trim(), b.trim()) {
        ("", suf) => {
            let n: u64 = suf.parse().map_err(|_| ())?;
            if n == 0 {
                return Err(());
            }
            (size.saturating_sub(n), size - 1)
        }
        (s, "") => (s.parse().map_err(|_| ())?, size - 1),
        (s, e) => (s.parse().map_err(|_| ())?, e.parse::<u64>().map_err(|_| ())?.min(size - 1)),
    };
    if start > end || start >= size {
        return Err(());
    }
    Ok(Some(start..end + 1))
}

async fn stream(st: &AppState, key: &str, mime: &str, size_hint: u64, headers: &HeaderMap, download_name: Option<&str>) -> ApiResult<Response> {
    let range = parse_range(headers.get(header::RANGE), size_hint).map_err(|_| ApiError::new(StatusCode::RANGE_NOT_SATISFIABLE, "range", "plage invalide"))?;
    let (total, body) = st.ctx.store.open_stream(key, range.clone()).await?;
    let mut resp = Response::new(Body::from_stream(body.map(|r| r.map_err(std::io::Error::other))));
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_str(mime).unwrap_or(HeaderValue::from_static("application/octet-stream")));
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=300"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
    if let Some(n) = download_name {
        let safe: String = n.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ')).collect();
        if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", if safe.is_empty() { "media" } else { &safe })) {
            h.insert(header::CONTENT_DISPOSITION, v);
        }
    }
    match range {
        Some(r) => {
            *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
            let h = resp.headers_mut();
            h.insert(header::CONTENT_RANGE, HeaderValue::from_str(&format!("bytes {}-{}/{total}", r.start, r.end - 1)).map_err(ApiError::internal)?);
            h.insert(header::CONTENT_LENGTH, HeaderValue::from(r.end - r.start));
        }
        None => {
            resp.headers_mut().insert(header::CONTENT_LENGTH, HeaderValue::from(total));
        }
    }
    Ok(resp)
}

#[derive(Deserialize)]
struct ContentQ {
    #[serde(default)]
    download: bool,
}

async fn content(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Query(q): Query<ContentQ>, headers: HeaderMap) -> ApiResult<Response> {
    let a = assets::get_owned(&st.ctx.db, id, u.owner).await?;
    stream(&st, &a.storage_key, &a.mime, a.size_bytes as u64, &headers, q.download.then_some(a.name.as_str())).await
}

#[derive(Deserialize)]
struct ShareQ {
    ttl_minutes: Option<u64>,
}

/// Lien de téléchargement temporaire (export manuel vers une plateforme, partage ponctuel).
async fn share(State(st): State<AppState>, u: AuthUser, Path(id): Path<Uuid>, Query(q): Query<ShareQ>) -> ApiResult<Json<Value>> {
    u.require_write()?;
    let a = assets::get_owned(&st.ctx.db, id, u.owner).await?;
    let ttl = Duration::from_secs(q.ttl_minutes.unwrap_or(60).clamp(5, 24 * 60) * 60);
    let url = match assets::public_url(&st.ctx, &a.storage_key, ttl).await? {
        Some(u) => u,
        None => {
            // Sans URL publique configurée : lien relatif signé (même origine).
            let (exp, sig) = st.ctx.signer.sign("public-get", &a.storage_key, ttl);
            format!("/api/v1/public/media/{}?exp={exp}&sig={sig}", a.storage_key)
        }
    };
    audit(&st.ctx.db, Some(u.user_id), "asset.share", Some(("asset", id.to_string())), "success", u.ip.as_deref(), json!({"ttl_s": ttl.as_secs()})).await;
    Ok(Json(json!({"url": url, "expires_in_s": ttl.as_secs()})))
}

#[derive(Deserialize)]
struct SigQ {
    exp: i64,
    sig: String,
}

async fn public_media(State(st): State<AppState>, Path(key): Path<String>, Query(q): Query<SigQ>, headers: HeaderMap) -> ApiResult<Response> {
    if !st.ctx.signer.verify("public-get", &key, q.exp, &q.sig) {
        return Err(ApiError::forbidden("lien invalide ou expiré"));
    }
    let a: Option<(String, i64)> =
        sqlx::query_as("SELECT mime, size_bytes FROM assets WHERE storage_key = $1 AND deleted_at IS NULL").bind(&key).fetch_optional(&st.ctx.db).await?;
    let (mime, size) = match a {
        Some(x) => (x.0, x.1 as u64),
        None => ("application/octet-stream".to_owned(), st.ctx.store.head(&key).await.map(|h| h.size).map_err(|_| ApiError::not_found("média"))?),
    };
    stream(&st, &key, &mime, size, &headers, None).await
}

/// Écriture par un worker distant (RunPod) d'une sortie attendue, quand le stockage est local.
async fn public_upload(State(st): State<AppState>, Path(key): Path<String>, Query(q): Query<SigQ>, body: Body) -> ApiResult<StatusCode> {
    if !st.ctx.signer.verify("public-put", &key, q.exp, &q.sig) {
        return Err(ApiError::forbidden("lien invalide ou expiré"));
    }
    let dir = tempfile::tempdir_in(assets::ensure_work_dir(&st.ctx)?).map_err(ApiError::internal)?;
    let path = dir.path().join("put.bin");
    let mut f = tokio::fs::File::create(&path).await.map_err(ApiError::internal)?;
    let mut s = body.into_data_stream();
    let mut total = 0u64;
    while let Some(c) = s.next().await {
        let c = c.map_err(|e| ApiError::bad_request(e.to_string()))?;
        total += c.len() as u64;
        if total > st.cfg.max_upload_bytes {
            return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large", "fichier trop volumineux"));
        }
        f.write_all(&c).await.map_err(ApiError::internal)?;
    }
    f.flush().await.map_err(ApiError::internal)?;
    st.ctx.store.put_file(&key, &path).await?;
    Ok(StatusCode::CREATED)
}

#[cfg(test)]
mod tests {
    use super::parse_range;
    use axum::http::HeaderValue;

    #[test]
    fn ranges() {
        let h = |s: &'static str| HeaderValue::from_static(s);
        assert_eq!(parse_range(None, 100), Ok(None));
        assert_eq!(parse_range(Some(&h("bytes=0-9")), 100), Ok(Some(0..10)));
        assert_eq!(parse_range(Some(&h("bytes=90-")), 100), Ok(Some(90..100)));
        assert_eq!(parse_range(Some(&h("bytes=-10")), 100), Ok(Some(90..100)));
        assert_eq!(parse_range(Some(&h("bytes=0-1000")), 100), Ok(Some(0..100)));
        assert!(parse_range(Some(&h("bytes=200-")), 100).is_err());
        assert!(parse_range(Some(&h("bytes=0-1,5-6")), 100).is_err());
        assert!(parse_range(Some(&h("items=0-1")), 100).is_err());
    }
}
