use crate::economy::{move_asset, verify_asset_permission};
use crate::hierarchy::{verify_token_exists, verify_wallet_exists};
use crate::state::NetworkLedgerState;
use crate::supply::verify_token_supply_conservation;
use crate::token::apply_protocol_settlement_transfer;
use evechain_types::*;
use std::collections::BTreeMap;

pub fn loan_escrow_wallet_id(loan_id: &str) -> String {
    format!("escrow::{loan_id}")
}

fn verify_loan_interaction(
    state: &NetworkLedgerState,
    wallet_id: &str,
    token_id: &str,
    actor_pubkey: &str,
    amount: Option<u128>,
    timestamp_ms: u64,
) -> EResult<()> {
    verify_asset_permission(
        state,
        &EconomicAsset::Token(token_id.to_string()),
        wallet_id,
        actor_pubkey,
        WalletPermission::LoanInteract,
        amount,
        timestamp_ms,
    )
}

pub fn move_loan_escrow_balance(
    state: &mut NetworkLedgerState,
    token_id: &str,
    from_id: &str,
    to_id: &str,
    amount: u128,
    timestamp_ms: u64,
) -> EResult<()> {
    if amount == 0 {
        return Ok(());
    }
    move_asset(
        state,
        &EconomicAsset::Token(token_id.to_string()),
        from_id,
        to_id,
        amount,
        timestamp_ms,
    )
}

const AUTH_RATIO_WINDOW_MS: u64 = 90 * 24 * 60 * 60 * 1_000;
pub const WALLET_REPUTATION_WINDOW_MS: u64 = AUTH_RATIO_WINDOW_MS;
const COUNTERPARTY_RISK_MIN_CONFIDENCE_BPS: u16 = 500;
const COUNTERPARTY_RISK_SCORE_THRESHOLD_BPS: u16 = 5_000;
const COUNTERPARTY_RISK_MAX_PENALTY_BPS: u128 = 100;
const COUNTERPARTY_RISK_WINDOW_CAP_BPS: u128 = 1_000;
/// Token-denominated or market-valued transfers below this notional do not
/// manufacture positive reputation activity or counterparty breadth.
const AUTH_RATIO_MIN_ACTIVITY_NOTIONAL_BASE: u128 = 100;

/// Full weight at creation, then linear fixed-point decay to zero across 90 days.
fn auth_ratio_decay_weight_bps(now_ms: u64, evidence_ms: u64) -> u128 {
    if evidence_ms > now_ms {
        return 0;
    }
    let age_ms = now_ms - evidence_ms;
    if age_ms >= AUTH_RATIO_WINDOW_MS {
        return 0;
    }
    ((AUTH_RATIO_WINDOW_MS - age_ms) as u128 * 10_000) / AUTH_RATIO_WINDOW_MS as u128
}

/// Converts summed evidence weights into bounded score points.
fn auth_ratio_weighted_points(weight_sum_bps: u128, points: u128, cap: u128) -> u128 {
    weight_sum_bps
        .saturating_mul(points)
        .checked_div(10_000)
        .unwrap_or(u128::MAX)
        .min(cap)
}

/// Weights an amount without multiplying the full amount by the basis-point scale.
fn auth_ratio_weighted_amount(amount: u128, weight_bps: u128) -> EResult<u128> {
    let whole = amount / 10_000;
    let remainder = amount % 10_000;
    whole
        .checked_mul(weight_bps)
        .and_then(|value| {
            remainder
                .checked_mul(weight_bps)
                .and_then(|fraction| value.checked_add(fraction / 10_000))
        })
        .ok_or_else(|| EvechainError::Validation("AuthRatio weighted amount overflow".to_string()))
}

fn parse_payload_amount(payload: &serde_json::Value, key: &str) -> u128 {
    payload
        .get(key)
        .and_then(|value| value.as_str())
        .and_then(|value| value.parse::<u128>().ok())
        .or_else(|| {
            payload
                .get(key)
                .and_then(|value| value.as_u64())
                .map(u128::from)
        })
        .or_else(|| {
            payload
                .get(key)
                .filter(|value| value.is_number())
                .and_then(|value| value.to_string().parse::<u128>().ok())
        })
        .unwrap_or(0)
}

fn parse_event_amount(event: &LedgerEvent, key: &str) -> u128 {
    parse_payload_amount(&event.payload, key)
}

#[derive(Debug, Clone, Copy, Default)]
struct ReputationEvidenceAdjustment {
    negative_penalty_bps: u128,
    positive_recovery_bps: u128,
    confidence_bps: u128,
    negative_incident_count: u32,
    adjudicated_count: u32,
    appealed_count: u32,
    corrected_count: u32,
}

fn wallet_reputation_evidence_adjustment(
    state: &NetworkLedgerState,
    owner_pubkey: &str,
    timestamp_ms: u64,
) -> ReputationEvidenceAdjustment {
    let cutoff = timestamp_ms.saturating_sub(AUTH_RATIO_WINDOW_MS);
    let mut adjustment = ReputationEvidenceAdjustment::default();
    let mut seen_sources = std::collections::BTreeSet::new();
    let mut confidence_weight_bps = 0u128;

    for evidence in state.wallet_reputation_evidence.values() {
        let Some(evidence_wallet) = state.wallets.get(&evidence.wallet_id) else {
            continue;
        };
        if evidence_wallet.owner_pubkey != owner_pubkey
            || evidence.source_timestamp_ms < cutoff
            || evidence.source_timestamp_ms > timestamp_ms
            || evidence.recorded_at_ms > timestamp_ms
            || !seen_sources.insert((evidence.kind, evidence.source_event_id.as_str()))
        {
            continue;
        }

        adjustment.adjudicated_count = adjustment.adjudicated_count.saturating_add(1);
        if evidence.appeal.is_some() {
            adjustment.appealed_count = adjustment.appealed_count.saturating_add(1);
        }
        if evidence.status == WalletReputationEvidenceStatus::Corrected {
            adjustment.corrected_count = adjustment.corrected_count.saturating_add(1);
            continue;
        }

        let decay = auth_ratio_decay_weight_bps(timestamp_ms, evidence.source_timestamp_ms);
        if decay == 0 {
            continue;
        }
        let evidence_confidence = evidence.kind.confidence_bps() as u128;
        let confidence_weight = decay.saturating_mul(evidence_confidence) / 10_000;
        confidence_weight_bps = confidence_weight_bps.saturating_add(confidence_weight);
        if evidence.kind.is_negative() {
            adjustment.negative_incident_count =
                adjustment.negative_incident_count.saturating_add(1);
            adjustment.negative_penalty_bps = adjustment.negative_penalty_bps.saturating_add(
                (evidence.kind.negative_penalty_bps() as u128)
                    .saturating_mul(evidence_confidence)
                    .saturating_mul(decay)
                    / 100_000_000,
            );
        } else {
            adjustment.positive_recovery_bps = adjustment.positive_recovery_bps.saturating_add(
                (evidence.kind.positive_recovery_bps() as u128)
                    .saturating_mul(evidence_confidence)
                    .saturating_mul(decay)
                    / 100_000_000,
            );
        }
    }

    adjustment.negative_penalty_bps = adjustment.negative_penalty_bps.min(8_000);
    adjustment.positive_recovery_bps = adjustment.positive_recovery_bps.min(2_000);
    adjustment.confidence_bps = auth_ratio_weighted_points(confidence_weight_bps, 250, 2_500);
    adjustment
}

pub fn compute_wallet_auth_ratio_score_confidence(
    state: &NetworkLedgerState,
    wallet_ref: &str,
    timestamp_ms: u64,
) -> EResult<(u16, u16)> {
    let wallet = verify_wallet_exists(state, wallet_ref)?;
    let mut wallet_score = 10_000u16;
    let mut confidence_sum = 0u128;
    let mut contributing_profiles = 0u128;

    for token in state.tokens.values() {
        let profile =
            compute_auth_ratio_profile(state, &wallet.wallet_id, &token.token_id, timestamp_ms)?;
        wallet_score = wallet_score.min(profile.score_bps);
        if profile.confidence_bps > 0 {
            confidence_sum = confidence_sum
                .checked_add(profile.confidence_bps as u128)
                .ok_or_else(|| {
                    EvechainError::Validation(
                        "global AuthRatio confidence aggregation overflow".to_string(),
                    )
                })?;
            contributing_profiles = contributing_profiles.checked_add(1).ok_or_else(|| {
                EvechainError::Validation("global AuthRatio profile count overflow".to_string())
            })?;
        }
    }

    if contributing_profiles == 0 {
        let adjustment =
            wallet_reputation_evidence_adjustment(state, &wallet.owner_pubkey, timestamp_ms);
        let score = 10_000u128
            .saturating_sub(adjustment.negative_penalty_bps)
            .saturating_add(adjustment.positive_recovery_bps)
            .min(10_000);
        return Ok((score as u16, adjustment.confidence_bps as u16));
    }
    let confidence = confidence_sum / contributing_profiles;
    Ok((wallet_score, confidence.min(10_000) as u16))
}

/// Returns the wallet-wide reputation view used by public APIs and economic
/// policy. Each token profile is evaluated independently; the wallet score is
/// the weakest token profile, while confidence is averaged only across profiles
/// that actually contain evidence. This prevents adding empty token accounts
/// from improving a wallet's reputation.
pub fn compute_wallet_reputation_snapshot(
    state: &NetworkLedgerState,
    wallet_ref: &str,
    timestamp_ms: u64,
) -> EResult<WalletReputationSnapshot> {
    let wallet = verify_wallet_exists(state, wallet_ref)?;
    let (score_bps, confidence_bps) =
        compute_wallet_auth_ratio_score_confidence(state, &wallet.wallet_id, timestamp_ms)?;

    let mut profile_count = 0u32;
    let mut active_days_90d = 0u32;
    let mut distinct_operations_90d = 0u32;
    let mut independent_counterparties_90d = 0u32;
    let mut successful_repayment_count = 0u32;
    let mut default_count = 0u32;
    let mut early_unstake_count = 0u32;
    let mut successful_projection_count = 0u32;
    let mut failed_projection_count = 0u32;
    let evidence_adjustment =
        wallet_reputation_evidence_adjustment(state, &wallet.owner_pubkey, timestamp_ms);
    let mut security_incident_count = 0u32;
    let mut security_penalty_bps = evidence_adjustment.negative_penalty_bps as u16;
    let mut score_breakdown = BTreeMap::<String, u16>::from([
        (
            "adjudicated_security_penalty".to_string(),
            evidence_adjustment.negative_penalty_bps as u16,
        ),
        (
            "verified_recovery".to_string(),
            evidence_adjustment.positive_recovery_bps as u16,
        ),
    ]);

    for token in state.tokens.values() {
        let profile =
            compute_auth_ratio_profile(state, &wallet.wallet_id, &token.token_id, timestamp_ms)?;
        profile_count = profile_count.saturating_add(1);
        active_days_90d = active_days_90d.max(profile.active_days_90d);
        distinct_operations_90d = distinct_operations_90d.max(profile.distinct_operations_90d);
        independent_counterparties_90d =
            independent_counterparties_90d.max(profile.external_counterparties_90d);
        successful_repayment_count =
            successful_repayment_count.saturating_add(profile.successful_repayment_count);
        default_count = default_count.saturating_add(profile.default_count);
        early_unstake_count = early_unstake_count.max(profile.early_unstake_count);
        successful_projection_count =
            successful_projection_count.max(profile.successful_projection_count);
        failed_projection_count = failed_projection_count.max(profile.failed_projection_count);
        security_incident_count = security_incident_count.max(profile.security_incident_count);
        security_penalty_bps = security_penalty_bps.max(profile.security_penalty_bps);

        for (component, score) in profile.score_breakdown {
            score_breakdown
                .entry(component)
                .and_modify(|current| *current = (*current).min(score))
                .or_insert(score);
        }
    }

    Ok(WalletReputationSnapshot {
        wallet_id: wallet.wallet_id.clone(),
        score_percent: (score_bps / 100).min(100) as u8,
        score_bps,
        confidence_bps,
        policy_version: WALLET_REPUTATION_POLICY_VERSION,
        adjudicated_evidence_count: evidence_adjustment.adjudicated_count,
        appealed_evidence_count: evidence_adjustment.appealed_count,
        corrected_evidence_count: evidence_adjustment.corrected_count,
        token_profile_count: profile_count,
        active_days_90d,
        distinct_operations_90d,
        independent_counterparties_90d,
        successful_repayment_count,
        default_count,
        early_unstake_count,
        successful_projection_count,
        failed_projection_count,
        security_incident_count: security_incident_count
            .saturating_add(evidence_adjustment.negative_incident_count),
        security_penalty_bps,
        score_breakdown,
        calculated_at_ms: timestamp_ms,
    })
}

/// Builds the event commitment for a counterparty from the exact deterministic
/// pre-interaction ledger state. The caller never supplies a score or confidence.
pub fn compute_counterparty_reputation_commitment(
    state: &NetworkLedgerState,
    wallet_ref: &str,
    timestamp_ms: u64,
) -> EResult<CounterpartyReputationCommitment> {
    let snapshot = compute_wallet_reputation_snapshot(state, wallet_ref, timestamp_ms)?;
    let snapshot_hash = blake3_hex(&canonical_json_bytes(&snapshot)?);
    let commitment = CounterpartyReputationCommitment {
        commitment_version: COUNTERPARTY_REPUTATION_COMMITMENT_VERSION,
        scoring_version: snapshot.policy_version,
        wallet_id: snapshot.wallet_id,
        score_bps: snapshot.score_bps,
        confidence_bps: snapshot.confidence_bps,
        window_start_ms: timestamp_ms.saturating_sub(WALLET_REPUTATION_WINDOW_MS),
        calculated_at_ms: timestamp_ms,
        snapshot_hash,
    };
    commitment.validate()?;
    Ok(commitment)
}

/// Recomputes an event's counterparty snapshot from the replay pre-state. A
/// changed score, confidence, policy version, timestamp, wallet or snapshot
/// hash invalidates the event before any replay mutation is applied.
pub fn verify_counterparty_reputation_commitment(
    state: &NetworkLedgerState,
    wallet_ref: &str,
    timestamp_ms: u64,
    committed_value: &serde_json::Value,
) -> EResult<()> {
    let committed: CounterpartyReputationCommitment =
        serde_json::from_value(committed_value.clone())
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
    committed.validate()?;
    let expected = compute_counterparty_reputation_commitment(state, wallet_ref, timestamp_ms)?;
    if committed != expected {
        return Err(EvechainError::Validation(
            "counterparty reputation commitment does not match the deterministic pre-state"
                .to_string(),
        ));
    }
    Ok(())
}

/// Computes the evidence-earned score used only for AuthRatio resource issuance.
/// This is intentionally distinct from the wallet reputation score: an empty
/// history starts at 100% trust but earns no emission until verified evidence
/// exists. The same rolling-window penalties and confidence weight are applied.
pub fn compute_wallet_auth_ratio_issuance_score_confidence(
    state: &NetworkLedgerState,
    wallet_ref: &str,
    timestamp_ms: u64,
) -> EResult<(u16, u16)> {
    let wallet = verify_wallet_exists(state, wallet_ref)?;
    let mut weighted_score_sum = 0u128;
    let mut confidence_sum = 0u128;
    let mut contributing_profiles = 0u128;

    for token in state.tokens.values() {
        let profile =
            compute_auth_ratio_profile(state, &wallet.wallet_id, &token.token_id, timestamp_ms)?;
        if profile.confidence_bps == 0 {
            continue;
        }

        let positive_evidence_score = [
            "activity",
            "breadth",
            "repayment",
            "projection",
            "network_participation",
            "verified_recovery",
        ]
        .iter()
        .map(|key| profile.score_breakdown.get(*key).copied().unwrap_or(0) as u128)
        .fold(0u128, u128::saturating_add);
        let penalty = [
            "default_penalty",
            "early_unstake_penalty",
            "projection_penalty",
            "security_penalty",
            "counterparty_risk_penalty",
        ]
        .iter()
        .map(|key| profile.score_breakdown.get(*key).copied().unwrap_or(0) as u128)
        .fold(0u128, u128::saturating_add);
        let issuance_score = positive_evidence_score.saturating_sub(penalty).min(10_000);

        weighted_score_sum = weighted_score_sum
            .checked_add(
                issuance_score
                    .checked_mul(profile.confidence_bps as u128)
                    .ok_or_else(|| {
                        EvechainError::Validation(
                            "AuthRatio issuance score weighting overflow".to_string(),
                        )
                    })?,
            )
            .ok_or_else(|| {
                EvechainError::Validation(
                    "AuthRatio issuance score aggregation overflow".to_string(),
                )
            })?;
        confidence_sum = confidence_sum
            .checked_add(profile.confidence_bps as u128)
            .ok_or_else(|| {
                EvechainError::Validation(
                    "AuthRatio issuance confidence aggregation overflow".to_string(),
                )
            })?;
        contributing_profiles = contributing_profiles.checked_add(1).ok_or_else(|| {
            EvechainError::Validation("AuthRatio issuance profile count overflow".to_string())
        })?;
    }

    if contributing_profiles == 0 || confidence_sum == 0 {
        return Ok((0, 0));
    }

    let score = weighted_score_sum / confidence_sum;
    let confidence = confidence_sum / contributing_profiles;
    Ok((score.min(10_000) as u16, confidence.min(10_000) as u16))
}

