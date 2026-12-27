use evechain_core::contracts::{apply_create_contract, apply_execute_contract};
use evechain_core::engine::ProtocolEngine;
use evechain_core::ghost::inspect_ghost_entities;
use evechain_core::identity::{
    canonical_join_signing_bytes, JoinNetworkRequest, SignedScopeAuthorization,
};
use evechain_core::ledger::build_ledger_proof_report;
use evechain_core::loans::apply_execute_loan;
use evechain_core::replay::apply_event_to_state;
use evechain_core::snapshot::CertifiedCheckpoint;
use evechain_core::state::GenesisConfig;
use evechain_core::supply::verify_token_supply_conservation;
use evechain_core::token::{
    apply_adjust_non_transferable_dimensions, canonical_transfer_approval_bytes,
};
use evechain_core::wallet::canonical_wallet_pop_bytes;
use evechain_types::*;
use std::collections::BTreeMap;

fn fresh_test_nonce() -> u64 {
    let mut rng = rand_core::OsRng;
    loop {
        let nonce = rand_core::RngCore::next_u64(&mut rng);
        if nonce != 0 {
            return nonce;
        }
    }
}

fn sign_qc(prop: &ConsensusProposal, val_kp: &KeypairMaterial, ts: u64) -> QuorumCertificate {
    let mut support = ConsensusSupport {
        proposal_id: prop.proposal_id.clone(),
        proposal_digest: prop.proposal_digest.clone(),
        network_id: prop.network_id.clone(),
        genesis_commitment: prop.genesis_commitment.clone(),
        protocol_version: prop.protocol_version.clone(),
        height: prop.height,
        round: prop.round,
        epoch: prop.epoch,
        signer_set_hash: prop.signer_set_hash.clone(),
        consensus_parameters_hash: prop.consensus_parameters_hash.clone(),
        parent_commitment: prop.parent_commitment.clone(),
        pre_state_root: prop.pre_state_root.clone(),
        post_state_root: prop.post_state_root.clone(),
        operation_scope: prop.operation_scope.clone(),
        support_phase: SupportPhase::Commit,
        signer_id: "val_1".to_string(),
        signer_pubkey_hex: val_kp.public_key_hex.clone(),
        approve: true,
        timestamp_ms: ts,
        signature: String::new(),
    };
    support.signature = val_kp
        .sign(&support.canonical_signing_bytes().unwrap())
        .unwrap();
    let mut qc = QuorumCertificate {
        certificate_id: String::new(),
        proposal_id: prop.proposal_id.clone(),
        proposal_digest: prop.proposal_digest.clone(),
        network_id: prop.network_id.clone(),
        genesis_commitment: prop.genesis_commitment.clone(),
        protocol_version: prop.protocol_version.clone(),
        height: prop.height,
        round: prop.round,
        epoch: prop.epoch,
        signer_set_hash: prop.signer_set_hash.clone(),
        consensus_parameters_hash: prop.consensus_parameters_hash.clone(),
        parent_commitment: prop.parent_commitment.clone(),
        pre_state_root: prop.pre_state_root.clone(),
        post_state_root: prop.post_state_root.clone(),
        operation_scope: prop.operation_scope.clone(),
        support_phase: SupportPhase::Commit,
        ordered_event_ids: prop.ordered_event_ids(),
        event_hashes: prop.ordered_event_hashes(),
        total_weight: 100,
        approving_weight: 100,
        quorum_threshold_bps: DEFAULT_BFT_QUORUM_BPS,
        supports: vec![support],
        finalized_at_ms: ts,
    };
    qc.finalize_certificate_id().unwrap();
    qc
}

fn sign_envelope(
    actor: &KeypairMaterial,
    network_id: &str,
    nonce: u64,
    req_id: &str,
    ts: u64,
    op: &NetworkOperation,
) -> SignedRequestEnvelope {
    let payload_hash = blake3_hex(&canonical_json_bytes(op).unwrap());
    let mut env = SignedRequestEnvelope {
        actor_pubkey: actor.public_key_hex.clone(),
        network_id: network_id.to_string(),
        request_id: req_id.to_string(),
        nonce,
        timestamp_ms: ts,
        payload_hash,
        signature: String::new(),
    };
    let signing_bytes = SignedRequestEnvelope::canonical_signing_bytes(
        network_id,
        req_id,
        &actor.public_key_hex,
        nonce,
        ts,
        &env.payload_hash,
    )
    .unwrap();
    env.signature = actor.sign(&signing_bytes).unwrap();
    env
}

fn commit_operation(
    engine: &mut ProtocolEngine,
    signer: &KeypairMaterial,
    actor: &KeypairMaterial,
    nonce: &mut u64,
    timestamp_ms: &mut u64,
    request_prefix: &str,
    operation: NetworkOperation,
) -> String {
    let current_nonce = *nonce;
    let current_timestamp = *timestamp_ms;
    *nonce = current_nonce.checked_add(1).expect("test nonce overflow");
    *timestamp_ms = current_timestamp
        .checked_add(1)
        .expect("test timestamp overflow");

    let request_id = format!("{request_prefix}_{current_nonce}");
    let envelope = sign_envelope(
        actor,
        "vector-sandbox-invariants",
        current_nonce,
        &request_id,
        current_timestamp,
        &operation,
    );
    let staged = engine
        .stage_signed_operation(
            &envelope,
            &operation,
            "val_1",
            |bytes| signer.sign(bytes),
            current_timestamp,
        )
        .unwrap_or_else(|error| {
            panic!("signed test operation {request_id} ({operation:?}) should stage: {error:?}")
        });
    let certificate = sign_qc(&staged.proposal, signer, current_timestamp);
    engine
        .commit_proposal_with_qc(&staged.proposal, &certificate, current_timestamp)
        .expect("signed test operation should commit");
    staged
        .created_entities
        .first()
        .map(|entity| entity.id.clone())
        .unwrap_or_default()
}

fn setup_test_engine() -> (ProtocolEngine, KeypairMaterial, KeypairMaterial) {
    setup_test_engine_for_protocol(PROTOCOL_VERSION)
}

