use crate::hierarchy::{verify_region_exists, verify_wallet_exists};
use crate::identity::require_participant_scope_at;
use crate::state::NetworkLedgerState;
use evechain_types::*;
use std::collections::BTreeMap;

/// Builds the canonical public balance projection for one wallet address.
/// Per-token holdings are keyed by TokenId; the native numeraire and shared
/// Compute/Energy/AuthRatio resources are read from the wallet-level resource
/// ledger. Legacy token-attached vector coordinates are returned separately so
/// clients cannot accidentally count them as shared resource balances.
pub fn compute_wallet_account_snapshot(
    state: &NetworkLedgerState,
    wallet_ref: &str,
    valuation_time_ms: u64,
) -> EResult<WalletAccountSnapshot> {
    let wallet = verify_wallet_exists(state, wallet_ref)?;
    let resource_balance = state.resource_balances.get(&wallet.wallet_id);
    let mut token_balances = BTreeMap::new();
    let mut token_balance_version = 0u64;

    for token in state.tokens.values() {
        if let Some(balance) = state.get_balance(&token.token_id, &wallet.wallet_id) {
            token_balance_version = token_balance_version.max(balance.version);
            token_balances.insert(
                token.token_id.clone(),
                WalletTokenHolding {
                    token_id: token.token_id.clone(),
                    symbol: token.symbol.clone(),
                    amount: balance.vector.get("token").to_string(),
                    legacy_token_components: BTreeMap::from([
                        (
                            "compute".to_string(),
                            balance.vector.get("compute").to_string(),
                        ),
                        (
                            "energy".to_string(),
                            balance.vector.get("energy").to_string(),
                        ),
                        (
                            "authratio".to_string(),
                            balance.vector.get("authratio").to_string(),
                        ),
                    ]),
                },
            );
        }
    }

    let shared_resources = resource_balance
        .map(|balance| {
            BTreeMap::from([
                (
                    "compute".to_string(),
                    balance.vector.get("compute").to_string(),
                ),
                (
                    "energy".to_string(),
                    balance.vector.get("energy").to_string(),
                ),
                (
                    "authratio".to_string(),
                    balance.vector.get("authratio").to_string(),
                ),
            ])
        })
        .unwrap_or_else(|| {
            BTreeMap::from([
                ("compute".to_string(), "0".to_string()),
                ("energy".to_string(), "0".to_string()),
                ("authratio".to_string(), "0".to_string()),
            ])
        });

    let mut locked_positions = Vec::<WalletLockedPosition>::new();
    for stake in state.stakes.values().filter(|stake| {
        stake.wallet_id == wallet.wallet_id
            && matches!(stake.status, StakeStatus::Active | StakeStatus::Unstaking)
            && stake.amount > 0
    }) {
        locked_positions.push(WalletLockedPosition {
            kind: "STAKE".to_string(),
            position_id: stake.stake_id.clone(),
            asset_id: match &stake.asset {
                EconomicAsset::Token(id) => format!("TOKEN:{id}"),
                EconomicAsset::Resource(id) => format!("RESOURCE:{id}"),
            },
            amount: stake.amount.to_string(),
            status: format!("{:?}", stake.status).to_ascii_uppercase(),
        });
    }

    for projection in state.projections.values().filter(|projection| {
        projection.wallet_id == wallet.wallet_id
            && projection.status == ProjectionStatus::Active
            && projection.principal > 0
    }) {
        locked_positions.push(WalletLockedPosition {
            kind: "PROJECTION_ESCROW".to_string(),
            position_id: projection.projection_id.clone(),
            asset_id: match &projection.asset {
                EconomicAsset::Token(id) => format!("TOKEN:{id}"),
                EconomicAsset::Resource(id) => format!("RESOURCE:{id}"),
            },
            amount: projection.principal.to_string(),
            status: "ACTIVE".to_string(),
        });
    }

    for loan in state
        .loans
        .values()
        .filter(|loan| loan.borrower_wallet_id == wallet.wallet_id && loan.collateral_locked > 0)
    {
        let collateral_token = if loan.collateral_token_id.is_empty() {
            &loan.token_id
        } else {
            &loan.collateral_token_id
        };
        locked_positions.push(WalletLockedPosition {
            kind: "LOAN_COLLATERAL".to_string(),
            position_id: loan.loan_id.clone(),
            asset_id: format!("TOKEN:{collateral_token}"),
            amount: loan.collateral_locked.to_string(),
            status: format!("{:?}", loan.status).to_ascii_uppercase(),
        });
    }

    for order in state.resource_market_orders.values().filter(|order| {
        order.wallet_id == wallet.wallet_id && order.status == ResourceMarketOrderStatus::Open
    }) {
        let (asset_id, reserved_amount) = match order.side {
            ResourceMarketSide::Sell => (
                format!("RESOURCE:{}", order.dimension_id),
                order.remaining_amount,
            ),
            ResourceMarketSide::Buy => (
                format!("RESOURCE:{}", order.quote_dimension_id),
                order
                    .remaining_amount
                    .checked_mul(order.limit_price_base)
                    .ok_or_else(|| {
                        EvechainError::Validation(format!(
                            "market reserve overflow in wallet snapshot for order {}",
                            order.order_id
                        ))
                    })?,
            ),
        };
        if reserved_amount > 0 {
            locked_positions.push(WalletLockedPosition {
                kind: "MARKET_ORDER_ESCROW".to_string(),
                position_id: order.order_id.clone(),
                asset_id,
                amount: reserved_amount.to_string(),
                status: "OPEN".to_string(),
            });
        }
    }

    for pool in state.insurance_pools.values() {
        if let Some(amount) = pool.provider_contributions.get(&wallet.wallet_id) {
            if *amount > 0 {
                locked_positions.push(WalletLockedPosition {
                    kind: "INSURANCE_PROVIDER_CAPITAL".to_string(),
                    position_id: pool.pool_id.clone(),
                    asset_id: match &pool.asset {
                        EconomicAsset::Token(id) => format!("TOKEN:{id}"),
                        EconomicAsset::Resource(id) => format!("RESOURCE:{id}"),
                    },
                    amount: amount.to_string(),
                    status: "COMMITTED".to_string(),
                });
            }
        }
    }
    locked_positions.sort_by(|left, right| {
        (&left.kind, &left.position_id).cmp(&(&right.kind, &right.position_id))
    });

    let loan_obligations = state
        .loan_obligations
        .values()
        .filter_map(|tag| {
            let held_amount = tag.holdings.get(&wallet.wallet_id).copied().unwrap_or(0);
            let borrower_unbacked = if tag.borrower_wallet_id == wallet.wallet_id {
                tag.unbacked_amount
            } else {
                0
            };
            (tag.status == LoanObligationStatus::Active
                && (held_amount > 0 || borrower_unbacked > 0))
                .then(|| WalletLoanObligation {
                    loan_id: tag.loan_id.clone(),
                    token_id: tag.token_id.clone(),
                    held_amount: held_amount.to_string(),
                    total_outstanding: tag.outstanding_amount.to_string(),
                    unbacked_amount: if tag.borrower_wallet_id == wallet.wallet_id {
                        tag.unbacked_amount.to_string()
                    } else {
                        "0".to_string()
                    },
                    due_at_ms: tag.due_at_ms,
                    status: tag.status,
                })
        })
        .collect::<Vec<_>>();

    Ok(WalletAccountSnapshot {
        wallet_id: wallet.wallet_id.clone(),
        token_balances,
        native_token_balance: resource_balance
            .map(|balance| balance.vector.get("token").to_string())
            .unwrap_or_else(|| "0".to_string()),
        shared_resources,
        locked_positions,
        loan_obligations,
        valuation_time_ms,
        token_balance_version,
        resource_balance_version: resource_balance.map(|balance| balance.version).unwrap_or(0),
        resource_updated_at_ms: resource_balance
            .map(|balance| balance.updated_at_ms)
            .unwrap_or(0),
    })
}

