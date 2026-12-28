use evechain_types::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

fn default_signer_epoch() -> u64 {
    1
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenesisConfig {
    pub network_id: String,
    pub network_name: String,
    pub profile: NetworkProfile,
    pub protocol_version: String,
    #[serde(default)]
    pub web4_enabled: bool,
    pub genesis_timestamp_ms: u64,
    #[serde(default = "default_signer_epoch")]
    pub genesis_epoch: u64,
    pub initial_signers: Vec<ConsensusSigner>,
    pub allow_bootstrap_atlas: bool,
    #[serde(default)]
    pub drain_policy: DrainPolicy,
    #[serde(default)]
    pub consensus_parameters: NetworkConsensusParameters,
}

impl GenesisConfig {
    pub fn for_profile(
        profile: NetworkProfile,
        network_id: impl Into<String>,
        network_name: impl Into<String>,
        signers: Vec<ConsensusSigner>,
    ) -> Self {
        Self {
            network_id: network_id.into(),
            network_name: network_name.into(),
            profile,
            protocol_version: PROTOCOL_VERSION.to_string(),
            web4_enabled: true,
            genesis_timestamp_ms: 1_764_150_000_000,
            genesis_epoch: 1,
            initial_signers: signers,
            allow_bootstrap_atlas: profile.allows_dev_atlas_fixture(),
            drain_policy: DrainPolicy::unconfigured(),
            consensus_parameters: NetworkConsensusParameters::default(),
        }
    }

    /// Enable the Web4 state commitment for a coordinated network upgrade.
    /// This flag is committed into genesis so legacy binaries cannot silently
    /// join a network that has activated Web4 state semantics.
    pub fn with_web4_enabled(mut self, enabled: bool) -> Self {
        self.web4_enabled = enabled;
        self
    }

    pub fn with_drain_policy(mut self, policy: DrainPolicy) -> Self {
        self.drain_policy = policy;
        self
    }

    pub fn with_consensus_parameters(
        mut self,
        consensus_parameters: NetworkConsensusParameters,
    ) -> EResult<Self> {
        consensus_parameters.validate()?;
        self.consensus_parameters = consensus_parameters;
        Ok(self)
    }

    pub fn consensus_context(&self) -> EResult<ConsensusVerificationContext> {
        self.consensus_context_for_epoch(self.genesis_epoch)
    }

    pub fn consensus_context_for_epoch(&self, epoch: u64) -> EResult<ConsensusVerificationContext> {
        self.validate()?;
        let genesis_commitment = self.commitment_hash()?;
        ConsensusVerificationContext::new(
            self.network_id.clone(),
            genesis_commitment,
            self.protocol_version.clone(),
            Some(epoch),
            self.consensus_parameters.clone(),
        )
    }

    pub fn validate(&self) -> EResult<()> {
        if self.network_id.trim().is_empty() {
            return Err(EvechainError::Validation(
                "genesis network_id cannot be empty".to_string(),
            ));
        }
        if !is_protocol_version_supported(&self.protocol_version) {
            return Err(EvechainError::ProfileMismatch(format!(
                "genesis protocol_version `{}` != `{PROTOCOL_VERSION}`",
                self.protocol_version
            )));
        }
        if self.genesis_epoch == 0 {
            return Err(EvechainError::Consensus(
                "genesis_epoch must be >= 1".to_string(),
            ));
        }
        self.drain_policy.validate()?;
        self.consensus_parameters.validate()?;
        if !self.initial_signers.is_empty() {
            validate_signer_set(&self.initial_signers)?;
        }
        Ok(())
    }

    /// Enforce the minimum independent supporting set needed for the declared
    /// one-third Byzantine fault assumption in live genesis.
    pub fn validate_live_safety(&self) -> EResult<()> {
        if self.profile != NetworkProfile::Live {
            return Ok(());
        }
        const MIN_LIVE_SIGNERS: usize = 4;
        if self.initial_signers.is_empty() {
            return Err(EvechainError::Consensus(
                "LIVE genesis requires an explicit initial signer set".to_string(),
            ));
        }
        validate_signer_set(&self.initial_signers)?;
        let active: Vec<&ConsensusSigner> = self
            .initial_signers
            .iter()
            .filter(|signer| signer.active)
            .collect();
        if active.len() < MIN_LIVE_SIGNERS {
            return Err(EvechainError::Consensus(format!(
                "LIVE genesis requires at least {} active signers; found {}",
                MIN_LIVE_SIGNERS,
                active.len()
            )));
        }

        let mut seen_node_ids = BTreeSet::new();
        for signer in &self.initial_signers {
            if !seen_node_ids.insert(signer.node_id.as_str()) {
                return Err(EvechainError::Consensus(format!(
                    "LIVE genesis reuses node identity {} across signers",
                    signer.node_id
                )));
            }
        }

        let total_weight = active.iter().try_fold(0u64, |sum, signer| {
            sum.checked_add(signer.weight)
                .ok_or_else(|| EvechainError::Consensus("LIVE signer weight overflow".to_string()))
        })?;
        if total_weight == 0 {
            return Err(EvechainError::Consensus(
                "LIVE genesis requires positive active signer weight".to_string(),
            ));
        }
        for signer in active {
            if (signer.weight as u128) * 3 > total_weight as u128 {
                return Err(EvechainError::Consensus(format!(
                    "LIVE signer {} exceeds one-third of active supporting weight",
                    signer.signer_id
                )));
            }
        }
        Ok(())
    }

    pub fn commitment_hash(&self) -> EResult<String> {
        let mut sorted_signers = self.initial_signers.clone();
        sorted_signers.sort_by(|a, b| a.signer_id.cmp(&b.signer_id));
        let mut obj = serde_json::json!({
            "allow_bootstrap_atlas": self.allow_bootstrap_atlas,
            "consensus_parameters": self.consensus_parameters,
            "drain_policy": self.drain_policy,
            "genesis_epoch": self.genesis_epoch,
            "genesis_timestamp_ms": self.genesis_timestamp_ms,
            "initial_signers": sorted_signers,
            "network_id": self.network_id,
            "network_name": self.network_name,
            "profile": self.profile,
            "protocol_version": self.protocol_version,
        });
        if self.web4_enabled {
            let root = obj.as_object_mut().ok_or_else(|| {
                EvechainError::Serialization("genesis commitment must be a JSON object".to_string())
            })?;
            root.insert("web4_enabled".to_string(), serde_json::Value::Bool(true));
        }
        Ok(blake3_hex(&canonical_json_bytes(&obj)?))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignerEpochTransition {
    #[serde(default = "default_signer_epoch")]
    pub prev_epoch: u64,
    pub epoch: u64,
    pub height: u64,
    pub prev_signer_set_hash: String,
    pub new_signer_set_hash: String,
    #[serde(default)]
    pub consensus_parameters_hash: String,
    #[serde(default)]
    pub transition_payload_digest: String,
    pub new_signers: Vec<ConsensusSigner>,
    #[serde(default)]
    pub new_signer_acceptances: BTreeMap<String, String>,
    #[serde(default)]
    pub transition_event_id: String,
    #[serde(default)]
    pub transition_event_hash: String,
    /// The ordinary commit QC that certified the transition event. Stored for
    /// historical membership verification, but excluded from state-root hashing.
    #[serde(default)]
    pub transition_certificate: Option<QuorumCertificate>,
}

impl SignerEpochTransition {
    pub fn compute_transition_payload_digest(&self) -> EResult<String> {
        let mut sorted_signers = self.new_signers.clone();
        sorted_signers.sort_by(|a, b| a.signer_id.cmp(&b.signer_id));
        let obj = serde_json::json!({
            "consensus_parameters_hash": self.consensus_parameters_hash,
            "domain": DOM_EPOCH_TRANSITION_V1,
            "epoch": self.epoch,
            "height": self.height,
            "new_signer_set_hash": self.new_signer_set_hash,
            "new_signers": sorted_signers,
            "prev_epoch": self.prev_epoch,
            "prev_signer_set_hash": self.prev_signer_set_hash,
        });
        let mut obj = obj;
        if !self.new_signer_acceptances.is_empty() {
            obj["new_signer_acceptances"] = serde_json::to_value(&self.new_signer_acceptances)
                .map_err(|error| EvechainError::Serialization(error.to_string()))?;
        }
        Ok(blake3_hex(&canonical_json_bytes(&obj)?))
    }

    pub fn finalize_payload_digest(&mut self) -> EResult<()> {
        self.transition_payload_digest = self.compute_transition_payload_digest()?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateSnapshot {
    pub snapshot_id: String,
    pub height: u64,
    pub logical_clock: u64,
    pub state_root: String,
    pub replay_hash: String,
    pub event_count: usize,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkLedgerState {
    pub network_id: String,
    pub profile: NetworkProfile,
    pub protocol_version: String,
    #[serde(default)]
    pub web4_enabled: bool,
    #[serde(default)]
    pub genesis_commitment: String,
    pub height: u64,
    pub logical_clock: u64,
    #[serde(default = "default_signer_epoch")]
    pub signer_epoch: u64,
    #[serde(default)]
    pub signers: Vec<ConsensusSigner>,
    #[serde(default)]
    pub signer_membership_history: Vec<SignerEpochTransition>,
    #[serde(default)]
    pub pending_protocol_upgrade: Option<ProtocolUpgradeSchedule>,
    #[serde(default)]
    pub protocol_upgrade_history: Vec<ProtocolUpgradeRecord>,
    #[serde(default)]
    pub storage_agreements: BTreeMap<String, StorageAgreement>,
    #[serde(default)]
    pub storage_challenges: BTreeMap<String, StorageChallenge>,
    #[serde(default)]
    pub storage_proof_receipts: BTreeMap<String, StorageProofReceipt>,
    #[serde(default)]
    pub drain_policy: DrainPolicy,
    #[serde(default)]
    pub consensus_parameters: NetworkConsensusParameters,
    #[serde(default)]
    pub consensus_parameters_hash: String,
    #[serde(default)]
    pub last_proposal_digest: String,
    #[serde(default)]
    pub event_history_root: String,
    pub spaces: BTreeMap<String, SpaceEntity>,
    pub regions: BTreeMap<String, RegionEntity>,
    pub wallets: BTreeMap<String, WalletEntity>,
    pub tokens: BTreeMap<String, TokenEntity>,
    /// Keyed by "{token_id}::{wallet_id}"
    pub balances: BTreeMap<String, TokenBalanceRecord>,
    pub contracts: BTreeMap<String, VContractEntity>,
    pub loans: BTreeMap<String, VLoanEntity>,
    /// Optional vector-economy registries. Empty maps are omitted from legacy state roots.
    #[serde(default)]
    pub resource_dimensions: BTreeMap<String, ResourceDimension>,
    #[serde(default)]
    pub resource_balances: BTreeMap<String, ResourceVectorBalance>,
    #[serde(default)]
    pub resource_market_orders: BTreeMap<String, ResourceMarketOrder>,
    #[serde(default)]
    pub resource_market_trades: BTreeMap<String, ResourceMarketTrade>,
    #[serde(default)]
    pub auth_ratio_accruals: BTreeMap<String, AuthRatioAccrualState>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub wallet_reputation_evidence: BTreeMap<String, WalletReputationEvidence>,
    #[serde(default)]
    pub stakes: BTreeMap<String, StakePosition>,
    #[serde(default)]
    pub projections: BTreeMap<String, ProjectionPosition>,
    #[serde(default)]
    pub insurance_pools: BTreeMap<String, InsurancePool>,
    #[serde(default)]
    pub insurance_coverages: BTreeMap<String, InsuranceCoverage>,
    #[serde(default)]
    pub loan_obligations: BTreeMap<String, LoanObligationTag>,
    #[serde(default)]
    pub deeco_economies: BTreeMap<String, DeEcoEconomy>,
    pub participants: BTreeMap<String, ParticipantRecord>,
    pub nodes: BTreeMap<String, NodeRecord>,
    #[serde(default)]
    pub persons: BTreeMap<String, PersonIdentity>,
    #[serde(default)]
    pub entities: BTreeMap<String, EntityRecord>,
    #[serde(default)]
    pub agents: BTreeMap<String, AgentIdentity>,
    #[serde(default)]
    pub agent_assignments: BTreeMap<String, AgentAssignment>,
    #[serde(default)]
    pub capability_grants: BTreeMap<String, CapabilityGrant>,
    pub programs: BTreeMap<String, ProgramSubmission>,
    pub events: Vec<LedgerEvent>,
    pub certificates: BTreeMap<String, QuorumCertificate>,
    pub challenges: BTreeMap<String, ParticipantChallenge>,
    /// Keyed by actor_pubkey -> highest accepted nonce
    pub actor_nonces: BTreeMap<String, u64>,
    pub seen_request_ids: BTreeSet<String>,
    #[serde(default)]
    pub used_wallet_pop_nonces: BTreeSet<String>,
    /// Transactions / program_ids indexed by tx_id
    pub transactions: BTreeMap<String, TransactionReceipt>,
    pub snapshots: Vec<StateSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionReceipt {
    pub tx_id: String,
    pub request_id: String,
    pub actor_pubkey: String,
    pub operation: String,
    pub status: ProgramLifecycleStatus,
    pub event_ids: Vec<String>,
    pub certificate_id: Option<String>,
    pub state_root: String,
    pub error: Option<String>,
    pub timestamp_ms: u64,
}

impl NetworkLedgerState {
    pub fn try_new(genesis: &GenesisConfig) -> EResult<Self> {
        genesis.validate()?;
        let genesis_commitment = genesis.commitment_hash()?;
        let consensus_parameters_hash = genesis.consensus_parameters.parameters_hash()?;
        let initial_event_root = blake3_hex(DOM_EVENT_HISTORY_V1.as_bytes());
        Ok(Self {
            network_id: genesis.network_id.clone(),
            profile: genesis.profile,
            protocol_version: genesis.protocol_version.clone(),
            web4_enabled: genesis.web4_enabled,
            genesis_commitment: genesis_commitment.clone(),
            height: 0,
            logical_clock: 0,
            signer_epoch: genesis.genesis_epoch,
            signers: genesis.initial_signers.clone(),
            signer_membership_history: Vec::new(),
            pending_protocol_upgrade: None,
            protocol_upgrade_history: Vec::new(),
            storage_agreements: BTreeMap::new(),
            storage_challenges: BTreeMap::new(),
            storage_proof_receipts: BTreeMap::new(),
            drain_policy: genesis.drain_policy.clone(),
            consensus_parameters: genesis.consensus_parameters.clone(),
            consensus_parameters_hash,
            last_proposal_digest: genesis_commitment,
            event_history_root: initial_event_root,
            spaces: BTreeMap::new(),
            regions: BTreeMap::new(),
            wallets: BTreeMap::new(),
            tokens: BTreeMap::new(),
            balances: BTreeMap::new(),
            contracts: BTreeMap::new(),
            loans: BTreeMap::new(),
            resource_dimensions: BTreeMap::new(),
            resource_balances: BTreeMap::new(),
            resource_market_orders: BTreeMap::new(),
            resource_market_trades: BTreeMap::new(),
            auth_ratio_accruals: BTreeMap::new(),
            wallet_reputation_evidence: BTreeMap::new(),
            stakes: BTreeMap::new(),
            projections: BTreeMap::new(),
            insurance_pools: BTreeMap::new(),
            insurance_coverages: BTreeMap::new(),
            loan_obligations: BTreeMap::new(),
            deeco_economies: BTreeMap::new(),
            participants: BTreeMap::new(),
            nodes: BTreeMap::new(),
            persons: BTreeMap::new(),
            entities: BTreeMap::new(),
            agents: BTreeMap::new(),
            agent_assignments: BTreeMap::new(),
            capability_grants: BTreeMap::new(),
            programs: BTreeMap::new(),
            events: Vec::new(),
            certificates: BTreeMap::new(),
            challenges: BTreeMap::new(),
            actor_nonces: BTreeMap::new(),
            seen_request_ids: BTreeSet::new(),
            used_wallet_pop_nonces: BTreeSet::new(),
            transactions: BTreeMap::new(),
            snapshots: Vec::new(),
        })
    }

    pub fn consensus_context(&self) -> EResult<ConsensusVerificationContext> {
        let ctx = ConsensusVerificationContext::new(
            self.network_id.clone(),
            self.genesis_commitment.clone(),
            self.protocol_version.clone(),
            Some(self.signer_epoch),
            self.consensus_parameters.clone(),
        )?;
        if !self.consensus_parameters_hash.is_empty()
            && self.consensus_parameters_hash != ctx.consensus_parameters_hash
        {
            return Err(EvechainError::Consensus(format!(
                "state consensus_parameters_hash `{}` != computed `{}`",
                self.consensus_parameters_hash, ctx.consensus_parameters_hash
            )));
        }
        Ok(ctx)
    }

    pub fn new(genesis: &GenesisConfig) -> Self {
        Self::try_new(genesis).expect("invalid GenesisConfig passed to NetworkLedgerState::new")
    }

    pub fn balance_key(token_id: &str, wallet_id: &str) -> String {
        format!("{token_id}::{wallet_id}")
    }

    pub fn get_balance(&self, token_id: &str, wallet_id: &str) -> Option<&TokenBalanceRecord> {
        self.balances.get(&Self::balance_key(token_id, wallet_id))
    }

    pub fn latest_event_hash(&self) -> Option<String> {
        self.events.last().map(|e| e.event_hash.clone())
    }

    pub fn expected_parent_commitment(&self) -> String {
        if self.height == 0 || self.last_proposal_digest.trim().is_empty() {
            self.genesis_commitment.clone()
        } else {
            self.last_proposal_digest.clone()
        }
    }

    pub fn compute_event_history_root(&self) -> String {
        let mut h = blake3::Hasher::new();
        h.update(DOM_EVENT_HISTORY_V1.as_bytes());
        h.update(b":");
        for ev in &self.events {
            h.update(ev.sequence.to_le_bytes().as_slice());
            h.update(b":");
            h.update(ev.event_id.as_bytes());
            h.update(b":");
            h.update(ev.event_hash.as_bytes());
            h.update(b"|");
        }
        h.finalize().to_hex().to_string()
    }

    pub fn compute_state_root(&self) -> EResult<String> {
        let mut sorted_signers = self.signers.clone();
        sorted_signers.sort_by(|a, b| a.signer_id.cmp(&b.signer_id));
        let signer_history_commitments: Vec<serde_json::Value> = self
            .signer_membership_history
            .iter()
            .map(|transition| {
                serde_json::json!({
                    "consensus_parameters_hash": transition.consensus_parameters_hash,
                    "epoch": transition.epoch,
                    "height": transition.height,
                    "new_signer_acceptances": transition.new_signer_acceptances,
                    "new_signer_set_hash": transition.new_signer_set_hash,
                    "new_signers": transition.new_signers,
                    "prev_epoch": transition.prev_epoch,
                    "prev_signer_set_hash": transition.prev_signer_set_hash,
                    "transition_payload_digest": transition.transition_payload_digest,
                })
            })
            .collect();
        let mut root_obj = serde_json::json!({
            "actor_nonces": self.actor_nonces,
            "balances": self.balances,
            "consensus_parameters": self.consensus_parameters,
            "consensus_parameters_hash": self.consensus_parameters_hash,
            "contracts": self.contracts,
            "drain_policy": self.drain_policy,
            "genesis_commitment": self.genesis_commitment,
            "height": self.height,
            "loans": self.loans,
            "logical_clock": self.logical_clock,
            "network_id": self.network_id,
            "nodes": self.nodes,
            "participants": self.participants,
            "profile": self.profile,
            "protocol_version": self.protocol_version,
            "regions": self.regions,
            "seen_request_ids": self.seen_request_ids,
            "spaces": self.spaces,
            "tokens": self.tokens,
            "used_wallet_pop_nonces": self.used_wallet_pop_nonces,
            "signer_epoch": self.signer_epoch,
            "signer_membership_history": signer_history_commitments,
            "signers": sorted_signers,
            "wallets": self.wallets,
        });
        if self.pending_protocol_upgrade.is_some()
            || !self.protocol_upgrade_history.is_empty()
            || !self.storage_agreements.is_empty()
            || !self.storage_challenges.is_empty()
            || !self.storage_proof_receipts.is_empty()
        {
            let root_map = root_obj.as_object_mut().ok_or_else(|| {
                EvechainError::Serialization("state root must be a JSON object".to_string())
            })?;
            root_map.insert(
                "pending_protocol_upgrade".to_string(),
                serde_json::to_value(&self.pending_protocol_upgrade)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "protocol_upgrade_history".to_string(),
                serde_json::to_value(&self.protocol_upgrade_history)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "storage_agreements".to_string(),
                serde_json::to_value(&self.storage_agreements)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "storage_challenges".to_string(),
                serde_json::to_value(&self.storage_challenges)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "storage_proof_receipts".to_string(),
                serde_json::to_value(&self.storage_proof_receipts)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
        }
        if !self.wallet_reputation_evidence.is_empty() {
            let root_map = root_obj.as_object_mut().ok_or_else(|| {
                EvechainError::Serialization("state root must be a JSON object".to_string())
            })?;
            root_map.insert(
                "wallet_reputation_evidence".to_string(),
                serde_json::to_value(&self.wallet_reputation_evidence)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
        }
        if !self.deeco_economies.is_empty() {
            let root_map = root_obj.as_object_mut().ok_or_else(|| {
                EvechainError::Serialization("state root must be a JSON object".to_string())
            })?;
            root_map.insert(
                "deeco_economies".to_string(),
                serde_json::to_value(&self.deeco_economies)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
        }
        if !self.resource_dimensions.is_empty()
            || !self.resource_balances.is_empty()
            || !self.stakes.is_empty()
            || !self.projections.is_empty()
            || !self.insurance_pools.is_empty()
            || !self.insurance_coverages.is_empty()
            || !self.loan_obligations.is_empty()
            || !self.resource_market_orders.is_empty()
            || !self.resource_market_trades.is_empty()
            || !self.auth_ratio_accruals.is_empty()
        {
            let root_map = root_obj.as_object_mut().ok_or_else(|| {
                EvechainError::Serialization("state root must be a JSON object".to_string())
            })?;
            root_map.insert(
                "resource_dimensions".to_string(),
                serde_json::to_value(&self.resource_dimensions)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "resource_balances".to_string(),
                serde_json::to_value(&self.resource_balances)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "stakes".to_string(),
                serde_json::to_value(&self.stakes)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "projections".to_string(),
                serde_json::to_value(&self.projections)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "insurance_pools".to_string(),
                serde_json::to_value(&self.insurance_pools)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "insurance_coverages".to_string(),
                serde_json::to_value(&self.insurance_coverages)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "loan_obligations".to_string(),
                serde_json::to_value(&self.loan_obligations)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            if !self.resource_market_orders.is_empty() || !self.resource_market_trades.is_empty() {
                root_map.insert(
                    "resource_market_orders".to_string(),
                    serde_json::to_value(&self.resource_market_orders)
                        .map_err(|error| EvechainError::Serialization(error.to_string()))?,
                );
                root_map.insert(
                    "resource_market_trades".to_string(),
                    serde_json::to_value(&self.resource_market_trades)
                        .map_err(|error| EvechainError::Serialization(error.to_string()))?,
                );
            }
            if !self.auth_ratio_accruals.is_empty() {
                root_map.insert(
                    "auth_ratio_accruals".to_string(),
                    serde_json::to_value(&self.auth_ratio_accruals)
                        .map_err(|error| EvechainError::Serialization(error.to_string()))?,
                );
            }
        }
        // Preserve historical v2 state roots when the optional Web4 registry is
        // empty. Once Web4 records exist, all registry maps become consensus state.
        if self.web4_enabled
            || !self.persons.is_empty()
            || !self.entities.is_empty()
            || !self.agents.is_empty()
            || !self.agent_assignments.is_empty()
            || !self.capability_grants.is_empty()
        {
            let root_map = root_obj.as_object_mut().ok_or_else(|| {
                EvechainError::Serialization("state root must be a JSON object".to_string())
            })?;
            root_map.insert(
                "persons".to_string(),
                serde_json::to_value(&self.persons)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "entities".to_string(),
                serde_json::to_value(&self.entities)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "agents".to_string(),
                serde_json::to_value(&self.agents)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "agent_assignments".to_string(),
                serde_json::to_value(&self.agent_assignments)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "capability_grants".to_string(),
                serde_json::to_value(&self.capability_grants)
                    .map_err(|error| EvechainError::Serialization(error.to_string()))?,
            );
            root_map.insert(
                "web4_enabled".to_string(),
                serde_json::Value::Bool(self.web4_enabled),
            );
        }
        let bytes = canonical_json_bytes(&root_obj)?;
        Ok(blake3_hex(&bytes))
    }

    pub fn compute_replay_hash(&self) -> String {
        let mut h = blake3::Hasher::new();
        h.update(b"vnetwork/replay-v1:");
        for ev in &self.events {
            h.update(ev.event_hash.as_bytes());
            h.update(b"|");
        }
        h.finalize().to_hex().to_string()
    }
}

#[cfg(test)]
mod web4_genesis_tests {
    use super::*;

    #[test]
    fn new_network_genesis_enables_and_commits_web4() -> EResult<()> {
        let web4 = GenesisConfig::for_profile(
            NetworkProfile::Sandbox,
            "vector-web4-genesis-test",
            "Web4 Genesis Test",
            Vec::new(),
        );
        assert!(web4.web4_enabled);

        let legacy = web4.clone().with_web4_enabled(false);
        assert!(!legacy.web4_enabled);
        assert_ne!(legacy.commitment_hash()?, web4.commitment_hash()?);

        let legacy_state = NetworkLedgerState::try_new(&legacy)?;
        let web4_state = NetworkLedgerState::try_new(&web4)?;
        assert_ne!(
            legacy_state.compute_state_root()?,
            web4_state.compute_state_root()?
        );
        Ok(())
    }

    #[test]
    fn legacy_genesis_without_web4_field_deserializes_as_disabled() -> EResult<()> {
        let legacy = GenesisConfig::for_profile(
            NetworkProfile::Beta,
            "vector-web4-legacy-test",
            "Web4 Legacy Test",
            Vec::new(),
        )
        .with_web4_enabled(false);
        let mut value = serde_json::to_value(&legacy)
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
        let object = value.as_object_mut().ok_or_else(|| {
            EvechainError::Serialization("genesis serialization must be an object".to_string())
        })?;
        object.remove("web4_enabled");
        let restored: GenesisConfig = serde_json::from_value(value)
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
        assert!(!restored.web4_enabled);
        assert_eq!(legacy.commitment_hash()?, restored.commitment_hash()?);
        Ok(())
    }
}