pub fn compute_auth_ratio_profile(
    state: &NetworkLedgerState,
    wallet_ref: &str,
    token_ref: &str,
    timestamp_ms: u64,
) -> EResult<AuthRatioProfile> {
    let wallet = verify_wallet_exists(state, wallet_ref)?;
    let token = verify_token_exists(state, token_ref)?;
    let cutoff = timestamp_ms.saturating_sub(AUTH_RATIO_WINDOW_MS);

    // Only evidence inside the scoring window contributes. Older history remains
    // in the immutable record but cannot permanently inflate a current profile.
    let mut active_days = std::collections::BTreeSet::new();
    let mut active_day_weights = BTreeMap::<u64, u128>::new();
    let mut operations = std::collections::BTreeSet::new();
    let mut operation_weights = BTreeMap::<&str, u128>::new();
    // Counterparty identity is keyed by owner key, not wallet ID, so splitting
    // activity across several wallets controlled by the same key adds no breadth.
    let mut external_counterparties = std::collections::BTreeSet::new();
    let mut counterparty_weights = BTreeMap::<String, u128>::new();
    // One maximum decayed penalty per independent counterparty owner key. This
    // prevents repeated transfers or Sybil wallet IDs from multiplying risk.
    let mut counterparty_risk_penalty_weights = BTreeMap::<String, u128>::new();
    let (early_unstake_count, early_unstake_weight_bps) = state
        .events
        .iter()
        .filter(|event| {
            event.operation == "VEC_ECONOMY_STAKE_REQUEST_UNSTAKE"
                && event.timestamp_ms >= cutoff
                && event.timestamp_ms <= timestamp_ms
        })
        .filter(|event| {
            state.stakes.get(&event.entity_id).is_some_and(|stake| {
                stake.wallet_id == wallet.wallet_id && event.timestamp_ms < stake.unlock_at_ms
            })
        })
        .fold((0u32, 0u128), |(count, weight_sum), event| {
            (
                count.saturating_add(1),
                weight_sum.saturating_add(auth_ratio_decay_weight_bps(
                    timestamp_ms,
                    event.timestamp_ms,
                )),
            )
        });

    // Only slashes with a committed reason and digest count as security
    // evidence. Old stakes without slash history remain replay-compatible.
    let mut security_incident_count = 0u32;
    let mut security_incident_weight_bps = 0u128;
    for stake in state
        .stakes
        .values()
        .filter(|stake| stake.wallet_id == wallet.wallet_id)
    {
        for incident in &stake.slash_history {
            if incident.timestamp_ms < cutoff
                || incident.timestamp_ms > timestamp_ms
                || incident.reason.trim().is_empty()
                || incident.evidence_ref.trim().is_empty()
                || incident.evidence_hash.len() != 64
                || !incident
                    .evidence_hash
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
            {
                continue;
            }
            security_incident_count = security_incident_count.saturating_add(1);
            security_incident_weight_bps = security_incident_weight_bps.saturating_add(
                auth_ratio_decay_weight_bps(timestamp_ms, incident.timestamp_ms),
            );
        }
    }

    let mut incoming = 0u128;
    let mut outgoing = 0u128;
    let mut network_participation_days = std::collections::BTreeSet::new();
    let mut network_day_weights = BTreeMap::<u64, u128>::new();

    for event in state.events.iter().filter(|event| {
        event.operation == "NODE_HEARTBEAT"
            && event.timestamp_ms >= cutoff
            && event.timestamp_ms <= timestamp_ms
    }) {
        let participant = event.payload.get("participant");
        let participant_key = participant
            .and_then(|record| record.get("public_key_hex"))
            .and_then(|value| value.as_str());
        let participant_status = participant
            .and_then(|record| record.get("status"))
            .and_then(|value| value.as_str());
        if participant_key == Some(wallet.owner_pubkey.as_str())
            && participant_status == Some("ACTIVE")
        {
            let day = event.timestamp_ms / 86_400_000;
            network_participation_days.insert(day);
            let weight = auth_ratio_decay_weight_bps(timestamp_ms, event.timestamp_ms);
            network_day_weights
                .entry(day)
                .and_modify(|current| *current = (*current).max(weight))
                .or_insert(weight);
        }
    }

    // Settlement time, not projection creation time, determines whether an
    // outcome is recent evidence for this profile.
    let mut successful_projection_count = 0u32;
    let mut failed_projection_count = 0u32;
    let mut successful_projection_weight_bps = 0u128;
    let mut failed_projection_weight_bps = 0u128;
    for event in state.events.iter().filter(|event| {
        event.operation == "VEC_ECONOMY_PROJECTION_SETTLE"
            && event.timestamp_ms >= cutoff
            && event.timestamp_ms <= timestamp_ms
    }) {
        if let Some(projection) = state.projections.get(&event.entity_id) {
            if projection.wallet_id == wallet.wallet_id
                && projection.status == ProjectionStatus::Settled
            {
                let weight = auth_ratio_decay_weight_bps(timestamp_ms, event.timestamp_ms);
                if projection.gain_amount > projection.loss_amount {
                    successful_projection_count = successful_projection_count.saturating_add(1);
                    successful_projection_weight_bps =
                        successful_projection_weight_bps.saturating_add(weight);
                } else if projection.loss_amount > projection.gain_amount {
                    failed_projection_count = failed_projection_count.saturating_add(1);
                    failed_projection_weight_bps =
                        failed_projection_weight_bps.saturating_add(weight);
                }
            }
        }
    }

    // Recent defaults are derived from default/liquidation events rather than
    // the loan's permanent status flag, which otherwise penalizes forever.
    let mut recent_default_weights = BTreeMap::<String, u128>::new();
    for event in state.events.iter().filter(|event| {
        (event.operation == "LOAN_DEFAULT" || event.operation == "LOAN_LIQUIDATE")
            && event.timestamp_ms >= cutoff
            && event.timestamp_ms <= timestamp_ms
    }) {
        if let Some(loan) = state.loans.get(&event.entity_id).filter(|loan| {
            loan.borrower_wallet_id == wallet.wallet_id && loan.token_id == token.token_id
        }) {
            let weight = auth_ratio_decay_weight_bps(timestamp_ms, event.timestamp_ms);
            recent_default_weights
                .entry(loan.loan_id.clone())
                .and_modify(|current| *current = (*current).max(weight))
                .or_insert(weight);
        }
    }
    for loan in state.loans.values().filter(|loan| {
        loan.borrower_wallet_id == wallet.wallet_id
            && loan.token_id == token.token_id
            && loan.status == LoanStatus::Active
    }) {
        if let Some(maturity_at_ms) = loan
            .maturity_at_ms
            .filter(|maturity| *maturity >= cutoff && *maturity <= timestamp_ms)
        {
            let weight = auth_ratio_decay_weight_bps(timestamp_ms, maturity_at_ms);
            recent_default_weights
                .entry(loan.loan_id.clone())
                .and_modify(|current| *current = (*current).max(weight))
                .or_insert(weight);
        }
    }

    for event in state
        .events
        .iter()
        .filter(|event| event.timestamp_ms >= cutoff && event.timestamp_ms <= timestamp_ms)
    {
        // Vector-economy actions wrap their discriminated action payload;
        // legacy token and loan events keep their fields at the event root.
        let payload = event
            .payload
            .get("action")
            .and_then(|action| action.get("payload"))
            .unwrap_or(&event.payload);
        let from = payload
            .get("from_wallet_id")
            .and_then(|value| value.as_str());
        let to = payload.get("to_wallet_id").and_then(|value| value.as_str());
        let wallet_field = payload.get("wallet_id").and_then(|value| value.as_str());
        let borrower = payload
            .get("borrower_wallet_id")
            .and_then(|value| value.as_str());
        let lender = payload
            .get("lender_wallet_id")
            .and_then(|value| value.as_str());
        let event_token = payload
            .get("token_id")
            .and_then(|value| value.as_str())
            .or_else(|| {
                payload
                    .get("collateral_token_id")
                    .and_then(|value| value.as_str())
            })
            .or_else(|| payload.get("dimension_id").and_then(|value| value.as_str()));

        let involves_wallet = [from, to, wallet_field, borrower, lender]
            .into_iter()
            .flatten()
            .any(|candidate| candidate == wallet.wallet_id.as_str());
        let independent_flow = if event.operation == "TOKEN_TRANSFER"
            || event.operation == "VEC_ECONOMY_RESOURCE_TRANSFER"
        {
            let independent_sender = from.is_some_and(|sender_id| {
                state
                    .wallets
                    .get(sender_id)
                    .is_some_and(|sender| sender.owner_pubkey != wallet.owner_pubkey)
            });
            let independent_recipient = to.is_some_and(|recipient_id| {
                state
                    .wallets
                    .get(recipient_id)
                    .is_some_and(|recipient| recipient.owner_pubkey != wallet.owner_pubkey)
            });
            (to == Some(wallet.wallet_id.as_str()) && independent_sender)
                || (from == Some(wallet.wallet_id.as_str()) && independent_recipient)
        } else if event.operation.starts_with("LOAN_") {
            lender.is_some_and(|lender_id| {
                state
                    .wallets
                    .get(lender_id)
                    .is_some_and(|record| record.owner_pubkey != wallet.owner_pubkey)
            })
        } else {
            true
        };

        let resource_transfer = event.operation == "VEC_ECONOMY_RESOURCE_TRANSFER";
        let token_transfer = event.operation == "TOKEN_TRANSFER";
        if !involves_wallet
            || (event_token != Some(token.token_id.as_str()) && !resource_transfer)
            || !independent_flow
        {
            continue;
        }

        let evidence_weight = auth_ratio_decay_weight_bps(timestamp_ms, event.timestamp_ms);
        let transfer_notional_base = if token_transfer {
            parse_payload_amount(payload, "amount")
        } else if resource_transfer {
            let amount = parse_payload_amount(payload, "amount");
            let unit_value = event_token
                .and_then(|dimension_id| state.resource_dimensions.get(dimension_id))
                .map(|dimension| dimension.effective_unit_value_base_at(timestamp_ms))
                .unwrap_or(0);
            amount.saturating_mul(unit_value)
        } else {
            0
        };
        // Receiving value is not evidence of the receiver's conduct. Inbound
        // transfers still contribute to transparent flow accounting below, but
        // cannot increase reputation, active days or counterparty breadth.
        let inbound_transfer =
            (token_transfer || resource_transfer) && to == Some(wallet.wallet_id.as_str());

        // Only a wallet that explicitly initiates an economically meaningful
        // outbound interaction can be affected by the destination's low trust.
        // Passive receipt, unsolicited dust, and protocol-generated settlements
        // never lower the receiving wallet's score.
        let outbound_interaction = (token_transfer || resource_transfer)
            && from == Some(wallet.wallet_id.as_str())
            && to.is_some()
            && transfer_notional_base > 0;
        if outbound_interaction {
            if let Some(commitment_value) = event
                .payload
                .get("counterparty_reputation_commitment")
                .filter(|value| !value.is_null())
            {
                let commitment: CounterpartyReputationCommitment =
                    serde_json::from_value(commitment_value.clone())
                        .map_err(|error| EvechainError::Serialization(error.to_string()))?;
                commitment.validate()?;
                let recipient_id = to.unwrap_or_default();
                if commitment.wallet_id != recipient_id
                    || commitment.calculated_at_ms != event.timestamp_ms
                {
                    return Err(EvechainError::Validation(
                        "counterparty reputation commitment is not bound to the transfer recipient and timestamp"
                            .to_string(),
                    ));
                }
                if commitment.score_bps < COUNTERPARTY_RISK_SCORE_THRESHOLD_BPS
                    && commitment.confidence_bps >= COUNTERPARTY_RISK_MIN_CONFIDENCE_BPS
                {
                    if let Some(counterparty) = state.wallets.get(recipient_id) {
                        if counterparty.owner_pubkey != wallet.owner_pubkey {
                            let deficit = (COUNTERPARTY_RISK_SCORE_THRESHOLD_BPS
                                - commitment.score_bps)
                                as u128;
                            let severity =
                                deficit.saturating_mul(commitment.confidence_bps as u128) / 500_000;
                            let bounded = severity.min(COUNTERPARTY_RISK_MAX_PENALTY_BPS);
                            let weighted = bounded.saturating_mul(evidence_weight) / 10_000;
                            counterparty_risk_penalty_weights
                                .entry(counterparty.owner_pubkey.clone())
                                .and_modify(|current| *current = (*current).max(weighted))
                                .or_insert(weighted);
                        }
                    }
                }
            }
        }
        let positive_transfer_evidence = !token_transfer && !resource_transfer
            || (!inbound_transfer
                && transfer_notional_base >= AUTH_RATIO_MIN_ACTIVITY_NOTIONAL_BASE);
        if positive_transfer_evidence {
            let day = event.timestamp_ms / 86_400_000;
            active_days.insert(day);
            active_day_weights
                .entry(day)
                .and_modify(|current| *current = (*current).max(evidence_weight))
                .or_insert(evidence_weight);
            operations.insert(event.operation.as_str());
            operation_weights
                .entry(event.operation.as_str())
                .and_modify(|current| *current = (*current).max(evidence_weight))
                .or_insert(evidence_weight);
        }

        if resource_transfer && positive_transfer_evidence {
            if let Some(counterparty) = to.and_then(|id| state.wallets.get(id)) {
                if from == Some(wallet.wallet_id.as_str())
                    && counterparty.owner_pubkey != wallet.owner_pubkey
                {
                    external_counterparties.insert(counterparty.owner_pubkey.clone());
                    counterparty_weights
                        .entry(counterparty.owner_pubkey.clone())
                        .and_modify(|current| *current = (*current).max(evidence_weight))
                        .or_insert(evidence_weight);
                }
            }
        }

        if event.operation == "TOKEN_TRANSFER" {
            let amount = parse_event_amount(event, "amount");
            let net = if payload.get("net_received").is_some() {
                parse_event_amount(event, "net_received")
            } else {
                amount
            };

            if to == Some(wallet.wallet_id.as_str()) {
                if let Some(sender_id) = from.filter(|id| *id != wallet.wallet_id.as_str()) {
                    if let Some(sender) = state.wallets.get(sender_id) {
                        if sender.owner_pubkey != wallet.owner_pubkey {
                            incoming = incoming.checked_add(net).ok_or_else(|| {
                                EvechainError::Validation(
                                    "AuthRatio incoming flow overflow".to_string(),
                                )
                            })?;
                        }
                    }
                }
            }
            if from == Some(wallet.wallet_id.as_str()) {
                if let Some(recipient_id) = to.filter(|id| *id != wallet.wallet_id.as_str()) {
                    if let Some(recipient) = state.wallets.get(recipient_id) {
                        if recipient.owner_pubkey != wallet.owner_pubkey {
                            outgoing = outgoing.checked_add(amount).ok_or_else(|| {
                                EvechainError::Validation(
                                    "AuthRatio outgoing flow overflow".to_string(),
                                )
                            })?;
                            if positive_transfer_evidence {
                                external_counterparties.insert(recipient.owner_pubkey.clone());
                                counterparty_weights
                                    .entry(recipient.owner_pubkey.clone())
                                    .and_modify(|current| {
                                        *current = (*current).max(evidence_weight)
                                    })
                                    .or_insert(evidence_weight);
                            }
                        }
                    }
                }
            }
        }
    }

    // Settled resource-market executions are independent economic work.
    // Count counterparties and active days, but do not mix unlike resource units
    // into token-denominated incoming/outgoing credit-flow totals.
    for trade in state
        .resource_market_trades
        .values()
        .filter(|trade| trade.settled_at_ms >= cutoff && trade.settled_at_ms <= timestamp_ms)
    {
        let counterparty_id = if trade.buyer_wallet_id == wallet.wallet_id {
            Some(trade.seller_wallet_id.as_str())
        } else if trade.seller_wallet_id == wallet.wallet_id {
            Some(trade.buyer_wallet_id.as_str())
        } else {
            None
        };
        if let Some(counterparty) = counterparty_id.and_then(|id| state.wallets.get(id)) {
            if counterparty.owner_pubkey != wallet.owner_pubkey {
                let day = trade.settled_at_ms / 86_400_000;
                let weight = auth_ratio_decay_weight_bps(timestamp_ms, trade.settled_at_ms);
                active_days.insert(day);
                active_day_weights
                    .entry(day)
                    .and_modify(|current| *current = (*current).max(weight))
                    .or_insert(weight);
                operations.insert("RESOURCE_MARKET_TRADE");
                operation_weights
                    .entry("RESOURCE_MARKET_TRADE")
                    .and_modify(|current| *current = (*current).max(weight))
                    .or_insert(weight);
                external_counterparties.insert(counterparty.owner_pubkey.clone());
                counterparty_weights
                    .entry(counterparty.owner_pubkey.clone())
                    .and_modify(|current| *current = (*current).max(weight))
                    .or_insert(weight);
            }
        }
    }

    let mut successful_repayments = 0u32;
    let mut defaults = 0u32;
    let mut repaid_value = 0u128;
    let mut successful_repayment_weight_bps = 0u128;
    let mut total_disbursed_value = 0u128;

    for loan in state.loans.values().filter(|loan| {
        loan.borrower_wallet_id == wallet.wallet_id
            && loan.token_id == token.token_id
            && state
                .wallets
                .get(&loan.lender_wallet_id)
                .is_some_and(|lender| lender.owner_pubkey != wallet.owner_pubkey)
    }) {
        let recent_repayments: Vec<&LoanRepaymentRecord> = loan
            .repayment_history
            .iter()
            .filter(|record| record.timestamp_ms >= cutoff && record.timestamp_ms <= timestamp_ms)
            .collect();
        let (recent_repaid_value, loan_repayment_weight_bps) =
            recent_repayments
                .iter()
                .try_fold((0u128, 0u128), |(sum, max_weight), record| {
                    let weight = auth_ratio_decay_weight_bps(timestamp_ms, record.timestamp_ms);
                    let weighted = auth_ratio_weighted_amount(record.amount, weight)?;
                    let next_sum = sum.checked_add(weighted).ok_or_else(|| {
                        EvechainError::Validation(
                            "AuthRatio weighted repayment total overflow".to_string(),
                        )
                    })?;
                    Ok::<(u128, u128), EvechainError>((next_sum, max_weight.max(weight)))
                })?;
        let is_recent = (loan.created_at_ms >= cutoff && loan.created_at_ms <= timestamp_ms)
            || !recent_repayments.is_empty()
            || recent_default_weights.contains_key(&loan.loan_id);
        if !is_recent {
            continue;
        }

        // One loan contributes at most one confidence unit per scoring
        // window. Splitting one repayment into many tiny installments cannot
        // manufacture extra reputation evidence.
        if loan_repayment_weight_bps > 0 {
            successful_repayments = successful_repayments.saturating_add(1);
            successful_repayment_weight_bps =
                successful_repayment_weight_bps.saturating_add(loan_repayment_weight_bps);
        }
        repaid_value = repaid_value
            .checked_add(recent_repaid_value)
            .ok_or_else(|| {
                EvechainError::Validation("AuthRatio repayment total overflow".to_string())
            })?;
        total_disbursed_value = total_disbursed_value
            .checked_add(loan.disbursed_amount)
            .ok_or_else(|| {
                EvechainError::Validation("AuthRatio disbursed total overflow".to_string())
            })?;
        if recent_default_weights.contains_key(&loan.loan_id) {
            defaults = defaults.saturating_add(1);
        }
    }

    // The score is a 90-day rolling reliability index, not a permanent account
    // balance. Wallets start at full trust, while zero confidence prevents
    // unproven wallets from receiving evidence-based economic advantages.
    let activity_weight_bps = active_day_weights
        .values()
        .copied()
        .fold(0u128, u128::saturating_add);
    let operation_weight_bps = operation_weights
        .values()
        .copied()
        .fold(0u128, u128::saturating_add);
    let counterparty_weight_bps = counterparty_weights
        .values()
        .copied()
        .fold(0u128, u128::saturating_add);
    let network_weight_bps = network_day_weights
        .values()
        .copied()
        .fold(0u128, u128::saturating_add);
    let default_weight_bps = recent_default_weights
        .values()
        .copied()
        .fold(0u128, u128::saturating_add);

    let activity_score = auth_ratio_weighted_points(activity_weight_bps, 35, 3_150);
    let operation_score = auth_ratio_weighted_points(operation_weight_bps, 100, 600);
    let counterparty_score = auth_ratio_weighted_points(counterparty_weight_bps, 120, 1_200);
    let breadth_score = operation_score.saturating_add(counterparty_score);
    let projection_score = auth_ratio_weighted_points(successful_projection_weight_bps, 150, 750);
    let projection_penalty = auth_ratio_weighted_points(failed_projection_weight_bps, 300, 1_500);
    let network_participation_score = auth_ratio_weighted_points(network_weight_bps, 20, 1_800);
    let repayment_score = if total_disbursed_value == 0 {
        0
    } else {
        repaid_value
            .checked_mul(3_500)
            .ok_or_else(|| {
                EvechainError::Validation("AuthRatio repayment score overflow".to_string())
            })?
            .checked_div(total_disbursed_value)
            .ok_or_else(|| {
                EvechainError::Validation("AuthRatio repayment division by zero".to_string())
            })?
            .min(3_500)
    };

    let default_penalty = auth_ratio_weighted_points(default_weight_bps, 3_000, 10_000);
    let early_unstake_penalty = auth_ratio_weighted_points(early_unstake_weight_bps, 500, 10_000);
    let stake_security_penalty =
        auth_ratio_weighted_points(security_incident_weight_bps, 2_500, 10_000);
    let evidence_adjustment =
        wallet_reputation_evidence_adjustment(state, &wallet.owner_pubkey, timestamp_ms);
    let security_penalty = stake_security_penalty
        .saturating_add(evidence_adjustment.negative_penalty_bps)
        .min(10_000);
    let counterparty_risk_penalty = counterparty_risk_penalty_weights
        .values()
        .copied()
        .fold(0u128, u128::saturating_add)
        .min(COUNTERPARTY_RISK_WINDOW_CAP_BPS);
    let penalty = default_penalty
        .saturating_add(early_unstake_penalty)
        .saturating_add(projection_penalty)
        .saturating_add(security_penalty)
        .saturating_add(counterparty_risk_penalty);
    let positive_evidence_score = activity_score
        .saturating_add(breadth_score)
        .saturating_add(repayment_score)
        .saturating_add(projection_score)
        .saturating_add(network_participation_score)
        .saturating_add(evidence_adjustment.positive_recovery_bps);
    let score = 10_000u128
        .saturating_sub(penalty)
        .saturating_add(positive_evidence_score)
        .min(10_000);

    // Confidence rewards evidence diversity, not merely raw transaction count.
    // The components are capped independently to limit wash-volume effects.
    let projection_evidence_weight =
        successful_projection_weight_bps.saturating_add(failed_projection_weight_bps);
    let evidence_confidence = auth_ratio_weighted_points(activity_weight_bps, 35, 3_150)
        .saturating_add(auth_ratio_weighted_points(
            counterparty_weight_bps,
            150,
            1_500,
        ))
        .saturating_add(auth_ratio_weighted_points(
            successful_repayment_weight_bps,
            250,
            2_500,
        ))
        .saturating_add(auth_ratio_weighted_points(
            projection_evidence_weight,
            100,
            1_000,
        ))
        .saturating_add(auth_ratio_weighted_points(network_weight_bps, 20, 1_800))
        .saturating_add(auth_ratio_weighted_points(operation_weight_bps, 50, 300))
        .saturating_add(auth_ratio_weighted_points(default_weight_bps, 300, 3_000))
        .saturating_add(auth_ratio_weighted_points(
            early_unstake_weight_bps,
            100,
            1_000,
        ))
        .saturating_add(auth_ratio_weighted_points(
            security_incident_weight_bps,
            250,
            2_500,
        ))
        .saturating_add(evidence_adjustment.confidence_bps);
    let confidence = evidence_confidence.min(10_000);

    let score_breakdown = BTreeMap::from([
        ("activity".to_string(), activity_score.min(10_000) as u16),
        ("breadth".to_string(), breadth_score.min(10_000) as u16),
        ("operations".to_string(), operation_score.min(10_000) as u16),
        (
            "counterparties".to_string(),
            counterparty_score.min(10_000) as u16,
        ),
        ("repayment".to_string(), repayment_score.min(10_000) as u16),
        (
            "projection".to_string(),
            projection_score.min(10_000) as u16,
        ),
        (
            "network_participation".to_string(),
            network_participation_score.min(10_000) as u16,
        ),
        (
            "default_penalty".to_string(),
            default_penalty.min(10_000) as u16,
        ),
        (
            "early_unstake_penalty".to_string(),
            early_unstake_penalty.min(10_000) as u16,
        ),
        (
            "projection_penalty".to_string(),
            projection_penalty.min(10_000) as u16,
        ),
        (
            "security_penalty".to_string(),
            security_penalty.min(10_000) as u16,
        ),
        (
            "counterparty_risk_penalty".to_string(),
            counterparty_risk_penalty.min(10_000) as u16,
        ),
        (
            "adjudicated_security_penalty".to_string(),
            evidence_adjustment.negative_penalty_bps as u16,
        ),
        (
            "verified_recovery".to_string(),
            evidence_adjustment.positive_recovery_bps as u16,
        ),
    ]);

    Ok(AuthRatioProfile {
        wallet_id: wallet.wallet_id.clone(),
        token_id: token.token_id.clone(),
        score_bps: score as u16,
        confidence_bps: confidence as u16,
        active_days_90d: active_days.len().min(u32::MAX as usize) as u32,
        distinct_operations_90d: operations.len().min(u32::MAX as usize) as u32,
        external_counterparties_90d: external_counterparties.len().min(u32::MAX as usize) as u32,
        successful_repayment_count: successful_repayments,
        default_count: defaults,
        early_unstake_count,
        successful_projection_count,
        failed_projection_count,
        security_incident_count: security_incident_count
            .saturating_add(evidence_adjustment.negative_incident_count),
        security_penalty_bps: security_penalty.min(10_000) as u16,
        score_breakdown,
        network_participation_days_90d: network_participation_days.len().min(u32::MAX as usize)
            as u32,
        incoming_flow_90d: incoming,
        outgoing_flow_90d: outgoing,
        calculated_at_ms: timestamp_ms,
    })
}

