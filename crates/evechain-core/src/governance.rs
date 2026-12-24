use crate::consensus_gate::verify_quorum_certificate_strict;
use crate::state::{NetworkLedgerState, SignerEpochTransition};
use evechain_types::*;
use std::collections::{BTreeMap, BTreeSet};

pub const MIN_PROTOCOL_UPGRADE_DELAY: u64 = 3;

pub fn signer_acceptance_signing_bytes(
    network_id: &str,
    genesis_commitment: &str,
    signer: &ConsensusSigner,
    epoch: u64,
    height: u64,
) -> EResult<Vec<u8>> {
    canonical_json_bytes(&serde_json::json!({
        "domain": "evechain/signer-acceptance/v1",
        "epoch": epoch,
        "genesis_commitment": genesis_commitment,
        "height": height,
        "joined_epoch": signer.joined_epoch,
        "active": signer.active,
        "network_id": network_id,
        "node_id": signer.node_id,
        "signer_id": signer.signer_id,
        "signer_pubkey_hex": signer.signer_pubkey_hex.to_ascii_lowercase(),
        "weight": signer.weight,
    }))
}

fn verify_new_signer_acceptances(
    state: &NetworkLedgerState,
    transition: &SignerEpochTransition,
) -> EResult<()> {
    let mut required = BTreeSet::new();
    for signer in &transition.new_signers {
        let previous = state
            .signers
            .iter()
            .find(|existing| existing.signer_id == signer.signer_id);
        let key_changed = previous
            .map(|existing| {
                existing.signer_pubkey_hex != signer.signer_pubkey_hex
                    || existing.node_id != signer.node_id
            })
            .unwrap_or(true);
        if key_changed {
            if signer.joined_epoch != transition.epoch {
                return Err(EvechainError::Consensus(format!(
                    "new or identity-rotated signer {} must join at transition epoch {}",
                    signer.signer_id, transition.epoch
                )));
            }
            required.insert(signer.signer_id.clone());
            let signature = transition
                .new_signer_acceptances
                .get(&signer.signer_id)
                .ok_or_else(|| {
                    EvechainError::Authorization(format!(
                        "new or rotated signer {} must prove possession of its Ed25519 key",
                        signer.signer_id
                    ))
                })?;
            verify_ed25519(
                &signer.signer_pubkey_hex,
                &signer_acceptance_signing_bytes(
                    &state.network_id,
                    &state.genesis_commitment,
                    signer,
                    transition.epoch,
                    transition.height,
                )?,
                signature,
            )?;
        } else if previous.is_some_and(|existing| existing.joined_epoch != signer.joined_epoch) {
            return Err(EvechainError::Consensus(format!(
                "unchanged signer {} cannot rewrite its joined_epoch",
                signer.signer_id
            )));
        }
    }
    let supplied: BTreeSet<String> = transition.new_signer_acceptances.keys().cloned().collect();
    if supplied != required {
        return Err(EvechainError::Authorization(
            "signer acceptance signatures must exist only for new or key-rotated signers"
                .to_string(),
        ));
    }
    Ok(())
}

pub fn validate_governed_signer_set(
    profile: NetworkProfile,
    signers: &[ConsensusSigner],
) -> EResult<String> {
    let signer_hash = validate_signer_set(signers)?;
    if matches!(profile, NetworkProfile::Beta | NetworkProfile::Live) {
        let active: Vec<&ConsensusSigner> = signers.iter().filter(|signer| signer.active).collect();
        if active.len() < 4 {
            return Err(EvechainError::Consensus(
                "BETA/LIVE signer governance requires at least four active signers".to_string(),
            ));
        }
        let mut nodes = BTreeSet::new();
        for signer in &active {
            if !nodes.insert(signer.node_id.as_str()) {
                return Err(EvechainError::Consensus(
                    "BETA/LIVE signer governance cannot reuse a node identity".to_string(),
                ));
            }
        }
        let total = active.iter().try_fold(0u64, |sum, signer| {
            sum.checked_add(signer.weight)
                .ok_or_else(|| EvechainError::Consensus("signer weight overflow".to_string()))
        })?;
        if active
            .iter()
            .any(|signer| (signer.weight as u128) * 3 > total as u128)
        {
            return Err(EvechainError::Consensus(
                "BETA/LIVE signer governance forbids a signer holding over one-third of active weight"
                    .to_string(),
            ));
        }
    }
    Ok(signer_hash)
}

