use crate::drain::compute_scope_drain;
use crate::hierarchy::{verify_token_exists, verify_wallet_exists};
use crate::identity::require_participant_scope_at;
use crate::rewards::{distribute_transfer_fee, RESOURCE_REWARD_POLICY_VERSION};
use crate::state::NetworkLedgerState;
use crate::supply::verify_token_supply_conservation;
use evechain_types::*;
use std::collections::BTreeSet;

pub fn canonical_transfer_approval_bytes(
    network_id: &str,
    protocol_version: &str,
    token_id: &str,
    from_wallet_id: &str,
    to_wallet_id: &str,
    amount: u128,
) -> EResult<Vec<u8>> {
    let obj = serde_json::json!({
        "amount": amount.to_string(),
        "domain": DOM_TRANSFER_APPROVAL_V1,
        "from_wallet_id": from_wallet_id,
        "network_id": network_id,
        "protocol_version": protocol_version,
        "to_wallet_id": to_wallet_id,
        "token_id": token_id,
    });
    canonical_json_bytes(&obj)
}

pub fn canonical_transfer_vector_approval_bytes(
    network_id: &str,
    protocol_version: &str,
    token_id: &str,
    from_wallet_id: &str,
    to_wallet_id: &str,
    amount: TokenVector,
) -> EResult<Vec<u8>> {
    let obj = serde_json::json!({
        "amount": {
            "token": amount.token.to_string(),
            "compute": amount.compute.to_string(),
            "energy": amount.energy.to_string(),
            "auth_ratio_au": amount.auth_ratio_au.to_string(),
        },
        "domain": "evechain/token-vector-transfer-approval/v2",
        "from_wallet_id": from_wallet_id,
        "network_id": network_id,
        "protocol_version": protocol_version,
        "to_wallet_id": to_wallet_id,
        "token_id": token_id,
    });
    canonical_json_bytes(&obj)
}