/// Converts AuthRatio and evidence confidence into a bounded drain-fee discount.
/// The maximum discount is 50%; low-confidence profiles receive proportionally less.
pub fn compute_auth_ratio_fee_discount_bps(
    state: &NetworkLedgerState,
    wallet_id: &str,
    token_id: &str,
    timestamp_ms: u64,
) -> EResult<u16> {
    let profile = compute_auth_ratio_profile(state, wallet_id, token_id, timestamp_ms)?;
    let weighted = (profile.score_bps as u128)
        .checked_mul(profile.confidence_bps as u128)
        .ok_or_else(|| EvechainError::Validation("AuthRatio fee discount overflow".to_string()))?
        / 20_000;
    Ok(weighted.min(5_000) as u16)
}

pub fn compute_borrowing_power(
    state: &NetworkLedgerState,
    wallet_ref: &str,
    token_ref: &str,
    timestamp_ms: u64,
) -> EResult<BorrowingPower> {
    compute_borrowing_power_with_reserved_balance(state, wallet_ref, token_ref, timestamp_ms, 0)
}

fn compute_borrowing_power_with_reserved_balance(
    state: &NetworkLedgerState,
    wallet_ref: &str,
    token_ref: &str,
    timestamp_ms: u64,
    reserved_balance: u128,
) -> EResult<BorrowingPower> {
    let wallet = verify_wallet_exists(state, wallet_ref)?;
    let token = verify_token_exists(state, token_ref)?;
    let profile =
        compute_auth_ratio_profile(state, &wallet.wallet_id, &token.token_id, timestamp_ms)?;
    let key = NetworkLedgerState::balance_key(&token.token_id, &wallet.wallet_id);
    let available_balance = state
        .balances
        .get(&key)
        .map(|balance| balance.vector.token)
        .unwrap_or(0)
        .saturating_sub(reserved_balance);
    // Incoming throughput is useful evidence but can be wash-traded. It can
    // add at most 50% to currently held balance, so repeated round trips do
    // not manufacture unsecured capacity.
    let eligible_inflow = profile
        .incoming_flow_90d
        .min(available_balance.saturating_mul(2));
    let auth_ratio_units = state
        .resource_balances
        .get(&wallet.wallet_id)
        .map(|balance| balance.vector.get("authratio"))
        .unwrap_or(0);
    let auth_ratio_unit_price = state
        .resource_dimensions
        .get("authratio")
        .map(|dimension| dimension.effective_unit_value_base_at(timestamp_ms))
        .unwrap_or(0);
    let auth_ratio_market_value_base = auth_ratio_units
        .checked_mul(auth_ratio_unit_price)
        .ok_or_else(|| EvechainError::Validation("AuthRatio market value overflow".to_string()))?;
    // Transferable AuthRatio adds market-valued credit capacity, but its value
    // is still haircut by the borrower's identity-bound reliability score and
    // evidence confidence below. Buying units cannot buy a better trust record.
    let non_auth_flow_basis = available_balance
        .checked_add(eligible_inflow / 4)
        .ok_or_else(|| EvechainError::Validation("borrowing flow basis overflow".to_string()))?;
    // ARU is transferable and market-priced, but it is a volatile credit input.
    // Apply a 50% valuation haircut and cap its added borrowing base at 25% of
    // the borrower's existing balance/verified-flow base to limit reflexive
    // price-to-credit feedback and thin-market manipulation.
    let auth_ratio_credit_value = (auth_ratio_market_value_base / 2).min(non_auth_flow_basis / 4);
    let flow_basis = non_auth_flow_basis
        .checked_add(auth_ratio_credit_value)
        .ok_or_else(|| EvechainError::Validation("borrowing flow basis overflow".to_string()))?;
    let trust_adjusted = flow_basis
        .checked_mul(profile.score_bps as u128)
        .ok_or_else(|| {
            EvechainError::Validation("borrowing power multiplication overflow".to_string())
        })?
        / 10_000;
    let maximum = trust_adjusted
        .checked_mul(profile.confidence_bps as u128)
        .ok_or_else(|| {
            EvechainError::Validation("borrowing confidence multiplication overflow".to_string())
        })?
        / 10_000;
    let exposure = state
        .loans
        .values()
        .filter(|loan| {
            loan.borrower_wallet_id == wallet.wallet_id
                && loan.token_id == token.token_id
                && matches!(loan.status, LoanStatus::Created | LoanStatus::Active)
        })
        .try_fold(0u128, |total, loan| {
            let outstanding = if loan.status == LoanStatus::Created {
                loan.principal
            } else {
                loan.disbursed_amount
                    .saturating_sub(loan.repaid_amount)
                    .saturating_sub(loan.obligations_recovered)
                    .saturating_add(loan.accrued_interest)
            };
            let unsecured = outstanding.saturating_sub(loan.collateral_locked);
            total.checked_add(unsecured).ok_or_else(|| {
                EvechainError::Validation("existing unsecured exposure overflow".to_string())
            })
        })?;
    Ok(BorrowingPower {
        wallet_id: wallet.wallet_id.clone(),
        token_id: token.token_id.clone(),
        available_balance,
        incoming_flow_90d: profile.incoming_flow_90d,
        outgoing_flow_90d: profile.outgoing_flow_90d,
        auth_ratio_bps: profile.score_bps,
        auth_confidence_bps: profile.confidence_bps,
        auth_ratio_units,
        auth_ratio_market_value_base,
        maximum_unsecured_principal: maximum,
        existing_unsecured_exposure: exposure,
        available_unsecured_capacity: maximum.saturating_sub(exposure),
        calculated_at_ms: timestamp_ms,
    })
}

