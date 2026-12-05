use crate::errors::{ApiError, ApiResult};
use crate::state::ApiAppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use evechain_core::deeco::compute_deeco_macro_report;
use evechain_types::{now_ms, DeEcoEconomy, DeEcoMacroReport};

pub async fn list_economies(State(app): State<ApiAppState>) -> Json<Vec<DeEcoEconomy>> {
    let snapshot = app.backend.state_snapshot().await;
    let mut economies = snapshot.deeco_economies.into_values().collect::<Vec<_>>();
    economies.sort_by(|a, b| a.economy_id.cmp(&b.economy_id));
    Json(economies)
}

pub async fn get_economy(
    State(app): State<ApiAppState>,
    Path(economy_id): Path<String>,
) -> ApiResult<Json<DeEcoEconomy>> {
    let snapshot = app.backend.state_snapshot().await;
    let economy = snapshot
        .deeco_economies
        .get(&economy_id)
        .cloned()
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::NOT_FOUND,
                "DEECO_ECONOMY_NOT_FOUND",
                format!("DeEco economy {economy_id} was not found"),
            )
        })?;
    Ok(Json(economy))
}

pub async fn economy_report(
    State(app): State<ApiAppState>,
    Path(economy_id): Path<String>,
) -> ApiResult<Json<DeEcoMacroReport>> {
    let snapshot = app.backend.state_snapshot().await;
    let report =
        compute_deeco_macro_report(&snapshot, &economy_id, now_ms()).map_err(ApiError::from)?;
    Ok(Json(report))
}
