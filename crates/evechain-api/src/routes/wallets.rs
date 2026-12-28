use crate::authentication::SignedOperationHttpRequest;
use crate::errors::{ApiError, ApiResult};
use crate::state::ApiAppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use evechain_core::state::{NetworkLedgerState, TransactionReceipt};
use evechain_types::{
    NetworkOperation, SignedWalletViewRequest, Visibility, WalletEntity, WalletPermission,
};

fn resolve_wallet<'a>(
    state: &'a NetworkLedgerState,
    wallet_ref: &str,
) -> ApiResult<&'a WalletEntity> {
    state
        .wallets
        .get(wallet_ref)
        .or_else(|| {
            state
                .wallets
                .values()
                .find(|wallet| wallet.name.eq_ignore_ascii_case(wallet_ref))
        })
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::NOT_FOUND,
                "WALLET_NOT_FOUND",
                "wallet not found",
            )
        })
}

pub(crate) fn wallet_is_public(state: &NetworkLedgerState, wallet: &WalletEntity) -> bool {
    state.regions.get(&wallet.region_id).is_some_and(|region| {
        region.visibility == Visibility::Public
            && state
                .spaces
                .get(&region.space_id)
                .is_some_and(|space| space.visibility == Visibility::Public)
    })
}

pub(crate) fn wallet_id_is_public(state: &NetworkLedgerState, wallet_id: &str) -> bool {
    state
        .wallets
        .get(wallet_id)
        .is_some_and(|wallet| wallet_is_public(state, wallet))
}

pub(crate) fn region_is_public(state: &NetworkLedgerState, region_id: &str) -> bool {
    state.regions.get(region_id).is_some_and(|region| {
        region.visibility == Visibility::Public && space_is_public(state, &region.space_id)
    })
}

pub(crate) fn space_is_public(state: &NetworkLedgerState, space_id: &str) -> bool {
    state
        .spaces
        .get(space_id)
        .is_some_and(|space| space.visibility == Visibility::Public)
}

pub(crate) fn token_is_public(
    state: &NetworkLedgerState,
    token: &evechain_types::TokenEntity,
) -> bool {
    region_is_public(state, &token.region_id)
        && space_is_public(state, &token.space_id)
        && wallet_id_is_public(state, &token.wallet_id)
}

pub(crate) fn contract_is_public(
    state: &NetworkLedgerState,
    contract: &evechain_types::VContractEntity,
) -> bool {
    let has_scope = contract.region_id.is_some() || contract.space_id.is_some();
    has_scope
        && contract
            .region_id
            .as_deref()
            .is_none_or(|region_id| region_is_public(state, region_id))
        && contract
            .space_id
            .as_deref()
            .is_none_or(|space_id| space_is_public(state, space_id))
}

pub(crate) fn loan_is_public(
    state: &NetworkLedgerState,
    loan: &evechain_types::VLoanEntity,
) -> bool {
    wallet_id_is_public(state, &loan.lender_wallet_id)
        && wallet_id_is_public(state, &loan.borrower_wallet_id)
}

fn asset_is_public(state: &NetworkLedgerState, asset_id: &str) -> bool {
    if let Some(token_id) = asset_id.strip_prefix("TOKEN:") {
        return state
            .tokens
            .get(token_id)
            .is_some_and(|token| token_is_public(state, token));
    }
    if let Some(dimension_id) = asset_id.strip_prefix("RESOURCE:") {
        return state
            .resource_dimensions
            .get(dimension_id)
            .is_some_and(|dimension| wallet_id_is_public(state, &dimension.issuer_wallet_id));
    }
    false
}