pub fn verify_and_apply_signer_epoch_transition(
    state: &mut NetworkLedgerState,
    transition: &SignerEpochTransition,
    enforce_current_state_anchor: bool,
) -> EResult<()> {
    let next_epoch = state
        .signer_epoch
        .checked_add(1)
        .ok_or_else(|| EvechainError::Consensus("signer epoch overflow".to_string()))?;
    let next_height = state
        .height
        .checked_add(1)
        .ok_or_else(|| EvechainError::Consensus("ledger height overflow".to_string()))?;
    let last_transition_height = state
        .signer_membership_history
        .last()
        .map(|entry| entry.height)
        .unwrap_or(0);
    let previous_hash = validate_signer_set(&state.signers)?;
    let next_hash = validate_governed_signer_set(state.profile, &transition.new_signers)?;
    if !state.storage_challenges.is_empty() {
        return Err(EvechainError::Consensus(
            "signer rotation is blocked while storage audit challenges are pending".to_string(),
        ));
    }
    if transition.prev_epoch != state.signer_epoch
        || transition.epoch != next_epoch
        || (enforce_current_state_anchor && transition.height != next_height)
        || transition.height <= last_transition_height
        || transition.prev_signer_set_hash != previous_hash
        || transition.new_signer_set_hash != next_hash
        || transition.consensus_parameters_hash != state.consensus_parameters_hash
        || transition.transition_certificate.is_some()
        || !transition.transition_event_id.is_empty()
        || !transition.transition_event_hash.is_empty()
    {
        return Err(EvechainError::Consensus(
            "signer transition does not match the current epoch, height, signer set, or consensus policy"
                .to_string(),
        ));
    }
    let digest = transition.compute_transition_payload_digest()?;
    if transition.transition_payload_digest != digest {
        return Err(EvechainError::Consensus(
            "signer transition payload digest is not canonical".to_string(),
        ));
    }
    verify_new_signer_acceptances(state, transition)?;

    state.signer_epoch = transition.epoch;
    state.signers = transition.new_signers.clone();
    state.signer_membership_history.push(transition.clone());
    Ok(())
}

pub fn verify_signer_transition_certificate(
    transition: &SignerEpochTransition,
    certificate: &QuorumCertificate,
    previous_signers: &[ConsensusSigner],
    context: &ConsensusVerificationContext,
) -> EResult<()> {
    let expected_event_id = &transition.transition_event_id;
    let expected_event_hash = &transition.transition_event_hash;
    let event_position = certificate
        .ordered_event_ids
        .iter()
        .position(|event_id| event_id == expected_event_id);
    let event_hash_matches = event_position
        .and_then(|position| certificate.event_hashes.get(position))
        .is_some_and(|event_hash| event_hash == expected_event_hash);
    if transition.transition_certificate.as_ref() != Some(certificate)
        || expected_event_id.trim().is_empty()
        || expected_event_hash.len() != 64
        || !expected_event_hash
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
        || certificate.height != transition.height
        || certificate.epoch != transition.prev_epoch
        || certificate.signer_set_hash != transition.prev_signer_set_hash
        || certificate.consensus_parameters_hash != transition.consensus_parameters_hash
        || certificate.operation_scope != "rotate_signer_set"
        || !event_hash_matches
    {
        return Err(EvechainError::Consensus(
            "signer transition is not bound to the outgoing-set commit certificate for its exact immutable event"
                .to_string(),
        ));
    }
    verify_quorum_certificate_strict(certificate, previous_signers, context)
}

pub fn apply_signer_epoch_transition_event(
    state: &mut NetworkLedgerState,
    transition: &SignerEpochTransition,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    let before = state.compute_state_root()?;
    verify_and_apply_signer_epoch_transition(state, transition, true)?;
    let after = state.compute_state_root()?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let event = LedgerEvent::build(
        sequence,
        state.latest_event_hash().into_iter().collect(),
        &state.network_id,
        "signer_epoch",
        transition.epoch.to_string(),
        "SIGNER_EPOCH_TRANSITION",
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        serde_json::json!({ "transition": transition }),
        before,
        after,
    )?;
    if let Some(committed) = state.signer_membership_history.last_mut() {
        committed.transition_event_id = event.event_id.clone();
        committed.transition_event_hash = event.event_hash.clone();
    }
    state.events.push(event.clone());
    Ok(event)
}

