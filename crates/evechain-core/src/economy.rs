use crate::hierarchy::{verify_token_exists, verify_wallet_exists};
use crate::state::NetworkLedgerState;
use crate::supply::verify_token_supply_conservation;
use evechain_types::*;
use std::collections::BTreeMap;

const UNSTAKE_COOLDOWN_MS: u64 = 7 * 24 * 60 * 60 * 1_000;

pub fn stake_escrow_wallet_id(stake_id: &str) -> String {
    format!("stake_escrow::{stake_id}")
}

pub fn projection_escrow_wallet_id(projection_id: &str) -> String {
    format!("projection_escrow::{projection_id}")
}

pub fn insurance_escrow_wallet_id(pool_id: &str) -> String {
    format!("insurance_escrow::{pool_id}")
}

fn resource_reserve_wallet_id(dimension_id: &str) -> String {
    format!("reserve::resource-drain::{dimension_id}")
}

fn stake_reward_wallet_id(asset: &EconomicAsset, risk: StakeRiskClass) -> String {
    format!("stake_rewards::{:?}::{}::{risk:?}", asset, asset.id())
}

fn economic_state_hash(state: &NetworkLedgerState) -> EResult<String> {
    // Preserve the original vector-economy commitment for historical events
    // until one of the new market/accrual registries is activated. The extended
    // commitment becomes mandatory as soon as any new registry record exists.
    if state.resource_market_orders.is_empty()
        && state.resource_market_trades.is_empty()
        && state.auth_ratio_accruals.is_empty()
    {
        return Ok(blake3_hex(&canonical_json_bytes(&(
            &state.resource_dimensions,
            &state.resource_balances,
            &state.stakes,
            &state.projections,
            &state.insurance_pools,
            &state.insurance_coverages,
            &state.loan_obligations,
        ))?));
    }
    Ok(blake3_hex(&canonical_json_bytes(&(
        &state.resource_dimensions,
        &state.resource_balances,
        &state.stakes,
        &state.projections,
        &state.insurance_pools,
        &state.insurance_coverages,
        &state.loan_obligations,
        &state.resource_market_orders,
        &state.resource_market_trades,
        &state.auth_ratio_accruals,
    ))?))
}

fn is_active_signer(state: &NetworkLedgerState, actor_pubkey: &str) -> bool {
    state
        .signers
        .iter()
        .any(|signer| signer.active && signer.signer_pubkey_hex == actor_pubkey)
}

fn verify_asset_exists(state: &NetworkLedgerState, asset: &EconomicAsset) -> EResult<()> {
    match asset {
        EconomicAsset::Token(token_id) => {
            verify_token_exists(state, token_id)?;
        }
        EconomicAsset::Resource(dimension_id) => {
            if !state.resource_dimensions.contains_key(dimension_id) {
                return Err(EvechainError::NotFound(format!(
                    "resource dimension {dimension_id} not found"
                )));
            }
        }
    }
    Ok(())
}

pub(crate) fn verify_wallet_receive_policy(
    state: &NetworkLedgerState,
    receiving_wallet_id: &str,
    from_wallet_id: &str,
    actor_pubkey: &str,
) -> EResult<()> {
    crate::authorization::authorize_wallet_request(
        state,
        crate::authorization::WalletAuthorizationRequest::ReceivePolicy {
            wallet_id: receiving_wallet_id,
            from_wallet_id,
            actor_pubkey,
            cosigner_pubkeys: &[],
            timestamp_ms: 0,
        },
    )
    .map(|_| ())
}

pub(crate) fn verify_wallet_permission(
    state: &NetworkLedgerState,
    wallet_id: &str,
    actor_pubkey: &str,
    permission: WalletPermission,
    asset_scope_id: Option<&str>,
    amount: Option<u128>,
    timestamp_ms: u64,
) -> EResult<()> {
    let decision = crate::authorization::authorize_wallet_request(
        state,
        crate::authorization::WalletAuthorizationRequest::Permission {
            wallet_id,
            actor_pubkey,
            permission,
            asset_scope_id,
            amount,
            timestamp_ms,
        },
    )?;
    if matches!(
        permission,
        WalletPermission::Send
            | WalletPermission::Drain
            | WalletPermission::LoanInteract
            | WalletPermission::ManageKeys
    ) && decision.required_approvals > 1
    {
        return Err(EvechainError::Authorization(format!(
            "wallet {} requires {} approvals; this economic action does not carry wallet cosignatures, refusing the operation",
            decision.wallet_id, decision.required_approvals
        )));
    }
    Ok(())
}

fn asset_scope_id(asset: &EconomicAsset) -> String {
    // Keep token IDs in their legacy bare form, but namespace resource dimensions
    // so a delegated key cannot confuse a resource with a token of the same name.
    match asset {
        EconomicAsset::Token(id) => id.clone(),
        EconomicAsset::Resource(dimension_id) => format!("RESOURCE:{dimension_id}"),
    }
}

/// Common key/asset authorization used by token, resource, contract, loan,
/// projection and market spend paths. Multisig-capable callers validate their
/// cosignatures immediately after this per-key check.
pub(crate) fn verify_asset_key_permission(
    state: &NetworkLedgerState,
    asset: &EconomicAsset,
    wallet_id: &str,
    actor_pubkey: &str,
    permission: WalletPermission,
    amount: Option<u128>,
    timestamp_ms: u64,
) -> EResult<()> {
    let scope = asset_scope_id(asset);
    crate::authorization::authorize_wallet_request(
        state,
        crate::authorization::WalletAuthorizationRequest::Permission {
            wallet_id,
            actor_pubkey,
            permission,
            asset_scope_id: Some(&scope),
            amount,
            timestamp_ms,
        },
    )
    .map(|_| ())
}

pub(crate) fn verify_asset_permission(
    state: &NetworkLedgerState,
    asset: &EconomicAsset,
    wallet_id: &str,
    actor_pubkey: &str,
    permission: WalletPermission,
    amount: Option<u128>,
    timestamp_ms: u64,
) -> EResult<()> {
    let scope = asset_scope_id(asset);
    let decision = crate::authorization::authorize_wallet_request(
        state,
        crate::authorization::WalletAuthorizationRequest::Permission {
            wallet_id,
            actor_pubkey,
            permission,
            asset_scope_id: Some(&scope),
            amount,
            timestamp_ms,
        },
    )?;
    if matches!(
        permission,
        WalletPermission::Send
            | WalletPermission::Drain
            | WalletPermission::LoanInteract
            | WalletPermission::ManageKeys
    ) && decision.required_approvals > 1
    {
        return Err(EvechainError::Authorization(format!(
            "wallet {} requires {} approvals; this economic action does not carry wallet cosignatures, refusing the operation",
            decision.wallet_id, decision.required_approvals
        )));
    }
    Ok(())
}

/// Verifies the payout-wallet approvals that authorize a projection to
/// debit that wallet later. The signed mandate is a one-projection agreement;
/// the active network signer that proposes creation cannot manufacture consent.
fn verify_projection_payout_mandate(
    state: &NetworkLedgerState,
    mandate: &ProjectionPayoutMandate,
    timestamp_ms: u64,
) -> EResult<()> {
    mandate.validate()?;
    verify_wallet_exists(state, &mandate.source_wallet_id)?;
    if timestamp_ms >= mandate.expires_at_ms {
        return Err(EvechainError::Authorization(
            "projection payout mandate has expired".to_string(),
        ));
    }
    let payout_wallet = verify_wallet_exists(state, &mandate.payout_wallet_id)?;
    let signing_bytes = mandate.signing_bytes(&state.network_id, &state.protocol_version)?;
    let mut approvers = std::collections::BTreeSet::new();
    for (public_key, signature) in &mandate.approvals {
        if !approvers.insert(public_key.as_str()) {
            return Err(EvechainError::Authorization(
                "projection payout mandate contains a duplicate wallet approver".to_string(),
            ));
        }
        verify_asset_key_permission(
            state,
            &mandate.asset,
            &payout_wallet.wallet_id,
            public_key,
            WalletPermission::Send,
            Some(mandate.max_gain),
            timestamp_ms,
        )?;
        verify_ed25519(public_key, &signing_bytes, signature)?;
    }
    if approvers.len() < payout_wallet.approval_threshold as usize {
        return Err(EvechainError::Authorization(format!(
            "projection payout mandate has {} approvals; wallet {} requires {}",
            approvers.len(),
            payout_wallet.wallet_id,
            payout_wallet.approval_threshold
        )));
    }
    Ok(())
}

fn verify_projection_settlement_approvals(
    state: &NetworkLedgerState,
    projection: &ProjectionPosition,
    outcome: &ProjectionSettlementOutcome<'_>,
    approvals: &[(String, String)],
    timestamp_ms: u64,
) -> EResult<()> {
    let wallet = verify_wallet_exists(state, &projection.payout_wallet_id)?;
    let mandate = &projection.payout_mandate;
    let signing_bytes =
        mandate.settlement_signing_bytes(&state.network_id, &state.protocol_version, outcome)?;
    let mut approvers = std::collections::BTreeSet::new();
    for (public_key, signature) in approvals {
        if !approvers.insert(public_key.as_str()) {
            return Err(EvechainError::Authorization(
                "projection settlement contains a duplicate payout-wallet approver".to_string(),
            ));
        }
        verify_asset_key_permission(
            state,
            &projection.asset,
            &wallet.wallet_id,
            public_key,
            WalletPermission::Send,
            Some(outcome.gain),
            timestamp_ms,
        )?;
        verify_ed25519(public_key, &signing_bytes, signature)?;
    }
    if approvers.len() < wallet.approval_threshold as usize {
        return Err(EvechainError::Authorization(format!(
            "projection settlement has {} payout-wallet approvals; wallet {} requires {}",
            approvers.len(),
            wallet.wallet_id,
            wallet.approval_threshold
        )));
    }
    Ok(())
}

fn balance_version_next(version: u64) -> EResult<u64> {
    version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("economic balance version overflow".to_string()))
}

fn debit_asset(
    state: &mut NetworkLedgerState,
    asset: &EconomicAsset,
    wallet_id: &str,
    amount: u128,
    timestamp_ms: u64,
) -> EResult<()> {
    if amount == 0 {
        return Err(EvechainError::Validation(
            "economic asset movement must be positive".to_string(),
        ));
    }
    match asset {
        EconomicAsset::Token(token_id) => {
            verify_token_exists(state, token_id)?;
            let key = NetworkLedgerState::balance_key(token_id, wallet_id);
            let mut balance = state.balances.get(&key).cloned().ok_or_else(|| {
                EvechainError::InsufficientBalance(format!(
                    "wallet {wallet_id} has no balance for token {token_id}"
                ))
            })?;
            balance.vector = balance.vector.checked_sub_token(amount)?;
            balance.updated_at_ms = timestamp_ms;
            balance.version = balance_version_next(balance.version)?;
            state.balances.insert(key, balance);
        }
        EconomicAsset::Resource(dimension_id) => {
            if !state.resource_dimensions.contains_key(dimension_id) {
                return Err(EvechainError::NotFound(format!(
                    "resource dimension {dimension_id} not found"
                )));
            }
            let mut balance =
                state
                    .resource_balances
                    .get(wallet_id)
                    .cloned()
                    .unwrap_or(ResourceVectorBalance {
                        wallet_id: wallet_id.to_string(),
                        vector: ResourceVector::default(),
                        updated_at_ms: timestamp_ms,
                        version: 0,
                    });
            balance.vector.checked_sub(dimension_id, amount)?;
            balance.updated_at_ms = timestamp_ms;
            balance.version = balance_version_next(balance.version)?;
            state
                .resource_balances
                .insert(wallet_id.to_string(), balance);
        }
    }
    Ok(())
}

pub(crate) fn credit_token_balance_staged(
    state: &mut NetworkLedgerState,
    token_id: &str,
    wallet_id: &str,
    amount: u128,
    timestamp_ms: u64,
) -> EResult<()> {
    if amount == 0 {
        return Ok(());
    }
    verify_token_exists(state, token_id)?;
    let key = NetworkLedgerState::balance_key(token_id, wallet_id);
    let mut balance = state
        .balances
        .get(&key)
        .cloned()
        .unwrap_or(TokenBalanceRecord {
            token_id: token_id.to_string(),
            wallet_id: wallet_id.to_string(),
            vector: TokenVector::zero(),
            updated_at_ms: timestamp_ms,
            version: 0,
        });
    balance.vector = balance.vector.checked_add_token(amount)?;
    balance.updated_at_ms = timestamp_ms;
    balance.version = balance_version_next(balance.version)?;
    state.balances.insert(key, balance);
    Ok(())
}

fn credit_asset(
    state: &mut NetworkLedgerState,
    asset: &EconomicAsset,
    wallet_id: &str,
    amount: u128,
    timestamp_ms: u64,
) -> EResult<()> {
    if amount == 0 {
        return Ok(());
    }
    match asset {
        EconomicAsset::Token(token_id) => {
            credit_token_balance_staged(state, token_id, wallet_id, amount, timestamp_ms)?;
            if !verify_token_supply_conservation(state, token_id)? {
                return Err(EvechainError::Validation(format!(
                    "token supply conservation failed while crediting {token_id}"
                )));
            }
        }
        EconomicAsset::Resource(dimension_id) => {
            if !state.resource_dimensions.contains_key(dimension_id) {
                return Err(EvechainError::NotFound(format!(
                    "resource dimension {dimension_id} not found"
                )));
            }
            let mut balance =
                state
                    .resource_balances
                    .get(wallet_id)
                    .cloned()
                    .unwrap_or(ResourceVectorBalance {
                        wallet_id: wallet_id.to_string(),
                        vector: ResourceVector::default(),
                        updated_at_ms: timestamp_ms,
                        version: 0,
                    });
            balance.vector.checked_add(dimension_id, amount)?;
            balance.updated_at_ms = timestamp_ms;
            balance.version = balance_version_next(balance.version)?;
            state
                .resource_balances
                .insert(wallet_id.to_string(), balance);
        }
    }
    Ok(())
}

/// Checks wallet owner/key/delegate scope and amount limits at the debit
/// boundary, immediately before the balance mutation. The proposer key is
/// passed only as the authenticated actor; it never grants wallet consent.
pub(crate) struct WalletDebitAuthorizationRequest<'a> {
    pub asset: &'a EconomicAsset,
    pub wallet_id: &'a str,
    pub actor_pubkey: &'a str,
    pub permission: WalletPermission,
    pub amount: u128,
    pub verified_cosigner_pubkeys: &'a [&'a str],
    pub timestamp_ms: u64,
}

/// Evaluates wallet consent and multisig evidence at the actual debit boundary.
pub(crate) fn authorize_wallet_debit(
    state: &NetworkLedgerState,
    request: WalletDebitAuthorizationRequest<'_>,
) -> EResult<()> {
    let WalletDebitAuthorizationRequest {
        asset,
        wallet_id,
        actor_pubkey,
        permission,
        amount,
        verified_cosigner_pubkeys,
        timestamp_ms,
    } = request;
    let scope = asset_scope_id(asset);
    let decision = crate::authorization::authorize_wallet_request(
        state,
        crate::authorization::WalletAuthorizationRequest::Permission {
            wallet_id,
            actor_pubkey,
            permission,
            asset_scope_id: Some(&scope),
            amount: Some(amount),
            timestamp_ms,
        },
    )?;
    if matches!(
        permission,
        WalletPermission::Send
            | WalletPermission::Drain
            | WalletPermission::LoanInteract
            | WalletPermission::ManageKeys
    ) && decision.required_approvals > 1
    {
        let mut approvers = std::collections::BTreeSet::new();
        approvers.insert(actor_pubkey);
        approvers.extend(verified_cosigner_pubkeys.iter().copied());
        if approvers.len() < decision.required_approvals as usize {
            return Err(EvechainError::Authorization(format!(
                "wallet {} requires {} approvals; debit boundary received {} verified approvers",
                decision.wallet_id,
                decision.required_approvals,
                approvers.len()
            )));
        }
    }
    Ok(())
}

/// Authenticated, typed input for an atomic wallet-originated asset movement.
pub(crate) struct WalletAssetMovementRequest<'a> {
    pub asset: &'a EconomicAsset,
    pub from_wallet_id: &'a str,
    pub to_wallet_id: &'a str,
    pub actor_pubkey: &'a str,
    pub permission: WalletPermission,
    pub amount: u128,
    pub timestamp_ms: u64,
}

/// Atomic wallet-originated asset movement. This is the required path for
/// direct user debits: authorization is evaluated against the same staged
/// pre-state immediately before the debit and credit are applied.
pub(crate) fn move_wallet_asset(
    state: &mut NetworkLedgerState,
    request: WalletAssetMovementRequest<'_>,
) -> EResult<()> {
    let WalletAssetMovementRequest {
        asset,
        from_wallet_id,
        to_wallet_id,
        actor_pubkey,
        permission,
        amount,
        timestamp_ms,
    } = request;
    if from_wallet_id == to_wallet_id {
        return Err(EvechainError::Validation(
            "economic asset movement requires distinct wallets".to_string(),
        ));
    }
    let mut staged = state.clone();
    authorize_wallet_debit(
        &staged,
        WalletDebitAuthorizationRequest {
            asset,
            wallet_id: from_wallet_id,
            actor_pubkey,
            permission,
            amount,
            verified_cosigner_pubkeys: &[],
            timestamp_ms,
        },
    )?;
    debit_asset(&mut staged, asset, from_wallet_id, amount, timestamp_ms)?;
    credit_asset(&mut staged, asset, to_wallet_id, amount, timestamp_ms)?;
    if let EconomicAsset::Resource(dimension_id) = asset {
        verify_resource_supply_conservation(&staged, dimension_id)?;
    }
    *state = staged;
    Ok(())
}

/// Protocol/pre-authorized settlement movement, used for escrow release,
/// market matching, rewards, slashing and previously consented loan recovery.
/// Ordinary wallet-originated outflows must use `move_wallet_asset` so the
/// current owner/key/delegate authorization is checked at the debit boundary.
pub(crate) fn move_asset(
    state: &mut NetworkLedgerState,
    asset: &EconomicAsset,
    from_wallet_id: &str,
    to_wallet_id: &str,
    amount: u128,
    timestamp_ms: u64,
) -> EResult<()> {
    if from_wallet_id == to_wallet_id {
        return Err(EvechainError::Validation(
            "economic asset movement requires distinct wallets".to_string(),
        ));
    }
    let mut staged = state.clone();
    debit_asset(&mut staged, asset, from_wallet_id, amount, timestamp_ms)?;
    credit_asset(&mut staged, asset, to_wallet_id, amount, timestamp_ms)?;
    if let EconomicAsset::Resource(dimension_id) = asset {
        verify_resource_supply_conservation(&staged, dimension_id)?;
    }
    *state = staged;
    Ok(())
}

pub(crate) fn asset_balance(
    state: &NetworkLedgerState,
    asset: &EconomicAsset,
    wallet_id: &str,
) -> u128 {
    match asset {
        EconomicAsset::Token(token_id) => state
            .get_balance(token_id, wallet_id)
            .map(|balance| balance.vector.token)
            .unwrap_or(0),
        EconomicAsset::Resource(dimension_id) => state
            .resource_balances
            .get(wallet_id)
            .map(|balance| balance.vector.get(dimension_id))
            .unwrap_or(0),
    }
}

pub fn verify_resource_supply_conservation(
    state: &NetworkLedgerState,
    dimension_id: &str,
) -> EResult<bool> {
    let breakdown = crate::supply::compute_resource_supply_breakdown(state, dimension_id)?;
    if !breakdown.conserved {
        return Err(EvechainError::Validation(
            breakdown.verification_reason.unwrap_or_else(|| {
                format!("resource dimension {dimension_id} supply is not conserved")
            }),
        ));
    }
    Ok(true)
}

fn market_escrow_wallet_id(order_id: &str) -> String {
    format!("resource_market_escrow::{order_id}")
}

fn release_resource_market_order(
    state: &mut NetworkLedgerState,
    order: &ResourceMarketOrder,
    timestamp_ms: u64,
) -> EResult<()> {
    if order.remaining_amount == 0 {
        return Ok(());
    }
    let (asset, amount) = match order.side {
        ResourceMarketSide::Sell => (
            EconomicAsset::Resource(order.dimension_id.clone()),
            order.remaining_amount,
        ),
        ResourceMarketSide::Buy => (
            EconomicAsset::Resource(order.quote_dimension_id.clone()),
            order
                .remaining_amount
                .checked_mul(order.limit_price_base)
                .ok_or_else(|| {
                    EvechainError::Validation("market order reserve overflow".to_string())
                })?,
        ),
    };
    move_asset(
        state,
        &asset,
        &order.escrow_wallet_id,
        &order.wallet_id,
        amount,
        timestamp_ms,
    )
}

struct PlaceResourceOrderRequest<'a> {
    order_id: &'a str,
    dimension_id: &'a str,
    quote_dimension_id: &'a str,
    wallet_id: &'a str,
    side: ResourceMarketSide,
    amount: u128,
    limit_price_base: u128,
    expires_at_ms: u64,
    actor_pubkey: &'a str,
    timestamp_ms: u64,
}

fn apply_place_resource_order(
    state: &mut NetworkLedgerState,
    request: PlaceResourceOrderRequest<'_>,
) -> EResult<()> {
    let PlaceResourceOrderRequest {
        order_id,
        dimension_id,
        quote_dimension_id,
        wallet_id,
        side,
        amount,
        limit_price_base,
        expires_at_ms,
        actor_pubkey,
        timestamp_ms,
    } = request;
    if state.resource_market_orders.contains_key(order_id) {
        return Err(EvechainError::AlreadyExists(format!(
            "market order {order_id} already exists"
        )));
    }
    if expires_at_ms <= timestamp_ms {
        return Err(EvechainError::Validation(
            "market order expiry must be in the future".to_string(),
        ));
    }
    let dimension = state.resource_dimensions.get(dimension_id).ok_or_else(|| {
        EvechainError::NotFound(format!("resource dimension {dimension_id} not found"))
    })?;
    let quote = state
        .resource_dimensions
        .get(quote_dimension_id)
        .ok_or_else(|| {
            EvechainError::NotFound(format!("quote dimension {quote_dimension_id} not found"))
        })?;
    if dimension.kind == ResourceDimensionKind::Token {
        return Err(EvechainError::Validation(
            "Token is the market numeraire and cannot be listed as the traded resource".to_string(),
        ));
    }
    // Token is the numeraire: its canonical unit value is fixed at one.
    // Market prices apply to traded resources, not to the quote unit itself.
    if quote.kind != ResourceDimensionKind::Token || quote.unit_value_base != 1 {
        return Err(EvechainError::Validation(
            "resource markets must settle against a Token dimension valued at one canonical base unit".to_string(),
        ));
    }
    let wallet = verify_wallet_exists(state, wallet_id)?.clone();
    let escrow_wallet_id = market_escrow_wallet_id(order_id);
    let (asset, reserve_amount) = match side {
        ResourceMarketSide::Sell => (EconomicAsset::Resource(dimension_id.to_string()), amount),
        ResourceMarketSide::Buy => (
            EconomicAsset::Resource(quote_dimension_id.to_string()),
            amount.checked_mul(limit_price_base).ok_or_else(|| {
                EvechainError::Validation("market buy order reserve overflow".to_string())
            })?,
        ),
    };
    verify_asset_permission(
        state,
        &asset,
        wallet_id,
        actor_pubkey,
        WalletPermission::Send,
        Some(reserve_amount),
        timestamp_ms,
    )?;
    move_wallet_asset(
        state,
        WalletAssetMovementRequest {
            asset: &asset,
            from_wallet_id: wallet_id,
            to_wallet_id: &escrow_wallet_id,
            actor_pubkey: actor_pubkey,
            permission: WalletPermission::Send,
            amount: reserve_amount,
            timestamp_ms: timestamp_ms,
        },
    )?;
    state.resource_market_orders.insert(
        order_id.to_string(),
        ResourceMarketOrder {
            order_id: order_id.to_string(),
            dimension_id: dimension_id.to_string(),
            quote_dimension_id: quote_dimension_id.to_string(),
            wallet_id: wallet.wallet_id,
            side,
            original_amount: amount,
            remaining_amount: amount,
            limit_price_base,
            escrow_wallet_id,
            created_at_ms: timestamp_ms,
            expires_at_ms,
            status: ResourceMarketOrderStatus::Open,
            version: 1,
        },
    );
    Ok(())
}

fn apply_cancel_resource_order(
    state: &mut NetworkLedgerState,
    order_id: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<()> {
    let mut order = state
        .resource_market_orders
        .get(order_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("market order {order_id} not found")))?;
    if order.status != ResourceMarketOrderStatus::Open {
        return Err(EvechainError::Validation(
            "only open market orders can be cancelled".to_string(),
        ));
    }
    let escrow_asset = match order.side {
        ResourceMarketSide::Sell => EconomicAsset::Resource(order.dimension_id.clone()),
        ResourceMarketSide::Buy => EconomicAsset::Resource(order.quote_dimension_id.clone()),
    };
    verify_asset_permission(
        state,
        &escrow_asset,
        &order.wallet_id,
        actor_pubkey,
        WalletPermission::Send,
        None,
        timestamp_ms,
    )?;
    release_resource_market_order(state, &order, timestamp_ms)?;
    order.remaining_amount = 0;
    order.status = ResourceMarketOrderStatus::Cancelled;
    order.version = balance_version_next(order.version)?;
    state
        .resource_market_orders
        .insert(order_id.to_string(), order);
    Ok(())
}