fn locked_position_is_public(
    state: &NetworkLedgerState,
    wallet_id: &str,
    position: &evechain_types::WalletLockedPosition,
) -> bool {
    if !asset_is_public(state, &position.asset_id) {
        return false;
    }
    match position.kind.as_str() {
        "STAKE" => state
            .stakes
            .get(&position.position_id)
            .is_some_and(|stake| {
                stake.wallet_id == wallet_id && wallet_id_is_public(state, &stake.wallet_id)
            }),
        "PROJECTION_ESCROW" => {
            state
                .projections
                .get(&position.position_id)
                .is_some_and(|projection| {
                    projection.wallet_id == wallet_id
                        && wallet_id_is_public(state, &projection.wallet_id)
                        && wallet_id_is_public(state, &projection.payout_wallet_id)
                })
        }
        "LOAN_COLLATERAL" => state
            .loans
            .get(&position.position_id)
            .is_some_and(|loan| loan_is_public(state, loan)),
        "MARKET_ORDER_ESCROW" => state
            .resource_market_orders
            .get(&position.position_id)
            .is_some_and(|order| {
                order.wallet_id == wallet_id && wallet_id_is_public(state, &order.wallet_id)
            }),
        "INSURANCE_PROVIDER_CAPITAL" => state
            .insurance_pools
            .get(&position.position_id)
            .is_some_and(|pool| {
                wallet_id_is_public(state, &pool.owner_wallet_id)
                    && pool
                        .provider_contributions
                        .keys()
                        .all(|id| wallet_id_is_public(state, id))
                    && pool
                        .provider_rewards_accrued
                        .keys()
                        .all(|id| wallet_id_is_public(state, id))
            }),
        _ => false,
    }
}

pub(crate) fn sanitize_public_wallet_account(
    state: &NetworkLedgerState,
    account: &mut evechain_types::WalletAccountSnapshot,
) {
    account.token_balances.retain(|token_id, _| {
        state
            .tokens
            .get(token_id)
            .is_some_and(|token| token_is_public(state, token))
    });
    for holding in account.token_balances.values_mut() {
        holding.legacy_token_components.retain(|dimension_id, _| {
            state
                .resource_dimensions
                .get(dimension_id)
                .is_some_and(|dimension| wallet_id_is_public(state, &dimension.issuer_wallet_id))
        });
    }
    account.shared_resources.retain(|dimension_id, _| {
        if dimension_id == "token" && !state.resource_dimensions.contains_key(dimension_id) {
            return true;
        }
        state
            .resource_dimensions
            .get(dimension_id)
            .is_some_and(|dimension| wallet_id_is_public(state, &dimension.issuer_wallet_id))
    });
    if let Some(native_token_dimension) = state.resource_dimensions.get("token") {
        if !wallet_id_is_public(state, &native_token_dimension.issuer_wallet_id) {
            account.native_token_balance = "0".to_string();
        }
    }
    account
        .locked_positions
        .retain(|position| locked_position_is_public(state, &account.wallet_id, position));
    account.loan_obligations.retain(|obligation| {
        state
            .loans
            .get(&obligation.loan_id)
            .is_some_and(|loan| loan_is_public(state, loan))
            && state
                .loan_obligations
                .get(&obligation.loan_id)
                .is_some_and(|tag| {
                    wallet_id_is_public(state, &tag.borrower_wallet_id)
                        && tag
                            .holdings
                            .keys()
                            .all(|wallet_id| wallet_id_is_public(state, wallet_id))
                })
    });
}

/// Unauthenticated wallet reads are limited to wallets in explicitly public
/// regions. Missing or unknown region metadata fails closed.
pub(crate) fn require_public_wallet(
    state: &NetworkLedgerState,
    wallet_ref: &str,
) -> ApiResult<WalletEntity> {
    let wallet = resolve_wallet(state, wallet_ref)?;
    if !wallet_is_public(state, wallet) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "PRIVATE_WALLET",
            "wallet reads require an authenticated View permission because the wallet is not in a public region",
        ));
    }
    Ok(wallet.clone())
}

/// Verifies a request scoped to a single wallet projection. The signature
/// binds the network, wallet, resource, request ID, timestamp and nonce.
pub(crate) fn authorize_wallet_view(
    state: &NetworkLedgerState,
    wallet_ref: &str,
    resource: &str,
    request: &SignedWalletViewRequest,
) -> ApiResult<WalletEntity> {
    request
        .validate_context(
            &state.network_id,
            wallet_ref,
            resource,
            evechain_types::now_ms(),
        )
        .map_err(ApiError::from)?;
    let wallet = resolve_wallet(state, wallet_ref)?;
    evechain_core::authorization::authorize_wallet_request(
        state,
        evechain_core::authorization::WalletAuthorizationRequest::Permission {
            wallet_id: &wallet.wallet_id,
            actor_pubkey: &request.actor_pubkey,
            permission: WalletPermission::View,
            asset_scope_id: None,
            amount: None,
            timestamp_ms: request.timestamp_ms,
        },
    )
    .map_err(ApiError::from)?;
    Ok(wallet.clone())
}

