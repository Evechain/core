use crate::eligibility::proposer_for_round;
use crate::equivocation::EquivocationStore;
use crate::membership::SignerMembership;
use crate::support::verify_consensus_support;
use std::collections::BTreeMap;
use evechain_core::state::NetworkLedgerState;
use evechain_types::*;

/// Tracks quorum-backed proposer round changes for the next ledger height.
///
/// A round-change Support is bound to a deterministic synthetic proposal. It is
/// signed and persisted through the same durable anti-equivocation store as a
/// normal proposal Support, but can never be used as a ledger finality QC.
#[derive(Debug, Clone)]
pub struct RoundChangeTracker {
    current_round: u64,
    supports: BTreeMap<u64, BTreeMap<String, ConsensusSupport>>,
}

impl Default for RoundChangeTracker {
    fn default() -> Self {
        Self::new(1)
    }
}

impl RoundChangeTracker {
    pub fn new(current_round: u64) -> Self {
        Self {
            current_round: current_round.max(1),
            supports: BTreeMap::new(),
        }
    }

    pub fn current_round(&self) -> u64 {
        self.current_round
    }

    /// Resets consensus to round one for the next block height after a
    /// finalized or synchronized commit.
    pub fn reset_for_next_height(&mut self) {
        self.current_round = 1;
        self.supports.clear();
    }

    pub fn expected_proposer_signer_id(&self, membership: &SignerMembership) -> VResult<String> {
        Ok(proposer_for_round(membership, self.current_round)?.signer_id)
    }

    /// Creates the common, signature-independent proposal commitment that all
    /// signers use to authenticate a transition to the requested next round.
    pub fn round_change_proposal(
        state: &NetworkLedgerState,
        membership: &SignerMembership,
        target_round: u64,
    ) -> VResult<ConsensusProposal> {
        if target_round == 0 {
            return Err(EvechainError::Consensus(
                "round-change target must be >= 1".to_string(),
            ));
        }
        let height = state
            .height
            .checked_add(1)
            .ok_or_else(|| EvechainError::Consensus("round-change height overflow".to_string()))?;
        let root = state.compute_state_root()?;
        let proposer = proposer_for_round(membership, target_round)?;
        let mut proposal = ConsensusProposal {
            proposal_id: String::new(),
            proposal_version: PROPOSAL_VERSION,
            network_id: state.network_id.clone(),
            genesis_commitment: state.genesis_commitment.clone(),
            protocol_version: state.protocol_version.clone(),
            height,
            round: target_round,
            epoch: state.signer_epoch,
            signer_set_hash: membership.signer_set_hash()?,
            consensus_parameters_hash: membership.consensus_parameters_hash()?,
            proposer_signer_id: proposer.signer_id,
            parent_commitment: state.expected_parent_commitment(),
            pre_state_root: root.clone(),
            post_state_root: root,
            proposal_digest: String::new(),
            operation_scope: "ROUND_CHANGE".to_string(),
            events: Vec::new(),
            program_id: None,
            tx_id: None,
            program_source_bundle: None,
            nonce_binding: None,
            execution_params: BTreeMap::new(),
            timestamp_ms: 0,
            proposer_signature: String::new(),
        };
        proposal.finalize_digest_and_id()?;
        proposal.verify_digest_and_metadata()?;
        Ok(proposal)
    }

    /// Signs and persists this signer's Support for the next round change.
    pub fn sign_local_support(
        &mut self,
        state: &NetworkLedgerState,
        membership: &SignerMembership,
        signer_id: &str,
        signing_provider: &dyn SigningProvider,
        store: &mut EquivocationStore,
        timestamp_ms: u64,
    ) -> VResult<(ConsensusSupport, Option<u64>)> {
        let target_round = self
            .current_round
            .checked_add(1)
            .ok_or_else(|| EvechainError::Consensus("consensus round overflow".to_string()))?;
        let proposal = Self::round_change_proposal(state, membership, target_round)?;
        let consensus_signer = membership.get(signer_id).ok_or_else(|| {
            EvechainError::Consensus(format!(
                "local signer `{signer_id}` is not in the active signer set"
            ))
        })?;
        let support = store.sign_support_safely(
            consensus_signer,
            signing_provider,
            &proposal,
            true,
            SupportPhase::RoundChange,
            timestamp_ms,
        )?;
        let advanced =
            self.observe_support(state, membership, store, support.clone(), timestamp_ms)?;
        Ok((support, advanced))
    }

