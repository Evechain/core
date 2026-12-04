use evechain_core::authorization::commit_request_nonce_event;
use evechain_core::replay::{apply_event_to_state, verify_replay_equivalence};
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
