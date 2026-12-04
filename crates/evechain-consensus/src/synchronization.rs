use crate::finality::finalize_and_commit;
use crate::membership::SignerMembership;
use evechain_core::consensus_gate::verify_membership_chain_from_genesis;
use evechain_core::engine::ProtocolEngine;
use evechain_types::*;

pub fn apply_verified_sync_batch(
    engine: &mut ProtocolEngine,
    membership: &SignerMembership,
    commits: &[(ConsensusProposal, QuorumCertificate)],
    timestamp_ms: u64,
) -> VResult<usize> {
    let expected_genesis_commitment = engine.genesis.commitment_hash()?;
    if engine.state.genesis_commitment != expected_genesis_commitment {
        return Err(EvechainError::ProfileMismatch(
            "local engine genesis_commitment does not match genesis config".to_string(),
        ));
    }
    let ctx = engine
        .genesis
        .consensus_context_for_epoch(engine.state.signer_epoch)?;
    if membership.consensus_parameters() != &ctx.consensus_parameters {
        return Err(EvechainError::Consensus(
            "signer membership consensus parameters diverge from genesis".to_string(),
        ));
    }
    let expected_vhash = membership.signer_set_hash()?;
    verify_membership_chain_from_genesis(
        &engine.genesis.initial_signers,
        engine.genesis.genesis_epoch,
        &ctx,
        &engine.state.signer_membership_history,
        engine.state.signer_epoch,
        &expected_vhash,
        &membership.all_signers(),
    )?;

    let mut ordered = commits.to_vec();
    ordered.sort_by_key(|(p, _)| p.height);

    let mut applied = 0usize;
    for (proposal, qc) in ordered {
        if proposal.height <= engine.state.height {
            continue;
        }
        if proposal.height != engine.state.height + 1 {
            return Err(EvechainError::Consensus(format!(
                "sync gap: local height is {}, received proposal height {}",
                engine.state.height, proposal.height
            )));
        }
        if proposal.network_id != engine.state.network_id
            || proposal.genesis_commitment != expected_genesis_commitment
            || proposal.protocol_version != engine.state.protocol_version
            || proposal.consensus_parameters_hash != ctx.consensus_parameters_hash
        {
            return Err(EvechainError::ProfileMismatch(
                "synced proposal network, genesis commitment, consensus parameters, or protocol version mismatch"
                    .to_string(),
            ));
        }
        finalize_and_commit(engine, membership, &proposal, &qc, timestamp_ms)?;
        applied += 1;
    }
    Ok(applied)
}