// The explicit parameters mirror the canonical signed payload fields.
#[allow(clippy::too_many_arguments)]
pub fn canonical_wallet_pop_bytes(
    network_id: &str,
    wallet_id: &str,
    participant_identity: &str,
    authorized_pubkey: &str,
    purpose: &str,
    nonce: &str,
    expires_at_ms: Option<u64>,
    protocol_version: &str,
) -> EResult<Vec<u8>> {
    let obj = serde_json::json!({
        "authorized_pubkey": authorized_pubkey,
        "expires_at_ms": expires_at_ms,
        "network_id": network_id,
        "nonce": nonce,
        "participant_identity": participant_identity,
        "protocol_version": protocol_version,
        "purpose": purpose,
        "wallet_id": wallet_id,
    });
    canonical_json_bytes(&obj)
}

#[allow(clippy::too_many_arguments)]
pub fn apply_create_wallet(
    state: &mut NetworkLedgerState,
    region_ref: &str,
    name: &str,
    ghost: bool,
    approval_threshold: Option<u16>,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(WalletEntity, LedgerEvent)> {
    let (parent_region_id, parent_space_id, parent_label, id_seed) =
        if ghost && region_ref.trim().is_empty() {
            require_participant_scope_at(
                state,
                actor_pubkey,
                ParticipationLevel::Network,
                None,
                timestamp_ms,
            )?;
            (
                String::new(),
                String::new(),
                "NETWORK".to_string(),
                "__network_ghost__".to_string(),
            )
        } else {
            let parent_region = verify_region_exists(state, region_ref)?.clone();
            let is_region_creator = parent_region.creator_pubkey == actor_pubkey
                && require_participant_scope_at(
                    state,
                    actor_pubkey,
                    ParticipationLevel::Network,
                    None,
                    timestamp_ms,
                )
                .is_ok();
            if !is_region_creator {
                require_participant_scope_at(
                    state,
                    actor_pubkey,
                    ParticipationLevel::Wallet,
                    Some(&parent_region.region_id),
                    timestamp_ms,
                )?;
            }

            if parent_region.visibility == Visibility::Private
                && parent_region.creator_pubkey != actor_pubkey
            {
                return Err(EvechainError::Authorization(format!(
                    "cannot create wallet in private region `{}`",
                    parent_region.name
                )));
            }
            let r_id = parent_region.region_id.clone();
            (
                parent_region.region_id,
                parent_region.space_id,
                parent_region.name,
                r_id,
            )
        };

    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(EvechainError::Validation(
            "wallet name cannot be empty".to_string(),
        ));
    }

    let threshold = approval_threshold.unwrap_or(1);
    if threshold == 0 {
        return Err(EvechainError::Validation(
            "wallet approval_threshold must be >= 1".to_string(),
        ));
    }

    let wallet_id = derive_named_wallet_id(&id_seed, clean_name, actor_pubkey);
    if state.wallets.contains_key(&wallet_id)
        || state
            .wallets
            .values()
            .any(|w| w.region_id == parent_region_id && w.name.eq_ignore_ascii_case(clean_name))
    {
        return Err(EvechainError::AlreadyExists(format!(
            "wallet `{clean_name}` already exists in `{parent_label}`",
        )));
    }

    let mut authorized_keys = BTreeMap::new();
    authorized_keys.insert(
        actor_pubkey.to_string(),
        WalletKeyBinding {
            public_key_hex: actor_pubkey.to_string(),
            role: "owner".to_string(),
            permissions: WalletPermission::for_role("owner"),
            allowed_token_ids: Vec::new(),
            max_amount_per_op: None,
            expires_at_ms: None,
            revoked: false,
            revoked_at_ms: None,
            pop_nonce: None,
            added_by: actor_pubkey.to_string(),
            added_at_ms: timestamp_ms,
        },
    );

    let wallet = WalletEntity {
        wallet_id: wallet_id.clone(),
        name: clean_name.to_string(),
        region_id: parent_region_id,
        space_id: parent_space_id,
        ghost,
        owner_pubkey: actor_pubkey.to_string(),
        authorized_keys,
        approval_threshold: threshold,
        receive_policy: WalletReceivePolicy::Open,
        created_at_ms: timestamp_ms,
        version: 1,
    };

    state.wallets.insert(wallet_id.clone(), wallet.clone());
    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let after_hash = blake3_hex(&canonical_json_bytes(&wallet)?);
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "wallet",
        &wallet_id,
        if ghost {
            "GHOST_WALLET_CREATE"
        } else {
            "WALLET_CREATE"
        },
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        serde_json::to_value(&wallet).map_err(|e| EvechainError::Serialization(e.to_string()))?,
        "",
        after_hash,
    )?;
    state.events.push(event.clone());
    Ok((wallet, event))
}

