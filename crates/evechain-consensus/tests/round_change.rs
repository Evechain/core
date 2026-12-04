use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use evechain_consensus::{
    proposer_for_round, sign_consensus_support_with_provider, EquivocationStore,
    RoundChangeTracker, SignerMembership,
};
use evechain_core::state::{GenesisConfig, NetworkLedgerState};
use evechain_types::*;

fn fixture() -> (
    GenesisConfig,
    NetworkLedgerState,
    SignerMembership,
    Vec<KeypairMaterial>,
) {
    let keys: Vec<KeypairMaterial> = (0..4)
        .map(|_| KeypairMaterial::generate("signer"))
        .collect();
    let signers: Vec<ConsensusSigner> = keys
        .iter()
        .enumerate()
        .map(|(index, key)| ConsensusSigner {
            signer_id: format!("signer_{}", index + 1),
            node_id: format!("node_signer_{}", index + 1),
            signer_pubkey_hex: key.public_key_hex.clone(),
            weight: 100,
            active: true,
            joined_epoch: 1,
        })
        .collect();
    let genesis = GenesisConfig::for_profile(
        NetworkProfile::Sandbox,
        "vector-sandbox-round-change-test",
        "Vector Sandbox Round Change Test",
        signers.clone(),
    );
    let state = NetworkLedgerState::new(&genesis);
    let membership = SignerMembership::try_new(signers, DEFAULT_BFT_QUORUM_BPS).unwrap();
    (genesis, state, membership, keys)
}

static TEMP_STORE_DIR_SEQUENCE: AtomicU64 = AtomicU64::new(1);

fn temp_store_dir() -> std::path::PathBuf {
    let sequence = TEMP_STORE_DIR_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "evechain-round-change-{}-{}-{}",
        std::process::id(),
        now_ms(),
        sequence
    ))
}

#[test]
fn proposer_schedule_is_deterministic_and_round_robin() {
    let (_genesis, _state, membership, _keys) = fixture();

    assert_eq!(
        proposer_for_round(&membership, 1).unwrap().signer_id,
        "signer_1"
    );
    assert_eq!(
        proposer_for_round(&membership, 2).unwrap().signer_id,
        "signer_2"
    );
    assert_eq!(
        proposer_for_round(&membership, 3).unwrap().signer_id,
        "signer_3"
    );
    assert_eq!(
        proposer_for_round(&membership, 4).unwrap().signer_id,
        "signer_4"
    );
    assert_eq!(
        proposer_for_round(&membership, 5).unwrap().signer_id,
        "signer_1"
    );
    assert!(proposer_for_round(&membership, 0).is_err());
}

#[test]
fn round_change_requires_supermajority_and_recovers_from_durable_supports() {
    let (_genesis, state, membership, keys) = fixture();
    let directory = temp_store_dir();
    let mut store = EquivocationStore::open(&directory).unwrap();
    let mut tracker = RoundChangeTracker::new(1);
    let proposal = RoundChangeTracker::round_change_proposal(&state, &membership, 2).unwrap();

    for (index, key) in keys.iter().take(2).enumerate() {
        let provider = key.to_signing_provider().unwrap();
        let support = sign_consensus_support_with_provider(
            &proposal,
            membership.get(&format!("signer_{}", index + 1)).unwrap(),
            &provider,
            true,
            SupportPhase::RoundChange,
            1_000 + index as u64,
        )
        .unwrap();
        let advanced = tracker
            .observe_support(
                &state,
                &membership,
                &mut store,
                support,
                1_000 + index as u64,
            )
            .unwrap();
        assert_eq!(
            advanced, None,
            "two of four signers must not advance the round"
        );
        assert_eq!(tracker.current_round(), 1);
    }

    let provider = keys[2].to_signing_provider().unwrap();
    let third_support = sign_consensus_support_with_provider(
        &proposal,
        membership.get("signer_3").unwrap(),
        &provider,
        true,
        SupportPhase::RoundChange,
        1_003,
    )
    .unwrap();
    assert_eq!(
        tracker
            .observe_support(&state, &membership, &mut store, third_support, 1_003,)
            .unwrap(),
        Some(2)
    );
    assert_eq!(tracker.current_round(), 2);
    assert_eq!(
        tracker.expected_proposer_signer_id(&membership).unwrap(),
        "signer_2"
    );

    let persisted = store.round_change_supports(
        &state.network_id,
        &state.genesis_commitment,
        state.height + 1,
    );
    assert_eq!(persisted.len(), 3);

    drop(store);
    let mut reopened = EquivocationStore::open(&directory).unwrap();
    let mut recovered = RoundChangeTracker::new(1);
    for support in reopened.round_change_supports(
        &state.network_id,
        &state.genesis_commitment,
        state.height + 1,
    ) {
        recovered
            .observe_support(&state, &membership, &mut reopened, support, 2_000)
            .unwrap();
    }
    assert_eq!(recovered.current_round(), 2);
    assert_eq!(
        recovered.expected_proposer_signer_id(&membership).unwrap(),
        "signer_2"
    );

    recovered.reset_for_next_height();
    assert_eq!(recovered.current_round(), 1);
    assert!(recovered.supports_for_round(2).is_empty());

    drop(reopened);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn round_change_rejects_supports_for_an_unrelated_phase() {
    let (_genesis, state, membership, keys) = fixture();
    let directory = temp_store_dir();
    let mut store = EquivocationStore::open(&directory).unwrap();
    let proposal = RoundChangeTracker::round_change_proposal(&state, &membership, 2).unwrap();
    let provider = keys[0].to_signing_provider().unwrap();
    let ordinary_support = sign_consensus_support_with_provider(
        &proposal,
        membership.get("signer_1").unwrap(),
        &provider,
        true,
        SupportPhase::Commit,
        3_000,
    )
    .unwrap();
    let mut tracker = RoundChangeTracker::new(1);
    assert!(tracker
        .observe_support(&state, &membership, &mut store, ordinary_support, 3_000,)
        .is_err());
    drop(store);
    fs::remove_dir_all(directory).unwrap();
}