pub fn apply_protocol_upgrade_schedule(
    state: &mut NetworkLedgerState,
    schedule: &ProtocolUpgradeSchedule,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    if state.pending_protocol_upgrade.is_some() {
        return Err(EvechainError::Consensus(
            "a protocol upgrade is already scheduled; cancel it through an explicit governance operation before scheduling another"
                .to_string(),
        ));
    }
    schedule.validate(state.height, &state.protocol_version, &state.network_id)?;
    let before = state.compute_state_root()?;
    state.pending_protocol_upgrade = Some(schedule.clone());
    let after = state.compute_state_root()?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let event = LedgerEvent::build(
        sequence,
        state.latest_event_hash().into_iter().collect(),
        &state.network_id,
        "protocol_upgrade",
        &schedule.upgrade_id,
        "PROTOCOL_UPGRADE_SCHEDULED",
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        serde_json::json!({ "schedule": schedule }),
        before,
        after,
    )?;
    state.events.push(event.clone());
    Ok(event)
}

pub fn apply_protocol_upgrade_cancellation(
    state: &mut NetworkLedgerState,
    upgrade_id: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    let schedule = state.pending_protocol_upgrade.clone().ok_or_else(|| {
        EvechainError::NotFound("no pending protocol upgrade is scheduled".to_string())
    })?;
    let cancellation_height = state
        .height
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("height overflow".to_string()))?;
    if schedule.upgrade_id != upgrade_id || cancellation_height >= schedule.activation_height {
        return Err(EvechainError::Consensus(
            "protocol upgrade can only be cancelled by its exact id before activation height"
                .to_string(),
        ));
    }
    let before = state.compute_state_root()?;
    state.pending_protocol_upgrade = None;
    let after = state.compute_state_root()?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let event = LedgerEvent::build(
        sequence,
        state.latest_event_hash().into_iter().collect(),
        &state.network_id,
        "protocol_upgrade",
        &schedule.upgrade_id,
        "PROTOCOL_UPGRADE_CANCELLED",
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        serde_json::json!({
            "cancellation_height": cancellation_height,
            "schedule": schedule,
        }),
        before,
        after,
    )?;
    state.events.push(event.clone());
    Ok(event)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProtocolUpgradeMigrationReport {
    pub migration_digest: String,
    pub cancelled_legacy_projections: Vec<String>,
    pub deactivated_projection_coverages: Vec<String>,
    pub refunded_balances: BTreeMap<String, String>,
    #[serde(default)]
    pub normalized_loan_obligations: Vec<crate::loans::LoanObligationBackingMigration>,
}