fn setup_test_engine_for_protocol(
    protocol_version: &str,
) -> (ProtocolEngine, KeypairMaterial, KeypairMaterial) {
    let val_kp = KeypairMaterial::generate("signer");
    let policy = DrainPolicy::new(
        ScopeDrainRate::ConfiguredBps(0),
        ScopeDrainRate::ConfiguredBps(10),
        ScopeDrainRate::ConfiguredBps(50),
        ScopeDrainRate::ConfiguredBps(200),
    )
    .unwrap();
    let mut genesis = GenesisConfig::for_profile(
        NetworkProfile::Sandbox,
        "vector-sandbox-invariants",
        "Invariant Test Network",
        vec![ConsensusSigner {
            signer_id: "val_1".to_string(),
            node_id: "nod_val_1".to_string(),
            signer_pubkey_hex: val_kp.public_key_hex.clone(),
            weight: 100,
            active: true,
            joined_epoch: 1,
        }],
    )
    .with_drain_policy(policy);
    genesis.protocol_version = protocol_version.to_string();
    let mut engine = ProtocolEngine::new(genesis);

    let owner_kp = KeypairMaterial::generate("owner");
    let node_kp = KeypairMaterial::generate("owner-node");
    let ch = engine.issue_challenge(100);
    let scopes = vec![
        ParticipationLevel::Network,
        ParticipationLevel::Space,
        ParticipationLevel::Region,
        ParticipationLevel::Wallet,
        ParticipationLevel::Token,
    ];
    let join_bytes = canonical_join_signing_bytes(
        &ch,
        &owner_kp.public_key_hex,
        &node_kp.public_key_hex,
        &scopes,
    )
    .unwrap();
    let mut auth = SignedScopeAuthorization {
        target_participant_pubkey: owner_kp.public_key_hex.clone(),
        grantor_pubkey: val_kp.public_key_hex.clone(),
        scopes: vec![
            ParticipationLevel::Space,
            ParticipationLevel::Region,
            ParticipationLevel::Wallet,
            ParticipationLevel::Token,
        ],
        target_id: None,
        expires_at_ms: None,
        authorization_basis: "genesis_signer_delegation".to_string(),
        signature: String::new(),
    };
    auth.signature = val_kp
        .sign(
            &auth
                .canonical_signing_bytes("vector-sandbox-invariants")
                .unwrap(),
        )
        .unwrap();

    let mut governance_auth = SignedScopeAuthorization {
        target_participant_pubkey: owner_kp.public_key_hex.clone(),
        grantor_pubkey: val_kp.public_key_hex.clone(),
        scopes: vec![ParticipationLevel::Network],
        target_id: None,
        expires_at_ms: None,
        authorization_basis: "genesis_governance".to_string(),
        signature: String::new(),
    };
    governance_auth.signature = val_kp
        .sign(
            &governance_auth
                .canonical_signing_bytes("vector-sandbox-invariants")
                .unwrap(),
        )
        .unwrap();

    let (_, _, prop, _) = engine
        .stage_participant_join(
            &JoinNetworkRequest {
                challenge_id: ch.challenge_id,
                participant_pubkey: owner_kp.public_key_hex.clone(),
                node_pubkey: node_kp.public_key_hex.clone(),
                display_name: "owner".to_string(),
                node_kind: NodeKind::FullNode,
                requested_scopes: scopes,
                advertised_addresses: vec![],
                participant_signature: owner_kp.sign(&join_bytes).unwrap(),
                node_signature: node_kp.sign(&join_bytes).unwrap(),
                challenge: None,
                scope_authorizations: vec![governance_auth, auth],
            },
            "val_1",
            |b| val_kp.sign(b),
            101,
        )
        .unwrap();
    let qc = sign_qc(&prop, &val_kp, 102);
    engine.commit_proposal_with_qc(&prop, &qc, 102).unwrap();
    (engine, val_kp, owner_kp)
}

#[test]
fn test_genesis_commitment_covers_all_consensus_critical_fields() {
    let v1 = KeypairMaterial::generate("v1");
    let v2 = KeypairMaterial::generate("v2");
    let base = GenesisConfig::for_profile(
        NetworkProfile::Beta,
        "vector-beta-1",
        "Vector Beta",
        vec![
            ConsensusSigner {
                signer_id: "val_1".to_string(),
                node_id: "nod_1".to_string(),
                signer_pubkey_hex: v1.public_key_hex.clone(),
                weight: 100,
                active: true,
                joined_epoch: 1,
            },
            ConsensusSigner {
                signer_id: "val_2".to_string(),
                node_id: "nod_2".to_string(),
                signer_pubkey_hex: v2.public_key_hex.clone(),
                weight: 100,
                active: true,
                joined_epoch: 1,
            },
        ],
    );
    let h_base = base.commitment_hash().unwrap();

    let mut diff_quorum = base.clone();
    diff_quorum.consensus_parameters.quorum_threshold_bps = 7_500;
    assert_ne!(diff_quorum.commitment_hash().unwrap(), h_base);

    let mut diff_fault = base.clone();
    diff_fault.consensus_parameters.signer_fault_assumption = "BFT_CUSTOM_QUORUM".to_string();
    assert_ne!(diff_fault.commitment_hash().unwrap(), h_base);

    let mut diff_weight = base.clone();
    diff_weight.initial_signers[0].weight = 200;
    assert_ne!(diff_weight.commitment_hash().unwrap(), h_base);

    let mut diff_drain = base.clone();
    diff_drain.drain_policy = DrainPolicy::new(
        ScopeDrainRate::ConfiguredBps(0),
        ScopeDrainRate::ConfiguredBps(10),
        ScopeDrainRate::ConfiguredBps(20),
        ScopeDrainRate::ConfiguredBps(50),
    )
    .unwrap();
    assert_ne!(diff_drain.commitment_hash().unwrap(), h_base);

    let mut diff_atlas = base.clone();
    diff_atlas.allow_bootstrap_atlas = !diff_atlas.allow_bootstrap_atlas;
    assert_ne!(diff_atlas.commitment_hash().unwrap(), h_base);

    let mut diff_epoch = base.clone();
    diff_epoch.genesis_epoch = 2;
    assert_ne!(diff_epoch.commitment_hash().unwrap(), h_base);
}