fn apply_clear_resource_market(
    state: &mut NetworkLedgerState,
    dimension_id: &str,
    quote_dimension_id: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<()> {
    let dimension = state.resource_dimensions.get(dimension_id).ok_or_else(|| {
        EvechainError::NotFound(format!("resource dimension {dimension_id} not found"))
    })?;
    let quote = state
        .resource_dimensions
        .get(quote_dimension_id)
        .ok_or_else(|| {
            EvechainError::NotFound(format!("quote dimension {quote_dimension_id} not found"))
        })?;
    if dimension.kind == ResourceDimensionKind::Token {
        return Err(EvechainError::Validation(
            "Token is the market numeraire and cannot be listed as the traded resource".to_string(),
        ));
    }
    if quote.kind != ResourceDimensionKind::Token || quote.unit_value_base != 1 {
        return Err(EvechainError::Validation(
            "market clearing requires a Token quote dimension with a fixed one-unit base valuation"
                .to_string(),
        ));
    }
    if dimension_id == quote_dimension_id {
        return Err(EvechainError::Validation(
            "a resource cannot be quoted against itself".to_string(),
        ));
    }

    let expired_ids: Vec<String> = state
        .resource_market_orders
        .values()
        .filter(|order| {
            order.dimension_id == dimension_id
                && order.quote_dimension_id == quote_dimension_id
                && order.status == ResourceMarketOrderStatus::Open
                && order.expires_at_ms <= timestamp_ms
        })
        .map(|order| order.order_id.clone())
        .collect();
    for id in expired_ids {
        let mut order = state
            .resource_market_orders
            .get(&id)
            .cloned()
            .ok_or_else(|| {
                EvechainError::NotFound(format!("market order {id} disappeared during expiry"))
            })?;
        release_resource_market_order(state, &order, timestamp_ms)?;
        order.remaining_amount = 0;
        order.status = ResourceMarketOrderStatus::Expired;
        order.version = balance_version_next(order.version)?;
        state.resource_market_orders.insert(id, order);
    }

    let mut buy_ids: Vec<String> = state
        .resource_market_orders
        .values()
        .filter(|order| {
            order.dimension_id == dimension_id
                && order.quote_dimension_id == quote_dimension_id
                && order.side == ResourceMarketSide::Buy
                && order.status == ResourceMarketOrderStatus::Open
                && order.remaining_amount > 0
        })
        .map(|order| order.order_id.clone())
        .collect();
    let mut sell_ids: Vec<String> = state
        .resource_market_orders
        .values()
        .filter(|order| {
            order.dimension_id == dimension_id
                && order.quote_dimension_id == quote_dimension_id
                && order.side == ResourceMarketSide::Sell
                && order.status == ResourceMarketOrderStatus::Open
                && order.remaining_amount > 0
        })
        .map(|order| order.order_id.clone())
        .collect();

    buy_ids.sort_by(|left, right| {
        let a = &state.resource_market_orders[left];
        let b = &state.resource_market_orders[right];
        b.limit_price_base
            .cmp(&a.limit_price_base)
            .then(a.created_at_ms.cmp(&b.created_at_ms))
            .then(left.cmp(right))
    });
    sell_ids.sort_by(|left, right| {
        let a = &state.resource_market_orders[left];
        let b = &state.resource_market_orders[right];
        a.limit_price_base
            .cmp(&b.limit_price_base)
            .then(a.created_at_ms.cmp(&b.created_at_ms))
            .then(left.cmp(right))
    });

    let mut total_traded = 0u128;
    let mut total_quote = 0u128;
    let mut trade_index = 0u64;
    loop {
        let pair = buy_ids.iter().find_map(|buy_id| {
            let buy = state.resource_market_orders.get(buy_id)?;
            if buy.status != ResourceMarketOrderStatus::Open || buy.remaining_amount == 0 {
                return None;
            }
            sell_ids.iter().find_map(|sell_id| {
                let sell = state.resource_market_orders.get(sell_id)?;
                if sell.status != ResourceMarketOrderStatus::Open
                    || sell.remaining_amount == 0
                    || buy.limit_price_base < sell.limit_price_base
                {
                    return None;
                }
                let buyer = state.wallets.get(&buy.wallet_id)?;
                let seller = state.wallets.get(&sell.wallet_id)?;
                if buyer.owner_pubkey == seller.owner_pubkey
                    || buyer.wallet_id == seller.wallet_id
                    || verify_wallet_receive_policy(
                        state,
                        &buyer.wallet_id,
                        &seller.wallet_id,
                        &seller.owner_pubkey,
                    )
                    .is_err()
                    || verify_wallet_receive_policy(
                        state,
                        &seller.wallet_id,
                        &buyer.wallet_id,
                        &buyer.owner_pubkey,
                    )
                    .is_err()
                {
                    return None;
                }
                Some(((*buy_id).clone(), (*sell_id).clone()))
            })
        });
        let Some((buy_id, sell_id)) = pair else { break };

        let buy = state
            .resource_market_orders
            .get(&buy_id)
            .cloned()
            .ok_or_else(|| EvechainError::NotFound(format!("buy order {buy_id} not found")))?;
        let sell = state
            .resource_market_orders
            .get(&sell_id)
            .cloned()
            .ok_or_else(|| EvechainError::NotFound(format!("sell order {sell_id} not found")))?;
        let buyer = verify_wallet_exists(state, &buy.wallet_id)?.clone();
        let seller = verify_wallet_exists(state, &sell.wallet_id)?.clone();
        let amount = buy.remaining_amount.min(sell.remaining_amount);
        let price = sell
            .limit_price_base
            .checked_add((buy.limit_price_base - sell.limit_price_base) / 2)
            .ok_or_else(|| {
                EvechainError::Validation("market clearing price overflow".to_string())
            })?;
        let quote_amount = amount.checked_mul(price).ok_or_else(|| {
            EvechainError::Validation("market trade quote amount overflow".to_string())
        })?;
        let buyer_reserved = amount.checked_mul(buy.limit_price_base).ok_or_else(|| {
            EvechainError::Validation("market buyer reserve overflow".to_string())
        })?;
        let refund = buyer_reserved.checked_sub(quote_amount).ok_or_else(|| {
            EvechainError::Validation("market buyer refund underflow".to_string())
        })?;

        verify_wallet_receive_policy(
            state,
            &buyer.wallet_id,
            &seller.wallet_id,
            &seller.owner_pubkey,
        )?;
        verify_wallet_receive_policy(
            state,
            &seller.wallet_id,
            &buyer.wallet_id,
            &buyer.owner_pubkey,
        )?;
        move_asset(
            state,
            &EconomicAsset::Resource(dimension_id.to_string()),
            &sell.escrow_wallet_id,
            &buyer.wallet_id,
            amount,
            timestamp_ms,
        )?;
        move_asset(
            state,
            &EconomicAsset::Resource(quote_dimension_id.to_string()),
            &buy.escrow_wallet_id,
            &seller.wallet_id,
            quote_amount,
            timestamp_ms,
        )?;
        if refund > 0 {
            move_asset(
                state,
                &EconomicAsset::Resource(quote_dimension_id.to_string()),
                &buy.escrow_wallet_id,
                &buyer.wallet_id,
                refund,
                timestamp_ms,
            )?;
        }

        let mut updated_buy = buy.clone();
        updated_buy.remaining_amount = updated_buy
            .remaining_amount
            .checked_sub(amount)
            .ok_or_else(|| {
                EvechainError::Validation("market buy remaining amount underflow".to_string())
            })?;
        updated_buy.status = if updated_buy.remaining_amount == 0 {
            ResourceMarketOrderStatus::Filled
        } else {
            ResourceMarketOrderStatus::Open
        };
        updated_buy.version = balance_version_next(updated_buy.version)?;
        state
            .resource_market_orders
            .insert(buy_id.clone(), updated_buy);

        let mut updated_sell = sell.clone();
        updated_sell.remaining_amount = updated_sell
            .remaining_amount
            .checked_sub(amount)
            .ok_or_else(|| {
                EvechainError::Validation("market sell remaining amount underflow".to_string())
            })?;
        updated_sell.status = if updated_sell.remaining_amount == 0 {
            ResourceMarketOrderStatus::Filled
        } else {
            ResourceMarketOrderStatus::Open
        };
        updated_sell.version = balance_version_next(updated_sell.version)?;
        state
            .resource_market_orders
            .insert(sell_id.clone(), updated_sell);

        trade_index = trade_index
            .checked_add(1)
            .ok_or_else(|| EvechainError::Validation("market trade index overflow".to_string()))?;
        let trade_id = format!("{dimension_id}:{}:{trade_index}", state.events.len() + 1);
        state.resource_market_trades.insert(
            trade_id.clone(),
            ResourceMarketTrade {
                trade_id,
                dimension_id: dimension_id.to_string(),
                quote_dimension_id: quote_dimension_id.to_string(),
                buy_order_id: buy_id,
                sell_order_id: sell_id,
                buyer_wallet_id: buyer.wallet_id,
                seller_wallet_id: seller.wallet_id,
                amount,
                price_base: price,
                quote_amount,
                settled_at_ms: timestamp_ms,
            },
        );
        total_traded = total_traded.checked_add(amount).ok_or_else(|| {
            EvechainError::Validation("market traded amount overflow".to_string())
        })?;
        total_quote = total_quote
            .checked_add(quote_amount)
            .ok_or_else(|| EvechainError::Validation("market quote total overflow".to_string()))?;
    }

    if total_traded > 0 {
        // Price discovery uses a rolling 24-hour, volume-weighted window capped
        // to the latest 20 fills. A single low-liquidity trade therefore cannot
        // immediately reset the valuation used by vector magnitude and credit.
        let window_start = timestamp_ms.saturating_sub(24 * 60 * 60 * 1_000);
        let mut recent_trades: Vec<&ResourceMarketTrade> = state
            .resource_market_trades
            .values()
            .filter(|trade| {
                trade.dimension_id == dimension_id
                    && trade.quote_dimension_id == quote_dimension_id
                    && trade.settled_at_ms >= window_start
                    && trade.settled_at_ms <= timestamp_ms
            })
            .collect();
        recent_trades.sort_by(|left, right| {
            left.settled_at_ms
                .cmp(&right.settled_at_ms)
                .then(left.trade_id.cmp(&right.trade_id))
        });
        if recent_trades.len() > 20 {
            let remove_count = recent_trades.len() - 20;
            recent_trades.drain(..remove_count);
        }
        let (window_volume, window_quote) =
            recent_trades
                .iter()
                .try_fold((0u128, 0u128), |(volume, quote), trade| {
                    Ok::<(u128, u128), EvechainError>((
                        volume.checked_add(trade.amount).ok_or_else(|| {
                            EvechainError::Validation("market VWAP volume overflow".to_string())
                        })?,
                        quote.checked_add(trade.quote_amount).ok_or_else(|| {
                            EvechainError::Validation("market VWAP quote overflow".to_string())
                        })?,
                    ))
                })?;
        let mut independent_buyers = std::collections::BTreeSet::new();
        let mut independent_sellers = std::collections::BTreeSet::new();
        for trade in &recent_trades {
            if let Some(wallet) = state.wallets.get(&trade.buyer_wallet_id) {
                independent_buyers.insert(wallet.owner_pubkey.clone());
            }
            if let Some(wallet) = state.wallets.get(&trade.seller_wallet_id) {
                independent_sellers.insert(wallet.owner_pubkey.clone());
            }
        }
        let distinct_market_participants: std::collections::BTreeSet<String> = independent_buyers
            .union(&independent_sellers)
            .cloned()
            .collect();
        // Thin or concentrated markets keep the committed initial valuation.
        // A rolling market price is published only after at least three fills,
        // two independent buyers, two independent sellers, and four distinct
        // market participants are observed.
        let price_discovery_ready = recent_trades.len() >= 3
            && independent_buyers.len() >= 2
            && independent_sellers.len() >= 2
            && distinct_market_participants.len() >= 4
            && window_quote >= RESOURCE_MARKET_MIN_NOTIONAL_BASE;
        if window_volume > 0 && price_discovery_ready {
            let rolling_vwap = window_quote / window_volume;
            let updated = state
                .resource_dimensions
                .get_mut(dimension_id)
                .ok_or_else(|| {
                    EvechainError::NotFound(format!("resource dimension {dimension_id} not found"))
                })?;
            updated.market_price_base = Some(rolling_vwap);
            updated.market_price_updated_at_ms = Some(timestamp_ms);
            updated.version = balance_version_next(updated.version)?;
        }
    }
    verify_resource_supply_conservation(state, dimension_id)?;
    verify_resource_supply_conservation(state, quote_dimension_id)?;
    let _ = actor_pubkey; // Clearing is permissionless; signed event attribution is retained.
    Ok(())
}

/// Consumes a registered resource as part of a larger deterministic protocol
/// operation. The enclosing operation event commits the resulting resource state;
/// replay re-runs the same reducer rather than emitting a second independent event.
pub(crate) fn consume_resource_from_wallet(
    state: &mut NetworkLedgerState,
    dimension_id: &str,
    wallet_id: &str,
    amount: u128,
    actor_pubkey: &str,
    reason: &str,
    timestamp_ms: u64,
) -> EResult<()> {
    if amount == 0 {
        return Ok(());
    }
    if !state.resource_dimensions.contains_key(dimension_id) {
        return Err(EvechainError::NotFound(format!(
            "resource dimension {dimension_id} is not registered"
        )));
    }
    let action = VectorEconomyAction::ConsumeResource {
        dimension_id: dimension_id.to_string(),
        wallet_id: wallet_id.to_string(),
        amount,
        reason: reason.to_string(),
    };
    action.validate()?;
    apply_vector_economy_action_inner(state, &action, actor_pubkey, timestamp_ms)
}

/// Charges a workload to a wallet explicitly named by the signed operation.
///
/// The payer is part of the operation payload. Network proposal authority alone
/// is never used to choose a wallet, and a missing payer is rejected whenever
/// the resource dimension is active.
pub(crate) fn consume_resource_from_explicit_wallet(
    state: &mut NetworkLedgerState,
    dimension_id: &str,
    payer_wallet_id: Option<&str>,
    amount: u128,
    actor_pubkey: &str,
    reason: &str,
    timestamp_ms: u64,
) -> EResult<Option<String>> {
    if amount == 0 {
        if payer_wallet_id.is_some() {
            return Err(EvechainError::Validation(format!(
                "a zero-cost {dimension_id} operation must not name a payer"
            )));
        }
        return Ok(None);
    }

    if !state.resource_dimensions.contains_key(dimension_id) {
        if payer_wallet_id.is_some() {
            return Err(EvechainError::NotFound(format!(
                "payer was supplied for unregistered resource dimension {dimension_id}"
            )));
        }
        return Ok(None);
    }

    let payer = payer_wallet_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            EvechainError::Authorization(format!(
                "{reason} requires an explicit {dimension_id} payer wallet"
            ))
        })?;

    consume_resource_from_wallet(
        state,
        dimension_id,
        payer,
        amount,
        actor_pubkey,
        reason,
        timestamp_ms,
    )?;
    Ok(Some(payer.to_string()))
}

/// Network transport energy scales with transfer size and hierarchical distance.
/// One Energy unit covers up to 10,000 Token base units; moving between spaces
/// costs four times a same-region transfer because it crosses more network scope.
pub(crate) fn transport_energy_cost(amount: u128, scope: TransferScope) -> EResult<u128> {
    if amount == 0 || scope == TransferScope::SameWallet {
        return Ok(0);
    }
    let size_units = amount.div_ceil(10_000).max(1);
    let scope_multiplier = match scope {
        TransferScope::SameWallet => 0,
        TransferScope::DifferentWalletsSameRegion => 1,
        TransferScope::DifferentRegionsSameSpace => 2,
        TransferScope::DifferentSpaces => 4,
    };
    size_units
        .checked_mul(scope_multiplier)
        .ok_or_else(|| EvechainError::Validation("transport Energy cost overflow".to_string()))
}

fn economic_event(
    state: &mut NetworkLedgerState,
    action: &VectorEconomyAction,
    actor_pubkey: &str,
    timestamp_ms: u64,
    before_hash: String,
    counterparty_commitment: Option<&CounterpartyReputationCommitment>,
) -> EResult<LedgerEvent> {
    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let after_hash = economic_state_hash(state)?;
    let mut payload = serde_json::json!({ "action": action });
    if let Some(commitment) = counterparty_commitment {
        payload["counterparty_reputation_commitment"] = serde_json::to_value(commitment)
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
    }
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "vector_economy",
        action.entity_id(),
        action.operation_name(),
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        payload,
        before_hash,
        after_hash,
    )?;
    state.events.push(event.clone());
    Ok(event)
}

fn verify_stake_slash_equivocation(
    state: &NetworkLedgerState,
    stake: &StakePosition,
    evidence: &EquivocationEvidence,
    evidence_ref: &str,
    evidence_hash: &str,
    timestamp_ms: u64,
) -> EResult<()> {
    evidence.verify_cryptographic_conflict()?;
    if evidence.network_id != state.network_id
        || evidence.genesis_commitment != state.genesis_commitment
        || evidence.protocol_version != state.protocol_version
        || evidence.epoch == 0
        || evidence.epoch > state.signer_epoch
        || evidence.height == 0
        || evidence.detected_at_ms == 0
        || evidence.detected_at_ms > timestamp_ms
        || evidence.support_a.timestamp_ms > evidence.detected_at_ms
        || evidence.support_b.timestamp_ms > evidence.detected_at_ms
    {
        return Err(EvechainError::Consensus(
            "stake slash evidence does not belong to this network, protocol and committed signer epoch"
                .to_string(),
        ));
    }

    let historical_signers = if evidence.epoch == state.signer_epoch {
        Some(state.signers.as_slice())
    } else {
        state
            .signer_membership_history
            .iter()
            .find(|transition| transition.epoch == evidence.epoch)
            .map(|transition| transition.new_signers.as_slice())
    }
    .ok_or_else(|| {
        EvechainError::Consensus(
            "stake slash cannot verify signer membership for the evidence epoch".to_string(),
        )
    })?;
    let signer = historical_signers
        .iter()
        .find(|signer| signer.signer_id == evidence.signer_id)
        .ok_or_else(|| {
            EvechainError::Consensus(
                "equivocation evidence signer was not a member of the referenced epoch".to_string(),
            )
        })?;
    if !signer.active || signer.joined_epoch > evidence.epoch {
        return Err(EvechainError::Consensus(
            "equivocation evidence signer was inactive in the referenced epoch".to_string(),
        ));
    }
    evidence.support_a.verify(signer)?;
    evidence.support_b.verify(signer)?;

    if stake.risk_class != StakeRiskClass::Validator {
        return Err(EvechainError::Authorization(
            "consensus equivocation can only slash Validator-class stake".to_string(),
        ));
    }
    let stake_wallet = verify_wallet_exists(state, &stake.wallet_id)?;
    let signer_key = canonical_ed25519_pubkey_bytes(&signer.signer_pubkey_hex)?;
    let stake_owner_key = canonical_ed25519_pubkey_bytes(&stake_wallet.owner_pubkey)?;
    if signer_key != stake_owner_key {
        return Err(EvechainError::Authorization(
            "equivocation signer does not own the Validator stake being slashed".to_string(),
        ));
    }

    let expected_hash = blake3_hex(&canonical_json_bytes(evidence)?);
    let expected_ref = format!("equivocation://{expected_hash}");
    if evidence_hash != expected_hash || evidence_ref != expected_ref {
        return Err(EvechainError::Consensus(
            "stake slash evidence reference or digest does not match the canonical signed proof"
                .to_string(),
        ));
    }
    Ok(())
}

/// Applies a signed economic operation atomically. The action and both hashes
/// are committed into one deterministic ledger event so every node can replay it.
fn validate_projection_protocol_semantics(
    protocol_version: &str,
    action: &VectorEconomyAction,
) -> EResult<()> {
    match (protocol_version, action) {
        (LEGACY_PROTOCOL_VERSION, VectorEconomyAction::SlashStake { evidence: Some(_), .. }) => {
            Err(EvechainError::ProfileMismatch(
                "typed stake slash evidence requires protocol vector-network/2.2.0 activation"
                    .to_string(),
            ))
        }
        (PROTOCOL_VERSION, VectorEconomyAction::SlashStake { evidence: None, .. }) => {
            Err(EvechainError::Authorization(
                "protocol vector-network/2.2.0 requires cryptographic equivocation evidence for stake slashing"
                    .to_string(),
            ))
        }
        (LEGACY_PROTOCOL_VERSION, VectorEconomyAction::CreateProjection { payout_mandate, .. })
            if !payout_mandate.is_legacy() =>
        {
            Err(EvechainError::ProfileMismatch(
                "projection payout mandates require protocol vector-network/2.2.0 activation"
                    .to_string(),
            ))
        }
        (
            LEGACY_PROTOCOL_VERSION,
            VectorEconomyAction::SettleProjection {
                evidence_ref,
                evidence_hash,
                ..
            },
        ) if !evidence_ref.is_empty() || !evidence_hash.is_empty() => {
            Err(EvechainError::ProfileMismatch(
                "projection settlement evidence requires protocol vector-network/2.2.0 activation"
                    .to_string(),
            ))
        }
        (PROTOCOL_VERSION, VectorEconomyAction::CreateProjection { payout_mandate, .. })
            if payout_mandate.is_legacy() =>
        {
            Err(EvechainError::Authorization(
                "protocol vector-network/2.2.0 requires a payout-wallet-signed projection mandate"
                    .to_string(),
            ))
        }
        (
            PROTOCOL_VERSION,
            VectorEconomyAction::SettleProjection {
                evidence_ref,
                evidence_hash,
                payout_approvals,
                ..
            },
        ) if evidence_ref.trim().is_empty()
            || evidence_hash.trim().is_empty()
            || payout_approvals.is_empty() => {
            Err(EvechainError::Validation(
                "protocol vector-network/2.2.0 requires committed projection outcome evidence"
                    .to_string(),
            ))
        }
        _ => Ok(()),
    }
}

pub fn apply_vector_economy_action(
    state: &mut NetworkLedgerState,
    action: &VectorEconomyAction,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    validate_projection_protocol_semantics(&state.protocol_version, action)?;
    action.validate()?;
    let mut staged = state.clone();
    let before_hash = economic_state_hash(&staged)?;
    let counterparty_commitment = match action {
        VectorEconomyAction::TransferResource {
            from_wallet_id,
            to_wallet_id,
            ..
        } if from_wallet_id != to_wallet_id => {
            Some(crate::loans::compute_counterparty_reputation_commitment(
                &staged,
                to_wallet_id,
                timestamp_ms,
            )?)
        }
        _ => None,
    };
    apply_vector_economy_action_inner(&mut staged, action, actor_pubkey, timestamp_ms)?;
    crate::supply::verify_all_economic_supply_conservation(&staged)?;
    let event = economic_event(
        &mut staged,
        action,
        actor_pubkey,
        timestamp_ms,
        before_hash,
        counterparty_commitment.as_ref(),
    )?;
    *state = staged;
    Ok(event)
}

/// Re-executes a vector-economy event during replay. State is changed only if
/// its action, entity binding and before/after economic-state commitments agree.
pub fn replay_vector_economy_event(
    state: &mut NetworkLedgerState,
    event: &LedgerEvent,
) -> EResult<()> {
    if event.network_id != state.network_id
        || event.entity_kind != "vector_economy"
        || !event.operation.starts_with("VEC_ECONOMY_")
    {
        return Err(EvechainError::ProfileMismatch(
            "vector economy event belongs to another network or event domain".to_string(),
        ));
    }
    let action: VectorEconomyAction =
        serde_json::from_value(event.payload.get("action").cloned().ok_or_else(|| {
            EvechainError::Serialization("missing action in vector economy event".to_string())
        })?)
        .map_err(|error| EvechainError::Serialization(error.to_string()))?;
    if action.operation_name() != event.operation || action.entity_id() != event.entity_id {
        return Err(EvechainError::Validation(
            "vector economy event does not match its committed action".to_string(),
        ));
    }

    // Replay is a state transition too. Validate its place in the event chain
    // and do not publish a partial result if any commitment is invalid.
    let mut staged = state.clone();
    if economic_state_hash(&staged)? != event.before_hash {
        return Err(EvechainError::Validation(
            "vector economy event before-state commitment mismatch".to_string(),
        ));
    }
    let expected_sequence = u64::try_from(staged.events.len())
        .map_err(|_| EvechainError::Validation("event sequence overflow".to_string()))?
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let expected_parents: Vec<String> = staged.latest_event_hash().into_iter().collect();
    let expected_logical_clock = staged
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    if event.sequence != expected_sequence
        || event.parent_hashes != expected_parents
        || event.logical_clock != expected_logical_clock
    {
        return Err(EvechainError::Validation(
            "vector economy event sequence, parent or logical-clock commitment mismatch"
                .to_string(),
        ));
    }

    if let Some(value) = event.payload.get("counterparty_reputation_commitment") {
        let to_wallet_id = match &action {
            VectorEconomyAction::TransferResource { to_wallet_id, .. } => {
                Some(to_wallet_id.as_str())
            }
            _ => None,
        };
        let expected_wallet = to_wallet_id.ok_or_else(|| {
            EvechainError::Validation(
                "counterparty reputation commitment is attached to a non-transfer action"
                    .to_string(),
            )
        })?;
        crate::loans::verify_counterparty_reputation_commitment(
            &staged,
            expected_wallet,
            event.timestamp_ms,
            value,
        )?;
    }
    validate_projection_protocol_semantics(&staged.protocol_version, &action)?;
    action.validate()?;
    apply_vector_economy_action_inner(
        &mut staged,
        &action,
        &event.actor_pubkey,
        event.timestamp_ms,
    )?;
    staged.logical_clock = event.logical_clock;
    crate::supply::verify_all_economic_supply_conservation(&staged)?;
    if economic_state_hash(&staged)? != event.after_hash {
        return Err(EvechainError::Validation(
            "vector economy event after-state commitment mismatch".to_string(),
        ));
    }
    staged.events.push(event.clone());
    *state = staged;
    Ok(())
}

