use crate::membership::SignerMembership;
use crate::synchronization::apply_verified_sync_batch;
use evechain_core::engine::ProtocolEngine;
use evechain_types::*;

pub fn recover_consensus_history(
    engine: &mut ProtocolEngine,
    membership: &SignerMembership,
    commits: &[(ConsensusProposal, QuorumCertificate)],
    timestamp_ms: u64,
) -> VResult<usize> {
    apply_verified_sync_batch(engine, membership, commits, timestamp_ms)
}