#[test]
fn test_3d_token_vector_transfer_only_and_cross_space_atomicity() {
    let (mut engine, val_kp, owner_kp) = setup_test_engine();
    let mut nonce = fresh_test_nonce();
    let mut ts = 201u64;

    let s1 = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateSpace {
            name: "SpaceA".to_string(),
            visibility: "public".to_string(),
            ghost: false,
        },
    );
    let s2 = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateSpace {
            name: "SpaceB".to_string(),
            visibility: "public".to_string(),
            ghost: false,
        },
    );
    let r1 = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateRegion {
            space_id: s1,
            name: "RegA".to_string(),
            prefix: Some("REGA".to_string()),
            title: None,
            visibility: "public".to_string(),
            section: 1,
            ghost: false,
        },
    );
    let r2 = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateRegion {
            space_id: s2,
            name: "RegB".to_string(),
            prefix: Some("REGB".to_string()),
            title: None,
            visibility: "public".to_string(),
            section: 1,
            ghost: false,
        },
    );
    let w1 = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateWallet {
            region_id: r1,
            name: "WA".to_string(),
            ghost: false,
            approval_threshold: None,
        },
    );
    let w2 = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateWallet {
            region_id: r2,
            name: "WB".to_string(),
            ghost: false,
            approval_threshold: None,
        },
    );
    let tok = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateToken {
            wallet_id: w1.clone(),
            name: "Cross Token".to_string(),
            symbol: "XTOK".to_string(),
            initial_supply: 50_000,
            max_supply: 50_000,
            unlimited_supply: false,
            initial_compute: 0,
            auth_ratio_au: 777,
            energy: 42,
            drain_bps: 0,
            purpose: "test".to_string(),
            external_monetary_value: "None".to_string(),
            ghost: false,
        },
    );

    // Cross-Space transfer has a 200 bps drain: 980 is net transfer credit.
    // Creator-pool remainders go to the lexicographically first wallet ID;
    // 6 units remain reserved after the creator rewards are distributed.
    let remainder_belongs_to_source = w1.as_str() < w2.as_str();
    let expected_source_balance = if remainder_belongs_to_source {
        49_010
    } else {
        49_007
    };
    let expected_destination_balance = if remainder_belongs_to_source {
        984
    } else {
        987
    };
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::TransferToken {
            token_id: tok.clone(),
            from_wallet_id: w1.clone(),
            to_wallet_id: w2.clone(),
            amount: 1_000,
            cosignatures: vec![],
        },
    );

    let bal_from = engine.state.get_balance(&tok, &w1).unwrap();
    let bal_to = engine.state.get_balance(&tok, &w2).unwrap();
    assert_eq!(bal_from.vector.token, expected_source_balance);
    assert_eq!(bal_from.vector.auth_ratio_au, 777);
    assert_eq!(bal_from.vector.energy, 42);
    assert_eq!(bal_to.vector.token, expected_destination_balance);
    assert_eq!(bal_to.vector.auth_ratio_au, 0);
    assert_eq!(bal_to.vector.energy, 0);
    assert!(verify_token_supply_conservation(&engine.state, &tok).unwrap());

    // Direct TokenVector invariant check rejects modifying au/energy during transfer
    let tampered = TokenVector::new(980, 1, 0);
    assert!(TokenVector::verify_transfer_invariant(
        &TokenVector::new(50_000, 777, 42),
        &bal_from.vector,
        &TokenVector::zero(),
        &tampered,
    )
    .is_err());

    // Failed cross-space transfer leaves debit AND credit untouched (atomic)
    let over_transfer = NetworkOperation::TransferToken {
        token_id: tok.clone(),
        from_wallet_id: w1.clone(),
        to_wallet_id: w2.clone(),
        amount: 99_999,
        cosignatures: vec![],
    };
    let bad_env = sign_envelope(
        &owner_kp,
        "vector-sandbox-invariants",
        9,
        "req_over",
        209,
        &over_transfer,
    );
    assert!(engine
        .stage_signed_operation(&bad_env, &over_transfer, "val_1", |b| val_kp.sign(b), 209)
        .is_err());
    assert_eq!(
        engine.state.get_balance(&tok, &w1).unwrap().vector.token,
        expected_source_balance
    );
    assert_eq!(
        engine.state.get_balance(&tok, &w2).unwrap().vector.token,
        expected_destination_balance
    );

    // Replay equivalence & entity reconstruction verify deterministically
    let replay = engine.verify_replay().unwrap();
    assert!(replay.valid);
    let rec = engine.reconstruct_entity("token", &tok).unwrap();
    assert!(rec.verified);
}

