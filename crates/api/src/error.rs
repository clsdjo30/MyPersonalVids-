//! Erreurs HTTP normalisées : `{"error": {"code", "message", "details"}}`. Les erreurs
//! internes sont journalisées mais jamais détaillées au client (SE-12).

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use studio_jobs::ServiceError;

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub details: Option<Value>,
}

pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self { status, code, message: message.into(), details: None }
    }
    pub fn unauthorized() -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "unauthorized", "authentification requise")
    }
    pub fn forbidden(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "forbidden", msg)
    }
    pub fn bad_request(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "bad_request", msg)
    }
    pub fn invalid(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid", msg)
    }
    pub fn not_found(what: &str) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", format!("{what} introuvable"))
    }
    pub fn conflict(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, "conflict", msg)
    }
    pub fn internal(e: impl std::fmt::Display) -> Self {
        tracing::error!(error = %e, "erreur interne");
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "erreur interne")
    }
    pub fn with_details(mut self, d: Value) -> Self {
        self.details = Some(d);
        self
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body = json!({"error": {"code": self.code, "message": self.message}});
        if let Some(d) = self.details {
            body["error"]["details"] = d;
        }
        (self.status, Json(body)).into_response()
    }
}

impl From<ServiceError> for ApiError {
    fn from(e: ServiceError) -> Self {
        match e {
            ServiceError::NotFound(w) => ApiError::not_found(w),
            ServiceError::Forbidden => ApiError::forbidden("accès refusé"),
            ServiceError::Invalid(m) => ApiError::invalid(m),
            ServiceError::Conflict(m) => ApiError::conflict(m),
            ServiceError::BudgetExceeded { scope, limit, committed, requested } => ApiError::new(StatusCode::CONFLICT, "budget_exceeded", format!("budget dépassé ({scope})"))
                .with_details(json!({"scope": scope, "limit": limit, "committed": committed, "requested": requested})),
            ServiceError::Selection(e) => ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "no_model", e.to_string()),
            ServiceError::Provider(e) => ApiError::new(StatusCode::BAD_GATEWAY, "provider", e.to_string()),
            ServiceError::Db(sqlx::Error::RowNotFound) => ApiError::not_found("ressource"),
            ServiceError::Db(sqlx::Error::Database(d)) if d.code().as_deref() == Some("23505") => ApiError::conflict("doublon : cette ressource existe déjà"),
            ServiceError::Db(sqlx::Error::Database(d)) if matches!(d.code().as_deref(), Some("23503" | "23514" | "22P02" | "23502")) => {
                ApiError::invalid(format!("données invalides ({})", d.message()))
            }
            other => ApiError::internal(other),
        }
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        ServiceError::Db(e).into()
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(e: serde_json::Error) -> Self {
        ApiError::invalid(e.to_string())
    }
}

impl From<studio_storage::StorageError> for ApiError {
    fn from(e: studio_storage::StorageError) -> Self {
        ServiceError::Storage(e).into()
    }
}