/// Captures 10% of a newly received token flow for the borrower's oldest
/// active loans. Repayment uses the borrower's own wallet authorization and the
/// same deterministic loan settlement path as an explicit repayment.
pub fn apply_flow_capture_for_incoming(
    state: &mut NetworkLedgerState,
    token_id: &str,
    wallet_id: &str,
    incoming_amount: u128,
    timestamp_ms: u64,
) -> EResult<Vec<LedgerEvent>> {
    if incoming_amount == 0 {
        return Ok(Vec::new());
    }
    let mut remaining_capture = incoming_amount / 10;
    if remaining_capture == 0 {
        return Ok(Vec::new());
    }

    let mut eligible: Vec<(u64, u64, String)> = state
        .loans
        .values()
        .filter(|loan| {
            loan.borrower_wallet_id == wallet_id
                && loan.token_id == token_id
                && loan.status == LoanStatus::Active
        })
        .map(|loan| {
            (
                loan.maturity_at_ms.unwrap_or(u64::MAX),
                loan.created_at_ms,
                loan.loan_id.clone(),
            )
        })
        .collect();
    eligible.sort();

    let mut events = Vec::new();
    for (_, _, loan_id) in eligible {
        if remaining_capture == 0 {
            break;
        }
        let loan = state.loans.get(&loan_id).cloned().ok_or_else(|| {
            EvechainError::NotFound(format!("loan {loan_id} disappeared during flow capture"))
        })?;
        let base_principal = if loan.disbursed_amount > 0 {
            loan.disbursed_amount
        } else {
            loan.principal
        };
        let total_owed = base_principal
            .checked_add(loan.accrued_interest)
            .ok_or_else(|| EvechainError::Validation("loan total owed overflow".to_string()))?;
        let outstanding = total_owed
            .saturating_sub(loan.repaid_amount)
            .saturating_sub(loan.obligations_recovered);
        let repay_amount = remaining_capture.min(outstanding);
        if repay_amount == 0 {
            continue;
        }
        let actor_pubkey = verify_wallet_exists(state, wallet_id)?.owner_pubkey.clone();
        let (_, mut repayment_events) = apply_execute_loan(
            state,
            &loan_id,
            "repay",
            repay_amount,
            &actor_pubkey,
            timestamp_ms,
        )?;
        events.append(&mut repayment_events);
        remaining_capture = remaining_capture.saturating_sub(repay_amount);
    }
    Ok(events)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LoanObligationBackingMigration {
    pub loan_id: String,
    pub previous_backed_amount: u128,
    pub normalized_backed_amount: u128,
    pub unbacked_amount: u128,
    pub version: u64,
}

/// Normalizes legacy tags in deterministic due-date/loan-ID order. Each token
/// unit can back at most one active obligation across the whole wallet. Any
/// debt not represented by an available transferable token remains recorded
/// as unbacked debt, never as a recoverable token holding.
pub fn migrate_legacy_loan_obligation_backing(
    state: &mut NetworkLedgerState,
) -> EResult<Vec<LoanObligationBackingMigration>> {
    let mut loan_ids: Vec<_> = state
        .loan_obligations
        .values()
        .filter(|tag| tag.status == LoanObligationStatus::Active)
        .map(|tag| {
            (
                tag.due_at_ms.unwrap_or(u64::MAX),
                tag.created_at_ms,
                tag.loan_id.clone(),
            )
        })
        .collect();
    loan_ids.sort();

    let mut available_balances = BTreeMap::<(String, String), u128>::new();
    let mut reports = Vec::new();
    for (_, _, loan_id) in loan_ids {
        let snapshot = state
            .loan_obligations
            .get(&loan_id)
            .cloned()
            .ok_or_else(|| EvechainError::NotFound(format!("loan obligation {loan_id}")))?;
        let previous_backed_amount =
            snapshot.holdings.values().try_fold(0u128, |sum, amount| {
                sum.checked_add(*amount).ok_or_else(|| {
                    EvechainError::Validation("legacy loan tagged balance overflow".to_string())
                })
            })?;

        let mut holders: Vec<_> = snapshot
            .holdings
            .iter()
            .map(|(wallet_id, amount)| (wallet_id.clone(), *amount))
            .collect();
        holders.sort_by(|(left_id, _), (right_id, _)| {
            let left_borrower = left_id == &snapshot.borrower_wallet_id;
            let right_borrower = right_id == &snapshot.borrower_wallet_id;
            right_borrower
                .cmp(&left_borrower)
                .then_with(|| left_id.cmp(right_id))
        });

        let mut backed_remaining = snapshot
            .outstanding_amount
            .checked_sub(snapshot.unbacked_amount)
            .ok_or_else(|| {
                EvechainError::Validation("legacy unbacked obligation exceeds debt".to_string())
            })?;
        let mut normalized_holdings = BTreeMap::new();
        for (wallet_id, legacy_amount) in holders {
            if legacy_amount == 0 || backed_remaining == 0 {
                continue;
            }
            let key = (snapshot.token_id.clone(), wallet_id.clone());
            if !available_balances.contains_key(&key) {
                let balance = state
                    .get_balance(&snapshot.token_id, &wallet_id)
                    .map(|record| record.vector.token)
                    .unwrap_or(0);
                available_balances.insert(key.clone(), balance);
            }
            let available = available_balances.get(&key).copied().unwrap_or(0);
            let backed = legacy_amount.min(available).min(backed_remaining);
            if backed == 0 {
                continue;
            }
            available_balances.insert(
                key,
                available.checked_sub(backed).ok_or_else(|| {
                    EvechainError::Validation("legacy backing availability underflow".to_string())
                })?,
            );
            normalized_holdings.insert(wallet_id, backed);
            backed_remaining = backed_remaining.checked_sub(backed).ok_or_else(|| {
                EvechainError::Validation("legacy backing allocation underflow".to_string())
            })?;
        }

        let normalized_backed_amount =
            normalized_holdings
                .values()
                .try_fold(0u128, |sum, amount| {
                    sum.checked_add(*amount).ok_or_else(|| {
                        EvechainError::Validation("normalized loan backing overflow".to_string())
                    })
                })?;
        let normalized_unbacked = snapshot
            .outstanding_amount
            .checked_sub(normalized_backed_amount)
            .ok_or_else(|| {
                EvechainError::Validation("normalized backing exceeds loan debt".to_string())
            })?;

        if normalized_holdings != snapshot.holdings
            || normalized_unbacked != snapshot.unbacked_amount
        {
            let tag = state
                .loan_obligations
                .get_mut(&loan_id)
                .ok_or_else(|| EvechainError::NotFound(format!("loan obligation {loan_id}")))?;
            tag.holdings = normalized_holdings;
            tag.unbacked_amount = normalized_unbacked;
            tag.version = tag.version.checked_add(1).ok_or_else(|| {
                EvechainError::Validation("loan obligation version overflow".to_string())
            })?;
            reports.push(LoanObligationBackingMigration {
                loan_id,
                previous_backed_amount,
                normalized_backed_amount,
                unbacked_amount: normalized_unbacked,
                version: tag.version,
            });
        }
    }

    verify_loan_obligation_invariants(state)?;
    Ok(reports)
}

/// Verifies that each obligation's debt is exactly partitioned into backed
/// transferable holdings and unbacked debt, and that active tags never
/// encumber more token units than a wallet actually owns.
pub fn verify_loan_obligation_invariants(state: &NetworkLedgerState) -> EResult<()> {
    let mut aggregate_backing = BTreeMap::<(String, String), u128>::new();
    for tag in state.loan_obligations.values() {
        let backed = tag.holdings.values().try_fold(0u128, |sum, amount| {
            if *amount == 0 {
                return Err(EvechainError::Validation(
                    "loan obligation must not retain zero-value holder entries".to_string(),
                ));
            }
            sum.checked_add(*amount).ok_or_else(|| {
                EvechainError::Validation("loan obligation backing sum overflow".to_string())
            })
        })?;
        let reconciled = backed.checked_add(tag.unbacked_amount).ok_or_else(|| {
            EvechainError::Validation("loan obligation total overflow".to_string())
        })?;
        if reconciled != tag.outstanding_amount {
            return Err(EvechainError::Validation(format!(
                "loan obligation {} does not reconcile: backed {backed} + unbacked {} != outstanding {}",
                tag.loan_id, tag.unbacked_amount, tag.outstanding_amount
            )));
        }
        if tag.status != LoanObligationStatus::Active
            && (tag.outstanding_amount != 0 || !tag.holdings.is_empty() || tag.unbacked_amount != 0)
        {
            return Err(EvechainError::Validation(format!(
                "terminal loan obligation {} still carries outstanding debt or backing",
                tag.loan_id
            )));
        }
        if tag.status == LoanObligationStatus::Active {
            for (wallet_id, amount) in &tag.holdings {
                let key = (tag.token_id.clone(), wallet_id.clone());
                let current = aggregate_backing.get(&key).copied().unwrap_or(0);
                aggregate_backing.insert(
                    key,
                    current.checked_add(*amount).ok_or_else(|| {
                        EvechainError::Validation("aggregate loan backing overflow".to_string())
                    })?,
                );
            }
        }
    }

    for ((token_id, wallet_id), encumbered) in aggregate_backing {
        let available = state
            .get_balance(&token_id, &wallet_id)
            .map(|record| record.vector.token)
            .unwrap_or(0);
        if encumbered > available {
            return Err(EvechainError::Validation(format!(
                "loan obligations encumber {encumbered} {token_id} units in wallet {wallet_id}, but the wallet holds only {available}"
            )));
        }
    }
    Ok(())
}

pub fn reconcile_loan_obligation_delta(
    state: &mut NetworkLedgerState,
    previous: &VLoanEntity,
    current: &VLoanEntity,
    timestamp_ms: u64,
) -> EResult<()> {
    let legacy_protocol = state.protocol_version == LEGACY_PROTOCOL_VERSION;
    if current.loan_id != previous.loan_id
        || current.token_id != previous.token_id
        || current.borrower_wallet_id != previous.borrower_wallet_id
    {
        return Err(EvechainError::Validation(
            "loan obligation identity cannot change during reconciliation".to_string(),
        ));
    }
    let disbursed_delta = if legacy_protocol {
        current
            .disbursed_amount
            .saturating_sub(previous.disbursed_amount)
    } else {
        current
            .disbursed_amount
            .checked_sub(previous.disbursed_amount)
            .ok_or_else(|| {
                EvechainError::Validation("loan disbursed amount cannot decrease".to_string())
            })?
    };
    let interest_delta = if legacy_protocol {
        current
            .accrued_interest
            .saturating_sub(previous.accrued_interest)
    } else {
        current
            .accrued_interest
            .checked_sub(previous.accrued_interest)
            .ok_or_else(|| {
                EvechainError::Validation("loan accrued interest cannot decrease".to_string())
            })?
    };
    let obligation_delta = disbursed_delta
        .checked_add(interest_delta)
        .ok_or_else(|| EvechainError::Validation("loan obligation delta overflow".to_string()))?;
    let repaid_delta = if legacy_protocol {
        current.repaid_amount.saturating_sub(previous.repaid_amount)
    } else {
        current
            .repaid_amount
            .checked_sub(previous.repaid_amount)
            .ok_or_else(|| {
                EvechainError::Validation("loan repaid amount cannot decrease".to_string())
            })?
    };

    if obligation_delta > 0 {
        let tag = state
            .loan_obligations
            .entry(current.loan_id.clone())
            .or_insert_with(|| LoanObligationTag {
                loan_id: current.loan_id.clone(),
                token_id: current.token_id.clone(),
                borrower_wallet_id: current.borrower_wallet_id.clone(),
                outstanding_amount: 0,
                unbacked_amount: 0,
                holdings: BTreeMap::new(),
                due_at_ms: current.maturity_at_ms,
                status: LoanObligationStatus::Active,
                created_at_ms: timestamp_ms,
                version: 0,
            });
        if tag.token_id != current.token_id || tag.borrower_wallet_id != current.borrower_wallet_id
        {
            return Err(EvechainError::Validation(
                "loan obligation tag identity does not match its loan".to_string(),
            ));
        }
        tag.outstanding_amount = tag
            .outstanding_amount
            .checked_add(obligation_delta)
            .ok_or_else(|| {
                EvechainError::Validation("loan obligation amount overflow".to_string())
            })?;
        let represented_amount = if legacy_protocol {
            // Preserve the v2.1 replay semantics exactly. Legacy records treated
            // accrued interest as tagged exposure; the v2.2 activation migration
            // deterministically reconciles those tags against actual balances.
            obligation_delta
        } else {
            // v2.2 tags only principal as transferable token backing. Interest
            // increases debt without minting token units.
            tag.unbacked_amount =
                tag.unbacked_amount
                    .checked_add(interest_delta)
                    .ok_or_else(|| {
                        EvechainError::Validation("unbacked loan obligation overflow".to_string())
                    })?;
            disbursed_delta
        };
        if represented_amount > 0 {
            let held = tag
                .holdings
                .entry(current.borrower_wallet_id.clone())
                .or_default();
            *held = held.checked_add(represented_amount).ok_or_else(|| {
                EvechainError::Validation("loan obligation holding overflow".to_string())
            })?;
        }
        tag.due_at_ms = current.maturity_at_ms;
        tag.status = LoanObligationStatus::Active;
        tag.version = tag.version.checked_add(1).ok_or_else(|| {
            EvechainError::Validation("loan obligation version overflow".to_string())
        })?;
    }

    if repaid_delta > 0 {
        let Some(tag) = state.loan_obligations.get_mut(&current.loan_id) else {
            if legacy_protocol {
                return Ok(());
            }
            return Err(EvechainError::Validation(format!(
                "loan {} has a repayment delta but no obligation tag",
                current.loan_id
            )));
        };
        if !legacy_protocol && repaid_delta > tag.outstanding_amount {
            return Err(EvechainError::Validation(
                "loan repayment exceeds the recorded outstanding obligation".to_string(),
            ));
        }
        let released_total = if legacy_protocol {
            repaid_delta.min(tag.outstanding_amount)
        } else {
            repaid_delta
        };
        let mut remaining = released_total;
        let mut holders: Vec<String> = tag.holdings.keys().cloned().collect();
        holders.sort_by(|a, b| {
            let a_borrower = a == &tag.borrower_wallet_id;
            let b_borrower = b == &tag.borrower_wallet_id;
            b_borrower.cmp(&a_borrower).then_with(|| a.cmp(b))
        });
        for wallet_id in holders {
            if remaining == 0 {
                break;
            }
            let held = tag.holdings.get(&wallet_id).copied().unwrap_or(0);
            let released = held.min(remaining);
            let next = held.checked_sub(released).ok_or_else(|| {
                EvechainError::Validation("loan obligation holding underflow".to_string())
            })?;
            if next == 0 {
                tag.holdings.remove(&wallet_id);
            } else {
                tag.holdings.insert(wallet_id, next);
            }
            remaining = remaining.saturating_sub(released);
        }
        if !legacy_protocol {
            let released_unbacked = remaining.min(tag.unbacked_amount);
            tag.unbacked_amount = tag
                .unbacked_amount
                .checked_sub(released_unbacked)
                .ok_or_else(|| {
                    EvechainError::Validation("unbacked loan obligation underflow".to_string())
                })?;
            remaining = remaining.saturating_sub(released_unbacked);
            if remaining > 0 {
                return Err(EvechainError::Validation(
                    "loan repayment exceeds tagged and unbacked outstanding exposure".to_string(),
                ));
            }
        }
        tag.outstanding_amount = tag
            .outstanding_amount
            .checked_sub(released_total)
            .ok_or_else(|| EvechainError::Validation("loan obligation underflow".to_string()))?;
        if tag.outstanding_amount == 0 {
            tag.status = LoanObligationStatus::Repaid;
            tag.holdings.clear();
            tag.unbacked_amount = 0;
        }
        tag.version = tag.version.checked_add(1).ok_or_else(|| {
            EvechainError::Validation("loan obligation version overflow".to_string())
        })?;
    }
    Ok(())
}

pub fn propagate_loan_obligations_for_transfer(
    state: &mut NetworkLedgerState,
    token_id: &str,
    from_wallet_id: &str,
    to_wallet_id: &str,
    gross_amount: u128,
    net_received: u128,
    reward_allocations: &[crate::rewards::ResourceRewardAllocation],
) -> EResult<Vec<LoanObligationTransfer>> {
    if gross_amount == 0 || from_wallet_id == to_wallet_id {
        return Ok(Vec::new());
    }
    let mut recipients = BTreeMap::<String, u128>::new();
    if net_received > 0 {
        recipients.insert(to_wallet_id.to_string(), net_received);
    }
    for allocation in reward_allocations {
        let amount = allocation.amount.parse::<u128>().map_err(|error| {
            EvechainError::Serialization(format!("invalid reward allocation amount: {error}"))
        })?;
        if amount > 0 {
            let current = recipients.get(&allocation.wallet_id).copied().unwrap_or(0);
            recipients.insert(
                allocation.wallet_id.clone(),
                current.checked_add(amount).ok_or_else(|| {
                    EvechainError::Validation("obligation recipient amount overflow".to_string())
                })?,
            );
        }
    }
    let delivered_total = recipients.values().try_fold(0u128, |sum, amount| {
        sum.checked_add(*amount).ok_or_else(|| {
            EvechainError::Validation("obligation recipient total overflow".to_string())
        })
    })?;
    if delivered_total > gross_amount {
        return Err(EvechainError::Validation(
            "obligation recipient value exceeds gross transfer amount".to_string(),
        ));
    }
    if delivered_total == 0 {
        return Ok(Vec::new());
    }
    let mut eligible: Vec<(u64, String)> = state
        .loan_obligations
        .values()
        .filter(|tag| {
            tag.token_id == token_id
                && tag.status == LoanObligationStatus::Active
                && tag.holdings.get(from_wallet_id).copied().unwrap_or(0) > 0
        })
        .map(|tag| (tag.due_at_ms.unwrap_or(u64::MAX), tag.loan_id.clone()))
        .collect();
    eligible.sort();
    let is_v2_2 = state.protocol_version == PROTOCOL_VERSION;
    let mut results = Vec::new();
    let mut remaining_gross = gross_amount;
    for (_, loan_id) in eligible {
        if remaining_gross == 0 {
            break;
        }
        let snapshot = state
            .loan_obligations
            .get(&loan_id)
            .cloned()
            .ok_or_else(|| {
                EvechainError::NotFound(format!("loan obligation {loan_id} not found"))
            })?;
        let held = snapshot.holdings.get(from_wallet_id).copied().unwrap_or(0);
        let gross_tagged = held.min(remaining_gross);
        if gross_tagged == 0 {
            continue;
        }
        remaining_gross = remaining_gross.checked_sub(gross_tagged).ok_or_else(|| {
            EvechainError::Validation("remaining loan-tagged transfer underflow".to_string())
        })?;
        let delivered_tagged = gross_tagged.checked_mul(delivered_total).ok_or_else(|| {
            EvechainError::Validation("tagged delivery multiplication overflow".to_string())
        })? / gross_amount;
        let mut remaining_distribution = delivered_tagged;
        let recipient_items: Vec<(String, u128)> = recipients
            .iter()
            .map(|(wallet, amount)| (wallet.clone(), *amount))
            .collect();
        let mut distributions = BTreeMap::new();
        for (index, (wallet_id, recipient_amount)) in recipient_items.iter().enumerate() {
            let share = if index + 1 == recipient_items.len() {
                remaining_distribution
            } else {
                delivered_tagged
                    .checked_mul(*recipient_amount)
                    .ok_or_else(|| EvechainError::Validation("tagged share overflow".to_string()))?
                    / delivered_total
            };
            if share > 0 {
                distributions.insert(wallet_id.clone(), share);
                remaining_distribution =
                    remaining_distribution.checked_sub(share).ok_or_else(|| {
                        EvechainError::Validation("tagged distribution underflow".to_string())
                    })?;
            }
        }
        let tag = state.loan_obligations.get_mut(&loan_id).ok_or_else(|| {
            EvechainError::NotFound(format!("loan obligation {loan_id} not found"))
        })?;
        if is_v2_2 {
            let unbacked_delta = gross_tagged.checked_sub(delivered_tagged).ok_or_else(|| {
                EvechainError::Validation(
                    "tagged delivery exceeds the tagged source amount".to_string(),
                )
            })?;
            tag.unbacked_amount =
                tag.unbacked_amount
                    .checked_add(unbacked_delta)
                    .ok_or_else(|| {
                        EvechainError::Validation("unbacked obligation amount overflow".to_string())
                    })?;
        }
        let next_source = held.checked_sub(gross_tagged).ok_or_else(|| {
            EvechainError::Validation("source obligation holding underflow".to_string())
        })?;
        if next_source == 0 {
            tag.holdings.remove(from_wallet_id);
        } else {
            tag.holdings.insert(from_wallet_id.to_string(), next_source);
        }
        for (wallet_id, share) in &distributions {
            let current = tag.holdings.get(wallet_id).copied().unwrap_or(0);
            tag.holdings.insert(
                wallet_id.clone(),
                current.checked_add(*share).ok_or_else(|| {
                    EvechainError::Validation("destination obligation holding overflow".to_string())
                })?,
            );
        }
        tag.version = tag.version.checked_add(1).ok_or_else(|| {
            EvechainError::Validation("loan obligation version overflow".to_string())
        })?;
        results.push(LoanObligationTransfer {
            loan_id,
            gross_tagged_amount: gross_tagged,
            delivered_tagged_amount: delivered_tagged,
            distributions,
        });
    }
    Ok(results)
}

pub fn recover_tagged_loan_vectors(
    state: &mut NetworkLedgerState,
    loan_id: &str,
    lender_wallet_id: &str,
    maximum_amount: u128,
    timestamp_ms: u64,
) -> EResult<u128> {
    let snapshot = state
        .loan_obligations
        .get(loan_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("loan obligation {loan_id} not found")))?;
    if snapshot.status != LoanObligationStatus::Active {
        return Ok(0);
    }
    let mut holders: Vec<(String, u128)> = snapshot
        .holdings
        .iter()
        .map(|(wallet_id, amount)| (wallet_id.clone(), *amount))
        .collect();
    holders.sort_by(|(a, _), (b, _)| {
        let a_borrower = a == &snapshot.borrower_wallet_id;
        let b_borrower = b == &snapshot.borrower_wallet_id;
        b_borrower.cmp(&a_borrower).then_with(|| a.cmp(b))
    });
    let mut remaining = maximum_amount.min(snapshot.outstanding_amount);
    let mut recovered = 0u128;
    for (wallet_id, tagged_amount) in holders {
        if remaining == 0 {
            break;
        }
        if wallet_id == lender_wallet_id {
            continue;
        }
        let available = state
            .get_balance(&snapshot.token_id, &wallet_id)
            .map(|balance| balance.vector.token)
            .unwrap_or(0);
        let amount = tagged_amount.min(available).min(remaining);
        if amount == 0 {
            continue;
        }
        move_loan_escrow_balance(
            state,
            &snapshot.token_id,
            &wallet_id,
            lender_wallet_id,
            amount,
            timestamp_ms,
        )?;
        let tag = state.loan_obligations.get_mut(loan_id).ok_or_else(|| {
            EvechainError::NotFound(format!("loan obligation {loan_id} not found"))
        })?;
        let held = tag.holdings.get(&wallet_id).copied().unwrap_or(0);
        let next = held.checked_sub(amount).ok_or_else(|| {
            EvechainError::Validation("recovered obligation holding underflow".to_string())
        })?;
        if next == 0 {
            tag.holdings.remove(&wallet_id);
        } else {
            tag.holdings.insert(wallet_id, next);
        }
        tag.outstanding_amount = tag.outstanding_amount.checked_sub(amount).ok_or_else(|| {
            EvechainError::Validation("recovered obligation total underflow".to_string())
        })?;
        recovered = recovered
            .checked_add(amount)
            .ok_or_else(|| EvechainError::Validation("recovered amount overflow".to_string()))?;
        remaining = remaining.saturating_sub(amount);
    }
    if recovered > 0 {
        let tag = state.loan_obligations.get_mut(loan_id).ok_or_else(|| {
            EvechainError::NotFound(format!("loan obligation {loan_id} not found"))
        })?;
        if tag.outstanding_amount == 0 {
            tag.status = LoanObligationStatus::Recovered;
            tag.holdings.clear();
        }
        tag.version = tag.version.checked_add(1).ok_or_else(|| {
            EvechainError::Validation("loan obligation version overflow".to_string())
        })?;
    }
    Ok(recovered)
}