#[test]
fn test_wallet_pop_replay_expiry_revocation_multisig_and_ghost_isolation() {
    let (mut engine, val_kp, owner_kp) = setup_test_engine();
    let mut nonce = fresh_test_nonce();
    let mut ts = 500u64;

    let s = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateSpace {
            name: "AuthSpace".to_string(),
            visibility: "public".to_string(),
            ghost: false,
        },
    );
    let r = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateRegion {
            space_id: s,
            name: "AuthRegion".to_string(),
            prefix: Some("AUT".to_string()),
            title: None,
            visibility: "public".to_string(),
            section: 1,
            ghost: false,
        },
    );
    // Multisig wallet requiring 2 approvals
    let w_ms = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateWallet {
            region_id: r.clone(),
            name: "Multisig".to_string(),
            ghost: false,
            approval_threshold: Some(2),
        },
    );
    let w_dst = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateWallet {
            region_id: r,
            name: "Dest".to_string(),
            ghost: false,
            approval_threshold: Some(1),
        },
    );
    let tok = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateToken {
            wallet_id: w_dst.clone(),
            name: "SecToken".to_string(),
            symbol: "SEC".to_string(),
            initial_supply: 10_000,
            max_supply: 10_000,
            unlimited_supply: false,
            initial_compute: 0,
            auth_ratio_au: 500,
            energy: 10,
            drain_bps: 0,
            purpose: "sec".to_string(),
            external_monetary_value: "None".to_string(),
            ghost: false,
        },
    );
    // CreateToken does not carry wallet cosignatures. Issue from the
    // single-approval issuer wallet, then fund the multisig holder normally.
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::TransferToken {
            token_id: tok.clone(),
            from_wallet_id: w_dst.clone(),
            to_wallet_id: w_ms.clone(),
            amount: 9_000,
            cosignatures: vec![],
        },
    );

    // Authorize limited signer with PoP, max_amount_per_op=100, expiry=2_000, allowed_token=[tok]
    let signer_kp = KeypairMaterial::generate("signer");
    let pop_nonce = format!("wallet-pop-{nonce}");
    let pop_bytes = canonical_wallet_pop_bytes(
        "vector-sandbox-invariants",
        &w_ms,
        &derive_participant_id(&owner_kp.public_key_hex),
        &signer_kp.public_key_hex,
        "wallet_key_authorization",
        &pop_nonce,
        Some(2_000),
        PROTOCOL_VERSION,
    )
    .unwrap();
    let pop_sig = signer_kp.sign(&pop_bytes).unwrap();
    let auth_op = NetworkOperation::AuthorizeWalletKey {
        wallet_id: w_ms.clone(),
        authorized_pubkey: signer_kp.public_key_hex.clone(),
        role: "signer".to_string(),
        permissions: vec!["send".to_string()],
        allowed_token_ids: vec![tok.clone()],
        max_amount_per_op: Some(100),
        expires_at_ms: Some(2_000),
        pop_nonce: Some(pop_nonce.clone()),
        pop_signature: Some(pop_sig.clone()),
        participant_identity: Some(derive_participant_id(&owner_kp.public_key_hex)),
    };
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        auth_op.clone(),
    );

    // Reusing same PoP nonce MUST fail
    let env_dup = sign_envelope(
        &owner_kp,
        "vector-sandbox-invariants",
        nonce,
        "req_pop_dup",
        ts,
        &auth_op,
    );
    assert!(engine
        .stage_signed_operation(&env_dup, &auth_op, "val_1", |b| val_kp.sign(b), ts)
        .is_err());

    // Transfer without 2nd cosigner fails multisig threshold
    let xfer_small = NetworkOperation::TransferToken {
        token_id: tok.clone(),
        from_wallet_id: w_ms.clone(),
        to_wallet_id: w_dst.clone(),
        amount: 50,
        cosignatures: vec![],
    };
    let env_no_cosig = sign_envelope(
        &owner_kp,
        "vector-sandbox-invariants",
        nonce,
        "req_no_cosig",
        ts,
        &xfer_small,
    );
    assert!(engine
        .stage_signed_operation(&env_no_cosig, &xfer_small, "val_1", |b| val_kp.sign(b), ts)
        .is_err());

    // Cosign with signer_kp -> succeeds when within limit and expiry.
    // The issuer retains a small base-unit remainder after funding the multisig;
    // assert the signed transfer's delta rather than assuming a zero starting balance.
    let destination_before_first_cosigned_transfer =
        engine.state.get_balance(&tok, &w_dst).unwrap().vector.token;
    let approval_bytes = canonical_transfer_approval_bytes(
        "vector-sandbox-invariants",
        PROTOCOL_VERSION,
        &tok,
        &w_ms,
        &w_dst,
        50,
    )
    .unwrap();
    let cosig_hex = signer_kp.sign(&approval_bytes).unwrap();
    let xfer_cosigned = NetworkOperation::TransferToken {
        token_id: tok.clone(),
        from_wallet_id: w_ms.clone(),
        to_wallet_id: w_dst.clone(),
        amount: 50,
        cosignatures: vec![(signer_kp.public_key_hex.clone(), cosig_hex.clone())],
    };
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        xfer_cosigned.clone(),
    );
    assert_eq!(
        engine.state.get_balance(&tok, &w_dst).unwrap().vector.token,
        destination_before_first_cosigned_transfer + 50
    );

    // Give the borrower a distinct, approved 100-unit transfer so the
    // later 100-unit collateral position is fully funded.
    let destination_before_additional_transfer =
        engine.state.get_balance(&tok, &w_dst).unwrap().vector.token;
    let additional_approval_bytes = canonical_transfer_approval_bytes(
        "vector-sandbox-invariants",
        PROTOCOL_VERSION,
        &tok,
        &w_ms,
        &w_dst,
        100,
    )
    .unwrap();
    let additional_cosig = signer_kp.sign(&additional_approval_bytes).unwrap();
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::TransferToken {
            token_id: tok.clone(),
            from_wallet_id: w_ms.clone(),
            to_wallet_id: w_dst.clone(),
            amount: 100,
            cosignatures: vec![(signer_kp.public_key_hex.clone(), additional_cosig)],
        },
    );
    assert_eq!(
        engine.state.get_balance(&tok, &w_dst).unwrap().vector.token,
        destination_before_additional_transfer + 100
    );

    // Same cosigner AFTER expiry (ts=2_500 >= 2_000) MUST fail
    let env_exp = sign_envelope(
        &owner_kp,
        "vector-sandbox-invariants",
        nonce,
        "req_expired_cosig",
        2_500,
        &xfer_cosigned,
    );
    assert!(engine
        .stage_signed_operation(&env_exp, &xfer_cosigned, "val_1", |b| val_kp.sign(b), 2_500)
        .is_err());

    // Cosign exceeding max_amount_per_op (101 > 100) MUST fail before expiry too
    let ab_over = canonical_transfer_approval_bytes(
        "vector-sandbox-invariants",
        PROTOCOL_VERSION,
        &tok,
        &w_ms,
        &w_dst,
        101,
    )
    .unwrap();
    let xfer_over_lim = NetworkOperation::TransferToken {
        token_id: tok.clone(),
        from_wallet_id: w_ms.clone(),
        to_wallet_id: w_dst.clone(),
        amount: 101,
        cosignatures: vec![(
            signer_kp.public_key_hex.clone(),
            signer_kp.sign(&ab_over).unwrap(),
        )],
    };
    let env_lim = sign_envelope(
        &owner_kp,
        "vector-sandbox-invariants",
        nonce,
        "req_over_lim",
        600,
        &xfer_over_lim,
    );
    assert!(engine
        .stage_signed_operation(&env_lim, &xfer_over_lim, "val_1", |b| val_kp.sign(b), 600)
        .is_err());

    // Revoking signer key blocks further cosigning
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::RevokeWalletKey {
            wallet_id: w_ms.clone(),
            target_pubkey: signer_kp.public_key_hex.clone(),
        },
    );
    let env_rev = sign_envelope(
        &owner_kp,
        "vector-sandbox-invariants",
        nonce,
        "req_revoked",
        601,
        &xfer_cosigned,
    );
    assert!(engine
        .stage_signed_operation(&env_rev, &xfer_cosigned, "val_1", |b| val_kp.sign(b), 601)
        .is_err());

    // Unjoined actor cannot create a Ghost Space or Entity
    let outsider = KeypairMaterial::generate("outsider");
    let ghost_op = NetworkOperation::CreateSpace {
        name: "GhostRogue".to_string(),
        visibility: "private".to_string(),
        ghost: true,
    };
    let env_ghost = sign_envelope(
        &outsider,
        "vector-sandbox-invariants",
        1,
        "req_ghost_outsider",
        602,
        &ghost_op,
    );
    assert!(engine
        .stage_signed_operation(&env_ghost, &ghost_op, "val_1", |b| val_kp.sign(b), 602)
        .is_err());

    // ExecuteLoan has no wallet-cosignature field. Use a dedicated
    // single-approval lender for the maturity tests instead of bypassing
    // the multisig requirement on w_ms.
    let loan_region_id = engine.state.wallets.get(&w_dst).unwrap().region_id.clone();
    let w_loan = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateWallet {
            region_id: loan_region_id,
            name: "LoanLender".to_string(),
            ghost: false,
            approval_threshold: Some(1),
        },
    );
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::TransferToken {
            token_id: tok.clone(),
            from_wallet_id: w_dst.clone(),
            to_wallet_id: w_loan.clone(),
            amount: 300,
            cosignatures: vec![],
        },
    );

    // A loan that has already matured cannot be funded retroactively.
    let expired_loan_id = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateLoan {
            name: "ExpiredUnfundedLoan".to_string(),
            token_id: tok.clone(),
            lender_wallet_id: w_ms.clone(),
            borrower_wallet_id: w_dst.clone(),
            principal: 50,
            collateral: 50,
            interest_bps: 0,
            maturity_at_ms: Some(650),
        },
    );
    assert!(apply_execute_loan(
        &mut engine.state,
        &expired_loan_id,
        "fund",
        50,
        &owner_kp.public_key_hex,
        650,
    )
    .is_err());
    assert_eq!(
        engine.state.loans.get(&expired_loan_id).unwrap().status,
        LoanStatus::Created
    );
    let (cancelled, _) = apply_execute_loan(
        &mut engine.state,
        &expired_loan_id,
        "cancel",
        0,
        &owner_kp.public_key_hex,
        651,
    )
    .unwrap();
    assert_eq!(cancelled.status, LoanStatus::Cancelled);
    assert_eq!(cancelled.collateral_locked, 0);
    assert!(verify_token_supply_conservation(&engine.state, &tok).unwrap());

    // Loan collateral maturity enforcement
    let loan_id = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "req",
        NetworkOperation::CreateLoan {
            name: "TimedLoan".to_string(),
            token_id: tok.clone(),
            lender_wallet_id: w_loan.clone(),
            borrower_wallet_id: w_dst.clone(),
            principal: 100,
            collateral: 100,
            interest_bps: 500,
            maturity_at_ms: Some(10_000),
        },
    );
    apply_execute_loan(
        &mut engine.state,
        &loan_id,
        "fund",
        100,
        &owner_kp.public_key_hex,
        700,
    )
    .unwrap();
    // Further facility draws stop at maturity, even while the loan remains Active.
    assert!(apply_execute_loan(
        &mut engine.state,
        &loan_id,
        "draw",
        10,
        &owner_kp.public_key_hex,
        10_000
    )
    .is_err());
    // Liquidation requires the explicit default transition, both before and at maturity.
    assert!(apply_execute_loan(
        &mut engine.state,
        &loan_id,
        "liquidate",
        0,
        &owner_kp.public_key_hex,
        9_999
    )
    .is_err());
    assert!(apply_execute_loan(
        &mut engine.state,
        &loan_id,
        "liquidate",
        0,
        &owner_kp.public_key_hex,
        10_000
    )
    .is_err());
    apply_execute_loan(
        &mut engine.state,
        &loan_id,
        "default",
        0,
        &owner_kp.public_key_hex,
        10_000,
    )
    .unwrap();
    let (liq_loan, _) = apply_execute_loan(
        &mut engine.state,
        &loan_id,
        "liquidate",
        0,
        &owner_kp.public_key_hex,
        10_001,
    )
    .unwrap();
    assert_eq!(liq_loan.status, LoanStatus::Liquidated);
    assert_eq!(liq_loan.collateral_locked, 0);
    assert!(verify_token_supply_conservation(&engine.state, &tok).unwrap());
}

