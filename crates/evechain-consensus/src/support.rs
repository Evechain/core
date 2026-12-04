use crate::membership::SignerMembership;
use vnetwork_types::*;

pub fn sign_consensus_support_with_provider(
    proposal: &ConsensusProposal,
    consensus_signer: &ConsensusSigner,
    signer: &dyn SigningProvider,
    approve: bool,
    support_phase: SupportPhase,
    timestamp_ms: u64,
) -> VResult<ConsensusSupport> {
    if !consensus_signer.active || consensus_signer.weight == 0 {
        return Err(VNetworkError::Consensus(format!(
            "signer `{}` is inactive or zero-weight",
            consensus_signer.signer_id
        )));
    }
    let val_pk = consensus_signer.canonical_pubkey_bytes()?;
    let signer_pk = canonical_ed25519_pubkey_bytes(signer.public_key_hex())?;
    if val_pk != signer_pk {
        return Err(VNetworkError::Authorization(
            "signing key does not match signer public key".to_string(),
        ));
    }
    proposal.verify_digest_and_metadata()?;

    let mut support = ConsensusSupport {
        proposal_id: proposal.proposal_id.clone(),
        proposal_digest: proposal.proposal_digest.clone(),
        network_id: proposal.network_id.clone(),
        genesis_commitment: proposal.genesis_commitment.clone(),
        protocol_version: proposal.protocol_version.clone(),
        height: proposal.height,
        round: proposal.round,
        epoch: proposal.epoch,
        signer_set_hash: proposal.signer_set_hash.clone(),
        consensus_parameters_hash: proposal.consensus_parameters_hash.clone(),
        parent_commitment: proposal.parent_commitment.clone(),
        pre_state_root: proposal.pre_state_root.clone(),
        post_state_root: proposal.post_state_root.clone(),
        operation_scope: proposal.operation_scope.clone(),
        support_phase,
        signer_id: consensus_signer.signer_id.clone(),
        signer_pubkey_hex: consensus_signer.signer_pubkey_hex.clone(),
        approve,
        timestamp_ms,
        signature: String::new(),
    };
    let bytes = support.canonical_signing_bytes()?;
    support.signature = signer.sign(&bytes)?;
    Ok(support)
}

pub fn sign_consensus_support(
    proposal: &ConsensusProposal,
    signer: &ConsensusSigner,
    signing_key: &KeypairMaterial,
    approve: bool,
    timestamp_ms: u64,
) -> VResult<ConsensusSupport> {
    let provider = signing_key.to_signing_provider()?;
    sign_consensus_support_with_provider(
        proposal,
        signer,
        &provider,
        approve,
        SupportPhase::Commit,
        timestamp_ms,
    )
}

pub fn verify_consensus_support(
    membership: &SignerMembership,
    support: &ConsensusSupport,
) -> VResult<ConsensusSigner> {
    let val = membership.get(&support.signer_id).ok_or_else(|| {
        VNetworkError::Consensus(format!("unknown signer `{}`", support.signer_id))
    })?;
    support.verify(val)?;
    Ok(val.clone())
}
