use crate::authorization::{record_nonce_and_request, verify_non_replay};
use crate::events::verify_event_chain;
use crate::governance::verify_and_apply_signer_epoch_transition;
use crate::identity::{verify_participant_join_intent, JoinNetworkRequest};
use crate::loans::{loan_escrow_wallet_id, move_loan_escrow_balance};
use crate::state::{GenesisConfig, NetworkLedgerState};
use crate::storage::{replay_storage_event, verify_storage_proof_certificate_anchors};
use evechain_types::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayVerificationReport {
    pub valid: bool,
    pub events_replayed: usize,
    pub replayed_state_root: String,
    pub live_state_root: String,
    pub replayed_replay_hash: String,
    pub live_replay_hash: String,
}

/// Validate authorization records only at a finalized event-batch boundary.
/// Partial prefixes are allowed during deterministic execution (for example,
/// a program may reconstruct state before its final decision is committed).
pub fn verify_authorization_evidence_completeness(events: &[LedgerEvent]) -> EResult<()> {
    for (intent_operation, decision_operation) in [
        ("SIGNED_OPERATION_INTENT", "AUTHORIZATION_DECISION"),
        (
            "PROGRAM_AUTHORIZATION_INTENT",
            "PROGRAM_AUTHORIZATION_DECISION",
        ),
    ] {
        for intent in events.iter().filter(|event| {
            event.operation == intent_operation
                && (intent_operation != "SIGNED_OPERATION_INTENT"
                    || event.payload.get("authorization_context").is_some())
        }) {
            let context = intent.payload.get("authorization_context").ok_or_else(|| {
                EvechainError::Validation(
                    "versioned authorization intent is missing its context".to_string(),
                )
            })?;
            let expected_nonce = context
                .get("nonce")
                .and_then(|value| value.as_u64())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "authorization intent is missing its actor nonce".to_string(),
                    )
                })?;
            let matching_decisions = events
                .iter()
                .filter(|event| {
                    event.operation == decision_operation
                        && event.entity_id == intent.entity_id
                        && event.actor_pubkey == intent.actor_pubkey
                })
                .count();
            let matching_nonce_commits = events
                .iter()
                .filter(|event| {
                    event.operation == "REQUEST_NONCE_COMMIT"
                        && event.entity_id == intent.entity_id
                        && event.actor_pubkey == intent.actor_pubkey
                        && event
                            .payload
                            .get("request_id")
                            .and_then(|value| value.as_str())
                            == Some(intent.entity_id.as_str())
                        && event.payload.get("nonce").and_then(|value| value.as_u64())
                            == Some(expected_nonce)
                })
                .count();
            if matching_decisions != 1 || matching_nonce_commits != 1 {
                return Err(EvechainError::Validation(format!(
                    "authorization intent '{}' must have exactly one matching decision and nonce commit",
                    intent.entity_id
                )));
            }
        }
    }
    Ok(())
}

pub fn replay_from_events(
    genesis: &GenesisConfig,
    events: &[LedgerEvent],
) -> EResult<NetworkLedgerState> {
    verify_event_chain(events)?;
    let mut state = NetworkLedgerState::try_new(genesis)?;

    for ev in events {
        apply_event_to_state(&mut state, ev)?;
    }

    state.event_history_root = state.compute_event_history_root();

    Ok(state)
}

fn web4_principal_exists(state: &NetworkLedgerState, principal: &PrincipalRef) -> bool {
    match principal.kind {
        PrincipalKind::Person => state.persons.contains_key(&principal.id),
        PrincipalKind::Entity => state.entities.contains_key(&principal.id),
        PrincipalKind::Agent => state.agents.contains_key(&principal.id),
    }
}