#[test]
fn test_signer_cannot_bypass_app_authorization_or_mutate_token_dimensions() {
    let (mut engine, val_kp, owner_kp) = setup_test_engine();
    let mut nonce = fresh_test_nonce();
    let mut ts = 1_000u64;

    let s = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "vreq",
        NetworkOperation::CreateSpace {
            name: "AuthIsoSpace".to_string(),
            visibility: "public".to_string(),
            ghost: false,
        },
    );
    let r = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "vreq",
        NetworkOperation::CreateRegion {
            space_id: s.clone(),
            name: "AuthIsoRegion".to_string(),
            prefix: Some("ISO".to_string()),
            title: None,
            visibility: "public".to_string(),
            section: 1,
            ghost: false,
        },
    );
    // Policy-derived initial_region_auth_ratio_bps defaults to 0 (never hardcoded 1_000)
    assert_eq!(engine.state.regions.get(&r).unwrap().auth_ratio_bps, 0);

    let w = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "vreq",
        NetworkOperation::CreateWallet {
            region_id: r,
            name: "OwnerVault".to_string(),
            ghost: false,
            approval_threshold: None,
        },
    );
    let tok = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "vreq",
        NetworkOperation::CreateToken {
            wallet_id: w.clone(),
            name: "IsoToken".to_string(),
            symbol: "ISOT".to_string(),
            initial_supply: 5_000,
            max_supply: 5_000,
            unlimited_supply: false,
            initial_compute: 0,
            auth_ratio_au: 200,
            energy: 10,
            drain_bps: 0,
            purpose: "isolation".to_string(),
            external_monetary_value: "None".to_string(),
            ghost: false,
        },
    );

    // Signer is NOT token authority and MUST be rejected adjusting dimensions
    let dim_err = apply_adjust_non_transferable_dimensions(
        &mut engine.state,
        &tok,
        &w,
        Some(9_999),
        None,
        "signer override attempt",
        &val_kp.public_key_hex,
        1_100,
    )
    .unwrap_err();
    assert!(matches!(dim_err, EvechainError::Authorization(_)));

    // Signer cannot create entities in owner's space without explicit participant Space scope
    let unauth_region = NetworkOperation::CreateRegion {
        space_id: s,
        name: "SignerInjected".to_string(),
        prefix: Some("VI".to_string()),
        title: None,
        visibility: "public".to_string(),
        section: 2,
        ghost: false,
    };
    let env_val = sign_envelope(
        &val_kp,
        "vector-sandbox-invariants",
        1,
        "req_val_bypass",
        1_101,
        &unauth_region,
    );
    assert!(engine
        .stage_signed_operation(&env_val, &unauth_region, "val_1", |b| val_kp.sign(b), 1_101)
        .is_err());
}