pub async fn list_wallets(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    let state = app.backend.state_snapshot().await;
    let wallets: Vec<_> = state
        .wallets
        .values()
        .filter(|wallet| wallet_is_public(&state, wallet))
        .collect();
    Json(serde_json::json!({ "wallets": wallets, "count": wallets.len() }))
}

pub async fn manage_wallet_key(
    State(app): State<ApiAppState>,
    Json(req): Json<SignedOperationHttpRequest>,
) -> ApiResult<Json<TransactionReceipt>> {
    match &req.operation {
        NetworkOperation::AuthorizeWalletKey { .. }
        | NetworkOperation::RevokeWalletKey { .. }
        | NetworkOperation::RotateWalletKey { .. } => {}
        _ => {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "INVALID_WALLET_KEY_OP",
                "endpoint requires AuthorizeWalletKey, RevokeWalletKey, or RotateWalletKey operation",
            ));
        }
    }
    let receipt = app.backend.submit_signed_operation(req).await?;
    Ok(Json(receipt))
}

pub async fn update_wallet_receive_policy(
    State(app): State<ApiAppState>,
    Json(req): Json<SignedOperationHttpRequest>,
) -> ApiResult<Json<TransactionReceipt>> {
    if !matches!(
        &req.operation,
        NetworkOperation::UpdateWalletReceivePolicy { .. }
    ) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "INVALID_WALLET_POLICY_OP",
            "endpoint requires UpdateWalletReceivePolicy operation",
        ));
    }
    let receipt = app.backend.submit_signed_operation(req).await?;
    Ok(Json(receipt))
}

/// Returns the versioned, ledger-derived trust snapshot for a wallet.
/// Returns one wallet-address view containing every token holding and the
/// wallet-level shared resources, with legacy token-vector coordinates kept
/// in a separately named compatibility field.
pub async fn get_wallet_account(
    State(app): State<ApiAppState>,
    Path(wallet_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    require_public_wallet(&state, &wallet_id)?;
    let mut account = evechain_core::wallet::compute_wallet_account_snapshot(
        &state,
        &wallet_id,
        evechain_types::now_ms(),
    )?;
    sanitize_public_wallet_account(&state, &mut account);
    serde_json::to_value(account).map(Json).map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "SERIALIZATION_ERROR",
            error.to_string(),
        )
    })
}

pub async fn get_wallet_reputation(
    State(app): State<ApiAppState>,
    Path(wallet_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    require_public_wallet(&state, &wallet_id)?;
    let reputation = evechain_core::loans::compute_wallet_reputation_snapshot(
        &state,
        &wallet_id,
        evechain_types::now_ms(),
    )?;
    serde_json::to_value(reputation).map(Json).map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "SERIALIZATION_ERROR",
            error.to_string(),
        )
    })
}

pub async fn get_wallet(
    State(app): State<ApiAppState>,
    Path(wallet_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    let w = require_public_wallet(&state, &wallet_id)?;
    let balances: Vec<_> = state
        .balances
        .values()
        .filter(|balance| {
            balance.wallet_id == w.wallet_id
                && state
                    .tokens
                    .get(&balance.token_id)
                    .is_some_and(|token| token_is_public(&state, token))
        })
        .cloned()
        .collect();
    let mut account = evechain_core::wallet::compute_wallet_account_snapshot(
        &state,
        &w.wallet_id,
        evechain_types::now_ms(),
    )?;
    sanitize_public_wallet_account(&state, &mut account);
    Ok(Json(serde_json::json!({
        "wallet": w,
        "balances": balances,
        "account": account,
    })))
}

/// Authenticated private-wallet details read. The request must carry the
/// wallet owner's signature or an active key with View permission.
pub async fn get_wallet_authorized(
    State(app): State<ApiAppState>,
    Path(wallet_id): Path<String>,
    Json(request): Json<SignedWalletViewRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    let w = authorize_wallet_view(&state, &wallet_id, "DETAILS", &request)?;
    let balances: Vec<_> = state
        .balances
        .values()
        .filter(|balance| balance.wallet_id == w.wallet_id)
        .cloned()
        .collect();
    let account = evechain_core::wallet::compute_wallet_account_snapshot(
        &state,
        &w.wallet_id,
        evechain_types::now_ms(),
    )?;
    Ok(Json(serde_json::json!({
        "wallet": w,
        "balances": balances,
        "account": account,
    })))
}

pub async fn get_wallet_account_authorized(
    State(app): State<ApiAppState>,
    Path(wallet_id): Path<String>,
    Json(request): Json<SignedWalletViewRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    authorize_wallet_view(&state, &wallet_id, "ACCOUNT", &request)?;
    let account = evechain_core::wallet::compute_wallet_account_snapshot(
        &state,
        &wallet_id,
        evechain_types::now_ms(),
    )?;
    serde_json::to_value(account).map(Json).map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "SERIALIZATION_ERROR",
            error.to_string(),
        )
    })
}