pub fn apply_event_to_state(state: &mut NetworkLedgerState, ev: &LedgerEvent) -> EResult<()> {
    // Some domain-specific replayers validate and append their own event
    // atomically. The generic replay epilogue must not append those events again.
    let mut event_appended_by_domain_replayer = false;
    match ev.operation.as_str() {
        "PARTICIPANT_JOIN_INTENT" => {
            if ev.network_id != state.network_id || ev.entity_kind != "request" {
                return Err(EvechainError::ProfileMismatch(
                    "participant join intent belongs to a different network or entity kind"
                        .to_string(),
                ));
            }
            let challenge: ParticipantChallenge =
                serde_json::from_value(ev.payload.get("challenge").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing challenge in PARTICIPANT_JOIN_INTENT".to_string(),
                    )
                })?)
                .map_err(|e| EvechainError::Serialization(e.to_string()))?;
            let request: JoinNetworkRequest =
                serde_json::from_value(ev.payload.get("request").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing request in PARTICIPANT_JOIN_INTENT".to_string(),
                    )
                })?)
                .map_err(|e| EvechainError::Serialization(e.to_string()))?;
            if challenge.challenge_id != ev.entity_id
                || request.participant_pubkey != ev.actor_pubkey
            {
                return Err(EvechainError::Validation(
                    "participant join intent does not match its ledger event envelope".to_string(),
                ));
            }
            verify_participant_join_intent(&challenge, &request, &ev.network_id, ev.timestamp_ms)?;
        }
        "SIGNED_OPERATION_INTENT" => {
            if ev.network_id != state.network_id || ev.entity_kind != "request" {
                return Err(EvechainError::ProfileMismatch(
                    "signed operation intent belongs to a different network or entity kind"
                        .to_string(),
                ));
            }
            let envelope: SignedRequestEnvelope =
                serde_json::from_value(ev.payload.get("envelope").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing envelope in SIGNED_OPERATION_INTENT".to_string(),
                    )
                })?)
                .map_err(|e| EvechainError::Serialization(e.to_string()))?;
            let operation: NetworkOperation =
                serde_json::from_value(ev.payload.get("operation").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing operation in SIGNED_OPERATION_INTENT".to_string(),
                    )
                })?)
                .map_err(|e| EvechainError::Serialization(e.to_string()))?;
            envelope.verify()?;
            let operation_hash = blake3_hex(&canonical_json_bytes(&operation)?);
            if envelope.network_id != ev.network_id
                || envelope.request_id != ev.entity_id
                || envelope.actor_pubkey != ev.actor_pubkey
                || envelope.payload_hash != operation_hash
            {
                return Err(EvechainError::Validation(
                    "signed operation intent does not match its authenticated event envelope"
                        .to_string(),
                ));
            }

            // New intent events explicitly commit the exact post-intent
            // pre-state, protocol context and policy version. Missing context
            // remains readable only for historical event streams.
            if let Some(context) = ev.payload.get("authorization_context") {
                let current_root = state.compute_state_root()?;
                let expected_clock = state.logical_clock.checked_add(1).ok_or_else(|| {
                    EvechainError::Validation(
                        "logical_clock overflow during intent replay".to_string(),
                    )
                })?;
                let mut operation_pre_state = state.clone();
                operation_pre_state.logical_clock = ev.logical_clock;
                let expected_pre_state_root = operation_pre_state.compute_state_root()?;
                let context_policy = context
                    .get("policy_version")
                    .and_then(|value| value.as_u64());
                let context_nonce = context.get("nonce").and_then(|value| value.as_u64());
                if ev.logical_clock != expected_clock
                    || ev.before_hash != current_root
                    || context_policy
                        != Some(crate::authorization::AUTHORIZATION_DECISION_POLICY_VERSION as u64)
                    || context.get("network_id").and_then(|value| value.as_str())
                        != Some(state.network_id.as_str())
                    || context
                        .get("protocol_version")
                        .and_then(|value| value.as_str())
                        != Some(state.protocol_version.as_str())
                    || context.get("actor_pubkey").and_then(|value| value.as_str())
                        != Some(envelope.actor_pubkey.as_str())
                    || context.get("request_id").and_then(|value| value.as_str())
                        != Some(envelope.request_id.as_str())
                    || context_nonce != Some(envelope.nonce)
                    || context
                        .get("operation_hash")
                        .and_then(|value| value.as_str())
                        != Some(operation_hash.as_str())
                    || context
                        .get("pre_state_root")
                        .and_then(|value| value.as_str())
                        != Some(expected_pre_state_root.as_str())
                    || ev.after_hash != blake3_hex(&canonical_json_bytes(&ev.payload)?)
                {
                    return Err(EvechainError::Validation(
                        "signed operation authorization context does not match the deterministic pre-state"
                            .to_string(),
                    ));
                }
            }
        }
        "AUTHORIZATION_DECISION" => {
            if ev.network_id != state.network_id
                || ev.entity_kind != "request"
                || ev.entity_id.trim().is_empty()
                || ev.actor_pubkey.trim().is_empty()
            {
                return Err(EvechainError::ProfileMismatch(
                    "authorization decision belongs to a different network or invalid request envelope"
                        .to_string(),
                ));
            }
            let request_id = ev
                .payload
                .get("request_id")
                .and_then(|value| value.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "authorization decision is missing request_id".to_string(),
                    )
                })?;
            let intent_index = state
                .events
                .iter()
                .rposition(|event| {
                    event.operation == "SIGNED_OPERATION_INTENT"
                        && event.entity_id == request_id
                        && event.actor_pubkey == ev.actor_pubkey
                })
                .ok_or_else(|| {
                    EvechainError::Validation(
                        "authorization decision has no preceding signed intent".to_string(),
                    )
                })?;
            let intent = &state.events[intent_index];
            let envelope: SignedRequestEnvelope = serde_json::from_value(
                intent.payload.get("envelope").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "signed intent is missing envelope for authorization decision".to_string(),
                    )
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let operation: NetworkOperation = serde_json::from_value(
                intent.payload.get("operation").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "signed intent is missing operation for authorization decision".to_string(),
                    )
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let operation_hash = blake3_hex(&canonical_json_bytes(&operation)?);
            let context = intent.payload.get("authorization_context").ok_or_else(|| {
                EvechainError::Validation(
                    "authorization decision cannot rely on a legacy intent without context"
                        .to_string(),
                )
            })?;
            let pre_state_root = context
                .get("pre_state_root")
                .and_then(|value| value.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "signed intent authorization context is missing pre_state_root".to_string(),
                    )
                })?;
            let action_event_ids: Vec<String> = serde_json::from_value(
                ev.payload.get("action_event_ids").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "authorization decision is missing action_event_ids".to_string(),
                    )
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let persisted_action_ids: Vec<String> = state.events[intent_index + 1..]
                .iter()
                .map(|event| event.event_id.clone())
                .collect();
            let post_state_root = state.compute_state_root()?;
            let expected_clock = state.logical_clock.checked_add(1).ok_or_else(|| {
                EvechainError::Validation(
                    "logical_clock overflow during authorization replay".to_string(),
                )
            })?;
            if request_id != ev.entity_id
                || ev.actor_pubkey != envelope.actor_pubkey
                || action_event_ids.is_empty()
                || action_event_ids != persisted_action_ids
                || action_event_ids.iter().any(|id| id.trim().is_empty())
                || ev.logical_clock != expected_clock
                || ev.before_hash != post_state_root
                || ev.payload.get("decision").and_then(|value| value.as_str()) != Some("ALLOW")
                || ev
                    .payload
                    .get("policy_version")
                    .and_then(|value| value.as_u64())
                    != Some(crate::authorization::AUTHORIZATION_DECISION_POLICY_VERSION as u64)
                || ev
                    .payload
                    .get("network_id")
                    .and_then(|value| value.as_str())
                    != Some(state.network_id.as_str())
                || ev
                    .payload
                    .get("protocol_version")
                    .and_then(|value| value.as_str())
                    != Some(state.protocol_version.as_str())
                || ev
                    .payload
                    .get("actor_pubkey")
                    .and_then(|value| value.as_str())
                    != Some(envelope.actor_pubkey.as_str())
                || ev
                    .payload
                    .get("request_id")
                    .and_then(|value| value.as_str())
                    != Some(envelope.request_id.as_str())
                || ev.payload.get("nonce").and_then(|value| value.as_u64()) != Some(envelope.nonce)
                || ev
                    .payload
                    .get("operation_hash")
                    .and_then(|value| value.as_str())
                    != Some(operation_hash.as_str())
                || ev
                    .payload
                    .get("pre_state_root")
                    .and_then(|value| value.as_str())
                    != Some(pre_state_root)
                || ev
                    .payload
                    .get("post_state_root")
                    .and_then(|value| value.as_str())
                    != Some(post_state_root.as_str())
                || ev.after_hash != blake3_hex(&canonical_json_bytes(&ev.payload)?)
            {
                return Err(EvechainError::Validation(
                    "authorization decision does not match its signed intent, action events or replay state"
                        .to_string(),
                ));
            }
        }
        "PROGRAM_AUTHORIZATION_INTENT" => {
            if ev.network_id != state.network_id
                || ev.entity_kind != "request"
                || ev.entity_id.trim().is_empty()
                || ev.actor_pubkey.trim().is_empty()
            {
                return Err(EvechainError::ProfileMismatch(
                    "program authorization intent belongs to another network or invalid request"
                        .to_string(),
                ));
            }
            let context = ev.payload.get("authorization_context").ok_or_else(|| {
                EvechainError::Serialization(
                    "program authorization intent is missing its context".to_string(),
                )
            })?;
            let current_root = state.compute_state_root()?;
            let expected_clock = state.logical_clock.checked_add(1).ok_or_else(|| {
                EvechainError::Validation(
                    "logical_clock overflow during program authorization intent replay".to_string(),
                )
            })?;
            let mut after_intent_state = state.clone();
            after_intent_state.logical_clock = ev.logical_clock;
            let expected_pre_state_root = after_intent_state.compute_state_root()?;
            let actor = context.get("actor_pubkey").and_then(|value| value.as_str());
            let request_id = context.get("request_id").and_then(|value| value.as_str());
            let nonce = context.get("nonce").and_then(|value| value.as_u64());
            let compiled_program_hash = context
                .get("compiled_program_hash")
                .and_then(|value| value.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "program authorization context is missing compiled_program_hash"
                            .to_string(),
                    )
                })?;
            let language_version = context
                .get("language_version")
                .and_then(|value| value.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "program authorization context is missing language_version".to_string(),
                    )
                })?;
            let compiler_version = context
                .get("compiler_version")
                .and_then(|value| value.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "program authorization context is missing compiler_version".to_string(),
                    )
                })?;
            let expected_operation_hash = blake3_hex(&canonical_json_bytes(&serde_json::json!({
                "compiled_program_hash": compiled_program_hash,
                "compiler_version": compiler_version,
                "language_version": language_version,
            }))?);
            let mut mismatches = Vec::new();
            if ev.logical_clock != expected_clock {
                mismatches.push("logical_clock");
            }
            if ev.before_hash != current_root {
                mismatches.push("before_state_root");
            }
            if actor != Some(ev.actor_pubkey.as_str()) {
                mismatches.push("actor_pubkey");
            }
            if request_id != Some(ev.entity_id.as_str()) {
                mismatches.push("request_id");
            }
            if nonce.is_none_or(|value| value == 0) {
                mismatches.push("nonce");
            }
            if context.get("network_id").and_then(|value| value.as_str())
                != Some(state.network_id.as_str())
            {
                mismatches.push("network_id");
            }
            if context
                .get("protocol_version")
                .and_then(|value| value.as_str())
                != Some(state.protocol_version.as_str())
            {
                mismatches.push("protocol_version");
            }
            if context
                .get("policy_version")
                .and_then(|value| value.as_u64())
                != Some(crate::authorization::AUTHORIZATION_DECISION_POLICY_VERSION as u64)
            {
                mismatches.push("policy_version");
            }
            if context
                .get("operation_hash")
                .and_then(|value| value.as_str())
                != Some(expected_operation_hash.as_str())
            {
                mismatches.push("operation_hash");
            }
            if context
                .get("pre_state_root")
                .and_then(|value| value.as_str())
                != Some(expected_pre_state_root.as_str())
            {
                mismatches.push("pre_state_root");
            }
            if ev.after_hash != blake3_hex(&canonical_json_bytes(&ev.payload)?) {
                mismatches.push("payload_hash");
            }
            if !mismatches.is_empty() {
                return Err(EvechainError::Validation(format!(
                    "program authorization intent mismatch: {}",
                    mismatches.join(", ")
                )));
            }
        }
        "PROGRAM_AUTHORIZATION_DECISION" => {
            if ev.network_id != state.network_id
                || ev.entity_kind != "request"
                || ev.entity_id.trim().is_empty()
                || ev.actor_pubkey.trim().is_empty()
            {
                return Err(EvechainError::ProfileMismatch(
                    "program authorization decision belongs to another network or invalid request"
                        .to_string(),
                ));
            }
            let intent_index = state
                .events
                .iter()
                .rposition(|event| {
                    event.operation == "PROGRAM_AUTHORIZATION_INTENT"
                        && event.entity_id == ev.entity_id
                        && event.actor_pubkey == ev.actor_pubkey
                })
                .ok_or_else(|| {
                    EvechainError::Validation(
                        "program authorization decision has no preceding intent".to_string(),
                    )
                })?;
            let context = state.events[intent_index]
                .payload
                .get("authorization_context")
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "program authorization intent is missing its context".to_string(),
                    )
                })?;
            let action_event_ids: Vec<String> = serde_json::from_value(
                ev.payload.get("action_event_ids").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "program authorization decision is missing action event ids".to_string(),
                    )
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let persisted_action_ids: Vec<String> = state.events[intent_index + 1..]
                .iter()
                .map(|event| event.event_id.clone())
                .collect();
            let post_state_root = state.compute_state_root()?;
            let expected_clock = state.logical_clock.checked_add(1).ok_or_else(|| {
                EvechainError::Validation(
                    "logical_clock overflow during program authorization decision replay"
                        .to_string(),
                )
            })?;
            if action_event_ids != persisted_action_ids
                || ev.logical_clock != expected_clock
                || ev.before_hash != post_state_root
                || ev.payload.get("decision").and_then(|value| value.as_str()) != Some("ALLOW")
                || ev
                    .payload
                    .get("actor_pubkey")
                    .and_then(|value| value.as_str())
                    != Some(ev.actor_pubkey.as_str())
                || ev
                    .payload
                    .get("request_id")
                    .and_then(|value| value.as_str())
                    != Some(ev.entity_id.as_str())
                || ev
                    .payload
                    .get("policy_version")
                    .and_then(|value| value.as_u64())
                    != Some(crate::authorization::AUTHORIZATION_DECISION_POLICY_VERSION as u64)
                || ev
                    .payload
                    .get("network_id")
                    .and_then(|value| value.as_str())
                    != Some(state.network_id.as_str())
                || ev
                    .payload
                    .get("protocol_version")
                    .and_then(|value| value.as_str())
                    != Some(state.protocol_version.as_str())
                || ev.payload.get("nonce").and_then(|value| value.as_u64())
                    != context.get("nonce").and_then(|value| value.as_u64())
                || ev
                    .payload
                    .get("compiled_program_hash")
                    .and_then(|value| value.as_str())
                    != context
                        .get("compiled_program_hash")
                        .and_then(|value| value.as_str())
                || ev
                    .payload
                    .get("operation_hash")
                    .and_then(|value| value.as_str())
                    != context
                        .get("operation_hash")
                        .and_then(|value| value.as_str())
                || ev
                    .payload
                    .get("pre_state_root")
                    .and_then(|value| value.as_str())
                    != context
                        .get("pre_state_root")
                        .and_then(|value| value.as_str())
                || ev
                    .payload
                    .get("post_state_root")
                    .and_then(|value| value.as_str())
                    != Some(post_state_root.as_str())
                || ev.after_hash != blake3_hex(&canonical_json_bytes(&ev.payload)?)
            {
                return Err(EvechainError::Validation(
                    "program authorization decision does not match its intent, action events or replay state"
                        .to_string(),
                ));
            }
        }
        "REQUEST_NONCE_COMMIT" => {
            if ev.network_id != state.network_id || ev.entity_kind != "request" {
                return Err(EvechainError::ProfileMismatch(
                    "request nonce event belongs to a different network or entity kind".to_string(),
                ));
            }
            let actor_pubkey = ev
                .payload
                .get("actor_pubkey")
                .and_then(|value| value.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing actor_pubkey in REQUEST_NONCE_COMMIT".to_string(),
                    )
                })?;
            let request_id = ev
                .payload
                .get("request_id")
                .and_then(|value| value.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing request_id in REQUEST_NONCE_COMMIT".to_string(),
                    )
                })?;
            let nonce = ev
                .payload
                .get("nonce")
                .and_then(|value| value.as_u64())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing or invalid nonce in REQUEST_NONCE_COMMIT".to_string(),
                    )
                })?;
            if actor_pubkey != ev.actor_pubkey
                || request_id != ev.entity_id
                || request_id.trim().is_empty()
            {
                return Err(EvechainError::Validation(
                    "request nonce event payload does not match its event envelope".to_string(),
                ));
            }
            verify_non_replay(state, request_id, actor_pubkey, nonce, &ev.network_id)?;
            record_nonce_and_request(state, request_id, actor_pubkey, nonce);
        }
        "WEB4_ENTITY_CREATE"
        | "WEB4_ENTITY_METADATA_UPDATE"
        | "WEB4_ENTITY_OWNERSHIP_TRANSFER"
        | "WEB4_ENTITY_ACTION_EXECUTE" => {
            if !state.web4_enabled {
                return Err(EvechainError::ProfileMismatch(
                    "Web4 entity event is not valid on a network with Web4 disabled".to_string(),
                ));
            }
            let entity: EntityRecord =
                serde_json::from_value(ev.payload.get("entity").cloned().ok_or_else(|| {
                    EvechainError::Serialization("missing entity in Web4 entity event".to_string())
                })?)
                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            entity.validate()?;
            if entity.entity_id != ev.entity_id {
                return Err(EvechainError::Validation(
                    "Web4 entity event id does not match its payload".to_string(),
                ));
            }
            if ev.operation == "WEB4_ENTITY_CREATE" {
                if state.entities.contains_key(&entity.entity_id) || entity.version != 1 {
                    return Err(EvechainError::Validation(
                        "duplicate or invalid Web4 entity creation during replay".to_string(),
                    ));
                }
                let creator_exists = match entity.creator.kind {
                    PrincipalKind::Person => state.persons.contains_key(&entity.creator.id),
                    PrincipalKind::Entity => state.entities.contains_key(&entity.creator.id),
                    PrincipalKind::Agent => state.agents.contains_key(&entity.creator.id),
                };
                let owner_exists = match entity.owner.kind {
                    PrincipalKind::Person => state.persons.contains_key(&entity.owner.id),
                    PrincipalKind::Entity => state.entities.contains_key(&entity.owner.id),
                    PrincipalKind::Agent => false,
                };
                if !creator_exists
                    || !owner_exists
                    || !web4_principal_exists(state, &entity.controller)
                    || entity.controller.kind == PrincipalKind::Agent
                {
                    return Err(EvechainError::Validation(
                        "Web4 entity creation references an invalid creator, owner or controller"
                            .to_string(),
                    ));
                }
                if let Some(parent_id) = &entity.parent_entity_id {
                    if !state.entities.contains_key(parent_id) {
                        return Err(EvechainError::NotFound(
                            "Web4 entity parent is missing during replay".to_string(),
                        ));
                    }
                }
            } else {
                let previous = state
                    .entities
                    .get(&entity.entity_id)
                    .cloned()
                    .ok_or_else(|| {
                        EvechainError::NotFound(
                            "Web4 entity update references an unknown entity".to_string(),
                        )
                    })?;
                if entity.version
                    != previous.version.checked_add(1).ok_or_else(|| {
                        EvechainError::Validation(
                            "Web4 entity version overflow during replay".to_string(),
                        )
                    })?
                    || entity.created_at_ms != previous.created_at_ms
                    || entity.updated_at_ms != ev.timestamp_ms
                    || entity.entity_type != previous.entity_type
                    || entity.name != previous.name
                    || entity.creator != previous.creator
                    || entity.parent_entity_id != previous.parent_entity_id
                    || entity.status != previous.status
                {
                    return Err(EvechainError::Validation(
                        "Web4 entity update changed immutable fields or has an invalid version"
                            .to_string(),
                    ));
                }
                match ev.operation.as_str() {
                    "WEB4_ENTITY_METADATA_UPDATE" => {
                        if entity.owner != previous.owner
                            || entity.controller != previous.controller
                        {
                            return Err(EvechainError::Validation(
                                "metadata update cannot change entity ownership or controller"
                                    .to_string(),
                            ));
                        }
                    }
                    "WEB4_ENTITY_OWNERSHIP_TRANSFER" => {
                        if entity.metadata != previous.metadata
                            || entity.owner.kind == PrincipalKind::Agent
                            || !web4_principal_exists(state, &entity.owner)
                            || !web4_principal_exists(state, &entity.controller)
                            || (entity.controller.kind == PrincipalKind::Agent
                                && !state
                                    .agents
                                    .get(&entity.controller.id)
                                    .is_some_and(|agent| agent.is_active_at(ev.timestamp_ms)))
                        {
                            return Err(EvechainError::Validation(
                                "invalid Web4 entity ownership transfer during replay".to_string(),
                            ));
                        }
                    }
                    "WEB4_ENTITY_ACTION_EXECUTE" => {
                        if entity.owner != previous.owner
                            || entity.controller != previous.controller
                        {
                            return Err(EvechainError::Validation(
                                "entity action cannot change entity ownership or controller"
                                    .to_string(),
                            ));
                        }
                        let action = ev
                            .payload
                            .get("action")
                            .and_then(|value| value.as_str())
                            .ok_or_else(|| {
                                EvechainError::Serialization(
                                    "missing action in Web4 entity action event".to_string(),
                                )
                            })?;
                        let args: std::collections::BTreeMap<String, String> =
                            serde_json::from_value(ev.payload.get("args").cloned().ok_or_else(
                                || {
                                    EvechainError::Serialization(
                                        "missing args in Web4 entity action event".to_string(),
                                    )
                                },
                            )?)
                            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
                        let actor = crate::web4::resolve_actor(state, &ev.actor_pubkey)?;
                        let mut action_args = args.clone();
                        let requested_compute_payer = action_args.remove("compute_payer_wallet_id");
                        let amount = if action == "increment_counter" {
                            Some(
                                action_args
                                    .get("delta")
                                    .ok_or_else(|| {
                                        EvechainError::Serialization(
                                            "increment_counter event is missing delta".to_string(),
                                        )
                                    })?
                                    .parse::<u128>()
                                    .map_err(|_| {
                                        EvechainError::Serialization(
                                            "increment_counter delta is invalid".to_string(),
                                        )
                                    })?,
                            )
                        } else {
                            None
                        };
                        let permitted = crate::web4::authorize_actor(
                            state,
                            crate::web4::AuthorizationRequest {
                                actor: &actor,
                                actor_pubkey: &ev.actor_pubkey,
                                scope: &ResourceScope::exact("ENTITY", &entity.entity_id),
                                right: Web4Right::Act,
                                operation: action,
                                amount,
                                now_ms: ev.timestamp_ms,
                            },
                        )?;
                        if !permitted {
                            return Err(EvechainError::Authorization(
                                "Web4 action event is not authorized by the replay state"
                                    .to_string(),
                            ));
                        }
                        let expected = crate::web4::apply_entity_action_to_record(
                            previous,
                            action,
                            &action_args,
                            ev.timestamp_ms,
                        )?;
                        if expected != entity {
                            return Err(EvechainError::Validation("Web4 action event result does not match deterministic replay execution".to_string()));
                        }
                        let input_bytes = canonical_json_bytes(&args)?.len() as u128;
                        let compute_base = if action == "increment_counter" {
                            2u128
                        } else {
                            1u128
                        };
                        let expected_compute = compute_base
                            .checked_add(input_bytes.div_ceil(64))
                            .ok_or_else(|| {
                            EvechainError::Validation(
                                "entity replay Compute cost overflow".to_string(),
                            )
                        })?;
                        let recorded_compute = ev
                            .payload
                            .get("compute_consumed")
                            .and_then(|value| value.as_str())
                            .and_then(|value| value.parse::<u128>().ok())
                            .ok_or_else(|| {
                                EvechainError::Serialization(
                                    "missing or invalid entity compute_consumed field".to_string(),
                                )
                            })?;
                        let compute_registered = state.resource_dimensions.contains_key("compute");
                        if compute_registered {
                            if recorded_compute != expected_compute {
                                return Err(EvechainError::Validation(
                                    "entity Compute charge differs from deterministic action cost"
                                        .to_string(),
                                ));
                            }
                            let recorded_payer = ev
                                .payload
                                .get("compute_payer_wallet")
                                .and_then(|value| value.as_str())
                                .ok_or_else(|| {
                                    EvechainError::Serialization(
                                        "entity action is missing Compute payer".to_string(),
                                    )
                                })?;
                            let replay_payer =
                                crate::economy::consume_resource_from_explicit_wallet(
                                    state,
                                    "compute",
                                    requested_compute_payer.as_deref(),
                                    expected_compute,
                                    &ev.actor_pubkey,
                                    "entity_action_execution",
                                    ev.timestamp_ms,
                                )?;
                            if replay_payer.as_deref() != Some(recorded_payer) {
                                return Err(EvechainError::Validation(
                                    "entity Compute payer differs from deterministic wallet selection".to_string()
                                ));
                            }
                        } else if recorded_compute != 0 {
                            return Err(EvechainError::Validation(
                                "entity action records Compute use without a registered Compute dimension".to_string()
                            ));
                        }
                    }
                    _ => {}
                }
            }
            state.entities.insert(entity.entity_id.clone(), entity);
        }
        "WEB4_AGENT_REGISTER"
        | "WEB4_AGENT_KEY_ENROLL"
        | "WEB4_AGENT_KEY_ROTATE"
        | "WEB4_AGENT_REVOKE" => {
            if !state.web4_enabled {
                return Err(EvechainError::ProfileMismatch(
                    "Web4 agent event is not valid on a network with Web4 disabled".to_string(),
                ));
            }
            let agent: AgentIdentity =
                serde_json::from_value(ev.payload.get("agent").cloned().ok_or_else(|| {
                    EvechainError::Serialization("missing agent in Web4 agent event".to_string())
                })?)
                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            agent.validate()?;
            if agent.agent_id != ev.entity_id {
                return Err(EvechainError::Validation(
                    "Web4 agent event id does not match its payload".to_string(),
                ));
            }
            match ev.operation.as_str() {
                "WEB4_AGENT_REGISTER" => {
                    if state.agents.contains_key(&agent.agent_id)
                        || agent.status != AgentStatus::PendingKey
                        || agent.key_version != 1
                        || agent.public_key_hex.is_some()
                        || !web4_principal_exists(state, &agent.controller)
                    {
                        return Err(EvechainError::Validation(
                            "duplicate or invalid Web4 agent registration".to_string(),
                        ));
                    }
                }
                "WEB4_AGENT_KEY_ENROLL" => {
                    let previous = state.agents.get(&agent.agent_id).ok_or_else(|| {
                        EvechainError::NotFound(
                            "agent key enrollment references an unknown agent".to_string(),
                        )
                    })?;
                    if previous.status != AgentStatus::PendingKey
                        || agent.status != AgentStatus::Active
                        || state.persons.values().any(|person| {
                            person.public_key_hex
                                == agent.public_key_hex.as_deref().unwrap_or_default()
                        })
                        || state.agents.values().any(|existing| {
                            existing.agent_id != agent.agent_id
                                && existing.public_key_hex == agent.public_key_hex
                        })
                    {
                        return Err(EvechainError::Validation(
                            "invalid or duplicate Web4 agent key enrollment transition".to_string(),
                        ));
                    }
                    let proof = ev.payload.get("proof_of_possession").ok_or_else(|| {
                        EvechainError::Serialization(
                            "missing proof_of_possession in agent key enrollment event".to_string(),
                        )
                    })?;
                    let public_key = proof
                        .get("public_key_hex")
                        .and_then(|value| value.as_str())
                        .ok_or_else(|| {
                            EvechainError::Serialization(
                                "missing agent enrollment public key".to_string(),
                            )
                        })?;
                    let nonce = proof
                        .get("pop_nonce")
                        .and_then(|value| value.as_str())
                        .ok_or_else(|| {
                            EvechainError::Serialization("missing agent proof nonce".to_string())
                        })?;
                    let signature = proof
                        .get("pop_signature")
                        .and_then(|value| value.as_str())
                        .ok_or_else(|| {
                            EvechainError::Serialization(
                                "missing agent proof signature".to_string(),
                            )
                        })?;
                    let key_version = proof
                        .get("key_version")
                        .and_then(|value| value.as_u64())
                        .and_then(|value| u32::try_from(value).ok())
                        .ok_or_else(|| {
                            EvechainError::Serialization(
                                "invalid agent proof key version".to_string(),
                            )
                        })?;
                    if agent.public_key_hex.as_deref() != Some(public_key)
                        || key_version != agent.key_version
                    {
                        return Err(EvechainError::Validation(
                            "agent key enrollment proof does not match committed agent record"
                                .to_string(),
                        ));
                    }
                    let message = crate::web4::agent_key_enrollment_signing_bytes(
                        &state.network_id,
                        &agent.agent_id,
                        public_key,
                        key_version,
                        nonce,
                    )?;
                    verify_ed25519(public_key, &message, signature)?;
                }
                "WEB4_AGENT_KEY_ROTATE" => {
                    let previous = state.agents.get(&agent.agent_id).ok_or_else(|| {
                        EvechainError::NotFound(
                            "agent key rotation references an unknown agent".to_string(),
                        )
                    })?;
                    if previous.status != AgentStatus::Active
                        || agent.status != AgentStatus::Active
                        || agent.key_version
                            != previous.key_version.checked_add(1).ok_or_else(|| {
                                EvechainError::Validation(
                                    "agent key version overflow during replay".to_string(),
                                )
                            })?
                        || agent.key_rotation_history.len()
                            != previous.key_rotation_history.len() + 1
                        || agent.key_rotation_history[..previous.key_rotation_history.len()]
                            != previous.key_rotation_history
                    {
                        return Err(EvechainError::Validation(
                            "invalid Web4 agent key rotation transition".to_string(),
                        ));
                    }
                    let old_key = previous.public_key_hex.as_deref().ok_or_else(|| {
                        EvechainError::Validation(
                            "previous active agent has no public key".to_string(),
                        )
                    })?;
                    let next_public_key = agent.public_key_hex.as_deref().ok_or_else(|| {
                        EvechainError::Validation(
                            "rotated active agent has no public key".to_string(),
                        )
                    })?;
                    if state
                        .persons
                        .values()
                        .any(|person| person.public_key_hex == next_public_key)
                        || state.agents.values().any(|existing| {
                            existing.agent_id != agent.agent_id
                                && (existing.public_key_hex.as_deref() == Some(next_public_key)
                                    || existing.key_rotation_history.iter().any(|record| {
                                        record.previous_public_key_hex == next_public_key
                                            || record.new_public_key_hex == next_public_key
                                    }))
                        })
                    {
                        return Err(EvechainError::Validation(
                            "agent key rotation reuses a key owned by another principal"
                                .to_string(),
                        ));
                    }
                    let latest = agent.key_rotation_history.last().ok_or_else(|| {
                        EvechainError::Validation(
                            "agent key rotation history is missing the new record".to_string(),
                        )
                    })?;
                    let proof = ev.payload.get("proof_of_possession").ok_or_else(|| {
                        EvechainError::Serialization(
                            "missing proof_of_possession in agent key rotation event".to_string(),
                        )
                    })?;
                    let public_key = proof
                        .get("public_key_hex")
                        .and_then(|value| value.as_str())
                        .ok_or_else(|| {
                            EvechainError::Serialization(
                                "missing rotated agent public key".to_string(),
                            )
                        })?;
                    let nonce = proof
                        .get("pop_nonce")
                        .and_then(|value| value.as_str())
                        .ok_or_else(|| {
                            EvechainError::Serialization(
                                "missing agent rotation proof nonce".to_string(),
                            )
                        })?;
                    let signature = proof
                        .get("pop_signature")
                        .and_then(|value| value.as_str())
                        .ok_or_else(|| {
                            EvechainError::Serialization(
                                "missing agent rotation proof signature".to_string(),
                            )
                        })?;
                    let key_version = proof
                        .get("key_version")
                        .and_then(|value| value.as_u64())
                        .and_then(|value| u32::try_from(value).ok())
                        .ok_or_else(|| {
                            EvechainError::Serialization(
                                "invalid rotated agent proof key version".to_string(),
                            )
                        })?;
                    if latest.key_version != agent.key_version
                        || latest.previous_public_key_hex != old_key
                        || latest.new_public_key_hex != public_key
                        || agent.public_key_hex.as_deref() != Some(public_key)
                        || key_version != agent.key_version
                        || latest.rotated_at_ms != ev.timestamp_ms
                    {
                        return Err(EvechainError::Validation(
                            "agent key rotation proof does not match committed key history"
                                .to_string(),
                        ));
                    }
                    let message = crate::web4::agent_key_enrollment_signing_bytes(
                        &state.network_id,
                        &agent.agent_id,
                        public_key,
                        key_version,
                        nonce,
                    )?;
                    verify_ed25519(public_key, &message, signature)?;
                }
                "WEB4_AGENT_REVOKE" => {
                    let previous = state.agents.get(&agent.agent_id).ok_or_else(|| {
                        EvechainError::NotFound(
                            "agent revocation references an unknown agent".to_string(),
                        )
                    })?;
                    if previous.status == AgentStatus::Revoked
                        || agent.status != AgentStatus::Revoked
                    {
                        return Err(EvechainError::Validation(
                            "invalid Web4 agent revocation transition".to_string(),
                        ));
                    }
                }
                _ => {}
            }
            state.agents.insert(agent.agent_id.clone(), agent);
            if ev.operation == "WEB4_AGENT_REVOKE" {
                if let Some(assignments) = ev
                    .payload
                    .get("assignments")
                    .and_then(|value| value.as_array())
                {
                    for assignment_value in assignments {
                        let assignment: AgentAssignment =
                            serde_json::from_value(assignment_value.clone())
                                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
                        assignment.validate()?;
                        if assignment.agent_id != ev.entity_id
                            || assignment.status != AssignmentStatus::Revoked
                        {
                            return Err(EvechainError::Validation(
                                "agent revocation event contains an unrelated or active assignment"
                                    .to_string(),
                            ));
                        }
                        state
                            .agent_assignments
                            .insert(assignment.assignment_id.clone(), assignment);
                    }
                }
            }
        }
        "WEB4_AGENT_ASSIGN" | "WEB4_AGENT_ASSIGNMENT_UPDATE" | "WEB4_AGENT_ASSIGNMENT_REVOKE" => {
            if !state.web4_enabled {
                return Err(EvechainError::ProfileMismatch(
                    "Web4 assignment event is not valid on a network with Web4 disabled"
                        .to_string(),
                ));
            }
            let assignment: AgentAssignment =
                serde_json::from_value(ev.payload.get("assignment").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing assignment in Web4 assignment event".to_string(),
                    )
                })?)
                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            assignment.validate()?;
            if assignment.assignment_id != ev.entity_id {
                return Err(EvechainError::Validation(
                    "Web4 assignment event id does not match its payload".to_string(),
                ));
            }
            match ev.operation.as_str() {
                "WEB4_AGENT_ASSIGN" => {
                    if state
                        .agent_assignments
                        .contains_key(&assignment.assignment_id)
                    {
                        return Err(EvechainError::Validation(
                            "duplicate Web4 agent assignment during replay".to_string(),
                        ));
                    }
                    let agent = state.agents.get(&assignment.agent_id).ok_or_else(|| {
                        EvechainError::NotFound(
                            "Web4 assignment references an unknown agent".to_string(),
                        )
                    })?;
                    if !state.entities.contains_key(&assignment.entity_id)
                        || matches!(agent.status, AgentStatus::Revoked | AgentStatus::Suspended)
                    {
                        return Err(EvechainError::Validation(
                            "Web4 assignment references an inactive entity or agent".to_string(),
                        ));
                    }
                    for grant_id in &assignment.capability_grant_ids {
                        let grant = state.capability_grants.get(grant_id).ok_or_else(|| {
                            EvechainError::NotFound(
                                "Web4 assignment references an unknown capability".to_string(),
                            )
                        })?;
                        if grant.subject
                            != PrincipalRef::new(PrincipalKind::Agent, &assignment.agent_id)
                            || grant.scope != ResourceScope::exact("ENTITY", &assignment.entity_id)
                            || !crate::web4::capability_chain_is_active_for_replay(
                                state,
                                grant,
                                ev.timestamp_ms,
                            )
                        {
                            return Err(EvechainError::Validation(
                                "Web4 assignment references a capability for another agent or entity".to_string(),
                            ));
                        }
                    }
                }
                "WEB4_AGENT_ASSIGNMENT_UPDATE" => {
                    let previous = state
                        .agent_assignments
                        .get(&assignment.assignment_id)
                        .ok_or_else(|| {
                            EvechainError::NotFound(
                                "Web4 assignment update references an unknown assignment"
                                    .to_string(),
                            )
                        })?;
                    if previous.status != AssignmentStatus::Active
                        || assignment.status != AssignmentStatus::Active
                        || previous.entity_id != assignment.entity_id
                        || previous.agent_id != assignment.agent_id
                        || assignment.version != previous.version.saturating_add(1)
                    {
                        return Err(EvechainError::Validation(
                            "invalid Web4 assignment update transition".to_string(),
                        ));
                    }
                    for grant_id in &assignment.capability_grant_ids {
                        let grant = state.capability_grants.get(grant_id).ok_or_else(|| {
                            EvechainError::NotFound(
                                "updated assignment references an unknown capability".to_string(),
                            )
                        })?;
                        if grant.subject
                            != PrincipalRef::new(PrincipalKind::Agent, &assignment.agent_id)
                            || grant.scope != ResourceScope::exact("ENTITY", &assignment.entity_id)
                            || !crate::web4::capability_chain_is_active_for_replay(
                                state,
                                grant,
                                ev.timestamp_ms,
                            )
                        {
                            return Err(EvechainError::Validation(
                                "updated assignment references an invalid capability".to_string(),
                            ));
                        }
                    }
                }
                "WEB4_AGENT_ASSIGNMENT_REVOKE" => {
                    let previous = state
                        .agent_assignments
                        .get(&assignment.assignment_id)
                        .ok_or_else(|| {
                            EvechainError::NotFound(
                                "Web4 assignment revocation references an unknown assignment"
                                    .to_string(),
                            )
                        })?;
                    if previous.status != AssignmentStatus::Active
                        || assignment.status != AssignmentStatus::Revoked
                        || assignment.revoked_at_ms != Some(ev.timestamp_ms)
                        || assignment.version
                            != previous.version.checked_add(1).ok_or_else(|| {
                                EvechainError::Validation(
                                    "Web4 assignment version overflow during replay".to_string(),
                                )
                            })?
                        || assignment.entity_id != previous.entity_id
                        || assignment.agent_id != previous.agent_id
                        || assignment.capability_grant_ids != previous.capability_grant_ids
                    {
                        return Err(EvechainError::Validation(
                            "invalid Web4 agent assignment revocation during replay".to_string(),
                        ));
                    }
                }
                _ => {}
            }
            state
                .agent_assignments
                .insert(assignment.assignment_id.clone(), assignment);
        }
        "WEB4_PARTICIPANT_MIGRATE" => {
            if !state.web4_enabled {
                return Err(EvechainError::ProfileMismatch(
                    "Web4 migration event is not valid on a network with Web4 disabled".to_string(),
                ));
            }
            let participant_id = ev
                .payload
                .get("participant_id")
                .and_then(|value| value.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing participant_id in Web4 migration event".to_string(),
                    )
                })?;
            let signer_authorized = state.signers.iter().any(|signer| {
                signer.active
                    && signer.joined_epoch <= state.signer_epoch
                    && signer.signer_pubkey_hex == ev.actor_pubkey
            });
            if !signer_authorized || participant_id != ev.entity_id {
                return Err(EvechainError::Authorization(
                    "Web4 migration event is not authorized by an active signer".to_string(),
                ));
            }
            let participant = state.participants.get(participant_id).ok_or_else(|| {
                EvechainError::NotFound("Web4 migration participant does not exist".to_string())
            })?;
            if participant.status != ParticipationStatus::Active {
                return Err(EvechainError::Authorization(
                    "Web4 migration participant is not active".to_string(),
                ));
            }
            let bootstrap: PersonalWeb4Bootstrap = serde_json::from_value(
                ev.payload.get("web4_bootstrap").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing personal bootstrap in Web4 migration event".to_string(),
                    )
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            bootstrap.validate()?;
            if bootstrap.person.participant_id != participant_id
                || bootstrap.person.public_key_hex != participant.public_key_hex
                || state.persons.contains_key(&bootstrap.person.person_id)
                || state.entities.contains_key(&bootstrap.entity.entity_id)
                || state.agents.contains_key(&bootstrap.agent.agent_id)
                || state
                    .agent_assignments
                    .contains_key(&bootstrap.assignment.assignment_id)
            {
                return Err(EvechainError::Validation(
                    "invalid or duplicate Web4 participant migration records".to_string(),
                ));
            }
            state
                .persons
                .insert(bootstrap.person.person_id.clone(), bootstrap.person);
            state
                .entities
                .insert(bootstrap.entity.entity_id.clone(), bootstrap.entity);
            state
                .agents
                .insert(bootstrap.agent.agent_id.clone(), bootstrap.agent);
            state.agent_assignments.insert(
                bootstrap.assignment.assignment_id.clone(),
                bootstrap.assignment,
            );
        }
        "WEB4_CAPABILITY_GRANT" | "WEB4_CAPABILITY_REVOKE" => {
            if !state.web4_enabled {
                return Err(EvechainError::ProfileMismatch(
                    "Web4 capability event is not valid on a network with Web4 disabled"
                        .to_string(),
                ));
            }
            let grant: CapabilityGrant =
                serde_json::from_value(ev.payload.get("grant").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing capability grant in Web4 event".to_string(),
                    )
                })?)
                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            grant.validate()?;
            if grant.grant_id != ev.entity_id {
                return Err(EvechainError::Validation(
                    "Web4 capability event id does not match its payload".to_string(),
                ));
            }
            if ev.operation == "WEB4_CAPABILITY_GRANT" {
                if state.capability_grants.contains_key(&grant.grant_id)
                    || grant.revoked_at_ms.is_some()
                    || grant.created_at_ms != ev.timestamp_ms
                    || !web4_principal_exists(state, &grant.subject)
                    || !web4_principal_exists(state, &grant.issuer)
                {
                    return Err(EvechainError::Validation(
                        "duplicate or invalid Web4 capability grant during replay".to_string(),
                    ));
                }
                let scope_entity =
                    state
                        .entities
                        .get(&grant.scope.resource_id)
                        .ok_or_else(|| {
                            EvechainError::NotFound(
                                "capability grant references an unknown entity during replay"
                                    .to_string(),
                            )
                        })?;
                if grant.scope.resource_kind != "ENTITY" {
                    return Err(EvechainError::Validation(
                        "unsupported Web4 capability resource scope during replay".to_string(),
                    ));
                }
                let actor = crate::web4::resolve_actor(state, &ev.actor_pubkey)?;
                if let Some(parent_id) = &grant.parent_grant_id {
                    let parent = state.capability_grants.get(parent_id).ok_or_else(|| {
                        EvechainError::NotFound(
                            "delegated Web4 capability parent is missing during replay".to_string(),
                        )
                    })?;
                    if parent.subject != actor
                        || grant.issuer != actor
                        || !crate::web4::capability_chain_is_active_for_replay(
                            state,
                            parent,
                            ev.timestamp_ms,
                        )
                    {
                        return Err(EvechainError::Authorization(
                            "delegated Web4 capability issuer or parent chain is invalid during replay".to_string(),
                        ));
                    }
                    validate_capability_delegation(parent, &grant, ev.timestamp_ms)?;
                } else {
                    let direct_controller =
                        scope_entity.owner == actor || scope_entity.controller == actor;
                    let valid_issuer = grant.issuer == actor
                        || grant.issuer
                            == PrincipalRef::new(PrincipalKind::Entity, &grant.scope.resource_id);
                    if !direct_controller || !valid_issuer {
                        return Err(EvechainError::Authorization(
                            "root Web4 capability grant was not issued by a direct entity controller".to_string(),
                        ));
                    }
                }
            } else {
                let previous = state
                    .capability_grants
                    .get(&grant.grant_id)
                    .ok_or_else(|| {
                        EvechainError::NotFound(
                            "Web4 capability revocation references an unknown grant".to_string(),
                        )
                    })?;
                let actor = crate::web4::resolve_actor(state, &ev.actor_pubkey)?;
                let mut expected = previous.clone();
                expected.revoked_at_ms = Some(ev.timestamp_ms);
                let scope_entity = state.entities.get(&previous.scope.resource_id);
                let issuer_can_revoke = previous.issuer == actor
                    || (previous.issuer.kind == PrincipalKind::Entity
                        && scope_entity.is_some_and(|entity| {
                            entity.owner == actor || entity.controller == actor
                        }));
                if !issuer_can_revoke || grant != expected {
                    return Err(EvechainError::Authorization(
                        "invalid or unauthorized Web4 capability revocation during replay"
                            .to_string(),
                    ));
                }
            }
            state
                .capability_grants
                .insert(grant.grant_id.clone(), grant);
        }
        "NODE_HEARTBEAT" => {
            let node: NodeRecord =
                serde_json::from_value(ev.payload.get("node").cloned().ok_or_else(|| {
                    EvechainError::Serialization("missing node in NODE_HEARTBEAT".to_string())
                })?)
                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let participant: ParticipantRecord = serde_json::from_value(
                ev.payload.get("participant").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing participant in NODE_HEARTBEAT".to_string(),
                    )
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let signature = ev
                .payload
                .get("node_signature")
                .and_then(|value| value.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing node_signature in NODE_HEARTBEAT".to_string(),
                    )
                })?;
            let sync_height = ev
                .payload
                .get("sync_height")
                .and_then(|value| value.as_u64())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing sync_height in NODE_HEARTBEAT".to_string(),
                    )
                })?;
            let previous_node = state.nodes.get(&node.node_id).ok_or_else(|| {
                EvechainError::NotFound(
                    "NODE_HEARTBEAT references a node before enrollment".to_string(),
                )
            })?;
            let previous_participant = state
                .participants
                .get(&participant.participant_id)
                .ok_or_else(|| {
                    EvechainError::NotFound(
                        "NODE_HEARTBEAT references a participant before enrollment".to_string(),
                    )
                })?;
            let mut expected_node = previous_node.clone();
            expected_node.sync_height = sync_height;
            expected_node.healthy = state.height.saturating_sub(sync_height)
                <= crate::rewards::MAX_NODE_REWARD_SYNC_LAG;
            expected_node.last_seen_ms = ev.timestamp_ms;
            let mut expected_participant = previous_participant.clone();
            expected_participant.last_seen_ms = ev.timestamp_ms;
            if ev.entity_kind != "node"
                || ev.entity_id != node.node_id
                || node.last_seen_ms != ev.timestamp_ms
                || participant.last_seen_ms != ev.timestamp_ms
                || node.sync_height != sync_height
                || sync_height > state.height
                || node.participant_id.as_deref() != Some(participant.participant_id.as_str())
                || participant.node_id != node.node_id
                || participant.public_key_hex != ev.actor_pubkey
                || participant.status != ParticipationStatus::Active
                || ev.timestamp_ms <= previous_node.last_seen_ms
                || expected_node != node
                || expected_participant != participant
                || ev.payload.get("heartbeat_domain").and_then(|v| v.as_str())
                    != Some("evechain/node-heartbeat/v1")
            {
                return Err(EvechainError::Validation(
                    "NODE_HEARTBEAT event does not match the enrolled node and participant"
                        .to_string(),
                ));
            }
            let proof = serde_json::json!({
                "domain": "evechain/node-heartbeat/v1",
                "network_id": state.network_id,
                "protocol_version": state.protocol_version,
                "node_id": node.node_id,
                "sync_height": sync_height,
                "timestamp_ms": ev.timestamp_ms,
            });
            verify_ed25519(
                &node.node_pubkey_hex,
                &canonical_json_bytes(&proof)?,
                signature,
            )?;
            state.nodes.insert(node.node_id.clone(), node);
            state
                .participants
                .insert(participant.participant_id.clone(), participant);
        }
        "PARTICIPANT_JOIN"
        | "PARTICIPANT_SCOPE_GRANT"
        | "PARTICIPANT_SCOPE_REVOKE"
        | "PARTICIPANT_REINSTATE" => {
            if let Some(p_val) = ev.payload.get("participant") {
                let participant: ParticipantRecord = serde_json::from_value(p_val.clone())
                    .map_err(|e| EvechainError::Serialization(e.to_string()))?;
                state
                    .participants
                    .insert(participant.participant_id.clone(), participant.clone());
                if let Some(web4_value) = ev.payload.get("web4_bootstrap") {
                    let bootstrap: PersonalWeb4Bootstrap =
                        serde_json::from_value(web4_value.clone())
                            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
                    bootstrap.validate()?;
                    if bootstrap.person.participant_id != participant.participant_id
                        || bootstrap.person.public_key_hex != participant.public_key_hex
                    {
                        return Err(EvechainError::Validation(
                            "personal Web4 bootstrap does not match participant join event"
                                .to_string(),
                        ));
                    }
                    let person_id = bootstrap.person.person_id.clone();
                    let entity_id = bootstrap.entity.entity_id.clone();
                    let agent_id = bootstrap.agent.agent_id.clone();
                    let assignment_id = bootstrap.assignment.assignment_id.clone();
                    if state.persons.contains_key(&person_id)
                        || state.entities.contains_key(&entity_id)
                        || state.agents.contains_key(&agent_id)
                        || state.agent_assignments.contains_key(&assignment_id)
                    {
                        return Err(EvechainError::Validation(
                            "duplicate personal Web4 identity in event replay".to_string(),
                        ));
                    }
                    state.persons.insert(person_id, bootstrap.person);
                    state.entities.insert(entity_id, bootstrap.entity);
                    state.agents.insert(agent_id, bootstrap.agent);
                    state
                        .agent_assignments
                        .insert(assignment_id, bootstrap.assignment);
                }
            }
            if let Some(n_val) = ev.payload.get("node") {
                if !n_val.is_null() {
                    let node: NodeRecord = serde_json::from_value(n_val.clone())
                        .map_err(|e| EvechainError::Serialization(e.to_string()))?;
                    state.nodes.insert(node.node_id.clone(), node);
                }
            }
        }
        "SPACE_CREATE" | "GHOST_SPACE_CREATE" => {
            let space: SpaceEntity = serde_json::from_value(ev.payload.clone())
                .map_err(|e| EvechainError::Serialization(e.to_string()))?;
            state.spaces.insert(space.space_id.clone(), space);
        }
        "REGION_CREATE" | "GHOST_REGION_CREATE" => {
            let region: RegionEntity = serde_json::from_value(ev.payload.clone())
                .map_err(|e| EvechainError::Serialization(e.to_string()))?;
            state.regions.insert(region.region_id.clone(), region);
        }
        "WALLET_CREATE"
        | "GHOST_WALLET_CREATE"
        | "WALLET_KEY_AUTHORIZE"
        | "WALLET_KEY_REVOKE"
        | "WALLET_KEY_ROTATE"
        | "WALLET_RECEIVE_POLICY_UPDATE" => {
            let wallet: WalletEntity = serde_json::from_value(ev.payload.clone())
                .map_err(|e| EvechainError::Serialization(e.to_string()))?;
            for binding in wallet.authorized_keys.values() {
                if let Some(nonce) = &binding.pop_nonce {
                    state.used_wallet_pop_nonces.insert(format!(
                        "{}::{}::{nonce}",
                        wallet.wallet_id, binding.public_key_hex
                    ));
                }
            }
            state.wallets.insert(wallet.wallet_id.clone(), wallet);
        }
        "TOKEN_CREATE" | "GHOST_TOKEN_CREATE" => {
            let token: TokenEntity =
                serde_json::from_value(ev.payload.clone()).map_err(|error| {
                    let vector = ev
                        .payload
                        .get("initial_vector")
                        .cloned()
                        .unwrap_or(serde_json::Value::Null);
                    EvechainError::Serialization(format!(
                        "invalid {} event token payload (initial_vector={vector}): {error}",
                        ev.operation
                    ))
                })?;
            let bal_wallet_id = if token.ghost && token.wallet_id.is_empty() {
                format!("ghost_custody::{}", token.token_id)
            } else {
                token.wallet_id.clone()
            };
            let bal_key = NetworkLedgerState::balance_key(&token.token_id, &bal_wallet_id);
            let bal = TokenBalanceRecord {
                token_id: token.token_id.clone(),
                wallet_id: bal_wallet_id,
                vector: token.initial_vector,
                updated_at_ms: token.created_at_ms,
                version: 1,
            };
            state.tokens.insert(token.token_id.clone(), token);
            state.balances.insert(bal_key, bal);
        }
        "TOKEN_TRANSFER" => {
            let token_id = ev
                .payload
                .get("token_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| EvechainError::Serialization("missing token_id".to_string()))?;
            let from_wallet_id = ev
                .payload
                .get("from_wallet_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization("missing from_wallet_id".to_string())
                })?;
            let to_wallet_id = ev
                .payload
                .get("to_wallet_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| EvechainError::Serialization("missing to_wallet_id".to_string()))?;
            let amount: u128 = ev
                .payload
                .get("amount")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| EvechainError::Serialization("missing amount".to_string()))?;
            let compute_amount: u128 = ev
                .payload
                .get("compute_amount")
                .and_then(|v| v.as_str())
                .map(str::parse)
                .transpose()
                .map_err(|_| {
                    EvechainError::Serialization("invalid Compute transfer amount".to_string())
                })?
                .unwrap_or(0);
            let auth_ratio_amount: u128 = ev
                .payload
                .get("auth_ratio_amount")
                .and_then(|v| v.as_str())
                .map(str::parse)
                .transpose()
                .map_err(|_| {
                    EvechainError::Serialization("invalid AuthRatio transfer amount".to_string())
                })?
                .unwrap_or(0);
            let energy_amount: u128 = ev
                .payload
                .get("energy_amount")
                .and_then(|v| v.as_str())
                .map(str::parse)
                .transpose()
                .map_err(|_| {
                    EvechainError::Serialization("invalid Energy transfer amount".to_string())
                })?
                .unwrap_or(0);
            let drain_fee: u128 = match ev.payload.get("drain_fee") {
                None | Some(serde_json::Value::Null) => 0,
                Some(v) => v
                    .as_str()
                    .ok_or_else(|| {
                        EvechainError::Serialization("invalid drain_fee type".to_string())
                    })?
                    .parse()
                    .map_err(|_| {
                        EvechainError::Serialization("invalid drain_fee u128".to_string())
                    })?,
            };
            let net_received = amount.checked_sub(drain_fee).ok_or_else(|| {
                EvechainError::Validation("drain_fee exceeds transfer amount in event".to_string())
            })?;

            if let Some(commitment) = ev
                .payload
                .get("counterparty_reputation_commitment")
                .filter(|value| !value.is_null())
            {
                crate::loans::verify_counterparty_reputation_commitment(
                    state,
                    to_wallet_id,
                    ev.timestamp_ms,
                    commitment,
                )?;
            }
            let from_key = NetworkLedgerState::balance_key(token_id, from_wallet_id);
            let to_key = NetworkLedgerState::balance_key(token_id, to_wallet_id);

            let mut from_bal = state.balances.get(&from_key).cloned().ok_or_else(|| {
                EvechainError::InsufficientBalance("missing from balance".to_string())
            })?;

            if from_wallet_id == to_wallet_id {
                if compute_amount > 0 || auth_ratio_amount > 0 || energy_amount > 0 {
                    return Err(EvechainError::Validation(
                        "Compute, AuthRatio and Energy vector transfer cannot target the source wallet during replay".to_string(),
                    ));
                }
                from_bal.vector = from_bal
                    .vector
                    .checked_sub_token(amount)?
                    .checked_add_token(net_received)?;
                from_bal.updated_at_ms = ev.timestamp_ms;
                from_bal.version = from_bal.version.checked_add(1).ok_or_else(|| {
                    EvechainError::Validation("balance version overflow".to_string())
                })?;
                state.balances.insert(from_key, from_bal);
            } else {
                let mut to_bal =
                    state
                        .balances
                        .get(&to_key)
                        .cloned()
                        .unwrap_or(TokenBalanceRecord {
                            token_id: token_id.to_string(),
                            wallet_id: to_wallet_id.to_string(),
                            vector: TokenVector::zero(),
                            updated_at_ms: ev.timestamp_ms,
                            version: 0,
                        });
                let before_from_vector = from_bal.vector;
                let before_to_vector = to_bal.vector;

                let transfer_vector =
                    TokenVector::new_four(amount, compute_amount, energy_amount, auth_ratio_amount);
                let received_vector = TokenVector::new_four(
                    net_received,
                    compute_amount,
                    energy_amount,
                    auth_ratio_amount,
                );
                from_bal.vector = from_bal.vector.checked_sub_vector(transfer_vector)?;
                from_bal.updated_at_ms = ev.timestamp_ms;
                from_bal.version = from_bal.version.checked_add(1).ok_or_else(|| {
                    EvechainError::Validation("balance version overflow".to_string())
                })?;

                to_bal.vector = to_bal.vector.checked_add_vector(received_vector)?;
                to_bal.updated_at_ms = ev.timestamp_ms;
                to_bal.version = to_bal.version.checked_add(1).ok_or_else(|| {
                    EvechainError::Validation("balance version overflow".to_string())
                })?;
                TokenVector::verify_transfer_invariant(
                    &before_from_vector,
                    &from_bal.vector,
                    &before_to_vector,
                    &to_bal.vector,
                )?;

                state.balances.insert(from_key, from_bal);
                state.balances.insert(to_key, to_bal);
            }
            let burned_fee: u128 = match ev.payload.get("burned_fee") {
                Some(value) => value
                    .as_str()
                    .ok_or_else(|| {
                        EvechainError::Serialization("invalid burned_fee type".to_string())
                    })?
                    .parse()
                    .map_err(|_| {
                        EvechainError::Serialization("invalid burned_fee u128".to_string())
                    })?,
                // Historical TOKEN_TRANSFER events burned the full drain.
                None => drain_fee,
            };
            let rewarded_fee: u128 = match ev.payload.get("rewarded_fee") {
                Some(value) => value
                    .as_str()
                    .ok_or_else(|| {
                        EvechainError::Serialization("invalid rewarded_fee type".to_string())
                    })?
                    .parse()
                    .map_err(|_| {
                        EvechainError::Serialization("invalid rewarded_fee u128".to_string())
                    })?,
                None => 0,
            };
            if burned_fee.checked_add(rewarded_fee) != Some(drain_fee) {
                return Err(EvechainError::Validation(
                    "transfer burn/reward amounts do not reconcile during replay".to_string(),
                ));
            }

            let mut replay_reward_allocations = Vec::new();
            let has_reward_policy = ev.payload.get("reward_policy_version").is_some()
                || ev.payload.get("reward_allocations").is_some()
                || ev.payload.get("burned_fee").is_some();
            if has_reward_policy {
                let policy_version = ev
                    .payload
                    .get("reward_policy_version")
                    .and_then(|value| value.as_u64())
                    .ok_or_else(|| {
                        EvechainError::Serialization(
                            "missing reward_policy_version on rewarded transfer".to_string(),
                        )
                    })?;
                if policy_version != crate::rewards::RESOURCE_REWARD_POLICY_VERSION as u64 {
                    return Err(EvechainError::Validation(format!(
                        "unsupported reward policy version {policy_version} during replay"
                    )));
                }
                let actual_allocations: Vec<crate::rewards::ResourceRewardAllocation> =
                    serde_json::from_value(
                        ev.payload
                            .get("reward_allocations")
                            .cloned()
                            .ok_or_else(|| {
                                EvechainError::Serialization(
                                    "rewarded TOKEN_TRANSFER event is missing reward_allocations"
                                        .to_string(),
                                )
                            })?,
                    )
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?;
                let token = state.tokens.get(token_id).cloned().ok_or_else(|| {
                    EvechainError::NotFound(format!(
                        "token {token_id} missing during reward replay"
                    ))
                })?;
                let from_wallet = state.wallets.get(from_wallet_id).cloned().ok_or_else(|| {
                    EvechainError::NotFound(format!(
                        "source wallet {from_wallet_id} missing during reward replay"
                    ))
                })?;
                let to_wallet = state.wallets.get(to_wallet_id).cloned().ok_or_else(|| {
                    EvechainError::NotFound(format!(
                        "destination wallet {to_wallet_id} missing during reward replay"
                    ))
                })?;
                let scope = crate::drain::derive_transfer_scope(&from_wallet, &to_wallet);
                if ev
                    .payload
                    .get("transfer_scope")
                    .and_then(|value| value.as_str())
                    != Some(scope.as_str())
                {
                    return Err(EvechainError::Validation(
                        "transfer scope does not match ledger hierarchy during replay".to_string(),
                    ));
                }

                let protocol_settlement = ev
                    .payload
                    .get("protocol_settlement")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false);
                let (expected_bps, base_fee) = if protocol_settlement || amount == 0 {
                    (0u16, 0u128)
                } else {
                    let (_, bps, fee, _) = crate::drain::compute_scope_drain(
                        &state.drain_policy,
                        &from_wallet,
                        &to_wallet,
                        amount,
                    )?;
                    (bps, fee)
                };
                if let Some(value) = ev.payload.get("base_drain_fee") {
                    let recorded_base_fee = value
                        .as_str()
                        .and_then(|value| value.parse::<u128>().ok())
                        .ok_or_else(|| {
                            EvechainError::Serialization("invalid base_drain_fee".to_string())
                        })?;
                    if recorded_base_fee != base_fee {
                        return Err(EvechainError::Validation(
                            "base drain fee does not match the committed scope policy".to_string(),
                        ));
                    }
                }
                let auth_ratio_discount_bps = match ev.payload.get("auth_ratio_discount_bps") {
                    Some(value) => value
                        .as_u64()
                        .and_then(|value| u16::try_from(value).ok())
                        .ok_or_else(|| {
                            EvechainError::Serialization(
                                "invalid AuthRatio discount bps".to_string(),
                            )
                        })?,
                    None => 0,
                };
                let expected_discount_bps = if protocol_settlement
                    || amount == 0
                    || ev.payload.get("auth_ratio_discount_bps").is_none()
                {
                    0
                } else {
                    crate::loans::compute_auth_ratio_fee_discount_bps(
                        state,
                        from_wallet_id,
                        token_id,
                        ev.timestamp_ms,
                    )?
                };
                let expected_fee = base_fee
                    .checked_sub(
                        base_fee
                            .checked_mul(expected_discount_bps as u128)
                            .ok_or_else(|| {
                                EvechainError::Validation(
                                    "AuthRatio replay discount overflow".to_string(),
                                )
                            })?
                            / 10_000,
                    )
                    .ok_or_else(|| {
                        EvechainError::Validation("AuthRatio replay fee underflow".to_string())
                    })?;
                let expected_net = amount.checked_sub(expected_fee).ok_or_else(|| {
                    EvechainError::Validation(
                        "AuthRatio replay fee exceeds transfer amount".to_string(),
                    )
                })?;

                let event_bps = ev
                    .payload
                    .get("drain_bps")
                    .and_then(|value| value.as_u64())
                    .and_then(|value| u16::try_from(value).ok())
                    .ok_or_else(|| {
                        EvechainError::Serialization(
                            "missing or invalid drain_bps during replay".to_string(),
                        )
                    })?;
                if event_bps != expected_bps
                    || auth_ratio_discount_bps != expected_discount_bps
                    || drain_fee != expected_fee
                    || net_received != expected_net
                    || burned_fee != 0
                    || rewarded_fee != drain_fee
                {
                    return Err(EvechainError::Validation(
                        "transfer drain does not match the committed scope policy during replay"
                            .to_string(),
                    ));
                }

                let mut expected_state = state.clone();
                let expected_allocations = crate::rewards::distribute_transfer_fee(
                    &mut expected_state,
                    &token,
                    &from_wallet,
                    &to_wallet,
                    scope,
                    rewarded_fee,
                    ev.timestamp_ms,
                )?;
                if expected_allocations != actual_allocations {
                    return Err(EvechainError::Validation(
                        "reward allocations do not match deterministic policy settlement"
                            .to_string(),
                    ));
                }
                replay_reward_allocations = actual_allocations;
                state.balances = expected_state.balances;
            } else if rewarded_fee > 0 {
                return Err(EvechainError::Serialization(
                    "rewarded TOKEN_TRANSFER event is missing reward policy metadata".to_string(),
                ));
            }

            let protocol_settlement = ev
                .payload
                .get("protocol_settlement")
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
            if !protocol_settlement && amount > 0 && from_wallet_id != to_wallet_id {
                let expected_transfers = crate::loans::propagate_loan_obligations_for_transfer(
                    state,
                    token_id,
                    from_wallet_id,
                    to_wallet_id,
                    amount,
                    net_received,
                    &replay_reward_allocations,
                )?;
                if let Some(recorded) = ev.payload.get("loan_obligation_transfers") {
                    let recorded_transfers: Vec<LoanObligationTransfer> =
                        serde_json::from_value(recorded.clone())
                            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
                    if recorded_transfers != expected_transfers {
                        return Err(EvechainError::Validation(
                            "loan obligation propagation differs from the deterministic transfer result"
                                .to_string(),
                        ));
                    }
                }
            }

            if burned_fee > 0 {
                let token = state.tokens.get_mut(token_id).ok_or_else(|| {
                    EvechainError::NotFound(format!(
                        "token `{token_id}` missing during transfer replay"
                    ))
                })?;
                token.total_supply =
                    token.total_supply.checked_sub(burned_fee).ok_or_else(|| {
                        EvechainError::Validation("total_supply underflow on replay".to_string())
                    })?;
                token.version = token.version.checked_add(1).ok_or_else(|| {
                    EvechainError::Validation("token version overflow".to_string())
                })?;
            }
            // Reconstruct the Energy transport toll from the signed event.
            // Missing fields identify legacy transfers and remain replayable.
            if let Some(recorded_value) = ev.payload.get("transport_energy_cost") {
                let recorded_cost = recorded_value
                    .as_str()
                    .and_then(|value| value.parse::<u128>().ok())
                    .ok_or_else(|| {
                        EvechainError::Serialization(
                            "invalid transport_energy_cost in TOKEN_TRANSFER".to_string(),
                        )
                    })?;
                let energy_registered = state.resource_dimensions.contains_key("energy");
                if energy_registered {
                    if ev
                        .payload
                        .get("transport_energy_dimension")
                        .and_then(|v| v.as_str())
                        != Some("energy")
                    {
                        return Err(EvechainError::Validation(
                            "transfer Energy dimension does not match the registered resource"
                                .to_string(),
                        ));
                    }
                    let from_wallet = state.wallets.get(from_wallet_id).ok_or_else(|| {
                        EvechainError::NotFound(format!(
                            "source wallet {from_wallet_id} missing during Energy replay"
                        ))
                    })?;
                    let to_wallet = state.wallets.get(to_wallet_id).ok_or_else(|| {
                        EvechainError::NotFound(format!(
                            "destination wallet {to_wallet_id} missing during Energy replay"
                        ))
                    })?;
                    let scope = crate::drain::derive_transfer_scope(from_wallet, to_wallet);
                    let transport_amount = if amount == 0
                        && (compute_amount > 0 || auth_ratio_amount > 0 || energy_amount > 0)
                    {
                        1
                    } else {
                        amount
                    };
                    let expected_cost =
                        crate::economy::transport_energy_cost(transport_amount, scope)?;
                    if recorded_cost != expected_cost {
                        return Err(EvechainError::Validation(
                            "recorded transport Energy cost does not match deterministic network scope".to_string()
                        ));
                    }
                    if expected_cost > 0 {
                        let payer = ev
                            .payload
                            .get("transport_energy_payer")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| {
                                EvechainError::Serialization(
                                    "missing transport Energy payer".to_string(),
                                )
                            })?;
                        if payer != from_wallet_id {
                            return Err(EvechainError::Validation(
                                "transport Energy payer must be the transfer source wallet"
                                    .to_string(),
                            ));
                        }
                        crate::economy::consume_resource_from_wallet(
                            state,
                            "energy",
                            payer,
                            expected_cost,
                            &ev.actor_pubkey,
                            "token_transport",
                            ev.timestamp_ms,
                        )?;
                    }
                } else if recorded_cost != 0
                    || ev
                        .payload
                        .get("transport_energy_dimension")
                        .and_then(|v| v.as_str())
                        .is_some()
                {
                    return Err(EvechainError::Validation(
                        "transfer event consumes Energy but no Energy resource is registered"
                            .to_string(),
                    ));
                }
            }
        }
        "TOKEN_DRAIN" => {
            let token_id = ev
                .payload
                .get("token_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| EvechainError::Serialization("missing token_id".to_string()))?;
            let wallet_id = ev
                .payload
                .get("wallet_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| EvechainError::Serialization("missing wallet_id".to_string()))?;
            let amount: u128 = ev
                .payload
                .get("amount")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| EvechainError::Serialization("missing amount".to_string()))?;
            let key = NetworkLedgerState::balance_key(token_id, wallet_id);
            let bal = state.balances.get_mut(&key).ok_or_else(|| {
                EvechainError::InsufficientBalance("missing drain balance".to_string())
            })?;
            bal.vector = bal.vector.checked_sub_token(amount)?;
            bal.updated_at_ms = ev.timestamp_ms;
            bal.version = bal
                .version
                .checked_add(1)
                .ok_or_else(|| EvechainError::Validation("balance version overflow".to_string()))?;
            let t = state.tokens.get_mut(token_id).ok_or_else(|| {
                EvechainError::NotFound(format!("token `{token_id}` missing during drain replay"))
            })?;
            t.total_supply = t.total_supply.checked_sub(amount).ok_or_else(|| {
                EvechainError::Validation("total_supply underflow on drain replay".to_string())
            })?;
            t.version = t
                .version
                .checked_add(1)
                .ok_or_else(|| EvechainError::Validation("token version overflow".to_string()))?;
        }
        "TOKEN_DIMENSIONS_ADJUST" => {
            let bal_val = ev.payload.get("balance").ok_or_else(|| {
                EvechainError::Serialization(
                    "missing balance in TOKEN_DIMENSIONS_ADJUST".to_string(),
                )
            })?;
            let bal: TokenBalanceRecord = serde_json::from_value(bal_val.clone())
                .map_err(|e| EvechainError::Serialization(e.to_string()))?;
            let key = NetworkLedgerState::balance_key(&bal.token_id, &bal.wallet_id);
            state.balances.insert(key, bal);
            // New adjustment events also commit the updated vector-supply
            // declaration. Older events omit this field and remain replayable.
            if let Some(token_value) = ev.payload.get("token") {
                let token: TokenEntity = serde_json::from_value(token_value.clone())
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?;
                state.tokens.insert(token.token_id.clone(), token);
            }
        }
        "CONTRACT_CREATE" => {
            let contract: VContractEntity = serde_json::from_value(ev.payload.clone())
                .map_err(|e| EvechainError::Serialization(e.to_string()))?;
            state
                .contracts
                .insert(contract.contract_id.clone(), contract);
        }
        "CONTRACT_EXECUTE" => {
            if let Some(moves) = ev.payload.get("escrow_moves").and_then(|v| v.as_array()) {
                for m in moves {
                    let token_id = m.get("token_id").and_then(|v| v.as_str()).ok_or_else(|| {
                        EvechainError::Serialization(
                            "missing token_id in contract escrow move".to_string(),
                        )
                    })?;
                    let from_wallet_id = m
                        .get("from_wallet_id")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| {
                            EvechainError::Serialization(
                                "missing from_wallet_id in contract escrow move".to_string(),
                            )
                        })?;
                    let to_wallet_id =
                        m.get("to_wallet_id")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| {
                                EvechainError::Serialization(
                                    "missing to_wallet_id in contract escrow move".to_string(),
                                )
                            })?;
                    let amount: u128 = m
                        .get("amount")
                        .and_then(|v| v.as_str())
                        .and_then(|s| s.parse().ok())
                        .ok_or_else(|| {
                            EvechainError::Serialization(
                                "missing or invalid amount in contract escrow move".to_string(),
                            )
                        })?;
                    move_loan_escrow_balance(
                        state,
                        token_id,
                        from_wallet_id,
                        to_wallet_id,
                        amount,
                        ev.timestamp_ms,
                    )?;
                }
            }
            // Every contract execution pays its deterministic Compute charge.
            if let Some(recorded_value) = ev.payload.get("compute_consumed") {
                let recorded_compute = recorded_value
                    .as_str()
                    .and_then(|value| value.parse::<u128>().ok())
                    .ok_or_else(|| {
                        EvechainError::Serialization(
                            "invalid contract compute_consumed field".to_string(),
                        )
                    })?;
                let args = ev.payload.get("args").ok_or_else(|| {
                    EvechainError::Serialization(
                        "contract execution is missing args during Compute replay".to_string(),
                    )
                })?;
                let input_bytes = canonical_json_bytes(args)?.len() as u128;
                let expected_compute =
                    3u128.checked_add(input_bytes.div_ceil(32)).ok_or_else(|| {
                        EvechainError::Validation(
                            "contract replay Compute cost overflow".to_string(),
                        )
                    })?;
                if state.resource_dimensions.contains_key("compute") {
                    if recorded_compute != expected_compute {
                        return Err(EvechainError::Validation(
                            "contract Compute charge differs from deterministic execution cost"
                                .to_string(),
                        ));
                    }
                    let recorded_payer = ev
                        .payload
                        .get("compute_payer_wallet")
                        .and_then(|value| value.as_str())
                        .ok_or_else(|| {
                            EvechainError::Serialization(
                                "contract execution is missing Compute payer".to_string(),
                            )
                        })?;
                    let requested_payer = args
                        .get("compute_payer_wallet_id")
                        .and_then(serde_json::Value::as_str);
                    let replay_payer = crate::economy::consume_resource_from_explicit_wallet(
                        state,
                        "compute",
                        requested_payer,
                        expected_compute,
                        &ev.actor_pubkey,
                        "contract_execution",
                        ev.timestamp_ms,
                    )?;
                    if replay_payer.as_deref() != Some(recorded_payer) {
                        return Err(EvechainError::Validation(
                            "contract Compute payer differs from deterministic wallet selection"
                                .to_string(),
                        ));
                    }
                } else if recorded_compute != 0 {
                    return Err(EvechainError::Validation(
                        "contract execution records Compute use without a registered Compute dimension".to_string()
                    ));
                }
            }

            if ev.payload.get("action").and_then(|value| value.as_str()) == Some("vector_economy") {
                let args = ev.payload.get("args").ok_or_else(|| {
                    EvechainError::Serialization(
                        "vector economy contract execution is missing args".to_string(),
                    )
                })?;
                let action_payload = args.get("economic_action").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "vector economy contract execution is missing economic_action".to_string(),
                    )
                })?;
                let economic_action: VectorEconomyAction =
                    serde_json::from_value(action_payload)
                        .map_err(|error| EvechainError::Serialization(error.to_string()))?;
                economic_action.validate()?;
                crate::economy::apply_vector_economy_action_inner(
                    state,
                    &economic_action,
                    &ev.actor_pubkey,
                    ev.timestamp_ms,
                )?;
            }
            if let Some(c_val) = ev.payload.get("contract") {
                let contract: VContractEntity = serde_json::from_value(c_val.clone())
                    .map_err(|e| EvechainError::Serialization(e.to_string()))?;
                state
                    .contracts
                    .insert(contract.contract_id.clone(), contract);
            } else if let Some(c) = state.contracts.get_mut(&ev.entity_id) {
                c.execution_count = match ev.payload.get("execution_count") {
                    None | Some(serde_json::Value::Null) => {
                        c.execution_count.checked_add(1).ok_or_else(|| {
                            EvechainError::Validation(
                                "contract execution_count overflow".to_string(),
                            )
                        })?
                    }
                    Some(v) => v.as_u64().ok_or_else(|| {
                        EvechainError::Serialization("invalid contract execution_count".to_string())
                    })?,
                };
                c.version = c.version.checked_add(1).ok_or_else(|| {
                    EvechainError::Validation("contract version overflow".to_string())
                })?;
            }
        }
        "LOAN_CREATE" | "LOAN_FUND" | "LOAN_DRAW" | "LOAN_REPAY" | "LOAN_DEFAULT"
        | "LOAN_LIQUIDATE" | "LOAN_CANCEL" | "LOAN_RECOVER" => {
            let loan: VLoanEntity = serde_json::from_value(ev.payload.clone())
                .map_err(|e| EvechainError::Serialization(e.to_string()))?;
            let previous_loan = state
                .loans
                .get(&loan.loan_id)
                .cloned()
                .unwrap_or_else(|| loan.clone());
            let c_token = if loan.collateral_token_id.is_empty() {
                loan.token_id.as_str()
            } else {
                loan.collateral_token_id.as_str()
            };
            let escrow_id = loan_escrow_wallet_id(&loan.loan_id);
            let prev_collateral = state
                .loans
                .get(&loan.loan_id)
                .map(|p| p.collateral_locked)
                .unwrap_or(0);

            if ev.operation == "LOAN_RECOVER" {
                let recover_delta = loan
                    .obligations_recovered
                    .saturating_sub(previous_loan.obligations_recovered);
                let recovered = crate::loans::recover_tagged_loan_vectors(
                    state,
                    &loan.loan_id,
                    &loan.lender_wallet_id,
                    recover_delta,
                    ev.timestamp_ms,
                )?;
                if recovered != recover_delta || recover_delta == 0 {
                    return Err(EvechainError::Validation(
                        "loan recovery event does not match the recoverable tagged vector amount"
                            .to_string(),
                    ));
                }
            }
            if ev.operation == "LOAN_CREATE" && loan.collateral_locked > 0 {
                move_loan_escrow_balance(
                    state,
                    c_token,
                    &loan.borrower_wallet_id,
                    &escrow_id,
                    loan.collateral_locked,
                    ev.timestamp_ms,
                )?;
            } else if matches!(ev.operation.as_str(), "LOAN_REPAY" | "LOAN_RECOVER")
                && loan.status == LoanStatus::Repaid
                && prev_collateral > 0
                && loan.collateral_locked == 0
            {
                move_loan_escrow_balance(
                    state,
                    c_token,
                    &escrow_id,
                    &loan.borrower_wallet_id,
                    prev_collateral,
                    ev.timestamp_ms,
                )?;
            } else if ev.operation == "LOAN_LIQUIDATE"
                && prev_collateral > 0
                && loan.collateral_locked == 0
            {
                move_loan_escrow_balance(
                    state,
                    c_token,
                    &escrow_id,
                    &loan.lender_wallet_id,
                    prev_collateral,
                    ev.timestamp_ms,
                )?;
            } else if ev.operation == "LOAN_CANCEL"
                && loan.status == LoanStatus::Cancelled
                && prev_collateral > 0
                && loan.collateral_locked == 0
            {
                move_loan_escrow_balance(
                    state,
                    c_token,
                    &escrow_id,
                    &loan.borrower_wallet_id,
                    prev_collateral,
                    ev.timestamp_ms,
                )?;
            }
            crate::loans::reconcile_loan_obligation_delta(
                state,
                &previous_loan,
                &loan,
                ev.timestamp_ms,
            )?;
            state.loans.insert(loan.loan_id.clone(), loan);
        }
        "ENTITY_CERTIFY" => {
            let kind = ev
                .payload
                .get("entity_kind")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing entity_kind in ENTITY_CERTIFY".to_string(),
                    )
                })?;
            let ent_val = ev.payload.get("entity").ok_or_else(|| {
                EvechainError::Serialization("missing entity in ENTITY_CERTIFY".to_string())
            })?;
            match kind {
                "space" => {
                    let space: SpaceEntity = serde_json::from_value(ent_val.clone())
                        .map_err(|e| EvechainError::Serialization(e.to_string()))?;
                    state.spaces.insert(space.space_id.clone(), space);
                }
                "region" => {
                    let region: RegionEntity = serde_json::from_value(ent_val.clone())
                        .map_err(|e| EvechainError::Serialization(e.to_string()))?;
                    state.regions.insert(region.region_id.clone(), region);
                }
                "wallet" => {
                    let wallet: WalletEntity = serde_json::from_value(ent_val.clone())
                        .map_err(|e| EvechainError::Serialization(e.to_string()))?;
                    state.wallets.insert(wallet.wallet_id.clone(), wallet);
                }
                other => {
                    return Err(EvechainError::Validation(format!(
                        "unsupported entity_kind `{other}` in ENTITY_CERTIFY replay"
                    )));
                }
            }
        }
        "SIGNER_EPOCH_TRANSITION" => {
            let transition: crate::state::SignerEpochTransition =
                serde_json::from_value(ev.payload.get("transition").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing signer transition in SIGNER_EPOCH_TRANSITION".to_string(),
                    )
                })?)
                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            if ev.entity_kind != "signer_epoch"
                || ev.entity_id != transition.epoch.to_string()
                || ev.network_id != state.network_id
            {
                return Err(EvechainError::Validation(
                    "signer transition event is not bound to its network and epoch".to_string(),
                ));
            }
            verify_and_apply_signer_epoch_transition(state, &transition, false)?;
            if let Some(committed) = state.signer_membership_history.last_mut() {
                committed.transition_event_id = ev.event_id.clone();
                committed.transition_event_hash = ev.event_hash.clone();
            }
        }
        "PROTOCOL_UPGRADE_SCHEDULED" => {
            let schedule: ProtocolUpgradeSchedule =
                serde_json::from_value(ev.payload.get("schedule").cloned().ok_or_else(|| {
                    EvechainError::Serialization("missing protocol upgrade schedule".to_string())
                })?)
                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            schedule.validate_for_replay(&state.protocol_version, &state.network_id)?;
            if state.pending_protocol_upgrade.is_some()
                || ev.entity_kind != "protocol_upgrade"
                || ev.entity_id != schedule.upgrade_id
            {
                return Err(EvechainError::Consensus(
                    "protocol upgrade schedule event is duplicate or incorrectly bound".to_string(),
                ));
            }
            state.pending_protocol_upgrade = Some(schedule);
        }
        "PROTOCOL_UPGRADE_CANCELLED" => {
            let schedule: ProtocolUpgradeSchedule =
                serde_json::from_value(ev.payload.get("schedule").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing cancelled protocol upgrade schedule".to_string(),
                    )
                })?)
                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let cancellation_height = ev
                .payload
                .get("cancellation_height")
                .and_then(|value| value.as_u64())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing protocol upgrade cancellation height".to_string(),
                    )
                })?;
            if state.pending_protocol_upgrade.as_ref() != Some(&schedule)
                || cancellation_height >= schedule.activation_height
                || ev.entity_kind != "protocol_upgrade"
                || ev.entity_id != schedule.upgrade_id
            {
                return Err(EvechainError::Consensus(
                    "protocol upgrade cancellation is not bound to the exact pending schedule before activation"
                        .to_string(),
                ));
            }
            state.pending_protocol_upgrade = None;
        }
        "PROTOCOL_UPGRADE_ACTIVATED" => {
            let schedule: ProtocolUpgradeSchedule =
                serde_json::from_value(ev.payload.get("schedule").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing activated protocol upgrade schedule".to_string(),
                    )
                })?)
                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let activation_height = ev
                .payload
                .get("activation_height")
                .and_then(|value| value.as_u64())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing protocol upgrade activation height".to_string(),
                    )
                })?;
            let release_manifest_hash = ev
                .payload
                .get("release_manifest_hash")
                .and_then(|value| value.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "missing protocol upgrade release manifest hash".to_string(),
                    )
                })?;
            schedule.validate_for_replay(&state.protocol_version, &state.network_id)?;
            if state.pending_protocol_upgrade.as_ref() != Some(&schedule)
                || activation_height != schedule.activation_height
                || release_manifest_hash != schedule.release_manifest_hash
                || ev.entity_kind != "protocol_upgrade"
                || ev.entity_id != schedule.upgrade_id
                || schedule.to_protocol_version != PROTOCOL_VERSION
                || !is_protocol_version_supported(&schedule.to_protocol_version)
                || release_manifest_hash != compiled_release_manifest_hash()
                || !compiled_migration_digest_supported(&schedule.migration_digest)
            {
                return Err(EvechainError::Consensus(
                    "protocol upgrade activation is not authorized by the exact scheduled manifest and runtime version"
                        .to_string(),
                ));
            }
            let migration = crate::governance::apply_protocol_upgrade_migration(
                state,
                &schedule.migration_digest,
                ev.timestamp_ms,
            )?;
            let recorded_migration = ev.payload.get("migration").cloned().ok_or_else(|| {
                EvechainError::Serialization(
                    "missing protocol upgrade migration report".to_string(),
                )
            })?;
            let actual_migration = serde_json::to_value(&migration)
                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            if actual_migration != recorded_migration {
                return Err(EvechainError::Consensus(
                    "protocol upgrade migration result differs from the committed activation report"
                        .to_string(),
                ));
            }
            state.protocol_version = schedule.to_protocol_version.clone();
            state.protocol_upgrade_history.push(ProtocolUpgradeRecord {
                schedule,
                activated_height: activation_height,
                release_manifest_hash: release_manifest_hash.to_string(),
            });
            state.pending_protocol_upgrade = None;
        }
        "STORAGE_AGREEMENT_REGISTERED"
        | "STORAGE_CHALLENGE_ISSUED"
        | "STORAGE_PROOF_SUBMITTED"
        | "STORAGE_CHALLENGE_EXPIRED" => {
            replay_storage_event(state, ev)?;
        }
        operation if operation.starts_with("WALLET_REPUTATION_EVIDENCE_") => {
            crate::reputation::replay_wallet_reputation_event(state, ev)?;
            event_appended_by_domain_replayer = true;
        }
        operation if operation.starts_with("VEC_ECONOMY_") => {
            crate::economy::replay_vector_economy_event(state, ev)?;
            event_appended_by_domain_replayer = true;
        }
        "CONSENSUS_HEIGHT_COMMIT" => {
            let height = ev
                .payload
                .get("height")
                .and_then(|value| value.as_u64())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "consensus height commit is missing its height".to_string(),
                    )
                })?;
            let proposal_id = ev
                .payload
                .get("proposal_id")
                .and_then(|value| value.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "consensus height commit is missing its proposal id".to_string(),
                    )
                })?;
            let proposal_digest = ev
                .payload
                .get("proposal_digest")
                .and_then(|value| value.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "consensus height commit is missing its proposal digest".to_string(),
                    )
                })?;
            let certificate_id = ev
                .payload
                .get("certificate_id")
                .and_then(|value| value.as_str())
                .ok_or_else(|| {
                    EvechainError::Serialization(
                        "consensus height commit is missing its certificate id".to_string(),
                    )
                })?;
            let certificate: QuorumCertificate = serde_json::from_value(
                ev.payload.get("certificate").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "consensus height commit is missing its certificate".to_string(),
                    )
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let signers: Vec<ConsensusSigner> = serde_json::from_value(
                ev.payload.get("signers").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "consensus height commit is missing its signer set".to_string(),
                    )
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let committed_event_ids: Vec<String> = serde_json::from_value(
                ev.payload.get("ordered_event_ids").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "consensus height commit is missing event ids".to_string(),
                    )
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let committed_event_hashes: Vec<String> = serde_json::from_value(
                ev.payload.get("event_hashes").cloned().ok_or_else(|| {
                    EvechainError::Serialization(
                        "consensus height commit is missing event hashes".to_string(),
                    )
                })?,
            )
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
            let count = committed_event_ids.len();
            let recent_events = state
                .events
                .get(state.events.len().saturating_sub(count)..)
                .unwrap_or_default();
            let recent_ids: Vec<String> = recent_events
                .iter()
                .map(|event| event.event_id.clone())
                .collect();
            let recent_hashes: Vec<String> = recent_events
                .iter()
                .map(|event| event.event_hash.clone())
                .collect();
            let pre_height_root = state.compute_state_root()?;
            let expected_height = state.height.checked_add(1).ok_or_else(|| {
                EvechainError::Validation(
                    "consensus height overflow during replay".to_string(),
                )
            })?;
            let signer_hash = validate_signer_set(&signers)?;
            let anchored_signer_hash = if certificate.epoch == state.signer_epoch {
                validate_signer_set(&state.signers)?
            } else {
                state
                    .signer_membership_history
                    .iter()
                    .find(|transition| {
                        transition.prev_epoch == certificate.epoch
                            && transition.epoch == state.signer_epoch
                    })
                    .map(|transition| transition.prev_signer_set_hash.clone())
                    .or_else(|| {
                        state
                            .signer_membership_history
                            .iter()
                            .find(|transition| transition.epoch == certificate.epoch)
                            .map(|transition| transition.new_signer_set_hash.clone())
                    })
                    .ok_or_else(|| {
                        EvechainError::Consensus(
                            "consensus height commit references an unknown signer epoch"
                                .to_string(),
                        )
                    })?
            };
            let context = state.consensus_context()?.for_epoch(certificate.epoch)?;
            let committed_pre_root = ev
                .payload
                .get("pre_state_root")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            let committed_post_root = ev
                .payload
                .get("post_state_root")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            let mut canonical_certificate = certificate.clone();
            canonical_certificate.finalize_certificate_id()?;
            if ev.network_id != state.network_id
                || ev.entity_kind != "consensus_height"
                || ev.entity_id != height.to_string()
                || ev.actor_pubkey != "consensus"
                || height != expected_height
                || ev.logical_clock != state.logical_clock
                || ev.before_hash != pre_height_root
                || committed_event_ids.is_empty()
                || committed_event_ids.len() != committed_event_hashes.len()
                || committed_event_ids != recent_ids
                || committed_event_hashes != recent_hashes
                || certificate_id != certificate.certificate_id
                || canonical_certificate.certificate_id != certificate.certificate_id
                || proposal_id != certificate.proposal_id
                || proposal_digest != certificate.proposal_digest
                || certificate.height != height
                || certificate.network_id != state.network_id
                || certificate.genesis_commitment != state.genesis_commitment
                || certificate.pre_state_root != committed_pre_root
                || certificate.post_state_root != committed_post_root
                || certificate.ordered_event_ids != committed_event_ids
                || certificate.event_hashes != committed_event_hashes
                || signer_hash != certificate.signer_set_hash
                || signer_hash != anchored_signer_hash
                || ev.after_hash != blake3_hex(&canonical_json_bytes(&ev.payload)?)
            {
                return Err(EvechainError::Consensus(
                    "consensus height commit does not match its certified proposal or deterministic replay state"
                        .to_string(),
                ));
            }
            crate::consensus_gate::verify_quorum_certificate_strict(
                &certificate,
                &signers,
                &context,
            )?;
            state.height = height;
            if state.compute_state_root()? != committed_post_root {
                return Err(EvechainError::Consensus(
                    "consensus height commit post-state root does not match replay".to_string(),
                ));
            }
            state.last_proposal_digest = proposal_digest.to_string();
            if let Some(transition) = state
                .signer_membership_history
                .iter_mut()
                .find(|transition| transition.epoch == state.signer_epoch)
            {
                if certificate.epoch == transition.prev_epoch {
                    transition.transition_certificate = Some(certificate.clone());
                }
            }
            state
                .certificates
                .insert(certificate.certificate_id.clone(), certificate);
        }
        "VX_RECORD" => {}
        other => {
            return Err(EvechainError::Validation(format!(
                "unknown ledger event operation `{other}` during replay"
            )));
        }
    }

    state.logical_clock = ev.logical_clock;
    if !event_appended_by_domain_replayer {
        state.events.push(ev.clone());
    }
    crate::supply::verify_all_economic_supply_conservation(state)?;
    Ok(())
}

