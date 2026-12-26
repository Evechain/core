use crate::state::NetworkLedgerState;
use evechain_types::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Rewards are taken from the configured transfer drain. They are redistributed,
/// never minted, and every allocation is committed in the transfer event.
pub const RESOURCE_REWARD_POLICY_VERSION: u16 = 1;
pub const NODE_HEARTBEAT_TTL_MS: u64 = 5 * 60 * 1_000;
pub const MAX_NODE_REWARD_SYNC_LAG: u64 = 64;

const NODE_HOST_BPS: u16 = 2_000;
const TOKEN_CREATOR_BPS: u16 = 1_500;
const WALLET_CREATOR_BPS: u16 = 2_500;
const REGION_CREATOR_BPS: u16 = 2_500;
const SPACE_CREATOR_BPS: u16 = 500;
const NETWORK_RESERVE_BPS: u16 = 1_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceRewardAllocation {
    pub policy_version: u16,
    pub role: String,
    pub wallet_id: String,
    pub beneficiary_pubkey: Option<String>,
    /// Decimal string avoids loss of u128 precision in JavaScript clients.
    pub amount: String,
}

fn creator_wallet(
    state: &NetworkLedgerState,
    owner_pubkey: &str,
    region_id: Option<&str>,
    space_id: Option<&str>,
) -> Option<(String, String)> {
    state
        .wallets
        .values()
        .filter(|wallet| {
            !wallet.ghost
                && wallet.owner_pubkey == owner_pubkey
                && (region_id.is_none() || region_id == Some(wallet.region_id.as_str()))
                && (space_id.is_none() || space_id == Some(wallet.space_id.as_str()))
        })
        .min_by(|a, b| a.wallet_id.cmp(&b.wallet_id))
        .map(|wallet| (wallet.wallet_id.clone(), owner_pubkey.to_string()))
}

fn has_fresh_node_heartbeat(state: &NetworkLedgerState, node_id: &str, timestamp_ms: u64) -> bool {
    state
        .events
        .iter()
        .rev()
        .find(|event| event.entity_kind == "node" && event.entity_id == node_id)
        .is_some_and(|event| {
            event.operation == "NODE_HEARTBEAT"
                && timestamp_ms >= event.timestamp_ms
                && timestamp_ms.saturating_sub(event.timestamp_ms) <= NODE_HEARTBEAT_TTL_MS
        })
}

fn has_scope_for_transfer(
    participant: &ParticipantRecord,
    scope: TransferScope,
    from: &WalletEntity,
    timestamp_ms: u64,
) -> bool {
    let active = |level, target: Option<&str>| {
        participant
            .scope
            .has_active_scope(level, target, timestamp_ms)
    };
    match scope {
        TransferScope::SameWallet => false,
        TransferScope::DifferentWalletsSameRegion => {
            active(ParticipationLevel::Region, Some(&from.region_id))
                || active(ParticipationLevel::Space, Some(&from.space_id))
                || active(ParticipationLevel::Network, None)
        }
        TransferScope::DifferentRegionsSameSpace => {
            active(ParticipationLevel::Space, Some(&from.space_id))
                || active(ParticipationLevel::Network, None)
        }
        TransferScope::DifferentSpaces => active(ParticipationLevel::Network, None),
    }
}

