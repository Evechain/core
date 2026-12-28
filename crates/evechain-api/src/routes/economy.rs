use crate::state::ApiAppState;
use axum::extract::{Path, State};
use axum::Json;
use evechain_types::now_ms;
use serde_json::json;
use std::collections::BTreeMap;

fn wallet_id_is_public(state: &evechain_core::state::NetworkLedgerState, wallet_id: &str) -> bool {
    state
        .wallets
        .get(wallet_id)
        .is_some_and(|wallet| super::wallets::wallet_is_public(state, wallet))
}

fn insurance_pool_is_public(
    state: &evechain_core::state::NetworkLedgerState,
    pool: &evechain_types::InsurancePool,
) -> bool {
    wallet_id_is_public(state, &pool.owner_wallet_id)
        && pool
            .provider_contributions
            .keys()
            .all(|wallet_id| wallet_id_is_public(state, wallet_id))
        && pool
            .provider_rewards_accrued
            .keys()
            .all(|wallet_id| wallet_id_is_public(state, wallet_id))
}

pub async fn list_dimensions(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    let state = app.backend.state_snapshot().await;
    let dimensions: Vec<_> = state
        .resource_dimensions
        .values()
        .filter(|dimension| wallet_id_is_public(&state, &dimension.issuer_wallet_id))
        .collect();
    Json(json!({ "dimensions": dimensions, "count": dimensions.len() }))
}

pub async fn list_market_orders(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    let state = app.backend.state_snapshot().await;
    let orders: Vec<_> = state
        .resource_market_orders
        .values()
        .filter(|order| wallet_id_is_public(&state, &order.wallet_id))
        .collect();
    Json(json!({ "orders": orders, "count": orders.len() }))
}

pub async fn list_market_trades(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    let state = app.backend.state_snapshot().await;
    let trades: Vec<_> = state
        .resource_market_trades
        .values()
        .filter(|trade| {
            wallet_id_is_public(&state, &trade.buyer_wallet_id)
                && wallet_id_is_public(&state, &trade.seller_wallet_id)
        })
        .collect();
    Json(json!({ "trades": trades, "count": trades.len() }))
}

pub async fn list_stakes(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    let state = app.backend.state_snapshot().await;
    let stakes: Vec<_> = state
        .stakes
        .values()
        .filter(|stake| wallet_id_is_public(&state, &stake.wallet_id))
        .collect();
    Json(json!({ "stakes": stakes, "count": stakes.len() }))
}

pub async fn list_projections(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    let state = app.backend.state_snapshot().await;
    let projections: Vec<_> = state
        .projections
        .values()
        .filter(|projection| {
            wallet_id_is_public(&state, &projection.wallet_id)
                && wallet_id_is_public(&state, &projection.payout_wallet_id)
        })
        .collect();
    Json(json!({ "projections": projections, "count": projections.len() }))
}

pub async fn list_insurance_pools(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    let state = app.backend.state_snapshot().await;
    let pools: Vec<_> = state
        .insurance_pools
        .values()
        .filter(|pool| insurance_pool_is_public(&state, pool))
        .collect();
    Json(json!({ "insurance_pools": pools, "count": pools.len() }))
}