#[allow(clippy::too_many_arguments)]
pub fn apply_authorize_wallet_key(
    state: &mut NetworkLedgerState,
    wallet_ref: &str,
    new_pubkey: &str,
    role: &str,
    permissions: &[String],
    allowed_token_ids: &[String],
    max_amount_per_op: Option<u128>,
    expires_at_ms: Option<u64>,
    pop_nonce: Option<&str>,
    pop_signature: Option<&str>,
    participant_identity: Option<&str>,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(WalletEntity, LedgerEvent)> {
    let mut wallet = verify_wallet_exists(state, wallet_ref)?.clone();
    // The owner must be able to enroll the first additional signer on a
    // newly created multisig wallet. Wallet creation records the owner in
    // authorized_keys, so distinguish that bootstrap binding from an
    // additional active signer.
    crate::authorization::authorize_wallet_request(
        state,
        crate::authorization::WalletAuthorizationRequest::Permission {
            wallet_id: &wallet.wallet_id,
            actor_pubkey,
            permission: WalletPermission::ManageKeys,
            asset_scope_id: None,
            amount: None,
            timestamp_ms,
        },
    )?;
    let has_active_additional_signer =
        wallet.authorized_keys.iter().any(|(public_key, binding)| {
            public_key != &wallet.owner_pubkey && binding.is_active_at(timestamp_ms)
        });
    if wallet.approval_threshold > 1 && has_active_additional_signer {
        return Err(EvechainError::Authorization(format!(
            "wallet {} requires {} approvals; additional key administration needs wallet co-signatures",
            wallet.wallet_id, wallet.approval_threshold
        )));
    }

    let clean_pk = new_pubkey.trim();
    let pk_bytes = hex::decode(clean_pk).map_err(|_| {
        EvechainError::Validation("authorized key must be 32-byte hex Ed25519 pubkey".to_string())
    })?;
    if pk_bytes.len() != 32 {
        return Err(EvechainError::Validation(
            "authorized key must be 32 bytes".to_string(),
        ));
    }

    if let Some(exp) = expires_at_ms {
        if timestamp_ms >= exp {
            return Err(EvechainError::Validation(
                "authorized key expires_at_ms must be in the future".to_string(),
            ));
        }
    }

    // Proof of Possession (PoP) signature by the newly added key over domain-separated payload
    let nonce = pop_nonce
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            EvechainError::Authorization(
                "wallet key authorization requires a non-empty pop_nonce".to_string(),
            )
        })?;
    let sig = pop_signature
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            EvechainError::Authorization(
                "wallet key authorization requires a proof-of-possession signature (pop_signature)"
                    .to_string(),
            )
        })?;

    let nonce_key = format!("{}::{clean_pk}::{nonce}", wallet.wallet_id);
    if state.used_wallet_pop_nonces.contains(&nonce_key) {
        return Err(EvechainError::ReplayRejected(format!(
            "wallet PoP nonce `{nonce}` has already been consumed"
        )));
    }

    let p_ident = participant_identity
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| derive_participant_id(actor_pubkey));

    let pop_bytes = canonical_wallet_pop_bytes(
        &state.network_id,
        &wallet.wallet_id,
        &p_ident,
        clean_pk,
        "wallet_key_authorization",
        nonce,
        expires_at_ms,
        &state.protocol_version,
    )?;
    verify_ed25519(clean_pk, &pop_bytes, sig)?;

    let clean_role = if role.trim().is_empty() {
        "signer"
    } else {
        role.trim()
    };
    let resolved_perms = if !permissions.is_empty() {
        let mut parsed = Vec::with_capacity(permissions.len());
        for p in permissions {
            let perm = WalletPermission::parse(p).ok_or_else(|| {
                EvechainError::Validation(format!("unknown wallet permission `{p}`"))
            })?;
            parsed.push(perm);
        }
        parsed
    } else {
        let by_role = WalletPermission::for_role(clean_role);
        if by_role.is_empty() {
            return Err(EvechainError::Validation(format!(
                "unknown wallet role `{clean_role}` with no explicit permissions"
            )));
        }
        by_role
    };

    let before_hash = blake3_hex(&canonical_json_bytes(&wallet)?);
    state.used_wallet_pop_nonces.insert(nonce_key);
    wallet.authorized_keys.insert(
        clean_pk.to_string(),
        WalletKeyBinding {
            public_key_hex: clean_pk.to_string(),
            role: clean_role.to_string(),
            permissions: resolved_perms,
            allowed_token_ids: allowed_token_ids.to_vec(),
            max_amount_per_op,
            expires_at_ms,
            revoked: false,
            revoked_at_ms: None,
            pop_nonce: Some(nonce.to_string()),
            added_by: actor_pubkey.to_string(),
            added_at_ms: timestamp_ms,
        },
    );
    wallet.version = wallet
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("wallet version overflow".to_string()))?;
    state
        .wallets
        .insert(wallet.wallet_id.clone(), wallet.clone());

    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let after_hash = blake3_hex(&canonical_json_bytes(&wallet)?);
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "wallet",
        &wallet.wallet_id,
        "WALLET_KEY_AUTHORIZE",
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        serde_json::to_value(&wallet).map_err(|e| EvechainError::Serialization(e.to_string()))?,
        before_hash,
        after_hash,
    )?;
    state.events.push(event.clone());
    Ok((wallet, event))
}