pub async fn get_wallet_reputation_authorized(
    State(app): State<ApiAppState>,
    Path(wallet_id): Path<String>,
    Json(request): Json<SignedWalletViewRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    authorize_wallet_view(&state, &wallet_id, "REPUTATION", &request)?;
    let reputation = evechain_core::loans::compute_wallet_reputation_snapshot(
        &state,
        &wallet_id,
        evechain_types::now_ms(),
    )?;
    serde_json::to_value(reputation).map(Json).map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "SERIALIZATION_ERROR",
            error.to_string(),
        )
    })
}

#[cfg(test)]
mod wallet_read_authorization_tests {
    use super::*;

    #[test]
    fn wallet_visibility_requires_an_explicit_public_region() {
        let genesis = evechain_core::state::GenesisConfig::for_profile(
            evechain_types::NetworkProfile::Sandbox,
            "wallet-read-test",
            "Wallet Read Test",
            Vec::new(),
        );
        let mut state = NetworkLedgerState::try_new(&genesis).unwrap();
        let wallet = WalletEntity {
            wallet_id: "wallet-a".to_string(),
            name: "Wallet A".to_string(),
            region_id: "region-a".to_string(),
            space_id: "space-a".to_string(),
            ghost: false,
            owner_pubkey: "owner".to_string(),
            authorized_keys: Default::default(),
            approval_threshold: 1,
            receive_policy: Default::default(),
            created_at_ms: 1,
            version: 1,
        };
        state
            .wallets
            .insert(wallet.wallet_id.clone(), wallet.clone());
        assert!(!wallet_is_public(&state, &wallet));

        state.spaces.insert(
            "space-a".to_string(),
            evechain_types::SpaceEntity {
                space_id: "space-a".to_string(),
                name: "Public Space".to_string(),
                visibility: Visibility::Public,
                ghost: false,
                owner_pubkey: "owner".to_string(),
                created_at_ms: 1,
                version: 1,
                metadata: Default::default(),
            },
        );
        state.regions.insert(
            "region-a".to_string(),
            evechain_types::RegionEntity {
                region_id: "region-a".to_string(),
                space_id: "space-a".to_string(),
                name: "Public Region".to_string(),
                prefix: None,
                title: None,
                visibility: Visibility::Public,
                section: 1,
                ghost: false,
                auth_ratio_bps: 10_000,
                creator_pubkey: "owner".to_string(),
                created_at_ms: 1,
                version: 1,
                metadata: Default::default(),
            },
        );
        assert!(wallet_is_public(&state, &wallet));
        assert!(require_public_wallet(&state, "wallet-a").is_ok());
    }