/// Applies the sole v2.1.0 -> v2.2.0 state migration. Legacy projections have
/// no payout-wallet mandate, so they cannot remain settleable after v2.2.0.
/// Refunds and cancellations are performed on a clone and committed together.
pub(crate) fn apply_protocol_upgrade_migration(
    state: &mut NetworkLedgerState,
    migration_digest: &str,
    timestamp_ms: u64,
) -> EResult<ProtocolUpgradeMigrationReport> {
    if state.protocol_version != LEGACY_PROTOCOL_VERSION
        || migration_digest != LEGACY_PROJECTION_MANDATE_MIGRATION_DIGEST
        || !compiled_migration_digest_supported(migration_digest)
    {
        return Err(EvechainError::Consensus(
            "protocol migration is not supported for this source version or release manifest"
                .to_string(),
        ));
    }

    let mut staged = state.clone();
    let mut cancelled_legacy_projections = Vec::new();
    let mut deactivated_projection_coverages = Vec::new();
    let mut refunded_balances = BTreeMap::new();
    let legacy_projections: Vec<ProjectionPosition> = staged
        .projections
        .values()
        .filter(|projection| {
            projection.status == ProjectionStatus::Active && projection.payout_mandate.is_legacy()
        })
        .cloned()
        .collect();

    for mut projection in legacy_projections {
        let escrow_wallet_id =
            crate::economy::projection_escrow_wallet_id(&projection.projection_id);
        let escrow_balance =
            crate::economy::asset_balance(&staged, &projection.asset, &escrow_wallet_id);
        if escrow_balance != projection.principal {
            return Err(EvechainError::Validation(format!(
                "legacy projection {} has escrow {}, expected principal {}; refusing protocol migration",
                projection.projection_id, escrow_balance, projection.principal
            )));
        }

        crate::economy::move_asset(
            &mut staged,
            &projection.asset,
            &escrow_wallet_id,
            &projection.wallet_id,
            projection.principal,
            timestamp_ms,
        )?;

        let asset_key = match &projection.asset {
            EconomicAsset::Token(token_id) => format!("TOKEN:{token_id}"),
            EconomicAsset::Resource(dimension_id) => format!("RESOURCE:{dimension_id}"),
        };
        refunded_balances.insert(
            format!(
                "{asset_key}:{}:{}",
                projection.wallet_id, projection.projection_id
            ),
            projection.principal.to_string(),
        );

        projection.status = ProjectionStatus::Cancelled;
        projection.outcome_tag = Some("cancelled:legacy-payout-mandate-required".to_string());
        projection.outcome_evidence_ref = Some(format!(
            "protocol-migration://{LEGACY_PROTOCOL_VERSION}-to-{PROTOCOL_VERSION}/{}",
            projection.projection_id
        ));
        let evidence_bytes = canonical_json_bytes(&(
            migration_digest,
            projection.projection_id.as_str(),
            projection.wallet_id.as_str(),
            projection.principal,
            timestamp_ms,
        ))?;
        let evidence_hash = blake3_hex(&evidence_bytes);
        projection.outcome_evidence_hash = Some(evidence_hash.clone());
        projection.outcome_hash = Some(blake3_hex(&canonical_json_bytes(&(
            "legacy-projection-refund",
            migration_digest,
            projection.projection_id.as_str(),
            projection.principal,
            evidence_hash,
            timestamp_ms,
        ))?));
        projection.version = projection.version.checked_add(1).ok_or_else(|| {
            EvechainError::Validation("projection version overflow during migration".to_string())
        })?;
        cancelled_legacy_projections.push(projection.projection_id.clone());
        staged
            .projections
            .insert(projection.projection_id.clone(), projection);
    }

    let cancelled_projection_ids: BTreeSet<String> =
        cancelled_legacy_projections.iter().cloned().collect();
    for coverage in staged.insurance_coverages.values_mut() {
        if coverage.active
            && coverage.reference_kind == InsuranceReferenceKind::ProjectionLoss
            && cancelled_projection_ids.contains(&coverage.reference_id)
        {
            coverage.active = false;
            coverage.version = coverage.version.checked_add(1).ok_or_else(|| {
                EvechainError::Validation(
                    "insurance coverage version overflow during migration".to_string(),
                )
            })?;
            deactivated_projection_coverages.push(coverage.coverage_id.clone());
        }
    }

    // v2.1 tags can overstate recoverable units because interest was counted
    // as holdings and transfer fees can destroy or redirect tagged units.
    // Normalize them deterministically before v2.2 invariant checks activate.
    let normalized_loan_obligations =
        crate::loans::migrate_legacy_loan_obligation_backing(&mut staged)?;

    let token_ids: BTreeSet<String> = cancelled_legacy_projections
        .iter()
        .filter_map(|projection_id| {
            staged
                .projections
                .get(projection_id)
                .and_then(|projection| match &projection.asset {
                    EconomicAsset::Token(token_id) => Some(token_id.clone()),
                    EconomicAsset::Resource(_) => None,
                })
        })
        .collect();
    let dimension_ids: BTreeSet<String> = cancelled_legacy_projections
        .iter()
        .filter_map(|projection_id| {
            staged
                .projections
                .get(projection_id)
                .and_then(|projection| match &projection.asset {
                    EconomicAsset::Resource(dimension_id) => Some(dimension_id.clone()),
                    EconomicAsset::Token(_) => None,
                })
        })
        .collect();
    for token_id in token_ids {
        if !crate::supply::verify_token_supply_conservation(&staged, &token_id)? {
            return Err(EvechainError::Validation(format!(
                "token supply conservation failed while migrating legacy projection {token_id}"
            )));
        }
    }
    for dimension_id in dimension_ids {
        if !crate::economy::verify_resource_supply_conservation(&staged, &dimension_id)? {
            return Err(EvechainError::Validation(format!(
                "resource supply conservation failed while migrating legacy projection {dimension_id}"
            )));
        }
    }

    let report = ProtocolUpgradeMigrationReport {
        migration_digest: migration_digest.to_string(),
        cancelled_legacy_projections,
        deactivated_projection_coverages,
        refunded_balances,
        normalized_loan_obligations,
    };
    *state = staged;
    Ok(report)
}

