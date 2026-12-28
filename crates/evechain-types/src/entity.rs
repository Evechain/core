use crate::error::{VNetworkError, VResult};
use crate::hierarchy::Visibility;
use crate::token::{TokenVector, TOKEN_SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

fn default_approval_threshold() -> u16 {
    1
}

fn default_token_schema_version() -> u16 {
    TOKEN_SCHEMA_VERSION
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceEntity {
    pub space_id: String,
    pub name: String,
    pub visibility: Visibility,
    pub ghost: bool,
    pub owner_pubkey: String,
    pub created_at_ms: u64,
    pub version: u64,
    pub metadata: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionEntity {
    pub region_id: String,
    pub space_id: String,
    pub name: String,
    pub prefix: Option<String>,
    pub title: Option<String>,
    pub visibility: Visibility,
    pub section: u64,
    pub ghost: bool,
    pub auth_ratio_bps: u64,
    pub creator_pubkey: String,
    pub created_at_ms: u64,
    pub version: u64,
    pub metadata: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WalletPermission {
    View,
    Receive,
    Send,
    Drain,
    ManageKeys,
    ContractInteract,
    LoanInteract,
}

impl WalletPermission {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "VIEW" => Some(Self::View),
            "RECEIVE" => Some(Self::Receive),
            "SEND" | "TRANSFER" => Some(Self::Send),
            "DRAIN" => Some(Self::Drain),
            "MANAGE_KEYS" | "MANAGEKEYS" | "ADMIN" => Some(Self::ManageKeys),
            "CONTRACT_INTERACT" | "CONTRACT" => Some(Self::ContractInteract),
            "LOAN_INTERACT" | "LOAN" => Some(Self::LoanInteract),
            _ => None,
        }
    }

    pub fn for_role(role: &str) -> Vec<Self> {
        match role.trim().to_ascii_lowercase().as_str() {
            "owner" | "admin" | "controller" => vec![
                Self::View,
                Self::Receive,
                Self::Send,
                Self::Drain,
                Self::ManageKeys,
                Self::ContractInteract,
                Self::LoanInteract,
            ],
            "operator" | "treasurer" | "delegate" => vec![
                Self::View,
                Self::Receive,
                Self::Send,
                Self::Drain,
                Self::ContractInteract,
                Self::LoanInteract,
            ],
            "signer" | "spender" => vec![
                Self::View,
                Self::Receive,
                Self::Send,
                Self::ContractInteract,
                Self::LoanInteract,
            ],
            "receiver" | "deposit_only" => vec![Self::View, Self::Receive],
            "viewer" | "auditor" | "read_only" => vec![Self::View],
            _ => Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletKeyBinding {
    pub public_key_hex: String,
    pub role: String,
    #[serde(default)]
    pub permissions: Vec<WalletPermission>,
    /// Backward-compatible asset allowlist: bare token IDs and `RESOURCE:<dimension_id>` selectors.
    /// An empty list keeps the existing unrestricted-delegate behavior.
    #[serde(default)]
    pub allowed_token_ids: Vec<String>,
    #[serde(default)]
    pub max_amount_per_op: Option<u128>,
    #[serde(default)]
    pub expires_at_ms: Option<u64>,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default)]
    pub revoked_at_ms: Option<u64>,
    #[serde(default)]
    pub pop_nonce: Option<String>,
    pub added_by: String,
    pub added_at_ms: u64,
}

impl WalletKeyBinding {
    pub fn effective_permissions(&self) -> Vec<WalletPermission> {
        if !self.permissions.is_empty() {
            self.permissions.clone()
        } else {
            WalletPermission::for_role(&self.role)
        }
    }

    pub fn is_active_at(&self, now_ms: u64) -> bool {
        if self.revoked {
            return false;
        }
        if let Some(exp) = self.expires_at_ms {
            if now_ms >= exp {
                return false;
            }
        }
        true
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WalletReceivePolicy {
    #[default]
    Open,
    Restricted {
        allowed_senders: BTreeSet<String>,
    },
    Frozen,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletEntity {
    pub wallet_id: String,
    pub name: String,
    pub region_id: String,
    pub space_id: String,
    pub ghost: bool,
    pub owner_pubkey: String,
    pub authorized_keys: BTreeMap<String, WalletKeyBinding>,
    #[serde(default = "default_approval_threshold")]
    pub approval_threshold: u16,
    #[serde(default)]
    pub receive_policy: WalletReceivePolicy,
    pub created_at_ms: u64,
    pub version: u64,
}

impl WalletEntity {
    pub fn is_authorized_signer(&self, pubkey_hex: &str) -> bool {
        if self.owner_pubkey == pubkey_hex {
            return true;
        }
        matches!(self.authorized_keys.get(pubkey_hex), Some(binding) if !binding.revoked)
    }

    pub fn verify_receive_allowed(
        &self,
        from_wallet_id: &str,
        actor_pubkey: &str,
        cosigner_pubkeys: &[&str],
    ) -> VResult<()> {
        match &self.receive_policy {
            WalletReceivePolicy::Open => Ok(()),
            WalletReceivePolicy::Frozen => Err(VNetworkError::Authorization(format!(
                "destination wallet `{}` ({}) is frozen and cannot receive transfers",
                self.name, self.wallet_id
            ))),
            WalletReceivePolicy::Restricted { allowed_senders } => {
                let allowed = allowed_senders.contains(from_wallet_id)
                    || allowed_senders.contains(actor_pubkey)
                    || cosigner_pubkeys
                        .iter()
                        .any(|pk| allowed_senders.contains(*pk));
                if !allowed {
                    return Err(VNetworkError::Authorization(format!(
                        "destination wallet `{}` ({}) receive policy restricts incoming transfers from `{}`",
                        self.name, self.wallet_id, from_wallet_id
                    )));
                }
                Ok(())
            }
        }
    }

    pub fn verify_permission(
        &self,
        pubkey_hex: &str,
        required: WalletPermission,
        asset_scope_id: Option<&str>,
        amount: Option<u128>,
        now_ms: u64,
    ) -> VResult<()> {
        if self.owner_pubkey == pubkey_hex {
            return Ok(());
        }
        let binding = self.authorized_keys.get(pubkey_hex).ok_or_else(|| {
            VNetworkError::Authorization(format!(
                "actor `{pubkey_hex}` is not authorized for wallet `{}`",
                self.wallet_id
            ))
        })?;
        if binding.revoked {
            return Err(VNetworkError::Authorization(format!(
                "wallet key `{pubkey_hex}` on `{}` is revoked",
                self.wallet_id
            )));
        }
        if let Some(exp) = binding.expires_at_ms {
            if now_ms >= exp {
                return Err(VNetworkError::Authorization(format!(
                    "wallet key `{pubkey_hex}` on `{}` expired at {exp}",
                    self.wallet_id
                )));
            }
        }
        let perms = binding.effective_permissions();
        if !perms.contains(&required) {
            return Err(VNetworkError::Authorization(format!(
                "wallet key `{pubkey_hex}` with role `{}` lacks permission `{required:?}` on `{}`",
                binding.role, self.wallet_id
            )));
        }
        if let (Some(asset_scope_id), false) =
            (asset_scope_id, binding.allowed_token_ids.is_empty())
        {
            if !binding
                .allowed_token_ids
                .iter()
                .any(|allowed| allowed == asset_scope_id)
            {
                return Err(VNetworkError::Authorization(format!(
                    "wallet key `{pubkey_hex}` is not permitted for asset scope `{asset_scope_id}`"
                )));
            }
        }
        if let (Some(amt), Some(limit)) = (amount, binding.max_amount_per_op) {
            if amt > limit {
                return Err(VNetworkError::Authorization(format!(
                    "amount {amt} exceeds wallet key per-operation limit {limit}"
                )));
            }
        }
        Ok(())
    }

    pub fn signer_keys(&self) -> BTreeSet<String> {
        let mut set = BTreeSet::new();
        set.insert(self.owner_pubkey.clone());
        for (k, binding) in &self.authorized_keys {
            if !binding.revoked {
                set.insert(k.clone());
            }
        }
        set
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenEntity {
    pub token_id: String,
    pub name: String,
    pub symbol: String,
    pub wallet_id: String,
    pub region_id: String,
    pub space_id: String,
    pub ghost: bool,
    pub dimensions: usize,
    #[serde(default = "default_token_schema_version")]
    pub schema_version: u16,
    pub initial_vector: TokenVector,
    pub total_supply: u128,
    pub max_supply: u128,
    #[serde(default)]
    pub unlimited_supply: bool,
    pub drain_bps: u16,
    pub purpose: String,
    pub external_monetary_value: String,
    pub authority_pubkey: String,
    pub created_at_ms: u64,
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenBalanceRecord {
    pub token_id: String,
    pub wallet_id: String,
    pub vector: TokenVector,
    pub updated_at_ms: u64,
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VContractEntity {
    pub contract_id: String,
    pub name: String,
    pub space_id: Option<String>,
    pub region_id: Option<String>,
    pub creator_pubkey: String,
    pub rules: BTreeMap<String, serde_json::Value>,
    pub actions: Vec<serde_json::Value>,
    #[serde(default)]
    pub authorized_actors: BTreeSet<String>,
    #[serde(default)]
    pub max_executions: Option<u64>,
    #[serde(default)]
    pub expires_at_ms: Option<u64>,
    #[serde(default)]
    pub min_auth_ratio_bps: u64,
    #[serde(default)]
    pub state_data: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub escrow_balances: BTreeMap<String, u128>,
    #[serde(default)]
    pub execution_history: Vec<String>,
    pub execution_count: u64,
    pub active: bool,
    pub created_at_ms: u64,
    pub version: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanStatus {
    Created,
    Active,
    Repaid,
    Liquidated,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoanRepaymentRecord {
    pub amount: u128,
    pub actor_pubkey: String,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthRatioProfile {
    pub wallet_id: String,
    pub token_id: String,
    pub score_bps: u16,
    pub confidence_bps: u16,
    pub active_days_90d: u32,
    pub distinct_operations_90d: u32,
    pub external_counterparties_90d: u32,
    pub successful_repayment_count: u32,
    pub default_count: u32,
    #[serde(default)]
    pub early_unstake_count: u32,
    #[serde(default)]
    pub successful_projection_count: u32,
    #[serde(default)]
    pub failed_projection_count: u32,
    /// Evidence-backed stake slashes against this wallet in the rolling window.
    #[serde(default)]
    pub security_incident_count: u32,
    #[serde(default)]
    pub security_penalty_bps: u16,
    /// Auditable positive components and penalties, in basis points.
    #[serde(default)]
    pub score_breakdown: BTreeMap<String, u16>,
    #[serde(default)]
    pub network_participation_days_90d: u32,
    pub incoming_flow_90d: u128,
    pub outgoing_flow_90d: u128,
    pub calculated_at_ms: u64,
}

/// Current deterministic wallet-reputation scoring policy. Increment whenever
/// evidence selection, weighting, decay, confidence, or penalties change.
pub const WALLET_REPUTATION_POLICY_VERSION: u16 = 5;
/// Version of the immutable counterparty-reputation event commitment envelope.
pub const COUNTERPARTY_REPUTATION_COMMITMENT_VERSION: u16 = 1;

/// A consensus-derived, pre-interaction view of a counterparty's wallet trust.
/// It is attached to the committed interaction event, never accepted as a
/// caller-supplied score in a signed operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CounterpartyReputationCommitment {
    pub commitment_version: u16,
    pub scoring_version: u16,
    pub wallet_id: String,
    pub score_bps: u16,
    pub confidence_bps: u16,
    pub window_start_ms: u64,
    pub calculated_at_ms: u64,
    pub snapshot_hash: String,
}

impl CounterpartyReputationCommitment {
    pub fn validate(&self) -> VResult<()> {
        if self.commitment_version != COUNTERPARTY_REPUTATION_COMMITMENT_VERSION
            || self.scoring_version != WALLET_REPUTATION_POLICY_VERSION
            || self.wallet_id.trim().is_empty()
            || self.score_bps > 10_000
            || self.confidence_bps > 10_000
            || self.window_start_ms > self.calculated_at_ms
            || self.snapshot_hash.len() != 64
            || !self
                .snapshot_hash
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(VNetworkError::Validation(
                "counterparty reputation commitment has an unsupported version or invalid bounds"
                    .to_string(),
            ));
        }
        Ok(())
    }
}

/// Versioned wallet-level trust view derived only from committed ledger
/// evidence. Scores are expressed in both integer percent and basis points;
/// confidence is separate so an empty history is not confused with proof.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WalletReputationEvidenceKind {
    ConfirmedFraud,
    ConfirmedAbuse,
    ConfirmedSpam,
    MaliciousPayload,
    SignedInjectionAttempt,
    PolicyBypassAttempt,
    SuccessfulDisputeResolution,
    VerifiedServiceDelivery,
}

impl WalletReputationEvidenceKind {
    /// Fixed consensus policy weights. Callers cannot choose a score delta.
    pub const fn negative_penalty_bps(self) -> u16 {
        match self {
            Self::ConfirmedFraud => 4_000,
            Self::ConfirmedAbuse => 2_000,
            Self::ConfirmedSpam => 1_500,
            Self::MaliciousPayload => 2_500,
            Self::SignedInjectionAttempt | Self::PolicyBypassAttempt => 3_000,
            Self::SuccessfulDisputeResolution | Self::VerifiedServiceDelivery => 0,
        }
    }

    /// Protocol-assigned confidence for a governance-adjudicated evidence
    /// class. This is intentionally not caller supplied.
    pub const fn confidence_bps(self) -> u16 {
        match self {
            Self::ConfirmedFraud | Self::MaliciousPayload => 10_000,
            Self::ConfirmedAbuse | Self::PolicyBypassAttempt => 9_500,
            Self::SignedInjectionAttempt => 10_000,
            Self::ConfirmedSpam => 9_000,
            Self::SuccessfulDisputeResolution => 9_000,
            Self::VerifiedServiceDelivery => 8_500,
        }
    }

    /// Fixed positive recovery weights, applied only to adjudicated evidence.
    pub const fn positive_recovery_bps(self) -> u16 {
        match self {
            Self::SuccessfulDisputeResolution => 1_000,
            Self::VerifiedServiceDelivery => 500,
            _ => 0,
        }
    }

    pub const fn is_negative(self) -> bool {
        self.negative_penalty_bps() > 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WalletReputationEvidenceStatus {
    Active,
    Corrected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletReputationEvidenceAppeal {
    pub appellant_pubkey: String,
    pub reason: String,
    pub evidence_ref: String,
    pub evidence_hash: String,
    pub submitted_at_ms: u64,
    #[serde(default)]
    pub resolved_at_ms: Option<u64>,
    #[serde(default)]
    pub upheld: Option<bool>,
    #[serde(default)]
    pub resolved_by: Option<String>,
    #[serde(default)]
    pub resolution_reason: Option<String>,
    #[serde(default)]
    pub resolution_ref: Option<String>,
    #[serde(default)]
    pub resolution_hash: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletReputationEvidence {
    pub evidence_id: String,
    pub wallet_id: String,
    pub kind: WalletReputationEvidenceKind,
    pub source_event_id: String,
    pub evidence_ref: String,
    pub evidence_hash: String,
    pub adjudicator_pubkey: String,
    /// Timestamp of the objective source event; reputation aging is anchored
    /// here, not to the later governance adjudication time.
    #[serde(default)]
    pub source_timestamp_ms: u64,
    pub recorded_at_ms: u64,
    pub status: WalletReputationEvidenceStatus,
    #[serde(default)]
    pub appeal: Option<WalletReputationEvidenceAppeal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletReputationSnapshot {
    pub wallet_id: String,
    pub score_percent: u8,
    pub score_bps: u16,
    pub confidence_bps: u16,
    pub policy_version: u16,
    #[serde(default)]
    pub adjudicated_evidence_count: u32,
    #[serde(default)]
    pub appealed_evidence_count: u32,
    #[serde(default)]
    pub corrected_evidence_count: u32,
    pub token_profile_count: u32,
    pub active_days_90d: u32,
    pub distinct_operations_90d: u32,
    pub independent_counterparties_90d: u32,
    pub successful_repayment_count: u32,
    pub default_count: u32,
    pub early_unstake_count: u32,
    pub successful_projection_count: u32,
    pub failed_projection_count: u32,
    pub security_incident_count: u32,
    pub security_penalty_bps: u16,
    pub score_breakdown: BTreeMap<String, u16>,
    pub calculated_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BorrowingPower {
    pub wallet_id: String,
    pub token_id: String,
    pub available_balance: u128,
    pub incoming_flow_90d: u128,
    pub outgoing_flow_90d: u128,
    pub auth_ratio_bps: u16,
    pub auth_confidence_bps: u16,
    #[serde(default)]
    pub auth_ratio_units: u128,
    #[serde(default)]
    pub auth_ratio_market_value_base: u128,
    pub maximum_unsecured_principal: u128,
    pub existing_unsecured_exposure: u128,
    pub available_unsecured_capacity: u128,
    pub calculated_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VLoanEntity {
    pub loan_id: String,
    pub name: String,
    pub token_id: String,
    #[serde(default)]
    pub collateral_token_id: String,
    pub lender_wallet_id: String,
    pub borrower_wallet_id: String,
    #[serde(default)]
    pub lender_pubkey: String,
    #[serde(default)]
    pub borrower_pubkey: String,
    pub principal: u128,
    #[serde(default)]
    pub disbursed_amount: u128,
    #[serde(default)]
    pub obligations_recovered: u128,
    pub collateral_locked: u128,
    pub repaid_amount: u128,
    #[serde(default)]
    pub accrued_interest: u128,
    pub interest_bps: u16,
    #[serde(default)]
    pub maturity_at_ms: Option<u64>,
    #[serde(default)]
    pub defaulted: bool,
    #[serde(default)]
    pub repayment_history: Vec<LoanRepaymentRecord>,
    pub status: LoanStatus,
    pub creator_pubkey: String,
    pub created_at_ms: u64,
    pub version: u64,
}