#[allow(clippy::too_many_arguments)]
pub fn apply_create_loan(
    state: &mut NetworkLedgerState,
    name: &str,
    token_ref: &str,
    lender_wallet_ref: &str,
    borrower_wallet_ref: &str,
    principal: u128,
    collateral: u128,
    interest_bps: u16,
    maturity_at_ms: Option<u64>,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(VLoanEntity, LedgerEvent)> {
    let mut staged = state.clone();
    let result = apply_create_loan_inner(
        &mut staged,
        name,
        token_ref,
        lender_wallet_ref,
        borrower_wallet_ref,
        principal,
        collateral,
        interest_bps,
        maturity_at_ms,
        actor_pubkey,
        timestamp_ms,
    )?;
    crate::supply::verify_all_economic_supply_conservation(&staged)?;
    *state = staged;
    Ok(result)
}

#[allow(clippy::too_many_arguments)]
fn apply_create_loan_inner(
    state: &mut NetworkLedgerState,
    name: &str,
    token_ref: &str,
    lender_wallet_ref: &str,
    borrower_wallet_ref: &str,
    principal: u128,
    collateral: u128,
    interest_bps: u16,
    maturity_at_ms: Option<u64>,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(VLoanEntity, LedgerEvent)> {
    if principal == 0 {
        return Err(EvechainError::Validation(
            "loan principal must be > 0".to_string(),
        ));
    }
    if interest_bps > 10_000 {
        return Err(EvechainError::Validation(
            "interest_bps must be <= 10000".to_string(),
        ));
    }
    if let Some(mat) = maturity_at_ms {
        if timestamp_ms >= mat {
            return Err(EvechainError::Validation(
                "loan maturity_at_ms must be in the future".to_string(),
            ));
        }
    }

    let token = verify_token_exists(state, token_ref)?.clone();
    let lender = verify_wallet_exists(state, lender_wallet_ref)?.clone();
    let borrower = verify_wallet_exists(state, borrower_wallet_ref)?.clone();

    if lender.wallet_id == borrower.wallet_id {
        return Err(EvechainError::Validation(
            "lender and borrower wallets must differ".to_string(),
        ));
    }

    let borrower_ok = verify_loan_interaction(
        state,
        &borrower.wallet_id,
        &token.token_id,
        actor_pubkey,
        Some(principal),
        timestamp_ms,
    )
    .is_ok();
    if !borrower_ok {
        return Err(EvechainError::Authorization(
            "loan creation requires explicit borrower wallet LoanInteract authorization; lender authorization alone cannot create borrower obligations"
                .to_string(),
        ));
    }

    let unsecured_principal = principal.saturating_sub(collateral);
    if unsecured_principal > 0 {
        let capacity = compute_borrowing_power_with_reserved_balance(
            state,
            &borrower.wallet_id,
            &token.token_id,
            timestamp_ms,
            collateral,
        )?;
        if unsecured_principal > capacity.available_unsecured_capacity {
            return Err(EvechainError::Validation(format!(
                "unsecured portion {unsecured_principal} exceeds remaining AuthRatio-and-flow capacity {} (limit {}, existing exposure {}, AuthRatio {} bps, confidence {} bps)",
                capacity.available_unsecured_capacity,
                capacity.maximum_unsecured_principal,
                capacity.existing_unsecured_exposure,
                capacity.auth_ratio_bps,
                capacity.auth_confidence_bps
            )));
        }
    }

    let nonce = (state.loans.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("loan nonce overflow".to_string()))?;
    let loan_id = derive_loan_id(name, actor_pubkey, nonce);

    if collateral > 0 {
        let escrow_id = loan_escrow_wallet_id(&loan_id);
        crate::economy::move_wallet_asset(
            state,
            crate::economy::WalletAssetMovementRequest {
                asset: &EconomicAsset::Token(token.token_id.clone()),
                from_wallet_id: &borrower.wallet_id,
                to_wallet_id: &escrow_id,
                actor_pubkey: actor_pubkey,
                permission: WalletPermission::LoanInteract,
                amount: collateral,
                timestamp_ms: timestamp_ms,
            },
        )?;
        if !verify_token_supply_conservation(state, &token.token_id)? {
            return Err(EvechainError::Validation(
                "token supply conservation check failed during collateral lock".to_string(),
            ));
        }
    }

    let loan = VLoanEntity {
        loan_id: loan_id.clone(),
        name: name.trim().to_string(),
        token_id: token.token_id.clone(),
        collateral_token_id: token.token_id,
        lender_wallet_id: lender.wallet_id,
        borrower_wallet_id: borrower.wallet_id,
        lender_pubkey: lender.owner_pubkey,
        borrower_pubkey: borrower.owner_pubkey,
        principal,
        disbursed_amount: 0,
        obligations_recovered: 0,
        collateral_locked: collateral,
        repaid_amount: 0,
        accrued_interest: 0,
        interest_bps,
        maturity_at_ms,
        defaulted: false,
        repayment_history: Vec::new(),
        status: LoanStatus::Created,
        creator_pubkey: actor_pubkey.to_string(),
        created_at_ms: timestamp_ms,
        version: 1,
    };

    state.loans.insert(loan_id.clone(), loan.clone());
    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let after_hash = blake3_hex(&canonical_json_bytes(&loan)?);
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "loan",
        &loan_id,
        "LOAN_CREATE",
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        serde_json::to_value(&loan).map_err(|e| EvechainError::Serialization(e.to_string()))?,
        "",
        after_hash,
    )?;
    state.events.push(event.clone());
    Ok((loan, event))
}

pub fn apply_execute_loan(
    state: &mut NetworkLedgerState,
    loan_ref: &str,
    action: &str,
    amount: u128,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(VLoanEntity, Vec<LedgerEvent>)> {
    let mut staged = state.clone();
    let result = apply_execute_loan_inner(
        &mut staged,
        loan_ref,
        action,
        amount,
        actor_pubkey,
        timestamp_ms,
    )?;
    crate::supply::verify_all_economic_supply_conservation(&staged)?;
    *state = staged;
    Ok(result)
}

fn apply_execute_loan_inner(
    state: &mut NetworkLedgerState,
    loan_ref: &str,
    action: &str,
    amount: u128,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(VLoanEntity, Vec<LedgerEvent>)> {
    let mut loan = state
        .loans
        .get(loan_ref)
        .or_else(|| {
            state
                .loans
                .values()
                .find(|l| l.name.eq_ignore_ascii_case(loan_ref))
        })
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("loan `{loan_ref}` not found")))?;

    let previous_loan = loan.clone();
    let lender = verify_wallet_exists(state, &loan.lender_wallet_id)?.clone();
    let borrower = verify_wallet_exists(state, &loan.borrower_wallet_id)?.clone();

    let before_hash = blake3_hex(&canonical_json_bytes(&loan)?);
    let mut events = Vec::new();
    let norm = action.trim().to_ascii_lowercase();

    match norm.as_str() {
        "cancel" => {
            if loan.status != LoanStatus::Created || loan.disbursed_amount != 0 {
                return Err(EvechainError::Validation(
                    "only an unfunded Created loan can be cancelled".to_string(),
                ));
            }
            let borrower_authorized = verify_loan_interaction(
                state,
                &borrower.wallet_id,
                &loan.token_id,
                actor_pubkey,
                None,
                timestamp_ms,
            )
            .is_ok();
            let lender_authorized = verify_loan_interaction(
                state,
                &lender.wallet_id,
                &loan.token_id,
                actor_pubkey,
                None,
                timestamp_ms,
            )
            .is_ok();
            if !borrower_authorized && !lender_authorized {
                return Err(EvechainError::Authorization(
                    "loan cancellation requires lender or borrower LoanInteract authorization"
                        .to_string(),
                ));
            }
            if loan.collateral_locked > 0 {
                let escrow_id = loan_escrow_wallet_id(&loan.loan_id);
                let collateral = loan.collateral_locked;
                let collateral_token = if loan.collateral_token_id.is_empty() {
                    loan.token_id.as_str()
                } else {
                    loan.collateral_token_id.as_str()
                };
                move_loan_escrow_balance(
                    state,
                    collateral_token,
                    &escrow_id,
                    &loan.borrower_wallet_id,
                    collateral,
                    timestamp_ms,
                )?;
                loan.collateral_locked = 0;
                if !verify_token_supply_conservation(state, collateral_token)? {
                    return Err(EvechainError::Validation(
                        "token supply conservation check failed releasing cancelled loan collateral"
                            .to_string(),
                    ));
                }
            }
            loan.status = LoanStatus::Cancelled;
        }
        "fund" => {
            if loan
                .maturity_at_ms
                .is_some_and(|maturity| timestamp_ms >= maturity)
            {
                return Err(EvechainError::Validation(
                    "cannot fund a loan at or after its maturity".to_string(),
                ));
            }
            if loan.status != LoanStatus::Created {
                return Err(EvechainError::Validation("loan already funded".to_string()));
            }
            let draw_amt = if amount == 0 { loan.principal } else { amount };
            if draw_amt == 0 || draw_amt > loan.principal {
                return Err(EvechainError::Validation(format!(
                    "loan fund amount `{draw_amt}` must be in 1..={}",
                    loan.principal
                )));
            }
            verify_loan_interaction(
                state,
                &lender.wallet_id,
                &loan.token_id,
                actor_pubkey,
                Some(draw_amt),
                timestamp_ms,
            )?;
            let (_, _, _, tx_ev) = apply_protocol_settlement_transfer(
                state,
                &loan.token_id,
                &loan.lender_wallet_id,
                &loan.borrower_wallet_id,
                draw_amt,
                actor_pubkey,
                timestamp_ms,
            )?;
            events.push(tx_ev);
            loan.disbursed_amount = draw_amt;
            let interest = draw_amt
                .checked_mul(loan.interest_bps as u128)
                .ok_or_else(|| EvechainError::Validation("loan interest overflow".to_string()))?
                / 10_000;
            loan.accrued_interest =
                loan.accrued_interest.checked_add(interest).ok_or_else(|| {
                    EvechainError::Validation("accrued interest overflow".to_string())
                })?;
            loan.status = LoanStatus::Active;
        }
        "draw" => {
            if loan
                .maturity_at_ms
                .is_some_and(|maturity| timestamp_ms >= maturity)
            {
                return Err(EvechainError::Validation(
                    "cannot draw against a loan at or after its maturity".to_string(),
                ));
            }
            if loan.status != LoanStatus::Created && loan.status != LoanStatus::Active {
                return Err(EvechainError::Validation(
                    "loan cannot be drawn after settlement or liquidation".to_string(),
                ));
            }
            let remaining_facility = loan
                .principal
                .checked_sub(loan.disbursed_amount)
                .ok_or_else(|| {
                    EvechainError::Validation("disbursed exceeds principal".to_string())
                })?;
            if remaining_facility == 0 {
                return Err(EvechainError::Validation(
                    "loan principal facility is already fully disbursed".to_string(),
                ));
            }
            let draw_amt = if amount == 0 {
                remaining_facility
            } else {
                amount
            };
            if draw_amt == 0 || draw_amt > remaining_facility {
                return Err(EvechainError::Validation(format!(
                    "loan draw amount `{draw_amt}` exceeds remaining authorized principal `{remaining_facility}`"
                )));
            }
            verify_loan_interaction(
                state,
                &lender.wallet_id,
                &loan.token_id,
                actor_pubkey,
                Some(draw_amt),
                timestamp_ms,
            )?;
            let (_, _, _, tx_ev) = apply_protocol_settlement_transfer(
                state,
                &loan.token_id,
                &loan.lender_wallet_id,
                &loan.borrower_wallet_id,
                draw_amt,
                actor_pubkey,
                timestamp_ms,
            )?;
            events.push(tx_ev);
            loan.disbursed_amount =
                loan.disbursed_amount.checked_add(draw_amt).ok_or_else(|| {
                    EvechainError::Validation("disbursed_amount overflow".to_string())
                })?;
            let interest = draw_amt
                .checked_mul(loan.interest_bps as u128)
                .ok_or_else(|| EvechainError::Validation("loan interest overflow".to_string()))?
                / 10_000;
            loan.accrued_interest =
                loan.accrued_interest.checked_add(interest).ok_or_else(|| {
                    EvechainError::Validation("accrued interest overflow".to_string())
                })?;
            loan.status = LoanStatus::Active;
        }
        "repay" => {
            if loan.status != LoanStatus::Active {
                return Err(EvechainError::Validation(
                    "loan must be Active before repayment".to_string(),
                ));
            }
            verify_loan_interaction(
                state,
                &borrower.wallet_id,
                &loan.token_id,
                actor_pubkey,
                None,
                timestamp_ms,
            )?;
            let base_principal = if loan.disbursed_amount > 0 {
                loan.disbursed_amount
            } else {
                loan.principal
            };
            let total_owed = base_principal
                .checked_add(loan.accrued_interest)
                .ok_or_else(|| EvechainError::Validation("loan total owed overflow".to_string()))?;
            let already_settled = loan
                .repaid_amount
                .checked_add(loan.obligations_recovered)
                .ok_or_else(|| {
                    EvechainError::Validation("loan settled amount overflow".to_string())
                })?;
            let remaining = total_owed.checked_sub(already_settled).ok_or_else(|| {
                EvechainError::Validation("loan settled amount exceeds total owed".to_string())
            })?;
            if remaining == 0 {
                return Err(EvechainError::Validation(
                    "loan is already fully repaid".to_string(),
                ));
            }
            let repay_amt = if amount == 0 { remaining } else { amount };
            if repay_amt > remaining {
                return Err(EvechainError::Validation(format!(
                    "repayment amount `{repay_amt}` exceeds remaining owed `{remaining}`"
                )));
            }
            let (_, _, _, tx_ev) = apply_protocol_settlement_transfer(
                state,
                &loan.token_id,
                &loan.borrower_wallet_id,
                &loan.lender_wallet_id,
                repay_amt,
                actor_pubkey,
                timestamp_ms,
            )?;
            events.push(tx_ev);
            loan.repaid_amount = loan
                .repaid_amount
                .checked_add(repay_amt)
                .ok_or_else(|| EvechainError::Validation("repaid_amount overflow".to_string()))?;
            loan.repayment_history.push(LoanRepaymentRecord {
                amount: repay_amt,
                actor_pubkey: actor_pubkey.to_string(),
                timestamp_ms,
            });
            let settled_total = loan
                .repaid_amount
                .checked_add(loan.obligations_recovered)
                .ok_or_else(|| {
                    EvechainError::Validation("loan settled total overflow".to_string())
                })?;
            if settled_total >= total_owed {
                loan.status = LoanStatus::Repaid;
                if loan.collateral_locked > 0 {
                    let escrow_id = loan_escrow_wallet_id(&loan.loan_id);
                    let col = loan.collateral_locked;
                    let c_token = if loan.collateral_token_id.is_empty() {
                        loan.token_id.as_str()
                    } else {
                        loan.collateral_token_id.as_str()
                    };
                    move_loan_escrow_balance(
                        state,
                        c_token,
                        &escrow_id,
                        &loan.borrower_wallet_id,
                        col,
                        timestamp_ms,
                    )?;
                    loan.collateral_locked = 0;
                    if !verify_token_supply_conservation(state, c_token)? {
                        return Err(EvechainError::Validation(
                            "token supply conservation check failed releasing collateral"
                                .to_string(),
                        ));
                    }
                }
            }
        }
        "default" => {
            if loan.status != LoanStatus::Active {
                return Err(EvechainError::Validation(
                    "only active loans can transition to defaulted".to_string(),
                ));
            }
            if loan.defaulted {
                return Err(EvechainError::Validation(
                    "loan is already marked defaulted".to_string(),
                ));
            }
            verify_loan_interaction(
                state,
                &lender.wallet_id,
                &loan.token_id,
                actor_pubkey,
                None,
                timestamp_ms,
            )?;
            match loan.maturity_at_ms {
                Some(mat) if timestamp_ms >= mat => {
                    loan.defaulted = true;
                }
                Some(mat) => {
                    return Err(EvechainError::Validation(format!(
                        "cannot mark loan `{}` defaulted before maturity_at_ms {mat}",
                        loan.name
                    )));
                }
                None => {
                    return Err(EvechainError::Validation(format!(
                        "cannot mark loan `{}` defaulted without an explicit matured schedule",
                        loan.name
                    )));
                }
            }
        }
        "recover" => {
            if loan.status != LoanStatus::Active || !loan.defaulted {
                return Err(EvechainError::Validation(
                    "tagged vector recovery requires an active defaulted loan".to_string(),
                ));
            }
            verify_loan_interaction(
                state,
                &lender.wallet_id,
                &loan.token_id,
                actor_pubkey,
                None,
                timestamp_ms,
            )?;
            let recovered = recover_tagged_loan_vectors(
                state,
                &loan.loan_id,
                &loan.lender_wallet_id,
                u128::MAX,
                timestamp_ms,
            )?;
            if recovered == 0 {
                return Err(EvechainError::Validation(
                    "there are no recoverable tagged vectors for this loan".to_string(),
                ));
            }
            loan.obligations_recovered = loan
                .obligations_recovered
                .checked_add(recovered)
                .ok_or_else(|| {
                    EvechainError::Validation("recovered obligation total overflow".to_string())
                })?;
            let base_principal = if loan.disbursed_amount > 0 {
                loan.disbursed_amount
            } else {
                loan.principal
            };
            let total_owed = base_principal
                .checked_add(loan.accrued_interest)
                .ok_or_else(|| EvechainError::Validation("loan total owed overflow".to_string()))?;
            let settled_total = loan
                .repaid_amount
                .checked_add(loan.obligations_recovered)
                .ok_or_else(|| {
                    EvechainError::Validation("loan settled total overflow".to_string())
                })?;
            if settled_total >= total_owed {
                loan.status = LoanStatus::Repaid;
                if loan.collateral_locked > 0 {
                    let escrow_id = loan_escrow_wallet_id(&loan.loan_id);
                    let collateral = loan.collateral_locked;
                    let collateral_token = if loan.collateral_token_id.is_empty() {
                        loan.token_id.as_str()
                    } else {
                        loan.collateral_token_id.as_str()
                    };
                    move_loan_escrow_balance(
                        state,
                        collateral_token,
                        &escrow_id,
                        &loan.borrower_wallet_id,
                        collateral,
                        timestamp_ms,
                    )?;
                    loan.collateral_locked = 0;
                    if !verify_token_supply_conservation(state, collateral_token)? {
                        return Err(EvechainError::Validation(
                            "token supply conservation failed releasing recovered loan collateral"
                                .to_string(),
                        ));
                    }
                }
            }
        }
        "liquidate" => {
            if loan.status != LoanStatus::Active {
                return Err(EvechainError::Validation(
                    "only active loans can liquidate".to_string(),
                ));
            }
            verify_loan_interaction(
                state,
                &lender.wallet_id,
                &loan.token_id,
                actor_pubkey,
                None,
                timestamp_ms,
            )?;
            if !loan.defaulted {
                return Err(EvechainError::Validation(
                    "loan must complete the explicit default transition before liquidation"
                        .to_string(),
                ));
            }
            let base_principal = if loan.disbursed_amount > 0 {
                loan.disbursed_amount
            } else {
                loan.principal
            };
            let total_owed = base_principal
                .checked_add(loan.accrued_interest)
                .ok_or_else(|| EvechainError::Validation("loan total owed overflow".to_string()))?;
            let settled_total = loan
                .repaid_amount
                .checked_add(loan.obligations_recovered)
                .ok_or_else(|| {
                    EvechainError::Validation("loan settled total overflow".to_string())
                })?;
            if settled_total >= total_owed {
                return Err(EvechainError::Validation(
                    "fully recovered or repaid loan cannot be liquidated".to_string(),
                ));
            }
            if loan.collateral_locked > 0 {
                let escrow_id = loan_escrow_wallet_id(&loan.loan_id);
                let col = loan.collateral_locked;
                let c_token = if loan.collateral_token_id.is_empty() {
                    loan.token_id.as_str()
                } else {
                    loan.collateral_token_id.as_str()
                };
                move_loan_escrow_balance(
                    state,
                    c_token,
                    &escrow_id,
                    &loan.lender_wallet_id,
                    col,
                    timestamp_ms,
                )?;
                loan.collateral_locked = 0;
                if !verify_token_supply_conservation(state, c_token)? {
                    return Err(EvechainError::Validation(
                        "token supply conservation check failed seizing collateral".to_string(),
                    ));
                }
            }
            loan.status = LoanStatus::Liquidated;
        }
        _ => {
            return Err(EvechainError::Validation(format!(
                "unsupported loan action `{action}`"
            )));
        }
    }

    loan.version = loan
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("loan version overflow".to_string()))?;
    reconcile_loan_obligation_delta(state, &previous_loan, &loan, timestamp_ms)?;
    state.loans.insert(loan.loan_id.clone(), loan.clone());
    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let after_hash = blake3_hex(&canonical_json_bytes(&loan)?);
    let loan_ev = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "loan",
        &loan.loan_id,
        format!("LOAN_{}", norm.to_ascii_uppercase()),
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        serde_json::to_value(&loan).map_err(|e| EvechainError::Serialization(e.to_string()))?,
        before_hash,
        after_hash,
    )?;
    state.events.push(loan_ev.clone());
    events.push(loan_ev);
    Ok((loan, events))
}

