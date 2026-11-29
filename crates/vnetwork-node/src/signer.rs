use vnetwork_consensus::{validate_proposal_against_state, EquivocationStore, SignerMembership};
use vnetwork_core::state::{GenesisConfig, NetworkLedgerState};
use vnetwork_types::*;

pub struct ProposalValidationContext<'a> {
    pub state: &'a NetworkLedgerState,
    pub genesis: &'a GenesisConfig,
    pub membership: &'a SignerMembership,
}

pub fn evaluate_and_sign_proposal(
    context: ProposalValidationContext<'_>,
    proposal: &ConsensusProposal,
    signer_id: &str,
    signer_provider: &dyn SigningProvider,
    equivocation_store: &mut EquivocationStore,
    timestamp_ms: u64,
) -> VResult<ConsensusSupport> {
    validate_proposal_against_state(context.state, context.genesis, context.membership, proposal)?;
    let consensus_signer = context.membership.get(signer_id).ok_or_else(|| {
        VNetworkError::Consensus(format!("local signer `{signer_id}` not in set"))
    })?;
    equivocation_store.sign_support_safely(
        consensus_signer,
        signer_provider,
        proposal,
        true,
        SupportPhase::Commit,
        timestamp_ms,
    )
}
