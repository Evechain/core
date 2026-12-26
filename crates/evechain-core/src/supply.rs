use crate::state::NetworkLedgerState;
use evechain_types::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupplyConservationBreakdown {
    pub token_id: String,
    pub symbol: String,
    pub wallet_balances_total: u128,
    pub escrow_balances_total: u128,
    pub locked_collateral_total: u128,
    #[serde(default)]
    pub locked_positions_total: u128,
    #[serde(default)]
    pub reserved_balances_total: u128,
    pub reserve_balances_total: u128,
    #[serde(default)]
    pub ghost_custody_balances_total: u128,
    pub unknown_account_balances_total: u128,
    pub circulating_and_escrow_total: u128,
    pub recorded_total_supply: u128,
    pub burned_supply: u128,
    pub drained_fees_total: u128,
    #[serde(default)]
    pub rewarded_fees_total: u128,
    pub burned_or_drained_total: u128,
    pub max_supply: u128,
    pub unlimited_supply: bool,
    #[serde(default)]
    pub compute_balances_total: u128,
    #[serde(default)]
    pub energy_balances_total: u128,
    #[serde(default)]
    pub auth_ratio_balances_total: u128,
    #[serde(default)]
    pub recorded_compute_supply: u128,
    #[serde(default)]
    pub recorded_energy_supply: u128,
    #[serde(default)]
    pub recorded_auth_ratio_supply: u128,
    pub verification_status: VerificationStatus,
    pub verification_reason: Option<String>,
    pub conserved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenSupplyAccountBucket {
    Wallet,
    Escrow,
    LoanCollateral,
    LockedPosition,
    Reserved,
    Reserve,
    GhostCustody,
    Unknown,
}

fn classify_token_supply_account(
    wallet_exists: bool,
    account_id: &str,
) -> TokenSupplyAccountBucket {
    if account_id.starts_with("escrow::loan_") {
        TokenSupplyAccountBucket::LoanCollateral
    } else if account_id.starts_with("stake_escrow::")
        || account_id.starts_with("projection_escrow::")
    {
        TokenSupplyAccountBucket::LockedPosition
    } else if account_id.starts_with("resource_market_escrow::") {
        TokenSupplyAccountBucket::Reserved
    } else if account_id.starts_with("escrow::") || account_id.starts_with("insurance_escrow::") {
        TokenSupplyAccountBucket::Escrow
    } else if account_id.starts_with("reserve::") || account_id.starts_with("stake_rewards::") {
        TokenSupplyAccountBucket::Reserve
    } else if account_id.starts_with("ghost_custody::") {
        TokenSupplyAccountBucket::GhostCustody
    } else if wallet_exists {
        TokenSupplyAccountBucket::Wallet
    } else {
        TokenSupplyAccountBucket::Unknown
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceSupplyConservationBreakdown {
    pub dimension_id: String,
    pub kind: ResourceDimensionKind,
    pub wallet_balances_total: u128,
    pub escrow_balances_total: u128,
    #[serde(default)]
    pub locked_positions_total: u128,
    #[serde(default)]
    pub reserved_balances_total: u128,
    pub reserve_balances_total: u128,
    pub ghost_custody_balances_total: u128,
    pub unknown_account_balances_total: u128,
    pub recorded_outstanding_supply: u128,
    pub permanently_consumed_total: u128,
    pub recorded_issued_supply: u128,
    pub max_supply: u128,
    pub conserved: bool,
    pub verification_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResourceSupplyAccountBucket {
    Wallet,
    Escrow,
    LockedPosition,
    Reserved,
    Reserve,
    GhostCustody,
    Unknown,
}

fn classify_resource_supply_account(
    wallet_exists: bool,
    account_id: &str,
) -> ResourceSupplyAccountBucket {
    if account_id.starts_with("stake_escrow::") || account_id.starts_with("projection_escrow::") {
        ResourceSupplyAccountBucket::LockedPosition
    } else if account_id.starts_with("resource_market_escrow::") {
        ResourceSupplyAccountBucket::Reserved
    } else if account_id.starts_with("insurance_escrow::") || account_id.starts_with("escrow::") {
        ResourceSupplyAccountBucket::Escrow
    } else if account_id.starts_with("reserve::") || account_id.starts_with("stake_rewards::") {
        ResourceSupplyAccountBucket::Reserve
    } else if account_id.starts_with("ghost_custody::") {
        ResourceSupplyAccountBucket::GhostCustody
    } else if wallet_exists {
        ResourceSupplyAccountBucket::Wallet
    } else {
        ResourceSupplyAccountBucket::Unknown
    }
}

/// Classifies every resource holding and reconciles the outstanding and
/// lifetime-issued quantities. Locked positions, reservations, escrow and
/// reserves are separate non-spendable locations; consumed units remain in
/// lifetime issuance but are no longer outstanding.
pub fn compute_resource_supply_breakdown(
    state: &NetworkLedgerState,
    dimension_id: &str,
) -> EResult<ResourceSupplyConservationBreakdown> {
    let dimension = state.resource_dimensions.get(dimension_id).ok_or_else(|| {
        EvechainError::NotFound(format!("resource dimension {dimension_id} not found"))
    })?;
    let mut wallet_balances_total = 0u128;
    let mut escrow_balances_total = 0u128;
    let mut locked_positions_total = 0u128;
    let mut reserved_balances_total = 0u128;
    let mut reserve_balances_total = 0u128;
    let mut ghost_custody_balances_total = 0u128;
    let mut unknown_account_balances_total = 0u128;

    for (account_id, balance) in &state.resource_balances {
        if balance.wallet_id != *account_id {
            return Err(EvechainError::Validation(format!(
                "resource balance key {account_id} does not match embedded wallet ID {}",
                balance.wallet_id
            )));
        }
        let amount = balance.vector.get(dimension_id);
        if amount == 0 {
            continue;
        }

        match classify_resource_supply_account(state.wallets.contains_key(account_id), account_id) {
            ResourceSupplyAccountBucket::Wallet => {
                wallet_balances_total =
                    wallet_balances_total.checked_add(amount).ok_or_else(|| {
                        EvechainError::Validation(
                            "resource wallet balance total overflow".to_string(),
                        )
                    })?;
            }
            ResourceSupplyAccountBucket::LockedPosition => {
                locked_positions_total =
                    locked_positions_total.checked_add(amount).ok_or_else(|| {
                        EvechainError::Validation(
                            "resource locked-position total overflow".to_string(),
                        )
                    })?;
            }
            ResourceSupplyAccountBucket::Reserved => {
                reserved_balances_total =
                    reserved_balances_total.checked_add(amount).ok_or_else(|| {
                        EvechainError::Validation("resource reservation total overflow".to_string())
                    })?;
            }
            ResourceSupplyAccountBucket::Escrow => {
                escrow_balances_total =
                    escrow_balances_total.checked_add(amount).ok_or_else(|| {
                        EvechainError::Validation(
                            "resource escrow balance total overflow".to_string(),
                        )
                    })?;
            }
            ResourceSupplyAccountBucket::Reserve => {
                reserve_balances_total =
                    reserve_balances_total.checked_add(amount).ok_or_else(|| {
                        EvechainError::Validation(
                            "resource reserve balance total overflow".to_string(),
                        )
                    })?;
            }
            ResourceSupplyAccountBucket::GhostCustody => {
                ghost_custody_balances_total = ghost_custody_balances_total
                    .checked_add(amount)
                    .ok_or_else(|| {
                        EvechainError::Validation(
                            "resource ghost custody total overflow".to_string(),
                        )
                    })?;
            }
            ResourceSupplyAccountBucket::Unknown => {
                unknown_account_balances_total = unknown_account_balances_total
                    .checked_add(amount)
                    .ok_or_else(|| {
                        EvechainError::Validation(
                            "resource unknown account total overflow".to_string(),
                        )
                    })?;
            }
        }
    }

    let accounted_outstanding = wallet_balances_total
        .checked_add(locked_positions_total)
        .and_then(|value| value.checked_add(reserved_balances_total))
        .and_then(|value| value.checked_add(escrow_balances_total))
        .and_then(|value| value.checked_add(reserve_balances_total))
        .and_then(|value| value.checked_add(ghost_custody_balances_total))
        .and_then(|value| value.checked_add(unknown_account_balances_total))
        .ok_or_else(|| {
            EvechainError::Validation("resource outstanding balance sum overflow".to_string())
        })?;
    let recorded_issued_supply = dimension.total_issued_units()?;

    let mut reasons = Vec::new();
    if accounted_outstanding != dimension.total_supply {
        reasons.push(format!(
            "account balances sum ({accounted_outstanding}) does not equal outstanding supply ({})",
            dimension.total_supply
        ));
    }
    if recorded_issued_supply > dimension.max_supply {
        reasons.push(format!(
            "lifetime issued supply ({recorded_issued_supply}) exceeds max supply ({})",
            dimension.max_supply
        ));
    }
    if unknown_account_balances_total > 0 {
        reasons.push(format!(
            "unclassified resource accounts hold {unknown_account_balances_total} units"
        ));
    }

    let verification_reason = (!reasons.is_empty()).then(|| reasons.join("; "));
    Ok(ResourceSupplyConservationBreakdown {
        dimension_id: dimension.dimension_id.clone(),
        kind: dimension.kind,
        wallet_balances_total,
        escrow_balances_total,
        locked_positions_total,
        reserved_balances_total,
        reserve_balances_total,
        ghost_custody_balances_total,
        unknown_account_balances_total,
        recorded_outstanding_supply: dimension.total_supply,
        permanently_consumed_total: dimension.total_consumed,
        recorded_issued_supply,
        max_supply: dimension.max_supply,
        conserved: verification_reason.is_none(),
        verification_reason,
    })
}

pub fn compute_token_supply_breakdown(
    state: &NetworkLedgerState,
    token_id: &str,
) -> EResult<SupplyConservationBreakdown> {
    let token = state
        .tokens
        .get(token_id)
        .ok_or_else(|| EvechainError::NotFound(format!("token `{token_id}`")))?;

    let mut wallet_balances_total: u128 = 0;
    let mut escrow_balances_total: u128 = 0;
    let mut locked_collateral_total: u128 = 0;
    let mut locked_positions_total: u128 = 0;
    let mut reserved_balances_total: u128 = 0;
    let mut reserve_balances_total: u128 = 0;
    let mut ghost_custody_balances_total: u128 = 0;
    let mut unknown_account_balances_total: u128 = 0;
    let mut compute_balances_total: u128 = 0;
    let mut energy_balances_total: u128 = 0;
    let mut auth_ratio_balances_total: u128 = 0;

    for bal in state.balances.values() {
        if bal.token_id != token_id {
            continue;
        }
        compute_balances_total = compute_balances_total
            .checked_add(bal.vector.compute)
            .ok_or_else(|| EvechainError::Validation("Compute supply sum overflow".to_string()))?;
        energy_balances_total = energy_balances_total
            .checked_add(bal.vector.energy)
            .ok_or_else(|| EvechainError::Validation("Energy supply sum overflow".to_string()))?;
        auth_ratio_balances_total = auth_ratio_balances_total
            .checked_add(bal.vector.auth_ratio_au)
            .ok_or_else(|| {
                EvechainError::Validation("AuthRatio supply sum overflow".to_string())
            })?;
        match classify_token_supply_account(
            state.wallets.contains_key(&bal.wallet_id),
            &bal.wallet_id,
        ) {
            TokenSupplyAccountBucket::LoanCollateral => {
                locked_collateral_total = locked_collateral_total
                    .checked_add(bal.vector.token)
                    .ok_or_else(|| {
                        EvechainError::Validation(
                            "locked collateral supply sum overflow".to_string(),
                        )
                    })?;
            }
            TokenSupplyAccountBucket::LockedPosition => {
                locked_positions_total = locked_positions_total
                    .checked_add(bal.vector.token)
                    .ok_or_else(|| {
                        EvechainError::Validation("locked position supply sum overflow".to_string())
                    })?;
            }
            TokenSupplyAccountBucket::Reserved => {
                reserved_balances_total = reserved_balances_total
                    .checked_add(bal.vector.token)
                    .ok_or_else(|| {
                        EvechainError::Validation(
                            "reserved balance supply sum overflow".to_string(),
                        )
                    })?;
            }
            TokenSupplyAccountBucket::Escrow => {
                escrow_balances_total = escrow_balances_total
                    .checked_add(bal.vector.token)
                    .ok_or_else(|| {
                        EvechainError::Validation("escrow supply sum overflow".to_string())
                    })?;
            }
            TokenSupplyAccountBucket::Reserve => {
                reserve_balances_total = reserve_balances_total
                    .checked_add(bal.vector.token)
                    .ok_or_else(|| {
                        EvechainError::Validation("reserve supply sum overflow".to_string())
                    })?;
            }
            TokenSupplyAccountBucket::GhostCustody => {
                ghost_custody_balances_total = ghost_custody_balances_total
                    .checked_add(bal.vector.token)
                    .ok_or_else(|| {
                        EvechainError::Validation("ghost custody supply sum overflow".to_string())
                    })?;
            }
            TokenSupplyAccountBucket::Wallet => {
                wallet_balances_total = wallet_balances_total
                    .checked_add(bal.vector.token)
                    .ok_or_else(|| {
                        EvechainError::Validation("wallet supply sum overflow".to_string())
                    })?;
            }
            TokenSupplyAccountBucket::Unknown => {
                unknown_account_balances_total = unknown_account_balances_total
                    .checked_add(bal.vector.token)
                    .ok_or_else(|| {
                        EvechainError::Validation("unknown balance supply sum overflow".to_string())
                    })?;
            }
        }
    }

    let circulating_and_escrow_total = wallet_balances_total
        .checked_add(escrow_balances_total)
        .and_then(|v| v.checked_add(locked_collateral_total))
        .and_then(|v| v.checked_add(locked_positions_total))
        .and_then(|v| v.checked_add(reserved_balances_total))
        .and_then(|v| v.checked_add(reserve_balances_total))
        .and_then(|v| v.checked_add(ghost_custody_balances_total))
        .and_then(|v| v.checked_add(unknown_account_balances_total))
        .ok_or_else(|| EvechainError::Validation("total supply sum overflow".to_string()))?;

    let mut burned_supply: u128 = 0;
    let mut drained_fees_total: u128 = 0;
    let mut rewarded_fees_total: u128 = 0;
    for ev in &state.events {
        if ev.payload.get("token_id").and_then(|v| v.as_str()) != Some(token_id) {
            continue;
        }
        match ev.operation.as_str() {
            "TOKEN_TRANSFER" => {
                if let Some(fee_str) = ev.payload.get("drain_fee").and_then(|v| v.as_str()) {
                    let fee: u128 = fee_str.parse().map_err(|e| {
                        EvechainError::Validation(format!(
                            "invalid drain_fee `{fee_str}` in event `{}`: {e}",
                            ev.event_id
                        ))
                    })?;
                    drained_fees_total = drained_fees_total.checked_add(fee).ok_or_else(|| {
                        EvechainError::Validation("drained fees overflow".to_string())
                    })?;
                }
                // Older events burned the whole drain. New events carry an
                // explicit burned_fee and rewarded_fee split.
                let burned_fee = match ev.payload.get("burned_fee").and_then(|v| v.as_str()) {
                    Some(raw) => raw.parse::<u128>().map_err(|error| {
                        EvechainError::Validation(format!(
                            "invalid burned_fee `{raw}` in event `{}`: {error}",
                            ev.event_id
                        ))
                    })?,
                    None => ev
                        .payload
                        .get("drain_fee")
                        .and_then(|v| v.as_str())
                        .unwrap_or("0")
                        .parse::<u128>()
                        .map_err(|error| {
                            EvechainError::Validation(format!(
                                "invalid legacy drain_fee in event `{}`: {error}",
                                ev.event_id
                            ))
                        })?,
                };
                let rewarded_fee = ev
                    .payload
                    .get("rewarded_fee")
                    .and_then(|v| v.as_str())
                    .unwrap_or("0")
                    .parse::<u128>()
                    .map_err(|error| {
                        EvechainError::Validation(format!(
                            "invalid rewarded_fee in event `{}`: {error}",
                            ev.event_id
                        ))
                    })?;
                if burned_fee.checked_add(rewarded_fee)
                    != ev
                        .payload
                        .get("drain_fee")
                        .and_then(|v| v.as_str())
                        .unwrap_or("0")
                        .parse::<u128>()
                        .ok()
                {
                    return Err(EvechainError::Validation(format!(
                        "transfer fee split does not reconcile in event `{}`",
                        ev.event_id
                    )));
                }
                rewarded_fees_total =
                    rewarded_fees_total
                        .checked_add(rewarded_fee)
                        .ok_or_else(|| {
                            EvechainError::Validation("rewarded fees overflow".to_string())
                        })?;
                // Keep gross drains visible; rewarded fees are subtracted from
                // the net supply reduction when the final breakdown is built.
            }
            "TOKEN_DRAIN" => {
                let amt_str = ev
                    .payload
                    .get("amount")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| {
                        EvechainError::Validation(format!(
                            "missing amount in TOKEN_DRAIN event `{}`",
                            ev.event_id
                        ))
                    })?;
                let amt: u128 = amt_str.parse().map_err(|e| {
                    EvechainError::Validation(format!(
                        "invalid amount `{amt_str}` in TOKEN_DRAIN event `{}`: {e}",
                        ev.event_id
                    ))
                })?;
                drained_fees_total = drained_fees_total.checked_add(amt).ok_or_else(|| {
                    EvechainError::Validation("drained fees overflow".to_string())
                })?;
            }
            "TOKEN_BURN" => {
                let amt_str = ev
                    .payload
                    .get("amount")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| {
                        EvechainError::Validation(format!(
                            "missing amount in TOKEN_BURN event `{}`",
                            ev.event_id
                        ))
                    })?;
                let amt: u128 = amt_str.parse().map_err(|e| {
                    EvechainError::Validation(format!(
                        "invalid amount `{amt_str}` in TOKEN_BURN event `{}`: {e}",
                        ev.event_id
                    ))
                })?;
                burned_supply = burned_supply.checked_add(amt).ok_or_else(|| {
                    EvechainError::Validation("burned supply overflow".to_string())
                })?;
            }
            _ => {}
        }
    }

    let burned_or_drained_total = burned_supply
        .checked_add(drained_fees_total)
        .ok_or_else(|| EvechainError::Validation("burned_or_drained_total overflow".to_string()))?
        .checked_sub(rewarded_fees_total)
        .ok_or_else(|| {
            EvechainError::Validation(
                "rewarded fees exceed gross burned and drained amounts".to_string(),
            )
        })?;

    let supply_reduction = token.initial_vector.token.checked_sub(token.total_supply);
    let cap_ok = token.unlimited_supply || token.total_supply <= token.max_supply;

    let (verification_status, verification_reason) = if circulating_and_escrow_total
        != token.total_supply
    {
        (
            VerificationStatus::Invalid,
            Some(format!(
                "account balances sum ({circulating_and_escrow_total}) != recorded total_supply ({})",
                token.total_supply
            )),
        )
    } else if !cap_ok {
        (
            VerificationStatus::Invalid,
            Some(format!(
                "recorded total_supply ({}) exceeds max_supply ({})",
                token.total_supply, token.max_supply
            )),
        )
    } else if supply_reduction != Some(burned_or_drained_total) {
        (
            VerificationStatus::Invalid,
            Some(format!(
                "supply delta from initial ({}) does not match burned ({burned_supply}) + drained ({drained_fees_total})",
                token.initial_vector.token
            )),
        )
    } else if compute_balances_total != token.initial_vector.compute
        || energy_balances_total != token.initial_vector.energy
        || auth_ratio_balances_total != token.initial_vector.auth_ratio_au
    {
        (
            VerificationStatus::Invalid,
            Some(format!(
                "transferable vector supply mismatch: Compute {compute_balances_total}/{}; Energy {energy_balances_total}/{}; AuthRatio {auth_ratio_balances_total}/{}",
                token.initial_vector.compute,
                token.initial_vector.energy,
                token.initial_vector.auth_ratio_au
            )),
        )
    } else if unknown_account_balances_total > 0 {
        (
            VerificationStatus::Unverified,
            Some(format!(
                "unknown or unsupported account categories hold {unknown_account_balances_total} units"
            )),
        )
    } else {
        (VerificationStatus::Verified, None)
    };

    let conserved = verification_status == VerificationStatus::Verified;

    Ok(SupplyConservationBreakdown {
        token_id: token.token_id.clone(),
        symbol: token.symbol.clone(),
        wallet_balances_total,
        escrow_balances_total,
        locked_collateral_total,
        locked_positions_total,
        reserved_balances_total,
        reserve_balances_total,
        ghost_custody_balances_total,
        unknown_account_balances_total,
        circulating_and_escrow_total,
        recorded_total_supply: token.total_supply,
        burned_supply,
        drained_fees_total,
        rewarded_fees_total,
        burned_or_drained_total,
        max_supply: token.max_supply,
        unlimited_supply: token.unlimited_supply,
        compute_balances_total,
        energy_balances_total,
        auth_ratio_balances_total,
        recorded_compute_supply: token.initial_vector.compute,
        recorded_energy_supply: token.initial_vector.energy,
        recorded_auth_ratio_supply: token.initial_vector.auth_ratio_au,
        verification_status,
        verification_reason,
        conserved,
    })
}

pub fn verify_token_supply_conservation(
    state: &NetworkLedgerState,
    token_id: &str,
) -> EResult<bool> {
    Ok(compute_token_supply_breakdown(state, token_id)?.conserved)
}

/// Verifies every registered economic asset at once. This is the commit-boundary
/// invariant: token balances include user, reserve and escrow accounts, while
/// shared resources include wallet and escrow balances plus permanently
/// consumed units. A caller must fail the entire transition if any asset fails.
pub fn verify_all_economic_supply_conservation(state: &NetworkLedgerState) -> EResult<()> {
    for token_id in state.tokens.keys() {
        if !verify_token_supply_conservation(state, token_id)? {
            return Err(EvechainError::Validation(format!(
                "token supply conservation failed for {token_id}"
            )));
        }
    }
    for dimension_id in state.resource_dimensions.keys() {
        if !crate::economy::verify_resource_supply_conservation(state, dimension_id)? {
            return Err(EvechainError::Validation(format!(
                "resource supply conservation failed for {dimension_id}"
            )));
        }
    }
    if state.protocol_version == evechain_types::PROTOCOL_VERSION {
        crate::loans::verify_loan_obligation_invariants(state)?;
    }
    Ok(())
}

#[cfg(test)]
mod token_supply_account_classification_tests {
    use super::*;

    #[test]
    fn every_committed_token_account_family_has_a_supply_bucket() {
        assert_eq!(
            classify_token_supply_account(true, "wallet-1"),
            TokenSupplyAccountBucket::Wallet
        );
        for escrow in ["escrow::contract::contract-1", "insurance_escrow::pool-1"] {
            assert_eq!(
                classify_token_supply_account(false, escrow),
                TokenSupplyAccountBucket::Escrow,
                "{escrow}"
            );
        }
        for locked in ["stake_escrow::stake-1", "projection_escrow::projection-1"] {
            assert_eq!(
                classify_token_supply_account(false, locked),
                TokenSupplyAccountBucket::LockedPosition,
                "{locked}"
            );
        }
        assert_eq!(
            classify_token_supply_account(false, "resource_market_escrow::order-1"),
            TokenSupplyAccountBucket::Reserved
        );
        assert_eq!(
            classify_token_supply_account(false, "escrow::loan_1"),
            TokenSupplyAccountBucket::LoanCollateral
        );
        assert_eq!(
            classify_token_supply_account(false, "reserve::network-rewards::token-1"),
            TokenSupplyAccountBucket::Reserve
        );
        assert_eq!(
            classify_token_supply_account(false, "stake_rewards::TOKEN::token-1::Safe"),
            TokenSupplyAccountBucket::Reserve
        );
        assert_eq!(
            classify_token_supply_account(false, "ghost_custody::wallet-1"),
            TokenSupplyAccountBucket::GhostCustody
        );
        assert_eq!(
            classify_token_supply_account(false, "unclassified-account"),
            TokenSupplyAccountBucket::Unknown
        );
    }
}

#[cfg(test)]
mod resource_supply_accounting_tests {
    use super::*;
    use crate::state::{GenesisConfig, NetworkLedgerState};
    use evechain_types::{
        DrainPolicy, NetworkProfile, ResourceDimension, ResourceDimensionKind, ResourceVector,
        ResourceVectorBalance, VectorEconomyAction, WalletEntity, WalletReceivePolicy,
    };
    use std::collections::BTreeMap;

    fn state_with_resource_supply(
        wallet_balance: u128,
        escrow_balance: u128,
        consumed: u128,
    ) -> NetworkLedgerState {
        let genesis = GenesisConfig::for_profile(
            NetworkProfile::Sandbox,
            "resource-supply-accounting-test",
            "Resource Supply Accounting Test",
            Vec::new(),
        )
        .with_drain_policy(
            DrainPolicy::new(
                ScopeDrainRate::ConfiguredBps(0),
                ScopeDrainRate::ConfiguredBps(0),
                ScopeDrainRate::ConfiguredBps(0),
                ScopeDrainRate::ConfiguredBps(0),
            )
            .unwrap(),
        );
        let mut state = NetworkLedgerState::try_new(&genesis).unwrap();
        state.wallets.insert(
            "issuer".to_string(),
            WalletEntity {
                wallet_id: "issuer".to_string(),
                name: "issuer".to_string(),
                region_id: String::new(),
                space_id: String::new(),
                ghost: false,
                owner_pubkey: "issuer-owner".to_string(),
                authorized_keys: BTreeMap::new(),
                approval_threshold: 1,
                receive_policy: WalletReceivePolicy::Open,
                created_at_ms: 0,
                version: 1,
            },
        );
        let outstanding = wallet_balance.checked_add(escrow_balance).unwrap();
        state.resource_dimensions.insert(
            "energy".to_string(),
            ResourceDimension {
                dimension_id: "energy".to_string(),
                kind: ResourceDimensionKind::Energy,
                issuer_wallet_id: "issuer".to_string(),
                max_supply: 100,
                total_supply: outstanding,
                total_consumed: consumed,
                unit_value_base: 1,
                market_price_base: None,
                market_price_updated_at_ms: None,
                transferable: true,
                created_at_ms: 0,
                created_by: "issuer-owner".to_string(),
                version: 1,
            },
        );
        state.resource_balances.insert(
            "issuer".to_string(),
            ResourceVectorBalance {
                wallet_id: "issuer".to_string(),
                vector: ResourceVector::new_four(0, 0, wallet_balance, 0),
                updated_at_ms: 0,
                version: 1,
            },
        );
        if escrow_balance > 0 {
            state.resource_balances.insert(
                "stake_escrow::stake-1".to_string(),
                ResourceVectorBalance {
                    wallet_id: "stake_escrow::stake-1".to_string(),
                    vector: ResourceVector::new_four(0, 0, escrow_balance, 0),
                    updated_at_ms: 0,
                    version: 1,
                },
            );
        }
        state
    }

    #[test]
    fn resource_supply_breakdown_accounts_for_wallet_escrow_and_consumption() {
        let state = state_with_resource_supply(5, 80, 15);
        let report = compute_resource_supply_breakdown(&state, "energy").unwrap();
        assert_eq!(report.wallet_balances_total, 5);
        assert_eq!(report.escrow_balances_total, 0);
        assert_eq!(report.locked_positions_total, 80);
        assert_eq!(report.reserved_balances_total, 0);
        assert_eq!(report.reserve_balances_total, 0);
        assert_eq!(report.unknown_account_balances_total, 0);
        assert_eq!(report.recorded_outstanding_supply, 85);
        assert_eq!(report.permanently_consumed_total, 15);
        assert_eq!(report.recorded_issued_supply, 100);
        assert!(report.conserved, "{:?}", report.verification_reason);
    }

    #[test]
    fn resource_supply_breakdown_reports_locked_reserved_escrow_and_reserve_separately() {
        let mut state = state_with_resource_supply(5, 10, 15);
        for (account_id, amount) in [
            ("resource_market_escrow::order-1", 20u128),
            ("insurance_escrow::pool-1", 30u128),
            ("reserve::resource-drain::energy", 15u128),
            ("ghost_custody::wallet-ghost", 5u128),
        ] {
            state.resource_balances.insert(
                account_id.to_string(),
                ResourceVectorBalance {
                    wallet_id: account_id.to_string(),
                    vector: ResourceVector::new_four(0, 0, amount, 0),
                    updated_at_ms: 1,
                    version: 1,
                },
            );
        }
        let dimension = state.resource_dimensions.get_mut("energy").unwrap();
        dimension.total_supply = 85;
        let report = compute_resource_supply_breakdown(&state, "energy").unwrap();

        assert_eq!(report.wallet_balances_total, 5);
        assert_eq!(report.locked_positions_total, 10);
        assert_eq!(report.reserved_balances_total, 20);
        assert_eq!(report.escrow_balances_total, 30);
        assert_eq!(report.reserve_balances_total, 15);
        assert_eq!(report.ghost_custody_balances_total, 5);
        assert_eq!(report.unknown_account_balances_total, 0);
        assert_eq!(report.recorded_outstanding_supply, 85);
        assert_eq!(report.recorded_issued_supply, 100);
        assert!(report.conserved, "{:?}", report.verification_reason);
    }

    #[test]
    fn resource_issuance_cap_cannot_be_reopened_by_consumption() {
        let mut state = state_with_resource_supply(5, 80, 15);
        let before = state.clone();
        let result = crate::economy::apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::IssueResource {
                dimension_id: "energy".to_string(),
                to_wallet_id: "issuer".to_string(),
                amount: 1,
            },
            "issuer-owner",
            10,
        );
        assert!(matches!(result, Err(EvechainError::Validation(_))));
        assert_eq!(state, before);
        assert!(
            compute_resource_supply_breakdown(&state, "energy")
                .unwrap()
                .conserved
        );
    }

    #[test]
    fn token_and_resource_supply_namespaces_do_not_cross_count_legacy_vector_coordinates() {
        let mut state = state_with_resource_supply(40, 0, 0);
        let legacy_vector = TokenVector::new_four(100, 7, 8, 9);
        state.tokens.insert(
            "token-a".to_string(),
            TokenEntity {
                token_id: "token-a".to_string(),
                name: "Token A".to_string(),
                symbol: "TKA".to_string(),
                wallet_id: "issuer".to_string(),
                region_id: String::new(),
                space_id: String::new(),
                ghost: false,
                dimensions: TOKEN_VECTOR_DIMENSIONS,
                schema_version: TOKEN_SCHEMA_VERSION,
                initial_vector: legacy_vector,
                total_supply: 100,
                max_supply: 1_000,
                unlimited_supply: false,
                drain_bps: 0,
                purpose: "supply namespace regression".to_string(),
                external_monetary_value: String::new(),
                authority_pubkey: "issuer-owner".to_string(),
                created_at_ms: 0,
                version: 1,
            },
        );
        state.balances.insert(
            NetworkLedgerState::balance_key("token-a", "issuer"),
            TokenBalanceRecord {
                token_id: "token-a".to_string(),
                wallet_id: "issuer".to_string(),
                vector: legacy_vector,
                updated_at_ms: 1,
                version: 1,
            },
        );

        let token_report = compute_token_supply_breakdown(&state, "token-a").unwrap();
        assert_eq!(token_report.wallet_balances_total, 100);
        assert_eq!(token_report.compute_balances_total, 7);
        assert_eq!(token_report.energy_balances_total, 8);
        assert_eq!(token_report.auth_ratio_balances_total, 9);
        assert!(
            token_report.conserved,
            "{:?}",
            token_report.verification_reason
        );

        let resource_report = compute_resource_supply_breakdown(&state, "energy").unwrap();
        assert_eq!(resource_report.wallet_balances_total, 40);
        assert_eq!(resource_report.recorded_outstanding_supply, 40);
        assert!(
            resource_report.conserved,
            "{:?}",
            resource_report.verification_reason
        );

        // The legacy eight Energy units belong to token-a's historical vector;
        // the forty shared Energy units belong to the wallet resource ledger.
        // Neither balance store is allowed to count the other's units.
        verify_all_economic_supply_conservation(&state).unwrap();
    }

    #[test]
    fn unclassified_resource_accounts_fail_supply_verification() {
        let mut state = state_with_resource_supply(19, 0, 0);
        state.resource_balances.insert(
            "unclassified::account".to_string(),
            ResourceVectorBalance {
                wallet_id: "unclassified::account".to_string(),
                vector: ResourceVector::new_four(0, 0, 1, 0),
                updated_at_ms: 1,
                version: 1,
            },
        );
        let report = compute_resource_supply_breakdown(&state, "energy").unwrap();
        assert_eq!(report.wallet_balances_total, 19);
        assert_eq!(report.unknown_account_balances_total, 1);
        assert!(!report.conserved);
        assert!(report
            .verification_reason
            .as_deref()
            .is_some_and(|reason| { reason.contains("unclassified resource accounts") }));

        let before_issue = state.clone();
        let attempted_issue = crate::economy::apply_vector_economy_action(
            &mut state,
            &VectorEconomyAction::IssueResource {
                dimension_id: "energy".to_string(),
                to_wallet_id: "issuer".to_string(),
                amount: 1,
            },
            "issuer-owner",
            2,
        );
        assert!(attempted_issue.is_err());
        assert_eq!(state, before_issue);
    }
}