pub fn apply_protocol_upgrade_activation(
    state: &mut NetworkLedgerState,
    upgrade_id: &str,
    release_manifest_hash: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    // The migration, protocol switch, history record and activation event form
    // one state transition. Do not commit any of them until the final event has
    // been constructed successfully.
    let mut staged = state.clone();
    let schedule = staged.pending_protocol_upgrade.clone().ok_or_else(|| {
        EvechainError::NotFound("no pending protocol upgrade is scheduled".to_string())
    })?;
    let activation_height = staged
        .height
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("height overflow".to_string()))?;
    if schedule.upgrade_id != upgrade_id
        || schedule.activation_height != activation_height
        || schedule.from_protocol_version != staged.protocol_version
        || schedule.to_protocol_version != PROTOCOL_VERSION
        || !is_protocol_version_supported(&schedule.to_protocol_version)
        || schedule.release_manifest_hash != release_manifest_hash
        || schedule.release_manifest_hash != compiled_release_manifest_hash()
        || !compiled_migration_digest_supported(&schedule.migration_digest)
    {
        return Err(EvechainError::Consensus(
            "this runtime cannot activate the scheduled upgrade: height, version, or release manifest does not match"
                .to_string(),
        ));
    }

    let before = staged.compute_state_root()?;
    let migration =
        apply_protocol_upgrade_migration(&mut staged, &schedule.migration_digest, timestamp_ms)?;
    staged.protocol_version = schedule.to_protocol_version.clone();
    crate::supply::verify_all_economic_supply_conservation(&staged)?;
    staged.protocol_upgrade_history.push(ProtocolUpgradeRecord {
        schedule: schedule.clone(),
        activated_height: activation_height,
        release_manifest_hash: release_manifest_hash.to_string(),
    });
    staged.pending_protocol_upgrade = None;
    let after = staged.compute_state_root()?;
    let sequence = (staged.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    staged.logical_clock = staged
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let event = LedgerEvent::build(
        sequence,
        staged.latest_event_hash().into_iter().collect(),
        &staged.network_id,
        "protocol_upgrade",
        &schedule.upgrade_id,
        "PROTOCOL_UPGRADE_ACTIVATED",
        actor_pubkey,
        staged.logical_clock,
        timestamp_ms,
        serde_json::json!({
            "activation_height": activation_height,
            "release_manifest_hash": release_manifest_hash,
            "migration": migration,
            "schedule": schedule,
        }),
        before,
        after,
    )?;
    staged.events.push(event.clone());
    *state = staged;
    Ok(event)
}