pub(crate) fn apply_vector_economy_action_inner(
    state: &mut NetworkLedgerState,
    action: &VectorEconomyAction,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<()> {
    match action {
        VectorEconomyAction::RegisterDimension {
            dimension_id,
            kind,
            issuer_wallet_id,
            max_supply,
            unit_value_base,
            transferable,
        } => {
            if state.resource_dimensions.contains_key(dimension_id) {
                return Err(EvechainError::AlreadyExists(format!(
                    "resource dimension {dimension_id} already exists"
                )));
            }
            if state
                .resource_dimensions
                .values()
                .any(|existing| existing.kind == *kind)
            {
                return Err(EvechainError::AlreadyExists(format!(
                    "the canonical {:?} resource dimension is already registered",
                    kind
                )));
            }
            verify_wallet_permission(
                state,
                issuer_wallet_id,
                actor_pubkey,
                WalletPermission::ManageKeys,
                None,
                None,
                timestamp_ms,
            )?;
            state.resource_dimensions.insert(
                dimension_id.clone(),
                ResourceDimension {
                    dimension_id: dimension_id.clone(),
                    kind: *kind,
                    issuer_wallet_id: issuer_wallet_id.clone(),
                    max_supply: *max_supply,
                    total_supply: 0,
                    total_consumed: 0,
                    unit_value_base: *unit_value_base,
                    market_price_base: None,
                    market_price_updated_at_ms: None,
                    transferable: *transferable,
                    created_at_ms: timestamp_ms,
                    created_by: actor_pubkey.to_string(),
                    version: 1,
                },
            );
        }
        VectorEconomyAction::UpdateDimensionValuation {
            dimension_id,
            unit_value_base,
        } => {
            let dimension = state
                .resource_dimensions
                .get(dimension_id)
                .cloned()
                .ok_or_else(|| {
                    EvechainError::NotFound(format!("resource dimension {dimension_id} not found"))
                })?;
            if dimension.kind == ResourceDimensionKind::Token && *unit_value_base != 1 {
                return Err(EvechainError::Validation(
                    "Token is the fixed market numeraire and must remain one base unit".to_string(),
                ));
            }
            verify_wallet_permission(
                state,
                &dimension.issuer_wallet_id,
                actor_pubkey,
                WalletPermission::ManageKeys,
                None,
                None,
                timestamp_ms,
            )?;
            let updated = state
                .resource_dimensions
                .get_mut(dimension_id)
                .ok_or_else(|| {
                    EvechainError::NotFound(format!("resource dimension {dimension_id} not found"))
                })?;
            updated.unit_value_base = *unit_value_base;
            updated.version = balance_version_next(updated.version)?;
        }
        VectorEconomyAction::IssueResource {
            dimension_id,
            to_wallet_id,
            amount,
        } => {
            let dimension = state
                .resource_dimensions
                .get(dimension_id)
                .cloned()
                .ok_or_else(|| {
                    EvechainError::NotFound(format!("resource dimension {dimension_id} not found"))
                })?;
            if dimension.kind == ResourceDimensionKind::AuthRatio {
                return Err(EvechainError::Authorization(
                    "AuthRatio units are issued only by evidence-weighted protocol accrual"
                        .to_string(),
                ));
            }
            verify_wallet_permission(
                state,
                &dimension.issuer_wallet_id,
                actor_pubkey,
                WalletPermission::ManageKeys,
                None,
                Some(*amount),
                timestamp_ms,
            )?;
            verify_wallet_receive_policy(
                state,
                to_wallet_id,
                &dimension.issuer_wallet_id,
                actor_pubkey,
            )?;
            let next_supply = dimension
                .total_supply
                .checked_add(*amount)
                .ok_or_else(|| EvechainError::Validation("resource supply overflow".to_string()))?;
            let next_issued = dimension
                .total_issued_units()?
                .checked_add(*amount)
                .ok_or_else(|| {
                    EvechainError::Validation("resource lifetime issuance overflow".to_string())
                })?;
            if next_issued > dimension.max_supply {
                return Err(EvechainError::Validation(format!(
                    "resource lifetime issuance exceeds dimension cap {}",
                    dimension.max_supply
                )));
            }
            credit_asset(
                state,
                &EconomicAsset::Resource(dimension_id.clone()),
                to_wallet_id,
                *amount,
                timestamp_ms,
            )?;
            let entry = state
                .resource_dimensions
                .get_mut(dimension_id)
                .ok_or_else(|| {
                    EvechainError::NotFound(format!("resource dimension {dimension_id} not found"))
                })?;
            entry.total_supply = next_supply;
            entry.version = balance_version_next(entry.version)?;
            verify_resource_supply_conservation(state, dimension_id)?;
        }
        VectorEconomyAction::TransferResource {
            dimension_id,
            from_wallet_id,
            to_wallet_id,
            amount,
        } => {
            state.resource_dimensions.get(dimension_id).ok_or_else(|| {
                EvechainError::NotFound(format!("resource dimension {dimension_id} not found"))
            })?;
            let from = verify_wallet_exists(state, from_wallet_id)?.clone();
            let to = verify_wallet_exists(state, to_wallet_id)?.clone();
            verify_asset_permission(
                state,
                &EconomicAsset::Resource(dimension_id.clone()),
                from_wallet_id,
                actor_pubkey,
                WalletPermission::Send,
                Some(*amount),
                timestamp_ms,
            )?;
            verify_wallet_receive_policy(state, to_wallet_id, from_wallet_id, actor_pubkey)?;
            let scope = crate::drain::derive_transfer_scope(&from, &to);
            let (_, fee, net) = state.drain_policy.compute_drain(scope, *amount)?;
            let energy_cost = transport_energy_cost(*amount, scope)?;
            let energy_dimension_registered = state
                .resource_dimensions
                .get("energy")
                .is_some_and(|energy| energy.kind == ResourceDimensionKind::Energy);
            if !energy_dimension_registered && energy_cost > 0 {
                return Err(EvechainError::Validation(
                    "Energy must be registered before resource-vector transport is enabled"
                        .to_string(),
                ));
            }
            if energy_dimension_registered && energy_cost > 0 {
                consume_resource_from_wallet(
                    state,
                    "energy",
                    from_wallet_id,
                    energy_cost,
                    actor_pubkey,
                    "resource_transport",
                    timestamp_ms,
                )?;
            }
            authorize_wallet_debit(
                state,
                WalletDebitAuthorizationRequest {
                    asset: &EconomicAsset::Resource(dimension_id.clone()),
                    wallet_id: from_wallet_id,
                    actor_pubkey,
                    permission: WalletPermission::Send,
                    amount: *amount,
                    verified_cosigner_pubkeys: &[],
                    timestamp_ms,
                },
            )?;
            debit_asset(
                state,
                &EconomicAsset::Resource(dimension_id.clone()),
                from_wallet_id,
                *amount,
                timestamp_ms,
            )?;
            credit_asset(
                state,
                &EconomicAsset::Resource(dimension_id.clone()),
                to_wallet_id,
                net,
                timestamp_ms,
            )?;
            if fee > 0 {
                credit_asset(
                    state,
                    &EconomicAsset::Resource(dimension_id.clone()),
                    &resource_reserve_wallet_id(dimension_id),
                    fee,
                    timestamp_ms,
                )?;
            }
            verify_resource_supply_conservation(state, dimension_id)?;
        }
        VectorEconomyAction::ConsumeResource {
            dimension_id,
            wallet_id,
            amount,
            reason: _,
        } => {
            let dimension = state
                .resource_dimensions
                .get(dimension_id)
                .cloned()
                .ok_or_else(|| {
                    EvechainError::NotFound(format!("resource dimension {dimension_id} not found"))
                })?;
            if !dimension.kind.is_consumable() {
                return Err(EvechainError::Validation(
                    "only Energy and Compute dimensions can be consumed".to_string(),
                ));
            }
            verify_asset_permission(
                state,
                &EconomicAsset::Resource(dimension_id.clone()),
                wallet_id,
                actor_pubkey,
                WalletPermission::Send,
                Some(*amount),
                timestamp_ms,
            )?;
            authorize_wallet_debit(
                state,
                WalletDebitAuthorizationRequest {
                    asset: &EconomicAsset::Resource(dimension_id.clone()),
                    wallet_id,
                    actor_pubkey,
                    permission: WalletPermission::Send,
                    amount: *amount,
                    verified_cosigner_pubkeys: &[],
                    timestamp_ms,
                },
            )?;
            debit_asset(
                state,
                &EconomicAsset::Resource(dimension_id.clone()),
                wallet_id,
                *amount,
                timestamp_ms,
            )?;
            let entry = state
                .resource_dimensions
                .get_mut(dimension_id)
                .ok_or_else(|| {
                    EvechainError::NotFound(format!("resource dimension {dimension_id} not found"))
                })?;
            entry.total_supply = entry.total_supply.checked_sub(*amount).ok_or_else(|| {
                EvechainError::Validation(
                    "resource consumption exceeds outstanding supply".to_string(),
                )
            })?;
            entry.total_consumed = entry.total_consumed.checked_add(*amount).ok_or_else(|| {
                EvechainError::Validation("resource cumulative consumption overflow".to_string())
            })?;
            entry.version = balance_version_next(entry.version)?;
            verify_resource_supply_conservation(state, dimension_id)?;
        }
        VectorEconomyAction::AccrueAuthRatio { wallet_id } => {
            const MAX_ACCRUAL_WINDOW_MS: u64 = 24 * 60 * 60 * 1_000;
            // A top-scoring, fully evidenced wallet can accrue at most
            // 1,000 AuthRatio base units per full 24-hour accrual window.
            const AUTH_RATIO_DAILY_EMISSION: u128 = 1_000;
            const ACCRUAL_DENOMINATOR: u128 = 100_000_000u128 * MAX_ACCRUAL_WINDOW_MS as u128;
            verify_wallet_exists(state, wallet_id)?;
            let dimension = state
                .resource_dimensions
                .get("authratio")
                .cloned()
                .ok_or_else(|| {
                    EvechainError::NotFound(
                        "AuthRatio resource dimension is not registered".to_string(),
                    )
                })?;
            if dimension.kind != ResourceDimensionKind::AuthRatio {
                return Err(EvechainError::Validation(
                    "authratio resource ID is not registered with AuthRatio kind".to_string(),
                ));
            }

            // A single checkpoint per wallet prevents token-by-token emission
            // farming. Token-specific evidence profiles are aggregated into one
            // wallet-level score below.
            let accrual_key = wallet_id.clone();
            let mut checkpoint = match state.auth_ratio_accruals.get(&accrual_key).cloned() {
                Some(existing) => existing,
                None => {
                    state.auth_ratio_accruals.insert(
                        accrual_key.clone(),
                        AuthRatioAccrualState {
                            wallet_id: wallet_id.clone(),
                            last_accrued_at_ms: timestamp_ms,
                            fractional_remainder: 0,
                            total_accrued: 0,
                            version: 1,
                        },
                    );
                    // A first call establishes the checkpoint. It cannot claim
                    // historical accrual before the owner elected to participate.
                    return Ok(());
                }
            };

            if timestamp_ms <= checkpoint.last_accrued_at_ms {
                return Err(EvechainError::Validation(
                    "AuthRatio accrual timestamp must advance beyond its checkpoint".to_string(),
                ));
            }
            let elapsed_ms = timestamp_ms
                .saturating_sub(checkpoint.last_accrued_at_ms)
                .min(MAX_ACCRUAL_WINDOW_MS);
            let (score_bps, confidence_bps) =
                crate::loans::compute_wallet_auth_ratio_issuance_score_confidence(
                    state,
                    wallet_id,
                    timestamp_ms,
                )?;
            let numerator = (elapsed_ms as u128)
                .checked_mul(score_bps as u128)
                .and_then(|value| value.checked_mul(confidence_bps as u128))
                .and_then(|value| value.checked_mul(AUTH_RATIO_DAILY_EMISSION))
                .and_then(|value| value.checked_add(checkpoint.fractional_remainder))
                .ok_or_else(|| {
                    EvechainError::Validation("AuthRatio accrual numerator overflow".to_string())
                })?;
            let calculated_units = numerator / ACCRUAL_DENOMINATOR;
            let next_remainder = numerator % ACCRUAL_DENOMINATOR;
            let total_issued = dimension.total_issued_units()?;
            let remaining_supply = dimension.max_supply.saturating_sub(total_issued);
            let accrued_units = calculated_units.min(remaining_supply);

            if accrued_units > 0 {
                credit_asset(
                    state,
                    &EconomicAsset::Resource("authratio".to_string()),
                    wallet_id,
                    accrued_units,
                    timestamp_ms,
                )?;
                let updated = state
                    .resource_dimensions
                    .get_mut("authratio")
                    .ok_or_else(|| {
                        EvechainError::NotFound(
                            "AuthRatio resource dimension disappeared".to_string(),
                        )
                    })?;
                updated.total_supply =
                    updated
                        .total_supply
                        .checked_add(accrued_units)
                        .ok_or_else(|| {
                            EvechainError::Validation("AuthRatio supply overflow".to_string())
                        })?;
                updated.version = balance_version_next(updated.version)?;
            }

            checkpoint.last_accrued_at_ms = timestamp_ms;
            // Any whole units above the hard supply cap are discarded; only
            // the sub-unit fractional remainder is retained.
            checkpoint.fractional_remainder = next_remainder;
            checkpoint.total_accrued = checkpoint
                .total_accrued
                .checked_add(accrued_units)
                .ok_or_else(|| {
                    EvechainError::Validation("AuthRatio accrued total overflow".to_string())
                })?;
            checkpoint.version = balance_version_next(checkpoint.version)?;
            state.auth_ratio_accruals.insert(accrual_key, checkpoint);
            verify_resource_supply_conservation(state, "authratio")?;
        }
        VectorEconomyAction::PlaceResourceOrder {
            order_id,
            dimension_id,
            quote_dimension_id,
            wallet_id,
            side,
            amount,
            limit_price_base,
            expires_at_ms,
        } => {
            apply_place_resource_order(
                state,
                PlaceResourceOrderRequest {
                    order_id,
                    dimension_id,
                    quote_dimension_id,
                    wallet_id,
                    side: *side,
                    amount: *amount,
                    limit_price_base: *limit_price_base,
                    expires_at_ms: *expires_at_ms,
                    actor_pubkey,
                    timestamp_ms,
                },
            )?;
        }
        VectorEconomyAction::CancelResourceOrder { order_id } => {
            apply_cancel_resource_order(state, order_id, actor_pubkey, timestamp_ms)?;
        }
        VectorEconomyAction::ClearResourceMarket {
            dimension_id,
            quote_dimension_id,
        } => {
            apply_clear_resource_market(
                state,
                dimension_id,
                quote_dimension_id,
                actor_pubkey,
                timestamp_ms,
            )?;
        }
        VectorEconomyAction::CreateStake {
            stake_id,
            wallet_id,
            asset,
            amount,
            risk_class,
            lock_duration_ms,
        } => {
            if state.stakes.contains_key(stake_id) {
                return Err(EvechainError::AlreadyExists(format!(
                    "stake {stake_id} already exists"
                )));
            }
            verify_asset_exists(state, asset)?;
            verify_wallet_exists(state, wallet_id)?;
            verify_asset_permission(
                state,
                asset,
                wallet_id,
                actor_pubkey,
                WalletPermission::Send,
                Some(*amount),
                timestamp_ms,
            )?;
            let escrow = stake_escrow_wallet_id(stake_id);
            move_wallet_asset(
                state,
                WalletAssetMovementRequest {
                    asset: asset,
                    from_wallet_id: wallet_id,
                    to_wallet_id: &escrow,
                    actor_pubkey: actor_pubkey,
                    permission: WalletPermission::Send,
                    amount: *amount,
                    timestamp_ms: timestamp_ms,
                },
            )?;
            let unlock_at_ms = timestamp_ms
                .checked_add(*lock_duration_ms)
                .ok_or_else(|| EvechainError::Validation("stake lock time overflow".to_string()))?;
            state.stakes.insert(
                stake_id.clone(),
                StakePosition {
                    stake_id: stake_id.clone(),
                    wallet_id: wallet_id.clone(),
                    asset: asset.clone(),
                    amount: *amount,
                    risk_class: *risk_class,
                    created_at_ms: timestamp_ms,
                    lock_duration_ms: *lock_duration_ms,
                    unlock_at_ms,
                    status: StakeStatus::Active,
                    unstake_requested_at_ms: None,
                    withdrawable_at_ms: None,
                    pending_penalty: 0,
                    rewards_accrued: 0,
                    rewards_claimed: 0,
                    rewards_by_source: BTreeMap::new(),
                    withdrawn_amount: 0,
                    slashed_total: 0,
                    slash_history: Vec::new(),
                    early_exit_count: 0,
                    version: 1,
                },
            );
        }
        VectorEconomyAction::RequestUnstake { stake_id } => {
            let mut stake =
                state.stakes.get(stake_id).cloned().ok_or_else(|| {
                    EvechainError::NotFound(format!("stake {stake_id} not found"))
                })?;
            if stake.status != StakeStatus::Active {
                return Err(EvechainError::Validation(
                    "only an active stake can request unstaking".to_string(),
                ));
            }
            verify_asset_permission(
                state,
                &stake.asset,
                &stake.wallet_id,
                actor_pubkey,
                WalletPermission::Send,
                None,
                timestamp_ms,
            )?;
            let early = timestamp_ms < stake.unlock_at_ms;
            if early {
                stake.pending_penalty = stake
                    .amount
                    .checked_mul(stake.risk_class.early_exit_penalty_bps() as u128)
                    .ok_or_else(|| {
                        EvechainError::Validation("early unstake penalty overflow".to_string())
                    })?
                    / 10_000;
                stake.rewards_accrued = 0;
                stake.rewards_by_source.clear();
                stake.early_exit_count = stake.early_exit_count.saturating_add(1);
            }
            stake.status = StakeStatus::Unstaking;
            stake.unstake_requested_at_ms = Some(timestamp_ms);
            stake.withdrawable_at_ms = Some(
                timestamp_ms
                    .checked_add(UNSTAKE_COOLDOWN_MS)
                    .ok_or_else(|| {
                        EvechainError::Validation("unstake cooldown overflow".to_string())
                    })?,
            );
            stake.version = balance_version_next(stake.version)?;
            state.stakes.insert(stake_id.clone(), stake);
        }
        VectorEconomyAction::CompleteUnstake { stake_id } => {
            let mut stake =
                state.stakes.get(stake_id).cloned().ok_or_else(|| {
                    EvechainError::NotFound(format!("stake {stake_id} not found"))
                })?;
            if stake.status != StakeStatus::Unstaking
                || stake.withdrawable_at_ms.is_none_or(|at| timestamp_ms < at)
            {
                return Err(EvechainError::Validation(
                    "stake is not yet withdrawable".to_string(),
                ));
            }
            let penalty = stake.pending_penalty.min(stake.amount);
            let payout = stake.amount.checked_sub(penalty).ok_or_else(|| {
                EvechainError::Validation("stake penalty exceeds principal".to_string())
            })?;
            let escrow = stake_escrow_wallet_id(stake_id);
            if payout > 0 {
                move_asset(
                    state,
                    &stake.asset,
                    &escrow,
                    &stake.wallet_id,
                    payout,
                    timestamp_ms,
                )?;
            }
            if penalty > 0 {
                move_asset(
                    state,
                    &stake.asset,
                    &escrow,
                    &format!("reserve::early-unstake::{}", stake.asset.id()),
                    penalty,
                    timestamp_ms,
                )?;
            }
            stake.slashed_total = stake.slashed_total.checked_add(penalty).ok_or_else(|| {
                EvechainError::Validation("stake slash total overflow".to_string())
            })?;
            stake.withdrawn_amount =
                stake.withdrawn_amount.checked_add(payout).ok_or_else(|| {
                    EvechainError::Validation("stake withdrawn total overflow".to_string())
                })?;
            stake.amount = 0;
            stake.pending_penalty = 0;
            stake.status = if penalty > 0 {
                StakeStatus::Slashed
            } else {
                StakeStatus::Unstaked
            };
            stake.version = balance_version_next(stake.version)?;
            state.stakes.insert(stake_id.clone(), stake);
        }
        VectorEconomyAction::FundStakeRewards {
            funding_wallet_id,
            asset,
            risk_class,
            amount,
            source,
        } => {
            verify_asset_exists(state, asset)?;
            verify_asset_permission(
                state,
                asset,
                funding_wallet_id,
                actor_pubkey,
                WalletPermission::Send,
                Some(*amount),
                timestamp_ms,
            )?;
            let mut eligible: Vec<StakePosition> = state
                .stakes
                .values()
                .filter(|stake| {
                    stake.asset == *asset
                        && stake.risk_class == *risk_class
                        && stake.status == StakeStatus::Active
                        && stake.amount > 0
                })
                .cloned()
                .collect();
            eligible.sort_by(|a, b| a.stake_id.cmp(&b.stake_id));
            if eligible.is_empty() {
                return Err(EvechainError::Validation(
                    "there are no active stakes in the selected reward pool".to_string(),
                ));
            }
            let weight_for = |stake: &StakePosition| -> EResult<u128> {
                let months = (stake.lock_duration_ms / (30 * 24 * 60 * 60 * 1_000)).min(12);
                let multiplier = 10_000u128 + months as u128 * 2_500;
                stake.amount.checked_mul(multiplier).ok_or_else(|| {
                    EvechainError::Validation("stake reward weight overflow".to_string())
                })
            };
            let total_weight = eligible.iter().try_fold(0u128, |sum, stake| {
                sum.checked_add(weight_for(stake)?).ok_or_else(|| {
                    EvechainError::Validation("stake reward weight sum overflow".to_string())
                })
            })?;
            if total_weight == 0 {
                return Err(EvechainError::Validation(
                    "stake reward pool weight is zero".to_string(),
                ));
            }
            let reward_wallet = stake_reward_wallet_id(asset, *risk_class);
            move_wallet_asset(
                state,
                WalletAssetMovementRequest {
                    asset: asset,
                    from_wallet_id: funding_wallet_id,
                    to_wallet_id: &reward_wallet,
                    actor_pubkey: actor_pubkey,
                    permission: WalletPermission::Send,
                    amount: *amount,
                    timestamp_ms: timestamp_ms,
                },
            )?;
            let mut allocated = 0u128;
            for (index, snapshot) in eligible.iter().enumerate() {
                let share = if index + 1 == eligible.len() {
                    amount.checked_sub(allocated).ok_or_else(|| {
                        EvechainError::Validation("stake reward allocation underflow".to_string())
                    })?
                } else {
                    amount.checked_mul(weight_for(snapshot)?).ok_or_else(|| {
                        EvechainError::Validation("stake reward allocation overflow".to_string())
                    })? / total_weight
                };
                allocated = allocated.checked_add(share).ok_or_else(|| {
                    EvechainError::Validation("stake reward allocation sum overflow".to_string())
                })?;
                let stake = state.stakes.get_mut(&snapshot.stake_id).ok_or_else(|| {
                    EvechainError::NotFound(format!("stake {} not found", snapshot.stake_id))
                })?;
                stake.rewards_accrued =
                    stake.rewards_accrued.checked_add(share).ok_or_else(|| {
                        EvechainError::Validation("stake accrued reward overflow".to_string())
                    })?;
                let source_total = stake.rewards_by_source.entry(*source).or_default();
                *source_total = source_total.checked_add(share).ok_or_else(|| {
                    EvechainError::Validation("stake reward source total overflow".to_string())
                })?;
                stake.version = balance_version_next(stake.version)?;
            }
        }
        VectorEconomyAction::ClaimStakeRewards { stake_id } => {
            let mut stake =
                state.stakes.get(stake_id).cloned().ok_or_else(|| {
                    EvechainError::NotFound(format!("stake {stake_id} not found"))
                })?;
            if stake.rewards_accrued == 0 {
                return Err(EvechainError::Validation(
                    "stake has no claimable rewards".to_string(),
                ));
            }
            verify_asset_permission(
                state,
                &stake.asset,
                &stake.wallet_id,
                actor_pubkey,
                WalletPermission::Receive,
                None,
                timestamp_ms,
            )?;
            let reward_wallet = stake_reward_wallet_id(&stake.asset, stake.risk_class);
            verify_wallet_receive_policy(state, &stake.wallet_id, &reward_wallet, actor_pubkey)?;
            let amount = stake.rewards_accrued;
            move_asset(
                state,
                &stake.asset,
                &reward_wallet,
                &stake.wallet_id,
                amount,
                timestamp_ms,
            )?;
            stake.rewards_accrued = 0;
            stake.rewards_by_source.clear();
            stake.rewards_claimed = stake.rewards_claimed.checked_add(amount).ok_or_else(|| {
                EvechainError::Validation("stake claimed rewards overflow".to_string())
            })?;
            stake.version = balance_version_next(stake.version)?;
            state.stakes.insert(stake_id.clone(), stake);
        }
        VectorEconomyAction::SlashStake {
            stake_id,
            amount,
            reason,
            evidence_ref,
            evidence_hash,
            evidence,
        } => {
            if !is_active_signer(state, actor_pubkey) {
                return Err(EvechainError::Authorization(
                    "stake slashing requires an active network signer".to_string(),
                ));
            }
            let mut stake =
                state.stakes.get(stake_id).cloned().ok_or_else(|| {
                    EvechainError::NotFound(format!("stake {stake_id} not found"))
                })?;
            if stake.status != StakeStatus::Active || *amount > stake.amount {
                return Err(EvechainError::Validation(
                    "stake slash amount exceeds active stake".to_string(),
                ));
            }
            if state.protocol_version != LEGACY_PROTOCOL_VERSION {
                let proof = evidence.as_ref().ok_or_else(|| {
                    EvechainError::Authorization(
                        "protocol vector-network/2.2.0 requires a cryptographic equivocation proof for stake slashing"
                            .to_string(),
                    )
                })?;
                verify_stake_slash_equivocation(
                    state,
                    &stake,
                    proof,
                    evidence_ref,
                    evidence_hash,
                    timestamp_ms,
                )?;
            } else if evidence.is_some() {
                return Err(EvechainError::ProfileMismatch(
                    "typed equivocation slash proofs require protocol vector-network/2.2.0"
                        .to_string(),
                ));
            }
            let escrow = stake_escrow_wallet_id(stake_id);
            move_asset(
                state,
                &stake.asset,
                &escrow,
                &format!("reserve::validator-slashing::{}", stake.asset.id()),
                *amount,
                timestamp_ms,
            )?;
            stake.amount = stake
                .amount
                .checked_sub(*amount)
                .ok_or_else(|| EvechainError::Validation("stake slash underflow".to_string()))?;
            stake.slashed_total = stake.slashed_total.checked_add(*amount).ok_or_else(|| {
                EvechainError::Validation("stake slash total overflow".to_string())
            })?;
            stake.slash_history.push(StakeSlashRecord {
                amount: *amount,
                reason: reason.clone(),
                evidence_ref: evidence_ref.clone(),
                evidence_hash: evidence_hash.to_ascii_lowercase(),
                actor_pubkey: actor_pubkey.to_string(),
                timestamp_ms,
            });
            if stake.amount == 0 {
                stake.status = StakeStatus::Slashed;
            }
            stake.version = balance_version_next(stake.version)?;
            state.stakes.insert(stake_id.clone(), stake);
        }
        VectorEconomyAction::CreateProjection {
            projection_id,
            wallet_id,
            asset,
            amount,
            payout_wallet_id,
            settlement_after_ms,
            max_loss_bps,
            payout_mandate,
        } => {
            if *settlement_after_ms <= timestamp_ms {
                return Err(EvechainError::Validation(
                    "projection settlement time must be in the future".to_string(),
                ));
            }
            if state.projections.contains_key(projection_id) {
                return Err(EvechainError::AlreadyExists(format!(
                    "projection {projection_id} already exists"
                )));
            }
            if !payout_mandate.is_legacy()
                && state.projections.values().any(|existing| {
                    !existing.payout_mandate.is_legacy()
                        && existing.payout_mandate.payout_wallet_id
                            == payout_mandate.payout_wallet_id
                        && existing.payout_mandate.nonce == payout_mandate.nonce
                })
            {
                return Err(EvechainError::ReplayRejected(
                    "projection payout mandate nonce has already been used by this wallet"
                        .to_string(),
                ));
            }
            verify_asset_exists(state, asset)?;
            verify_asset_permission(
                state,
                asset,
                wallet_id,
                actor_pubkey,
                WalletPermission::Send,
                Some(*amount),
                timestamp_ms,
            )?;
            verify_wallet_exists(state, payout_wallet_id)?;
            if state.protocol_version == LEGACY_PROTOCOL_VERSION {
                // Re-execute historic v2.1 semantics exactly until the scheduled
                // upgrade migration refunds and closes outstanding legacy positions.
                verify_asset_permission(
                    state,
                    asset,
                    payout_wallet_id,
                    actor_pubkey,
                    WalletPermission::Send,
                    Some(*amount),
                    timestamp_ms,
                )?;
            } else {
                if payout_mandate.projection_id != *projection_id
                    || payout_mandate.source_wallet_id != *wallet_id
                    || payout_mandate.destination_wallet_id != *wallet_id
                    || payout_mandate.payout_wallet_id != *payout_wallet_id
                    || payout_mandate.asset != *asset
                    || payout_mandate.principal != *amount
                    || payout_mandate.max_loss_bps != *max_loss_bps
                    || payout_mandate.not_before_ms != *settlement_after_ms
                {
                    return Err(EvechainError::Authorization(
                        "projection payout mandate does not bind the requested funding wallet, asset or terms".to_string(),
                    ));
                }
                verify_projection_payout_mandate(state, payout_mandate, timestamp_ms)?;
            }
            let escrow = projection_escrow_wallet_id(projection_id);
            move_wallet_asset(
                state,
                WalletAssetMovementRequest {
                    asset: asset,
                    from_wallet_id: wallet_id,
                    to_wallet_id: &escrow,
                    actor_pubkey: actor_pubkey,
                    permission: WalletPermission::Send,
                    amount: *amount,
                    timestamp_ms: timestamp_ms,
                },
            )?;
            state.projections.insert(
                projection_id.clone(),
                ProjectionPosition {
                    projection_id: projection_id.clone(),
                    wallet_id: wallet_id.clone(),
                    asset: asset.clone(),
                    principal: *amount,
                    payout_wallet_id: payout_wallet_id.clone(),
                    payout_mandate: payout_mandate.as_ref().clone(),
                    created_at_ms: timestamp_ms,
                    settlement_after_ms: *settlement_after_ms,
                    max_loss_bps: *max_loss_bps,
                    status: ProjectionStatus::Active,
                    loss_amount: 0,
                    gain_amount: 0,
                    outcome_tag: None,
                    outcome_hash: None,
                    outcome_evidence_ref: None,
                    outcome_evidence_hash: None,
                    version: 1,
                },
            );
        }
        VectorEconomyAction::SettleProjection {
            projection_id,
            gain,
            loss,
            outcome_tag,
            evidence_ref,
            evidence_hash,
            payout_approvals,
        } => {
            if !is_active_signer(state, actor_pubkey) {
                return Err(EvechainError::Authorization(
                    "projection settlement requires an active network signer".to_string(),
                ));
            }
            let mut projection =
                state
                    .projections
                    .get(projection_id)
                    .cloned()
                    .ok_or_else(|| {
                        EvechainError::NotFound(format!("projection {projection_id} not found"))
                    })?;
            let mandate = &projection.payout_mandate;
            let legacy_protocol = state.protocol_version == LEGACY_PROTOCOL_VERSION;
            let mandate_matches = if legacy_protocol {
                mandate.is_legacy()
            } else {
                !mandate.is_legacy()
                    && timestamp_ms >= mandate.not_before_ms
                    && timestamp_ms < mandate.expires_at_ms
                    && mandate.projection_id == projection.projection_id
                    && mandate.source_wallet_id == projection.wallet_id
                    && mandate.destination_wallet_id == projection.wallet_id
                    && mandate.payout_wallet_id == projection.payout_wallet_id
                    && mandate.asset == projection.asset
                    && mandate.principal == projection.principal
                    && mandate.max_loss_bps == projection.max_loss_bps
            };
            if projection.status != ProjectionStatus::Active
                || timestamp_ms < projection.settlement_after_ms
                || !mandate_matches
            {
                return Err(EvechainError::Validation(
                    "projection is not eligible for settlement under its active protocol mandate"
                        .to_string(),
                ));
            }
            if !legacy_protocol {
                // A payout mandate is consent, not an immortal capability. Check
                // that its signing keys remain active and within their limits at
                // the exact state transition that would debit the payout wallet.
                verify_projection_payout_mandate(state, mandate, timestamp_ms)?;
            }
            let max_loss = projection
                .principal
                .checked_mul(projection.max_loss_bps as u128)
                .ok_or_else(|| {
                    EvechainError::Validation("projection loss cap overflow".to_string())
                })?
                / 10_000;
            if *loss > max_loss || *loss > projection.principal {
                return Err(EvechainError::Validation(
                    "projection loss exceeds its committed loss limit".to_string(),
                ));
            }
            let maximum_gain = if legacy_protocol {
                projection.principal
            } else {
                mandate.max_gain
            };
            if *gain > maximum_gain {
                return Err(EvechainError::Validation(
                    "projection gain exceeds the payout wallet's authorized limit".to_string(),
                ));
            }
            if !legacy_protocol {
                verify_projection_settlement_approvals(
                    state,
                    &projection,
                    &ProjectionSettlementOutcome {
                        gain: *gain,
                        loss: *loss,
                        outcome_tag,
                        evidence_ref,
                        evidence_hash,
                    },
                    payout_approvals,
                    timestamp_ms,
                )?;
            }
            let payout = projection.principal.checked_sub(*loss).ok_or_else(|| {
                EvechainError::Validation("projection payout underflow".to_string())
            })?;
            let escrow = projection_escrow_wallet_id(projection_id);
            if payout > 0 {
                move_asset(
                    state,
                    &projection.asset,
                    &escrow,
                    &projection.wallet_id,
                    payout,
                    timestamp_ms,
                )?;
            }
            if *gain > 0 {
                verify_wallet_receive_policy(
                    state,
                    &projection.wallet_id,
                    &projection.payout_wallet_id,
                    actor_pubkey,
                )?;
                move_asset(
                    state,
                    &projection.asset,
                    &projection.payout_wallet_id,
                    &projection.wallet_id,
                    *gain,
                    timestamp_ms,
                )?;
            }
            projection.status = ProjectionStatus::Settled;
            projection.loss_amount = *loss;
            projection.gain_amount = *gain;
            projection.outcome_tag = Some(outcome_tag.clone());
            projection.outcome_evidence_ref = Some(evidence_ref.clone());
            projection.outcome_evidence_hash = Some(evidence_hash.clone());
            projection.outcome_hash = Some(if legacy_protocol {
                // Preserve the v2.1 event hash byte-for-byte during historical replay.
                blake3_hex(&canonical_json_bytes(&(
                    projection_id,
                    projection.principal,
                    gain,
                    loss,
                    outcome_tag,
                    timestamp_ms,
                ))?)
            } else {
                blake3_hex(&canonical_json_bytes(&(
                    projection_id,
                    projection.principal,
                    gain,
                    loss,
                    outcome_tag,
                    evidence_ref,
                    evidence_hash,
                    mandate.nonce.as_str(),
                    timestamp_ms,
                ))?)
            });
            projection.version = balance_version_next(projection.version)?;
            state.projections.insert(projection_id.clone(), projection);
        }
        VectorEconomyAction::CreateInsurancePool {
            pool_id,
            owner_wallet_id,
            asset,
            coverage_bps,
            premium_bps,
        } => {
            if state.insurance_pools.contains_key(pool_id) {
                return Err(EvechainError::AlreadyExists(format!(
                    "insurance pool {pool_id} already exists"
                )));
            }
            verify_asset_exists(state, asset)?;
            verify_asset_permission(
                state,
                asset,
                owner_wallet_id,
                actor_pubkey,
                WalletPermission::ManageKeys,
                None,
                timestamp_ms,
            )?;
            state.insurance_pools.insert(
                pool_id.clone(),
                InsurancePool {
                    pool_id: pool_id.clone(),
                    owner_wallet_id: owner_wallet_id.clone(),
                    asset: asset.clone(),
                    coverage_bps: *coverage_bps,
                    premium_bps: *premium_bps,
                    total_contributions: 0,
                    total_premiums: 0,
                    total_claims: 0,
                    total_provider_rewards_paid: 0,
                    claims: BTreeMap::new(),
                    claimed_references: std::collections::BTreeSet::new(),
                    insured_references: std::collections::BTreeSet::new(),
                    provider_contributions: BTreeMap::new(),
                    provider_rewards_accrued: BTreeMap::new(),
                    created_at_ms: timestamp_ms,
                    version: 1,
                },
            );
        }
        VectorEconomyAction::ContributeInsurance {
            pool_id,
            provider_wallet_id,
            amount,
        } => {
            let mut pool = state.insurance_pools.get(pool_id).cloned().ok_or_else(|| {
                EvechainError::NotFound(format!("insurance pool {pool_id} not found"))
            })?;
            verify_asset_permission(
                state,
                &pool.asset,
                provider_wallet_id,
                actor_pubkey,
                WalletPermission::Send,
                Some(*amount),
                timestamp_ms,
            )?;
            let escrow = insurance_escrow_wallet_id(pool_id);
            move_wallet_asset(
                state,
                WalletAssetMovementRequest {
                    asset: &pool.asset,
                    from_wallet_id: provider_wallet_id,
                    to_wallet_id: &escrow,
                    actor_pubkey: actor_pubkey,
                    permission: WalletPermission::Send,
                    amount: *amount,
                    timestamp_ms: timestamp_ms,
                },
            )?;
            pool.total_contributions =
                pool.total_contributions
                    .checked_add(*amount)
                    .ok_or_else(|| {
                        EvechainError::Validation(
                            "insurance contribution total overflow".to_string(),
                        )
                    })?;
            let contribution = pool
                .provider_contributions
                .entry(provider_wallet_id.clone())
                .or_default();
            *contribution = contribution.checked_add(*amount).ok_or_else(|| {
                EvechainError::Validation("insurance provider contribution overflow".to_string())
            })?;
            pool.version = balance_version_next(pool.version)?;
            state.insurance_pools.insert(pool_id.clone(), pool);
        }
        VectorEconomyAction::PurchaseInsuranceCoverage {
            pool_id,
            coverage_id,
            insured_wallet_id,
            reference_kind,
            reference_id,
            coverage_amount,
        } => {
            let mut pool = state.insurance_pools.get(pool_id).cloned().ok_or_else(|| {
                EvechainError::NotFound(format!("insurance pool {pool_id} not found"))
            })?;
            if state.insurance_coverages.contains_key(coverage_id) {
                return Err(EvechainError::AlreadyExists(format!(
                    "insurance coverage {coverage_id} already exists"
                )));
            }
            let reference_key = format!("{reference_kind:?}::{reference_id}");
            if pool.insured_references.contains(&reference_key) {
                return Err(EvechainError::AlreadyExists(
                    "this risk reference is already insured by this pool".to_string(),
                ));
            }
            let exposure = match reference_kind {
                InsuranceReferenceKind::LoanDefault => {
                    let loan = state.loans.get(reference_id).ok_or_else(|| {
                        EvechainError::NotFound(format!("loan {reference_id} not found"))
                    })?;
                    if loan.status != LoanStatus::Active || loan.defaulted {
                        return Err(EvechainError::Validation(
                            "only an active, non-defaulted loan can be insured".to_string(),
                        ));
                    }
                    if pool.asset != EconomicAsset::Token(loan.token_id.clone())
                        || insured_wallet_id != &loan.lender_wallet_id
                    {
                        return Err(EvechainError::Validation(
                            "loan coverage must insure the lender in the loan's token".to_string(),
                        ));
                    }
                    loan.disbursed_amount
                        .saturating_sub(loan.repaid_amount)
                        .saturating_sub(loan.obligations_recovered)
                        .saturating_add(loan.accrued_interest)
                }
                InsuranceReferenceKind::ProjectionLoss => {
                    let projection = state.projections.get(reference_id).ok_or_else(|| {
                        EvechainError::NotFound(format!("projection {reference_id} not found"))
                    })?;
                    if projection.status != ProjectionStatus::Active
                        || pool.asset != projection.asset
                        || insured_wallet_id != &projection.wallet_id
                    {
                        return Err(EvechainError::Validation(
                            "projection coverage must insure the active projection owner in the same asset".to_string(),
                        ));
                    }
                    projection.principal
                }
            };
            if exposure == 0 {
                return Err(EvechainError::Validation(
                    "insurance reference has no remaining exposure".to_string(),
                ));
            }
            let maximum_coverage =
                exposure
                    .checked_mul(pool.coverage_bps as u128)
                    .ok_or_else(|| {
                        EvechainError::Validation("insurance coverage limit overflow".to_string())
                    })?
                    / 10_000;
            if *coverage_amount > maximum_coverage {
                return Err(EvechainError::Validation(format!(
                    "coverage amount exceeds pool coverage limit {maximum_coverage}"
                )));
            }
            if pool.total_contributions == 0 {
                return Err(EvechainError::Validation(
                    "insurance pool must have provider capital before selling coverage".to_string(),
                ));
            }

            let escrow = insurance_escrow_wallet_id(pool_id);
            let escrow_balance = asset_balance(state, &pool.asset, &escrow);
            let reward_liability =
                pool.provider_rewards_accrued
                    .values()
                    .try_fold(0u128, |sum, value| {
                        sum.checked_add(*value).ok_or_else(|| {
                            EvechainError::Validation(
                                "insurance reward liability overflow".to_string(),
                            )
                        })
                    })?;
            let reserved_coverage = state
                .insurance_coverages
                .values()
                .filter(|coverage| coverage.pool_id == *pool_id && coverage.active)
                .try_fold(0u128, |sum, coverage| {
                    sum.checked_add(
                        coverage
                            .coverage_amount
                            .saturating_sub(coverage.claims_paid),
                    )
                    .ok_or_else(|| {
                        EvechainError::Validation(
                            "insurance coverage commitment overflow".to_string(),
                        )
                    })
                })?;
            let unencumbered = escrow_balance.saturating_sub(reward_liability);
            if *coverage_amount > unencumbered.saturating_sub(reserved_coverage) {
                return Err(EvechainError::Validation(
                    "insurance pool lacks unencumbered capital for this coverage commitment"
                        .to_string(),
                ));
            }

            let premium_product = coverage_amount
                .checked_mul(pool.premium_bps as u128)
                .ok_or_else(|| {
                    EvechainError::Validation("insurance premium overflow".to_string())
                })?;
            let premium_floor = premium_product / 10_000;
            let premium = if premium_product % 10_000 == 0 {
                premium_floor
            } else {
                premium_floor.checked_add(1).ok_or_else(|| {
                    EvechainError::Validation("insurance premium rounding overflow".to_string())
                })?
            };
            verify_asset_permission(
                state,
                &pool.asset,
                insured_wallet_id,
                actor_pubkey,
                WalletPermission::Send,
                Some(premium),
                timestamp_ms,
            )?;
            if premium > 0 {
                move_wallet_asset(
                    state,
                    WalletAssetMovementRequest {
                        asset: &pool.asset,
                        from_wallet_id: insured_wallet_id,
                        to_wallet_id: &escrow,
                        actor_pubkey: actor_pubkey,
                        permission: WalletPermission::Send,
                        amount: premium,
                        timestamp_ms: timestamp_ms,
                    },
                )?;

                // Half of every premium is allocated pro-rata to capital providers;
                // the other half remains in the pool as additional loss-absorbing reserve.
                let provider_reward_pool = premium / 2;
                if provider_reward_pool > 0 {
                    let providers: Vec<(String, u128)> = pool
                        .provider_contributions
                        .iter()
                        .map(|(wallet, amount)| (wallet.clone(), *amount))
                        .collect();
                    let total_provider_weight =
                        providers.iter().try_fold(0u128, |sum, (_, amount)| {
                            sum.checked_add(*amount).ok_or_else(|| {
                                EvechainError::Validation(
                                    "insurance provider weight overflow".to_string(),
                                )
                            })
                        })?;
                    if total_provider_weight == 0 {
                        return Err(EvechainError::Validation(
                            "insurance premium cannot be distributed without providers".to_string(),
                        ));
                    }
                    let mut allocated = 0u128;
                    for (index, (provider_wallet_id, weight)) in providers.iter().enumerate() {
                        let share = if index + 1 == providers.len() {
                            provider_reward_pool.checked_sub(allocated).ok_or_else(|| {
                                EvechainError::Validation(
                                    "insurance reward remainder underflow".to_string(),
                                )
                            })?
                        } else {
                            provider_reward_pool.checked_mul(*weight).ok_or_else(|| {
                                EvechainError::Validation(
                                    "insurance reward share overflow".to_string(),
                                )
                            })? / total_provider_weight
                        };
                        allocated = allocated.checked_add(share).ok_or_else(|| {
                            EvechainError::Validation(
                                "insurance reward allocation overflow".to_string(),
                            )
                        })?;
                        let accrued = pool
                            .provider_rewards_accrued
                            .entry(provider_wallet_id.clone())
                            .or_default();
                        *accrued = accrued.checked_add(share).ok_or_else(|| {
                            EvechainError::Validation(
                                "insurance provider reward overflow".to_string(),
                            )
                        })?;
                    }
                }
            }
            pool.total_premiums = pool.total_premiums.checked_add(premium).ok_or_else(|| {
                EvechainError::Validation("insurance premium total overflow".to_string())
            })?;
            pool.insured_references.insert(reference_key);
            pool.version = balance_version_next(pool.version)?;
            state.insurance_coverages.insert(
                coverage_id.clone(),
                InsuranceCoverage {
                    coverage_id: coverage_id.clone(),
                    pool_id: pool_id.clone(),
                    insured_wallet_id: insured_wallet_id.clone(),
                    reference_kind: *reference_kind,
                    reference_id: reference_id.clone(),
                    coverage_amount: *coverage_amount,
                    premium_paid: premium,
                    claims_paid: 0,
                    active: true,
                    created_at_ms: timestamp_ms,
                    version: 1,
                },
            );
            state.insurance_pools.insert(pool_id.clone(), pool);
        }
        VectorEconomyAction::ClaimInsuranceProviderRewards {
            pool_id,
            provider_wallet_id,
            amount,
        } => {
            let mut pool = state.insurance_pools.get(pool_id).cloned().ok_or_else(|| {
                EvechainError::NotFound(format!("insurance pool {pool_id} not found"))
            })?;
            let accrued = pool
                .provider_rewards_accrued
                .get(provider_wallet_id)
                .copied()
                .unwrap_or(0);
            if *amount > accrued || *amount == 0 {
                return Err(EvechainError::Validation(
                    "insurance provider reward claim exceeds accrued rewards".to_string(),
                ));
            }
            verify_asset_permission(
                state,
                &pool.asset,
                provider_wallet_id,
                actor_pubkey,
                WalletPermission::Receive,
                None,
                timestamp_ms,
            )?;
            let escrow = insurance_escrow_wallet_id(pool_id);
            verify_wallet_receive_policy(state, provider_wallet_id, &escrow, actor_pubkey)?;
            move_asset(
                state,
                &pool.asset,
                &escrow,
                provider_wallet_id,
                *amount,
                timestamp_ms,
            )?;
            let remaining = accrued.checked_sub(*amount).ok_or_else(|| {
                EvechainError::Validation("insurance provider reward underflow".to_string())
            })?;
            if remaining == 0 {
                pool.provider_rewards_accrued.remove(provider_wallet_id);
            } else {
                pool.provider_rewards_accrued
                    .insert(provider_wallet_id.clone(), remaining);
            }
            pool.total_provider_rewards_paid = pool
                .total_provider_rewards_paid
                .checked_add(*amount)
                .ok_or_else(|| {
                    EvechainError::Validation(
                        "insurance provider rewards paid overflow".to_string(),
                    )
                })?;
            pool.version = balance_version_next(pool.version)?;
            state.insurance_pools.insert(pool_id.clone(), pool);
        }
        VectorEconomyAction::ClaimInsurance {
            pool_id,
            coverage_id,
            claim_id,
            reference_kind,
            reference_id,
            amount,
        } => {
            let mut pool = state.insurance_pools.get(pool_id).cloned().ok_or_else(|| {
                EvechainError::NotFound(format!("insurance pool {pool_id} not found"))
            })?;
            if pool.claims.contains_key(claim_id) {
                return Err(EvechainError::AlreadyExists(format!(
                    "insurance claim {claim_id} already exists"
                )));
            }
            let mut coverage = state
                .insurance_coverages
                .get(coverage_id)
                .cloned()
                .ok_or_else(|| {
                    EvechainError::NotFound(format!("insurance coverage {coverage_id} not found"))
                })?;
            if coverage.pool_id != *pool_id
                || coverage.reference_kind != *reference_kind
                || coverage.reference_id != *reference_id
                || !coverage.active
            {
                return Err(EvechainError::Validation(
                    "insurance claim does not match active coverage".to_string(),
                ));
            }
            let (beneficiary, exposure) = match reference_kind {
                InsuranceReferenceKind::LoanDefault => {
                    let loan = state.loans.get(reference_id).ok_or_else(|| {
                        EvechainError::NotFound(format!("loan {reference_id} not found"))
                    })?;
                    if pool.asset != EconomicAsset::Token(loan.token_id.clone())
                        || !loan.defaulted
                        || coverage.insured_wallet_id != loan.lender_wallet_id
                    {
                        return Err(EvechainError::Validation(
                            "loan insurance claim requires matching asset, lender coverage and default".to_string(),
                        ));
                    }
                    let principal = if loan.disbursed_amount > 0 {
                        loan.disbursed_amount
                    } else {
                        loan.principal
                    };
                    let owed = principal
                        .checked_add(loan.accrued_interest)
                        .ok_or_else(|| {
                            EvechainError::Validation("loan debt overflow".to_string())
                        })?;
                    (
                        loan.lender_wallet_id.clone(),
                        owed.saturating_sub(loan.repaid_amount)
                            .saturating_sub(loan.obligations_recovered),
                    )
                }
                InsuranceReferenceKind::ProjectionLoss => {
                    let projection = state.projections.get(reference_id).ok_or_else(|| {
                        EvechainError::NotFound(format!("projection {reference_id} not found"))
                    })?;
                    if pool.asset != projection.asset
                        || coverage.insured_wallet_id != projection.wallet_id
                        || projection.status != ProjectionStatus::Settled
                        || projection.loss_amount == 0
                    {
                        return Err(EvechainError::Validation(
                            "projection insurance claim requires matching settled-loss coverage"
                                .to_string(),
                        ));
                    }
                    (projection.wallet_id.clone(), projection.loss_amount)
                }
            };
            verify_asset_permission(
                state,
                &pool.asset,
                &beneficiary,
                actor_pubkey,
                WalletPermission::Receive,
                None,
                timestamp_ms,
            )?;
            let remaining_coverage = coverage
                .coverage_amount
                .saturating_sub(coverage.claims_paid);
            let remaining_exposure = exposure.saturating_sub(coverage.claims_paid);
            if *amount > remaining_coverage || *amount > remaining_exposure {
                return Err(EvechainError::Validation(format!(
                    "claim exceeds remaining coverage or verified exposure (coverage={remaining_coverage}, exposure={remaining_exposure})"
                )));
            }
            let escrow = insurance_escrow_wallet_id(pool_id);
            verify_wallet_receive_policy(state, &beneficiary, &escrow, actor_pubkey)?;
            let available = asset_balance(state, &pool.asset, &escrow);
            if *amount > available {
                return Err(EvechainError::Validation(format!(
                    "claim exceeds available insurance pool balance (available={available})"
                )));
            }
            move_asset(
                state,
                &pool.asset,
                &escrow,
                &beneficiary,
                *amount,
                timestamp_ms,
            )?;
            coverage.claims_paid = coverage.claims_paid.checked_add(*amount).ok_or_else(|| {
                EvechainError::Validation("insurance coverage claims total overflow".to_string())
            })?;
            if coverage.claims_paid >= coverage.coverage_amount || *amount >= remaining_exposure {
                coverage.active = false;
            }
            coverage.version = balance_version_next(coverage.version)?;
            state
                .insurance_coverages
                .insert(coverage_id.clone(), coverage);
            pool.claims.insert(claim_id.clone(), *amount);
            pool.total_claims = pool.total_claims.checked_add(*amount).ok_or_else(|| {
                EvechainError::Validation("insurance claim total overflow".to_string())
            })?;
            pool.version = balance_version_next(pool.version)?;
            state.insurance_pools.insert(pool_id.clone(), pool);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::GenesisConfig;

    #[test]
    fn delegated_wallet_key_asset_allowlist_scopes_resource_dimensions() {
        let mut state = test_state();

        for (dimension_id, kind) in [
            ("compute", ResourceDimensionKind::Compute),
            ("energy", ResourceDimensionKind::Energy),
        ] {
            let register = VectorEconomyAction::RegisterDimension {
                dimension_id: dimension_id.to_string(),
                kind,
                issuer_wallet_id: "wallet_a".to_string(),
                max_supply: 1_000,
                unit_value_base: 1,
                transferable: true,
            };
            apply_vector_economy_action(&mut state, &register, "actor", 1).unwrap();

            let issue = VectorEconomyAction::IssueResource {
                dimension_id: dimension_id.to_string(),
                to_wallet_id: "wallet_a".to_string(),
                amount: 100,
            };
            apply_vector_economy_action(&mut state, &issue, "actor", 2).unwrap();
        }

        state
            .wallets
            .get_mut("wallet_a")
            .unwrap()
            .authorized_keys
            .insert(
                "resource-delegate".to_string(),
                WalletKeyBinding {
                    public_key_hex: "resource-delegate".to_string(),
                    role: "delegate".to_string(),
                    permissions: vec![WalletPermission::Send],
                    allowed_token_ids: vec!["RESOURCE:compute".to_string()],
                    max_amount_per_op: Some(10),
                    expires_at_ms: Some(100),
                    revoked: false,
                    revoked_at_ms: None,
                    pop_nonce: Some("resource-scope-test".to_string()),
                    added_by: "actor".to_string(),
                    added_at_ms: 1,
                },
            );

        // The authorized dimension can be consumed through the real reducer path.
        consume_resource_from_wallet(
            &mut state,
            "compute",
            "wallet_a",
            10,
            "resource-delegate",
            "delegated-resource-scope-test",
            10,
        )
        .unwrap();
        assert_eq!(
            state.resource_balances["wallet_a"].vector.get("compute"),
            90
        );

        // A different resource dimension is rejected before its balance changes.
        let energy_before = state.resource_balances["wallet_a"].vector.get("energy");
        assert!(matches!(
            consume_resource_from_wallet(
                &mut state,
                "energy",
                "wallet_a",
                1,
                "resource-delegate",
                "delegated-resource-scope-test",
                10,
            ),
            Err(EvechainError::Authorization(_))
        ));
        assert_eq!(
            state.resource_balances["wallet_a"].vector.get("energy"),
            energy_before
        );

        // Asset-specific limits and expiry are still enforced for resource debits.
        assert!(matches!(
            consume_resource_from_wallet(
                &mut state,
                "compute",
                "wallet_a",
                11,
                "resource-delegate",
                "delegated-resource-scope-test",
                10,
            ),
            Err(EvechainError::Authorization(_))
        ));
        assert!(matches!(
            consume_resource_from_wallet(
                &mut state,
                "compute",
                "wallet_a",
                1,
                "resource-delegate",
                "delegated-resource-scope-test",
                100,
            ),
            Err(EvechainError::Authorization(_))
        ));

        // A resource-only allowlist does not authorize token spending.
        assert!(matches!(
            verify_asset_permission(
                &state,
                &EconomicAsset::Token("token-a".to_string()),
                "wallet_a",
                "resource-delegate",
                WalletPermission::Send,
                Some(1),
                10,
            ),
            Err(EvechainError::Authorization(_))
        ));

        verify_resource_supply_conservation(&state, "compute").unwrap();
        verify_resource_supply_conservation(&state, "energy").unwrap();
    }

    #[test]
    fn wallet_asset_debit_boundary_rechecks_delegate_scope_limits_and_expiry() {
        let mut state = test_state();
        let register = VectorEconomyAction::RegisterDimension {
            dimension_id: "compute".to_string(),
            kind: ResourceDimensionKind::Compute,
            issuer_wallet_id: "wallet_a".to_string(),
            max_supply: 1_000,
            unit_value_base: 1,
            transferable: true,
        };
        apply_vector_economy_action(&mut state, &register, "actor", 1).unwrap();
        let issue = VectorEconomyAction::IssueResource {
            dimension_id: "compute".to_string(),
            to_wallet_id: "wallet_a".to_string(),
            amount: 100,
        };
        apply_vector_economy_action(&mut state, &issue, "actor", 2).unwrap();

        state
            .wallets
            .get_mut("wallet_a")
            .unwrap()
            .authorized_keys
            .insert(
                "limited-delegate".to_string(),
                WalletKeyBinding {
                    public_key_hex: "limited-delegate".to_string(),
                    role: "delegate".to_string(),
                    permissions: vec![WalletPermission::Send],
                    allowed_token_ids: vec!["RESOURCE:compute".to_string()],
                    max_amount_per_op: Some(10),
                    expires_at_ms: Some(100),
                    revoked: false,
                    revoked_at_ms: None,
                    pop_nonce: Some("debit-boundary-test".to_string()),
                    added_by: "actor".to_string(),
                    added_at_ms: 1,
                },
            );

        let before = state.resource_balances["wallet_a"].clone();
        assert!(
            move_wallet_asset(
                &mut state,
                WalletAssetMovementRequest {
                    asset: &EconomicAsset::Resource("compute".to_string()),
                    from_wallet_id: "wallet_a",
                    to_wallet_id: "wallet_b",
                    actor_pubkey: "consensus-proposer",
                    permission: WalletPermission::Send,
                    amount: 1,
                    timestamp_ms: 10,
                },
            )
            .is_err(),
            "consensus proposer authority alone must not grant wallet debit consent"
        );
        assert_eq!(state.resource_balances["wallet_a"], before);
        assert_eq!(state.resource_balances.get("wallet_b"), None);

        assert!(matches!(
            move_wallet_asset(
                &mut state,
                WalletAssetMovementRequest {
                    asset: &EconomicAsset::Resource("compute".to_string()),
                    from_wallet_id: "wallet_a",
                    to_wallet_id: "wallet_b",
                    actor_pubkey: "limited-delegate",
                    permission: WalletPermission::Send,
                    amount: 11,
                    timestamp_ms: 10,
                },
            ),
            Err(EvechainError::Authorization(_))
        ));
        assert_eq!(state.resource_balances["wallet_a"], before);
        assert_eq!(state.resource_balances.get("wallet_b"), None);

        move_wallet_asset(
            &mut state,
            WalletAssetMovementRequest {
                asset: &EconomicAsset::Resource("compute".to_string()),
                from_wallet_id: "wallet_a",
                to_wallet_id: "wallet_b",
                actor_pubkey: "limited-delegate",
                permission: WalletPermission::Send,
                amount: 10,
                timestamp_ms: 10,
            },
        )
        .expect("authorized debit at shared boundary");
        assert_eq!(
            state.resource_balances["wallet_a"].vector.get("compute"),
            90
        );
        assert_eq!(
            state.resource_balances["wallet_b"].vector.get("compute"),
            10
        );

        let before_expiry = state.resource_balances["wallet_a"].clone();
        assert!(matches!(
            move_wallet_asset(
                &mut state,
                WalletAssetMovementRequest {
                    asset: &EconomicAsset::Resource("compute".to_string()),
                    from_wallet_id: "wallet_a",
                    to_wallet_id: "wallet_b",
                    actor_pubkey: "limited-delegate",
                    permission: WalletPermission::Send,
                    amount: 1,
                    timestamp_ms: 100,
                },
            ),
            Err(EvechainError::Authorization(_))
        ));
        assert_eq!(state.resource_balances["wallet_a"], before_expiry);
    }

    #[test]
    fn common_asset_authorization_rejects_multisig_without_cosignatures() {
        let mut state = test_state();
        state
            .wallets
            .get_mut("wallet_a")
            .unwrap()
            .approval_threshold = 2;

        for permission in [
            WalletPermission::Send,
            WalletPermission::Drain,
            WalletPermission::LoanInteract,
            WalletPermission::ManageKeys,
        ] {
            let result = verify_asset_permission(
                &state,
                &EconomicAsset::Resource("compute".to_string()),
                "wallet_a",
                "actor",
                permission,
                Some(1),
                10,
            );
            assert!(matches!(result, Err(EvechainError::Authorization(_))));
        }
    }

    #[test]
    fn resource_consumption_cannot_use_a_nested_authorization_bypass() {
        let mut state = test_state();
        let register = VectorEconomyAction::RegisterDimension {
            dimension_id: "compute".to_string(),
            kind: ResourceDimensionKind::Compute,
            issuer_wallet_id: "wallet_a".to_string(),
            max_supply: 1_000,
            unit_value_base: 1,
            transferable: true,
        };
        apply_vector_economy_action(&mut state, &register, "actor", 1).unwrap();
        let issue = VectorEconomyAction::IssueResource {
            dimension_id: "compute".to_string(),
            to_wallet_id: "wallet_a".to_string(),
            amount: 100,
        };
        apply_vector_economy_action(&mut state, &issue, "actor", 2).unwrap();
        state
            .wallets
            .get_mut("wallet_a")
            .unwrap()
            .approval_threshold = 2;

        let result = consume_resource_from_wallet(
            &mut state,
            "compute",
            "wallet_a",
            10,
            "actor",
            "nested-test",
            3,
        );
        assert!(matches!(result, Err(EvechainError::Authorization(_))));
        assert_eq!(
            state.resource_balances["wallet_a"].vector.get("compute"),
            100
        );
        verify_resource_supply_conservation(&state, "compute").unwrap();
    }

    #[test]
    fn shared_asset_move_rolls_back_source_debit_when_destination_credit_fails() {
        let mut state = test_state();
        let register = VectorEconomyAction::RegisterDimension {
            dimension_id: "compute".to_string(),
            kind: ResourceDimensionKind::Compute,
            issuer_wallet_id: "wallet_a".to_string(),
            max_supply: u64::MAX as u128,
            unit_value_base: 1,
            transferable: true,
        };
        apply_vector_economy_action(&mut state, &register, "actor", 1).unwrap();
        let issue = VectorEconomyAction::IssueResource {
            dimension_id: "compute".to_string(),
            to_wallet_id: "wallet_a".to_string(),
            amount: 10,
        };
        apply_vector_economy_action(&mut state, &issue, "actor", 2).unwrap();

        let source_before = state.resource_balances["wallet_a"].clone();
        let mut destination_before = ResourceVectorBalance {
            wallet_id: "wallet_b".to_string(),
            vector: ResourceVector::default(),
            updated_at_ms: 0,
            version: 0,
        };
        destination_before
            .vector
            .checked_add("compute", u128::MAX)
            .unwrap();
        state
            .resource_balances
            .insert("wallet_b".to_string(), destination_before.clone());

        let result = move_asset(
            &mut state,
            &EconomicAsset::Resource("compute".to_string()),
            "wallet_a",
            "wallet_b",
            1,
            3,
        );

        assert!(matches!(result, Err(EvechainError::Validation(_))));
        assert_eq!(state.resource_balances["wallet_a"], source_before);
        assert_eq!(state.resource_balances["wallet_b"], destination_before);
    }

    #[test]
    fn shared_receive_policy_guard_honors_open_frozen_and_restricted_modes() {
        let mut state = test_state();

        verify_wallet_receive_policy(&state, "wallet_b", "wallet_a", "actor").unwrap();

        state.wallets.get_mut("wallet_b").unwrap().receive_policy = WalletReceivePolicy::Frozen;
        assert!(matches!(
            verify_wallet_receive_policy(&state, "wallet_b", "wallet_a", "actor"),
            Err(EvechainError::Authorization(_))
        ));

        state.wallets.get_mut("wallet_b").unwrap().receive_policy =
            WalletReceivePolicy::Restricted {
                allowed_senders: std::collections::BTreeSet::from(["wallet_a".to_string()]),
            };
        verify_wallet_receive_policy(&state, "wallet_b", "wallet_a", "actor").unwrap();
        assert!(matches!(
            verify_wallet_receive_policy(&state, "wallet_b", "wallet_outsider", "actor"),
            Err(EvechainError::Authorization(_))
        ));
    }

    #[test]
    fn resource_vector_uses_integer_components_and_checked_arithmetic() {
        let mut vector = ResourceVector::default();
        vector.checked_add("compute", 5).unwrap();
        vector.checked_add("authratio", 2).unwrap();
        assert_eq!(vector.get("compute"), 5);
        assert_eq!(vector.get("authratio"), 2);
        vector.checked_sub("compute", 3).unwrap();
        assert_eq!(vector.get("compute"), 2);
        assert!(vector.checked_sub("compute", 3).is_err());
    }

    #[test]
    fn stake_slashing_requires_cryptographic_equivocation_proof() {
        let mut state = test_state();
        let validator_key = KeypairMaterial::generate("slash-validator");
        let validator_pubkey = validator_key.public_key_hex.clone();
        state.wallets.get_mut("wallet_a").unwrap().owner_pubkey = validator_pubkey.clone();
        state.signers.push(ConsensusSigner {
            signer_id: "slash-validator".to_string(),
            node_id: "slash-node".to_string(),
            signer_pubkey_hex: validator_pubkey.clone(),
            weight: 100,
            active: true,
            joined_epoch: state.signer_epoch,
        });

        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::RegisterDimension {
                dimension_id: "compute".to_string(),
                kind: ResourceDimensionKind::Compute,
                issuer_wallet_id: "wallet_a".to_string(),
                max_supply: 1_000,
                unit_value_base: 1,
                transferable: true,
            },
            &validator_pubkey,
            1,
        )
        .unwrap();
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::IssueResource {
                dimension_id: "compute".to_string(),
                to_wallet_id: "wallet_a".to_string(),
                amount: 100,
            },
            &validator_pubkey,
            2,
        )
        .unwrap();
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::CreateStake {
                stake_id: "stake_evidence".to_string(),
                wallet_id: "wallet_a".to_string(),
                asset: EconomicAsset::Resource("compute".to_string()),
                amount: 100,
                risk_class: StakeRiskClass::Validator,
                lock_duration_ms: 10_000,
            },
            &validator_pubkey,
            3,
        )
        .unwrap();

        let mut first_support = ConsensusSupport {
            proposal_id: "proposal-a".to_string(),
            proposal_digest: "a".repeat(64),
            network_id: state.network_id.clone(),
            genesis_commitment: state.genesis_commitment.clone(),
            protocol_version: state.protocol_version.clone(),
            height: 1,
            round: 0,
            epoch: state.signer_epoch,
            signer_set_hash: "b".repeat(64),
            consensus_parameters_hash: state.consensus_parameters_hash.clone(),
            parent_commitment: "c".repeat(64),
            pre_state_root: "d".repeat(64),
            post_state_root: "e".repeat(64),
            operation_scope: "TEST_PROPOSAL".to_string(),
            support_phase: SupportPhase::Commit,
            signer_id: "slash-validator".to_string(),
            signer_pubkey_hex: validator_pubkey.clone(),
            approve: true,
            timestamp_ms: 1,
            signature: String::new(),
        };
        first_support.signature = validator_key
            .sign(&first_support.canonical_signing_bytes().unwrap())
            .unwrap();

        let mut conflicting_support = first_support.clone();
        conflicting_support.proposal_id = "proposal-b".to_string();
        conflicting_support.proposal_digest = "f".repeat(64);
        conflicting_support.post_state_root = "1".repeat(64);
        conflicting_support.timestamp_ms = 2;
        conflicting_support.signature = validator_key
            .sign(&conflicting_support.canonical_signing_bytes().unwrap())
            .unwrap();

        let evidence = EquivocationEvidence {
            network_id: state.network_id.clone(),
            genesis_commitment: state.genesis_commitment.clone(),
            protocol_version: state.protocol_version.clone(),
            signer_id: "slash-validator".to_string(),
            pubkey_fingerprint: pubkey_fingerprint(&validator_pubkey).unwrap(),
            epoch: state.signer_epoch,
            height: 1,
            round: 0,
            support_phase: SupportPhase::Commit,
            reason: "two conflicting signed supports in one commit slot".to_string(),
            support_a: first_support,
            support_b: conflicting_support,
            detected_at_ms: 3,
        };
        let evidence_hash = blake3_hex(&canonical_json_bytes(&evidence).unwrap());
        let evidence_ref = format!("equivocation://{evidence_hash}");
        evidence.verify_cryptographic_conflict().unwrap();

        let slash = VectorEconomyAction::SlashStake {
            stake_id: "stake_evidence".to_string(),
            amount: 25,
            reason: "confirmed double-signing".to_string(),
            evidence_ref: evidence_ref.clone(),
            evidence_hash: evidence_hash.clone(),
            evidence: Some(Box::new(evidence.clone())),
        };
        apply_vector_economy_action(&mut state, &slash, &validator_pubkey, 4).unwrap();

        let stake = state.stakes.get("stake_evidence").unwrap();
        assert_eq!(stake.amount, 75);
        assert_eq!(stake.slashed_total, 25);
        assert_eq!(stake.slash_history.len(), 1);
        assert_eq!(stake.slash_history[0].amount, 25);
        assert_eq!(stake.slash_history[0].reason, "confirmed double-signing");
        assert_eq!(stake.slash_history[0].evidence_ref, evidence_ref);
        assert_eq!(stake.slash_history[0].evidence_hash, evidence_hash);
        assert_eq!(stake.slash_history[0].actor_pubkey, validator_pubkey);
        assert_eq!(stake.slash_history[0].timestamp_ms, 4);
        assert!(verify_resource_supply_conservation(&state, "compute").unwrap());

        let mut tampered_evidence = evidence;
        tampered_evidence.support_b.proposal_id = "forged-proposal".to_string();
        let tampered_hash = blake3_hex(&canonical_json_bytes(&tampered_evidence).unwrap());
        let tampered_ref = format!("equivocation://{tampered_hash}");
        let before_tampered_slash = state.clone();
        let invalid = VectorEconomyAction::SlashStake {
            stake_id: "stake_evidence".to_string(),
            amount: 1,
            reason: "forged incident".to_string(),
            evidence_ref: tampered_ref,
            evidence_hash: tampered_hash,
            evidence: Some(Box::new(tampered_evidence)),
        };
        assert!(apply_vector_economy_action(&mut state, &invalid, &validator_pubkey, 5,).is_err());
        assert_eq!(state, before_tampered_slash);

        let malformed = VectorEconomyAction::SlashStake {
            stake_id: "stake_evidence".to_string(),
            amount: 1,
            reason: "unproven incident".to_string(),
            evidence_ref: "equivocation://invalid".to_string(),
            evidence_hash: "not-a-digest".to_string(),
            evidence: None,
        };
        assert!(malformed.validate().is_err());
        assert!(apply_vector_economy_action(&mut state, &malformed, "actor", 6).is_err());
        assert_eq!(state, before_tampered_slash);
    }

    #[test]
    fn stake_early_exit_penalties_are_bounded_by_risk_class() {
        assert_eq!(StakeRiskClass::Safe.early_exit_penalty_bps(), 100);
        assert_eq!(StakeRiskClass::Projection.early_exit_penalty_bps(), 500);
        assert_eq!(StakeRiskClass::Validator.early_exit_penalty_bps(), 1_000);
    }

    fn test_wallet(wallet_id: &str, owner: &str) -> WalletEntity {
        WalletEntity {
            wallet_id: wallet_id.to_string(),
            name: wallet_id.to_string(),
            region_id: String::new(),
            space_id: String::new(),
            ghost: false,
            owner_pubkey: owner.to_string(),
            authorized_keys: BTreeMap::new(),
            approval_threshold: 1,
            receive_policy: WalletReceivePolicy::Open,
            created_at_ms: 0,
            version: 1,
        }
    }

    fn test_state() -> NetworkLedgerState {
        let genesis = GenesisConfig::for_profile(
            NetworkProfile::Sandbox,
            "vector-economy-unit-test",
            "Vector Economy Unit Test",
            Vec::new(),
        );
        let mut state = NetworkLedgerState::try_new(&genesis).unwrap();
        state
            .wallets
            .insert("wallet_a".to_string(), test_wallet("wallet_a", "actor"));
        state
            .wallets
            .insert("wallet_b".to_string(), test_wallet("wallet_b", "actor_b"));
        state
    }

    #[test]
    fn resource_issuance_respects_frozen_destination_wallets() {
        let mut state = test_state();
        let register = VectorEconomyAction::RegisterDimension {
            dimension_id: "compute".to_string(),
            kind: ResourceDimensionKind::Compute,
            issuer_wallet_id: "wallet_a".to_string(),
            max_supply: 1_000,
            unit_value_base: 1,
            transferable: true,
        };
        apply_vector_economy_action(&mut state, &register, "actor", 1).unwrap();
        state.wallets.get_mut("wallet_b").unwrap().receive_policy = WalletReceivePolicy::Frozen;

        let issue = VectorEconomyAction::IssueResource {
            dimension_id: "compute".to_string(),
            to_wallet_id: "wallet_b".to_string(),
            amount: 100,
        };
        let result = apply_vector_economy_action(&mut state, &issue, "actor", 2);

        assert!(matches!(result, Err(EvechainError::Authorization(_))));
        assert_eq!(state.resource_balances.get("wallet_b"), None);
        assert_eq!(state.resource_dimensions["compute"].total_supply, 0);
        verify_resource_supply_conservation(&state, "compute").unwrap();
    }

    #[test]
    fn resource_debits_fail_closed_when_wallet_multisig_is_required() {
        let mut state = test_state();
        let register = VectorEconomyAction::RegisterDimension {
            dimension_id: "compute".to_string(),
            kind: ResourceDimensionKind::Compute,
            issuer_wallet_id: "wallet_a".to_string(),
            max_supply: 1_000,
            unit_value_base: 1,
            transferable: true,
        };
        apply_vector_economy_action(&mut state, &register, "actor", 1).unwrap();
        let issue = VectorEconomyAction::IssueResource {
            dimension_id: "compute".to_string(),
            to_wallet_id: "wallet_a".to_string(),
            amount: 100,
        };
        apply_vector_economy_action(&mut state, &issue, "actor", 2).unwrap();
        state
            .wallets
            .get_mut("wallet_a")
            .unwrap()
            .approval_threshold = 2;

        let transfer = VectorEconomyAction::TransferResource {
            dimension_id: "compute".to_string(),
            from_wallet_id: "wallet_a".to_string(),
            to_wallet_id: "wallet_b".to_string(),
            amount: 10,
        };
        let result = apply_vector_economy_action(&mut state, &transfer, "actor", 3);
        assert!(matches!(result, Err(EvechainError::Authorization(_))));
        assert_eq!(
            state.resource_balances["wallet_a"].vector.get("compute"),
            100
        );
        assert_eq!(state.resource_balances.get("wallet_b"), None);
        verify_resource_supply_conservation(&state, "compute").unwrap();
    }

    #[test]
    fn resource_dimension_issuance_and_stake_exit_preserve_supply() {
        let mut state = test_state();
        let register = VectorEconomyAction::RegisterDimension {
            dimension_id: "compute".to_string(),
            kind: ResourceDimensionKind::Compute,
            issuer_wallet_id: "wallet_a".to_string(),
            max_supply: 10_000,
            unit_value_base: 1,
            transferable: true,
        };
        apply_vector_economy_action(&mut state, &register, "actor", 1).unwrap();
        let issue = VectorEconomyAction::IssueResource {
            dimension_id: "compute".to_string(),
            to_wallet_id: "wallet_a".to_string(),
            amount: 1_000,
        };
        apply_vector_economy_action(&mut state, &issue, "actor", 2).unwrap();
        assert_eq!(
            state.resource_balances["wallet_a"].vector.get("compute"),
            1_000
        );

        let create_stake = VectorEconomyAction::CreateStake {
            stake_id: "stake_1".to_string(),
            wallet_id: "wallet_a".to_string(),
            asset: EconomicAsset::Resource("compute".to_string()),
            amount: 500,
            risk_class: StakeRiskClass::Safe,
            lock_duration_ms: 100_000,
        };
        let before_create_stake = state.clone();
        let event = apply_vector_economy_action(&mut state, &create_stake, "actor", 100).unwrap();
        assert_eq!(
            state.resource_balances["wallet_a"].vector.get("compute"),
            500
        );
        assert_eq!(
            state.resource_balances["stake_escrow::stake_1"]
                .vector
                .get("compute"),
            500
        );
        verify_resource_supply_conservation(&state, "compute").unwrap();

        let before_replay = before_create_stake;
        let mut rejected_replay_state = before_replay.clone();
        let before_rejected_replay = rejected_replay_state.clone();
        let mut forged_after_hash = event.clone();
        forged_after_hash.after_hash = "0".repeat(64);
        assert!(
            replay_vector_economy_event(&mut rejected_replay_state, &forged_after_hash).is_err()
        );
        assert_eq!(rejected_replay_state, before_rejected_replay);

        let mut replay_state = before_replay;
        replay_vector_economy_event(&mut replay_state, &event).unwrap();
        assert_eq!(
            replay_state.stakes.get("stake_1"),
            state.stakes.get("stake_1")
        );
        assert_eq!(
            replay_state.resource_balances.get("stake_escrow::stake_1"),
            state.resource_balances.get("stake_escrow::stake_1")
        );

        let request = VectorEconomyAction::RequestUnstake {
            stake_id: "stake_1".to_string(),
        };
        apply_vector_economy_action(&mut state, &request, "actor", 200).unwrap();
        let complete = VectorEconomyAction::CompleteUnstake {
            stake_id: "stake_1".to_string(),
        };
        apply_vector_economy_action(&mut state, &complete, "actor", 200 + UNSTAKE_COOLDOWN_MS)
            .unwrap();

        let stake = state.stakes.get("stake_1").unwrap();
        assert_eq!(stake.status, StakeStatus::Slashed);
        assert_eq!(stake.slashed_total, 5);
        assert_eq!(stake.withdrawn_amount, 495);
        assert_eq!(
            state.resource_balances["wallet_a"].vector.get("compute"),
            995
        );
        assert_eq!(
            state.resource_balances["reserve::early-unstake::compute"]
                .vector
                .get("compute"),
            5
        );
        verify_resource_supply_conservation(&state, "compute").unwrap();
    }

    #[test]
    fn insurance_collects_premiums_and_pays_providers_after_valid_projection_loss() {
        let mut state = test_state();
        state.signers.push(ConsensusSigner {
            signer_id: "validator".to_string(),
            node_id: "node_validator".to_string(),
            signer_pubkey_hex: "actor".to_string(),
            weight: 100,
            active: true,
            joined_epoch: 1,
        });
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::RegisterDimension {
                dimension_id: "energy".to_string(),
                kind: ResourceDimensionKind::Energy,
                issuer_wallet_id: "wallet_a".to_string(),
                max_supply: 10_000,
                unit_value_base: 1,
                transferable: true,
            },
            "actor",
            1,
        )
        .unwrap();
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::IssueResource {
                dimension_id: "energy".to_string(),
                to_wallet_id: "wallet_a".to_string(),
                amount: 1_000,
            },
            "actor",
            2,
        )
        .unwrap();
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::IssueResource {
                dimension_id: "energy".to_string(),
                to_wallet_id: "wallet_b".to_string(),
                amount: 1_000,
            },
            "actor",
            3,
        )
        .unwrap();
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::CreateInsurancePool {
                pool_id: "pool_1".to_string(),
                owner_wallet_id: "wallet_a".to_string(),
                asset: EconomicAsset::Resource("energy".to_string()),
                coverage_bps: 10_000,
                premium_bps: 1_000,
            },
            "actor",
            4,
        )
        .unwrap();
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::ContributeInsurance {
                pool_id: "pool_1".to_string(),
                provider_wallet_id: "wallet_b".to_string(),
                amount: 500,
            },
            "actor_b",
            5,
        )
        .unwrap();
        state
            .wallets
            .insert("wallet_c".to_string(), test_wallet("wallet_c", "actor"));
        let payout_key = KeypairMaterial::generate("projection-payout");
        for wallet_id in ["wallet_b", "wallet_c"] {
            state
                .wallets
                .get_mut(wallet_id)
                .unwrap()
                .authorized_keys
                .insert(
                    payout_key.public_key_hex.clone(),
                    WalletKeyBinding {
                        public_key_hex: payout_key.public_key_hex.clone(),
                        role: "projection-payout".to_string(),
                        permissions: vec![WalletPermission::Send],
                        allowed_token_ids: Vec::new(),
                        max_amount_per_op: Some(100),
                        expires_at_ms: Some(10_000),
                        revoked: false,
                        revoked_at_ms: None,
                        pop_nonce: Some(format!("projection-payout-{wallet_id}")),
                        added_by: "actor".to_string(),
                        added_at_ms: 10,
                    },
                );
        }
        let make_mandate =
            |state: &NetworkLedgerState, projection_id: &str, payout_wallet_id: &str| {
                let mut mandate = ProjectionPayoutMandate {
                    projection_id: projection_id.to_string(),
                    source_wallet_id: "wallet_a".to_string(),
                    destination_wallet_id: "wallet_a".to_string(),
                    payout_wallet_id: payout_wallet_id.to_string(),
                    asset: EconomicAsset::Resource("energy".to_string()),
                    principal: 100,
                    max_gain: 100,
                    max_loss_bps: 1_000,
                    not_before_ms: 100,
                    expires_at_ms: 1_000,
                    nonce: format!("nonce-{projection_id}"),
                    approvals: Vec::new(),
                };
                let signing_bytes = mandate
                    .signing_bytes(&state.network_id, &state.protocol_version)
                    .unwrap();
                mandate.approvals.push((
                    payout_key.public_key_hex.clone(),
                    payout_key.sign(&signing_bytes).unwrap(),
                ));
                mandate
            };
        let make_settlement_approvals =
            |state: &NetworkLedgerState,
             projection_id: &str,
             gain: u128,
             loss: u128,
             outcome_tag: &str,
             evidence_ref: &str,
             evidence_hash: &str| {
                let projection = state.projections.get(projection_id).unwrap();
                let bytes = projection
                    .payout_mandate
                    .settlement_signing_bytes(
                        &state.network_id,
                        &state.protocol_version,
                        &ProjectionSettlementOutcome {
                            gain,
                            loss,
                            outcome_tag,
                            evidence_ref,
                            evidence_hash,
                        },
                    )
                    .unwrap();
                vec![(
                    payout_key.public_key_hex.clone(),
                    payout_key.sign(&bytes).unwrap(),
                )]
            };
        let mut invalid_mandate = make_mandate(&state, "projection_unauthorized", "wallet_b");
        invalid_mandate.approvals[0].1 = "00".repeat(64);
        let unauthorized_projection = VectorEconomyAction::CreateProjection {
            projection_id: "projection_unauthorized".to_string(),
            wallet_id: "wallet_a".to_string(),
            asset: EconomicAsset::Resource("energy".to_string()),
            amount: 100,
            payout_wallet_id: "wallet_b".to_string(),
            settlement_after_ms: 100,
            max_loss_bps: 1_000,
            payout_mandate: Box::new(invalid_mandate),
        };
        let unauthorized_result =
            apply_vector_economy_action(&mut state, &unauthorized_projection, "actor", 10);
        assert!(matches!(
            unauthorized_result,
            Err(EvechainError::Signature(_))
        ));

        let mut widened_mandate = make_mandate(&state, "projection_widened_mandate", "wallet_b");
        widened_mandate.max_loss_bps = 2_000;
        let before_widened_mandate = state.clone();
        let widened_result = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::CreateProjection {
                projection_id: "projection_widened_mandate".to_string(),
                wallet_id: "wallet_a".to_string(),
                asset: EconomicAsset::Resource("energy".to_string()),
                amount: 100,
                payout_wallet_id: "wallet_b".to_string(),
                settlement_after_ms: 100,
                max_loss_bps: 2_000,
                payout_mandate: Box::new(widened_mandate),
            },
            "actor",
            10,
        );
        assert!(matches!(widened_result, Err(EvechainError::Signature(_))));
        assert_eq!(state, before_widened_mandate);

        let timing_mismatch_mandate =
            make_mandate(&state, "projection_timing_mismatch", "wallet_b");
        let before_timing_mismatch = state.clone();
        let timing_mismatch_result = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::CreateProjection {
                projection_id: "projection_timing_mismatch".to_string(),
                wallet_id: "wallet_a".to_string(),
                asset: EconomicAsset::Resource("energy".to_string()),
                amount: 100,
                payout_wallet_id: "wallet_b".to_string(),
                settlement_after_ms: 150,
                max_loss_bps: 1_000,
                payout_mandate: Box::new(timing_mismatch_mandate),
            },
            "actor",
            10,
        );
        assert!(matches!(
            timing_mismatch_result,
            Err(EvechainError::Validation(_))
        ));
        assert_eq!(state, before_timing_mismatch);

        let mut source_wallet_transplant =
            make_mandate(&state, "projection_source_transplant", "wallet_c");
        source_wallet_transplant.source_wallet_id = "wallet_b".to_string();
        source_wallet_transplant.destination_wallet_id = "wallet_b".to_string();
        let before_source_wallet_transplant = state.clone();
        let source_wallet_transplant_result = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::CreateProjection {
                projection_id: "projection_source_transplant".to_string(),
                wallet_id: "wallet_b".to_string(),
                asset: EconomicAsset::Resource("energy".to_string()),
                amount: 100,
                payout_wallet_id: "wallet_c".to_string(),
                settlement_after_ms: 100,
                max_loss_bps: 1_000,
                payout_mandate: Box::new(source_wallet_transplant),
            },
            "actor_b",
            10,
        );
        assert!(matches!(
            source_wallet_transplant_result,
            Err(EvechainError::Signature(_))
        ));
        assert_eq!(state, before_source_wallet_transplant);

        let valid_mandate = make_mandate(&state, "projection_1", "wallet_c");
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::CreateProjection {
                projection_id: "projection_1".to_string(),
                wallet_id: "wallet_a".to_string(),
                asset: EconomicAsset::Resource("energy".to_string()),
                amount: 100,
                payout_wallet_id: "wallet_c".to_string(),
                settlement_after_ms: 100,
                max_loss_bps: 1_000,
                payout_mandate: Box::new(valid_mandate),
            },
            "actor",
            10,
        )
        .unwrap();
        // A valid signature for one projection cannot be replayed for a
        // second projection, even when every other term is valid.
        let first_mandate = state.projections["projection_1"].payout_mandate.clone();
        let mut replayed_mandate = ProjectionPayoutMandate {
            projection_id: "projection_replayed".to_string(),
            approvals: Vec::new(),
            ..first_mandate
        };
        let replayed_bytes = replayed_mandate
            .signing_bytes(&state.network_id, &state.protocol_version)
            .unwrap();
        replayed_mandate.approvals.push((
            payout_key.public_key_hex.clone(),
            payout_key.sign(&replayed_bytes).unwrap(),
        ));
        let before_replayed_mandate = state.clone();
        let replayed_result = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::CreateProjection {
                projection_id: "projection_replayed".to_string(),
                wallet_id: "wallet_a".to_string(),
                asset: EconomicAsset::Resource("energy".to_string()),
                amount: 100,
                payout_wallet_id: "wallet_c".to_string(),
                settlement_after_ms: 100,
                max_loss_bps: 1_000,
                payout_mandate: Box::new(replayed_mandate),
            },
            "actor",
            10,
        );
        assert!(matches!(
            replayed_result,
            Err(EvechainError::ReplayRejected(_))
        ));
        assert_eq!(state, before_replayed_mandate);

        // A zero-premium policy is still an economic commitment by the
        // insured wallet. A third party cannot reserve the coverage slot.
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::CreateInsurancePool {
                pool_id: "pool_zero".to_string(),
                owner_wallet_id: "wallet_a".to_string(),
                asset: EconomicAsset::Resource("energy".to_string()),
                coverage_bps: 10_000,
                premium_bps: 0,
            },
            "actor",
            11,
        )
        .unwrap();
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::ContributeInsurance {
                pool_id: "pool_zero".to_string(),
                provider_wallet_id: "wallet_b".to_string(),
                amount: 50,
            },
            "actor_b",
            12,
        )
        .unwrap();
        let before_zero_premium_attempt = state.clone();
        let unauthorized_zero_premium = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::PurchaseInsuranceCoverage {
                pool_id: "pool_zero".to_string(),
                coverage_id: "coverage_zero".to_string(),
                insured_wallet_id: "wallet_a".to_string(),
                reference_kind: InsuranceReferenceKind::ProjectionLoss,
                reference_id: "projection_1".to_string(),
                coverage_amount: 10,
            },
            "actor_b",
            13,
        );
        assert!(matches!(
            unauthorized_zero_premium,
            Err(EvechainError::Authorization(_))
        ));
        assert_eq!(state, before_zero_premium_attempt);

        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::PurchaseInsuranceCoverage {
                pool_id: "pool_zero".to_string(),
                coverage_id: "coverage_zero".to_string(),
                insured_wallet_id: "wallet_a".to_string(),
                reference_kind: InsuranceReferenceKind::ProjectionLoss,
                reference_id: "projection_1".to_string(),
                coverage_amount: 10,
            },
            "actor",
            13,
        )
        .unwrap();
        assert_eq!(state.insurance_coverages["coverage_zero"].premium_paid, 0);
        assert_eq!(state.insurance_pools["pool_zero"].total_premiums, 0);

        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::PurchaseInsuranceCoverage {
                pool_id: "pool_1".to_string(),
                coverage_id: "coverage_1".to_string(),
                insured_wallet_id: "wallet_a".to_string(),
                reference_kind: InsuranceReferenceKind::ProjectionLoss,
                reference_id: "projection_1".to_string(),
                coverage_amount: 100,
            },
            "actor",
            11,
        )
        .unwrap();
        let pool = state.insurance_pools.get("pool_1").unwrap();
        assert_eq!(pool.total_premiums, 10);
        assert_eq!(pool.provider_rewards_accrued.get("wallet_b"), Some(&5));
        assert_eq!(state.insurance_coverages["coverage_1"].premium_paid, 10);

        let excessive_gain_approvals = make_settlement_approvals(
            &state,
            "projection_1",
            101,
            0,
            "over-limit-gain",
            "report://projection-1/outcome",
            &"a".repeat(64),
        );
        let excessive_gain = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::SettleProjection {
                projection_id: "projection_1".to_string(),
                gain: 101,
                loss: 0,
                outcome_tag: "over-limit-gain".to_string(),
                evidence_ref: "report://projection-1/outcome".to_string(),
                evidence_hash: "a".repeat(64),
                payout_approvals: excessive_gain_approvals,
            },
            "actor",
            100,
        );
        assert!(matches!(excessive_gain, Err(EvechainError::Validation(_))));

        let unauthorized_payout_key = KeypairMaterial::generate("unauthorized-settlement-approver");
        let unauthorized_outcome_hash = "e".repeat(64);
        let unauthorized_outcome_bytes = state.projections["projection_1"]
            .payout_mandate
            .settlement_signing_bytes(
                &state.network_id,
                &state.protocol_version,
                &ProjectionSettlementOutcome {
                    gain: 10,
                    loss: 0,
                    outcome_tag: "unauthorized-approver",
                    evidence_ref: "report://projection-1/unauthorized",
                    evidence_hash: &unauthorized_outcome_hash,
                },
            )
            .unwrap();
        let unauthorized_approval = unauthorized_payout_key
            .sign(&unauthorized_outcome_bytes)
            .unwrap();
        let before_unauthorized_approver = state.clone();
        let unauthorized_approver_result = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::SettleProjection {
                projection_id: "projection_1".to_string(),
                gain: 10,
                loss: 0,
                outcome_tag: "unauthorized-approver".to_string(),
                evidence_ref: "report://projection-1/unauthorized".to_string(),
                evidence_hash: unauthorized_outcome_hash,
                payout_approvals: vec![(
                    unauthorized_payout_key.public_key_hex.clone(),
                    unauthorized_approval,
                )],
            },
            "actor",
            100,
        );
        assert!(matches!(
            unauthorized_approver_result,
            Err(EvechainError::Authorization(_))
        ));
        assert_eq!(state, before_unauthorized_approver);

        state
            .wallets
            .get_mut("wallet_c")
            .unwrap()
            .approval_threshold = 2;
        let threshold_approvals = make_settlement_approvals(
            &state,
            "projection_1",
            10,
            0,
            "threshold-not-met",
            "report://projection-1/threshold",
            &"f".repeat(64),
        );
        let before_threshold_failure = state.clone();
        let threshold_result = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::SettleProjection {
                projection_id: "projection_1".to_string(),
                gain: 10,
                loss: 0,
                outcome_tag: "threshold-not-met".to_string(),
                evidence_ref: "report://projection-1/threshold".to_string(),
                evidence_hash: "f".repeat(64),
                payout_approvals: threshold_approvals,
            },
            "actor",
            100,
        );
        assert!(matches!(
            threshold_result,
            Err(EvechainError::Authorization(_))
        ));
        assert_eq!(state, before_threshold_failure);
        state
            .wallets
            .get_mut("wallet_c")
            .unwrap()
            .approval_threshold = 1;

        let payout_binding = state
            .wallets
            .get_mut("wallet_c")
            .unwrap()
            .authorized_keys
            .get_mut(&payout_key.public_key_hex)
            .unwrap();
        payout_binding.revoked = true;
        let revoked_key_approvals = make_settlement_approvals(
            &state,
            "projection_1",
            10,
            0,
            "revoked-key",
            "report://projection-1/revoked",
            &"1".repeat(64),
        );
        let before_revoked_key_failure = state.clone();
        let revoked_key_result = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::SettleProjection {
                projection_id: "projection_1".to_string(),
                gain: 10,
                loss: 0,
                outcome_tag: "revoked-key".to_string(),
                evidence_ref: "report://projection-1/revoked".to_string(),
                evidence_hash: "1".repeat(64),
                payout_approvals: revoked_key_approvals,
            },
            "actor",
            100,
        );
        assert!(matches!(
            revoked_key_result,
            Err(EvechainError::Authorization(_))
        ));
        assert_eq!(state, before_revoked_key_failure);
        state
            .wallets
            .get_mut("wallet_c")
            .unwrap()
            .authorized_keys
            .get_mut(&payout_key.public_key_hex)
            .unwrap()
            .revoked = false;

        let excessive_loss_approvals = make_settlement_approvals(
            &state,
            "projection_1",
            0,
            11,
            "over-limit-loss",
            "report://projection-1/over-limit-loss",
            &"2".repeat(64),
        );
        let before_excessive_loss = state.clone();
        let excessive_loss = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::SettleProjection {
                projection_id: "projection_1".to_string(),
                gain: 0,
                loss: 11,
                outcome_tag: "over-limit-loss".to_string(),
                evidence_ref: "report://projection-1/over-limit-loss".to_string(),
                evidence_hash: "2".repeat(64),
                payout_approvals: excessive_loss_approvals,
            },
            "actor",
            100,
        );
        assert!(matches!(excessive_loss, Err(EvechainError::Validation(_))));
        assert_eq!(state, before_excessive_loss);

        let unauthorized_payout_key = KeypairMaterial::generate("unauthorized-settlement-approver");
        let unauthorized_hash = "e".repeat(64);
        let unauthorized_bytes = state.projections["projection_1"]
            .payout_mandate
            .settlement_signing_bytes(
                &state.network_id,
                &state.protocol_version,
                &ProjectionSettlementOutcome {
                    gain: 10,
                    loss: 0,
                    outcome_tag: "unauthorized-approver",
                    evidence_ref: "report://projection-1/unauthorized",
                    evidence_hash: &unauthorized_hash,
                },
            )
            .unwrap();
        let unauthorized_approval = unauthorized_payout_key.sign(&unauthorized_bytes).unwrap();
        let before_unauthorized_approver = state.clone();
        let unauthorized_approver_result = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::SettleProjection {
                projection_id: "projection_1".to_string(),
                gain: 10,
                loss: 0,
                outcome_tag: "unauthorized-approver".to_string(),
                evidence_ref: "report://projection-1/unauthorized".to_string(),
                evidence_hash: unauthorized_hash,
                payout_approvals: vec![(
                    unauthorized_payout_key.public_key_hex.clone(),
                    unauthorized_approval,
                )],
            },
            "actor",
            100,
        );
        assert!(unauthorized_approver_result.is_err());
        assert_eq!(state, before_unauthorized_approver);

        state
            .wallets
            .get_mut("wallet_c")
            .unwrap()
            .approval_threshold = 2;
        let threshold_approvals = make_settlement_approvals(
            &state,
            "projection_1",
            10,
            0,
            "threshold-not-met",
            "report://projection-1/threshold",
            &"f".repeat(64),
        );
        let before_threshold_failure = state.clone();
        let threshold_result = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::SettleProjection {
                projection_id: "projection_1".to_string(),
                gain: 10,
                loss: 0,
                outcome_tag: "threshold-not-met".to_string(),
                evidence_ref: "report://projection-1/threshold".to_string(),
                evidence_hash: "f".repeat(64),
                payout_approvals: threshold_approvals,
            },
            "actor",
            100,
        );
        assert!(threshold_result.is_err());
        assert_eq!(state, before_threshold_failure);
        state
            .wallets
            .get_mut("wallet_c")
            .unwrap()
            .approval_threshold = 1;

        let payout_binding = state
            .wallets
            .get_mut("wallet_c")
            .unwrap()
            .authorized_keys
            .get_mut(&payout_key.public_key_hex)
            .unwrap();
        payout_binding.revoked = true;
        let revoked_approvals = make_settlement_approvals(
            &state,
            "projection_1",
            10,
            0,
            "revoked-key",
            "report://projection-1/revoked",
            &"1".repeat(64),
        );
        let before_revoked_key_failure = state.clone();
        let revoked_key_result = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::SettleProjection {
                projection_id: "projection_1".to_string(),
                gain: 10,
                loss: 0,
                outcome_tag: "revoked-key".to_string(),
                evidence_ref: "report://projection-1/revoked".to_string(),
                evidence_hash: "1".repeat(64),
                payout_approvals: revoked_approvals,
            },
            "actor",
            100,
        );
        assert!(revoked_key_result.is_err());
        assert_eq!(state, before_revoked_key_failure);
        state
            .wallets
            .get_mut("wallet_c")
            .unwrap()
            .authorized_keys
            .get_mut(&payout_key.public_key_hex)
            .unwrap()
            .revoked = false;

        let excessive_loss_approvals = make_settlement_approvals(
            &state,
            "projection_1",
            0,
            11,
            "over-limit-loss",
            "report://projection-1/over-limit-loss",
            &"2".repeat(64),
        );
        let before_excessive_loss = state.clone();
        let excessive_loss = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::SettleProjection {
                projection_id: "projection_1".to_string(),
                gain: 0,
                loss: 11,
                outcome_tag: "over-limit-loss".to_string(),
                evidence_ref: "report://projection-1/over-limit-loss".to_string(),
                evidence_hash: "2".repeat(64),
                payout_approvals: excessive_loss_approvals,
            },
            "actor",
            100,
        );
        assert!(matches!(excessive_loss, Err(EvechainError::Validation(_))));
        assert_eq!(state, before_excessive_loss);

        let before_tampered_settlement = state.clone();
        let wrong_outcome_bytes = state.projections["projection_1"]
            .payout_mandate
            .settlement_signing_bytes(
                &state.network_id,
                &state.protocol_version,
                &ProjectionSettlementOutcome {
                    gain: 0,
                    loss: 9,
                    outcome_tag: "verified-loss",
                    evidence_ref: "report://projection-1/outcome",
                    evidence_hash: &"b".repeat(64),
                },
            )
            .unwrap();
        let wrong_outcome_approval = payout_key.sign(&wrong_outcome_bytes).unwrap();
        let tampered_settlement = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::SettleProjection {
                projection_id: "projection_1".to_string(),
                gain: 0,
                loss: 10,
                outcome_tag: "verified-loss".to_string(),
                evidence_ref: "report://projection-1/outcome".to_string(),
                evidence_hash: "b".repeat(64),
                payout_approvals: vec![(payout_key.public_key_hex.clone(), wrong_outcome_approval)],
            },
            "actor",
            100,
        );
        assert!(matches!(
            tampered_settlement,
            Err(EvechainError::Signature(_))
        ));
        assert_eq!(state, before_tampered_settlement);

        let verified_loss_approvals = make_settlement_approvals(
            &state,
            "projection_1",
            0,
            10,
            "verified-loss",
            "report://projection-1/outcome",
            &"b".repeat(64),
        );
        let before_valid_settlement = state.clone();
        let settlement_event = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::SettleProjection {
                projection_id: "projection_1".to_string(),
                gain: 0,
                loss: 10,
                outcome_tag: "verified-loss".to_string(),
                evidence_ref: "report://projection-1/outcome".to_string(),
                evidence_hash: "b".repeat(64),
                payout_approvals: verified_loss_approvals,
            },
            "actor",
            100,
        )
        .unwrap();
        let mut replayed_settlement = before_valid_settlement;
        replay_vector_economy_event(&mut replayed_settlement, &settlement_event).unwrap();
        assert_eq!(replayed_settlement, state);
        let after_first_settlement = state.clone();
        let duplicate_settlement_approvals = make_settlement_approvals(
            &state,
            "projection_1",
            0,
            1,
            "duplicate-settlement",
            "report://projection-1/duplicate",
            &"c".repeat(64),
        );
        let duplicate_settlement = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::SettleProjection {
                projection_id: "projection_1".to_string(),
                gain: 0,
                loss: 1,
                outcome_tag: "duplicate-settlement".to_string(),
                evidence_ref: "report://projection-1/duplicate".to_string(),
                evidence_hash: "c".repeat(64),
                payout_approvals: duplicate_settlement_approvals,
            },
            "actor",
            100,
        );
        assert!(matches!(
            duplicate_settlement,
            Err(EvechainError::Validation(_))
        ));
        assert_eq!(state, after_first_settlement);

        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::ClaimInsurance {
                pool_id: "pool_1".to_string(),
                coverage_id: "coverage_1".to_string(),
                claim_id: "claim_1".to_string(),
                reference_kind: InsuranceReferenceKind::ProjectionLoss,
                reference_id: "projection_1".to_string(),
                amount: 10,
            },
            "actor",
            101,
        )
        .unwrap();
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::ClaimInsuranceProviderRewards {
                pool_id: "pool_1".to_string(),
                provider_wallet_id: "wallet_b".to_string(),
                amount: 5,
            },
            "actor_b",
            102,
        )
        .unwrap();
        let pool = state.insurance_pools.get("pool_1").unwrap();
        assert_eq!(pool.total_claims, 10);
        assert_eq!(pool.total_provider_rewards_paid, 5);
        assert_eq!(
            state.resource_balances["wallet_a"].vector.get("energy"),
            990
        );
        assert_eq!(
            state.resource_balances["wallet_b"].vector.get("energy"),
            455
        );

        // A mandate expires at the exact expiry timestamp, not one tick later.
        let mut expiring_mandate = ProjectionPayoutMandate {
            projection_id: "projection_expiring".to_string(),
            source_wallet_id: "wallet_a".to_string(),
            destination_wallet_id: "wallet_a".to_string(),
            payout_wallet_id: "wallet_c".to_string(),
            asset: EconomicAsset::Resource("energy".to_string()),
            principal: 100,
            max_gain: 100,
            max_loss_bps: 1_000,
            not_before_ms: 200,
            expires_at_ms: 201,
            nonce: "projection-expiry-boundary".to_string(),
            approvals: Vec::new(),
        };
        let expiring_bytes = expiring_mandate
            .signing_bytes(&state.network_id, &state.protocol_version)
            .unwrap();
        expiring_mandate.approvals.push((
            payout_key.public_key_hex.clone(),
            payout_key.sign(&expiring_bytes).unwrap(),
        ));
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::CreateProjection {
                projection_id: "projection_expiring".to_string(),
                wallet_id: "wallet_a".to_string(),
                asset: EconomicAsset::Resource("energy".to_string()),
                amount: 100,
                payout_wallet_id: "wallet_c".to_string(),
                settlement_after_ms: 200,
                max_loss_bps: 1_000,
                payout_mandate: Box::new(expiring_mandate),
            },
            "actor",
            103,
        )
        .unwrap();
        let before_expired_settlement = state.clone();
        let expired_settlement_approvals = make_settlement_approvals(
            &state,
            "projection_expiring",
            1,
            0,
            "expired-mandate",
            "report://projection-expiring/outcome",
            &"d".repeat(64),
        );
        let expired_settlement = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::SettleProjection {
                projection_id: "projection_expiring".to_string(),
                gain: 1,
                loss: 0,
                outcome_tag: "expired-mandate".to_string(),
                evidence_ref: "report://projection-expiring/outcome".to_string(),
                evidence_hash: "d".repeat(64),
                payout_approvals: expired_settlement_approvals,
            },
            "actor",
            201,
        );
        assert!(matches!(
            expired_settlement,
            Err(EvechainError::Validation(_))
        ));
        assert_eq!(state, before_expired_settlement);
        assert_eq!(
            state.resource_balances[&insurance_escrow_wallet_id("pool_1")]
                .vector
                .get("energy"),
            495
        );
        verify_resource_supply_conservation(&state, "energy").unwrap();
    }

    #[test]
    fn stake_rewards_are_funded_and_claimed_without_minting() {
        let mut state = test_state();
        let register = VectorEconomyAction::RegisterDimension {
            dimension_id: "energy".to_string(),
            kind: ResourceDimensionKind::Energy,
            issuer_wallet_id: "wallet_a".to_string(),
            max_supply: 10_000,
            unit_value_base: 1,
            transferable: true,
        };
        apply_vector_economy_action(&mut state, &register, "actor", 1).unwrap();
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::IssueResource {
                dimension_id: "energy".to_string(),
                to_wallet_id: "wallet_a".to_string(),
                amount: 1_000,
            },
            "actor",
            2,
        )
        .unwrap();
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::CreateStake {
                stake_id: "stake_reward".to_string(),
                wallet_id: "wallet_a".to_string(),
                asset: EconomicAsset::Resource("energy".to_string()),
                amount: 500,
                risk_class: StakeRiskClass::Lending,
                lock_duration_ms: 30 * 24 * 60 * 60 * 1_000,
            },
            "actor",
            3,
        )
        .unwrap();
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::FundStakeRewards {
                funding_wallet_id: "wallet_a".to_string(),
                asset: EconomicAsset::Resource("energy".to_string()),
                risk_class: StakeRiskClass::Lending,
                amount: 100,
                source: StakeRewardSource::LendingInterest,
            },
            "actor",
            4,
        )
        .unwrap();
        assert_eq!(state.stakes["stake_reward"].rewards_accrued, 100);
        assert_eq!(
            state.stakes["stake_reward"]
                .rewards_by_source
                .get(&StakeRewardSource::LendingInterest),
            Some(&100)
        );
        apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::ClaimStakeRewards {
                stake_id: "stake_reward".to_string(),
            },
            "actor",
            5,
        )
        .unwrap();
        assert_eq!(state.stakes["stake_reward"].rewards_claimed, 100);
        assert!(state.stakes["stake_reward"].rewards_by_source.is_empty());
        assert_eq!(
            state.resource_balances["wallet_a"].vector.get("energy"),
            500
        );
        verify_resource_supply_conservation(&state, "energy").unwrap();
    }
}