#[cfg(test)]
mod loan_obligation_tests {
    use super::*;

    fn empty_state() -> NetworkLedgerState {
        let genesis = crate::state::GenesisConfig::for_profile(
            NetworkProfile::Sandbox,
            "loan-obligation-test",
            "Loan Obligation Test",
            Vec::new(),
        );
        NetworkLedgerState::try_new(&genesis).unwrap()
    }

    fn insert_balance(
        state: &mut NetworkLedgerState,
        token_id: &str,
        wallet_id: &str,
        amount: u128,
    ) {
        let mut vector = TokenVector::zero();
        vector.token = amount;
        state.balances.insert(
            NetworkLedgerState::balance_key(token_id, wallet_id),
            TokenBalanceRecord {
                token_id: token_id.to_string(),
                wallet_id: wallet_id.to_string(),
                vector,
                updated_at_ms: 1,
                version: 1,
            },
        );
    }

    fn obligation_tag(
        loan_id: &str,
        wallet_id: &str,
        outstanding: u128,
        holdings: BTreeMap<String, u128>,
        due_at_ms: u64,
    ) -> LoanObligationTag {
        LoanObligationTag {
            loan_id: loan_id.to_string(),
            token_id: "token_1".to_string(),
            borrower_wallet_id: wallet_id.to_string(),
            outstanding_amount: outstanding,
            unbacked_amount: 0,
            holdings,
            due_at_ms: Some(due_at_ms),
            status: LoanObligationStatus::Active,
            created_at_ms: 1,
            version: 1,
        }
    }

    #[test]
    fn v22_migration_normalizes_legacy_loan_tags_against_wallet_balances() {
        let mut state = empty_state();
        state.tokens.insert("token_1".to_string(), test_token());
        insert_balance(&mut state, "token_1", "wallet_borrower", 100);
        insert_balance(&mut state, "token_1", "wallet_recipient", 30);
        state.loan_obligations.insert(
            "loan_early".to_string(),
            obligation_tag(
                "loan_early",
                "wallet_borrower",
                100,
                BTreeMap::from([("wallet_borrower".to_string(), 100)]),
                10,
            ),
        );
        state.loan_obligations.insert(
            "loan_late".to_string(),
            obligation_tag(
                "loan_late",
                "wallet_borrower",
                80,
                BTreeMap::from([("wallet_borrower".to_string(), 80)]),
                20,
            ),
        );
        state.loan_obligations.insert(
            "loan_recipient".to_string(),
            obligation_tag(
                "loan_recipient",
                "wallet_recipient",
                70,
                BTreeMap::from([("wallet_recipient".to_string(), 70)]),
                30,
            ),
        );

        let report = migrate_legacy_loan_obligation_backing(&mut state).unwrap();
        assert_eq!(
            report
                .iter()
                .map(|item| item.loan_id.as_str())
                .collect::<Vec<_>>(),
            vec!["loan_late", "loan_recipient"]
        );
        assert_eq!(
            state.loan_obligations["loan_early"].holdings["wallet_borrower"],
            100
        );
        assert_eq!(state.loan_obligations["loan_early"].unbacked_amount, 0);
        assert!(state.loan_obligations["loan_late"].holdings.is_empty());
        assert_eq!(state.loan_obligations["loan_late"].unbacked_amount, 80);
        assert_eq!(
            state.loan_obligations["loan_recipient"].holdings["wallet_recipient"],
            30
        );
        assert_eq!(state.loan_obligations["loan_recipient"].unbacked_amount, 40);
        verify_loan_obligation_invariants(&state).unwrap();
    }

    #[test]
    fn loan_obligation_invariants_reject_overencumbered_wallet_balances() {
        let mut state = empty_state();
        insert_balance(&mut state, "token_1", "wallet_borrower", 50);
        state.loan_obligations.insert(
            "loan_a".to_string(),
            obligation_tag(
                "loan_a",
                "wallet_borrower",
                40,
                BTreeMap::from([("wallet_borrower".to_string(), 40)]),
                10,
            ),
        );
        state.loan_obligations.insert(
            "loan_b".to_string(),
            obligation_tag(
                "loan_b",
                "wallet_borrower",
                20,
                BTreeMap::from([("wallet_borrower".to_string(), 20)]),
                20,
            ),
        );
        assert!(verify_loan_obligation_invariants(&state).is_err());

        state
            .loan_obligations
            .get_mut("loan_b")
            .unwrap()
            .unbacked_amount = 20;
        state
            .loan_obligations
            .get_mut("loan_b")
            .unwrap()
            .holdings
            .clear();
        verify_loan_obligation_invariants(&state).unwrap();
    }

    #[test]
    fn legacy_loan_replay_keeps_interest_in_historical_tagged_holdings() {
        let mut state = empty_state();
        state.protocol_version = LEGACY_PROTOCOL_VERSION.to_string();
        let previous = loan_fixture(0, 0, 0);
        let current = loan_fixture(100, 25, 0);
        reconcile_loan_obligation_delta(&mut state, &previous, &current, 2).unwrap();
        let tag = state.loan_obligations.get("loan_unbacked").unwrap();
        assert_eq!(tag.outstanding_amount, 125);
        assert_eq!(tag.holdings.get("wallet_borrower"), Some(&125));
        assert_eq!(tag.unbacked_amount, 0);
    }

    #[test]
    fn obligation_tags_follow_net_tokens_and_drain_rewards() {
        let mut state = empty_state();
        state.loan_obligations.insert(
            "loan_1".to_string(),
            LoanObligationTag {
                loan_id: "loan_1".to_string(),
                token_id: "token_1".to_string(),
                borrower_wallet_id: "wallet_borrower".to_string(),
                outstanding_amount: 500,
                unbacked_amount: 0,
                holdings: BTreeMap::from([("wallet_borrower".to_string(), 500)]),
                due_at_ms: Some(10_000),
                status: LoanObligationStatus::Active,
                created_at_ms: 1,
                version: 1,
            },
        );
        let rewards = vec![crate::rewards::ResourceRewardAllocation {
            policy_version: crate::rewards::RESOURCE_REWARD_POLICY_VERSION,
            role: "network_reserve".to_string(),
            wallet_id: "network_reserve".to_string(),
            beneficiary_pubkey: None,
            amount: "10".to_string(),
        }];

        let transfers = propagate_loan_obligations_for_transfer(
            &mut state,
            "token_1",
            "wallet_borrower",
            "wallet_recipient",
            100,
            90,
            &rewards,
        )
        .unwrap();

        assert_eq!(transfers.len(), 1);
        assert_eq!(transfers[0].gross_tagged_amount, 100);
        assert_eq!(transfers[0].delivered_tagged_amount, 100);
        assert_eq!(
            transfers[0].distributions.get("wallet_recipient"),
            Some(&90)
        );
        assert_eq!(transfers[0].distributions.get("network_reserve"), Some(&10));

        let tag = state.loan_obligations.get("loan_1").unwrap();
        assert_eq!(tag.outstanding_amount, 500);
        assert_eq!(tag.holdings.get("wallet_borrower"), Some(&400));
        assert_eq!(tag.holdings.get("wallet_recipient"), Some(&90));
        assert_eq!(tag.holdings.get("network_reserve"), Some(&10));
    }

    #[test]
    fn multiple_loan_tags_cannot_exceed_the_gross_transfer() {
        let mut state = empty_state();
        for (loan_id, due_at_ms) in [("loan_early", 100), ("loan_late", 200)] {
            state.loan_obligations.insert(
                loan_id.to_string(),
                LoanObligationTag {
                    loan_id: loan_id.to_string(),
                    token_id: "token_1".to_string(),
                    borrower_wallet_id: "wallet_borrower".to_string(),
                    outstanding_amount: 80,
                    unbacked_amount: 0,
                    holdings: BTreeMap::from([("wallet_borrower".to_string(), 80)]),
                    due_at_ms: Some(due_at_ms),
                    status: LoanObligationStatus::Active,
                    created_at_ms: 1,
                    version: 1,
                },
            );
        }

        let transfers = propagate_loan_obligations_for_transfer(
            &mut state,
            "token_1",
            "wallet_borrower",
            "wallet_recipient",
            100,
            100,
            &[],
        )
        .unwrap();

        assert_eq!(transfers.len(), 2);
        assert_eq!(transfers[0].loan_id, "loan_early");
        assert_eq!(transfers[0].gross_tagged_amount, 80);
        assert_eq!(transfers[1].loan_id, "loan_late");
        assert_eq!(transfers[1].gross_tagged_amount, 20);
        assert_eq!(
            transfers
                .iter()
                .map(|transfer| transfer.gross_tagged_amount)
                .sum::<u128>(),
            100
        );

        let early = state.loan_obligations.get("loan_early").unwrap();
        let late = state.loan_obligations.get("loan_late").unwrap();
        assert_eq!(early.holdings.get("wallet_borrower"), None);
        assert_eq!(late.holdings.get("wallet_borrower"), Some(&60));
        assert_eq!(early.holdings.get("wallet_recipient"), Some(&80));
        assert_eq!(late.holdings.get("wallet_recipient"), Some(&20));
    }

