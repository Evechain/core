use crate::errors::{ApiError, ApiResult};
use crate::state::{ApiAppState, LedgerEventPage};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;

#[derive(Debug, Clone, Copy, Default, serde::Deserialize)]
pub struct EventListQuery {
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

const DEFAULT_EVENT_PAGE_SIZE: usize = 100;
const MAX_EVENT_PAGE_SIZE: usize = 1_000;

/// Returns a bounded page of the append-only ledger event history.
/// Use ?limit=100&offset=0 and advance offset by next_offset.
pub async fn list_events(
    State(app): State<ApiAppState>,
    Query(query): Query<EventListQuery>,
) -> Result<Json<LedgerEventPage>, ApiError> {
    let limit = query.limit.unwrap_or(DEFAULT_EVENT_PAGE_SIZE);
    let offset = query.offset.unwrap_or(0);
    if limit == 0 || limit > MAX_EVENT_PAGE_SIZE {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "INVALID_EVENT_PAGE_SIZE",
            format!("limit must be between 1 and {MAX_EVENT_PAGE_SIZE}"),
        ));
    }

    let page = app.backend.ledger_events_page(limit, offset).await?;
    Ok(Json(page))
}

pub async fn ledger_proofs(State(app): State<ApiAppState>) -> ApiResult<Json<serde_json::Value>> {
    let report = app.backend.verify_ledger_proofs().await?;
    serde_json::to_value(report).map(Json).map_err(|e| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "SERIALIZATION_ERROR",
            e.to_string(),
        )
    })
}

pub async fn verify_replay(State(app): State<ApiAppState>) -> ApiResult<Json<serde_json::Value>> {
    let report = app.backend.verify_replay().await?;
    serde_json::to_value(report).map(Json).map_err(|e| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "SERIALIZATION_ERROR",
            e.to_string(),
        )
    })
}
