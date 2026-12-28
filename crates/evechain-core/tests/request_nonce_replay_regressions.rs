use evechain_core::authorization::{
    commit_authorization_decision_event, commit_request_nonce_event,
    commit_signed_operation_intent_event,
};
use evechain_core::replay::{
    apply_event_to_state, replay_from_events, verify_authorization_evidence_completeness,
    verify_replay_equivalence,
};
use evechain_core::state::{GenesisConfig, NetworkLedgerState};
use evechain_types::*;

fn genesis_and_state() -> (GenesisConfig, NetworkLedgerState) {
    let signer = KeypairMaterial::generate("request-replay-signer");
    let genesis = GenesisConfig::for_profile(
        NetworkProfile::Sandbox,
        "request-replay-regression",
        "Request Replay Regression",
        vec![ConsensusSigner {
            signer_id: "signer-1".to_string(),
            node_id: "node-1".to_string(),
            signer_pubkey_hex: signer.public_key_hex.clone(),
            weight: 100,
            active: true,
            joined_epoch: 1,
        }],
    );
    let state = NetworkLedgerState::try_new(&genesis).expect("valid genesis");
    (genesis, state)
}

#[test]
fn replay_reconstructs_actor_nonce_and_seen_request_id() {
    let (genesis, mut state) = genesis_and_state();
    let actor = KeypairMaterial::generate("request-actor");
    commit_request_nonce_event(&mut state, "request-1", &actor.public_key_hex, 1, 100)
        .expect("valid nonce commit");

    assert_eq!(state.actor_nonces.get(&actor.public_key_hex), Some(&1));
    assert!(state.seen_request_ids.contains("request-1"));
    let report = verify_replay_equivalence(&state, &genesis).expect("replay report");
    assert!(
        report.valid,
        "replayed anti-replay indexes must match live state"
    );
}

#[test]
fn replay_detects_tampered_live_nonce_indexes() {
    let (genesis, mut state) = genesis_and_state();
    let actor = KeypairMaterial::generate("tampered-request-actor");
    commit_request_nonce_event(&mut state, "request-1", &actor.public_key_hex, 1, 100)
        .expect("valid nonce commit");

    state.actor_nonces.insert(actor.public_key_hex.clone(), 99);
    let report = verify_replay_equivalence(&state, &genesis).expect("replay report");
    assert!(
        !report.valid,
        "tampered nonce indexes must not be copied into replay state"
    );
}

#[test]
fn replay_rejects_a_second_commit_for_the_same_request_nonce() {
    let (genesis, mut state) = genesis_and_state();
    let actor = KeypairMaterial::generate("duplicate-request-actor");
    let event = commit_request_nonce_event(&mut state, "request-1", &actor.public_key_hex, 1, 100)
        .expect("valid nonce commit");

    let mut replayed = NetworkLedgerState::try_new(&genesis).expect("valid genesis");
    apply_event_to_state(&mut replayed, &event).expect("first nonce event replays");
    assert!(apply_event_to_state(&mut replayed, &event).is_err());
}

#[test]
fn authorization_decision_evidence_is_bound_to_intent_action_events_and_replay_state() {
    let (genesis, mut state) = genesis_and_state();
    let actor = KeypairMaterial::generate("authorization-decision-actor");
    let operation = NetworkOperation::CreateSpace {
        name: "authorization-evidence".to_string(),
        visibility: "PUBLIC".to_string(),
        ghost: false,
    };
    let payload_hash = blake3_hex(&canonical_json_bytes(&operation).unwrap());
    let mut envelope = SignedRequestEnvelope {
        request_id: "authorization-decision-request".to_string(),
        network_id: state.network_id.clone(),
        actor_pubkey: actor.public_key_hex.clone(),
        nonce: 1,
        timestamp_ms: 100,
        signature: String::new(),
        payload_hash,
    };
    let signing_bytes = SignedRequestEnvelope::canonical_signing_bytes(
        &envelope.network_id,
        &envelope.request_id,
        &envelope.actor_pubkey,
        envelope.nonce,
        envelope.timestamp_ms,
        &envelope.payload_hash,
    )
    .unwrap();
    envelope.signature = actor.sign(&signing_bytes).unwrap();

    commit_signed_operation_intent_event(&mut state, &envelope, &operation, 100)
        .expect("signed operation intent");

    // A harmless replay-supported action record stands in for the reducer
    // output; real operations contribute their normal reducer event set here.
    let before_action = state.compute_state_root().unwrap();
    state.logical_clock += 1;
    let action_payload = serde_json::json!({"kind": "authorization-evidence-test"});
    let action_event = LedgerEvent::build(
        state.events.len() as u64 + 1,
        state.latest_event_hash().into_iter().collect(),
        &state.network_id,
        "request_action",
        "authorization-decision-action",
        "VX_RECORD",
        &actor.public_key_hex,
        state.logical_clock,
        100,
        action_payload.clone(),
        before_action,
        blake3_hex(&canonical_json_bytes(&action_payload).unwrap()),
    )
    .unwrap();
    state.events.push(action_event.clone());

    let decision = commit_authorization_decision_event(
        &mut state,
        &envelope,
        &operation,
        &[action_event],
        100,
    )
    .expect("successful authorization decision");
    assert_eq!(decision.operation, "AUTHORIZATION_DECISION");
    assert_eq!(
        decision
            .payload
            .get("decision")
            .and_then(|value| value.as_str()),
        Some("ALLOW")
    );
    assert_eq!(
        decision
            .payload
            .get("pre_state_root")
            .and_then(|value| value.as_str()),
        state.events[0]
            .payload
            .get("authorization_context")
            .and_then(|context| context.get("pre_state_root"))
            .and_then(|value| value.as_str())
    );

    let mut missing_decision = state.clone();
    missing_decision
        .events
        .retain(|event| event.operation != "AUTHORIZATION_DECISION");
    assert!(
        verify_authorization_evidence_completeness(&missing_decision.events).is_err(),
        "a versioned signed intent must not replay without its authorization decision evidence"
    );

    let mut missing_nonce_commit = state.clone();
    missing_nonce_commit
        .events
        .retain(|event| event.operation != "REQUEST_NONCE_COMMIT");
    assert!(
        verify_authorization_evidence_completeness(&missing_nonce_commit.events).is_err(),
        "a versioned signed intent must not replay without its actor nonce commit"
    );

    commit_request_nonce_event(
        &mut state,
        &envelope.request_id,
        &envelope.actor_pubkey,
        envelope.nonce,
        100,
    )
    .expect("request nonce commit");

    let report = verify_replay_equivalence(&state, &genesis).expect("authorization replay report");
    assert!(
        report.valid,
        "authorization decisions must replay against the same intent, action events and state roots"
    );
}