pub fn verify_replay_equivalence(
    live_state: &NetworkLedgerState,
    genesis: &GenesisConfig,
) -> EResult<ReplayVerificationReport> {
    verify_authorization_evidence_completeness(&live_state.events)?;
    let mut replayed = replay_from_events(genesis, &live_state.events)?;
    verify_storage_proof_certificate_anchors(live_state)?;
    crate::governance::verify_governance_event_certificate_anchors(live_state)?;
    replayed.height = live_state.height;
    if !live_state.signer_membership_history.is_empty()
        || live_state.signer_epoch != genesis.genesis_epoch
    {
        let ctx = genesis.consensus_context_for_epoch(live_state.signer_epoch)?;
        let proven = crate::consensus_gate::verify_membership_chain_from_genesis(
            &genesis.initial_signers,
            genesis.genesis_epoch,
            &ctx,
            &live_state.signer_membership_history,
            live_state.signer_epoch,
            &validate_signer_set(&live_state.signers)?,
            &live_state.signers,
        )?;
        replayed.signer_epoch = live_state.signer_epoch;
        replayed.signers = proven;
        replayed.signer_membership_history = live_state.signer_membership_history.clone();
    }
    let replayed_state_root = replayed.compute_state_root()?;
    let live_state_root = live_state.compute_state_root()?;
    let replayed_replay_hash = replayed.compute_replay_hash();
    let live_replay_hash = live_state.compute_replay_hash();
    Ok(ReplayVerificationReport {
        valid: replayed_state_root == live_state_root && replayed_replay_hash == live_replay_hash,
        events_replayed: replayed.events.len(),
        replayed_state_root,
        live_state_root,
        replayed_replay_hash,
        live_replay_hash,
    })
}
