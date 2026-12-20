use crate::consensus_gate::verify_quorum_certificate_strict;
use crate::state::NetworkLedgerState;
use evechain_types::*;

fn next_height(state: &NetworkLedgerState) -> EResult<u64> {
    state
        .height
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("ledger height overflow".to_string()))
}

fn build_event(
    state: &mut NetworkLedgerState,
    actor_pubkey: &str,
    timestamp_ms: u64,
    entity_kind: &str,
    entity_id: &str,
    operation: &str,
    payload: serde_json::Value,
    before_hash: String,
    after_hash: String,
) -> EResult<LedgerEvent> {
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
        entity_kind,
        entity_id,
        operation,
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

fn validate_storage_provider(
    state: &NetworkLedgerState,
    provider_node_id: &str,
    owner_pubkey_hex: &str,
    provider_pubkey_hex: &str,
) -> EResult<()> {
    let participant = state
        .participants
        .values()
        .find(|participant| {
            participant.public_key_hex == owner_pubkey_hex
                && participant.node_id == provider_node_id
                && participant.node_pubkey_hex == provider_pubkey_hex
                && participant.status == ParticipationStatus::Active
        })
        .ok_or_else(|| {
            EvechainError::Authorization(
                "storage provider must be an active enrolled participant bound to the declared node"
                    .to_string(),
            )
        })?;
    let node = state.nodes.get(provider_node_id).ok_or_else(|| {
        EvechainError::NotFound("storage provider node is not enrolled".to_string())
    })?;
    if node.node_id != provider_node_id
        || node.participant_id.as_deref() != Some(participant.participant_id.as_str())
        || node.node_pubkey_hex != provider_pubkey_hex
        || node.node_kind != participant.node_kind
        || !node.healthy
        || node.node_kind == NodeKind::LightParticipant
    {
        return Err(EvechainError::Authorization(
            "storage agreement must be bound to an enrolled full node and participant".to_string(),
        ));
    }
    Ok(())
}

pub fn apply_register_storage_agreement(
    state: &mut NetworkLedgerState,
    agreement: &StorageAgreement,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    agreement.validate()?;
    if agreement.network_id != state.network_id
        || agreement.created_height != next_height(state)?
        || agreement.owner_pubkey_hex != actor_pubkey
        || state.storage_agreements.contains_key(&agreement.agreement_id)
    {
        return Err(EvechainError::Validation(
            "storage agreement is duplicate or not bound to this network, actor, and height"
                .to_string(),
        ));
    }
    validate_storage_provider(
        state,
        &agreement.provider_node_id,
        &agreement.owner_pubkey_hex,
        &agreement.provider_pubkey_hex,
    )?;
    let before = state.compute_state_root()?;
    state
        .storage_agreements
        .insert(agreement.agreement_id.clone(), agreement.clone());
    let after = state.compute_state_root()?;
    build_event(
        state,
        actor_pubkey,
        timestamp_ms,
        "storage_agreement",
        &agreement.agreement_id,
        "STORAGE_AGREEMENT_REGISTERED",
        serde_json::json!({ "agreement": agreement }),
        before,
        after,
    )
}

pub fn apply_issue_storage_challenge(
    state: &mut NetworkLedgerState,
    challenge: &StorageChallenge,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    challenge.validate()?;
    let agreement = state
        .storage_agreements
        .get(&challenge.agreement_id)
        .ok_or_else(|| EvechainError::NotFound("storage agreement not found".to_string()))?;
    let expected_issued = next_height(state)?;
    if challenge.issued_height != expected_issued
        || challenge.randomness_height <= expected_issued
        || challenge.signer_epoch != state.signer_epoch
        || challenge.deadline_height >= agreement.expires_height
        || challenge.sample_count as u32 > agreement.commitment.chunk_count
        || state.storage_challenges.contains_key(&challenge.challenge_id)
        || state
            .storage_challenges
            .values()
            .any(|pending| pending.agreement_id == challenge.agreement_id)
    {
        return Err(EvechainError::Validation(
            "storage challenge height, signer epoch, expiry, or uniqueness is invalid".to_string(),
        ));
    }
    let before = state.compute_state_root()?;
    state
        .storage_challenges
        .insert(challenge.challenge_id.clone(), challenge.clone());
    let after = state.compute_state_root()?;
    build_event(
        state,
        actor_pubkey,
        timestamp_ms,
        "storage_challenge",
        &challenge.challenge_id,
        "STORAGE_CHALLENGE_ISSUED",
        serde_json::json!({ "challenge": challenge }),
        before,
        after,
    )
}

fn verify_storage_response(
    state: &NetworkLedgerState,
    response: &StorageProofResponse,
    require_committed_randomness: bool,
    enforce_live_height: bool,
    submitted_at_ms: u64,
) -> EResult<(StorageProofReceipt, Vec<u32>)> {
    let challenge = state
        .storage_challenges
        .get(&response.challenge_id)
        .ok_or_else(|| EvechainError::NotFound("storage challenge is not pending".to_string()))?;
    let agreement = state
        .storage_agreements
        .get(&response.agreement_id)
        .ok_or_else(|| EvechainError::NotFound("storage agreement not found".to_string()))?;
    validate_storage_provider(
        state,
        &agreement.provider_node_id,
        &agreement.owner_pubkey_hex,
        &agreement.provider_pubkey_hex,
    )?;
    let next = next_height(state)?;
    if (enforce_live_height && response.response_height != next)
        || response.response_height <= challenge.randomness_height
        || response.response_height > challenge.deadline_height
        || response.response_timestamp_ms == 0
        || response.response_timestamp_ms > submitted_at_ms
        || state.signer_epoch != challenge.signer_epoch
    {
        return Err(EvechainError::Consensus(
            "storage proof response is outside its committed challenge window or signer epoch"
                .to_string(),
        ));
    }
    let randomness_qc = &response.randomness_certificate;
    if randomness_qc.height != challenge.randomness_height
        || randomness_qc.epoch != challenge.signer_epoch
        || randomness_qc.network_id != state.network_id
    {
        return Err(EvechainError::Consensus(
            "storage challenge randomness must come from the designated future finalized height"
                .to_string(),
        ));
    }
    let ctx = state.consensus_context()?.for_epoch(challenge.signer_epoch)?;
    verify_quorum_certificate_strict(randomness_qc, &state.signers, &ctx)?;
    if require_committed_randomness
        && state
            .certificates
            .get(&randomness_qc.certificate_id)
            != Some(randomness_qc)
    {
        return Err(EvechainError::Consensus(
            "storage challenge randomness certificate is not present in the committed ledger history"
                .to_string(),
        ));
    }
    response.verify_provider_signature(&state.network_id, &agreement.provider_pubkey_hex)?;
    let sampled_indices = response.verify_samples(agreement, challenge)?;
    let proof_bytes = canonical_json_bytes(response)?;
    let proof_digest = blake3_hex(&proof_bytes);
    let proof_id = format!("storage-proof_{}", &proof_digest[..32]);
    let receipt = StorageProofReceipt {
        proof_id,
        agreement_id: agreement.agreement_id.clone(),
        challenge_id: challenge.challenge_id.clone(),
        randomness_certificate_id: randomness_qc.certificate_id.clone(),
        sampled_indices: sampled_indices.clone(),
        proof_digest,
        verified_height: response.response_height,
        submitted_at_ms: response.response_timestamp_ms,
    };
    Ok((receipt, sampled_indices))
}

pub fn apply_submit_storage_proof(
    state: &mut NetworkLedgerState,
    response: &StorageProofResponse,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    let agreement = state
        .storage_agreements
        .get(&response.agreement_id)
        .ok_or_else(|| EvechainError::NotFound("storage agreement not found".to_string()))?;
    if actor_pubkey != agreement.provider_pubkey_hex {
        return Err(EvechainError::Authorization(
            "only the registered storage node identity may submit this audit response".to_string(),
        ));
    }
    let (receipt, _) = verify_storage_response(state, response, true, true, timestamp_ms)?;
    if state.storage_proof_receipts.contains_key(&receipt.proof_id) {
        return Err(EvechainError::AlreadyExists(
            "storage proof receipt already exists".to_string(),
        ));
    }
    let before = state.compute_state_root()?;
    state.storage_challenges.remove(&response.challenge_id);
    state
        .storage_proof_receipts
        .insert(receipt.proof_id.clone(), receipt.clone());
    let after = state.compute_state_root()?;
    build_event(
        state,
        actor_pubkey,
        timestamp_ms,
        "storage_proof",
        &receipt.proof_id,
        "STORAGE_PROOF_SUBMITTED",
        serde_json::json!({ "response": response, "receipt": receipt }),
        before,
        after,
    )
}


pub fn apply_expire_storage_challenge(
    state: &mut NetworkLedgerState,
    challenge_id: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    let challenge = state
        .storage_challenges
        .get(challenge_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound("pending storage challenge not found".to_string()))?;
    let expired_height = next_height(state)?;
    if expired_height <= challenge.deadline_height {
        return Err(EvechainError::Consensus(
            "storage challenge cannot expire before its committed deadline".to_string(),
        ));
    }
    let before = state.compute_state_root()?;
    state.storage_challenges.remove(challenge_id);
    let after = state.compute_state_root()?;
    build_event(
        state,
        actor_pubkey,
        timestamp_ms,
        "storage_challenge",
        challenge_id,
        "STORAGE_CHALLENGE_EXPIRED",
        serde_json::json!({
            "challenge": challenge,
            "expired_height": expired_height,
        }),
        before,
        after,
    )
}


pub fn apply_expire_storage_challenge(
    state: &mut NetworkLedgerState,
    challenge_id: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    let challenge = state
        .storage_challenges
        .get(challenge_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound("pending storage challenge not found".to_string()))?;
    let expired_height = next_height(state)?;
    if expired_height <= challenge.deadline_height {
        return Err(EvechainError::Consensus(
            "storage challenge cannot expire before its committed deadline".to_string(),
        ));
    }
    let before = state.compute_state_root()?;
    state.storage_challenges.remove(challenge_id);
    let after = state.compute_state_root()?;
    build_event(
        state,
        actor_pubkey,
        timestamp_ms,
        "storage_challenge",
        challenge_id,
        "STORAGE_CHALLENGE_EXPIRED",
        serde_json::json!({
            "challenge": challenge,
            "expired_height": expired_height,
        }),
        before,
        after,
    )
}

pub fn replay_storage_event(state: &mut NetworkLedgerState, event: &LedgerEvent) -> EResult<()> {
    match event.operation.as_str() {
        "STORAGE_AGREEMENT_REGISTERED" => {
            let agreement: StorageAgreement = serde_json::from_value(
                event.payload.get("agreement").cloned().ok_or_else(|| {
                    EvechainError::Serialization("missing storage agreement event payload".to_string())
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            agreement.validate()?;
            if agreement.network_id != state.network_id
                || agreement.owner_pubkey_hex != event.actor_pubkey
                || agreement.agreement_id != event.entity_id
                || state.storage_agreements.contains_key(&agreement.agreement_id)
            {
                return Err(EvechainError::Validation(
                    "storage agreement event is not bound to the registered provider or network"
                        .to_string(),
                ));
            }
            validate_storage_provider(
                state,
                &agreement.provider_node_id,
                &agreement.owner_pubkey_hex,
                &agreement.provider_pubkey_hex,
            )?;
            state
                .storage_agreements
                .insert(agreement.agreement_id.clone(), agreement);
        }
        "STORAGE_CHALLENGE_ISSUED" => {
            let challenge: StorageChallenge = serde_json::from_value(
                event.payload.get("challenge").cloned().ok_or_else(|| {
                    EvechainError::Serialization("missing storage challenge event payload".to_string())
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            challenge.validate()?;
            let agreement = state
                .storage_agreements
                .get(&challenge.agreement_id)
                .ok_or_else(|| EvechainError::NotFound("storage agreement missing during replay".to_string()))?;
            if challenge.challenge_id != event.entity_id
                || challenge.signer_epoch != state.signer_epoch
                || challenge.deadline_height >= agreement.expires_height
                || challenge.sample_count as u32 > agreement.commitment.chunk_count
                || challenge.issued_height <= agreement.created_height
                || state.storage_challenges.contains_key(&challenge.challenge_id)
                || state.storage_challenges.values().any(|pending| {
                    pending.agreement_id == challenge.agreement_id
                })
            {
                return Err(EvechainError::Validation(
                    "storage challenge event conflicts with agreement or signer epoch".to_string(),
                ));
            }
            state.storage_challenges.insert(challenge.challenge_id.clone(), challenge);
        }
        "STORAGE_CHALLENGE_EXPIRED" => {
            let challenge: StorageChallenge = serde_json::from_value(
                event.payload.get("challenge").cloned().ok_or_else(|| {
                    EvechainError::Serialization("missing expired storage challenge".to_string())
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let expired_height = event.payload
                .get("expired_height")
                .and_then(|value| value.as_u64())
                .ok_or_else(|| EvechainError::Serialization(
                    "missing storage challenge expired height".to_string()
                ))?;
            if state.storage_challenges.get(&challenge.challenge_id) != Some(&challenge)
                || event.entity_id != challenge.challenge_id
                || expired_height <= challenge.deadline_height
            {
                return Err(EvechainError::Consensus(
                    "storage challenge expiration is not bound to an expired pending challenge"
                        .to_string(),
                ));
            }
            state.storage_challenges.remove(&challenge.challenge_id);
        }
        "STORAGE_CHALLENGE_EXPIRED" => {
            let challenge: StorageChallenge = serde_json::from_value(
                event.payload.get("challenge").cloned().ok_or_else(|| {
                    EvechainError::Serialization("missing expired storage challenge".to_string())
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let expired_height = event.payload
                .get("expired_height")
                .and_then(|value| value.as_u64())
                .ok_or_else(|| EvechainError::Serialization(
                    "missing storage challenge expired height".to_string()
                ))?;
            if state.storage_challenges.get(&challenge.challenge_id) != Some(&challenge)
                || event.entity_id != challenge.challenge_id
                || expired_height <= challenge.deadline_height
            {
                return Err(EvechainError::Consensus(
                    "storage challenge expiration is not bound to an expired pending challenge"
                        .to_string(),
                ));
            }
            state.storage_challenges.remove(&challenge.challenge_id);
        }
        "STORAGE_PROOF_SUBMITTED" => {
            let response: StorageProofResponse = serde_json::from_value(
                event.payload.get("response").cloned().ok_or_else(|| {
                    EvechainError::Serialization("missing storage proof response event payload".to_string())
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let (receipt, _) = verify_storage_response(state, &response, false, false, event.timestamp_ms)?;
            let recorded: StorageProofReceipt = serde_json::from_value(
                event.payload.get("receipt").cloned().ok_or_else(|| {
                    EvechainError::Serialization("missing storage proof receipt".to_string())
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            if receipt != recorded
                || event.entity_id != receipt.proof_id
                || event.actor_pubkey
                    != state
                        .storage_agreements
                        .get(&response.agreement_id)
                        .map(|agreement| agreement.provider_pubkey_hex.as_str())
                        .unwrap_or_default()
                || state.storage_proof_receipts.contains_key(&receipt.proof_id)
            {
                return Err(EvechainError::Validation(
                    "storage proof event does not match its independently verified receipt"
                        .to_string(),
                ));
            }
            state.storage_challenges.remove(&response.challenge_id);
            state
                .storage_proof_receipts
                .insert(receipt.proof_id.clone(), receipt);
        }
        _ => {
            return Err(EvechainError::Validation(
                "unsupported storage event during replay".to_string(),
            ));
        }
    }
    Ok(())
}

pub fn verify_storage_proof_certificate_anchors(state: &NetworkLedgerState) -> EResult<()> {
    for event in state.events.iter().filter(|event| {
        matches!(
            event.operation.as_str(),
            "STORAGE_AGREEMENT_REGISTERED"
                | "STORAGE_CHALLENGE_ISSUED"
                | "STORAGE_PROOF_SUBMITTED"
                | "STORAGE_CHALLENGE_EXPIRED"
        )
    }) {
        let expected_height = match event.operation.as_str() {
            "STORAGE_AGREEMENT_REGISTERED" => {
                let agreement: StorageAgreement = serde_json::from_value(
                    event.payload.get("agreement").cloned().ok_or_else(|| {
                        EvechainError::Serialization(
                            "missing storage agreement in committed event".to_string(),
                        )
                    })?,
                )
                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
                agreement.created_height
            }
            "STORAGE_CHALLENGE_ISSUED" => {
                let challenge: StorageChallenge = serde_json::from_value(
                    event.payload.get("challenge").cloned().ok_or_else(|| {
                        EvechainError::Serialization(
                            "missing storage challenge in committed event".to_string(),
                        )
                    })?,
                )
                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
                challenge.issued_height
            }
            "STORAGE_PROOF_SUBMITTED" => {
                let response: StorageProofResponse = serde_json::from_value(
                    event.payload.get("response").cloned().ok_or_else(|| {
                        EvechainError::Serialization(
                            "missing storage response in committed event".to_string(),
                        )
                    })?,
                )
                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
                let randomness = state
                    .certificates
                    .get(&response.randomness_certificate.certificate_id);
                if randomness != Some(&response.randomness_certificate) {
                    return Err(EvechainError::Consensus(
                        "storage proof randomness certificate is not an exact committed ledger certificate"
                            .to_string(),
                    ));
                }
                response.response_height
            }
            "STORAGE_CHALLENGE_EXPIRED" => event
                .payload
                .get("expired_height")
                .and_then(|value| value.as_u64())
                .ok_or_else(|| EvechainError::Serialization(
                    "missing storage challenge expired height".to_string(),
                ))?,
            _ => unreachable!("storage event filter is exhaustive"),
        };
        let committed = state.certificates.values().any(|certificate| {
            if certificate.height != expected_height
                || certificate.network_id != state.network_id
            {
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
        if !committed {
            return Err(EvechainError::Consensus(format!(
                "storage event {} is not anchored to a quorum certificate at its declared height",
                event.event_id
            )));
        }
    }
    Ok(())
}