#[test]
fn test_contract_state_and_escrow_execution_and_loan_draw_maturity_guards() {
    let (mut engine, val_kp, owner_kp) = setup_test_engine();
    let mut nonce = fresh_test_nonce();
    let mut ts = 2_000u64;

    let s = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::CreateSpace {
            name: "ExecSpace".to_string(),
            visibility: "public".to_string(),
            ghost: false,
        },
    );
    let r = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::CreateRegion {
            space_id: s,
            name: "ExecReg".to_string(),
            prefix: Some("EXR".to_string()),
            title: None,
            visibility: "public".to_string(),
            section: 1,
            ghost: false,
        },
    );
    let w_a = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::CreateWallet {
            region_id: r.clone(),
            name: "LenderW".to_string(),
            ghost: false,
            approval_threshold: None,
        },
    );
    let w_b = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::CreateWallet {
            region_id: r.clone(),
            name: "BorrowerW".to_string(),
            ghost: false,
            approval_threshold: None,
        },
    );
    let tok = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::CreateToken {
            wallet_id: w_a.clone(),
            name: "ExecToken".to_string(),
            symbol: "EXEC".to_string(),
            initial_supply: 20_000,
            max_supply: 20_000,
            unlimited_supply: false,
            initial_compute: 0,
            auth_ratio_au: 400,
            energy: 25,
            drain_bps: 0,
            purpose: "contracts".to_string(),
            external_monetary_value: "None".to_string(),
            ghost: false,
        },
    );
    // Register an extensible compute dimension and issue resource units.
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::VectorEconomy {
            action: Box::new(VectorEconomyAction::RegisterDimension {
                dimension_id: "compute".to_string(),
                kind: ResourceDimensionKind::Compute,
                issuer_wallet_id: w_a.clone(),
                max_supply: 10_000,
                unit_value_base: 2,
                transferable: true,
            }),
        },
    );
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::VectorEconomy {
            action: Box::new(VectorEconomyAction::IssueResource {
                dimension_id: "compute".to_string(),
                to_wallet_id: w_a.clone(),
                amount: 1_000,
            }),
        },
    );
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::VectorEconomy {
            action: Box::new(VectorEconomyAction::RegisterDimension {
                dimension_id: "energy".to_string(),
                kind: ResourceDimensionKind::Energy,
                issuer_wallet_id: w_a.clone(),
                max_supply: 10_000,
                unit_value_base: 1,
                transferable: true,
            }),
        },
    );
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::VectorEconomy {
            action: Box::new(VectorEconomyAction::IssueResource {
                dimension_id: "energy".to_string(),
                to_wallet_id: w_a.clone(),
                amount: 1_000,
            }),
        },
    );
    // Automatic loan flow-capture and explicit repayment are real Token
    // movements, so the borrower wallet must also fund their transport Energy.
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::VectorEconomy {
            action: Box::new(VectorEconomyAction::IssueResource {
                dimension_id: "energy".to_string(),
                to_wallet_id: w_b.clone(),
                amount: 1_000,
            }),
        },
    );

    let economic_contract = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::CreateContract {
            name: "VectorEconomyController".to_string(),
            region_id: None,
            rules: serde_json::json!({}),
            actions: vec![serde_json::json!({ "name": "vector_economy" })],
        },
    );
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::ExecuteContract {
            contract_id: economic_contract,
            action: "vector_economy".to_string(),
            args: serde_json::json!({
                "compute_payer_wallet_id": w_a.clone(),
                "economic_action": {
                    "action": "CREATE_STAKE",
                    "payload": {
                        "stake_id": "contract_stake",
                        "wallet_id": w_a,
                        "asset": { "kind": "RESOURCE", "id": "compute" },
                        "amount": 100,
                        "risk_class": "SAFE",
                        "lock_duration_ms": 10_000
                    }
                }
            }),
        },
    );
    assert_eq!(
        engine.state.stakes.get("contract_stake").unwrap().amount,
        100
    );
    let compute_after_execution = engine
        .state
        .resource_balances
        .get(&w_a)
        .unwrap()
        .vector
        .get("compute");
    assert!(compute_after_execution < 900);
    assert!(
        engine
            .state
            .resource_dimensions
            .get("compute")
            .unwrap()
            .total_consumed
            > 0
    );
    assert!(
        evechain_core::economy::verify_resource_supply_conservation(&engine.state, "compute")
            .unwrap()
    );
    assert_eq!(
        engine
            .state
            .resource_balances
            .get(&w_a)
            .unwrap()
            .vector
            .get("energy"),
        1_000,
        "Compute-backed contract execution must not consume Energy reserved for Token transport"
    );

    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::TransferToken {
            token_id: tok.clone(),
            from_wallet_id: w_a.clone(),
            to_wallet_id: w_b.clone(),
            amount: 2_000,
            cosignatures: vec![],
        },
    );
    assert_eq!(
        engine
            .state
            .resource_balances
            .get(&w_a)
            .unwrap()
            .vector
            .get("energy"),
        999
    );
    assert_eq!(
        engine
            .state
            .resource_dimensions
            .get("energy")
            .unwrap()
            .total_consumed,
        1
    );
    assert!(
        evechain_core::economy::verify_resource_supply_conservation(&engine.state, "energy")
            .unwrap()
    );

    // Reject nondeterministic rules on contract creation
    let mut bad_rules = BTreeMap::new();
    bad_rules.insert(
        "http_call".to_string(),
        serde_json::json!("https://example.com"),
    );
    assert!(apply_create_contract(
        &mut engine.state,
        "BadContract",
        Some(&r),
        bad_rules,
        vec![],
        &owner_kp.public_key_hex,
        2_050,
    )
    .is_err());

    // Create deterministic escrow contract + execute deposit & payout
    let mut rules = BTreeMap::new();
    rules.insert("token".to_string(), serde_json::json!(tok.clone()));
    rules.insert("max_amount_per_op".to_string(), serde_json::json!(5_000));
    rules.insert(
        "initial_state".to_string(),
        serde_json::json!({ "counter": "0" }),
    );
    let contract_id = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::CreateContract {
            name: "EscrowVault".to_string(),
            region_id: Some(r),
            rules: serde_json::Value::Object(rules.into_iter().collect()),
            actions: vec![
                serde_json::json!({ "name": "deposit" }),
                serde_json::json!({ "name": "release" }),
                serde_json::json!({ "name": "increment" }),
            ],
        },
    );

    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::ExecuteContract {
            contract_id: contract_id.clone(),
            action: "deposit".to_string(),
            args: serde_json::json!({ "compute_payer_wallet_id": w_a.clone(), "token": tok.clone(), "from_wallet": w_a.clone(), "amount": 1_500 }),
        },
    );
    assert_eq!(
        engine
            .state
            .contracts
            .get(&contract_id)
            .unwrap()
            .escrow_balances
            .get(&tok)
            .copied(),
        Some(1_500)
    );
    assert_eq!(
        engine
            .state
            .resource_balances
            .get(&w_a)
            .unwrap()
            .vector
            .get("energy"),
        999,
        "contract escrow deposit must not consume transport Energy"
    );

    // Excessive release fails atomically leaving escrow & wallet balances intact
    assert!(apply_execute_contract(
        &mut engine.state,
        &contract_id,
        "release",
        serde_json::json!({ "compute_payer_wallet_id": w_a.clone(), "token": tok.clone(), "to_wallet": w_b.clone(), "amount": 9_999 }),
        &owner_kp.public_key_hex,
        2_060,
    )
    .is_err());
    assert_eq!(
        engine
            .state
            .contracts
            .get(&contract_id)
            .unwrap()
            .escrow_balances
            .get(&tok)
            .copied(),
        Some(1_500)
    );

    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::ExecuteContract {
            contract_id: contract_id.clone(),
            action: "release".to_string(),
            args: serde_json::json!({ "compute_payer_wallet_id": w_a.clone(), "token": tok.clone(), "to_wallet": w_b.clone(), "amount": 500 }),
        },
    );
    assert_eq!(
        engine
            .state
            .resource_balances
            .get(&w_a)
            .unwrap()
            .vector
            .get("energy"),
        999,
        "contract escrow release must not consume transport Energy"
    );
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::ExecuteContract {
            contract_id: contract_id.clone(),
            action: "increment".to_string(),
            args: serde_json::json!({ "compute_payer_wallet_id": w_a.clone(), "key": "counter", "delta": 3 }),
        },
    );
    assert_eq!(
        engine
            .state
            .contracts
            .get(&contract_id)
            .unwrap()
            .state_data
            .get("counter")
            .unwrap(),
        "3"
    );
    assert_eq!(
        engine
            .state
            .contracts
            .get(&contract_id)
            .unwrap()
            .escrow_balances
            .get(&tok)
            .copied(),
        Some(1_000)
    );
    assert!(verify_token_supply_conservation(&engine.state, &tok).unwrap());
    assert_eq!(
        engine
            .state
            .resource_balances
            .get(&w_a)
            .unwrap()
            .vector
            .get("energy"),
        999,
        "Compute-only contract action must not consume transport Energy"
    );

    // Closing a contract must not wrap the sum of its escrow records.
    let mut overflow_contract_state = engine.state.clone();
    let (mut overflow_contract, _) = apply_create_contract(
        &mut overflow_contract_state,
        "EscrowOverflowClose",
        None,
        BTreeMap::new(),
        vec![serde_json::json!({ "name": "close" })],
        &owner_kp.public_key_hex,
        2_064,
    )
    .unwrap();
    overflow_contract
        .escrow_balances
        .insert("token-a".to_string(), u128::MAX);
    overflow_contract
        .escrow_balances
        .insert("token-b".to_string(), 1);
    overflow_contract_state.contracts.insert(
        overflow_contract.contract_id.clone(),
        overflow_contract.clone(),
    );
    let overflow_state_before = overflow_contract_state.clone();
    assert!(matches!(
        apply_execute_contract(
            &mut overflow_contract_state,
            &overflow_contract.contract_id,
            "close",
            serde_json::json!({ "compute_payer_wallet_id": w_a.clone() }),
            &owner_kp.public_key_hex,
            2_065,
        ),
        Err(EvechainError::Validation(_))
    ));
    assert_eq!(overflow_contract_state, overflow_state_before);

    // A contract requiring AuthRatio cannot bypass the gate by omitting its Region.
    let mut no_region_rules = BTreeMap::new();
    no_region_rules.insert("min_auth_ratio_bps".to_string(), serde_json::json!(5_000));
    let mut contract_probe_state = engine.state.clone();
    let (ungated_contract, _) = apply_create_contract(
        &mut contract_probe_state,
        "UngatedAuthRatioContract",
        None,
        no_region_rules,
        vec![serde_json::json!({ "name": "increment" })],
        &owner_kp.public_key_hex,
        2_065,
    )
    .unwrap();
    assert!(apply_execute_contract(
        &mut contract_probe_state,
        &ungated_contract.contract_id,
        "increment",
        serde_json::json!({ "compute_payer_wallet_id": w_a.clone(), "key": "counter", "delta": 1 }),
        &owner_kp.public_key_hex,
        2_066,
    )
    .is_err());
    assert_eq!(
        contract_probe_state
            .contracts
            .get(&ungated_contract.contract_id)
            .unwrap()
            .execution_count,
        0,
    );

    // Loan with missing maturity CANNOT liquidate unless defaulted, and partial draw <= principal
    assert_eq!(
        engine
            .state
            .resource_balances
            .get(&w_a)
            .unwrap()
            .vector
            .get("energy"),
        999,
        "loan collateral escrow movement must not consume transport Energy"
    );
    let no_mat_loan = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::CreateLoan {
            name: "NoMatLoan".to_string(),
            token_id: tok.clone(),
            lender_wallet_id: w_a.clone(),
            borrower_wallet_id: w_b.clone(),
            principal: 1_000,
            collateral: 1_000,
            interest_bps: 1000,
            maturity_at_ms: None,
        },
    );
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::ExecuteLoan {
            loan_id: no_mat_loan.clone(),
            action: "draw".to_string(),
            amount: 400,
        },
    );
    assert_eq!(
        engine
            .state
            .loans
            .get(&no_mat_loan)
            .unwrap()
            .disbursed_amount,
        400
    );
    assert_eq!(
        engine
            .state
            .resource_balances
            .get(&w_a)
            .unwrap()
            .vector
            .get("energy"),
        998,
        "the one same-region protocol loan draw should consume exactly one Energy unit"
    );
    // Drawing more than remaining facility (600) MUST fail
    assert!(apply_execute_loan(
        &mut engine.state,
        &no_mat_loan,
        "draw",
        700,
        &owner_kp.public_key_hex,
        2_070
    )
    .is_err());
    // Liquidation without maturity MUST fail
    assert!(apply_execute_loan(
        &mut engine.state,
        &no_mat_loan,
        "liquidate",
        0,
        &owner_kp.public_key_hex,
        2_071
    )
    .is_err());
    assert_eq!(
        engine
            .state
            .resource_balances
            .get(&w_a)
            .unwrap()
            .vector
            .get("energy"),
        998,
        "failed draw/liquidation probes must leave Energy untouched"
    );
    // A new incoming transfer captures 10% of its net amount for the active loan.
    // The same-region drain is 10 bps, so 1,000 sent yields 999 and captures 99.
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::TransferToken {
            token_id: tok.clone(),
            from_wallet_id: w_a.clone(),
            to_wallet_id: w_b.clone(),
            amount: 1_000,
            cosignatures: vec![],
        },
    );
    let captured = engine.state.loans.get(&no_mat_loan).unwrap();
    assert_eq!(captured.repaid_amount, 99);
    assert_eq!(
        engine
            .state
            .resource_balances
            .get(&w_b)
            .unwrap()
            .vector
            .get("energy"),
        999,
        "automatic flow-capture repayment must charge the borrower's transport Energy"
    );
    assert_eq!(captured.repayment_history.len(), 1);
    let obligation = engine.state.loan_obligations.get(&no_mat_loan).unwrap();
    assert_eq!(obligation.outstanding_amount, 341);
    assert_eq!(obligation.holdings.get(&w_b), Some(&301));
    assert_eq!(obligation.unbacked_amount, 40);

    // The manual repayment settles the remaining 341 and releases collateral.
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "creq",
        NetworkOperation::ExecuteLoan {
            loan_id: no_mat_loan.clone(),
            action: "repay".to_string(),
            amount: 341,
        },
    );
    let settled = engine.state.loans.get(&no_mat_loan).unwrap();
    assert_eq!(settled.status, LoanStatus::Repaid);
    assert_eq!(settled.collateral_locked, 0);
    assert_eq!(settled.repayment_history.len(), 2);
    assert_eq!(
        engine
            .state
            .resource_balances
            .get(&w_b)
            .unwrap()
            .vector
            .get("energy"),
        998,
        "explicit loan repayment must charge the borrower's transport Energy"
    );
    let settled_obligation = engine.state.loan_obligations.get(&no_mat_loan).unwrap();
    assert_eq!(settled_obligation.outstanding_amount, 0);
    assert_eq!(settled_obligation.status, LoanObligationStatus::Repaid);
    assert!(settled_obligation.holdings.is_empty());
    let event_trace: Vec<_> = engine
        .state
        .events
        .iter()
        .enumerate()
        .map(|(index, event)| {
            (
                index,
                event.sequence,
                event.operation.as_str(),
                event.entity_id.as_str(),
            )
        })
        .collect();
    let replay = engine.verify_replay().unwrap_or_else(|error| {
        panic!("ledger replay failed: {error}; event trace: {event_trace:?}")
    });
    assert!(replay.valid);

    // Proof report includes hierarchical commitments & ghost inspection
    let report = build_ledger_proof_report(&engine.state).unwrap();
    assert!(!report.hierarchy_commitments.network_commitment.is_empty());
    assert!(report
        .hierarchy_commitments
        .token_commitments
        .contains_key(&tok));
    let ghost_info = inspect_ghost_entities(&engine.state).unwrap();
    assert_eq!(ghost_info.total_ghost_entities, 0);

    // Replay rejects tampered unknown event operations fail-closed
    let mut bad_ev = engine.state.events.last().unwrap().clone();
    bad_ev.operation = "UNKNOWN_ROGUE_OP".to_string();
    let mut cloned_state = engine.state.clone();
    assert!(apply_event_to_state(&mut cloned_state, &bad_ev).is_err());
}