#[cfg(test)]
mod resource_market_tests {
    use super::*;

    fn empty_state() -> NetworkLedgerState {
        let policy = DrainPolicy::new(
            ScopeDrainRate::ConfiguredBps(0),
            ScopeDrainRate::ConfiguredBps(0),
            ScopeDrainRate::ConfiguredBps(0),
            ScopeDrainRate::ConfiguredBps(0),
        )
        .unwrap();
        let genesis = crate::state::GenesisConfig::for_profile(
            NetworkProfile::Sandbox,
            "resource-market-test",
            "Resource Market Test",
            Vec::new(),
        )
        .with_drain_policy(policy);
        NetworkLedgerState::try_new(&genesis).unwrap()
    }

    fn add_wallet(state: &mut NetworkLedgerState, wallet_id: &str, owner: &str) {
        state.wallets.insert(
            wallet_id.to_string(),
            WalletEntity {
                wallet_id: wallet_id.to_string(),
                name: wallet_id.to_string(),
                region_id: "region-market".to_string(),
                space_id: "space-market".to_string(),
                ghost: false,
                owner_pubkey: owner.to_string(),
                authorized_keys: BTreeMap::new(),
                approval_threshold: 1,
                receive_policy: WalletReceivePolicy::Open,
                created_at_ms: 1,
                version: 1,
            },
        );
    }

