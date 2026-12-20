use crate::error::{VNetworkError, VResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ResourceDimensionKind {
    Currency,
    Compute,
    Energy,
    Reputation,
    Access,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceDimension {
    pub dimension_id: String,
    pub kind: ResourceDimensionKind,
    pub issuer_wallet_id: String,
    pub max_supply: u128,
    pub total_supply: u128,
    /// Integer value of one unit in the network's canonical base-value unit.
    #[serde(default)]
    pub unit_value_base: u128,
    pub transferable: bool,
    pub created_at_ms: u64,
    pub created_by: String,
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ResourceVector {
    /// Resource dimension ID -> integer amount. Values are never floating point.
    #[serde(default)]
    pub dimensions: BTreeMap<String, u128>,
}

impl ResourceVector {
    pub fn get(&self, dimension_id: &str) -> u128 {
        self.dimensions.get(dimension_id).copied().unwrap_or(0)
    }

    pub fn checked_add(&mut self, dimension_id: &str, amount: u128) -> VResult<()> {
        let next = self
            .get(dimension_id)
            .checked_add(amount)
            .ok_or_else(|| VNetworkError::Validation("resource vector overflow".to_string()))?;
        self.dimensions.insert(dimension_id.to_string(), next);
        Ok(())
    }

    pub fn checked_sub(&mut self, dimension_id: &str, amount: u128) -> VResult<()> {
        let next = self.get(dimension_id).checked_sub(amount).ok_or_else(|| {
            VNetworkError::InsufficientBalance(format!(
                "resource dimension {dimension_id} has {}, requested {amount}",
                self.get(dimension_id)
            ))
        })?;
        if next == 0 {
            self.dimensions.remove(dimension_id);
        } else {
            self.dimensions.insert(dimension_id.to_string(), next);
        }
        Ok(())
    }

    /// Computes vector magnitude in canonical base-value units. A dimension
    /// without an explicit committed valuation makes the magnitude unavailable.
    pub fn magnitude_base_units(
        &self,
        registry: &BTreeMap<String, ResourceDimension>,
    ) -> VResult<u128> {
        self.dimensions
            .iter()
            .try_fold(0u128, |total, (dimension_id, amount)| {
                let dimension = registry.get(dimension_id).ok_or_else(|| {
                    VNetworkError::Validation(format!(
                        "resource vector references unknown dimension {dimension_id}"
                    ))
                })?;
                if dimension.unit_value_base == 0 {
                    return Err(VNetworkError::Validation(format!(
                        "resource dimension {dimension_id} has no canonical valuation"
                    )));
                }
                let value = amount
                    .checked_mul(dimension.unit_value_base)
                    .ok_or_else(|| {
                        VNetworkError::Validation(
                            "resource vector magnitude multiplication overflow".to_string(),
                        )
                    })?;
                total.checked_add(value).ok_or_else(|| {
                    VNetworkError::Validation("resource vector magnitude overflow".to_string())
                })
            })
    }

    /// Returns integer basis-point shares of canonical value by dimension.
    /// The final lexical dimension receives rounding dust so shares sum to 10000.
    pub fn direction_bps(
        &self,
        registry: &BTreeMap<String, ResourceDimension>,
    ) -> VResult<BTreeMap<String, u16>> {
        let magnitude = self.magnitude_base_units(registry)?;
        if magnitude == 0 {
            return Ok(BTreeMap::new());
        }
        let mut entries = Vec::new();
        let mut allocated = 0u128;
        for (dimension_id, amount) in &self.dimensions {
            let dimension = registry.get(dimension_id).ok_or_else(|| {
                VNetworkError::Validation(format!(
                    "resource vector references unknown dimension {dimension_id}"
                ))
            })?;
            let value = amount
                .checked_mul(dimension.unit_value_base)
                .ok_or_else(|| {
                    VNetworkError::Validation("resource vector direction overflow".to_string())
                })?;
            entries.push((dimension_id.clone(), value));
        }
        let mut result = BTreeMap::new();
        for (index, (dimension_id, value)) in entries.iter().enumerate() {
            let share = if index + 1 == entries.len() {
                10_000u128.checked_sub(allocated).ok_or_else(|| {
                    VNetworkError::Validation(
                        "resource vector direction rounding underflow".to_string(),
                    )
                })?
            } else {
                ratio_bps(*value, magnitude)
            };
            allocated = allocated.checked_add(share).ok_or_else(|| {
                VNetworkError::Validation("resource vector direction sum overflow".to_string())
            })?;
            result.insert(
                dimension_id.clone(),
                u16::try_from(share).map_err(|_| {
                    VNetworkError::Validation(
                        "resource vector direction exceeds basis-point range".to_string(),
                    )
                })?,
            );
        }
        Ok(result)
    }
}

/// Calculates floor(value * 10000 / total) without overflowing u128.
fn ratio_bps(value: u128, total: u128) -> u128 {
    if value == 0 || total == 0 {
        return 0;
    }
    if value >= total {
        return 10_000;
    }
    let quotient = total / 10_000;
    let remainder = total % 10_000;
    let mut low = 0u128;
    let mut high = 10_001u128;
    while low + 1 < high {
        let middle = (low + high) / 2;
        let whole = quotient * middle;
        let fractional_product = remainder * middle;
        let fractional_ceil = (fractional_product + 9_999) / 10_000;
        let threshold = whole + fractional_ceil;
        if threshold <= value {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceVectorBalance {
    pub wallet_id: String,
    pub vector: ResourceVector,
    pub updated_at_ms: u64,
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EconomicAsset {
    Token(String),
    Resource(String),
}

impl EconomicAsset {
    pub fn id(&self) -> &str {
        match self {
            Self::Token(id) | Self::Resource(id) => id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StakeRiskClass {
    Safe,
    Lending,
    Projection,
    Validator,
    Insurance,
}

impl StakeRiskClass {
    pub fn early_exit_penalty_bps(self) -> u16 {
        match self {
            Self::Safe => 100,
            Self::Lending => 200,
            Self::Projection => 500,
            Self::Validator => 1_000,
            Self::Insurance => 250,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StakeStatus {
    Active,
    Unstaking,
    Unstaked,
    Slashed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StakePosition {
    pub stake_id: String,
    pub wallet_id: String,
    pub asset: EconomicAsset,
    pub amount: u128,
    pub risk_class: StakeRiskClass,
    pub created_at_ms: u64,
    pub lock_duration_ms: u64,
    pub unlock_at_ms: u64,
    pub status: StakeStatus,
    pub unstake_requested_at_ms: Option<u64>,
    pub withdrawable_at_ms: Option<u64>,
    pub pending_penalty: u128,
    pub rewards_accrued: u128,
    pub rewards_claimed: u128,
    #[serde(default)]
    pub rewards_by_source: BTreeMap<StakeRewardSource, u128>,
    #[serde(default)]
    pub withdrawn_amount: u128,
    pub slashed_total: u128,
    pub early_exit_count: u32,
    pub version: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StakeRewardSource {
    LendingInterest,
    DrainFees,
    ProjectionProfit,
    InflationAllocation,
    Governance,
    AuthRatioIncentive,
    InsurancePremium,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProjectionStatus {
    Active,
    Settled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectionPosition {
    pub projection_id: String,
    pub wallet_id: String,
    pub asset: EconomicAsset,
    pub principal: u128,
    pub payout_wallet_id: String,
    pub created_at_ms: u64,
    pub settlement_after_ms: u64,
    pub max_loss_bps: u16,
    pub status: ProjectionStatus,
    pub loss_amount: u128,
    pub gain_amount: u128,
    pub outcome_tag: Option<String>,
    pub outcome_hash: Option<String>,
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsurancePool {
    pub pool_id: String,
    pub owner_wallet_id: String,
    pub asset: EconomicAsset,
    pub coverage_bps: u16,
    pub premium_bps: u16,
    pub total_contributions: u128,
    pub total_premiums: u128,
    pub total_claims: u128,
    pub total_provider_rewards_paid: u128,
    pub claims: BTreeMap<String, u128>,
    #[serde(default)]
    pub claimed_references: std::collections::BTreeSet<String>,
    #[serde(default)]
    pub insured_references: std::collections::BTreeSet<String>,
    pub provider_contributions: BTreeMap<String, u128>,
    #[serde(default)]
    pub provider_rewards_accrued: BTreeMap<String, u128>,
    pub created_at_ms: u64,
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsuranceCoverage {
    pub coverage_id: String,
    pub pool_id: String,
    pub insured_wallet_id: String,
    pub reference_kind: InsuranceReferenceKind,
    pub reference_id: String,
    pub coverage_amount: u128,
    pub premium_paid: u128,
    pub claims_paid: u128,
    pub active: bool,
    pub created_at_ms: u64,
    pub version: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InsuranceReferenceKind {
    LoanDefault,
    ProjectionLoss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanObligationStatus {
    Active,
    Repaid,
    Recovered,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoanObligationTag {
    pub loan_id: String,
    pub token_id: String,
    pub borrower_wallet_id: String,
    pub outstanding_amount: u128,
    /// Current holders of units carrying this obligation.
    #[serde(default)]
    pub holdings: BTreeMap<String, u128>,
    pub due_at_ms: Option<u64>,
    pub status: LoanObligationStatus,
    pub created_at_ms: u64,
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoanObligationTransfer {
    pub loan_id: String,
    pub gross_tagged_amount: u128,
    pub delivered_tagged_amount: u128,
    pub distributions: BTreeMap<String, u128>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "action",
    content = "payload",
    rename_all = "SCREAMING_SNAKE_CASE"
)]
pub enum VectorEconomyAction {
    RegisterDimension {
        dimension_id: String,
        kind: ResourceDimensionKind,
        issuer_wallet_id: String,
        max_supply: u128,
        unit_value_base: u128,
        transferable: bool,
    },
    UpdateDimensionValuation {
        dimension_id: String,
        unit_value_base: u128,
    },
    IssueResource {
        dimension_id: String,
        to_wallet_id: String,
        amount: u128,
    },
    TransferResource {
        dimension_id: String,
        from_wallet_id: String,
        to_wallet_id: String,
        amount: u128,
    },
    CreateStake {
        stake_id: String,
        wallet_id: String,
        asset: EconomicAsset,
        amount: u128,
        risk_class: StakeRiskClass,
        lock_duration_ms: u64,
    },
    RequestUnstake {
        stake_id: String,
    },
    CompleteUnstake {
        stake_id: String,
    },
    FundStakeRewards {
        funding_wallet_id: String,
        asset: EconomicAsset,
        risk_class: StakeRiskClass,
        amount: u128,
        source: StakeRewardSource,
    },
    ClaimStakeRewards {
        stake_id: String,
    },
    SlashStake {
        stake_id: String,
        amount: u128,
        reason: String,
    },
    CreateProjection {
        projection_id: String,
        wallet_id: String,
        asset: EconomicAsset,
        amount: u128,
        payout_wallet_id: String,
        settlement_after_ms: u64,
        max_loss_bps: u16,
    },
    SettleProjection {
        projection_id: String,
        gain: u128,
        loss: u128,
        outcome_tag: String,
    },
    CreateInsurancePool {
        pool_id: String,
        owner_wallet_id: String,
        asset: EconomicAsset,
        coverage_bps: u16,
        premium_bps: u16,
    },
    ContributeInsurance {
        pool_id: String,
        provider_wallet_id: String,
        amount: u128,
    },
    PurchaseInsuranceCoverage {
        pool_id: String,
        coverage_id: String,
        insured_wallet_id: String,
        reference_kind: InsuranceReferenceKind,
        reference_id: String,
        coverage_amount: u128,
    },
    ClaimInsurance {
        pool_id: String,
        coverage_id: String,
        claim_id: String,
        reference_kind: InsuranceReferenceKind,
        reference_id: String,
        amount: u128,
    },
    ClaimInsuranceProviderRewards {
        pool_id: String,
        provider_wallet_id: String,
        amount: u128,
    },
}

impl VectorEconomyAction {
    pub fn validate(&self) -> VResult<()> {
        let bad = |message: &str| VNetworkError::Validation(message.to_string());
        match self {
            Self::RegisterDimension {
                dimension_id,
                issuer_wallet_id,
                max_supply,
                unit_value_base,
                ..
            } if dimension_id.trim().is_empty()
                || issuer_wallet_id.trim().is_empty()
                || *max_supply == 0
                || *unit_value_base == 0 =>
            {
                Err(bad("resource dimension requires an ID, issuer wallet and positive cap"))
            }
            Self::UpdateDimensionValuation { dimension_id, unit_value_base }
                if dimension_id.trim().is_empty() || *unit_value_base == 0 =>
            {
                Err(bad("dimension valuation requires an ID and positive base-unit price"))
            }
            Self::IssueResource {
                dimension_id,
                to_wallet_id,
                amount,
            }
            | Self::TransferResource {
                dimension_id,
                to_wallet_id,
                amount,
                ..
            } if dimension_id.trim().is_empty()
                || to_wallet_id.trim().is_empty()
                || *amount == 0 =>
            {
                Err(bad("resource movement requires a dimension, wallet and positive amount"))
            }
            Self::TransferResource { from_wallet_id, .. }
                if from_wallet_id.trim().is_empty() =>
            {
                Err(bad("resource transfer requires a source wallet"))
            }
            Self::CreateStake {
                stake_id,
                wallet_id,
                amount,
                lock_duration_ms,
                ..
            } if stake_id.trim().is_empty()
                || wallet_id.trim().is_empty()
                || *amount == 0
                || *lock_duration_ms == 0 =>
            {
                Err(bad("stake requires an ID, wallet, positive amount and lock duration"))
            }
            Self::RequestUnstake { stake_id }
            | Self::CompleteUnstake { stake_id }
            | Self::ClaimStakeRewards { stake_id }
                if stake_id.trim().is_empty() =>
            {
                Err(bad("stake ID is required"))
            }
            Self::FundStakeRewards {
                funding_wallet_id,
                amount,
                ..
            } if funding_wallet_id.trim().is_empty() || *amount == 0 => {
                Err(bad("stake reward funding requires a wallet and positive amount"))
            }
            Self::SlashStake {
                stake_id,
                amount,
                reason,
            } if stake_id.trim().is_empty() || *amount == 0 || reason.trim().is_empty() => {
                Err(bad("stake slashing requires an ID, positive amount and reason"))
            }
            Self::CreateProjection {
                projection_id,
                wallet_id,
                amount,
                payout_wallet_id,
                settlement_after_ms,
                max_loss_bps,
                ..
            } if projection_id.trim().is_empty()
                || wallet_id.trim().is_empty()
                || payout_wallet_id.trim().is_empty()
                || wallet_id == payout_wallet_id
                || *amount == 0
                || *settlement_after_ms == 0
                || *max_loss_bps > 10_000 =>
            {
                Err(bad("invalid projection parameters"))
            }
            Self::SettleProjection {
                projection_id,
                outcome_tag,
                ..
            } if projection_id.trim().is_empty() || outcome_tag.trim().is_empty() => {
                Err(bad("projection settlement requires an ID and outcome tag"))
            }
            Self::CreateInsurancePool {
                pool_id,
                owner_wallet_id,
                coverage_bps,
                premium_bps,
                ..
            } if pool_id.trim().is_empty()
                || owner_wallet_id.trim().is_empty()
                || *coverage_bps > 10_000
                || *premium_bps > 10_000 =>
            {
                Err(bad("invalid insurance pool parameters"))
            }
            Self::ContributeInsurance {
                pool_id,
                provider_wallet_id,
                amount,
            } if pool_id.trim().is_empty()
                || provider_wallet_id.trim().is_empty()
                || *amount == 0 =>
            {
                Err(bad("insurance contribution requires a pool, provider and positive amount"))
            }
            Self::PurchaseInsuranceCoverage {
                pool_id,
                coverage_id,
                insured_wallet_id,
                reference_id,
                coverage_amount,
                ..
            } if pool_id.trim().is_empty()
                || coverage_id.trim().is_empty()
                || insured_wallet_id.trim().is_empty()
                || reference_id.trim().is_empty()
                || *coverage_amount == 0 =>
            {
                Err(bad("insurance coverage requires a pool, coverage ID, insured wallet, reference and positive amount"))
            }
            Self::ClaimInsurance {
                pool_id,
                coverage_id,
                claim_id,
                reference_id,
                amount,
                ..
            } if pool_id.trim().is_empty()
                || coverage_id.trim().is_empty()
                || claim_id.trim().is_empty()
                || reference_id.trim().is_empty()
                || *amount == 0 =>
            {
                Err(bad("insurance claim requires a pool, coverage, claim, reference and positive amount"))
            }
            Self::ClaimInsuranceProviderRewards {
                pool_id,
                provider_wallet_id,
                amount,
            } if pool_id.trim().is_empty()
                || provider_wallet_id.trim().is_empty()
                || *amount == 0 =>
            {
                Err(bad("insurance provider reward claim requires a pool, wallet and positive amount"))
            }
            _ => Ok(()),
        }
    }

    pub fn operation_name(&self) -> &'static str {
        match self {
            Self::RegisterDimension { .. } => "VEC_ECONOMY_DIMENSION_REGISTER",
            Self::UpdateDimensionValuation { .. } => "VEC_ECONOMY_DIMENSION_VALUATION_UPDATE",
            Self::IssueResource { .. } => "VEC_ECONOMY_RESOURCE_ISSUE",
            Self::TransferResource { .. } => "VEC_ECONOMY_RESOURCE_TRANSFER",
            Self::CreateStake { .. } => "VEC_ECONOMY_STAKE_CREATE",
            Self::RequestUnstake { .. } => "VEC_ECONOMY_STAKE_REQUEST_UNSTAKE",
            Self::CompleteUnstake { .. } => "VEC_ECONOMY_STAKE_COMPLETE_UNSTAKE",
            Self::FundStakeRewards { .. } => "VEC_ECONOMY_STAKE_FUND_REWARDS",
            Self::ClaimStakeRewards { .. } => "VEC_ECONOMY_STAKE_CLAIM_REWARDS",
            Self::SlashStake { .. } => "VEC_ECONOMY_STAKE_SLASH",
            Self::CreateProjection { .. } => "VEC_ECONOMY_PROJECTION_CREATE",
            Self::SettleProjection { .. } => "VEC_ECONOMY_PROJECTION_SETTLE",
            Self::CreateInsurancePool { .. } => "VEC_ECONOMY_INSURANCE_CREATE",
            Self::ContributeInsurance { .. } => "VEC_ECONOMY_INSURANCE_CONTRIBUTE",
            Self::PurchaseInsuranceCoverage { .. } => "VEC_ECONOMY_INSURANCE_COVERAGE_PURCHASE",
            Self::ClaimInsurance { .. } => "VEC_ECONOMY_INSURANCE_CLAIM",
            Self::ClaimInsuranceProviderRewards { .. } => "VEC_ECONOMY_INSURANCE_REWARD_CLAIM",
        }
    }

    pub fn entity_id(&self) -> &str {
        match self {
            Self::RegisterDimension { dimension_id, .. }
            | Self::UpdateDimensionValuation { dimension_id, .. }
            | Self::IssueResource { dimension_id, .. }
            | Self::TransferResource { dimension_id, .. } => dimension_id,
            Self::CreateStake { stake_id, .. }
            | Self::RequestUnstake { stake_id }
            | Self::CompleteUnstake { stake_id }
            | Self::ClaimStakeRewards { stake_id }
            | Self::SlashStake { stake_id, .. } => stake_id,
            Self::FundStakeRewards {
                funding_wallet_id, ..
            } => funding_wallet_id,
            Self::CreateProjection { projection_id, .. }
            | Self::SettleProjection { projection_id, .. } => projection_id,
            Self::CreateInsurancePool { pool_id, .. }
            | Self::ContributeInsurance { pool_id, .. }
            | Self::PurchaseInsuranceCoverage { pool_id, .. }
            | Self::ClaimInsurance { pool_id, .. }
            | Self::ClaimInsuranceProviderRewards { pool_id, .. } => pool_id,
        }
    }
}