pub fn apply_revoke_wallet_key(
    state: &mut NetworkLedgerState,
    wallet_ref: &str,
    target_pubkey: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(WalletEntity, LedgerEvent)> {
    let mut wallet = verify_wallet_exists(state, wallet_ref)?.clone();
    // Key revocation is a containment/recovery operation: it only removes
    // authority and must remain available when a compromised signer cannot
    // provide the wallet's normal approval threshold. The actor still needs
    // ManageKeys, but this operation has no wallet-cosignature field and must
    // not use the economic-action threshold guard.
    crate::authorization::authorize_wallet_request(
        state,
        crate::authorization::WalletAuthorizationRequest::Permission {
            wallet_id: &wallet.wallet_id,
            actor_pubkey,
            permission: WalletPermission::ManageKeys,
            asset_scope_id: None,
            amount: None,
            timestamp_ms,
        },
    )?;

    let clean_target = target_pubkey.trim();
    if clean_target == wallet.owner_pubkey {
        return Err(EvechainError::Authorization(
            "cannot revoke owner key directly; use key rotation".to_string(),
        ));
    }
    let binding = wallet
        .authorized_keys
        .get_mut(clean_target)
        .ok_or_else(|| {
            EvechainError::NotFound(format!(
                "key `{clean_target}` is not bound on wallet `{}`",
                wallet.wallet_id
            ))
        })?;
    if binding.revoked {
        return Err(EvechainError::Validation(format!(
            "key `{clean_target}` is already revoked"
        )));
    }

    let before_hash = blake3_hex(&canonical_json_bytes(&wallet)?);
    if let Some(b) = wallet.authorized_keys.get_mut(clean_target) {
        b.revoked = true;
        b.revoked_at_ms = Some(timestamp_ms);
    }
    wallet.version = wallet
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("wallet version overflow".to_string()))?;
    state
        .wallets
        .insert(wallet.wallet_id.clone(), wallet.clone());

    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let after_hash = blake3_hex(&canonical_json_bytes(&wallet)?);
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "wallet",
        &wallet.wallet_id,
        "WALLET_KEY_REVOKE",
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        serde_json::to_value(&wallet).map_err(|e| EvechainError::Serialization(e.to_string()))?,
        before_hash,
        after_hash,
    )?;
    state.events.push(event.clone());
    Ok((wallet, event))
}