pub fn verify_governance_event_certificate_anchors(state: &NetworkLedgerState) -> EResult<()> {
    for event in state.events.iter().filter(|event| {
        matches!(
            event.operation.as_str(),
            "PROTOCOL_UPGRADE_SCHEDULED"
                | "PROTOCOL_UPGRADE_CANCELLED"
                | "PROTOCOL_UPGRADE_ACTIVATED"
        )
    }) {
        let expected_height = match event.operation.as_str() {
            "PROTOCOL_UPGRADE_SCHEDULED" => {
                let schedule: ProtocolUpgradeSchedule =
                    serde_json::from_value(event.payload.get("schedule").cloned().ok_or_else(
                        || EvechainError::Serialization("missing scheduled upgrade".to_string()),
                    )?)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?;
                if event.entity_id != schedule.upgrade_id {
                    return Err(EvechainError::Consensus(
                        "protocol upgrade schedule event id does not match its schedule"
                            .to_string(),
                    ));
                }
                schedule.scheduled_height
            }
            "PROTOCOL_UPGRADE_CANCELLED" => {
                let schedule: ProtocolUpgradeSchedule =
                    serde_json::from_value(event.payload.get("schedule").cloned().ok_or_else(
                        || EvechainError::Serialization("missing cancelled upgrade".to_string()),
                    )?)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?;
                if event.entity_id != schedule.upgrade_id {
                    return Err(EvechainError::Consensus(
                        "protocol upgrade cancellation event id does not match its schedule"
                            .to_string(),
                    ));
                }
                event
                    .payload
                    .get("cancellation_height")
                    .and_then(|value| value.as_u64())
                    .filter(|height| *height < schedule.activation_height)
                    .ok_or_else(|| {
                        EvechainError::Consensus(
                            "protocol upgrade cancellation occurred at or after activation height"
                                .to_string(),
                        )
                    })?
            }
            "PROTOCOL_UPGRADE_ACTIVATED" => {
                let schedule: ProtocolUpgradeSchedule =
                    serde_json::from_value(event.payload.get("schedule").cloned().ok_or_else(
                        || EvechainError::Serialization("missing activated upgrade".to_string()),
                    )?)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?;
                if event.entity_id != schedule.upgrade_id {
                    return Err(EvechainError::Consensus(
                        "protocol upgrade activation event id does not match its schedule"
                            .to_string(),
                    ));
                }
                event
                    .payload
                    .get("activation_height")
                    .and_then(|value| value.as_u64())
                    .filter(|height| *height == schedule.activation_height)
                    .ok_or_else(|| {
                        EvechainError::Consensus(
                            "protocol upgrade activation occurred outside its scheduled height"
                                .to_string(),
                        )
                    })?
            }
            _ => unreachable!("governance event filter is exhaustive"),
        };
        let anchored = state.certificates.values().any(|certificate| {
            if certificate.height != expected_height || certificate.network_id != state.network_id {
                return false;
            }
            let Some(position) = certificate
                .ordered_event_ids
                .iter()
                .position(|event_id| event_id == &event.event_id)
            else {
                return false;
            };
            certificate.event_hashes.get(position) == Some(&event.event_hash)
        });
        if !anchored {
            return Err(EvechainError::Consensus(format!(
                "governance event {} is not anchored to a matching height quorum certificate",
                event.event_id
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::GenesisConfig;
    use evechain_types::{KeypairMaterial, NetworkProfile};
    use std::collections::BTreeMap;

    #[test]
    fn signer_acceptance_is_bound_to_network_epoch_and_signer_identity() -> EResult<()> {
        let key = KeypairMaterial::generate("new signer");
        let signer = ConsensusSigner {
            signer_id: "signer-new".to_string(),
            node_id: "node-new".to_string(),
            signer_pubkey_hex: key.public_key_hex.clone(),
            weight: 25,
            active: true,
            joined_epoch: 2,
        };
        let bytes =
            signer_acceptance_signing_bytes("evechain-test", &"a".repeat(64), &signer, 2, 10)?;
        let signature = key.sign(&bytes)?;
        verify_ed25519(&signer.signer_pubkey_hex, &bytes, &signature)?;
        let wrong =
            signer_acceptance_signing_bytes("other-network", &"a".repeat(64), &signer, 2, 10)?;
        assert!(verify_ed25519(&signer.signer_pubkey_hex, &wrong, &signature).is_err());
        Ok(())
    }

    #[test]
    fn new_signer_acceptance_is_required_and_bound_to_join_epoch() -> EResult<()> {
        let old_keys: Vec<KeypairMaterial> = (0..4)
            .map(|index| KeypairMaterial::generate(&format!("old signer {index}")))
            .collect();
        let old_signers: Vec<ConsensusSigner> = old_keys
            .iter()
            .enumerate()
            .map(|(index, key)| ConsensusSigner {
                signer_id: format!("signer-{index}"),
                node_id: format!("node-{index}"),
                signer_pubkey_hex: key.public_key_hex.clone(),
                weight: 25,
                active: true,
                joined_epoch: 1,
            })
            .collect();
        let genesis = GenesisConfig::for_profile(
            NetworkProfile::Sandbox,
            "evechain-governance-test",
            "governance test",
            old_signers.clone(),
        );
        let state = NetworkLedgerState::try_new(&genesis)?;

        let new_key = KeypairMaterial::generate("replacement signer");
        let new_signer = ConsensusSigner {
            signer_id: "signer-3".to_string(),
            node_id: "node-3".to_string(),
            signer_pubkey_hex: new_key.public_key_hex.clone(),
            weight: 25,
            active: true,
            joined_epoch: 2,
        };
        let mut new_signers = old_signers;
        new_signers[3] = new_signer.clone();
        let bytes = signer_acceptance_signing_bytes(
            &state.network_id,
            &state.genesis_commitment,
            &new_signer,
            2,
            1,
        )?;
        let signature = new_key.sign(&bytes)?;
        let mut acceptances = BTreeMap::new();
        acceptances.insert(new_signer.signer_id.clone(), signature);

        let transition = SignerEpochTransition {
            prev_epoch: 1,
            epoch: 2,
            height: 1,
            prev_signer_set_hash: validate_signer_set(&state.signers)?,
            new_signer_set_hash: validate_signer_set(&new_signers)?,
            consensus_parameters_hash: state.consensus_parameters_hash.clone(),
            transition_payload_digest: String::new(),
            new_signers,
            new_signer_acceptances: acceptances,
            transition_event_id: String::new(),
            transition_event_hash: String::new(),
            transition_certificate: None,
        };
        verify_new_signer_acceptances(&state, &transition)?;

        let mut missing = transition;
        missing.new_signer_acceptances.clear();
        assert!(verify_new_signer_acceptances(&state, &missing).is_err());
        Ok(())
    }

    fn legacy_projection_migration_state(escrow_amount: u128) -> EResult<NetworkLedgerState> {
        let mut genesis = GenesisConfig::for_profile(
            NetworkProfile::Sandbox,
            "legacy-projection-migration",
            "Legacy Projection Migration",
            Vec::new(),
        );
        genesis.protocol_version = LEGACY_PROTOCOL_VERSION.to_string();
        let mut state = NetworkLedgerState::try_new(&genesis)?;
        state.wallets.insert(
            "wallet_investor".to_string(),
            WalletEntity {
                wallet_id: "wallet_investor".to_string(),
                name: "Investor".to_string(),
                region_id: String::new(),
                space_id: String::new(),
                ghost: false,
                owner_pubkey: "investor-owner".to_string(),
                authorized_keys: BTreeMap::new(),
                approval_threshold: 1,
                receive_policy: WalletReceivePolicy::Open,
                created_at_ms: 1,
                version: 1,
            },
        );
        state.resource_dimensions.insert(
            "energy".to_string(),
            ResourceDimension {
                dimension_id: "energy".to_string(),
                kind: ResourceDimensionKind::Energy,
                issuer_wallet_id: "wallet_investor".to_string(),
                max_supply: 1_000,
                total_supply: 100,
                total_consumed: 0,
                unit_value_base: 1,
                market_price_base: None,
                market_price_updated_at_ms: None,
                transferable: true,
                created_at_ms: 1,
                created_by: "investor-owner".to_string(),
                version: 1,
            },
        );
        let escrow_wallet_id = crate::economy::projection_escrow_wallet_id("projection_legacy");
        state.resource_balances.insert(
            escrow_wallet_id.clone(),
            ResourceVectorBalance {
                wallet_id: escrow_wallet_id,
                vector: ResourceVector::new_four(0, 0, escrow_amount, 0),
                updated_at_ms: 100,
                version: 1,
            },
        );
        state.projections.insert(
            "projection_legacy".to_string(),
            ProjectionPosition {
                projection_id: "projection_legacy".to_string(),
                wallet_id: "wallet_investor".to_string(),
                asset: EconomicAsset::Resource("energy".to_string()),
                principal: 100,
                payout_wallet_id: "legacy-payout-wallet".to_string(),
                payout_mandate: ProjectionPayoutMandate::default(),
                created_at_ms: 100,
                settlement_after_ms: 500,
                max_loss_bps: 2_000,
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
        state.insurance_coverages.insert(
            "coverage_legacy".to_string(),
            InsuranceCoverage {
                coverage_id: "coverage_legacy".to_string(),
                pool_id: "pool_legacy".to_string(),
                insured_wallet_id: "wallet_investor".to_string(),
                reference_kind: InsuranceReferenceKind::ProjectionLoss,
                reference_id: "projection_legacy".to_string(),
                coverage_amount: 50,
                premium_paid: 2,
                claims_paid: 0,
                active: true,
                created_at_ms: 100,
                version: 1,
            },
        );
        Ok(state)
    }

    #[test]
    fn v2_2_migration_refunds_legacy_projections_and_deactivates_coverage() -> EResult<()> {
        let mut state = legacy_projection_migration_state(100)?;
        let report = apply_protocol_upgrade_migration(
            &mut state,
            LEGACY_PROJECTION_MANDATE_MIGRATION_DIGEST,
            2_000,
        )?;

        assert_eq!(
            report.cancelled_legacy_projections,
            vec!["projection_legacy".to_string()]
        );
        assert_eq!(
            report.deactivated_projection_coverages,
            vec!["coverage_legacy".to_string()]
        );
        assert_eq!(
            report
                .refunded_balances
                .get("RESOURCE:energy:wallet_investor:projection_legacy"),
            Some(&"100".to_string())
        );
        assert_eq!(
            state.projections["projection_legacy"].status,
            ProjectionStatus::Cancelled
        );
        assert_eq!(
            state.projections["projection_legacy"]
                .outcome_tag
                .as_deref(),
            Some("cancelled:legacy-payout-mandate-required")
        );
        assert!(!state.insurance_coverages["coverage_legacy"].active);
        assert_eq!(
            state
                .resource_balances
                .get("wallet_investor")
                .unwrap()
                .vector
                .get("energy"),
            100
        );
        assert_eq!(
            crate::economy::asset_balance(
                &state,
                &EconomicAsset::Resource("energy".to_string()),
                &crate::economy::projection_escrow_wallet_id("projection_legacy"),
            ),
            0
        );
        assert!(crate::economy::verify_resource_supply_conservation(
            &state, "energy"
        )?);
        Ok(())
    }

    #[test]
    fn v2_2_migration_reports_deterministic_loan_backing_normalization() -> EResult<()> {
        let mut state = legacy_projection_migration_state(100)?;
        state.balances.insert(
            NetworkLedgerState::balance_key("token_legacy", "wallet_investor"),
            TokenBalanceRecord {
                token_id: "token_legacy".to_string(),
                wallet_id: "wallet_investor".to_string(),
                vector: TokenVector::new_four(100, 0, 0, 0),
                updated_at_ms: 1,
                version: 1,
            },
        );
        for (loan_id, outstanding, due_at_ms) in [
            ("loan_early", 100u128, 10u64),
            ("loan_late", 80u128, 20u64),
        ] {
            state.loan_obligations.insert(
                loan_id.to_string(),
                LoanObligationTag {
                    loan_id: loan_id.to_string(),
                    token_id: "token_legacy".to_string(),
                    borrower_wallet_id: "wallet_investor".to_string(),
                    outstanding_amount: outstanding,
                    unbacked_amount: 0,
                    holdings: BTreeMap::from([(
                        "wallet_investor".to_string(),
                        outstanding,
                    )]),
                    due_at_ms: Some(due_at_ms),
                    status: LoanObligationStatus::Active,
                    created_at_ms: 1,
                    version: 1,
                },
            );
        }

        let report = apply_protocol_upgrade_migration(
            &mut state,
            LEGACY_PROJECTION_MANDATE_MIGRATION_DIGEST,
            2_000,
        )?;

        assert_eq!(report.normalized_loan_obligations.len(), 1);
        assert_eq!(
            report.normalized_loan_obligations[0].loan_id,
            "loan_late"
        );
        assert_eq!(
            state.loan_obligations["loan_early"].holdings["wallet_investor"],
            100
        );
        assert!(state.loan_obligations["loan_late"].holdings.is_empty());
        assert_eq!(state.loan_obligations["loan_late"].unbacked_amount, 80);
        crate::loans::verify_loan_obligation_invariants(&state)?;
        Ok(())
    }

    #[test]
    fn v2_2_migration_fails_atomically_when_legacy_escrow_is_inconsistent() -> EResult<()> {
        let mut state = legacy_projection_migration_state(99)?;
        let before = state.clone();
        let result = apply_protocol_upgrade_migration(
            &mut state,
            LEGACY_PROJECTION_MANDATE_MIGRATION_DIGEST,
            2_000,
        );
        assert!(result.is_err());
        assert_eq!(state, before);
        Ok(())
    }

    #[test]
    fn upgrade_schedule_requires_monotonic_version_hashes_and_delay() -> EResult<()> {
        let mut schedule = ProtocolUpgradeSchedule {
            upgrade_id: String::new(),
            network_id: "evechain-test".to_string(),
            from_protocol_version: "vector-network/2.1.0".to_string(),
            to_protocol_version: "vector-network/2.2.0".to_string(),
            release_manifest_hash: "a".repeat(64),
            migration_digest: "b".repeat(64),
            scheduled_height: 11,
            activation_height: 13,
        };
        schedule.upgrade_id = schedule.compute_id()?;
        schedule.validate(10, "vector-network/2.1.0", "evechain-test")?;
        schedule.activation_height = 12;
        assert!(schedule
            .validate(10, "vector-network/2.1.0", "evechain-test")
            .is_err());
        Ok(())
    }
}