fn node_host_wallets(
    state: &NetworkLedgerState,
    scope: TransferScope,
    from: &WalletEntity,
    to: &WalletEntity,
    timestamp_ms: u64,
) -> BTreeMap<String, String> {
    let mut recipients = BTreeMap::new();
    for node in state.nodes.values() {
        if !node.healthy
            || node.node_kind == NodeKind::LightParticipant
            || timestamp_ms < node.last_seen_ms
            || timestamp_ms.saturating_sub(node.last_seen_ms) > NODE_HEARTBEAT_TTL_MS
            || state.height.saturating_sub(node.sync_height) > MAX_NODE_REWARD_SYNC_LAG
            || !has_fresh_node_heartbeat(state, &node.node_id, timestamp_ms)
        {
            continue;
        }

        let Some(participant_id) = node.participant_id.as_deref() else {
            continue;
        };
        let Some(participant) = state.participants.get(participant_id) else {
            continue;
        };
        if participant.status != ParticipationStatus::Active
            || participant.node_id != node.node_id
            || !has_scope_for_transfer(participant, scope, from, timestamp_ms)
        {
            continue;
        }

        // Pay one eligible wallet in the same resource scope as the activity.
        let payout_wallet = match scope {
            TransferScope::SameWallet => None,
            TransferScope::DifferentWalletsSameRegion => creator_wallet(
                state,
                &participant.public_key_hex,
                Some(&from.region_id),
                None,
            ),
            TransferScope::DifferentRegionsSameSpace => creator_wallet(
                state,
                &participant.public_key_hex,
                None,
                Some(&from.space_id),
            ),
            TransferScope::DifferentSpaces => state
                .wallets
                .values()
                .filter(|wallet| {
                    !wallet.ghost
                        && wallet.owner_pubkey == participant.public_key_hex
                        && (wallet.space_id == from.space_id || wallet.space_id == to.space_id)
                })
                .min_by(|a, b| a.wallet_id.cmp(&b.wallet_id))
                .map(|wallet| (wallet.wallet_id.clone(), participant.public_key_hex.clone())),
        };
        if let Some((wallet_id, pubkey)) = payout_wallet {
            recipients.entry(wallet_id).or_insert(pubkey);
        }
    }
    recipients
}

fn eligible_reward_recipients(
    state: &NetworkLedgerState,
    recipients: &BTreeMap<String, String>,
    source_wallet_id: &str,
    actor_pubkey: &str,
) -> BTreeMap<String, String> {
    recipients
        .iter()
        .filter(|(wallet_id, _)| {
            crate::economy::verify_wallet_receive_policy(
                state,
                wallet_id,
                source_wallet_id,
                actor_pubkey,
            )
            .is_ok()
        })
        .map(|(wallet_id, pubkey)| (wallet_id.clone(), pubkey.clone()))
        .collect()
}

struct RewardPoolContext<'a> {
    token_id: &'a str,
    role: &'a str,
    recipients: &'a BTreeMap<String, String>,
    source_wallet_id: &'a str,
    actor_pubkey: &'a str,
    timestamp_ms: u64,
}

fn distribute_pool(
    state: &mut NetworkLedgerState,
    pool: u128,
    context: RewardPoolContext<'_>,
) -> EResult<(u128, Vec<ResourceRewardAllocation>)> {
    let RewardPoolContext {
        token_id,
        role,
        recipients,
        source_wallet_id,
        actor_pubkey,
        timestamp_ms,
    } = context;
    let eligible = eligible_reward_recipients(state, recipients, source_wallet_id, actor_pubkey);
    if pool == 0 || eligible.is_empty() {
        return Ok((0, Vec::new()));
    }
    let count = eligible.len() as u128;
    let each = pool / count;
    let remainder = (pool % count) as usize;
    let mut paid = 0u128;
    let mut allocations = Vec::new();
    for (index, (wallet_id, pubkey)) in eligible.iter().enumerate() {
        let amount = each + if index < remainder { 1 } else { 0 };
        if amount == 0 {
            continue;
        }
        crate::economy::credit_token_balance_staged(
            state,
            token_id,
            wallet_id,
            amount,
            timestamp_ms,
        )?;
        paid = paid
            .checked_add(amount)
            .ok_or_else(|| EvechainError::Validation("reward allocation overflow".to_string()))?;
        allocations.push(ResourceRewardAllocation {
            policy_version: RESOURCE_REWARD_POLICY_VERSION,
            role: role.to_string(),
            wallet_id: wallet_id.clone(),
            beneficiary_pubkey: Some(pubkey.clone()),
            amount: amount.to_string(),
        });
    }
    Ok((paid, allocations))
}

/// Redistribute a transfer drain to participants who own resources in the
/// relevant hierarchy. Missing/expired/out-of-scope recipients and rounding
/// dust remain in the network reserve.
pub fn distribute_transfer_fee(
    state: &mut NetworkLedgerState,
    token: &TokenEntity,
    from: &WalletEntity,
    to: &WalletEntity,
    scope: TransferScope,
    fee: u128,
    timestamp_ms: u64,
) -> EResult<Vec<ResourceRewardAllocation>> {
    let mut staged = state.clone();
    let allocations =
        distribute_transfer_fee_inner(&mut staged, token, from, to, scope, fee, timestamp_ms)?;
    if !crate::supply::verify_token_supply_conservation(&staged, &token.token_id)? {
        return Err(EvechainError::Validation(
            "token supply conservation failed during reward distribution".to_string(),
        ));
    }
    *state = staged;
    Ok(allocations)
}