#[allow(clippy::too_many_arguments)]
pub fn apply_rotate_wallet_key(
    state: &mut NetworkLedgerState,
    wallet_ref: &str,
    old_pubkey: &str,
    new_pubkey: &str,
    role_override: Option<&str>,
    pop_nonce: Option<&str>,
    pop_signature: Option<&str>,
    participant_identity: Option<&str>,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(WalletEntity, LedgerEvent)> {
    let mut wallet = verify_wallet_exists(state, wallet_ref)?.clone();
    crate::economy::verify_wallet_permission(
        state,
        &wallet.wallet_id,
        actor_pubkey,
        WalletPermission::ManageKeys,
        None,
        None,
        timestamp_ms,
    )?;

    let clean_old = old_pubkey.trim();
    let clean_new = new_pubkey.trim();
    if clean_old == clean_new {
        return Err(EvechainError::Validation(
            "old_pubkey and new_pubkey must differ".to_string(),
        ));
    }
    let pk_bytes = hex::decode(clean_new).map_err(|_| {
        EvechainError::Validation("new_pubkey must be 32-byte hex Ed25519 pubkey".to_string())
    })?;
    if pk_bytes.len() != 32 {
        return Err(EvechainError::Validation(
            "new_pubkey must be 32 bytes".to_string(),
        ));
    }

    if clean_old == wallet.owner_pubkey && actor_pubkey != wallet.owner_pubkey {
        return Err(EvechainError::Authorization(
            "only current wallet owner can rotate the owner key".to_string(),
        ));
    }

    let old_binding = wallet
        .authorized_keys
        .get(clean_old)
        .cloned()
        .ok_or_else(|| {
            EvechainError::NotFound(format!("old key `{clean_old}` not found on wallet"))
        })?;
    if old_binding.revoked {
        return Err(EvechainError::Authorization(format!(
            "cannot rotate already revoked key `{clean_old}`"
        )));
    }

    let nonce = pop_nonce
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            EvechainError::Authorization(
                "wallet key rotation requires a non-empty pop_nonce".to_string(),
            )
        })?;
    let sig = pop_signature
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            EvechainError::Authorization(
                "wallet key rotation requires pop_signature by new_pubkey".to_string(),
            )
        })?;
    let nonce_key = format!("{}::{clean_new}::{nonce}", wallet.wallet_id);
    if state.used_wallet_pop_nonces.contains(&nonce_key) {
        return Err(EvechainError::ReplayRejected(format!(
            "wallet PoP nonce `{nonce}` has already been consumed"
        )));
    }

    let p_ident = participant_identity
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| derive_participant_id(actor_pubkey));

    let pop_bytes = canonical_wallet_pop_bytes(
        &state.network_id,
        &wallet.wallet_id,
        &p_ident,
        clean_new,
        "wallet_key_rotation",
        nonce,
        old_binding.expires_at_ms,
        &state.protocol_version,
    )?;
    verify_ed25519(clean_new, &pop_bytes, sig)?;

    let before_hash = blake3_hex(&canonical_json_bytes(&wallet)?);
    state.used_wallet_pop_nonces.insert(nonce_key);

    if let Some(prev) = wallet.authorized_keys.get_mut(clean_old) {
        prev.revoked = true;
        prev.revoked_at_ms = Some(timestamp_ms);
    }

    let new_role = role_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&old_binding.role)
        .to_string();
    let new_perms = if new_role == old_binding.role {
        old_binding.effective_permissions()
    } else {
        let p = WalletPermission::for_role(&new_role);
        if p.is_empty() {
            old_binding.effective_permissions()
        } else {
            p
        }
    };

    if clean_old == wallet.owner_pubkey {
        wallet.owner_pubkey = clean_new.to_string();
    }

    wallet.authorized_keys.insert(
        clean_new.to_string(),
        WalletKeyBinding {
            public_key_hex: clean_new.to_string(),
            role: new_role,
            permissions: new_perms,
            allowed_token_ids: old_binding.allowed_token_ids,
            max_amount_per_op: old_binding.max_amount_per_op,
            expires_at_ms: old_binding.expires_at_ms,
            revoked: false,
            revoked_at_ms: None,
            pop_nonce: Some(nonce.to_string()),
            added_by: actor_pubkey.to_string(),
            added_at_ms: timestamp_ms,
        },
    );
    wallet.version = wallet
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("wallet version overflow".to_string()))?;
    state
        .wallets
        .insert(wallet.wallet_id.clone(), wallet.clone());

    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let after_hash = blake3_hex(&canonical_json_bytes(&wallet)?);
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "wallet",
        &wallet.wallet_id,
        "WALLET_KEY_ROTATE",
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        serde_json::to_value(&wallet).map_err(|e| EvechainError::Serialization(e.to_string()))?,
        before_hash,
        after_hash,
    )?;
    state.events.push(event.clone());
    Ok((wallet, event))
}

