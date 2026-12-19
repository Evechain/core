use crate::equivocation::{EquivocationDetector, EquivocationStore};
use crate::membership::SignerMembership;
use crate::support::verify_consensus_support;
use evechain_types::*;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_TRACKED_PROPOSALS: usize = 256;
const MAX_ORPHAN_PROPOSALS: usize = 128;
const MAX_ORPHAN_SUPPORTS: usize = 512;
const MAX_SUPPORTS_PER_PROPOSAL: usize = 2_048;
const ORPHAN_SUPPORT_TTL_MS: u64 = 2 * 60 * 1_000;

fn current_time_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX)
}

#[derive(Debug, Clone)]
struct BufferedSupport {
    support: ConsensusSupport,
    received_at_ms: u64,
}

#[derive(Debug, Clone)]
pub struct ProposalSupportCollector {
    pub proposal: ConsensusProposal,
    pub supports: BTreeMap<String, ConsensusSupport>,
}

#[derive(Debug, Clone)]
pub struct QuorumTracker {
    proposals: BTreeMap<String, ProposalSupportCollector>,
    orphan_supports: BTreeMap<String, BTreeMap<String, BufferedSupport>>,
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

    fn expire_orphan_supports(&mut self, now_ms: u64) {
        self.orphan_supports.retain(|_, supports| {
            supports.retain(|_, buffered| {
                now_ms.saturating_sub(buffered.received_at_ms) <= ORPHAN_SUPPORT_TTL_MS
            });
            !supports.is_empty()
        });
    }

    fn orphan_support_count(&self) -> usize {
        self.orphan_supports.values().map(|items| items.len()).sum()
    }

    fn buffer_orphan_support(
        &mut self,
        support: ConsensusSupport,
        received_at_ms: u64,
    ) -> VResult<()> {
        self.expire_orphan_supports(received_at_ms);
        let proposal_id = support.proposal_id.clone();
        let signer_id = support.signer_id.clone();
        let proposal_is_new = !self.orphan_supports.contains_key(&proposal_id);
        if proposal_is_new && self.orphan_supports.len() >= MAX_ORPHAN_PROPOSALS {
            return Err(EvechainError::Consensus(
                "orphan support proposal buffer is full".to_string(),
            ));
        }
        if self
            .orphan_supports
            .get(&proposal_id)
            .is_some_and(|items| items.contains_key(&signer_id))
        {
            return Ok(());
        }
        if self.orphan_support_count() >= MAX_ORPHAN_SUPPORTS {
            return Err(EvechainError::Consensus(
                "orphan support buffer is full".to_string(),
            ));
        }
        let items = self.orphan_supports.entry(proposal_id).or_default();
        if items.len() >= MAX_SUPPORTS_PER_PROPOSAL {
            return Err(EvechainError::Consensus(
                "too many orphan supports for one proposal".to_string(),
            ));
        }
        items.insert(
            signer_id,
            BufferedSupport {
                support,
                received_at_ms,
            },
        );
        Ok(())
    }

    /// Release all consensus buffers when a round changes. Proposals and
    /// pre-proposal supports from the prior round can no longer contribute.
    pub fn clear_pending(&mut self) {
        self.proposals.clear();
        self.orphan_supports.clear();
    }

    /// Release memory for a proposal after finality or timeout.
    pub fn remove_proposal(&mut self, proposal_id: &str) {
        self.proposals.remove(proposal_id);
        self.orphan_supports.remove(proposal_id);
    }