fn distribute_transfer_fee_inner(
    state: &mut NetworkLedgerState,
    token: &TokenEntity,
    from: &WalletEntity,
    to: &WalletEntity,
    scope: TransferScope,
    fee: u128,
    timestamp_ms: u64,
) -> EResult<Vec<ResourceRewardAllocation>> {
    if fee == 0 {
        return Ok(Vec::new());
    }

    let token_creator_recipients = creator_wallet(
        state,
        &token.authority_pubkey,
        (!token.region_id.is_empty()).then_some(token.region_id.as_str()),
        (!token.space_id.is_empty()).then_some(token.space_id.as_str()),
    )
    .map(|(wallet_id, pubkey)| BTreeMap::from([(wallet_id, pubkey)]))
    .unwrap_or_default();

    let mut wallet_creators = BTreeMap::new();
    wallet_creators.insert(from.wallet_id.clone(), from.owner_pubkey.clone());
    wallet_creators.insert(to.wallet_id.clone(), to.owner_pubkey.clone());

    let mut region_creators = BTreeMap::new();
    for region_id in [&from.region_id, &to.region_id] {
        if let Some(region) = state.regions.get(region_id) {
            if let Some((wallet_id, pubkey)) =
                creator_wallet(state, &region.creator_pubkey, Some(&region.region_id), None)
            {
                region_creators.insert(wallet_id, pubkey);
            }
        }
    }

    let mut space_creators = BTreeMap::new();
    for space_id in [&from.space_id, &to.space_id] {
        if let Some(space) = state.spaces.get(space_id) {
            if let Some((wallet_id, pubkey)) =
                creator_wallet(state, &space.owner_pubkey, None, Some(&space.space_id))
            {
                space_creators.insert(wallet_id, pubkey);
            }
        }
    }

    let pools = [
        (
            "node_host",
            NODE_HOST_BPS,
            node_host_wallets(state, scope, from, to, timestamp_ms),
        ),
        ("token_creator", TOKEN_CREATOR_BPS, token_creator_recipients),
        ("wallet_creator", WALLET_CREATOR_BPS, wallet_creators),
        ("region_creator", REGION_CREATOR_BPS, region_creators),
        ("space_creator", SPACE_CREATOR_BPS, space_creators),
    ];

    let mut allocations = Vec::new();
    let mut paid_total = 0u128;
    for (role, bps, recipients) in pools {
        let pool = fee
            .checked_mul(bps as u128)
            .ok_or_else(|| EvechainError::Validation("scoped reward pool overflow".to_string()))?
            / 10_000;
        let (paid, mut role_allocations) = distribute_pool(
            state,
            pool,
            RewardPoolContext {
                token_id: &token.token_id,
                role,
                recipients: &recipients,
                source_wallet_id: &from.wallet_id,
                actor_pubkey: &from.owner_pubkey,
                timestamp_ms,
            },
        )?;
        paid_total = paid_total
            .checked_add(paid)
            .ok_or_else(|| EvechainError::Validation("reward total overflow".to_string()))?;
        allocations.append(&mut role_allocations);
    }

    // The role shares total 90%. The remaining 10%, absent-recipient shares,
    // and all integer rounding dust stay in the network reserve.
    let reserve_amount = fee
        .checked_sub(paid_total)
        .ok_or_else(|| EvechainError::Validation("reward total exceeds drain fee".to_string()))?;
    let minimum_reserve = fee
        .checked_mul(NETWORK_RESERVE_BPS as u128)
        .ok_or_else(|| EvechainError::Validation("network reserve overflow".to_string()))?
        / 10_000;
    if reserve_amount < minimum_reserve {
        return Err(EvechainError::Validation(
            "reward allocation consumed the protected network reserve".to_string(),
        ));
    }

    if reserve_amount > 0 {
        let reserve_id = format!("reserve::network-rewards::{}", token.token_id);
        crate::economy::credit_token_balance_staged(
            state,
            &token.token_id,
            &reserve_id,
            reserve_amount,
            timestamp_ms,
        )?;
        allocations.push(ResourceRewardAllocation {
            policy_version: RESOURCE_REWARD_POLICY_VERSION,
            role: "network_reserve".to_string(),
            wallet_id: reserve_id,
            beneficiary_pubkey: None,
            amount: reserve_amount.to_string(),
        });
    }

    let allocated = allocations.iter().try_fold(0u128, |sum, item| {
        let amount = item.amount.parse::<u128>().map_err(|error| {
            EvechainError::Validation(format!("invalid reward amount in allocation: {error}"))
        })?;
        sum.checked_add(amount)
            .ok_or_else(|| EvechainError::Validation("reward allocation sum overflow".to_string()))
    })?;
    if allocated != fee {
        return Err(EvechainError::Validation(format!(
            "scoped reward allocation mismatch: allocated {allocated}, expected {fee}"
        )));
    }
    Ok(allocations)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn test_state() -> NetworkLedgerState {
        let genesis = crate::state::GenesisConfig::for_profile(
            NetworkProfile::Sandbox,
            "reward-receive-policy-test",
            "Reward Receive Policy Test",
            Vec::new(),
        );
        NetworkLedgerState::try_new(&genesis).unwrap()
    }

    #[test]
    fn reward_allocations_skip_frozen_and_unapproved_restricted_wallets() {
        let mut state = test_state();
        state
            .wallets
            .insert("source".to_string(), test_wallet("source", "source-owner"));
        state
            .wallets
            .insert("open".to_string(), test_wallet("open", "open-owner"));
        state.wallets.insert(
            "frozen".to_string(),
            WalletEntity {
                receive_policy: WalletReceivePolicy::Frozen,
                ..test_wallet("frozen", "frozen-owner")
            },
        );
        state.wallets.insert(
            "restricted-allowed".to_string(),
            WalletEntity {
                receive_policy: WalletReceivePolicy::Restricted {
                    allowed_senders: std::collections::BTreeSet::from(["source".to_string()]),
                },
                ..test_wallet("restricted-allowed", "restricted-owner")
            },
        );
        state.wallets.insert(
            "restricted-denied".to_string(),
            WalletEntity {
                receive_policy: WalletReceivePolicy::Restricted {
                    allowed_senders: std::collections::BTreeSet::from(["someone-else".to_string()]),
                },
                ..test_wallet("restricted-denied", "denied-owner")
            },
        );

        let recipients = BTreeMap::from([
            ("open".to_string(), "open-owner".to_string()),
            ("frozen".to_string(), "frozen-owner".to_string()),
            (
                "restricted-allowed".to_string(),
                "restricted-owner".to_string(),
            ),
            ("restricted-denied".to_string(), "denied-owner".to_string()),
        ]);

        let eligible = eligible_reward_recipients(&state, &recipients, "source", "source-owner");
        assert_eq!(
            eligible
                .keys()
                .cloned()
                .collect::<std::collections::BTreeSet<_>>(),
            std::collections::BTreeSet::from([
                "open".to_string(),
                "restricted-allowed".to_string(),
            ])
        );
    }

    #[test]
    fn scoped_reward_basis_points_sum_to_full_drain() {
        assert_eq!(
            NODE_HOST_BPS
                + TOKEN_CREATOR_BPS
                + WALLET_CREATOR_BPS
                + REGION_CREATOR_BPS
                + SPACE_CREATOR_BPS
                + NETWORK_RESERVE_BPS,
            10_000
        );
    }

    #[test]
    fn reward_policy_never_allocates_more_than_the_drain() {
        let gross_fee = 1_003u128;
        let role_pools = [
            NODE_HOST_BPS,
            TOKEN_CREATOR_BPS,
            WALLET_CREATOR_BPS,
            REGION_CREATOR_BPS,
            SPACE_CREATOR_BPS,
        ]
        .into_iter()
        .map(|bps| gross_fee * bps as u128 / 10_000)
        .sum::<u128>();
        let reserve = gross_fee - role_pools;
        assert_eq!(role_pools + reserve, gross_fee);
        assert!(reserve >= gross_fee * NETWORK_RESERVE_BPS as u128 / 10_000);
    }
}
