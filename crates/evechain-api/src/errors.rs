use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use evechain_types::EvechainError;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ApiErrorBody {
    pub error: String,
    pub code: String,
    pub status: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: String,
    pub message: String,
    pub details: Option<serde_json::Value>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.into(),
            message: message.into(),
            details: None,
        }
    }

    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }
}

impl From<EvechainError> for ApiError {
    fn from(err: EvechainError) -> Self {
        let (status, code) = match &err {
            EvechainError::Validation(_) => (StatusCode::BAD_REQUEST, "VALIDATION_ERROR"),
            EvechainError::Authorization(_) => (StatusCode::FORBIDDEN, "AUTHORIZATION_ERROR"),
            EvechainError::Signature(_) => (StatusCode::UNAUTHORIZED, "SIGNATURE_INVALID"),
            EvechainError::Hierarchy(_) => {
                (StatusCode::UNPROCESSABLE_ENTITY, "HIERARCHY_VIOLATION")
            }
            EvechainError::NotFound(_) => (StatusCode::NOT_FOUND, "NOT_FOUND"),
            EvechainError::AlreadyExists(_) => (StatusCode::CONFLICT, "ALREADY_EXISTS"),
            EvechainError::InsufficientBalance(_) => {
                (StatusCode::UNPROCESSABLE_ENTITY, "INSUFFICIENT_BALANCE")
            }
            EvechainError::DimensionInvariant(_) => {
                (StatusCode::UNPROCESSABLE_ENTITY, "DIMENSION_INVARIANT")
            }
            EvechainError::ReplayRejected(_) => (StatusCode::CONFLICT, "REPLAY_REJECTED"),
            EvechainError::Consensus(_) => (StatusCode::SERVICE_UNAVAILABLE, "CONSENSUS_ERROR"),
            EvechainError::Storage(_) => (StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR"),
            EvechainError::Language(_) => (StatusCode::UNPROCESSABLE_ENTITY, "LANGUAGE_ERROR"),
            EvechainError::ProfileMismatch(_) => (StatusCode::CONFLICT, "PROFILE_MISMATCH"),
            EvechainError::Serialization(_) => (StatusCode::BAD_REQUEST, "SERIALIZATION_ERROR"),
        };
        Self::new(status, code, err.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status_u16 = self.status.as_u16();
        let body = ApiErrorBody {
            error: self.message,
            code: self.code,
            status: status_u16,
            details: self.details,
        };
        (self.status, Json(body)).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