#[test]
fn test_full_token_vector_transfer_moves_auth_ratio_and_energy_with_replay() {
    let (mut engine, val_kp, owner_kp) = setup_test_engine();
    let mut nonce = fresh_test_nonce();
    let mut ts = 1_000u64;

    let space = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "vector_xfer",
        NetworkOperation::CreateSpace {
            name: "VectorTransferSpace".to_string(),
            visibility: "public".to_string(),
            ghost: false,
        },
    );
    let region = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "vector_xfer",
        NetworkOperation::CreateRegion {
            space_id: space,
            name: "VectorTransferRegion".to_string(),
            prefix: Some("VTR".to_string()),
            title: None,
            visibility: "public".to_string(),
            section: 1,
            ghost: false,
        },
    );
    let from_wallet = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "vector_xfer",
        NetworkOperation::CreateWallet {
            region_id: region.clone(),
            name: "VectorSender".to_string(),
            ghost: false,
            approval_threshold: None,
        },
    );
    let to_wallet = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "vector_xfer",
        NetworkOperation::CreateWallet {
            region_id: region,
            name: "VectorReceiver".to_string(),
            ghost: false,
            approval_threshold: None,
        },
    );
    let token_id = commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "vector_xfer",
        NetworkOperation::CreateToken {
            wallet_id: from_wallet.clone(),
            name: "Transferable Vector Token".to_string(),
            symbol: "TVEC".to_string(),
            initial_supply: 1_000,
            max_supply: 1_000,
            unlimited_supply: false,
            initial_compute: 100,
            auth_ratio_au: 200,
            energy: 10,
            drain_bps: 0,
            purpose: "full-vector-transfer-test".to_string(),
            external_monetary_value: "None".to_string(),
            ghost: false,
        },
    );

    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut ts,
        "vector_xfer",
        NetworkOperation::TransferTokenVector {
            token_id: token_id.clone(),
            from_wallet_id: from_wallet.clone(),
            to_wallet_id: to_wallet.clone(),
            amount: TokenVector::new_four(0, 40, 3, 40),
            cosignatures: vec![],
        },
    );

    let sender = engine.state.get_balance(&token_id, &from_wallet).unwrap();
    let receiver = engine.state.get_balance(&token_id, &to_wallet).unwrap();
    assert_eq!(sender.vector, TokenVector::new_four(1_000, 60, 7, 160));
    assert_eq!(receiver.vector, TokenVector::new_four(0, 40, 3, 40));
    assert!(verify_token_supply_conservation(&engine.state, &token_id).unwrap());
    assert!(engine.verify_replay().unwrap().valid);
}
 