    /// Verifies and durably records an observed round-change Support. The
    /// round advances only after the configured supermajority weight is reached.
    pub fn observe_support(
        &mut self,
        state: &NetworkLedgerState,
        membership: &SignerMembership,
        store: &mut EquivocationStore,
        support: ConsensusSupport,
        timestamp_ms: u64,
    ) -> VResult<Option<u64>> {
        if support.support_phase != SupportPhase::RoundChange || !support.approve {
            return Err(EvechainError::Consensus(
                "round-change message must be an approving ROUND_CHANGE Support".to_string(),
            ));
        }
        if support.round < self.current_round {
            return Ok(None);
        }
        let next_round = self
            .current_round
            .checked_add(1)
            .ok_or_else(|| EvechainError::Consensus("consensus round overflow".to_string()))?;
        if support.round > next_round {
            return Err(EvechainError::Consensus(format!(
                "round-change Support for round {} skips the next round {}",
                support.round, next_round
            )));
        }

        let proposal = Self::round_change_proposal(state, membership, support.round)?;
        if !support_matches_round_change(&support, &proposal) {
            return Err(EvechainError::Consensus(
                "round-change Support does not match the deterministic round commitment"
                    .to_string(),
            ));
        }
        verify_consensus_support(membership, &support)?;
        store.record_verified_observed_support(
            membership,
            Some(&proposal),
            &support,
            timestamp_ms,
        )?;

        let support_round = support.round;
        let supports = self.supports.entry(support_round).or_default();
        if let Some(existing) = supports.get(&support.signer_id) {
            if existing != &support {
                return Err(EvechainError::Consensus(format!(
                    "signer `{}` supplied conflicting round-change Supports",
                    support.signer_id
                )));
            }
        } else {
            supports.insert(support.signer_id.clone(), support);
        }

        if self.supports[&proposal.round]
            .keys()
            .any(|id| membership.get(id).is_none())
        {
            return Err(EvechainError::Consensus(
                "round-change Support set contains an unknown signer".to_string(),
            ));
        }
        let approving_weight =
            self.supports[&proposal.round]
                .keys()
                .try_fold(0u64, |weight, id| {
                    let signer = membership.get(id).ok_or_else(|| {
                        EvechainError::Consensus(format!("unknown round-change signer `{id}`"))
                    })?;
                    if !signer.active || signer.weight == 0 {
                        return Err(EvechainError::Consensus(format!(
                            "inactive signer `{id}` cannot count toward round change"
                        )));
                    }
                    weight.checked_add(signer.weight).ok_or_else(|| {
                        EvechainError::Consensus("round-change weight overflow".to_string())
                    })
                })?;

        if support_round == next_round && approving_weight >= membership.required_weight()? {
            self.current_round = next_round;
            return Ok(Some(next_round));
        }
        Ok(None)
    }

    pub fn supports_for_round(&self, round: u64) -> Vec<ConsensusSupport> {
        self.supports
            .get(&round)
            .map(|supports| supports.values().cloned().collect())
            .unwrap_or_default()
    }
}

fn support_matches_round_change(support: &ConsensusSupport, proposal: &ConsensusProposal) -> bool {
    support.proposal_id == proposal.proposal_id
        && support.proposal_digest == proposal.proposal_digest
        && support.network_id == proposal.network_id
        && support.genesis_commitment == proposal.genesis_commitment
        && support.protocol_version == proposal.protocol_version
        && support.height == proposal.height
        && support.round == proposal.round
        && support.epoch == proposal.epoch
        && support.signer_set_hash == proposal.signer_set_hash
        && support.consensus_parameters_hash == proposal.consensus_parameters_hash
        && support.parent_commitment == proposal.parent_commitment
        && support.pre_state_root == proposal.pre_state_root
        && support.post_state_root == proposal.post_state_root
        && support.operation_scope == proposal.operation_scope
}
