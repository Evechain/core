use crate::errors::{ApiError, ApiResult};
use crate::state::ApiAppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;

pub async fn list_spaces(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    let state = app.backend.state_snapshot().await;
    let spaces: Vec<_> = state
        .spaces
        .values()
        .filter(|space| super::wallets::space_is_public(&state, &space.space_id))
        .collect();
    Json(serde_json::json!({ "spaces": spaces, "count": spaces.len() }))
}

pub async fn get_space(
    State(app): State<ApiAppState>,
    Path(space_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    let space = state
        .spaces
        .get(&space_id)
        .or_else(|| {
            state
                .spaces
                .values()
                .find(|s| s.name.eq_ignore_ascii_case(&space_id))
        })
        .cloned()
        .ok_or_else(|| {
            ApiError::new(StatusCode::NOT_FOUND, "SPACE_NOT_FOUND", "space not found")
        })?;
    if !super::wallets::space_is_public(&state, &space.space_id) {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "SPACE_NOT_FOUND",
            "space not found",
        ));
    }
    serde_json::to_value(space).map(Json).map_err(|e| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "SERIALIZATION_ERROR",
            e.to_string(),
        )
    })
}