    #[test]
    fn private_wallet_reads_require_a_fresh_signed_view_permission() {
        let genesis = evechain_core::state::GenesisConfig::for_profile(
            evechain_types::NetworkProfile::Sandbox,
            "wallet-view-auth-test",
            "Wallet View Auth Test",
            Vec::new(),
        );
        let mut state = NetworkLedgerState::try_new(&genesis).unwrap();
        let owner = evechain_types::KeypairMaterial::generate("wallet-owner");
        let viewer = evechain_types::KeypairMaterial::generate("wallet-viewer");
        let wallet = WalletEntity {
            wallet_id: "private-wallet".to_string(),
            name: "Private Wallet".to_string(),
            region_id: "private-region".to_string(),
            space_id: "private-space".to_string(),
            ghost: false,
            owner_pubkey: owner.public_key_hex.clone(),
            authorized_keys: std::collections::BTreeMap::from([(
                viewer.public_key_hex.clone(),
                evechain_types::WalletKeyBinding {
                    public_key_hex: viewer.public_key_hex.clone(),
                    role: "viewer".to_string(),
                    permissions: vec![WalletPermission::View],
                    allowed_token_ids: Vec::new(),
                    max_amount_per_op: None,
                    expires_at_ms: None,
                    revoked: false,
                    revoked_at_ms: None,
                    pop_nonce: None,
                    added_by: owner.public_key_hex.clone(),
                    added_at_ms: 1,
                },
            )]),
            approval_threshold: 1,
            receive_policy: Default::default(),
            created_at_ms: 1,
            version: 1,
        };
        state.wallets.insert(wallet.wallet_id.clone(), wallet);
        let timestamp_ms = evechain_types::now_ms();
        // Derive the test nonce from fresh OS-random key material, not wall-clock
        // time. A signed request nonce must be unpredictable as well as unique.
        let nonce = loop {
            let nonce_seed = evechain_types::KeypairMaterial::generate("wallet-view-nonce");
            let candidate = u64::from_str_radix(&nonce_seed.public_key_hex[..16], 16)
                .expect("generated public-key prefix is hexadecimal");
            if candidate != 0 {
                break candidate;
            }
        };
        let mut request = SignedWalletViewRequest {
            request_id: format!("private-account-read-{nonce}"),
            network_id: state.network_id.clone(),
            wallet_id: "private-wallet".to_string(),
            resource: "ACCOUNT".to_string(),
            actor_pubkey: viewer.public_key_hex.clone(),
            nonce,
            timestamp_ms,
            signature: String::new(),
        };
        request.signature = viewer.sign(&request.signing_bytes().unwrap()).unwrap();

        assert!(authorize_wallet_view(&state, "private-wallet", "ACCOUNT", &request).is_ok());
        assert!(require_public_wallet(&state, "private-wallet").is_err());

        state
            .wallets
            .get_mut("private-wallet")
            .unwrap()
            .authorized_keys
            .get_mut(&viewer.public_key_hex)
            .unwrap()
            .revoked = true;
        assert!(authorize_wallet_view(&state, "private-wallet", "ACCOUNT", &request).is_err());
    }
}

#[cfg(test)]
mod public_wallet_projection_tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn public_wallet_account_fails_closed_for_unregistered_private_assets() {
        let genesis = evechain_core::state::GenesisConfig::for_profile(
            evechain_types::NetworkProfile::Sandbox,
            "wallet-projection-test",
            "Wallet Projection Test",
            Vec::new(),
        );
        let state = NetworkLedgerState::try_new(&genesis).unwrap();
        let mut account = evechain_types::WalletAccountSnapshot {
            wallet_id: "wallet-a".to_string(),
            token_balances: BTreeMap::from([(
                "private-token".to_string(),
                evechain_types::WalletTokenHolding {
                    token_id: "private-token".to_string(),
                    symbol: "SECRET".to_string(),
                    amount: "50".to_string(),
                    legacy_token_components: BTreeMap::from([(
                        "compute".to_string(),
                        "12".to_string(),
                    )]),
                },
            )]),
            native_token_balance: "7".to_string(),
            shared_resources: BTreeMap::from([
                ("compute".to_string(), "12".to_string()),
                ("energy".to_string(), "8".to_string()),
            ]),
            locked_positions: vec![evechain_types::WalletLockedPosition {
                kind: "STAKE".to_string(),
                position_id: "private-stake".to_string(),
                asset_id: "TOKEN:private-token".to_string(),
                amount: "20".to_string(),
                status: "ACTIVE".to_string(),
            }],
            loan_obligations: vec![evechain_types::WalletLoanObligation {
                loan_id: "private-loan".to_string(),
                token_id: "private-token".to_string(),
                held_amount: "5".to_string(),
                total_outstanding: "15".to_string(),
                unbacked_amount: "10".to_string(),
                due_at_ms: None,
                status: evechain_types::LoanObligationStatus::Active,
            }],
            valuation_time_ms: 1,
            token_balance_version: 1,
            resource_balance_version: 1,
            resource_updated_at_ms: 1,
        };

        sanitize_public_wallet_account(&state, &mut account);
        assert!(account.token_balances.is_empty());
        assert!(account.shared_resources.is_empty());
        assert!(account.locked_positions.is_empty());
        assert!(account.loan_obligations.is_empty());
        assert_eq!(account.native_token_balance, "7");
    }
}
