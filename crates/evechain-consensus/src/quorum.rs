use crate::equivocation::{EquivocationDetector, EquivocationStore};
use crate::membership::SignerMembership;
use crate::support::verify_consensus_support;
use std::collections::{BTreeMap, BTreeSet};
use vnetwork_types::*;

#[derive(Debug, Clone)]
pub struct ProposalSupportCollector {
    pub proposal: ConsensusProposal,
    pub supports: BTreeMap<String, ConsensusSupport>,
}

#[derive(Debug, Clone)]
pub struct QuorumTracker {
    proposals: BTreeMap<String, ProposalSupportCollector>,
    orphan_supports: BTreeMap<String, Vec<ConsensusSupport>>,
    equivocation: EquivocationDetector,
}

impl Default for QuorumTracker {
    fn default() -> Self {
        Self::new()
    }
}

fn support_matches_proposal(support: &ConsensusSupport, prop: &ConsensusProposal) -> bool {
    support.proposal_id == prop.proposal_id
        && support.proposal_digest == prop.proposal_digest
        && support.network_id == prop.network_id
        && support.genesis_commitment == prop.genesis_commitment
        && support.protocol_version == prop.protocol_version
        && support.height == prop.height
        && support.round == prop.round
        && support.epoch == prop.epoch
        && support.signer_set_hash == prop.signer_set_hash
        && support.consensus_parameters_hash == prop.consensus_parameters_hash
        && support.parent_commitment == prop.parent_commitment
        && support.pre_state_root == prop.pre_state_root
        && support.post_state_root == prop.post_state_root
        && support.operation_scope == prop.operation_scope
}

impl QuorumTracker {
    pub fn new() -> Self {
        Self {
            proposals: BTreeMap::new(),
            orphan_supports: BTreeMap::new(),
            equivocation: EquivocationDetector::new(),
        }
    }