/// Returns a wallet's complete visible vector: legacy token dimensions plus
/// every registered extensible resource dimension.
fn wallet_vector_response(
    state: &evechain_core::state::NetworkLedgerState,
    wallet_id: &str,
) -> Json<serde_json::Value> {
    let full_resource_vector = state
        .resource_balances
        .get(wallet_id)
        .map(|record| record.vector.clone())
        .unwrap_or_default();
    let mut resource_vector = full_resource_vector.clone();
    let mut visible_dimensions = BTreeMap::new();
    for (dimension_id, dimension) in &state.resource_dimensions {
        if wallet_id_is_public(state, &dimension.issuer_wallet_id) {
            visible_dimensions.insert(dimension_id.clone(), dimension.clone());
        } else {
            // The amount is read from this same immutable vector, so subtracting
            // it from the clone cannot underflow; this removes the private unit
            // from public valuation and response fields.
            let hidden_amount = resource_vector.get(dimension_id);
            if hidden_amount > 0 {
                let canonical_id = if dimension_id == "currency" {
                    "token"
                } else {
                    dimension_id.as_str()
                };
                let _ = resource_vector.checked_sub(canonical_id, hidden_amount);
            }
        }
    }

    let vector = json!({
        "token": resource_vector.get("token").to_string(),
        "compute": resource_vector.get("compute").to_string(),
        "energy": resource_vector.get("energy").to_string(),
        "authratio": resource_vector.get("authratio").to_string(),
    });

    let mut token_assets = BTreeMap::new();
    let mut token_components = BTreeMap::new();
    for token in state
        .tokens
        .values()
        .filter(|token| super::wallets::token_is_public(state, token))
    {
        if let Some(balance) = state.get_balance(&token.token_id, wallet_id) {
            token_assets.insert(token.token_id.clone(), balance.vector.token.to_string());
            token_components.insert(
                token.token_id.clone(),
                json!({
                    "symbol": token.symbol,
                    "token": balance.vector.token.to_string(),
                    "compute": balance.vector.compute.to_string(),
                    "energy": balance.vector.energy.to_string(),
                    "authratio": balance.vector.auth_ratio_au.to_string()
                }),
            );
        }
    }

    let valuation_time_ms = now_ms();
    let magnitude = resource_vector
        .magnitude_base_units_at(&visible_dimensions, valuation_time_ms)
        .ok()
        .map(|value| value.to_string());
    let direction = resource_vector
        .direction_bps_at(&visible_dimensions, valuation_time_ms)
        .ok()
        .unwrap_or_default();
    let market_prices = visible_dimensions
        .iter()
        .map(|(id, dimension)| {
            (
                id.clone(),
                dimension
                    .effective_unit_value_base_at(valuation_time_ms)
                    .to_string(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let market_price_metadata = visible_dimensions
        .iter()
        .map(|(id, dimension)| {
            (
                id.clone(),
                json!({
                    "market_price_base": dimension.market_price_base.map(|value| value.to_string()),
                    "market_price_updated_at_ms": dimension.market_price_updated_at_ms,
                    "market_price_age_ms": dimension.market_price_age_ms(valuation_time_ms),
                    "market_price_fresh": dimension.market_price_is_fresh_at(valuation_time_ms),
                    "effective_unit_value_base": dimension
                        .effective_unit_value_base_at(valuation_time_ms)
                        .to_string(),
                    "fallback_unit_value_base": dimension.unit_value_base.to_string()
                }),
            )
        })
        .collect::<BTreeMap<_, _>>();

    let authratio_accruals = state
        .auth_ratio_accruals
        .values()
        .filter(|checkpoint| checkpoint.wallet_id == wallet_id)
        .collect::<Vec<_>>();

    Json(json!({
        "wallet_id": wallet_id,
        "vector": vector,
        "authratio_accruals": authratio_accruals,
        "token_assets": token_assets,
        "token_components": token_components,
        "resource_magnitude_base_units": magnitude,
        "resource_direction_bps": direction,
        "market_prices_token_base": market_prices,
        "market_price_metadata": market_price_metadata,
        "valuation_time_ms": valuation_time_ms,
        "updated_at_ms": state.resource_balances.get(wallet_id).map(|balance| balance.updated_at_ms)
    }))
}

pub async fn get_wallet_vector(
    State(app): State<ApiAppState>,
    Path(wallet_id): Path<String>,
) -> crate::errors::ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    super::wallets::require_public_wallet(&state, &wallet_id)?;
    Ok(wallet_vector_response(&state, &wallet_id))
}

pub async fn get_wallet_vector_authorized(
    State(app): State<ApiAppState>,
    Path(wallet_id): Path<String>,
    Json(request): Json<evechain_types::SignedWalletViewRequest>,
) -> crate::errors::ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    super::wallets::authorize_wallet_view(&state, &wallet_id, "VECTOR", &request)?;
    Ok(wallet_vector_response(&state, &wallet_id))
}

pub async fn list_insurance_coverages(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    let state = app.backend.state_snapshot().await;
    let coverages: Vec<_> = state
        .insurance_coverages
        .values()
        .filter(|coverage| {
            wallet_id_is_public(&state, &coverage.insured_wallet_id)
                && state
                    .insurance_pools
                    .get(&coverage.pool_id)
                    .is_some_and(|pool| insurance_pool_is_public(&state, pool))
        })
        .collect();
    Json(json!({ "coverages": coverages, "count": coverages.len() }))
}

pub async fn list_loan_obligations(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    let state = app.backend.state_snapshot().await;
    let obligations: Vec<_> = state
        .loan_obligations
        .values()
        .filter(|obligation| {
            wallet_id_is_public(&state, &obligation.borrower_wallet_id)
                && obligation
                    .holdings
                    .keys()
                    .all(|wallet_id| wallet_id_is_public(&state, wallet_id))
        })
        .collect();
    Json(json!({ "loan_obligations": obligations, "count": obligations.len() }))
}