pub fn apply_update_wallet_receive_policy(
    state: &mut NetworkLedgerState,
    wallet_ref: &str,
    mode: &str,
    allowed_senders: &[String],
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(WalletEntity, LedgerEvent)> {
    let mut wallet = verify_wallet_exists(state, wallet_ref)?.clone();
    crate::economy::verify_wallet_permission(
        state,
        &wallet.wallet_id,
        actor_pubkey,
        WalletPermission::ManageKeys,
        None,
        None,
        timestamp_ms,
    )?;

    let norm_mode = mode.trim().to_ascii_uppercase();
    let new_policy = match norm_mode.as_str() {
        "OPEN" => WalletReceivePolicy::Open,
        "FROZEN" => WalletReceivePolicy::Frozen,
        "RESTRICTED" => {
            let mut set = std::collections::BTreeSet::new();
            for s in allowed_senders {
                let clean = s.trim();
                if !clean.is_empty() {
                    set.insert(clean.to_string());
                }
            }
            if set.is_empty() {
                return Err(EvechainError::Validation(
                    "RESTRICTED wallet receive policy requires at least one allowed sender"
                        .to_string(),
                ));
            }
            WalletReceivePolicy::Restricted {
                allowed_senders: set,
            }
        }
        other => {
            return Err(EvechainError::Validation(format!(
                "unsupported wallet receive policy mode `{other}` (expected OPEN, RESTRICTED, or FROZEN)"
            )));
        }
    };

    let before_hash = blake3_hex(&canonical_json_bytes(&wallet)?);
    wallet.receive_policy = new_policy;
    wallet.version = wallet
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("wallet version overflow".to_string()))?;
    state
        .wallets
        .insert(wallet.wallet_id.clone(), wallet.clone());

    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let after_hash = blake3_hex(&canonical_json_bytes(&wallet)?);
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "wallet",
        &wallet.wallet_id,
        "WALLET_RECEIVE_POLICY_UPDATE",
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        serde_json::to_value(&wallet).map_err(|e| EvechainError::Serialization(e.to_string()))?,
        before_hash,
        after_hash,
    )?;
    state.events.push(event.clone());
    Ok((wallet, event))
}