    pub fn register_proposal(&mut self, proposal: ConsensusProposal) -> VResult<()> {
        proposal.verify_digest_and_metadata()?;
        let pid = proposal.proposal_id.clone();
        self.proposals
            .entry(pid.clone())
            .or_insert(ProposalSupportCollector {
                proposal,
                supports: BTreeMap::new(),
            });
        if let Some(buffered) = self.orphan_supports.remove(&pid) {
            if let Some(collector) = self.proposals.get_mut(&pid) {
                for v in buffered {
                    if support_matches_proposal(&v, &collector.proposal) {
                        collector.supports.insert(v.signer_id.clone(), v);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn record_support(
        &mut self,
        membership: &SignerMembership,
        support: ConsensusSupport,
        timestamp_ms: u64,
    ) -> VResult<Option<QuorumCertificate>> {
        self.record_support_with_store(membership, support, None, timestamp_ms)
    }

    pub fn record_support_with_store(
        &mut self,
        membership: &SignerMembership,
        support: ConsensusSupport,
        durable_store: Option<&mut EquivocationStore>,
        timestamp_ms: u64,
    ) -> VResult<Option<QuorumCertificate>> {
        if support.support_phase == SupportPhase::RoundChange {
            return Err(VNetworkError::Consensus(
                "round-change supports cannot be recorded as proposal supports".to_string(),
            ));
        }
        let _signer = verify_consensus_support(membership, &support)?;
        let expected_params_hash = membership.consensus_parameters_hash()?;
        if support.consensus_parameters_hash != expected_params_hash {
            return Err(VNetworkError::Consensus(format!(
                "support consensus_parameters_hash `{}` != local `{expected_params_hash}`",
                support.consensus_parameters_hash
            )));
        }
        if let Some(store) = durable_store {
            let expected_prop = self
                .proposals
                .get(&support.proposal_id)
                .map(|c| &c.proposal);
            store.record_verified_observed_support(
                membership,
                expected_prop,
                &support,
                timestamp_ms,
            )?;
        }
        self.equivocation.check_and_record(&support, timestamp_ms)?;

        let Some(collector) = self.proposals.get_mut(&support.proposal_id) else {
            self.orphan_supports
                .entry(support.proposal_id.clone())
                .or_default()
                .push(support);
            return Ok(None);
        };

        if !support_matches_proposal(&support, &collector.proposal) {
            return Err(VNetworkError::Consensus(
                "support commitments do not match proposal commitments".to_string(),
            ));
        }

        collector
            .supports
            .insert(support.signer_id.clone(), support.clone());

        self.try_build_certificate(membership, &support.proposal_id, timestamp_ms)
    }

    pub fn try_build_certificate(
        &self,
        membership: &SignerMembership,
        proposal_id: &str,
        timestamp_ms: u64,
    ) -> VResult<Option<QuorumCertificate>> {
        let collector = self
            .proposals
            .get(proposal_id)
            .ok_or_else(|| VNetworkError::NotFound(format!("proposal `{proposal_id}`")))?;

        collector.proposal.verify_digest_and_metadata()?;

        let signer_set_hash = membership.signer_set_hash()?;
        if collector.proposal.signer_set_hash != signer_set_hash {
            return Err(VNetworkError::Consensus(format!(
                "proposal signer_set_hash `{}` != membership `{signer_set_hash}`",
                collector.proposal.signer_set_hash
            )));
        }
        let consensus_parameters_hash = membership.consensus_parameters_hash()?;
        if collector.proposal.consensus_parameters_hash != consensus_parameters_hash {
            return Err(VNetworkError::Consensus(format!(
                "proposal consensus_parameters_hash `{}` != membership `{consensus_parameters_hash}`",
                collector.proposal.consensus_parameters_hash
            )));
        }

        let total_weight = membership.total_active_weight()?;
        if total_weight == 0 {
            return Ok(None);
        }

        let mut approving_weight: u64 = 0;
        let mut approving_supports = Vec::new();
        let mut seen_pubkeys: BTreeSet<[u8; 32]> = BTreeSet::new();
        let mut support_phase: Option<SupportPhase> = None;

        for support in collector.supports.values() {
            if !support.approve || !support_matches_proposal(support, &collector.proposal) {
                continue;
            }
            if let Some(phase) = support_phase {
                if support.support_phase != phase {
                    continue;
                }
            } else {
                support_phase = Some(support.support_phase);
            }
            if let Some(val) = membership.get(&support.signer_id) {
                if val.active && val.weight > 0 {
                    let pk = canonical_ed25519_pubkey_bytes(&support.signer_pubkey_hex)?;
                    if !seen_pubkeys.insert(pk) {
                        return Err(VNetworkError::Consensus(format!(
                            "duplicate public key across supports for proposal `{proposal_id}`"
                        )));
                    }
                    approving_weight =
                        approving_weight.checked_add(val.weight).ok_or_else(|| {
                            VNetworkError::Consensus("approving quorum weight overflow".to_string())
                        })?;
                    approving_supports.push(support.clone());
                }
            }
        }

        let bps = membership.quorum_threshold_bps();
        if !(DEFAULT_BFT_QUORUM_BPS..=10_000).contains(&bps) {
            return Err(VNetworkError::Consensus(format!(
                "invalid quorum_threshold_bps `{bps}`"
            )));
        }
        if (approving_weight as u128) * 10_000 < (total_weight as u128) * (bps as u128) {
            return Ok(None);
        }

        let ordered_event_ids = collector.proposal.ordered_event_ids();
        let event_hashes = collector.proposal.ordered_event_hashes();

        let mut qc = QuorumCertificate {
            certificate_id: String::new(),
            proposal_id: collector.proposal.proposal_id.clone(),
            proposal_digest: collector.proposal.proposal_digest.clone(),
            network_id: collector.proposal.network_id.clone(),
            genesis_commitment: collector.proposal.genesis_commitment.clone(),
            protocol_version: collector.proposal.protocol_version.clone(),
            height: collector.proposal.height,
            round: collector.proposal.round,
            epoch: collector.proposal.epoch,
            signer_set_hash,
            consensus_parameters_hash,
            parent_commitment: collector.proposal.parent_commitment.clone(),
            pre_state_root: collector.proposal.pre_state_root.clone(),
            post_state_root: collector.proposal.post_state_root.clone(),
            operation_scope: collector.proposal.operation_scope.clone(),
            support_phase: support_phase.unwrap_or(SupportPhase::Commit),
            ordered_event_ids,
            event_hashes,
            total_weight,
            approving_weight,
            quorum_threshold_bps: bps,
            supports: approving_supports,
            finalized_at_ms: timestamp_ms,
        };
        qc.finalize_certificate_id()?;
        Ok(Some(qc))
    }

    pub fn equivocations(&self) -> &[EquivocationEvidence] {
        &self.equivocation.evidence
    }

    pub fn support_count(&self, proposal_id: &str) -> usize {
        self.proposals
            .get(proposal_id)
            .map(|c| c.supports.len())
            .unwrap_or(0)
    }
}