#[allow(clippy::too_many_arguments)]
pub fn apply_create_token(
    state: &mut NetworkLedgerState,
    wallet_ref: &str,
    name: &str,
    symbol: &str,
    dimensions: usize,
    initial_vector: TokenVector,
    max_supply: u128,
    unlimited_supply: bool,
    drain_bps: u16,
    purpose: &str,
    external_monetary_value: &str,
    ghost: bool,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(TokenEntity, LedgerEvent)> {
    let mut staged = state.clone();
    let result = apply_create_token_inner(
        &mut staged,
        wallet_ref,
        name,
        symbol,
        dimensions,
        initial_vector,
        max_supply,
        unlimited_supply,
        drain_bps,
        purpose,
        external_monetary_value,
        ghost,
        actor_pubkey,
        timestamp_ms,
    )?;
    *state = staged;
    Ok(result)
}

#[allow(clippy::too_many_arguments)]
fn apply_create_token_inner(
    state: &mut NetworkLedgerState,
    wallet_ref: &str,
    name: &str,
    symbol: &str,
    dimensions: usize,
    initial_vector: TokenVector,
    max_supply: u128,
    unlimited_supply: bool,
    drain_bps: u16,
    purpose: &str,
    external_monetary_value: &str,
    ghost: bool,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(TokenEntity, LedgerEvent)> {
    if dimensions != TOKEN_VECTOR_DIMENSIONS {
        return Err(EvechainError::DimensionInvariant(format!(
            "token dimensions must be exactly 4 [token, compute, energy, authratio(au)], got {dimensions}"
        )));
    }
    if drain_bps > 10_000 {
        return Err(EvechainError::Validation(
            "drain_bps must be <= 10000".to_string(),
        ));
    }

    let clean_name = name.trim();
    let clean_symbol = symbol.trim().to_ascii_uppercase();
    if clean_name.is_empty() || clean_symbol.is_empty() {
        return Err(EvechainError::Validation(
            "token name and symbol are required".to_string(),
        ));
    }

    if !unlimited_supply {
        if max_supply == 0 {
            return Err(EvechainError::Validation(
                "max_supply must be > 0 unless unlimited_supply is explicitly true".to_string(),
            ));
        }
        if initial_vector.token > max_supply {
            return Err(EvechainError::Validation(format!(
                "initial token supply {} exceeds max_supply {}",
                initial_vector.token, max_supply
            )));
        }
    }

    let (token_id, wallet_id, region_id, space_id, bal_wallet_id) =
        if ghost && wallet_ref.trim().is_empty() {
            require_participant_scope_at(
                state,
                actor_pubkey,
                ParticipationLevel::Network,
                None,
                timestamp_ms,
            )?;
            let tid = derive_token_id("__network_ghost__", &clean_symbol);
            let custody_id = format!("ghost_custody::{tid}");
            (tid, String::new(), String::new(), String::new(), custody_id)
        } else {
            let wallet = verify_wallet_exists(state, wallet_ref)?.clone();
            crate::economy::verify_wallet_permission(
                state,
                &wallet.wallet_id,
                actor_pubkey,
                WalletPermission::ManageKeys,
                None,
                None,
                timestamp_ms,
            )?;

            let has_token_scope = require_participant_scope_at(
                state,
                actor_pubkey,
                ParticipationLevel::Token,
                Some(&wallet.wallet_id),
                timestamp_ms,
            )
            .is_ok();
            let is_authorized_wallet_owner = wallet.owner_pubkey == actor_pubkey
                && (require_participant_scope_at(
                    state,
                    actor_pubkey,
                    ParticipationLevel::Wallet,
                    Some(&wallet.region_id),
                    timestamp_ms,
                )
                .is_ok()
                    || state
                        .regions
                        .get(&wallet.region_id)
                        .is_some_and(|r| r.creator_pubkey == actor_pubkey)
                    || (wallet.ghost
                        && wallet.region_id.is_empty()
                        && require_participant_scope_at(
                            state,
                            actor_pubkey,
                            ParticipationLevel::Network,
                            None,
                            timestamp_ms,
                        )
                        .is_ok()));
            if !has_token_scope && !is_authorized_wallet_owner {
                return Err(EvechainError::Authorization(format!(
                "actor `{actor_pubkey}` lacks TOKEN scope or authorized ownership of wallet `{}`",
                wallet.name
            )));
            }
            crate::economy::verify_wallet_receive_policy(
                state,
                &wallet.wallet_id,
                &wallet.wallet_id,
                actor_pubkey,
            )?;
            let tid = derive_token_id(&wallet.wallet_id, &clean_symbol);
            (
                tid,
                wallet.wallet_id.clone(),
                wallet.region_id.clone(),
                wallet.space_id.clone(),
                wallet.wallet_id,
            )
        };

    if state.tokens.contains_key(&token_id)
        || state
            .tokens
            .values()
            .any(|t| t.symbol.eq_ignore_ascii_case(&clean_symbol))
    {
        return Err(EvechainError::AlreadyExists(format!(
            "token symbol `{clean_symbol}` already exists"
        )));
    }

    let token = TokenEntity {
        token_id: token_id.clone(),
        name: clean_name.to_string(),
        symbol: clean_symbol,
        wallet_id,
        region_id,
        space_id,
        ghost,
        dimensions: TOKEN_VECTOR_DIMENSIONS,
        schema_version: TOKEN_SCHEMA_VERSION,
        initial_vector,
        total_supply: initial_vector.token,
        max_supply,
        unlimited_supply,
        drain_bps,
        purpose: purpose.trim().to_string(),
        external_monetary_value: external_monetary_value.trim().to_string(),
        authority_pubkey: actor_pubkey.to_string(),
        created_at_ms: timestamp_ms,
        version: 1,
    };

    let bal_key = NetworkLedgerState::balance_key(&token_id, &bal_wallet_id);
    let balance = TokenBalanceRecord {
        token_id: token_id.clone(),
        wallet_id: bal_wallet_id,
        vector: initial_vector,
        updated_at_ms: timestamp_ms,
        version: 1,
    };

    state.tokens.insert(token_id.clone(), token.clone());
    state.balances.insert(bal_key, balance);

    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let after_hash = blake3_hex(&canonical_json_bytes(&token)?);
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "token",
        &token_id,
        if ghost {
            "GHOST_TOKEN_CREATE"
        } else {
            "TOKEN_CREATE"
        },
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        serde_json::to_value(&token).map_err(|e| EvechainError::Serialization(e.to_string()))?,
        "",
        after_hash,
    )?;
    state.events.push(event.clone());
    Ok((token, event))
}

#[allow(clippy::too_many_arguments)]
pub fn apply_transfer_token(
    state: &mut NetworkLedgerState,
    token_ref: &str,
    from_wallet_ref: &str,
    to_wallet_ref: &str,
    amount: u128,
    cosignatures: &[(String, String)],
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(TokenBalanceRecord, TokenBalanceRecord, u128, LedgerEvent)> {
    execute_transfer_internal(
        state,
        token_ref,
        from_wallet_ref,
        to_wallet_ref,
        amount,
        cosignatures,
        actor_pubkey,
        timestamp_ms,
        false,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn apply_transfer_token_vector(
    state: &mut NetworkLedgerState,
    token_ref: &str,
    from_wallet_ref: &str,
    to_wallet_ref: &str,
    amount: TokenVector,
    cosignatures: &[(String, String)],
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(TokenBalanceRecord, TokenBalanceRecord, u128, LedgerEvent)> {
    if amount.token == 0 && amount.compute == 0 && amount.energy == 0 && amount.auth_ratio_au == 0 {
        return Err(EvechainError::Validation(
            "token vector transfer must move at least one dimension".to_string(),
        ));
    }
    if from_wallet_ref == to_wallet_ref
        && (amount.compute > 0 || amount.auth_ratio_au > 0 || amount.energy > 0)
    {
        return Err(EvechainError::Validation(
            "full-vector transfers require distinct source and destination wallets".to_string(),
        ));
    }
    execute_transfer_internal(
        state,
        token_ref,
        from_wallet_ref,
        to_wallet_ref,
        amount.token,
        cosignatures,
        actor_pubkey,
        timestamp_ms,
        false,
        Some(amount),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_protocol_settlement_transfer(
    state: &mut NetworkLedgerState,
    token_ref: &str,
    from_wallet_ref: &str,
    to_wallet_ref: &str,
    amount: u128,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(TokenBalanceRecord, TokenBalanceRecord, u128, LedgerEvent)> {
    execute_transfer_internal(
        state,
        token_ref,
        from_wallet_ref,
        to_wallet_ref,
        amount,
        &[],
        actor_pubkey,
        timestamp_ms,
        true,
        None,
    )
}

fn verify_vector_transfer_permission(
    state: &NetworkLedgerState,
    wallet_id: &str,
    pubkey_hex: &str,
    permission: WalletPermission,
    token_id: &str,
    amount: TokenVector,
    timestamp_ms: u64,
) -> EResult<()> {
    let asset = EconomicAsset::Token(token_id.to_string());
    for component in [
        amount.token,
        amount.compute,
        amount.energy,
        amount.auth_ratio_au,
    ] {
        crate::economy::verify_asset_key_permission(
            state,
            &asset,
            wallet_id,
            pubkey_hex,
            permission,
            Some(component),
            timestamp_ms,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn execute_transfer_internal(
    state: &mut NetworkLedgerState,
    token_ref: &str,
    from_wallet_ref: &str,
    to_wallet_ref: &str,
    amount: u128,
    cosignatures: &[(String, String)],
    actor_pubkey: &str,
    timestamp_ms: u64,
    is_protocol_settlement: bool,
    extra_dimensions: Option<TokenVector>,
) -> EResult<(TokenBalanceRecord, TokenBalanceRecord, u128, LedgerEvent)> {
    let mut staged = state.clone();
    let result = execute_transfer_internal_inner(
        &mut staged,
        TransferExecutionRequest {
            token_ref,
            from_wallet_ref,
            to_wallet_ref,
            amount,
            cosignatures,
            actor_pubkey,
            timestamp_ms,
            is_protocol_settlement,
            extra_dimensions,
        },
    )?;
    *state = staged;
    Ok(result)
}

struct TransferExecutionRequest<'a> {
    token_ref: &'a str,
    from_wallet_ref: &'a str,
    to_wallet_ref: &'a str,
    amount: u128,
    cosignatures: &'a [(String, String)],
    actor_pubkey: &'a str,
    timestamp_ms: u64,
    is_protocol_settlement: bool,
    extra_dimensions: Option<TokenVector>,
}

fn execute_transfer_internal_inner(
    state: &mut NetworkLedgerState,
    request: TransferExecutionRequest<'_>,
) -> EResult<(TokenBalanceRecord, TokenBalanceRecord, u128, LedgerEvent)> {
    let TransferExecutionRequest {
        token_ref,
        from_wallet_ref,
        to_wallet_ref,
        amount,
        cosignatures,
        actor_pubkey,
        timestamp_ms,
        is_protocol_settlement,
        extra_dimensions,
    } = request;
    if amount == 0
        && extra_dimensions.is_none_or(|vector| {
            vector.compute == 0 && vector.auth_ratio_au == 0 && vector.energy == 0
        })
    {
        return Err(EvechainError::Validation(
            "transfer must move at least one vector component".to_string(),
        ));
    }

    let token = verify_token_exists(state, token_ref)?.clone();
    let from_wallet = verify_wallet_exists(state, from_wallet_ref)?.clone();
    let to_wallet = verify_wallet_exists(state, to_wallet_ref)?.clone();

    let same_wallet = from_wallet.wallet_id == to_wallet.wallet_id;
    let counterparty_commitment = if !same_wallet && !is_protocol_settlement {
        Some(crate::loans::compute_counterparty_reputation_commitment(
            state,
            &to_wallet.wallet_id,
            timestamp_ms,
        )?)
    } else {
        None
    };
    let transfer_vector =
        extra_dimensions.unwrap_or_else(|| TokenVector::new_four(amount, 0, 0, 0));
    if transfer_vector.token != amount {
        return Err(EvechainError::Validation(
            "token transfer amount does not match the signed vector token component".to_string(),
        ));
    }
    let compute_amount = transfer_vector.compute;
    let auth_ratio_amount = transfer_vector.auth_ratio_au;
    let energy_amount = transfer_vector.energy;
    if same_wallet && (compute_amount > 0 || auth_ratio_amount > 0 || energy_amount > 0) {
        return Err(EvechainError::Validation(
            "Compute, Energy and AuthRatio vector transfers require distinct wallets".to_string(),
        ));
    }

    // 1. Source permission check
    if is_protocol_settlement {
        crate::economy::verify_asset_permission(
            state,
            &EconomicAsset::Token(token.token_id.clone()),
            &from_wallet.wallet_id,
            actor_pubkey,
            WalletPermission::LoanInteract,
            Some(amount),
            timestamp_ms,
        )?;
    } else {
        verify_vector_transfer_permission(
            state,
            &from_wallet.wallet_id,
            actor_pubkey,
            WalletPermission::Send,
            &token.token_id,
            transfer_vector,
            timestamp_ms,
        )?;
        if same_wallet {
            verify_vector_transfer_permission(
                state,
                &from_wallet.wallet_id,
                actor_pubkey,
                WalletPermission::Receive,
                &token.token_id,
                transfer_vector,
                timestamp_ms,
            )?;
        }
    }

    // 2. Multisig verification when required on source wallet
    let mut verified_cosigner_pks: Vec<String> = Vec::new();
    if from_wallet.approval_threshold > 1 && !is_protocol_settlement {
        let approval_bytes = if let Some(vector) = extra_dimensions {
            canonical_transfer_vector_approval_bytes(
                &state.network_id,
                &state.protocol_version,
                &token.token_id,
                &from_wallet.wallet_id,
                &to_wallet.wallet_id,
                vector,
            )?
        } else {
            canonical_transfer_approval_bytes(
                &state.network_id,
                &state.protocol_version,
                &token.token_id,
                &from_wallet.wallet_id,
                &to_wallet.wallet_id,
                amount,
            )?
        };
        let mut approvers = BTreeSet::new();
        approvers.insert(actor_pubkey.to_string());
        for (signer_pk, sig_hex) in cosignatures {
            verify_vector_transfer_permission(
                state,
                &from_wallet.wallet_id,
                signer_pk,
                WalletPermission::Send,
                &token.token_id,
                transfer_vector,
                timestamp_ms,
            )?;
            verify_ed25519(signer_pk, &approval_bytes, sig_hex)?;
            if approvers.insert(signer_pk.clone()) {
                verified_cosigner_pks.push(signer_pk.clone());
            }
        }
        if approvers.len() < from_wallet.approval_threshold as usize {
            return Err(EvechainError::Authorization(format!(
                "insufficient wallet multisignature approvals: got {}, required {}",
                approvers.len(),
                from_wallet.approval_threshold
            )));
        }
    }

    // 3. Destination receive policy verification (both-side wallet authorization)
    let cosigner_refs: Vec<&str> = verified_cosigner_pks.iter().map(String::as_str).collect();
    crate::authorization::authorize_wallet_request(
        state,
        crate::authorization::WalletAuthorizationRequest::ReceivePolicy {
            wallet_id: &to_wallet.wallet_id,
            from_wallet_id: &from_wallet.wallet_id,
            actor_pubkey,
            cosigner_pubkeys: &cosigner_refs,
            timestamp_ms,
        },
    )?;

    // 4. Derive transfer scope strictly from verified ledger hierarchy and compute integer drain
    let (scope, drain_bps, base_drain_fee, _) = if is_protocol_settlement || amount == 0 {
        let s = crate::drain::derive_transfer_scope(&from_wallet, &to_wallet);
        (s, 0u16, 0u128, amount)
    } else {
        compute_scope_drain(&state.drain_policy, &from_wallet, &to_wallet, amount)?
    };
    // Energy is the transport resource. Charge only when the canonical
    // Energy market has been registered, preserving old networks until their
    // explicit resource activation. The enclosing transfer event replays this
    // burn deterministically from the same scope and amount.
    let transport_amount = if amount == 0 && extra_dimensions.is_some() {
        1
    } else {
        amount
    };
    let transport_energy_cost = crate::economy::transport_energy_cost(transport_amount, scope)?;
    let energy_dimension_registered = state
        .resource_dimensions
        .get("energy")
        .is_some_and(|dimension| dimension.kind == ResourceDimensionKind::Energy);
    let resource_economy_active = !state.resource_dimensions.is_empty();
    if resource_economy_active
        && scope != TransferScope::SameWallet
        && transport_energy_cost > 0
        && !energy_dimension_registered
    {
        return Err(EvechainError::Validation(
            "Energy must be registered before token transport is enabled for the four-resource economy".to_string(),
        ));
    }
    let energy_before = state.resource_balances.get(&from_wallet.wallet_id).cloned();
    let energy_dimension_before = state.resource_dimensions.get("energy").cloned();
    if energy_dimension_registered && transport_energy_cost > 0 {
        crate::economy::consume_resource_from_wallet(
            state,
            "energy",
            &from_wallet.wallet_id,
            transport_energy_cost,
            actor_pubkey,
            "token_transport",
            timestamp_ms,
        )?;
    }
    let auth_ratio_discount_bps = if is_protocol_settlement || amount == 0 {
        0
    } else {
        crate::loans::compute_auth_ratio_fee_discount_bps(
            state,
            &from_wallet.wallet_id,
            &token.token_id,
            timestamp_ms,
        )?
    };
    let fee_discount = base_drain_fee
        .checked_mul(auth_ratio_discount_bps as u128)
        .ok_or_else(|| {
            EvechainError::Validation("AuthRatio drain discount overflow".to_string())
        })?
        / 10_000;
    let drain_fee = base_drain_fee.checked_sub(fee_discount).ok_or_else(|| {
        EvechainError::Validation("AuthRatio drain discount exceeds base fee".to_string())
    })?;
    let net_received = amount.checked_sub(drain_fee).ok_or_else(|| {
        EvechainError::Validation("discounted drain fee exceeds transfer amount".to_string())
    })?;

    let from_key = NetworkLedgerState::balance_key(&token.token_id, &from_wallet.wallet_id);
    let to_key = NetworkLedgerState::balance_key(&token.token_id, &to_wallet.wallet_id);

    let before_from = state.balances.get(&from_key).cloned().ok_or_else(|| {
        EvechainError::InsufficientBalance("source wallet holds 0 balance".to_string())
    })?;

    if before_from.vector.token < amount {
        return Err(EvechainError::InsufficientBalance(format!(
            "wallet `{}` has {} {}, requested {}",
            from_wallet.name, before_from.vector.token, token.symbol, amount
        )));
    }
    // Re-evaluate spend consent at the shared balance mutation boundary.
    // Multisig signatures, when required, were already verified above.
    crate::economy::authorize_wallet_debit(
        state,
        crate::economy::WalletDebitAuthorizationRequest {
            asset: &EconomicAsset::Token(token.token_id.clone()),
            wallet_id: &from_wallet.wallet_id,
            actor_pubkey,
            permission: if is_protocol_settlement {
                WalletPermission::LoanInteract
            } else {
                WalletPermission::Send
            },
            amount,
            verified_cosigner_pubkeys: &cosigner_refs,
            timestamp_ms,
        },
    )?;

    let (before_to, _intermediate_from, _intermediate_to, before_hash, _intermediate_after_hash) =
        if same_wallet {
            let before_to = before_from.clone();
            let after_vec = before_from
                .vector
                .checked_sub_token(amount)?
                .checked_add_token(net_received)?;
            let mut after_single = before_from.clone();
            after_single.vector = after_vec;
            after_single.updated_at_ms = timestamp_ms;
            after_single.version = after_single
                .version
                .checked_add(1)
                .ok_or_else(|| EvechainError::Validation("balance version overflow".to_string()))?;
            TokenVector::verify_transfer_invariant(
                &before_from.vector,
                &after_single.vector,
                &before_to.vector,
                &after_single.vector,
            )?;
            let b_hash = blake3_hex(&canonical_json_bytes(&(
                &before_from,
                &before_to,
                &energy_before,
                &energy_dimension_before,
            ))?);
            state
                .balances
                .insert(from_key.clone(), after_single.clone());
            let a_hash = blake3_hex(&canonical_json_bytes(&(&after_single, &after_single))?);
            (
                before_to,
                after_single.clone(),
                after_single,
                b_hash,
                a_hash,
            )
        } else {
            let before_to = state
                .balances
                .get(&to_key)
                .cloned()
                .unwrap_or(TokenBalanceRecord {
                    token_id: token.token_id.clone(),
                    wallet_id: to_wallet.wallet_id.clone(),
                    vector: TokenVector::zero(),
                    updated_at_ms: timestamp_ms,
                    version: 0,
                });
            let mut after_from = before_from.clone();
            after_from.vector = if extra_dimensions.is_some() {
                before_from
                    .vector
                    .checked_sub_vector(TokenVector::new_four(
                        amount,
                        compute_amount,
                        energy_amount,
                        auth_ratio_amount,
                    ))?
            } else {
                before_from.vector.checked_sub_token(amount)?
            };
            after_from.updated_at_ms = timestamp_ms;
            after_from.version = after_from
                .version
                .checked_add(1)
                .ok_or_else(|| EvechainError::Validation("balance version overflow".to_string()))?;

            let mut after_to = before_to.clone();
            after_to.vector = if extra_dimensions.is_some() {
                before_to.vector.checked_add_vector(TokenVector::new_four(
                    net_received,
                    compute_amount,
                    energy_amount,
                    auth_ratio_amount,
                ))?
            } else {
                before_to.vector.checked_add_token(net_received)?
            };
            after_to.updated_at_ms = timestamp_ms;
            after_to.version = after_to
                .version
                .checked_add(1)
                .ok_or_else(|| EvechainError::Validation("balance version overflow".to_string()))?;

            TokenVector::verify_transfer_invariant(
                &before_from.vector,
                &after_from.vector,
                &before_to.vector,
                &after_to.vector,
            )?;
            let b_hash = blake3_hex(&canonical_json_bytes(&(&before_from, &before_to))?);
            state.balances.insert(from_key.clone(), after_from.clone());
            state.balances.insert(to_key.clone(), after_to.clone());
            let a_hash = blake3_hex(&canonical_json_bytes(&(&after_from, &after_to))?);
            (before_to, after_from, after_to, b_hash, a_hash)
        };
    let _ = before_to;

    let reward_allocations = if drain_fee > 0 && !is_protocol_settlement {
        distribute_transfer_fee(
            state,
            &token,
            &from_wallet,
            &to_wallet,
            scope,
            drain_fee,
            timestamp_ms,
        )?
    } else {
        Vec::new()
    };
    let loan_obligation_transfers = if !is_protocol_settlement && !same_wallet && amount > 0 {
        crate::loans::propagate_loan_obligations_for_transfer(
            state,
            &token.token_id,
            &from_wallet.wallet_id,
            &to_wallet.wallet_id,
            amount,
            net_received,
            &reward_allocations,
        )?
    } else {
        Vec::new()
    };
    let after_from = state.balances.get(&from_key).cloned().ok_or_else(|| {
        EvechainError::Validation("source balance disappeared during reward settlement".to_string())
    })?;
    let after_to = state.balances.get(&to_key).cloned().ok_or_else(|| {
        EvechainError::Validation(
            "destination balance disappeared during reward settlement".to_string(),
        )
    })?;
    let energy_after = state.resource_balances.get(&from_wallet.wallet_id).cloned();
    let energy_dimension_after = state.resource_dimensions.get("energy").cloned();
    let after_hash = blake3_hex(&canonical_json_bytes(&(
        &after_from,
        &after_to,
        &reward_allocations,
        &energy_after,
        &energy_dimension_after,
    ))?);

    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "token_transfer",
        &token.token_id,
        "TOKEN_TRANSFER",
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        serde_json::json!({
            "token_id": token.token_id,
            "symbol": token.symbol,
            "from_wallet_id": from_wallet.wallet_id,
            "to_wallet_id": to_wallet.wallet_id,
            "transfer_scope": scope.as_str(),
            "drain_bps": drain_bps,
            "base_drain_fee": base_drain_fee.to_string(),
            "auth_ratio_discount_bps": auth_ratio_discount_bps,
            "protocol_settlement": is_protocol_settlement,
            "amount": amount.to_string(),
            "transport_energy_dimension": if energy_dimension_registered { Some("energy") } else { None },
            "transport_energy_cost": if energy_dimension_registered { transport_energy_cost.to_string() } else { "0".to_string() },
            "transport_energy_payer": if energy_dimension_registered && transport_energy_cost > 0 { Some(from_wallet.wallet_id.clone()) } else { None },
            "compute_amount": compute_amount.to_string(),
            "energy_amount": energy_amount.to_string(),
            "auth_ratio_amount": auth_ratio_amount.to_string(),
            "drain_fee": drain_fee.to_string(),
            "burned_fee": "0",
            "rewarded_fee": drain_fee.to_string(),
            "reward_policy_version": RESOURCE_REWARD_POLICY_VERSION,
            "reward_allocations": reward_allocations,
            "loan_obligation_transfers": loan_obligation_transfers,
            "net_received": net_received.to_string(),
            "from_vector_after": after_from.vector.as_array(),
            "to_vector_after": after_to.vector.as_array(),
            "counterparty_reputation_commitment": counterparty_commitment,
        }),
        before_hash,
        after_hash,
    )?;
    // The drain is redistributed to scoped recipients and the network reserve,
    // not burned. Verify supply only after all credits and this event are staged.
    state.events.push(event.clone());
    if !verify_token_supply_conservation(state, &token.token_id)? {
        return Err(EvechainError::Validation(
            "token supply conservation check failed".to_string(),
        ));
    }
    Ok((after_from, after_to, drain_fee, event))
}

pub fn apply_drain_token(
    state: &mut NetworkLedgerState,
    token_ref: &str,
    wallet_ref: &str,
    amount: u128,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(TokenBalanceRecord, LedgerEvent)> {
    if amount == 0 {
        return Err(EvechainError::Validation(
            "drain amount must be positive".to_string(),
        ));
    }

    // Stage the balance, supply, and event together. Conservation derives the
    // drained amount from TOKEN_DRAIN events, so validate only after the event
    // is present in the staged ledger. Commit the clone only when all checks
    // pass, preserving atomicity on every failure path.
    let mut staged = state.clone();
    let token = verify_token_exists(&staged, token_ref)?.clone();
    let expected_ghost_custody = format!("ghost_custody::{}", token.token_id);
    let drain_wallet_id = if token.ghost
        && token.wallet_id.is_empty()
        && (wallet_ref.trim().is_empty() || wallet_ref == expected_ghost_custody)
    {
        require_participant_scope_at(
            &staged,
            actor_pubkey,
            ParticipationLevel::Network,
            None,
            timestamp_ms,
        )?;
        if actor_pubkey != token.authority_pubkey {
            return Err(EvechainError::Authorization(
                "only token authority may drain parentless ghost token custody".to_string(),
            ));
        }
        expected_ghost_custody.clone()
    } else {
        let wallet = verify_wallet_exists(&staged, wallet_ref)?.clone();
        crate::economy::verify_asset_permission(
            &staged,
            &EconomicAsset::Token(token.token_id.clone()),
            &wallet.wallet_id,
            actor_pubkey,
            WalletPermission::Drain,
            Some(amount),
            timestamp_ms,
        )?;
        wallet.wallet_id
    };

    let key = NetworkLedgerState::balance_key(&token.token_id, &drain_wallet_id);
    let before = staged.balances.get(&key).cloned().ok_or_else(|| {
        EvechainError::InsufficientBalance("wallet balance not found".to_string())
    })?;
    let before_hash = blake3_hex(&canonical_json_bytes(&before)?);

    if drain_wallet_id != expected_ghost_custody {
        crate::economy::authorize_wallet_debit(
            &staged,
            crate::economy::WalletDebitAuthorizationRequest {
                asset: &EconomicAsset::Token(token.token_id.clone()),
                wallet_id: &drain_wallet_id,
                actor_pubkey,
                permission: WalletPermission::Drain,
                amount,
                verified_cosigner_pubkeys: &[],
                timestamp_ms,
            },
        )?;
    }
    let mut after = before.clone();
    after.vector = before.vector.checked_sub_token(amount)?;
    after.updated_at_ms = timestamp_ms;
    after.version = after
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("balance version overflow".to_string()))?;
    staged.balances.insert(key, after.clone());

    let mut updated_token = token;
    updated_token.total_supply =
        updated_token
            .total_supply
            .checked_sub(amount)
            .ok_or_else(|| {
                EvechainError::Validation("token total_supply underflow on drain".to_string())
            })?;
    updated_token.version = updated_token
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("token version overflow".to_string()))?;
    staged
        .tokens
        .insert(updated_token.token_id.clone(), updated_token.clone());

    staged.logical_clock = staged
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (staged.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = staged.latest_event_hash().into_iter().collect();
    let after_hash = blake3_hex(&canonical_json_bytes(&after)?);
    let event = LedgerEvent::build(
        sequence,
        parents,
        &staged.network_id,
        "token_drain",
        &updated_token.token_id,
        "TOKEN_DRAIN",
        actor_pubkey,
        staged.logical_clock,
        timestamp_ms,
        serde_json::json!({
            "token_id": updated_token.token_id,
            "wallet_id": drain_wallet_id,
            "amount": amount.to_string(),
            "vector_after": after.vector.as_array(),
        }),
        before_hash,
        after_hash,
    )?;
    staged.events.push(event.clone());

    if !verify_token_supply_conservation(&staged, &updated_token.token_id)? {
        return Err(EvechainError::Validation(
            "token supply conservation check failed after drain".to_string(),
        ));
    }

    *state = staged;
    Ok((after, event))
}

#[allow(clippy::too_many_arguments)]
pub fn apply_adjust_non_transferable_dimensions(
    state: &mut NetworkLedgerState,
    token_ref: &str,
    wallet_ref: &str,
    new_auth_ratio_au: Option<u128>,
    new_energy: Option<u128>,
    reason: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(TokenBalanceRecord, LedgerEvent)> {
    if new_auth_ratio_au.is_none() && new_energy.is_none() {
        return Err(EvechainError::Validation(
            "must specify new_auth_ratio_au or new_energy".to_string(),
        ));
    }
    if reason.trim().is_empty() {
        return Err(EvechainError::Validation(
            "dimension adjustment reason is required".to_string(),
        ));
    }

    let mut staged = state.clone();
    let token = verify_token_exists(&staged, token_ref)?.clone();
    let expected_ghost_custody = format!("ghost_custody::{}", token.token_id);
    let target_wallet_id = if token.ghost
        && token.wallet_id.is_empty()
        && (wallet_ref.trim().is_empty() || wallet_ref == expected_ghost_custody)
    {
        expected_ghost_custody.clone()
    } else {
        verify_wallet_exists(&staged, wallet_ref)?.wallet_id.clone()
    };

    if actor_pubkey != token.authority_pubkey {
        return Err(EvechainError::Authorization(
            "only token authority may adjust token-scoped vector dimensions".to_string(),
        ));
    }

    let key = NetworkLedgerState::balance_key(&token.token_id, &target_wallet_id);
    let before = staged
        .balances
        .get(&key)
        .cloned()
        .unwrap_or(TokenBalanceRecord {
            token_id: token.token_id.clone(),
            wallet_id: target_wallet_id.clone(),
            vector: TokenVector::zero(),
            updated_at_ms: timestamp_ms,
            version: 0,
        });
    let before_hash = blake3_hex(&canonical_json_bytes(&(&before, &token))?);

    // Token-authority decreases change a holder's actual balance. Require the
    // holder's wallet consent for reductions; increases remain token-authority
    // issuance. Parentless ghost custody remains controlled by its authority.
    if target_wallet_id != expected_ghost_custody {
        let increases_auth_ratio =
            new_auth_ratio_au.is_some_and(|new_value| new_value > before.vector.auth_ratio_au);
        let increases_energy = new_energy.is_some_and(|new_value| new_value > before.vector.energy);
        if increases_auth_ratio || increases_energy {
            crate::economy::verify_wallet_receive_policy(
                &staged,
                &target_wallet_id,
                &token.wallet_id,
                actor_pubkey,
            )?;
        }
        if let Some(new_value) = new_auth_ratio_au {
            if new_value < before.vector.auth_ratio_au {
                crate::economy::verify_asset_permission(
                    &staged,
                    &EconomicAsset::Token(token.token_id.clone()),
                    &target_wallet_id,
                    actor_pubkey,
                    WalletPermission::Send,
                    Some(before.vector.auth_ratio_au - new_value),
                    timestamp_ms,
                )?;
            }
        }
        if let Some(new_value) = new_energy {
            if new_value < before.vector.energy {
                crate::economy::verify_asset_permission(
                    &staged,
                    &EconomicAsset::Token(token.token_id.clone()),
                    &target_wallet_id,
                    actor_pubkey,
                    WalletPermission::Send,
                    Some(before.vector.energy - new_value),
                    timestamp_ms,
                )?;
            }
        }
    }

    let mut after = before.clone();
    let mut updated_token = token.clone();
    if let Some(au) = new_auth_ratio_au {
        let previous = before.vector.auth_ratio_au;
        updated_token.initial_vector.auth_ratio_au = if au >= previous {
            updated_token
                .initial_vector
                .auth_ratio_au
                .checked_add(au - previous)
                .ok_or_else(|| EvechainError::Validation("AuthRatio supply overflow".to_string()))?
        } else {
            updated_token
                .initial_vector
                .auth_ratio_au
                .checked_sub(previous - au)
                .ok_or_else(|| {
                    EvechainError::Validation("AuthRatio supply underflow".to_string())
                })?
        };
        after.vector.auth_ratio_au = au;
    }
    if let Some(en) = new_energy {
        let previous = before.vector.energy;
        updated_token.initial_vector.energy = if en >= previous {
            updated_token
                .initial_vector
                .energy
                .checked_add(en - previous)
                .ok_or_else(|| EvechainError::Validation("Energy supply overflow".to_string()))?
        } else {
            updated_token
                .initial_vector
                .energy
                .checked_sub(previous - en)
                .ok_or_else(|| EvechainError::Validation("Energy supply underflow".to_string()))?
        };
        after.vector.energy = en;
    }
    after.updated_at_ms = timestamp_ms;
    after.version = after
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("balance version overflow".to_string()))?;
    updated_token.version = updated_token
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("token version overflow".to_string()))?;
    staged.balances.insert(key, after.clone());
    staged
        .tokens
        .insert(token.token_id.clone(), updated_token.clone());

    staged.logical_clock = staged
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (staged.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = staged.latest_event_hash().into_iter().collect();
    let after_hash = blake3_hex(&canonical_json_bytes(&(&after, &updated_token))?);
    let event = LedgerEvent::build(
        sequence,
        parents,
        &staged.network_id,
        "token_dimensions",
        &token.token_id,
        "TOKEN_DIMENSIONS_ADJUST",
        actor_pubkey,
        staged.logical_clock,
        timestamp_ms,
        serde_json::json!({
            "token_id": token.token_id,
            "wallet_id": target_wallet_id,
            "reason": reason.trim(),
            "before_vector": before.vector.as_array(),
            "after_vector": after.vector.as_array(),
            "balance": after,
            "token": updated_token,
        }),
        before_hash,
        after_hash,
    )?;
    staged.events.push(event.clone());
    *state = staged;
    Ok((after, event))
}

#[cfg(test)]
mod transfer_vector_approval_tests {
    use super::*;

    fn approval_bytes(amount: TokenVector) -> Vec<u8> {
        canonical_transfer_vector_approval_bytes(
            "test-network",
            "vector-network/2.1.0",
            "token-1",
            "wallet-source",
            "wallet-destination",
            amount,
        )
        .expect("approval payload should be canonical")
    }

    fn wallet_for_authorization_test(
        wallet_id: &str,
        owner_pubkey: &str,
        approval_threshold: u16,
    ) -> WalletEntity {
        WalletEntity {
            wallet_id: wallet_id.to_string(),
            name: wallet_id.to_string(),
            region_id: String::new(),
            space_id: String::new(),
            ghost: false,
            owner_pubkey: owner_pubkey.to_string(),
            authorized_keys: std::collections::BTreeMap::new(),
            approval_threshold,
            receive_policy: WalletReceivePolicy::Open,
            created_at_ms: 0,
            version: 1,
        }
    }

    fn state_with_authorization_test_token(approval_threshold: u16) -> NetworkLedgerState {
        let genesis = crate::state::GenesisConfig::for_profile(
            NetworkProfile::Sandbox,
            "token-authorization-test",
            "Token Authorization Test",
            Vec::new(),
        );
        let mut state = NetworkLedgerState::try_new(&genesis).unwrap();
        state.wallets.insert(
            "wallet-a".to_string(),
            wallet_for_authorization_test("wallet-a", "actor", approval_threshold),
        );
        let vector = TokenVector {
            token: 100,
            compute: 0,
            energy: 10,
            auth_ratio_au: 20,
        };
        state.tokens.insert(
            "token-1".to_string(),
            TokenEntity {
                token_id: "token-1".to_string(),
                name: "Test Token".to_string(),
                symbol: "TST".to_string(),
                wallet_id: "wallet-a".to_string(),
                region_id: String::new(),
                space_id: String::new(),
                ghost: false,
                dimensions: TOKEN_VECTOR_DIMENSIONS,
                schema_version: TOKEN_SCHEMA_VERSION,
                initial_vector: vector,
                total_supply: 100,
                max_supply: 1_000,
                unlimited_supply: false,
                drain_bps: 0,
                purpose: "test".to_string(),
                external_monetary_value: String::new(),
                authority_pubkey: "actor".to_string(),
                created_at_ms: 0,
                version: 1,
            },
        );
        let key = NetworkLedgerState::balance_key("token-1", "wallet-a");
        state.balances.insert(
            key,
            TokenBalanceRecord {
                token_id: "token-1".to_string(),
                wallet_id: "wallet-a".to_string(),
                vector,
                updated_at_ms: 0,
                version: 1,
            },
        );
        state
    }

    #[test]
    fn drain_token_respects_wallet_multisig_threshold() {
        let mut state = state_with_authorization_test_token(2);
        let result = apply_drain_token(&mut state, "token-1", "wallet-a", 10, "actor", 1);

        assert!(matches!(result, Err(EvechainError::Authorization(_))));
        assert_eq!(
            state
                .get_balance("token-1", "wallet-a")
                .unwrap()
                .vector
                .token,
            100
        );
    }

    #[test]
    fn token_authority_cannot_increase_holder_dimensions_when_wallet_is_frozen() {
        let mut state = state_with_authorization_test_token(1);
        state.wallets.get_mut("wallet-a").unwrap().receive_policy = WalletReceivePolicy::Frozen;
        let result = apply_adjust_non_transferable_dimensions(
            &mut state,
            "token-1",
            "wallet-a",
            Some(25),
            None,
            "authority issuance",
            "actor",
            1,
        );

        assert!(matches!(result, Err(EvechainError::Authorization(_))));
        assert_eq!(
            state
                .get_balance("token-1", "wallet-a")
                .unwrap()
                .vector
                .auth_ratio_au,
            20
        );
    }

    #[test]
    fn token_authority_cannot_reduce_holder_dimensions_without_wallet_consent() {
        let mut state = state_with_authorization_test_token(2);
        let result = apply_adjust_non_transferable_dimensions(
            &mut state,
            "token-1",
            "wallet-a",
            Some(5),
            None,
            "authority adjustment",
            "actor",
            1,
        );

        assert!(matches!(result, Err(EvechainError::Authorization(_))));
        assert_eq!(
            state
                .get_balance("token-1", "wallet-a")
                .unwrap()
                .vector
                .auth_ratio_au,
            20
        );
    }

    fn delegated_wallet(max_amount_per_op: u128) -> WalletEntity {
        WalletEntity {
            wallet_id: "wallet-source".to_string(),
            name: "Source".to_string(),
            region_id: String::new(),
            space_id: String::new(),
            ghost: false,
            owner_pubkey: "owner".to_string(),
            authorized_keys: std::collections::BTreeMap::from([(
                "delegate".to_string(),
                WalletKeyBinding {
                    public_key_hex: "delegate".to_string(),
                    role: "spender".to_string(),
                    permissions: vec![WalletPermission::Send],
                    allowed_token_ids: vec!["token-1".to_string()],
                    max_amount_per_op: Some(max_amount_per_op),
                    expires_at_ms: None,
                    revoked: false,
                    revoked_at_ms: None,
                    pop_nonce: None,
                    added_by: "owner".to_string(),
                    added_at_ms: 0,
                },
            )]),
            approval_threshold: 1,
            receive_policy: WalletReceivePolicy::Open,
            created_at_ms: 0,
            version: 1,
        }
    }

    #[test]
    fn delegated_limits_apply_to_each_vector_dimension() {
        let mut state = state_with_authorization_test_token(1);
        let wallet = delegated_wallet(50);
        let wallet_id = wallet.wallet_id.clone();
        state.wallets.insert(wallet_id.clone(), wallet);
        let compute_only = TokenVector::new_four(0, 51, 0, 0);

        let result = verify_vector_transfer_permission(
            &state,
            &wallet_id,
            "delegate",
            WalletPermission::Send,
            "token-1",
            compute_only,
            1,
        );
        assert!(matches!(result, Err(EvechainError::Authorization(_))));
    }

    #[test]
    fn delegated_vector_limits_allow_each_component_within_cap() {
        let mut state = state_with_authorization_test_token(1);
        let wallet = delegated_wallet(50);
        let wallet_id = wallet.wallet_id.clone();
        state.wallets.insert(wallet_id.clone(), wallet);
        let vector = TokenVector::new_four(50, 50, 50, 50);

        verify_vector_transfer_permission(
            &state,
            &wallet_id,
            "delegate",
            WalletPermission::Send,
            "token-1",
            vector,
            1,
        )
        .unwrap();
    }

    #[test]
    fn dimension_adjustment_rolls_back_when_event_clock_overflows() {
        let mut state = state_with_authorization_test_token(1);
        state.logical_clock = u64::MAX;
        let before_balance = state.get_balance("token-1", "wallet-a").unwrap().clone();
        let before_token = state.tokens.get("token-1").unwrap().clone();
        let before_events = state.events.clone();

        let result = apply_adjust_non_transferable_dimensions(
            &mut state,
            "token-1",
            "wallet-a",
            Some(25),
            None,
            "authorized increase",
            "actor",
            1,
        );

        assert!(matches!(result, Err(EvechainError::Validation(_))));
        assert_eq!(
            state.get_balance("token-1", "wallet-a"),
            Some(&before_balance)
        );
        assert_eq!(state.tokens.get("token-1"), Some(&before_token));
        assert_eq!(state.logical_clock, u64::MAX);
        assert_eq!(state.events, before_events);
    }

    #[test]
    fn vector_approval_commits_to_every_dimension() {
        let original = TokenVector {
            token: 10,
            compute: 20,
            energy: 30,
            auth_ratio_au: 40,
        };
        let original_bytes = approval_bytes(original);

        assert_eq!(approval_bytes(original), original_bytes);
        assert_ne!(
            approval_bytes(TokenVector {
                token: 11,
                ..original
            }),
            original_bytes
        );
        assert_ne!(
            approval_bytes(TokenVector {
                compute: 21,
                ..original
            }),
            original_bytes
        );
        assert_ne!(
            approval_bytes(TokenVector {
                energy: 31,
                ..original
            }),
            original_bytes
        );
        assert_ne!(
            approval_bytes(TokenVector {
                auth_ratio_au: 41,
                ..original
            }),
            original_bytes
        );
    }
}
