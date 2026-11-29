use vnetwork_consensus::{
    sign_consensus_support, verify_certificate_strict, QuorumTracker, SignerMembership,
};
use vnetwork_types::*;

#[test]
fn test_bft_supermajority_quorum_and_equivocation() {
    let keys: Vec<KeypairMaterial> = (0..4)
        .map(|_| KeypairMaterial::generate("signer"))
        .collect();
    let signers: Vec<ConsensusSigner> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| ConsensusSigner {
            signer_id: format!("signer_{}", i + 1),
            node_id: format!("nod_signer_{}", i + 1),
            signer_pubkey_hex: k.public_key_hex.clone(),
            weight: 100,
            active: true,
            joined_epoch: 1,
        })
        .collect();

    let membership =
        SignerMembership::try_new(signers.clone(), DEFAULT_BFT_QUORUM_BPS).unwrap();
    assert_eq!(membership.total_active_weight().unwrap(), 400);
    // ceil(400 * 6667 / 10000) = 267 -> 3 signers (weight 300) required; 2 (200) insufficient!
    assert_eq!(membership.required_weight().unwrap(), 267);

    let vset_hash = compute_signer_set_hash(&signers).unwrap();
    let genesis_commitment = blake3_hex(b"test-genesis");
    let params_hash = membership.consensus_parameters_hash().unwrap();
    let ctx = ConsensusVerificationContext::new(
        "vector-sandbox-1",
        genesis_commitment.clone(),
        PROTOCOL_VERSION,
        Some(1),
        membership.consensus_parameters().clone(),
    )
    .unwrap();

    let mut proposal = ConsensusProposal {
        proposal_id: String::new(),
        proposal_version: PROPOSAL_VERSION,
        network_id: "vector-sandbox-1".to_string(),
        genesis_commitment: genesis_commitment.clone(),
        protocol_version: PROTOCOL_VERSION.to_string(),
        height: 1,
        round: 1,
        epoch: 1,
        signer_set_hash: vset_hash,
        consensus_parameters_hash: params_hash.clone(),
        proposer_signer_id: "signer_1".to_string(),
        parent_commitment: genesis_commitment,
        pre_state_root: "pre".to_string(),
        post_state_root: "post".to_string(),
        proposal_digest: String::new(),
        operation_scope: "TEST_OP".to_string(),
        events: vec![],
        program_id: None,
        tx_id: None,
        program_source_bundle: None,
        nonce_binding: None,
        execution_params: Default::default(),
        timestamp_ms: 1_000,
        proposer_signature: String::new(),
    };
    proposal.finalize_digest_and_id().unwrap();
    proposal.proposer_signature = keys[0]
        .sign(&proposal.canonical_signing_bytes().unwrap())
        .unwrap();

    let mut tracker = QuorumTracker::new();
    tracker.register_proposal(proposal.clone()).unwrap();

    let v1 = sign_consensus_support(&proposal, &signers[0], &keys[0], true, 1_001).unwrap();
    let v2 = sign_consensus_support(&proposal, &signers[1], &keys[1], true, 1_002).unwrap();
    let v3 = sign_consensus_support(&proposal, &signers[2], &keys[2], true, 1_003).unwrap();

    assert!(tracker
        .record_support(&membership, v1, 1_001)
        .unwrap()
        .is_none());
    // 2/4 = 200 < 267 -> still no QC
    assert!(tracker
        .record_support(&membership, v2, 1_002)
        .unwrap()
        .is_none());
    // 3/4 = 300 >= 267 -> QC formed!
    let qc = tracker
        .record_support(&membership, v3, 1_003)
        .unwrap()
        .expect("3/4 should form QC");
    assert_eq!(qc.approving_weight, 300);
    assert_eq!(qc.supports.len(), 3);
    assert!(!qc.signer_set_hash.is_empty());
    assert_eq!(qc.proposal_digest, proposal.proposal_digest);
    assert_eq!(qc.consensus_parameters_hash, params_hash);
    qc.verify_certificate_id().unwrap();
    verify_certificate_strict(&membership, &qc, &ctx).unwrap();

    // Equivocation test: signer 1 supporting on a different proposal at same slot triggers equivocation
    let mut conflicting_prop = proposal.clone();
    conflicting_prop.post_state_root = "post_conflicting".to_string();
    conflicting_prop.finalize_digest_and_id().unwrap();
    let bad_support =
        sign_consensus_support(&conflicting_prop, &signers[0], &keys[0], true, 1_004).unwrap();
    let eq_err = tracker
        .record_support(&membership, bad_support, 1_004)
        .unwrap_err();
    assert!(eq_err.to_string().contains("equivocation"));
    assert_eq!(tracker.equivocations().len(), 1);
}