    pub fn register_proposal(&mut self, proposal: ConsensusProposal) -> VResult<()> {
        proposal.verify_digest_and_metadata()?;
        self.expire_orphan_supports(current_time_ms());
        let pid = proposal.proposal_id.clone();

        if let Some(existing) = self.proposals.get(&pid) {
            if existing.proposal.proposal_digest != proposal.proposal_digest {
                return Err(EvechainError::Consensus(
                    "proposal identifier is already registered with a different digest".to_string(),
                ));
            }
        } else {
            if self.proposals.len() >= MAX_TRACKED_PROPOSALS {
                return Err(EvechainError::Consensus(
                    "consensus proposal buffer is full; retry after pending proposals are finalized or expire"
                        .to_string(),
                ));
            }
            self.proposals.insert(
                pid.clone(),
                ProposalSupportCollector {
                    proposal,
                    supports: BTreeMap::new(),
                },
            );
        }

        if let Some(buffered) = self.orphan_supports.remove(&pid) {
            if let Some(collector) = self.proposals.get_mut(&pid) {
                for (_, item) in buffered {
                    let support = item.support;
                    if support_matches_proposal(&support, &collector.proposal) {
                        collector
                            .supports
                            .entry(support.signer_id.clone())
                            .or_insert(support);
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
            return Err(EvechainError::Consensus(
                "round-change supports cannot be recorded as proposal supports".to_string(),
            ));
        }
        let _signer = verify_consensus_support(membership, &support)?;
        let expected_params_hash = membership.consensus_parameters_hash()?;
        if support.consensus_parameters_hash != expected_params_hash {
            return Err(EvechainError::Consensus(format!(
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

        if !self.proposals.contains_key(&support.proposal_id) {
            self.buffer_orphan_support(support, timestamp_ms)?;
            return Ok(None);
        }

        let Some(collector) = self.proposals.get_mut(&support.proposal_id) else {
            return Ok(None);
        };

        if !support_matches_proposal(&support, &collector.proposal) {
            return Err(EvechainError::Consensus(
                "support commitments do not match proposal commitments".to_string(),
            ));
        }

        if !collector.supports.contains_key(&support.signer_id)
            && collector.supports.len() >= MAX_SUPPORTS_PER_PROPOSAL
        {
            return Err(EvechainError::Consensus(
                "too many supports for one proposal".to_string(),
            ));
        }
        collector
            .supports
            .entry(support.signer_id.clone())
            .or_insert(support.clone());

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
            .ok_or_else(|| EvechainError::NotFound(format!("proposal `{proposal_id}`")))?;

        collector.proposal.verify_digest_and_metadata()?;

        let signer_set_hash = membership.signer_set_hash()?;
        if collector.proposal.signer_set_hash != signer_set_hash {
            return Err(EvechainError::Consensus(format!(
                "proposal signer_set_hash `{}` != membership `{signer_set_hash}`",
                collector.proposal.signer_set_hash
            )));
        }
        let consensus_parameters_hash = membership.consensus_parameters_hash()?;
        if collector.proposal.consensus_parameters_hash != consensus_parameters_hash {
            return Err(EvechainError::Consensus(format!(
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
                        return Err(EvechainError::Consensus(format!(
                            "duplicate public key across supports for proposal `{proposal_id}`"
                        )));
                    }
                    approving_weight =
                        approving_weight.checked_add(val.weight).ok_or_else(|| {
                            EvechainError::Consensus("approving quorum weight overflow".to_string())
                        })?;
                    approving_supports.push(support.clone());
                }
            }
        }

        let bps = membership.quorum_threshold_bps();
        if !(DEFAULT_BFT_QUORUM_BPS..=10_000).contains(&bps) {
            return Err(EvechainError::Consensus(format!(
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


#[cfg(test)]
mod bounded_buffer_tests {
    use super::*;

    fn orphan_support(proposal_id: &str, signer_id: &str) -> ConsensusSupport {
        ConsensusSupport {
            proposal_id: proposal_id.to_string(),
            proposal_digest: "digest".to_string(),
            network_id: "network".to_string(),
            genesis_commitment: "genesis".to_string(),
            protocol_version: PROTOCOL_VERSION.to_string(),
            height: 1,
            round: 1,
            epoch: 1,
            signer_set_hash: "signers".to_string(),
            consensus_parameters_hash: "params".to_string(),
            parent_commitment: "parent".to_string(),
            pre_state_root: "before".to_string(),
            post_state_root: "after".to_string(),
            operation_scope: "scope".to_string(),
            support_phase: SupportPhase::Commit,
            signer_id: signer_id.to_string(),
            signer_pubkey_hex: String::new(),
            approve: true,
            timestamp_ms: 1,
            signature: String::new(),
        }
    }

    #[test]
    fn orphan_supports_are_deduplicated_and_expire() {
        let mut tracker = QuorumTracker::new();
        tracker
            .buffer_orphan_support(orphan_support("proposal-a", "signer-a"), 10)
            .unwrap();
        tracker
            .buffer_orphan_support(orphan_support("proposal-a", "signer-a"), 11)
            .unwrap();
        assert_eq!(tracker.orphan_support_count(), 1);

        tracker.expire_orphan_supports(10 + ORPHAN_SUPPORT_TTL_MS + 1);
        assert_eq!(tracker.orphan_support_count(), 0);
        assert!(tracker.orphan_supports.is_empty());
    }

    #[test]
    fn orphan_support_capacity_is_bounded() {
        let mut tracker = QuorumTracker::new();
        for index in 0..MAX_ORPHAN_SUPPORTS {
            tracker
                .buffer_orphan_support(
                    orphan_support("proposal-a", &format!("signer-{index}")),
                    100,
                )
                .unwrap();
        }
        assert_eq!(tracker.orphan_support_count(), MAX_ORPHAN_SUPPORTS);
        assert!(tracker
            .buffer_orphan_support(
                orphan_support("proposal-a", "signer-overflow"),
                100,
            )
            .is_err());
    }

    #[test]
    fn round_cleanup_releases_orphan_buffers() {
        let mut tracker = QuorumTracker::new();
        tracker
            .buffer_orphan_support(orphan_support("proposal-a", "signer-a"), 100)
            .unwrap();
        tracker.clear_pending();
        assert!(tracker.orphan_supports.is_empty());
        assert_eq!(tracker.orphan_support_count(), 0);
    }
}