#[cfg(test)]
mod wallet_account_snapshot_tests {
    use super::*;

    fn empty_state() -> NetworkLedgerState {
        let genesis = crate::state::GenesisConfig::for_profile(
            NetworkProfile::Sandbox,
            "wallet-account-snapshot-test",
            "Wallet Account Snapshot Test",
            Vec::new(),
        );
        NetworkLedgerState::try_new(&genesis).unwrap()
    }

    fn token(token_id: &str, symbol: &str) -> TokenEntity {
        TokenEntity {
            token_id: token_id.to_string(),
            name: symbol.to_string(),
            symbol: symbol.to_string(),
            wallet_id: "wallet-one".to_string(),
            region_id: String::new(),
            space_id: String::new(),
            ghost: false,
            dimensions: TOKEN_VECTOR_DIMENSIONS,
            schema_version: TOKEN_SCHEMA_VERSION,
            initial_vector: TokenVector::zero(),
            total_supply: 0,
            max_supply: 1_000_000,
            unlimited_supply: false,
            drain_bps: 0,
            purpose: "wallet-account-test".to_string(),
            external_monetary_value: String::new(),
            authority_pubkey: "wallet-owner".to_string(),
            created_at_ms: 0,
            version: 1,
        }
    }

    #[test]
    fn wallet_snapshot_separates_free_balances_locked_positions_and_obligations() {
        let mut state = empty_state();
        state.wallets.insert(
            "wallet-one".to_string(),
            WalletEntity {
                wallet_id: "wallet-one".to_string(),
                name: "Wallet One".to_string(),
                region_id: String::new(),
                space_id: String::new(),
                ghost: false,
                owner_pubkey: "wallet-owner".to_string(),
                authorized_keys: BTreeMap::new(),
                approval_threshold: 1,
                receive_policy: WalletReceivePolicy::Open,
                created_at_ms: 0,
                version: 1,
            },
        );
        state
            .tokens
            .insert("token-a".to_string(), token("token-a", "AAA"));
        state.balances.insert(
            NetworkLedgerState::balance_key("token-a", "wallet-one"),
            TokenBalanceRecord {
                token_id: "token-a".to_string(),
                wallet_id: "wallet-one".to_string(),
                vector: TokenVector::new_four(100, 0, 0, 0),
                updated_at_ms: 1,
                version: 1,
            },
        );
        state.stakes.insert(
            "stake-one".to_string(),
            StakePosition {
                stake_id: "stake-one".to_string(),
                wallet_id: "wallet-one".to_string(),
                asset: EconomicAsset::Resource("compute".to_string()),
                amount: 12,
                risk_class: StakeRiskClass::Safe,
                created_at_ms: 1,
                lock_duration_ms: 10,
                unlock_at_ms: 11,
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
        state.projections.insert(
            "projection-one".to_string(),
            ProjectionPosition {
                projection_id: "projection-one".to_string(),
                wallet_id: "wallet-one".to_string(),
                asset: EconomicAsset::Token("token-a".to_string()),
                principal: 25,
                payout_wallet_id: "wallet-payout".to_string(),
                payout_mandate: ProjectionPayoutMandate::default(),
                created_at_ms: 1,
                settlement_after_ms: 100,
                max_loss_bps: 1_000,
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
        state.resource_market_orders.insert(
            "market-order-one".to_string(),
            ResourceMarketOrder {
                order_id: "market-order-one".to_string(),
                dimension_id: "compute".to_string(),
                quote_dimension_id: "token".to_string(),
                wallet_id: "wallet-one".to_string(),
                side: ResourceMarketSide::Buy,
                original_amount: 2,
                remaining_amount: 2,
                limit_price_base: 3,
                escrow_wallet_id: "resource_market_escrow::market-order-one".to_string(),
                created_at_ms: 1,
                expires_at_ms: 100,
                status: ResourceMarketOrderStatus::Open,
                version: 1,
            },
        );
        state.loan_obligations.insert(
            "loan-one".to_string(),
            LoanObligationTag {
                loan_id: "loan-one".to_string(),
                token_id: "token-a".to_string(),
                borrower_wallet_id: "wallet-borrower".to_string(),
                outstanding_amount: 30,
                unbacked_amount: 0,
                holdings: BTreeMap::from([("wallet-one".to_string(), 10)]),
                due_at_ms: Some(500),
                status: LoanObligationStatus::Active,
                created_at_ms: 1,
                version: 1,
            },
        );

        let account = compute_wallet_account_snapshot(&state, "wallet-one", 10).unwrap();
        assert_eq!(account.token_balances["token-a"].amount, "100");
        assert_eq!(account.locked_positions.len(), 3);
        assert!(account.locked_positions.iter().any(|position| {
            position.kind == "STAKE"
                && position.position_id == "stake-one"
                && position.asset_id == "RESOURCE:compute"
                && position.amount == "12"
        }));
        assert!(account.locked_positions.iter().any(|position| {
            position.kind == "PROJECTION_ESCROW"
                && position.position_id == "projection-one"
                && position.asset_id == "TOKEN:token-a"
                && position.amount == "25"
        }));
        assert!(account.locked_positions.iter().any(|position| {
            position.kind == "MARKET_ORDER_ESCROW"
                && position.position_id == "market-order-one"
                && position.asset_id == "RESOURCE:token"
                && position.amount == "6"
        }));
        assert_eq!(account.loan_obligations.len(), 1);
        assert_eq!(account.loan_obligations[0].held_amount, "10");
        assert_eq!(account.loan_obligations[0].total_outstanding, "30");
        // Locked positions and loan tags are annotations; liquid balances
        // remain unchanged and must not be subtracted twice by API clients.
        assert_eq!(account.token_balances["token-a"].amount, "100");
    }

    #[test]
    fn one_wallet_holds_multiple_tokens_and_one_shared_resource_vector() {
        let mut state = empty_state();
        state.wallets.insert(
            "wallet-one".to_string(),
            WalletEntity {
                wallet_id: "wallet-one".to_string(),
                name: "Wallet One".to_string(),
                region_id: String::new(),
                space_id: String::new(),
                ghost: false,
                owner_pubkey: "wallet-owner".to_string(),
                authorized_keys: BTreeMap::new(),
                approval_threshold: 1,
                receive_policy: WalletReceivePolicy::Open,
                created_at_ms: 0,
                version: 1,
            },
        );
        state
            .tokens
            .insert("token-a".to_string(), token("token-a", "AAA"));
        state
            .tokens
            .insert("token-b".to_string(), token("token-b", "BBB"));
        state.balances.insert(
            NetworkLedgerState::balance_key("token-a", "wallet-one"),
            TokenBalanceRecord {
                token_id: "token-a".to_string(),
                wallet_id: "wallet-one".to_string(),
                vector: TokenVector::new_four(125, 7, 3, 2),
                updated_at_ms: 10,
                version: 2,
            },
        );
        state.balances.insert(
            NetworkLedgerState::balance_key("token-b", "wallet-one"),
            TokenBalanceRecord {
                token_id: "token-b".to_string(),
                wallet_id: "wallet-one".to_string(),
                vector: TokenVector::new_four(900, 0, 0, 0),
                updated_at_ms: 11,
                version: 3,
            },
        );
        state.resource_balances.insert(
            "wallet-one".to_string(),
            ResourceVectorBalance {
                wallet_id: "wallet-one".to_string(),
                vector: ResourceVector::new_four(50, 40, 30, 20),
                updated_at_ms: 12,
                version: 4,
            },
        );

        let account = compute_wallet_account_snapshot(&state, "wallet-one", 13).unwrap();
        assert_eq!(account.wallet_id, "wallet-one");
        assert_eq!(account.token_balances.len(), 2);
        assert_eq!(account.token_balances["token-a"].symbol, "AAA");
        assert_eq!(account.token_balances["token-a"].amount, "125");
        assert_eq!(
            account.token_balances["token-a"]
                .legacy_token_components
                .get("compute"),
            Some(&"7".to_string())
        );
        assert_eq!(account.token_balances["token-b"].amount, "900");
        assert_eq!(account.native_token_balance, "50");
        assert_eq!(
            account.shared_resources.get("compute"),
            Some(&"40".to_string())
        );
        assert_eq!(
            account.shared_resources.get("energy"),
            Some(&"30".to_string())
        );
        assert_eq!(
            account.shared_resources.get("authratio"),
            Some(&"20".to_string())
        );
        assert_eq!(account.token_balance_version, 3);
        assert_eq!(account.resource_balance_version, 4);
        assert_eq!(account.resource_updated_at_ms, 12);
        assert_eq!(account.valuation_time_ms, 13);

        // Per-token legacy coordinates are not included in shared-resource
        // totals: a client can account for both namespaces without double count.
        assert_eq!(
            account.shared_resources.get("compute"),
            Some(&"40".to_string())
        );
        assert_ne!(
            account.token_balances["token-a"]
                .legacy_token_components
                .get("compute"),
            account.shared_resources.get("compute")
        );
    }
}
