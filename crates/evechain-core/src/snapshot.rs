use crate::consensus_gate::{
    verify_membership_chain_from_genesis, verify_quorum_certificate_strict,
};
use crate::events::verify_event_chain;
use crate::state::{GenesisConfig, NetworkLedgerState, SignerEpochTransition, StateSnapshot};
use crate::supply::verify_token_supply_conservation;
use evechain_types::*;
use serde::{Deserialize, Serialize};

pub fn create_snapshot(
    state: &mut NetworkLedgerState,
    timestamp_ms: u64,
) -> EResult<StateSnapshot> {
    let state_root = state.compute_state_root()?;
    let replay_hash = state.compute_replay_hash();
    let seed = format!(
        "{}:{}:{}:{}",
        state.network_id, state.height, state.logical_clock, state_root
    );
    let snapshot_id = format!("snap_{}", &blake3_hex(seed.as_bytes())[..20]);
    let snap = StateSnapshot {
        snapshot_id,
        height: state.height,
        logical_clock: state.logical_clock,
        state_root,
        replay_hash,
        event_count: state.events.len(),
        created_at_ms: timestamp_ms,
    };
    state.snapshots.push(snap.clone());
    Ok(snap)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CertifiedCheckpoint {
    pub checkpoint_version: u16,
    pub checkpoint_id: String,
    pub network_id: String,
    pub genesis_commitment: String,
    pub protocol_version: String,
    #[serde(default)]
    pub consensus_parameters: NetworkConsensusParameters,
    #[serde(default)]
    pub consensus_parameters_hash: String,
    pub height: u64,
    pub proposal_digest: String,
    pub parent_commitment: String,
    pub state_root: String,
    pub event_history_root: String,
    pub signer_set_epoch: u64,
    pub signer_set_hash: String,
    pub quorum_certificate: QuorumCertificate,
    #[serde(default)]
    pub signer_epoch_chain: Vec<SignerEpochTransition>,
    pub state: NetworkLedgerState,
    pub created_at_ms: u64,
}

impl CertifiedCheckpoint {
    #[allow(clippy::too_many_arguments)]
    fn compute_checkpoint_seed_id(
        network_id: &str,
        genesis_commitment: &str,
        protocol_version: &str,
        consensus_parameters_hash: &str,
        height: u64,
        proposal_digest: &str,
        parent_commitment: &str,
        state_root: &str,
        event_history_root: &str,
        signer_set_epoch: u64,
        signer_set_hash: &str,
        qc_id: &str,
    ) -> EResult<String> {
        let checkpoint_seed = serde_json::json!({
            "checkpoint_version": CHECKPOINT_VERSION,
            "consensus_parameters_hash": consensus_parameters_hash,
            "domain": DOM_CHECKPOINT_V1,
            "event_history_root": event_history_root,
            "genesis_commitment": genesis_commitment,
            "height": height,
            "network_id": network_id,
            "parent_commitment": parent_commitment,
            "proposal_digest": proposal_digest,
            "protocol_version": protocol_version,
            "qc_id": qc_id,
            "state_root": state_root,
            "signer_set_epoch": signer_set_epoch,
            "signer_set_hash": signer_set_hash,
        });
        let digest = blake3_hex(&canonical_json_bytes(&checkpoint_seed)?);
        Ok(format!("ckpt_{}_{}", height, digest))
    }

    pub fn build(
        state: &NetworkLedgerState,
        latest_qc: &QuorumCertificate,
        proposal_digest: &str,
        parent_commitment: &str,
        timestamp_ms: u64,
    ) -> EResult<Self> {
        if state.height == 0 {
            return Err(EvechainError::Consensus(
                "cannot create certified checkpoint at genesis height 0 without finalized QC"
                    .to_string(),
            ));
        }
        let consensus_parameters_hash = state.consensus_parameters.parameters_hash()?;
        if !state.consensus_parameters_hash.is_empty()
            && state.consensus_parameters_hash != consensus_parameters_hash
        {
            return Err(EvechainError::Consensus(
                "state consensus_parameters_hash diverges from consensus_parameters".to_string(),
            ));
        }
        let state_root = state.compute_state_root()?;
        let event_history_root = state.compute_event_history_root();
        let signer_set_hash = validate_signer_set(&state.signers)?;
        let checkpoint_id = Self::compute_checkpoint_seed_id(
            &state.network_id,
            &state.genesis_commitment,
            &state.protocol_version,
            &consensus_parameters_hash,
            state.height,
            proposal_digest,
            parent_commitment,
            &state_root,
            &event_history_root,
            state.signer_epoch,
            &signer_set_hash,
            &latest_qc.certificate_id,
        )?;
        Ok(Self {
            checkpoint_version: CHECKPOINT_VERSION,
            checkpoint_id,
            network_id: state.network_id.clone(),
            genesis_commitment: state.genesis_commitment.clone(),
            protocol_version: state.protocol_version.clone(),
            consensus_parameters: state.consensus_parameters.clone(),
            consensus_parameters_hash,
            height: state.height,
            proposal_digest: proposal_digest.to_string(),
            parent_commitment: parent_commitment.to_string(),
            state_root,
            event_history_root,
            signer_set_epoch: state.signer_epoch,
            signer_set_hash,
            quorum_certificate: latest_qc.clone(),
            signer_epoch_chain: state.signer_membership_history.clone(),
            state: state.clone(),
            created_at_ms: timestamp_ms,
        })
    }

    pub fn verify(&self, genesis: &GenesisConfig) -> EResult<()> {
        if self.checkpoint_version != CHECKPOINT_VERSION {
            return Err(EvechainError::Storage(format!(
                "unsupported checkpoint_version {}; expected {CHECKPOINT_VERSION}",
                self.checkpoint_version
            )));
        }
        genesis.validate()?;
        let expected_genesis_commitment = genesis.commitment_hash()?;
        let expected_params_hash = genesis.consensus_parameters.parameters_hash()?;
        if self.genesis_commitment != expected_genesis_commitment {
            return Err(EvechainError::ProfileMismatch(format!(
                "checkpoint genesis_commitment `{}` != expected `{expected_genesis_commitment}`",
                self.genesis_commitment
            )));
        }
        if self.network_id != genesis.network_id
            || self.state.protocol_version != self.protocol_version
            || !is_protocol_version_supported(&self.protocol_version)
        {
            return Err(EvechainError::ProfileMismatch(
                "checkpoint network identity or active protocol version is invalid".to_string(),
            ));
        }
        if self.consensus_parameters != genesis.consensus_parameters
            || self.consensus_parameters_hash != expected_params_hash
        {
            return Err(EvechainError::Consensus(
                "checkpoint consensus parameters do not match genesis policy".to_string(),
            ));
        }
        if self.state.network_id != genesis.network_id
            || self.state.profile != genesis.profile
            || self.state.protocol_version != self.protocol_version
            || self.state.genesis_commitment != expected_genesis_commitment
            || self.state.consensus_parameters != genesis.consensus_parameters
            || self.state.consensus_parameters_hash != expected_params_hash
        {
            return Err(EvechainError::ProfileMismatch(
                "checkpoint embedded ledger state metadata does not match its authenticated header"
                    .to_string(),
            ));
        }
        if self.height == 0 || self.state.height != self.height {
            return Err(EvechainError::Storage(format!(
                "checkpoint height mismatch: header {}, state {}",
                self.height, self.state.height
            )));
        }
        if self.proposal_digest.len() != 64 || self.parent_commitment.trim().is_empty() {
            return Err(EvechainError::Storage(
                "checkpoint missing full proposal_digest or parent_commitment".to_string(),
            ));
        }

        // The checkpoint's active protocol may be newer than genesis. Accept it only
        // when the complete event history deterministically replays the quorum-approved
        // upgrade activation and produces the exact embedded state commitment.
        let replay_report = crate::replay::verify_replay_equivalence(&self.state, genesis)?;
        if !replay_report.valid {
            return Err(EvechainError::Storage(
                "checkpoint ledger state does not match deterministic replay from genesis"
                    .to_string(),
            ));
        }

        let expected_ckpt_id = Self::compute_checkpoint_seed_id(
            &self.network_id,
            &self.genesis_commitment,
            &self.protocol_version,
            &self.consensus_parameters_hash,
            self.height,
            &self.proposal_digest,
            &self.parent_commitment,
            &self.state_root,
            &self.event_history_root,
            self.signer_set_epoch,
            &self.signer_set_hash,
            &self.quorum_certificate.certificate_id,
        )?;
        if self.checkpoint_id != expected_ckpt_id {
            return Err(EvechainError::Storage(format!(
                "checkpoint_id `{}` != expected `{expected_ckpt_id}`",
                self.checkpoint_id
            )));
        }

        // Signer history remains rooted in the original genesis context. The
        // activation block itself is certified under the pre-upgrade protocol;
        // checkpoints at later heights use the newly active protocol version.
        let membership_ctx = genesis.consensus_context_for_epoch(self.signer_set_epoch)?;
        let qc_protocol_version = self
            .state
            .protocol_upgrade_history
            .iter()
            .find(|record| record.activated_height == self.height)
            .map(|record| record.schedule.from_protocol_version.as_str())
            .unwrap_or(self.protocol_version.as_str());
        let qc_ctx = ConsensusVerificationContext::new(
            self.network_id.clone(),
            expected_genesis_commitment.clone(),
            qc_protocol_version,
            Some(self.signer_set_epoch),
            self.consensus_parameters.clone(),
        )?;
        if self.signer_epoch_chain != self.state.signer_membership_history {
            return Err(EvechainError::Consensus(
                "checkpoint signer_epoch_chain diverges from embedded ledger membership history"
                    .to_string(),
            ));
        }

        // Verify genesis-rooted signer membership chain up to checkpoint epoch
        let proven_signers = verify_membership_chain_from_genesis(
            &genesis.initial_signers,
            genesis.genesis_epoch,
            &membership_ctx,
            &self.signer_epoch_chain,
            self.signer_set_epoch,
            &self.signer_set_hash,
            &self.state.signers,
        )?;

        // Verify QuorumCertificate against proven epoch signers and checkpoint commitments
        verify_quorum_certificate_strict(&self.quorum_certificate, &proven_signers, &qc_ctx)?;

        let qc = &self.quorum_certificate;
        if qc.height != self.height
            || qc.proposal_digest != self.proposal_digest
            || qc.parent_commitment != self.parent_commitment
            || qc.post_state_root != self.state_root
            || qc.signer_set_hash != self.signer_set_hash
            || qc.consensus_parameters_hash != self.consensus_parameters_hash
            || qc.epoch != self.signer_set_epoch
        {
            return Err(EvechainError::Consensus(
                "checkpoint quorum certificate does not match checkpoint commitments".to_string(),
            ));
        }

        // Verify deterministic state root, event history root, event hash chain, and supply invariants
        let computed_state_root = self.state.compute_state_root()?;
        if computed_state_root != self.state_root {
            return Err(EvechainError::Storage(format!(
                "checkpoint state_root mismatch: expected {}, computed {computed_state_root}",
                self.state_root
            )));
        }
        let computed_event_root = self.state.compute_event_history_root();
        if computed_event_root != self.event_history_root {
            return Err(EvechainError::Storage(format!(
                "checkpoint event_history_root mismatch: expected {}, computed {computed_event_root}",
                self.event_history_root
            )));
        }
        verify_event_chain(&self.state.events)?;
        for token_id in self.state.tokens.keys() {
            if !verify_token_supply_conservation(&self.state, token_id)? {
                return Err(EvechainError::Storage(format!(
                    "checkpoint token `{token_id}` failed supply conservation check"
                )));
            }
        }
        Ok(())
    }
}
