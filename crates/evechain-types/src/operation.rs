use crate::consensus::{ConsensusSigner, ProtocolUpgradeSchedule};
use crate::deeco::{DeEcoBasketItem, DeEcoPolicy, DeEcoShockType};
use crate::economy::VectorEconomyAction;
use crate::entity::WalletReputationEvidenceKind;
use crate::storage::{StorageAgreement, StorageChallenge, StorageProofResponse};
use crate::web4::{CapabilityGrant, EntityType, PrincipalRef};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", content = "payload")]
pub enum NetworkOperation {
    CreateSpace {
        name: String,
        visibility: String,
        ghost: bool,
    },
    CreateRegion {
        space_id: String,
        name: String,
        prefix: Option<String>,
        title: Option<String>,
        visibility: String,
        section: u64,
        ghost: bool,
    },
    CreateWallet {
        region_id: String,
        name: String,
        ghost: bool,
        #[serde(default)]
        approval_threshold: Option<u16>,
    },
    AuthorizeWalletKey {
        wallet_id: String,
        authorized_pubkey: String,
        role: String,
        #[serde(default)]
        permissions: Vec<String>,
        #[serde(default)]
        allowed_token_ids: Vec<String>,
        #[serde(default)]
        max_amount_per_op: Option<u128>,
        #[serde(default)]
        expires_at_ms: Option<u64>,
        #[serde(default)]
        pop_nonce: Option<String>,
        #[serde(default)]
        pop_signature: Option<String>,
        #[serde(default)]
        participant_identity: Option<String>,
    },
    RevokeWalletKey {
        wallet_id: String,
        target_pubkey: String,
    },
    RotateWalletKey {
        wallet_id: String,
        old_pubkey: String,
        new_pubkey: String,
        role: Option<String>,
        #[serde(default)]
        pop_nonce: Option<String>,
        #[serde(default)]
        pop_signature: Option<String>,
        #[serde(default)]
        participant_identity: Option<String>,
    },
    GrantParticipantScope {
        target_participant_id: String,
        level: String,
        target_id: Option<String>,
        expires_at_ms: Option<u64>,
    },
    RevokeParticipantScope {
        target_participant_id: String,
        level: String,
        target_id: Option<String>,
    },
    ReinstateParticipant {
        target_participant_id: String,
    },
    CreateToken {
        wallet_id: String,
        name: String,
        symbol: String,
        initial_supply: u128,
        max_supply: u128,
        #[serde(default)]
        unlimited_supply: bool,
        #[serde(default)]
        initial_compute: u128,
        auth_ratio_au: u128,
        energy: u128,
        drain_bps: u16,
        purpose: String,
        external_monetary_value: String,
        ghost: bool,
    },
    TransferToken {
        token_id: String,
        from_wallet_id: String,
        to_wallet_id: String,
        amount: u128,
        #[serde(default)]
        cosignatures: Vec<(String, String)>,
    },
    /// Transfer selected amounts of every canonical token-vector dimension.
    /// Fees apply only to Token; Compute, Energy and AuthRatio are conserved.
    TransferTokenVector {
        token_id: String,
        from_wallet_id: String,
        to_wallet_id: String,
        amount: crate::token::TokenVector,
        #[serde(default)]
        cosignatures: Vec<(String, String)>,
    },
    /// Signed liveness proof for an enrolled node. The operation envelope is
    /// participant-signed; node_signature is signed by the registered node key.
    NodeHeartbeat {
        node_id: String,
        sync_height: u64,
        node_signature: String,
    },
    UpdateWalletReceivePolicy {
        wallet_id: String,
        mode: String,
        #[serde(default)]
        allowed_senders: Vec<String>,
    },
    DrainToken {
        token_id: String,
        wallet_id: String,
        amount: u128,
    },
    AdjustNonTransferableDimensions {
        token_id: String,
        wallet_id: String,
        new_auth_ratio_au: Option<u128>,
        new_energy: Option<u128>,
        reason: String,
    },
    CreateContract {
        name: String,
        region_id: Option<String>,
        rules: serde_json::Value,
        actions: Vec<serde_json::Value>,
    },
    ExecuteContract {
        contract_id: String,
        action: String,
        args: serde_json::Value,
    },
    CreateLoan {
        name: String,
        token_id: String,
        lender_wallet_id: String,
        borrower_wallet_id: String,
        principal: u128,
        collateral: u128,
        interest_bps: u16,
        #[serde(default)]
        maturity_at_ms: Option<u64>,
    },
    ExecuteLoan {
        loan_id: String,
        action: String,
        amount: u128,
    },
    /// Create an Entity owned and initially controlled by the authenticated actor.
    /// Deterministic resource vectors, staking, projection and insurance operations.
    VectorEconomy {
        action: Box<VectorEconomyAction>,
    },
    CreateEntity {
        entity_id: String,
        entity_type: EntityType,
        name: String,
        parent_entity_id: Option<String>,
        metadata: std::collections::BTreeMap<String, String>,
    },
    UpdateEntityMetadata {
        entity_id: String,
        metadata: std::collections::BTreeMap<String, String>,
    },
    ExecuteEntityAction {
        entity_id: String,
        action: String,
        args: std::collections::BTreeMap<String, String>,
    },
    TransferEntityOwnership {
        entity_id: String,
        new_owner: PrincipalRef,
        new_controller: PrincipalRef,
    },
    RegisterAgent {
        agent_id: String,
        controller: PrincipalRef,
        metadata: std::collections::BTreeMap<String, String>,
    },
    EnrollAgentKey {
        agent_id: String,
        public_key_hex: String,
        pop_nonce: String,
        pop_signature: String,
    },
    RotateAgentKey {
        agent_id: String,
        new_public_key_hex: String,
        pop_nonce: String,
        pop_signature: String,
    },
    RevokeAgent {
        agent_id: String,
    },
    AssignAgent {
        assignment_id: String,
        entity_id: String,
        agent_id: String,
        capability_grant_ids: std::collections::BTreeSet<String>,
        expires_at_ms: Option<u64>,
    },
    RevokeAgentAssignment {
        assignment_id: String,
    },
    UpdateAgentAssignment {
        assignment_id: String,
        capability_grant_ids: std::collections::BTreeSet<String>,
        expires_at_ms: Option<u64>,
    },
    MigrateLegacyParticipant {
        participant_id: String,
    },
    GrantCapability {
        grant: CapabilityGrant,
    },
    RevokeCapability {
        grant_id: String,
    },
    CreateDeEcoEconomy {
        economy_id: String,
        name: String,
        space_id: String,
        region_id: Option<String>,
        base_token_id: String,
        treasury_wallet_id: String,
        reserve_wallet_id: String,
        policy: DeEcoPolicy,
        cpi_basket: Vec<DeEcoBasketItem>,
        ppi_basket: Vec<DeEcoBasketItem>,
    },
    RecordDeEcoPriceObservation {
        economy_id: String,
        token_id: String,
        consumer_price: u128,
        producer_price: u128,
        observer_wallet_id: String,
    },
    RecordDeEcoProduction {
        economy_id: String,
        activity_id: String,
        sector: String,
        output_token_id: String,
        output_quantity: u128,
        gross_output_value: u128,
        intermediate_input_value: u128,
        producer_wallet_id: String,
    },
    DeEcoTrade {
        economy_id: String,
        trade_id: String,
        commodity_token_id: String,
        seller_wallet_id: String,
        buyer_wallet_id: String,
        quantity: u128,
        unit_price: u128,
        counterparty_economy_id: Option<String>,
        #[serde(default)]
        cosignatures: Vec<(String, String)>,
    },
    DeEcoOpenMarket {
        economy_id: String,
        action: String,
        wallet_id: String,
        amount: u128,
    },
    DeEcoMarketShock {
        economy_id: String,
        market_id: String,
        shock_type: DeEcoShockType,
        magnitude_bps: i32,
    },