    #[test]
    fn repayment_releases_tagged_exposure_from_borrower_first() {
        let mut state = empty_state();
        state.loan_obligations.insert(
            "loan_2".to_string(),
            LoanObligationTag {
                loan_id: "loan_2".to_string(),
                token_id: "token_1".to_string(),
                borrower_wallet_id: "wallet_borrower".to_string(),
                outstanding_amount: 300,
                unbacked_amount: 0,
                holdings: BTreeMap::from([
                    ("wallet_borrower".to_string(), 100),
                    ("wallet_recipient".to_string(), 200),
                ]),
                due_at_ms: None,
                status: LoanObligationStatus::Active,
                created_at_ms: 1,
                version: 1,
            },
        );
        let previous = VLoanEntity {
            loan_id: "loan_2".to_string(),
            name: "loan".to_string(),
            token_id: "token_1".to_string(),
            collateral_token_id: "token_1".to_string(),
            lender_wallet_id: "wallet_lender".to_string(),
            borrower_wallet_id: "wallet_borrower".to_string(),
            lender_pubkey: "lender".to_string(),
            borrower_pubkey: "borrower".to_string(),
            principal: 300,
            disbursed_amount: 300,
            obligations_recovered: 0,
            collateral_locked: 0,
            repaid_amount: 0,
            accrued_interest: 0,
            interest_bps: 0,
            maturity_at_ms: None,
            defaulted: false,
            repayment_history: Vec::new(),
            status: LoanStatus::Active,
            creator_pubkey: "lender".to_string(),
            created_at_ms: 1,
            version: 1,
        };
        let mut current = previous.clone();
        current.repaid_amount = 150;

        reconcile_loan_obligation_delta(&mut state, &previous, &current, 2).unwrap();
        let tag = state.loan_obligations.get("loan_2").unwrap();
        assert_eq!(tag.outstanding_amount, 150);
        assert_eq!(tag.holdings.get("wallet_borrower"), None);
        assert_eq!(tag.holdings.get("wallet_recipient"), Some(&150));
        assert_eq!(tag.status, LoanObligationStatus::Active);
    }
    fn loan_fixture(
        disbursed_amount: u128,
        accrued_interest: u128,
        repaid_amount: u128,
    ) -> VLoanEntity {
        VLoanEntity {
            loan_id: "loan_unbacked".to_string(),
            name: "Unbacked Loan".to_string(),
            token_id: "token_1".to_string(),
            collateral_token_id: "token_1".to_string(),
            lender_wallet_id: "wallet_lender".to_string(),
            borrower_wallet_id: "wallet_borrower".to_string(),
            lender_pubkey: "lender".to_string(),
            borrower_pubkey: "borrower".to_string(),
            principal: 100,
            disbursed_amount,
            obligations_recovered: 0,
            collateral_locked: 0,
            repaid_amount,
            accrued_interest,
            interest_bps: 0,
            maturity_at_ms: Some(10_000),
            defaulted: false,
            repayment_history: Vec::new(),
            status: LoanStatus::Active,
            creator_pubkey: "lender".to_string(),
            created_at_ms: 1,
            version: 1,
        }
    }

    #[test]
    fn partial_tagged_recovery_is_deterministic_and_conserves_token_supply() {
        let mut state = empty_state();
        for (wallet_id, owner) in [
            ("wallet_borrower", "borrower"),
            ("wallet_recipient", "recipient"),
            ("wallet_lender", "lender"),
        ] {
            state
                .wallets
                .insert(wallet_id.to_string(), test_wallet(wallet_id, owner));
        }
        let mut token = test_token();
        token.initial_vector = TokenVector::new_four(80, 0, 0, 0);
        token.total_supply = 80;
        state.tokens.insert("token_1".to_string(), token);
        insert_balance(&mut state, "token_1", "wallet_borrower", 50);
        insert_balance(&mut state, "token_1", "wallet_recipient", 30);
        state.loan_obligations.insert(
            "loan_recovery".to_string(),
            obligation_tag(
                "loan_recovery",
                "wallet_borrower",
                80,
                BTreeMap::from([
                    ("wallet_borrower".to_string(), 50),
                    ("wallet_recipient".to_string(), 30),
                ]),
                1,
            ),
        );

        verify_loan_obligation_invariants(&state).unwrap();
        assert!(verify_token_supply_conservation(&state, "token_1").unwrap());

        let first =
            recover_tagged_loan_vectors(&mut state, "loan_recovery", "wallet_lender", 40, 10)
                .unwrap();
        assert_eq!(first, 40);
        assert_eq!(
            state
                .get_balance("token_1", "wallet_borrower")
                .unwrap()
                .vector
                .token,
            10
        );
        assert_eq!(
            state
                .get_balance("token_1", "wallet_recipient")
                .unwrap()
                .vector
                .token,
            30
        );
        assert_eq!(
            state
                .get_balance("token_1", "wallet_lender")
                .unwrap()
                .vector
                .token,
            40
        );
        let tag = state.loan_obligations.get("loan_recovery").unwrap();
        assert_eq!(tag.outstanding_amount, 40);
        assert_eq!(tag.holdings.get("wallet_borrower"), Some(&10));
        assert_eq!(tag.holdings.get("wallet_recipient"), Some(&30));
        verify_loan_obligation_invariants(&state).unwrap();
        assert!(verify_token_supply_conservation(&state, "token_1").unwrap());

        let second = recover_tagged_loan_vectors(
            &mut state,
            "loan_recovery",
            "wallet_lender",
            u128::MAX,
            11,
        )
        .unwrap();
        assert_eq!(second, 40);
        let tag = state.loan_obligations.get("loan_recovery").unwrap();
        assert_eq!(tag.outstanding_amount, 0);
        assert!(tag.holdings.is_empty());
        assert_eq!(tag.status, LoanObligationStatus::Recovered);
        assert_eq!(
            state
                .get_balance("token_1", "wallet_lender")
                .unwrap()
                .vector
                .token,
            80
        );
        verify_loan_obligation_invariants(&state).unwrap();
        assert!(verify_token_supply_conservation(&state, "token_1").unwrap());
    }

    #[test]
    fn loan_recovery_action_rechecks_authority_and_all_asset_invariants() {
        let mut state = empty_state();
        for (wallet_id, owner) in [
            ("wallet_borrower", "borrower"),
            ("wallet_recipient", "recipient"),
            ("wallet_lender", "lender"),
        ] {
            state
                .wallets
                .insert(wallet_id.to_string(), test_wallet(wallet_id, owner));
        }
        let mut token = test_token();
        token.initial_vector = TokenVector::new_four(80, 0, 0, 0);
        token.total_supply = 80;
        state.tokens.insert("token_1".to_string(), token);
        insert_balance(&mut state, "token_1", "wallet_borrower", 50);
        insert_balance(&mut state, "token_1", "wallet_recipient", 30);
        state.loan_obligations.insert(
            "loan_recovery".to_string(),
            obligation_tag(
                "loan_recovery",
                "wallet_borrower",
                80,
                BTreeMap::from([
                    ("wallet_borrower".to_string(), 50),
                    ("wallet_recipient".to_string(), 30),
                ]),
                1,
            ),
        );

        let mut loan = loan_fixture(80, 0, 0);
        loan.loan_id = "loan_recovery".to_string();
        loan.defaulted = true;
        loan.status = LoanStatus::Active;
        state.loans.insert(loan.loan_id.clone(), loan);

        let (updated, events) =
            apply_execute_loan(&mut state, "loan_recovery", "recover", 0, "lender", 10).unwrap();

        assert_eq!(updated.obligations_recovered, 80);
        assert_eq!(updated.status, LoanStatus::Repaid);
        assert_eq!(events.len(), 1);
        assert_eq!(
            state
                .get_balance("token_1", "wallet_lender")
                .unwrap()
                .vector
                .token,
            80
        );
        assert_eq!(
            state.loan_obligations["loan_recovery"].status,
            LoanObligationStatus::Recovered
        );
        verify_loan_obligation_invariants(&state).unwrap();
        assert!(verify_token_supply_conservation(&state, "token_1").unwrap());
        crate::supply::verify_all_economic_supply_conservation(&state).unwrap();
    }

    #[test]
    fn loan_interest_is_unbacked_and_fee_loss_does_not_create_recovery_claims() {
        let mut state = empty_state();
        let previous = loan_fixture(0, 0, 0);
        let with_interest = loan_fixture(100, 25, 0);
        reconcile_loan_obligation_delta(&mut state, &previous, &with_interest, 2).unwrap();

        let tag = state.loan_obligations.get("loan_unbacked").unwrap();
        assert_eq!(tag.outstanding_amount, 125);
        assert_eq!(tag.holdings.get("wallet_borrower"), Some(&100));
        assert_eq!(tag.unbacked_amount, 25);

        let after_interest_repayment = loan_fixture(100, 25, 110);
        reconcile_loan_obligation_delta(&mut state, &with_interest, &after_interest_repayment, 3)
            .unwrap();
        let tag = state.loan_obligations.get("loan_unbacked").unwrap();
        assert_eq!(tag.outstanding_amount, 15);
        assert_eq!(tag.holdings.get("wallet_borrower"), None);
        assert_eq!(tag.unbacked_amount, 15);

        let mut transfer_state = empty_state();
        transfer_state.loan_obligations.insert(
            "loan_fee".to_string(),
            LoanObligationTag {
                loan_id: "loan_fee".to_string(),
                token_id: "token_1".to_string(),
                borrower_wallet_id: "wallet_borrower".to_string(),
                outstanding_amount: 100,
                unbacked_amount: 0,
                holdings: BTreeMap::from([("wallet_borrower".to_string(), 100)]),
                due_at_ms: Some(10_000),
                status: LoanObligationStatus::Active,
                created_at_ms: 1,
                version: 1,
            },
        );
        let transfers = propagate_loan_obligations_for_transfer(
            &mut transfer_state,
            "token_1",
            "wallet_borrower",
            "wallet_recipient",
            100,
            90,
            &[],
        )
        .unwrap();
        assert_eq!(transfers[0].gross_tagged_amount, 100);
        assert_eq!(transfers[0].delivered_tagged_amount, 90);
        let tag = transfer_state.loan_obligations.get("loan_fee").unwrap();
        assert_eq!(tag.outstanding_amount, 100);
        assert_eq!(tag.holdings.get("wallet_recipient"), Some(&90));
        assert_eq!(tag.holdings.get("wallet_borrower"), None);
        assert_eq!(tag.unbacked_amount, 10);
    }

    #[test]
    fn loan_obligation_counters_must_be_monotonic_and_identity_stable() {
        let mut state = empty_state();
        let previous = loan_fixture(100, 10, 0);
        let mut decreased_interest = previous.clone();
        decreased_interest.accrued_interest = 9;
        assert!(
            reconcile_loan_obligation_delta(&mut state, &previous, &decreased_interest, 2).is_err()
        );
        assert!(state.loan_obligations.is_empty());

        let mut changed_identity = previous.clone();
        changed_identity.borrower_wallet_id = "other-borrower".to_string();
        assert!(
            reconcile_loan_obligation_delta(&mut state, &previous, &changed_identity, 2).is_err()
        );
        assert!(state.loan_obligations.is_empty());
    }

    #[test]
    fn counterparty_commitments_are_pre_state_bound_and_scoring_versioned() {
        let mut state = empty_state();
        state.wallets.insert(
            "wallet_counterparty".to_string(),
            test_wallet("wallet_counterparty", "counterparty-owner"),
        );
        state.tokens.insert("token_1".to_string(), test_token());

        let commitment =
            compute_counterparty_reputation_commitment(&state, "wallet_counterparty", 1_000)
                .unwrap();
        assert_eq!(commitment.score_bps, 10_000);
        assert_eq!(commitment.confidence_bps, 0);
        assert_eq!(commitment.scoring_version, WALLET_REPUTATION_POLICY_VERSION);
        commitment.validate().unwrap();

        let mut stale = commitment.clone();
        stale.scoring_version = stale.scoring_version.saturating_sub(1);
        assert!(stale.validate().is_err());

        let mut tampered = serde_json::to_value(&commitment).unwrap();
        tampered["score_bps"] = serde_json::json!(9_999);
        assert!(verify_counterparty_reputation_commitment(
            &state,
            "wallet_counterparty",
            1_000,
            &tampered,
        )
        .is_err());

        let mut wrong_time = commitment.clone();
        wrong_time.calculated_at_ms = 1_001;
        assert!(verify_counterparty_reputation_commitment(
            &state,
            "wallet_counterparty",
            1_000,
            &serde_json::to_value(wrong_time).unwrap(),
        )
        .is_err());
    }

    #[test]
    fn accepted_low_trust_interaction_is_bounded_deduplicated_and_never_poisoned_by_inbound_receipt(
    ) {
        let mut state = empty_state();
        state.wallets.insert(
            "wallet_sender".to_string(),
            test_wallet("wallet_sender", "sender-owner"),
        );
        state.wallets.insert(
            "wallet_receiver".to_string(),
            test_wallet("wallet_receiver", "receiver-owner"),
        );
        state.tokens.insert("token_1".to_string(), test_token());

        for (loan_id, maturity_at_ms) in [("overdue-a", 900), ("overdue-b", 901)] {
            state.loans.insert(
                loan_id.to_string(),
                VLoanEntity {
                    loan_id: loan_id.to_string(),
                    name: loan_id.to_string(),
                    token_id: "token_1".to_string(),
                    collateral_token_id: "token_1".to_string(),
                    lender_wallet_id: "wallet_sender".to_string(),
                    borrower_wallet_id: "wallet_receiver".to_string(),
                    lender_pubkey: "sender-owner".to_string(),
                    borrower_pubkey: "receiver-owner".to_string(),
                    principal: 1_000,
                    disbursed_amount: 1_000,
                    obligations_recovered: 0,
                    collateral_locked: 0,
                    repaid_amount: 0,
                    accrued_interest: 0,
                    interest_bps: 0,
                    maturity_at_ms: Some(maturity_at_ms),
                    defaulted: false,
                    repayment_history: Vec::new(),
                    status: LoanStatus::Active,
                    creator_pubkey: "sender-owner".to_string(),
                    created_at_ms: 1,
                    version: 1,
                },
            );
        }

        let at = 1_000;
        let counterparty =
            compute_counterparty_reputation_commitment(&state, "wallet_receiver", at).unwrap();
        assert!(counterparty.score_bps < COUNTERPARTY_RISK_SCORE_THRESHOLD_BPS);
        assert!(counterparty.confidence_bps >= COUNTERPARTY_RISK_MIN_CONFIDENCE_BPS);

        let sender_before =
            compute_auth_ratio_profile(&state, "wallet_sender", "token_1", at).unwrap();
        let receiver_before =
            compute_auth_ratio_profile(&state, "wallet_receiver", "token_1", at).unwrap();
        assert_eq!(sender_before.score_bps, 10_000);

        let append_transfer =
            |state: &mut NetworkLedgerState,
             timestamp_ms: u64,
             commitment: &CounterpartyReputationCommitment| {
                let payload = serde_json::json!({
                    "token_id": "token_1",
                    "from_wallet_id": "wallet_sender",
                    "to_wallet_id": "wallet_receiver",
                    "amount": "1",
                    "net_received": "1",
                    "counterparty_reputation_commitment": commitment,
                });
                let sequence = state.events.len() as u64 + 1;
                let parents = state.latest_event_hash().into_iter().collect();
                let event = LedgerEvent::build(
                    sequence,
                    parents,
                    &state.network_id,
                    "token_transfer",
                    "token_1",
                    "TOKEN_TRANSFER",
                    "sender-owner",
                    sequence,
                    timestamp_ms,
                    payload,
                    "pre-state",
                    "post-state",
                )
                .unwrap();
                state.events.push(event);
            };

        append_transfer(&mut state, at, &counterparty);
        let next_counterparty =
            compute_counterparty_reputation_commitment(&state, "wallet_receiver", at + 1).unwrap();
        append_transfer(&mut state, at + 1, &next_counterparty);

        let sender_after =
            compute_auth_ratio_profile(&state, "wallet_sender", "token_1", at + 1).unwrap();
        let receiver_after =
            compute_auth_ratio_profile(&state, "wallet_receiver", "token_1", at + 1).unwrap();

        assert!(sender_after.score_bps < sender_before.score_bps);
        assert_eq!(
            sender_after
                .score_breakdown
                .get("counterparty_risk_penalty"),
            Some(&1)
        );
        assert_eq!(
            receiver_after.score_bps, receiver_before.score_bps,
            "passive receipt must not alter the receiving wallet's reputation"
        );
        assert_eq!(
            receiver_after
                .score_breakdown
                .get("counterparty_risk_penalty"),
            Some(&0)
        );
    }

