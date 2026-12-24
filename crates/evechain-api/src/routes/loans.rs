use crate::authentication::SignedOperationHttpRequest;
use crate::errors::{ApiError, ApiResult};
use crate::state::ApiAppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use evechain_core::loans::{compute_auth_ratio_profile, compute_borrowing_power};
use evechain_core::state::TransactionReceipt;
use evechain_types::{now_ms, BorrowingPower, NetworkOperation, SignedWalletViewRequest};

pub async fn list_loans(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    let state = app.backend.state_snapshot().await;
    let loans: Vec<_> = state
        .loans
        .values()
        .filter(|loan| {
            state
                .wallets
                .get(&loan.lender_wallet_id)
                .is_some_and(|wallet| super::wallets::wallet_is_public(&state, wallet))
                && state
                    .wallets
                    .get(&loan.borrower_wallet_id)
                    .is_some_and(|wallet| super::wallets::wallet_is_public(&state, wallet))
        })
        .collect();
    Json(serde_json::json!({ "loans": loans, "count": loans.len() }))
}

pub async fn create_or_execute_loan(
    State(app): State<ApiAppState>,
    Json(req): Json<SignedOperationHttpRequest>,
) -> ApiResult<Json<TransactionReceipt>> {
    match &req.operation {
        NetworkOperation::CreateLoan { .. } | NetworkOperation::ExecuteLoan { .. } => {}
        _ => {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "INVALID_LOAN_OP",
                "endpoint requires CreateLoan or ExecuteLoan operation",
            ));
        }
    }
    let receipt = app.backend.submit_signed_operation(req).await?;
    Ok(Json(receipt))
}

pub async fn get_loan(
    State(app): State<ApiAppState>,
    Path(loan_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    let l = state
        .loans
        .get(&loan_id)
        .or_else(|| {
            state
                .loans
                .values()
                .find(|l| l.name.eq_ignore_ascii_case(&loan_id))
        })
        .cloned()
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "LOAN_NOT_FOUND", "loan not found"))?;
    let lender_public = state
        .wallets
        .get(&l.lender_wallet_id)
        .is_some_and(|wallet| super::wallets::wallet_is_public(&state, wallet));
    let borrower_public = state
        .wallets
        .get(&l.borrower_wallet_id)
        .is_some_and(|wallet| super::wallets::wallet_is_public(&state, wallet));
    if !lender_public || !borrower_public {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "PRIVATE_LOAN",
            "loan details are private because at least one participant wallet is not in a public region",
        ));
    }
    serde_json::to_value(l).map(Json).map_err(|e| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "SERIALIZATION_ERROR",
            e.to_string(),
        )
    })
}

/// Returns the deterministic AuthRatio and remaining unsecured lending capacity
/// for a wallet/token pair using the current committed ledger snapshot.
pub async fn get_borrowing_power(
    State(app): State<ApiAppState>,
    Path((wallet_id, token_id)): Path<(String, String)>,
) -> ApiResult<Json<BorrowingPower>> {
    let snapshot = app.backend.state_snapshot().await;
    super::wallets::require_public_wallet(&snapshot, &wallet_id)?;
    let capacity = compute_borrowing_power(&snapshot, &wallet_id, &token_id, now_ms())
        .map_err(ApiError::from)?;
    Ok(Json(capacity))
}

/// Returns the deterministic, evidence-backed AuthRatio profile for a wallet
/// and token. Scores are computed from committed activity, loan outcomes,
/// projections, stake exits and authenticated network participation.
pub async fn get_auth_ratio_profile(
    State(app): State<ApiAppState>,
    Path((wallet_id, token_id)): Path<(String, String)>,
) -> ApiResult<Json<evechain_types::AuthRatioProfile>> {
    let snapshot = app.backend.state_snapshot().await;
    super::wallets::require_public_wallet(&snapshot, &wallet_id)?;
    let profile = compute_auth_ratio_profile(&snapshot, &wallet_id, &token_id, now_ms())
        .map_err(ApiError::from)?;
    Ok(Json(profile))
}

/// Read private loan details for one of its participant wallets using a
/// signed View request bound to this loan's detail resource.
pub async fn get_loan_authorized(
    State(app): State<ApiAppState>,
    Path(loan_id): Path<String>,
    Json(request): Json<SignedWalletViewRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    let loan = state
        .loans
        .get(&loan_id)
        .or_else(|| {
            state
                .loans
                .values()
                .find(|loan| loan.name.eq_ignore_ascii_case(&loan_id))
        })
        .cloned()
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "LOAN_NOT_FOUND", "loan not found"))?;
    if request.wallet_id != loan.lender_wallet_id
        && request.wallet_id != loan.borrower_wallet_id
    {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "NOT_LOAN_PARTICIPANT",
            "private loan details may only be read by a lender or borrower wallet",
        ));
    }
    super::wallets::authorize_wallet_view(&state, &request.wallet_id, "LOAN_DETAILS", &request)?;
    serde_json::to_value(loan).map(Json).map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "SERIALIZATION_ERROR",
            error.to_string(),
        )
    })
}

pub async fn get_borrowing_power_authorized(
    State(app): State<ApiAppState>,
    Path((wallet_id, token_id)): Path<(String, String)>,
    Json(request): Json<SignedWalletViewRequest>,
) -> ApiResult<Json<BorrowingPower>> {
    let snapshot = app.backend.state_snapshot().await;
    super::wallets::authorize_wallet_view(&snapshot, &wallet_id, "BORROWING_POWER", &request)?;
    let capacity = compute_borrowing_power(&snapshot, &wallet_id, &token_id, now_ms())
        .map_err(ApiError::from)?;
    Ok(Json(capacity))
}

pub async fn get_auth_ratio_profile_authorized(
    State(app): State<ApiAppState>,
    Path((wallet_id, token_id)): Path<(String, String)>,
    Json(request): Json<SignedWalletViewRequest>,
) -> ApiResult<Json<evechain_types::AuthRatioProfile>> {
    let snapshot = app.backend.state_snapshot().await;
    super::wallets::authorize_wallet_view(&snapshot, &wallet_id, "AUTH_RATIO", &request)?;
    let profile = compute_auth_ratio_profile(&snapshot, &wallet_id, &token_id, now_ms())
        .map_err(ApiError::from)?;
    Ok(Json(profile))
}