    fn execute(
        state: &mut NetworkLedgerState,
        action: VectorEconomyAction,
        actor: &str,
        timestamp_ms: u64,
    ) {
        apply_vector_economy_action(state, &action, actor, timestamp_ms).unwrap();
    }

    #[test]
    fn energy_resources_are_transferable() {
        let mut state = empty_state();
        add_wallet(&mut state, "wallet-a", "owner-a");
        add_wallet(&mut state, "wallet-b", "owner-b");

        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "energy".to_string(),
                kind: ResourceDimensionKind::Energy,
                issuer_wallet_id: "wallet-a".to_string(),
                max_supply: 10_000,
                unit_value_base: 1,
                transferable: true,
            },
            "owner-a",
            1,
        );
        execute(
            &mut state,
            VectorEconomyAction::IssueResource {
                dimension_id: "energy".to_string(),
                to_wallet_id: "wallet-a".to_string(),
                amount: 1_000,
            },
            "owner-a",
            2,
        );
        execute(
            &mut state,
            VectorEconomyAction::TransferResource {
                dimension_id: "energy".to_string(),
                from_wallet_id: "wallet-a".to_string(),
                to_wallet_id: "wallet-b".to_string(),
                amount: 250,
            },
            "owner-a",
            3,
        );

        assert_eq!(
            state
                .resource_balances
                .get("wallet-a")
                .unwrap()
                .vector
                .get("energy"),
            749
        );
        assert_eq!(
            state
                .resource_balances
                .get("wallet-b")
                .unwrap()
                .vector
                .get("energy"),
            250
        );
        assert_eq!(
            state
                .resource_dimensions
                .get("energy")
                .unwrap()
                .total_consumed,
            1
        );
        assert!(verify_resource_supply_conservation(&state, "energy").unwrap());
    }

    #[test]
    fn compute_is_consumed_by_authorized_execution_and_recorded_as_supply_burn() {
        let mut state = empty_state();
        add_wallet(&mut state, "agent-treasury", "agent-key");
        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "compute".to_string(),
                kind: ResourceDimensionKind::Compute,
                issuer_wallet_id: "agent-treasury".to_string(),
                max_supply: 1_000,
                unit_value_base: 3,
                transferable: true,
            },
            "agent-key",
            1,
        );
        execute(
            &mut state,
            VectorEconomyAction::IssueResource {
                dimension_id: "compute".to_string(),
                to_wallet_id: "agent-treasury".to_string(),
                amount: 500,
            },
            "agent-key",
            2,
        );

        let before_missing_payer = state.clone();
        assert!(consume_resource_from_explicit_wallet(
            &mut state,
            "compute",
            None,
            25,
            "agent-key",
            "agent_task_execution",
            3,
        )
        .is_err());
        assert_eq!(state, before_missing_payer);

        let before_unknown_payer = state.clone();
        assert!(consume_resource_from_explicit_wallet(
            &mut state,
            "compute",
            Some("unowned-wallet"),
            25,
            "agent-key",
            "agent_task_execution",
            3,
        )
        .is_err());
        assert_eq!(state, before_unknown_payer);

        let payer = consume_resource_from_explicit_wallet(
            &mut state,
            "compute",
            Some("agent-treasury"),
            25,
            "agent-key",
            "agent_task_execution",
            3,
        )
        .unwrap();

        assert_eq!(payer.as_deref(), Some("agent-treasury"));
        assert_eq!(
            state
                .resource_balances
                .get("agent-treasury")
                .unwrap()
                .vector
                .get("compute"),
            475
        );
        let dimension = state.resource_dimensions.get("compute").unwrap();
        assert_eq!(dimension.total_supply, 475);
        assert_eq!(dimension.total_consumed, 25);
        assert!(verify_resource_supply_conservation(&state, "compute").unwrap());
    }

    #[test]
    fn auth_ratio_accrues_from_identity_bound_evidence_and_does_not_transfer_history() {
        let mut state = empty_state();
        add_wallet(&mut state, "wallet-a", "owner-a");
        add_wallet(&mut state, "wallet-b", "owner-b");
        state.tokens.insert(
            "score-token".to_string(),
            TokenEntity {
                token_id: "score-token".to_string(),
                name: "Scoring Token".to_string(),
                symbol: "SCORE".to_string(),
                wallet_id: "wallet-a".to_string(),
                region_id: "region-market".to_string(),
                space_id: "space-market".to_string(),
                ghost: false,
                dimensions: TOKEN_VECTOR_DIMENSIONS,
                schema_version: TOKEN_SCHEMA_VERSION,
                initial_vector: TokenVector::zero(),
                total_supply: 0,
                max_supply: 0,
                unlimited_supply: true,
                drain_bps: 0,
                purpose: "AuthRatio accrual test".to_string(),
                external_monetary_value: "None".to_string(),
                authority_pubkey: "owner-a".to_string(),
                created_at_ms: 1,
                version: 1,
            },
        );

        // One independently owned incoming flow provides auditable evidence.
        let evidence = LedgerEvent::build(
            1,
            Vec::new(),
            &state.network_id,
            "token_transfer",
            "score-token",
            "TOKEN_TRANSFER",
            "owner-b",
            1,
            1_000,
            serde_json::json!({
                "token_id": "score-token",
                "from_wallet_id": "wallet-b",
                "to_wallet_id": "wallet-a",
                "amount": "500",
                "net_received": "500"
            }),
            "",
            "",
        )
        .unwrap();
        state.events.push(evidence);
        let outgoing_evidence = LedgerEvent::build(
            2,
            state.latest_event_hash().into_iter().collect(),
            &state.network_id,
            "token_transfer",
            "score-token",
            "TOKEN_TRANSFER",
            "owner-a",
            2,
            2_000,
            serde_json::json!({
                "token_id": "score-token",
                "from_wallet_id": "wallet-a",
                "to_wallet_id": "wallet-b",
                "amount": "100",
                "net_received": "100"
            }),
            "",
            "",
        )
        .unwrap();
        state.events.push(outgoing_evidence);
        state.logical_clock = 2;

        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "authratio".to_string(),
                kind: ResourceDimensionKind::AuthRatio,
                issuer_wallet_id: "wallet-a".to_string(),
                max_supply: 1_000_000,
                unit_value_base: 1,
                transferable: true,
            },
            "owner-a",
            2_000,
        );

        let manual_issue = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::IssueResource {
                dimension_id: "authratio".to_string(),
                to_wallet_id: "wallet-a".to_string(),
                amount: 100,
            },
            "owner-a",
            1_999,
        );
        assert!(matches!(manual_issue, Err(EvechainError::Authorization(_))));

        // The first call establishes the opt-in checkpoint and issues nothing.
        execute(
            &mut state,
            VectorEconomyAction::AccrueAuthRatio {
                wallet_id: "wallet-a".to_string(),
            },
            "owner-a",
            2_000,
        );
        assert_eq!(
            state
                .resource_balances
                .get("wallet-a")
                .map(|balance| balance.vector.get("authratio"))
                .unwrap_or(0),
            0
        );

        // Two daily windows are needed for this low-evidence profile to cross
        // one integer base unit; sub-unit reward remains in the checkpoint.
        execute(
            &mut state,
            VectorEconomyAction::AccrueAuthRatio {
                wallet_id: "wallet-a".to_string(),
            },
            "owner-a",
            86_402_000,
        );
        execute(
            &mut state,
            VectorEconomyAction::AccrueAuthRatio {
                wallet_id: "wallet-a".to_string(),
            },
            "owner-a",
            172_802_000,
        );
        let profile = crate::loans::compute_auth_ratio_profile(
            &state,
            "wallet-a",
            "score-token",
            172_802_000,
        )
        .unwrap();
        assert!(profile.score_bps > 0);
        assert!(profile.confidence_bps > 0);
        let accrued_authratio = state
            .resource_balances
            .get("wallet-a")
            .unwrap()
            .vector
            .get("authratio");
        assert!(accrued_authratio > 0);
        assert_eq!(
            state
                .resource_dimensions
                .get("authratio")
                .unwrap()
                .total_supply,
            accrued_authratio
        );
        assert_eq!(
            state.auth_ratio_accruals["wallet-a"].total_accrued,
            accrued_authratio
        );
        assert_eq!(state.auth_ratio_accruals.len(), 1);
        let global_profile = crate::loans::compute_wallet_auth_ratio_score_confidence(
            &state,
            "wallet-a",
            172_802_000,
        )
        .unwrap();
        assert!(global_profile.0 > 0 && global_profile.1 > 0);
        // An additional token with no independent evidence cannot create a
        // second accrual stream or multiply the wallet's global trust profile.
        let mut empty_token = state.tokens["score-token"].clone();
        empty_token.token_id = "unused-token".to_string();
        empty_token.name = "Unused Token".to_string();
        empty_token.symbol = "UNUSED".to_string();
        state
            .tokens
            .insert(empty_token.token_id.clone(), empty_token);
        assert_eq!(
            crate::loans::compute_wallet_auth_ratio_score_confidence(
                &state,
                "wallet-a",
                172_802_000,
            )
            .unwrap(),
            global_profile
        );
        assert_eq!(state.auth_ratio_accruals.len(), 1);
        assert!(verify_resource_supply_conservation(&state, "authratio").unwrap());

        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "energy".to_string(),
                kind: ResourceDimensionKind::Energy,
                issuer_wallet_id: "wallet-a".to_string(),
                max_supply: 100,
                unit_value_base: 1,
                transferable: true,
            },
            "owner-a",
            172_802_000,
        );
        execute(
            &mut state,
            VectorEconomyAction::IssueResource {
                dimension_id: "energy".to_string(),
                to_wallet_id: "wallet-a".to_string(),
                amount: 10,
            },
            "owner-a",
            172_802_000,
        );

        // Moving AuthRatio units changes the holder's economic vector, not the
        // sender's evidence profile or accrued-history checkpoint.
        execute(
            &mut state,
            VectorEconomyAction::TransferResource {
                dimension_id: "authratio".to_string(),
                from_wallet_id: "wallet-a".to_string(),
                to_wallet_id: "wallet-b".to_string(),
                amount: accrued_authratio,
            },
            "owner-a",
            172_802_001,
        );
        assert_eq!(
            state
                .resource_balances
                .get("wallet-a")
                .unwrap()
                .vector
                .get("authratio"),
            0
        );
        assert_eq!(
            state
                .resource_balances
                .get("wallet-b")
                .unwrap()
                .vector
                .get("authratio"),
            accrued_authratio
        );
        assert_eq!(state.auth_ratio_accruals["wallet-a"].total_accrued, 1);
        assert!(!state.auth_ratio_accruals.contains_key("wallet-b"));
        assert!(verify_resource_supply_conservation(&state, "authratio").unwrap());
    }

    #[test]
    fn only_four_canonical_resource_dimensions_can_be_registered() {
        assert_eq!(ResourceDimensionKind::ALL.len(), 4);
        assert_eq!(
            ResourceDimensionKind::ALL.map(ResourceDimensionKind::canonical_id),
            ["token", "compute", "energy", "authratio"]
        );
        assert!(ResourceDimensionKind::from_canonical_id("reputation").is_none());
        assert!(ResourceDimensionKind::from_canonical_id("access").is_none());
        assert!(ResourceDimensionKind::from_canonical_id("custom").is_none());

        let mut vector = ResourceVector::default();
        assert!(vector.checked_add("reputation", 1).is_err());
    }

    #[test]
    fn transport_energy_cost_scales_by_scope_and_transfer_size() {
        assert_eq!(
            transport_energy_cost(1, TransferScope::DifferentWalletsSameRegion).unwrap(),
            1
        );
        assert_eq!(
            transport_energy_cost(10_001, TransferScope::DifferentRegionsSameSpace).unwrap(),
            4
        );
        assert_eq!(
            transport_energy_cost(10_001, TransferScope::DifferentSpaces).unwrap(),
            8
        );
        assert_eq!(
            transport_energy_cost(1_000, TransferScope::SameWallet).unwrap(),
            0
        );
    }

    #[test]
    fn escrowed_double_auction_clears_energy_and_refunds_spread() {
        let mut state = empty_state();
        add_wallet(&mut state, "seller", "seller-owner");
        add_wallet(&mut state, "buyer", "buyer-owner");

        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "energy".to_string(),
                kind: ResourceDimensionKind::Energy,
                issuer_wallet_id: "seller".to_string(),
                max_supply: 10_000,
                unit_value_base: 4,
                transferable: true,
            },
            "seller-owner",
            10,
        );
        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "token".to_string(),
                kind: ResourceDimensionKind::Token,
                issuer_wallet_id: "buyer".to_string(),
                max_supply: 10_000,
                unit_value_base: 1,
                transferable: true,
            },
            "buyer-owner",
            11,
        );
        execute(
            &mut state,
            VectorEconomyAction::IssueResource {
                dimension_id: "energy".to_string(),
                to_wallet_id: "seller".to_string(),
                amount: 100,
            },
            "seller-owner",
            12,
        );
        execute(
            &mut state,
            VectorEconomyAction::IssueResource {
                dimension_id: "token".to_string(),
                to_wallet_id: "buyer".to_string(),
                amount: 1_000,
            },
            "buyer-owner",
            13,
        );

        execute(
            &mut state,
            VectorEconomyAction::PlaceResourceOrder {
                order_id: "sell-energy-1".to_string(),
                dimension_id: "energy".to_string(),
                quote_dimension_id: "token".to_string(),
                wallet_id: "seller".to_string(),
                side: ResourceMarketSide::Sell,
                amount: 10,
                limit_price_base: 4,
                expires_at_ms: 1_000,
            },
            "seller-owner",
            20,
        );
        execute(
            &mut state,
            VectorEconomyAction::PlaceResourceOrder {
                order_id: "buy-energy-1".to_string(),
                dimension_id: "energy".to_string(),
                quote_dimension_id: "token".to_string(),
                wallet_id: "buyer".to_string(),
                side: ResourceMarketSide::Buy,
                amount: 10,
                limit_price_base: 6,
                expires_at_ms: 1_000,
            },
            "buyer-owner",
            21,
        );

        // Both orders are fully escrowed before the permissionless clear.
        assert_eq!(
            state
                .resource_balances
                .get(&market_escrow_wallet_id("sell-energy-1"))
                .unwrap()
                .vector
                .get("energy"),
            10
        );
        assert_eq!(
            state
                .resource_balances
                .get(&market_escrow_wallet_id("buy-energy-1"))
                .unwrap()
                .vector
                .get("token"),
            60
        );

        execute(
            &mut state,
            VectorEconomyAction::ClearResourceMarket {
                dimension_id: "energy".to_string(),
                quote_dimension_id: "token".to_string(),
            },
            "seller-owner",
            22,
        );

        assert_eq!(
            state
                .resource_balances
                .get("buyer")
                .unwrap()
                .vector
                .get("energy"),
            10
        );
        assert_eq!(
            state
                .resource_balances
                .get("seller")
                .unwrap()
                .vector
                .get("token"),
            50
        );
        // Buyer pays the midpoint (5) and receives the unused bid reserve (10).
        assert_eq!(
            state
                .resource_balances
                .get("buyer")
                .unwrap()
                .vector
                .get("token"),
            950
        );
        // One fill is insufficient to publish a market price: the initial
        // committed valuation remains active until the book has independent depth.
        assert_eq!(
            state
                .resource_dimensions
                .get("energy")
                .unwrap()
                .market_price_base,
            None
        );
        assert_eq!(
            state
                .resource_dimensions
                .get("energy")
                .unwrap()
                .effective_unit_value_base(),
            4
        );
        assert_eq!(
            state
                .resource_market_orders
                .get("buy-energy-1")
                .unwrap()
                .status,
            ResourceMarketOrderStatus::Filled
        );
        assert_eq!(
            state
                .resource_market_orders
                .get("sell-energy-1")
                .unwrap()
                .status,
            ResourceMarketOrderStatus::Filled
        );
        assert_eq!(state.resource_market_trades.len(), 1);
        assert!(verify_resource_supply_conservation(&state, "energy").unwrap());
        assert!(verify_resource_supply_conservation(&state, "token").unwrap());
    }

    #[test]
    fn market_price_requires_independent_depth_and_uses_rolling_vwap() {
        let mut state = empty_state();
        for (wallet, owner) in [
            ("seller-a", "seller-owner-a"),
            ("seller-b", "seller-owner-b"),
            ("buyer-a", "buyer-owner-a"),
            ("buyer-b", "buyer-owner-b"),
        ] {
            add_wallet(&mut state, wallet, owner);
        }

        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "compute".to_string(),
                kind: ResourceDimensionKind::Compute,
                issuer_wallet_id: "seller-a".to_string(),
                max_supply: 10_000,
                unit_value_base: 2,
                transferable: true,
            },
            "seller-owner-a",
            1,
        );
        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "token".to_string(),
                kind: ResourceDimensionKind::Token,
                issuer_wallet_id: "buyer-a".to_string(),
                max_supply: 10_000,
                unit_value_base: 1,
                transferable: true,
            },
            "buyer-owner-a",
            2,
        );
        for wallet in ["seller-a", "seller-b"] {
            execute(
                &mut state,
                VectorEconomyAction::IssueResource {
                    dimension_id: "compute".to_string(),
                    to_wallet_id: wallet.to_string(),
                    amount: 100,
                },
                "seller-owner-a",
                3,
            );
        }
        for wallet in ["buyer-a", "buyer-b"] {
            execute(
                &mut state,
                VectorEconomyAction::IssueResource {
                    dimension_id: "token".to_string(),
                    to_wallet_id: wallet.to_string(),
                    amount: 1_000,
                },
                "buyer-owner-a",
                4,
            );
        }

        for (order_id, wallet, owner) in [
            ("sell-a-1", "seller-a", "seller-owner-a"),
            ("sell-b-1", "seller-b", "seller-owner-b"),
            ("sell-a-2", "seller-a", "seller-owner-a"),
        ] {
            execute(
                &mut state,
                VectorEconomyAction::PlaceResourceOrder {
                    order_id: order_id.to_string(),
                    dimension_id: "compute".to_string(),
                    quote_dimension_id: "token".to_string(),
                    wallet_id: wallet.to_string(),
                    side: ResourceMarketSide::Sell,
                    amount: 20,
                    limit_price_base: 2,
                    expires_at_ms: 10_000,
                },
                owner,
                10,
            );
        }
        execute(
            &mut state,
            VectorEconomyAction::PlaceResourceOrder {
                order_id: "buy-a".to_string(),
                dimension_id: "compute".to_string(),
                quote_dimension_id: "token".to_string(),
                wallet_id: "buyer-a".to_string(),
                side: ResourceMarketSide::Buy,
                amount: 40,
                limit_price_base: 4,
                expires_at_ms: 10_000,
            },
            "buyer-owner-a",
            11,
        );
        execute(
            &mut state,
            VectorEconomyAction::PlaceResourceOrder {
                order_id: "buy-b".to_string(),
                dimension_id: "compute".to_string(),
                quote_dimension_id: "token".to_string(),
                wallet_id: "buyer-b".to_string(),
                side: ResourceMarketSide::Buy,
                amount: 20,
                limit_price_base: 4,
                expires_at_ms: 10_000,
            },
            "buyer-owner-b",
            12,
        );

        execute(
            &mut state,
            VectorEconomyAction::ClearResourceMarket {
                dimension_id: "compute".to_string(),
                quote_dimension_id: "token".to_string(),
            },
            "buyer-owner-a",
            20,
        );

        assert_eq!(state.resource_market_trades.len(), 3);
        assert!(state
            .resource_market_trades
            .values()
            .all(|trade| trade.price_base == 3));
        assert_eq!(
            state
                .resource_dimensions
                .get("compute")
                .unwrap()
                .market_price_base,
            Some(3)
        );
        assert!(verify_resource_supply_conservation(&state, "compute").unwrap());
        assert!(verify_resource_supply_conservation(&state, "token").unwrap());
    }

    #[test]
    fn market_price_discovery_rejects_low_notional_even_with_independent_fills() {
        let mut state = empty_state();
        for (wallet_id, owner) in [
            ("seller_a", "seller_owner_a"),
            ("seller_b", "seller_owner_b"),
            ("buyer_a", "buyer_owner_a"),
            ("buyer_b", "buyer_owner_b"),
        ] {
            add_wallet(&mut state, wallet_id, owner);
        }

        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "compute".to_string(),
                kind: ResourceDimensionKind::Compute,
                issuer_wallet_id: "seller_a".to_string(),
                max_supply: 100,
                unit_value_base: 2,
                transferable: true,
            },
            "seller_owner_a",
            1,
        );
        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "token".to_string(),
                kind: ResourceDimensionKind::Token,
                issuer_wallet_id: "buyer_a".to_string(),
                max_supply: 100,
                unit_value_base: 1,
                transferable: true,
            },
            "buyer_owner_a",
            2,
        );
        for wallet_id in ["seller_a", "seller_b"] {
            execute(
                &mut state,
                VectorEconomyAction::IssueResource {
                    dimension_id: "compute".to_string(),
                    to_wallet_id: wallet_id.to_string(),
                    amount: 2,
                },
                "seller_owner_a",
                3,
            );
        }
        for wallet_id in ["buyer_a", "buyer_b"] {
            execute(
                &mut state,
                VectorEconomyAction::IssueResource {
                    dimension_id: "token".to_string(),
                    to_wallet_id: wallet_id.to_string(),
                    amount: 10,
                },
                "buyer_owner_a",
                4,
            );
        }

        for (order_id, wallet_id, owner) in [
            ("sell_a_1", "seller_a", "seller_owner_a"),
            ("sell_b_1", "seller_b", "seller_owner_b"),
            ("sell_a_2", "seller_a", "seller_owner_a"),
        ] {
            execute(
                &mut state,
                VectorEconomyAction::PlaceResourceOrder {
                    order_id: order_id.to_string(),
                    dimension_id: "compute".to_string(),
                    quote_dimension_id: "token".to_string(),
                    wallet_id: wallet_id.to_string(),
                    side: ResourceMarketSide::Sell,
                    amount: 1,
                    limit_price_base: 1,
                    expires_at_ms: 10_000,
                },
                owner,
                10,
            );
        }
        for (order_id, wallet_id, owner, amount) in [
            ("buy_a", "buyer_a", "buyer_owner_a", 2),
            ("buy_b", "buyer_b", "buyer_owner_b", 1),
        ] {
            execute(
                &mut state,
                VectorEconomyAction::PlaceResourceOrder {
                    order_id: order_id.to_string(),
                    dimension_id: "compute".to_string(),
                    quote_dimension_id: "token".to_string(),
                    wallet_id: wallet_id.to_string(),
                    side: ResourceMarketSide::Buy,
                    amount,
                    limit_price_base: 1,
                    expires_at_ms: 10_000,
                },
                owner,
                11,
            );
        }

        execute(
            &mut state,
            VectorEconomyAction::ClearResourceMarket {
                dimension_id: "compute".to_string(),
                quote_dimension_id: "token".to_string(),
            },
            "buyer_owner_a",
            20,
        );

        assert_eq!(state.resource_market_trades.len(), 3);
        let dimension = state.resource_dimensions.get("compute").unwrap();
        assert_eq!(dimension.market_price_base, None);
        assert_eq!(dimension.effective_unit_value_base_at(20), 2);
        assert!(verify_resource_supply_conservation(&state, "compute").unwrap());
        assert!(verify_resource_supply_conservation(&state, "token").unwrap());
    }

    #[test]
    fn market_price_falls_back_to_issuer_valuation_when_stale_or_future_dated() {
        let dimension = ResourceDimension {
            dimension_id: "compute".to_string(),
            kind: ResourceDimensionKind::Compute,
            issuer_wallet_id: "issuer".to_string(),
            max_supply: 1_000,
            total_supply: 100,
            total_consumed: 0,
            unit_value_base: 7,
            market_price_base: Some(13),
            market_price_updated_at_ms: Some(100),
            transferable: true,
            created_at_ms: 1,
            created_by: "issuer".to_string(),
            version: 1,
        };

        let last_fresh_timestamp = 100 + RESOURCE_MARKET_PRICE_MAX_AGE_MS;
        assert!(dimension.market_price_is_fresh_at(last_fresh_timestamp));
        assert_eq!(
            dimension.effective_unit_value_base_at(last_fresh_timestamp),
            13
        );

        assert!(!dimension.market_price_is_fresh_at(last_fresh_timestamp + 1));
        assert_eq!(
            dimension.effective_unit_value_base_at(last_fresh_timestamp + 1),
            7
        );

        // A market observation from the future is never used for valuation.
        assert!(!dimension.market_price_is_fresh_at(99));
        assert_eq!(dimension.effective_unit_value_base_at(99), 7);
    }

    #[test]
    fn partial_market_fill_keeps_remainder_reserved_and_replays_atomically() {
        let mut state = empty_state();
        add_wallet(&mut state, "seller", "seller-owner");
        add_wallet(&mut state, "buyer", "buyer-owner");

        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "energy".to_string(),
                kind: ResourceDimensionKind::Energy,
                issuer_wallet_id: "seller".to_string(),
                max_supply: 100,
                unit_value_base: 1,
                transferable: true,
            },
            "seller-owner",
            1,
        );
        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "token".to_string(),
                kind: ResourceDimensionKind::Token,
                issuer_wallet_id: "buyer".to_string(),
                max_supply: 100,
                unit_value_base: 1,
                transferable: true,
            },
            "buyer-owner",
            2,
        );
        execute(
            &mut state,
            VectorEconomyAction::IssueResource {
                dimension_id: "energy".to_string(),
                to_wallet_id: "seller".to_string(),
                amount: 50,
            },
            "seller-owner",
            3,
        );
        execute(
            &mut state,
            VectorEconomyAction::IssueResource {
                dimension_id: "token".to_string(),
                to_wallet_id: "buyer".to_string(),
                amount: 100,
            },
            "buyer-owner",
            4,
        );
        execute(
            &mut state,
            VectorEconomyAction::PlaceResourceOrder {
                order_id: "sell-partial".to_string(),
                dimension_id: "energy".to_string(),
                quote_dimension_id: "token".to_string(),
                wallet_id: "seller".to_string(),
                side: ResourceMarketSide::Sell,
                amount: 50,
                limit_price_base: 2,
                expires_at_ms: 10_000,
            },
            "seller-owner",
            5,
        );
        execute(
            &mut state,
            VectorEconomyAction::PlaceResourceOrder {
                order_id: "buy-partial".to_string(),
                dimension_id: "energy".to_string(),
                quote_dimension_id: "token".to_string(),
                wallet_id: "buyer".to_string(),
                side: ResourceMarketSide::Buy,
                amount: 20,
                limit_price_base: 4,
                expires_at_ms: 10_000,
            },
            "buyer-owner",
            5,
        );

        let before_clear = state.clone();
        let clear_event = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::ClearResourceMarket {
                dimension_id: "energy".to_string(),
                quote_dimension_id: "token".to_string(),
            },
            "buyer-owner",
            6,
        )
        .unwrap();

        let sell_order = state
            .resource_market_orders
            .get("sell-partial")
            .cloned()
            .unwrap();
        let buy_order = state
            .resource_market_orders
            .get("buy-partial")
            .cloned()
            .unwrap();
        assert_eq!(sell_order.original_amount, 50);
        assert_eq!(sell_order.remaining_amount, 30);
        assert_eq!(sell_order.status, ResourceMarketOrderStatus::Open);
        assert_eq!(buy_order.remaining_amount, 0);
        assert_eq!(buy_order.status, ResourceMarketOrderStatus::Filled);
        assert_eq!(
            state.resource_balances[&sell_order.escrow_wallet_id]
                .vector
                .get("energy"),
            30
        );
        assert_eq!(state.resource_balances["buyer"].vector.get("energy"), 20);
        assert_eq!(state.resource_balances["seller"].vector.get("token"), 60);
        assert_eq!(state.resource_balances["buyer"].vector.get("token"), 40);
        assert_eq!(state.resource_market_trades.len(), 1);
        let trade = state.resource_market_trades.values().next().unwrap();
        assert_eq!(trade.amount, 20);
        assert_eq!(trade.price_base, 3);
        assert_eq!(trade.quote_amount, 60);

        let energy_report =
            crate::supply::compute_resource_supply_breakdown(&state, "energy").unwrap();
        assert_eq!(energy_report.wallet_balances_total, 20);
        assert_eq!(energy_report.reserved_balances_total, 30);
        assert_eq!(energy_report.recorded_outstanding_supply, 50);
        assert!(energy_report.conserved);
        assert!(verify_resource_supply_conservation(&state, "token").unwrap());

        let state_after_clear = state.clone();
        let mut replayed = before_clear;
        replay_vector_economy_event(&mut replayed, &clear_event).unwrap();
        assert_eq!(replayed, state_after_clear);

        execute(
            &mut state,
            VectorEconomyAction::CancelResourceOrder {
                order_id: "sell-partial".to_string(),
            },
            "seller-owner",
            7,
        );
        assert_eq!(
            state.resource_market_orders["sell-partial"].status,
            ResourceMarketOrderStatus::Cancelled
        );
        assert_eq!(
            state.resource_market_orders["sell-partial"].remaining_amount,
            0
        );
        assert_eq!(state.resource_balances["seller"].vector.get("energy"), 30);
        assert_eq!(
            state.resource_balances[&sell_order.escrow_wallet_id]
                .vector
                .get("energy"),
            0
        );
        assert!(verify_resource_supply_conservation(&state, "energy").unwrap());
        assert!(verify_resource_supply_conservation(&state, "token").unwrap());
    }

    #[test]
    fn market_cancel_returns_escrow_without_changing_supply() {
        let mut state = empty_state();
        add_wallet(&mut state, "seller", "seller-owner");
        add_wallet(&mut state, "buyer", "buyer-owner");

        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "energy".to_string(),
                kind: ResourceDimensionKind::Energy,
                issuer_wallet_id: "seller".to_string(),
                max_supply: 100,
                unit_value_base: 1,
                transferable: true,
            },
            "seller-owner",
            1,
        );
        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "token".to_string(),
                kind: ResourceDimensionKind::Token,
                issuer_wallet_id: "buyer".to_string(),
                max_supply: 100,
                unit_value_base: 1,
                transferable: true,
            },
            "buyer-owner",
            2,
        );
        execute(
            &mut state,
            VectorEconomyAction::IssueResource {
                dimension_id: "token".to_string(),
                to_wallet_id: "buyer".to_string(),
                amount: 50,
            },
            "buyer-owner",
            3,
        );
        execute(
            &mut state,
            VectorEconomyAction::PlaceResourceOrder {
                order_id: "buy-cancel".to_string(),
                dimension_id: "energy".to_string(),
                quote_dimension_id: "token".to_string(),
                wallet_id: "buyer".to_string(),
                side: ResourceMarketSide::Buy,
                amount: 10,
                limit_price_base: 5,
                expires_at_ms: 500,
            },
            "buyer-owner",
            4,
        );
        execute(
            &mut state,
            VectorEconomyAction::CancelResourceOrder {
                order_id: "buy-cancel".to_string(),
            },
            "buyer-owner",
            5,
        );
        assert_eq!(
            state
                .resource_balances
                .get("buyer")
                .unwrap()
                .vector
                .get("token"),
            50
        );
        assert_eq!(
            state
                .resource_market_orders
                .get("buy-cancel")
                .unwrap()
                .status,
            ResourceMarketOrderStatus::Cancelled
        );
        assert!(verify_resource_supply_conservation(&state, "token").unwrap());
    }

    #[test]
    fn resource_market_rejects_self_trading_between_same_owner_wallets() {
        let mut state = empty_state();
        add_wallet(&mut state, "seller", "same-owner");
        add_wallet(&mut state, "buyer", "same-owner");
        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "energy".to_string(),
                kind: ResourceDimensionKind::Energy,
                issuer_wallet_id: "seller".to_string(),
                max_supply: 100,
                unit_value_base: 1,
                transferable: true,
            },
            "same-owner",
            1,
        );
        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "token".to_string(),
                kind: ResourceDimensionKind::Token,
                issuer_wallet_id: "buyer".to_string(),
                max_supply: 100,
                unit_value_base: 1,
                transferable: true,
            },
            "same-owner",
            2,
        );
        execute(
            &mut state,
            VectorEconomyAction::IssueResource {
                dimension_id: "energy".to_string(),
                to_wallet_id: "seller".to_string(),
                amount: 10,
            },
            "same-owner",
            3,
        );
        execute(
            &mut state,
            VectorEconomyAction::IssueResource {
                dimension_id: "token".to_string(),
                to_wallet_id: "buyer".to_string(),
                amount: 100,
            },
            "same-owner",
            4,
        );
        execute(
            &mut state,
            VectorEconomyAction::PlaceResourceOrder {
                order_id: "self-sell".to_string(),
                dimension_id: "energy".to_string(),
                quote_dimension_id: "token".to_string(),
                wallet_id: "seller".to_string(),
                side: ResourceMarketSide::Sell,
                amount: 5,
                limit_price_base: 4,
                expires_at_ms: 100,
            },
            "same-owner",
            5,
        );
        execute(
            &mut state,
            VectorEconomyAction::PlaceResourceOrder {
                order_id: "self-buy".to_string(),
                dimension_id: "energy".to_string(),
                quote_dimension_id: "token".to_string(),
                wallet_id: "buyer".to_string(),
                side: ResourceMarketSide::Buy,
                amount: 5,
                limit_price_base: 6,
                expires_at_ms: 100,
            },
            "same-owner",
            6,
        );
        execute(
            &mut state,
            VectorEconomyAction::ClearResourceMarket {
                dimension_id: "energy".to_string(),
                quote_dimension_id: "token".to_string(),
            },
            "same-owner",
            7,
        );
        assert!(state.resource_market_trades.is_empty());
        assert_eq!(
            state
                .resource_market_orders
                .get("self-sell")
                .unwrap()
                .status,
            ResourceMarketOrderStatus::Open
        );
        assert_eq!(
            state.resource_market_orders.get("self-buy").unwrap().status,
            ResourceMarketOrderStatus::Open
        );
        assert!(verify_resource_supply_conservation(&state, "energy").unwrap());
        assert!(verify_resource_supply_conservation(&state, "token").unwrap());
    }

    #[test]
    fn market_clear_expires_orders_and_returns_their_remaining_escrow() {
        let mut state = empty_state();
        add_wallet(&mut state, "seller", "seller-owner");
        add_wallet(&mut state, "buyer", "buyer-owner");
        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "energy".to_string(),
                kind: ResourceDimensionKind::Energy,
                issuer_wallet_id: "seller".to_string(),
                max_supply: 100,
                unit_value_base: 1,
                transferable: true,
            },
            "seller-owner",
            1,
        );
        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "token".to_string(),
                kind: ResourceDimensionKind::Token,
                issuer_wallet_id: "buyer".to_string(),
                max_supply: 100,
                unit_value_base: 1,
                transferable: true,
            },
            "buyer-owner",
            2,
        );
        execute(
            &mut state,
            VectorEconomyAction::IssueResource {
                dimension_id: "energy".to_string(),
                to_wallet_id: "seller".to_string(),
                amount: 10,
            },
            "seller-owner",
            3,
        );
        execute(
            &mut state,
            VectorEconomyAction::PlaceResourceOrder {
                order_id: "expired-sell".to_string(),
                dimension_id: "energy".to_string(),
                quote_dimension_id: "token".to_string(),
                wallet_id: "seller".to_string(),
                side: ResourceMarketSide::Sell,
                amount: 5,
                limit_price_base: 4,
                expires_at_ms: 5,
            },
            "seller-owner",
            4,
        );
        execute(
            &mut state,
            VectorEconomyAction::ClearResourceMarket {
                dimension_id: "energy".to_string(),
                quote_dimension_id: "token".to_string(),
            },
            "buyer-owner",
            6,
        );
        assert_eq!(
            state
                .resource_market_orders
                .get("expired-sell")
                .unwrap()
                .status,
            ResourceMarketOrderStatus::Expired
        );
        assert_eq!(
            state
                .resource_balances
                .get("seller")
                .unwrap()
                .vector
                .get("energy"),
            10
        );
        assert!(verify_resource_supply_conservation(&state, "energy").unwrap());
    }

    #[test]
    fn energy_consumption_retires_supply_and_is_auditable() {
        let mut state = empty_state();
        add_wallet(&mut state, "worker", "worker-owner");
        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "energy".to_string(),
                kind: ResourceDimensionKind::Energy,
                issuer_wallet_id: "worker".to_string(),
                max_supply: 1_000,
                unit_value_base: 1,
                transferable: true,
            },
            "worker-owner",
            1,
        );
        execute(
            &mut state,
            VectorEconomyAction::IssueResource {
                dimension_id: "energy".to_string(),
                to_wallet_id: "worker".to_string(),
                amount: 100,
            },
            "worker-owner",
            2,
        );
        execute(
            &mut state,
            VectorEconomyAction::ConsumeResource {
                dimension_id: "energy".to_string(),
                wallet_id: "worker".to_string(),
                amount: 30,
                reason: "verified_compute_execution".to_string(),
            },
            "worker-owner",
            3,
        );
        let dimension = state.resource_dimensions.get("energy").unwrap();
        assert_eq!(dimension.total_supply, 70);
        assert_eq!(dimension.total_consumed, 30);
        assert_eq!(
            state
                .resource_balances
                .get("worker")
                .unwrap()
                .vector
                .get("energy"),
            70
        );
        assert!(verify_resource_supply_conservation(&state, "energy").unwrap());
        assert_eq!(
            state.events.last().unwrap().operation,
            "VEC_ECONOMY_RESOURCE_CONSUME"
        );
        assert_eq!(
            state.events.last().unwrap().payload["action"]["payload"]["reason"],
            "verified_compute_execution"
        );
    }

    #[test]
    fn resource_consumption_rejects_non_consumable_dimensions_atomically() {
        let mut state = empty_state();
        add_wallet(&mut state, "owner", "owner-key");
        execute(
            &mut state,
            VectorEconomyAction::RegisterDimension {
                dimension_id: "token".to_string(),
                kind: ResourceDimensionKind::Token,
                issuer_wallet_id: "owner".to_string(),
                max_supply: 100,
                unit_value_base: 1,
                transferable: true,
            },
            "owner-key",
            1,
        );
        execute(
            &mut state,
            VectorEconomyAction::IssueResource {
                dimension_id: "token".to_string(),
                to_wallet_id: "owner".to_string(),
                amount: 50,
            },
            "owner-key",
            2,
        );
        let before = state.clone();
        let result = apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::ConsumeResource {
                dimension_id: "token".to_string(),
                wallet_id: "owner".to_string(),
                amount: 10,
                reason: "invalid_currency_burn".to_string(),
            },
            "owner-key",
            3,
        );
        assert!(result.is_err());
        assert_eq!(state.resource_dimensions, before.resource_dimensions);
        assert_eq!(state.resource_balances, before.resource_balances);
        assert_eq!(state.events, before.events);
    }

    #[test]
    fn wallet_admin_operations_reject_multisig_without_cosignatures() {
        let mut state = empty_state();
        add_wallet(&mut state, "wallet_a", "actor");
        state
            .wallets
            .get_mut("wallet_a")
            .unwrap()
            .approval_threshold = 2;
        let before = state.clone();

        let result = crate::wallet::apply_update_wallet_receive_policy(
            &mut state,
            "wallet_a",
            "FROZEN",
            &[],
            "actor",
            3,
        );

        assert!(matches!(result, Err(EvechainError::Authorization(_))));
        assert_eq!(state, before);
    }
}
