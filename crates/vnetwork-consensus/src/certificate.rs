use crate::membership::SignerMembership;
use vnetwork_core::consensus_gate::verify_quorum_certificate_strict;
use vnetwork_types::*;

pub fn verify_certificate(
    membership: &SignerMembership,
    qc: &QuorumCertificate,
    ctx: &ConsensusVerificationContext,
) -> VResult<()> {
    verify_certificate_strict(membership, qc, ctx)
}

pub fn verify_certificate_strict(
    membership: &SignerMembership,
    qc: &QuorumCertificate,
    ctx: &ConsensusVerificationContext,
) -> VResult<()> {
    if membership.consensus_parameters() != &ctx.consensus_parameters {
        return Err(VNetworkError::Consensus(
            "signer membership consensus parameters diverge from verification context"
                .to_string(),
        ));
    }
    let all = membership.all_signers();
    verify_quorum_certificate_strict(qc, &all, ctx)
}