    RotateSignerSet {
        new_epoch: u64,
        new_signers: Vec<ConsensusSigner>,
        #[serde(default)]
        new_signer_acceptances: std::collections::BTreeMap<String, String>,
    },
    ScheduleProtocolUpgrade {
        schedule: ProtocolUpgradeSchedule,
    },
    ActivateProtocolUpgrade {
        upgrade_id: String,
        release_manifest_hash: String,
    },
    CancelProtocolUpgrade {
        upgrade_id: String,
    },
    RegisterStorageAgreement {
        agreement: StorageAgreement,
    },
    IssueStorageChallenge {
        challenge: StorageChallenge,
    },
    ExpireStorageChallenge {
        challenge_id: String,
    },
    SubmitStorageProof {
        response: StorageProofResponse,
    },
    UpdateDeEcoPolicy {
        economy_id: String,
        policy: DeEcoPolicy,
    },
    RecordWalletReputationEvidence {
        evidence_id: String,
        wallet_id: String,
        kind: WalletReputationEvidenceKind,
        source_event_id: String,
        evidence_ref: String,
        evidence_hash: String,
    },
    AppealWalletReputationEvidence {
        evidence_id: String,
        reason: String,
        evidence_ref: String,
        evidence_hash: String,
    },
    ResolveWalletReputationEvidenceAppeal {
        evidence_id: String,
        upheld: bool,
        reason: String,
        evidence_ref: String,
        evidence_hash: String,
    },
}