#[test]
fn certified_checkpoints_follow_the_authenticated_protocol_upgrade_boundary() {
    let (mut engine, val_kp, owner_kp) = setup_test_engine_for_protocol(LEGACY_PROTOCOL_VERSION);
    let mut nonce = fresh_test_nonce();
    let mut timestamp_ms = 10_000u64;
    let activation_height = engine.state.height + 3;
    let release_manifest_hash = compiled_release_manifest_hash();
    let mut schedule = ProtocolUpgradeSchedule {
        upgrade_id: String::new(),
        network_id: engine.state.network_id.clone(),
        from_protocol_version: LEGACY_PROTOCOL_VERSION.to_string(),
        to_protocol_version: PROTOCOL_VERSION.to_string(),
        release_manifest_hash: release_manifest_hash.clone(),
        migration_digest: LEGACY_PROJECTION_MANDATE_MIGRATION_DIGEST.to_string(),
        scheduled_height: engine.state.height + 1,
        activation_height,
    };
    schedule.upgrade_id = schedule.compute_id().unwrap();

    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut timestamp_ms,
        "schedule_upgrade",
        NetworkOperation::ScheduleProtocolUpgrade {
            schedule: schedule.clone(),
        },
    );
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut timestamp_ms,
        "advance_upgrade",
        NetworkOperation::CreateSpace {
            name: "UpgradeBoundarySpace".to_string(),
            visibility: "public".to_string(),
            ghost: false,
        },
    );
    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut timestamp_ms,
        "activate_upgrade",
        NetworkOperation::ActivateProtocolUpgrade {
            upgrade_id: schedule.upgrade_id.clone(),
            release_manifest_hash: release_manifest_hash.clone(),
        },
    );

    assert_eq!(engine.state.height, activation_height);
    assert_eq!(engine.state.protocol_version, PROTOCOL_VERSION);
    let activation_qc = engine
        .state
        .certificates
        .values()
        .max_by_key(|certificate| certificate.height)
        .cloned()
        .unwrap();
    assert_eq!(activation_qc.height, activation_height);
    // The activation proposal is signed under the pre-upgrade rules; the
    // committed post-state is already running the new protocol.
    assert_eq!(activation_qc.protocol_version, LEGACY_PROTOCOL_VERSION);
    let activation_checkpoint = CertifiedCheckpoint::build(
        &engine.state,
        &activation_qc,
        &activation_qc.proposal_digest,
        &activation_qc.parent_commitment,
        timestamp_ms,
    )
    .unwrap();
    activation_checkpoint.verify(&engine.genesis).unwrap();

    commit_operation(
        &mut engine,
        &val_kp,
        &owner_kp,
        &mut nonce,
        &mut timestamp_ms,
        "post_upgrade",
        NetworkOperation::CreateSpace {
            name: "PostUpgradeSpace".to_string(),
            visibility: "public".to_string(),
            ghost: false,
        },
    );
    let post_upgrade_qc = engine
        .state
        .certificates
        .values()
        .max_by_key(|certificate| certificate.height)
        .cloned()
        .unwrap();
    assert_eq!(post_upgrade_qc.protocol_version, PROTOCOL_VERSION);
    let post_upgrade_checkpoint = CertifiedCheckpoint::build(
        &engine.state,
        &post_upgrade_qc,
        &post_upgrade_qc.proposal_digest,
        &post_upgrade_qc.parent_commitment,
        timestamp_ms,
    )
    .unwrap();
    post_upgrade_checkpoint.verify(&engine.genesis).unwrap();

    let mut forged_checkpoint = post_upgrade_checkpoint;
    forged_checkpoint.protocol_version = LEGACY_PROTOCOL_VERSION.to_string();
    assert!(forged_checkpoint.verify(&engine.genesis).is_err());
}