    #[test]
    fn nested_resource_transfer_commitment_penalizes_only_the_initiating_wallet() {
        let mut state = empty_state();
        state.wallets.insert(
            "wallet_sender".to_string(),
            test_wallet("wallet_sender", "sender-owner"),
        );
        state.wallets.insert(
            "wallet_receiver".to_string(),
            test_wallet("wallet_receiver", "receiver-owner"),
        );
        state.tokens.insert("token_1".to_string(), test_token());
        state.resource_dimensions.insert(
            "compute".to_string(),
            ResourceDimension {
                dimension_id: "compute".to_string(),
                kind: ResourceDimensionKind::Compute,
                issuer_wallet_id: "wallet_sender".to_string(),
                max_supply: 1_000,
                total_supply: 1_000,
                total_consumed: 0,
                unit_value_base: 1,
                market_price_base: None,
                market_price_updated_at_ms: None,
                transferable: true,
                created_at_ms: 1,
                created_by: "sender-owner".to_string(),
                version: 1,
            },
        );

        let overdue_loan = VLoanEntity {
            loan_id: "overdue-resource-counterparty".to_string(),
            name: "overdue-resource-counterparty".to_string(),
            token_id: "token_1".to_string(),
            collateral_token_id: "token_1".to_string(),
            lender_wallet_id: "wallet_sender".to_string(),
            borrower_wallet_id: "wallet_receiver".to_string(),
            lender_pubkey: "sender-owner".to_string(),
            borrower_pubkey: "receiver-owner".to_string(),
            principal: 1_000,
            disbursed_amount: 1_000,
            obligations_recovered: 0,
            collateral_locked: 0,
            repaid_amount: 0,
            accrued_interest: 0,
            interest_bps: 0,
            maturity_at_ms: Some(900),
            defaulted: false,
            repayment_history: Vec::new(),
            status: LoanStatus::Active,
            creator_pubkey: "sender-owner".to_string(),
            created_at_ms: 1,
            version: 1,
        };
        state
            .loans
            .insert(overdue_loan.loan_id.clone(), overdue_loan.clone());

        let mut second_overdue_loan = overdue_loan;
        second_overdue_loan.loan_id = "overdue-resource-counterparty-2".to_string();
        second_overdue_loan.name = "overdue-resource-counterparty-2".to_string();
        second_overdue_loan.maturity_at_ms = Some(901);
        state
            .loans
            .insert(second_overdue_loan.loan_id.clone(), second_overdue_loan);

        let timestamp_ms = 1_000;
        let commitment =
            compute_counterparty_reputation_commitment(&state, "wallet_receiver", timestamp_ms)
                .unwrap();
        assert!(commitment.score_bps < COUNTERPARTY_RISK_SCORE_THRESHOLD_BPS);
        assert!(commitment.confidence_bps >= COUNTERPARTY_RISK_MIN_CONFIDENCE_BPS);

        let sender_before =
            compute_auth_ratio_profile(&state, "wallet_sender", "token_1", timestamp_ms).unwrap();
        let receiver_before =
            compute_auth_ratio_profile(&state, "wallet_receiver", "token_1", timestamp_ms).unwrap();

        let sequence = state.events.len() as u64 + 1;
        let event = LedgerEvent::build(
            sequence,
            state.latest_event_hash().into_iter().collect(),
            &state.network_id,
            "vector_economy",
            "compute",
            "VEC_ECONOMY_RESOURCE_TRANSFER",
            "sender-owner",
            sequence,
            timestamp_ms,
            serde_json::json!({
                "action": {
                    "op": "TransferResource",
                    "payload": {
                        "dimension_id": "compute",
                        "from_wallet_id": "wallet_sender",
                        "to_wallet_id": "wallet_receiver",
                        "amount": 1u128,
                    }
                },
                "counterparty_reputation_commitment": commitment,
            }),
            "pre-state",
            "post-state",
        )
        .unwrap();
        state.events.push(event);

        let sender_after =
            compute_auth_ratio_profile(&state, "wallet_sender", "token_1", timestamp_ms).unwrap();
        let receiver_after =
            compute_auth_ratio_profile(&state, "wallet_receiver", "token_1", timestamp_ms).unwrap();
        assert!(sender_after.score_bps < sender_before.score_bps);
        assert_eq!(
            sender_after
                .score_breakdown
                .get("counterparty_risk_penalty"),
            Some(&1)
        );
        assert_eq!(receiver_after.score_bps, receiver_before.score_bps);
        assert_eq!(
            receiver_after
                .score_breakdown
                .get("counterparty_risk_penalty"),
            Some(&0)
        );
    }

    fn test_wallet(wallet_id: &str, owner_pubkey: &str) -> WalletEntity {
        WalletEntity {
            wallet_id: wallet_id.to_string(),
            name: wallet_id.to_string(),
            region_id: String::new(),
            space_id: String::new(),
            ghost: false,
            owner_pubkey: owner_pubkey.to_string(),
            authorized_keys: BTreeMap::new(),
            approval_threshold: 1,
            receive_policy: WalletReceivePolicy::Open,
            created_at_ms: 0,
            version: 1,
        }
    }

    fn test_token() -> TokenEntity {
        TokenEntity {
            token_id: "token_1".to_string(),
            name: "Test Token".to_string(),
            symbol: "TST".to_string(),
            wallet_id: "wallet_lender".to_string(),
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
            purpose: "test".to_string(),
            external_monetary_value: String::new(),
            authority_pubkey: "lender".to_string(),
            created_at_ms: 0,
            version: 1,
        }
    }

    #[test]
    fn new_wallet_starts_at_full_auth_ratio_with_zero_evidence_confidence() {
        let mut state = empty_state();
        state.wallets.insert(
            "wallet_new".to_string(),
            test_wallet("wallet_new", "new-owner"),
        );
        state.tokens.insert("token_1".to_string(), test_token());

        let profile = compute_auth_ratio_profile(&state, "wallet_new", "token_1", 100).unwrap();
        assert_eq!(profile.score_bps, 10_000);
        assert_eq!(profile.confidence_bps, 0);
        assert_eq!(
            compute_wallet_auth_ratio_score_confidence(&state, "wallet_new", 100).unwrap(),
            (10_000, 0)
        );
        assert_eq!(
            compute_wallet_auth_ratio_issuance_score_confidence(&state, "wallet_new", 100).unwrap(),
            (0, 0)
        );
    }

    #[test]
    fn inbound_and_dust_transfers_do_not_mint_reputation() {
        let mut state = empty_state();
        state.wallets.insert(
            "wallet_new".to_string(),
            test_wallet("wallet_new", "new-owner"),
        );
        state.wallets.insert(
            "wallet_sender".to_string(),
            test_wallet("wallet_sender", "sender-owner"),
        );
        state.tokens.insert("token_1".to_string(), test_token());

        let inbound = LedgerEvent::build(
            1,
            Vec::new(),
            &state.network_id,
            "token",
            "token_1",
            "TOKEN_TRANSFER",
            "sender-owner",
            1,
            100,
            serde_json::json!({
                "token_id": "token_1",
                "from_wallet_id": "wallet_sender",
                "to_wallet_id": "wallet_new",
                "amount": "1000",
                "net_received": "1000"
            }),
            "",
            "",
        )
        .unwrap();
        state.events.push(inbound);

        let dust_outbound = LedgerEvent::build(
            2,
            vec![state.events[0].event_hash.clone()],
            &state.network_id,
            "token",
            "token_1",
            "TOKEN_TRANSFER",
            "new-owner",
            2,
            101,
            serde_json::json!({
                "token_id": "token_1",
                "from_wallet_id": "wallet_new",
                "to_wallet_id": "wallet_sender",
                "amount": "50",
                "net_received": "50"
            }),
            "",
            "",
        )
        .unwrap();
        state.events.push(dust_outbound);

        let profile = compute_auth_ratio_profile(&state, "wallet_new", "token_1", 101).unwrap();
        assert_eq!(profile.score_bps, 10_000);
        assert_eq!(profile.confidence_bps, 0);
        assert_eq!(profile.active_days_90d, 0);
        assert_eq!(profile.distinct_operations_90d, 0);
        assert_eq!(profile.external_counterparties_90d, 0);
        assert_eq!(profile.incoming_flow_90d, 1_000);
        assert_eq!(profile.outgoing_flow_90d, 50);

        let snapshot = compute_wallet_reputation_snapshot(&state, "wallet_new", 101).unwrap();
        assert_eq!(snapshot.score_percent, 100);
        assert_eq!(snapshot.score_bps, 10_000);
        assert_eq!(snapshot.confidence_bps, 0);
        assert_eq!(snapshot.policy_version, WALLET_REPUTATION_POLICY_VERSION);
    }

    #[test]
    fn evidence_backed_stake_slashes_reduce_reputation_and_decay() {
        let mut state = empty_state();
        state.wallets.insert(
            "wallet_new".to_string(),
            test_wallet("wallet_new", "new-owner"),
        );
        state.tokens.insert("token_1".to_string(), test_token());
        state.stakes.insert(
            "stake_security".to_string(),
            StakePosition {
                stake_id: "stake_security".to_string(),
                wallet_id: "wallet_new".to_string(),
                asset: EconomicAsset::Token("token_1".to_string()),
                amount: 75,
                risk_class: StakeRiskClass::Validator,
                created_at_ms: 1,
                lock_duration_ms: 1_000,
                unlock_at_ms: 1_001,
                status: StakeStatus::Active,
                unstake_requested_at_ms: None,
                withdrawable_at_ms: None,
                pending_penalty: 0,
                rewards_accrued: 0,
                rewards_claimed: 0,
                rewards_by_source: BTreeMap::new(),
                withdrawn_amount: 0,
                slashed_total: 25,
                slash_history: vec![
                    StakeSlashRecord {
                        amount: 25,
                        reason: "confirmed double-signing".to_string(),
                        evidence_ref: "evidence://incident/current".to_string(),
                        evidence_hash: "a".repeat(64),
                        actor_pubkey: "network-validator".to_string(),
                        timestamp_ms: AUTH_RATIO_WINDOW_MS + 90_000_000,
                    },
                    StakeSlashRecord {
                        amount: 10,
                        reason: "historical incident outside window".to_string(),
                        evidence_ref: "evidence://incident/expired".to_string(),
                        evidence_hash: "b".repeat(64),
                        actor_pubkey: "network-validator".to_string(),
                        timestamp_ms: 89_999_999,
                    },
                ],
                early_exit_count: 0,
                version: 2,
            },
        );

        let now = AUTH_RATIO_WINDOW_MS + 90_000_000;
        let profile = compute_auth_ratio_profile(&state, "wallet_new", "token_1", now).unwrap();
        assert_eq!(profile.security_incident_count, 1);
        assert_eq!(profile.security_penalty_bps, 2_500);
        assert_eq!(
            profile.score_breakdown.get("security_penalty"),
            Some(&2_500)
        );
        assert_eq!(profile.score_bps, 7_500);
        assert!(profile.confidence_bps > 0);

        let snapshot = compute_wallet_reputation_snapshot(&state, "wallet_new", now).unwrap();
        assert_eq!(snapshot.score_percent, 75);
        assert_eq!(snapshot.security_incident_count, 1);
        assert_eq!(snapshot.security_penalty_bps, 2_500);

        let decayed = compute_auth_ratio_profile(
            &state,
            "wallet_new",
            "token_1",
            now + AUTH_RATIO_WINDOW_MS + 1,
        )
        .unwrap();
        assert_eq!(decayed.security_incident_count, 0);
        assert_eq!(decayed.security_penalty_bps, 0);
        assert_eq!(decayed.score_bps, 10_000);
    }

    #[test]
    fn overdue_active_loan_reduces_wallet_auth_ratio_inside_the_rolling_window() {
        let mut state = empty_state();
        state.wallets.insert(
            "wallet_borrower".to_string(),
            test_wallet("wallet_borrower", "borrower"),
        );
        state.wallets.insert(
            "wallet_lender".to_string(),
            test_wallet("wallet_lender", "lender"),
        );
        state.tokens.insert("token_1".to_string(), test_token());
        state.loans.insert(
            "loan_overdue".to_string(),
            VLoanEntity {
                loan_id: "loan_overdue".to_string(),
                name: "Overdue loan".to_string(),
                token_id: "token_1".to_string(),
                collateral_token_id: "token_1".to_string(),
                lender_wallet_id: "wallet_lender".to_string(),
                borrower_wallet_id: "wallet_borrower".to_string(),
                lender_pubkey: "lender".to_string(),
                borrower_pubkey: "borrower".to_string(),
                principal: 100,
                disbursed_amount: 100,
                obligations_recovered: 0,
                collateral_locked: 0,
                repaid_amount: 0,
                accrued_interest: 0,
                interest_bps: 0,
                maturity_at_ms: Some(100),
                defaulted: false,
                repayment_history: Vec::new(),
                status: LoanStatus::Active,
                creator_pubkey: "lender".to_string(),
                created_at_ms: 1,
                version: 1,
            },
        );

        let profile =
            compute_auth_ratio_profile(&state, "wallet_borrower", "token_1", 100).unwrap();
        assert_eq!(profile.score_bps, 7_000);
        assert_eq!(profile.default_count, 1);
        assert!(profile.confidence_bps > 0);
        assert_eq!(
            compute_wallet_auth_ratio_score_confidence(&state, "wallet_borrower", 100)
                .unwrap()
                .0,
            7_000
        );
    }

    #[test]
    fn unsecured_loan_creation_requires_borrower_consent_even_with_lender_authority() {
        let mut state = empty_state();
        state.wallets.insert(
            "wallet_lender".to_string(),
            test_wallet("wallet_lender", "lender"),
        );
        state.wallets.insert(
            "wallet_borrower".to_string(),
            test_wallet("wallet_borrower", "borrower"),
        );
        state.tokens.insert("token_1".to_string(), test_token());

        let result = apply_create_loan(
            &mut state,
            "Unsecured loan",
            "token_1",
            "wallet_lender",
            "wallet_borrower",
            100,
            0,
            500,
            Some(10_000),
            "lender",
            1,
        );

        assert!(matches!(result, Err(EvechainError::Authorization(_))));
        assert!(state.loans.is_empty());
    }

    #[test]
    fn loan_creation_rolls_back_collateral_when_event_commit_fails() {
        let mut state = empty_state();
        state.wallets.insert(
            "wallet_lender".to_string(),
            test_wallet("wallet_lender", "lender"),
        );
        state.wallets.insert(
            "wallet_borrower".to_string(),
            test_wallet("wallet_borrower", "borrower"),
        );
        let mut token = test_token();
        token.total_supply = 100;
        token.initial_vector = TokenVector::new_four(100, 0, 0, 0);
        state.tokens.insert("token_1".to_string(), token);
        let balance_key = NetworkLedgerState::balance_key("token_1", "wallet_borrower");
        state.balances.insert(
            balance_key,
            TokenBalanceRecord {
                token_id: "token_1".to_string(),
                wallet_id: "wallet_borrower".to_string(),
                vector: TokenVector::new_four(100, 0, 0, 0),
                updated_at_ms: 0,
                version: 1,
            },
        );
        state.logical_clock = u64::MAX;
        let before_balances = state.balances.clone();
        let before_events = state.events.clone();

        let result = apply_create_loan(
            &mut state,
            "Atomic loan",
            "token_1",
            "wallet_lender",
            "wallet_borrower",
            10,
            10,
            0,
            Some(1_000),
            "borrower",
            1,
        );

        assert!(matches!(result, Err(EvechainError::Validation(_))));
        assert!(state.loans.is_empty());
        assert_eq!(state.balances, before_balances);
        assert_eq!(state.events, before_events);
        assert_eq!(state.logical_clock, u64::MAX);
        verify_token_supply_conservation(&state, "token_1").unwrap();
    }

    #[test]
    fn auth_ratio_decay_is_smooth_and_reaches_zero_at_window_end() {
        let now = AUTH_RATIO_WINDOW_MS * 2;
        let halfway = AUTH_RATIO_WINDOW_MS / 2;
        assert_eq!(auth_ratio_decay_weight_bps(now, now), 10_000);
        assert_eq!(auth_ratio_decay_weight_bps(now, now - halfway), 5_000);
        assert_eq!(
            auth_ratio_decay_weight_bps(now, now - AUTH_RATIO_WINDOW_MS),
            0
        );
        assert_eq!(auth_ratio_decay_weight_bps(now, now + 1), 0);
    }

    #[test]
    fn auth_ratio_weighted_amount_preserves_units_and_rounds_down() {
        assert_eq!(
            auth_ratio_weighted_amount(100_000, 10_000).unwrap(),
            100_000
        );
        assert_eq!(auth_ratio_weighted_amount(100_000, 5_000).unwrap(), 50_000);
        assert_eq!(auth_ratio_weighted_amount(99, 5_000).unwrap(), 49);
        assert_eq!(auth_ratio_weighted_points(20_000, 35, 3_150), 70);
    }
}
