use crate::canonical::canonical_json_bytes;
use crate::error::{VNetworkError, VResult};
use crate::EquivocationEvidence;
use serde::de::Error as DeError;
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};

fn is_zero_u128(value: &u128) -> bool {
    *value == 0
}

/// A cleared market price is usable for valuation for one rolling day. Beyond
/// this window, credit and display calculations fall back to the issuer's
/// committed base valuation rather than trusting stale liquidity.
pub const RESOURCE_MARKET_PRICE_MAX_AGE_MS: u64 = 24 * 60 * 60 * 1_000;
/// A price cannot become authoritative until the rolling market has enough
/// independent counterparties and at least this much quote-side notional.
pub const RESOURCE_MARKET_MIN_NOTIONAL_BASE: u128 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ResourceDimensionKind {
    #[serde(alias = "CURRENCY")]
    Token,
    Compute,
    Energy,
    AuthRatio,
}

impl ResourceDimensionKind {
    pub const ALL: [Self; 4] = [Self::Token, Self::Compute, Self::Energy, Self::AuthRatio];

    pub const fn canonical_id(self) -> &'static str {
        match self {
            Self::Token => "token",
            Self::Compute => "compute",
            Self::Energy => "energy",
            Self::AuthRatio => "authratio",
        }
    }

    pub fn from_canonical_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.canonical_id() == id)
    }

    pub const fn is_consumable(self) -> bool {
        matches!(self, Self::Compute | Self::Energy)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceDimension {
    pub dimension_id: String,
    pub kind: ResourceDimensionKind,
    pub issuer_wallet_id: String,
    pub max_supply: u128,
    pub total_supply: u128,
    /// Cumulative units permanently consumed/burned from this dimension.
    #[serde(default, skip_serializing_if = "is_zero_u128")]
    pub total_consumed: u128,
    /// Integer value of one unit in the network's canonical base-value unit.
    #[serde(default)]
    pub unit_value_base: u128,
    /// Last price discovered by a cleared market, expressed in canonical base units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub market_price_base: Option<u128>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub market_price_updated_at_ms: Option<u64>,
    /// Kept in the wire model for compatibility; new dimensions must be transferable.
    pub transferable: bool,
    pub created_at_ms: u64,
    pub created_by: String,
    pub version: u64,
}

impl ResourceDimension {
    /// Lifetime issuance is derived from outstanding supply plus permanently
    /// consumed units. Transfers and escrow movements conserve outstanding
    /// supply, so this remains exact without another persisted state field.
    pub fn total_issued_units(&self) -> VResult<u128> {
        self.total_supply
            .checked_add(self.total_consumed)
            .ok_or_else(|| VNetworkError::Validation("resource issued-supply overflow".to_string()))
    }

    /// Returns the latest stored market price without applying a wall-clock
    /// policy. Use `effective_unit_value_base_at` for economic decisions.
    pub fn effective_unit_value_base(&self) -> u128 {
        self.market_price_base.unwrap_or(self.unit_value_base)
    }

    pub fn market_price_is_fresh_at(&self, now_ms: u64) -> bool {
        match (self.market_price_base, self.market_price_updated_at_ms) {
            (Some(_), Some(updated_at_ms)) => {
                updated_at_ms <= now_ms
                    && now_ms.saturating_sub(updated_at_ms) <= RESOURCE_MARKET_PRICE_MAX_AGE_MS
            }
            _ => false,
        }
    }

    pub fn effective_unit_value_base_at(&self, now_ms: u64) -> u128 {
        if self.market_price_is_fresh_at(now_ms) {
            self.market_price_base.unwrap_or(self.unit_value_base)
        } else {
            self.unit_value_base
        }
    }

    pub fn market_price_age_ms(&self, now_ms: u64) -> Option<u64> {
        self.market_price_updated_at_ms
            .filter(|updated_at_ms| *updated_at_ms <= now_ms)
            .map(|updated_at_ms| now_ms.saturating_sub(updated_at_ms))
    }
}

impl crate::token::TokenVector {
    pub fn get(&self, dimension_id: &str) -> u128 {
        match dimension_id {
            "token" => self.token,
            "compute" => self.compute,
            "energy" => self.energy,
            "authratio" => self.auth_ratio_au,
            _ => 0,
        }
    }

    pub fn checked_add(&mut self, dimension_id: &str, amount: u128) -> VResult<()> {
        let target = match dimension_id {
            "token" => &mut self.token,
            "compute" => &mut self.compute,
            "energy" => &mut self.energy,
            "authratio" => &mut self.auth_ratio_au,
            _ => {
                return Err(VNetworkError::Validation(format!(
                    "unsupported resource dimension {dimension_id}; only TOKEN, COMPUTE, ENERGY and AUTH_RATIO are valid"
                )));
            }
        };
        *target = target.checked_add(amount).ok_or_else(|| {
            VNetworkError::Validation(format!("{dimension_id} vector component overflow"))
        })?;
        Ok(())
    }

    pub fn checked_sub(&mut self, dimension_id: &str, amount: u128) -> VResult<()> {
        let target = match dimension_id {
            "token" => &mut self.token,
            "compute" => &mut self.compute,
            "energy" => &mut self.energy,
            "authratio" => &mut self.auth_ratio_au,
            _ => {
                return Err(VNetworkError::Validation(format!(
                    "unsupported resource dimension {dimension_id}; only TOKEN, COMPUTE, ENERGY and AUTH_RATIO are valid"
                )));
            }
        };
        *target = target.checked_sub(amount).ok_or_else(|| {
            VNetworkError::InsufficientBalance(format!(
                "resource dimension {dimension_id} has insufficient units for debit {amount}"
            ))
        })?;
        Ok(())
    }

    pub fn magnitude_base_units(
        &self,
        registry: &BTreeMap<String, ResourceDimension>,
    ) -> VResult<u128> {
        ResourceDimensionKind::ALL
            .into_iter()
            .try_fold(0u128, |total, kind| {
                let dimension_id = kind.canonical_id();
                let amount = self.get(dimension_id);
                if amount == 0 {
                    return Ok(total);
                }
                let dimension = registry.get(dimension_id).ok_or_else(|| {
                    VNetworkError::Validation(format!(
                        "resource vector references unregistered dimension {dimension_id}"
                    ))
                })?;
                let unit_value = dimension.effective_unit_value_base();
                Self::accumulate_magnitude(total, amount, unit_value, dimension_id)
            })
    }

    pub fn magnitude_base_units_at(
        &self,
        registry: &BTreeMap<String, ResourceDimension>,
        now_ms: u64,
    ) -> VResult<u128> {
        ResourceDimensionKind::ALL
            .into_iter()
            .try_fold(0u128, |total, kind| {
                let dimension_id = kind.canonical_id();
                let amount = self.get(dimension_id);
                if amount == 0 {
                    return Ok(total);
                }
                let dimension = registry.get(dimension_id).ok_or_else(|| {
                    VNetworkError::Validation(format!(
                        "resource vector references unregistered dimension {dimension_id}"
                    ))
                })?;
                Self::accumulate_magnitude(
                    total,
                    amount,
                    dimension.effective_unit_value_base_at(now_ms),
                    dimension_id,
                )
            })
    }

    fn accumulate_magnitude(
        total: u128,
        amount: u128,
        unit_value: u128,
        dimension_id: &str,
    ) -> VResult<u128> {
        if unit_value == 0 {
            return Err(VNetworkError::Validation(format!(
                "resource dimension {dimension_id} has no canonical valuation"
            )));
        }
        let value = amount.checked_mul(unit_value).ok_or_else(|| {
            VNetworkError::Validation(
                "resource vector magnitude multiplication overflow".to_string(),
            )
        })?;
        total.checked_add(value).ok_or_else(|| {
            VNetworkError::Validation("resource vector magnitude overflow".to_string())
        })
    }

    pub fn direction_bps(
        &self,
        registry: &BTreeMap<String, ResourceDimension>,
    ) -> VResult<BTreeMap<String, u16>> {
        self.direction_bps_with(registry, None)
    }

    pub fn direction_bps_at(
        &self,
        registry: &BTreeMap<String, ResourceDimension>,
        now_ms: u64,
    ) -> VResult<BTreeMap<String, u16>> {
        self.direction_bps_with(registry, Some(now_ms))
    }

    fn direction_bps_with(
        &self,
        registry: &BTreeMap<String, ResourceDimension>,
        now_ms: Option<u64>,
    ) -> VResult<BTreeMap<String, u16>> {
        let magnitude = match now_ms {
            Some(now_ms) => self.magnitude_base_units_at(registry, now_ms)?,
            None => self.magnitude_base_units(registry)?,
        };
        if magnitude == 0 {
            return Ok(BTreeMap::new());
        }
        let mut entries = Vec::new();
        for kind in ResourceDimensionKind::ALL {
            let dimension_id = kind.canonical_id();
            let amount = self.get(dimension_id);
            if amount == 0 {
                continue;
            }
            let dimension = registry.get(dimension_id).ok_or_else(|| {
                VNetworkError::Validation(format!(
                    "resource vector references unregistered dimension {dimension_id}"
                ))
            })?;
            let unit_value = now_ms
                .map(|now| dimension.effective_unit_value_base_at(now))
                .unwrap_or_else(|| dimension.effective_unit_value_base());
            let value = amount.checked_mul(unit_value).ok_or_else(|| {
                VNetworkError::Validation("resource vector direction overflow".to_string())
            })?;
            entries.push((dimension_id.to_string(), value));
        }

        let mut result = BTreeMap::new();
        let mut allocated = 0u128;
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

/// ResourceVector stores the same fixed four-coordinate value as TokenVector.
/// Wallet-scoped shared resource vector, independent of any one TokenEntity.
/// `token` is the network numeraire used to quote resource markets; it is not
/// a TokenEntity token ID. Compute, Energy and AuthRatio here are shared
/// wallet resources. Do not combine them with the legacy per-token coordinates
/// stored in `TokenBalanceRecord`.
///
/// The legacy `dimensions` wire envelope is retained so existing persisted
/// resource balances and historical state commitments remain readable.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResourceVector {
    inner: crate::token::TokenVector,
    /// Preserves sparse-map keys (including explicit zeroes) for stable
    /// serialization of historical ResourceVectorBalance records.
    present: BTreeSet<&'static str>,
}

impl ResourceVector {
    pub fn zero() -> Self {
        Self::default()
    }

    pub fn new_four(token: u128, compute: u128, energy: u128, auth_ratio_au: u128) -> Self {
        let mut value = Self {
            inner: crate::token::TokenVector::new_four(token, compute, energy, auth_ratio_au),
            present: BTreeSet::new(),
        };
        for id in ["token", "compute", "energy", "authratio"] {
            if value.inner.get(id) > 0 {
                value.present.insert(match id {
                    "token" => "token",
                    "compute" => "compute",
                    "energy" => "energy",
                    _ => "authratio",
                });
            }
        }
        value
    }

    pub fn as_token_vector(&self) -> crate::token::TokenVector {
        self.inner
    }

    pub fn get(&self, dimension_id: &str) -> u128 {
        match dimension_id {
            // Read-only migration alias; new actions must use "token".
            "currency" => self.inner.token,
            _ => self.inner.get(dimension_id),
        }
    }

    pub fn checked_add(&mut self, dimension_id: &str, amount: u128) -> VResult<()> {
        self.inner.checked_add(dimension_id, amount)?;
        let canonical = match dimension_id {
            "token" => "token",
            "compute" => "compute",
            "energy" => "energy",
            "authratio" => "authratio",
            _ => {
                return Err(VNetworkError::Validation(format!(
                    "unsupported resource dimension {dimension_id}; only TOKEN, COMPUTE, ENERGY and AUTH_RATIO are valid"
                )));
            }
        };
        self.present.insert(canonical);
        Ok(())
    }

    pub fn checked_sub(&mut self, dimension_id: &str, amount: u128) -> VResult<()> {
        self.inner.checked_sub(dimension_id, amount)?;
        let canonical = match dimension_id {
            "token" => "token",
            "compute" => "compute",
            "energy" => "energy",
            "authratio" => "authratio",
            _ => {
                return Err(VNetworkError::Validation(format!(
                    "unsupported resource dimension {dimension_id}; only TOKEN, COMPUTE, ENERGY and AUTH_RATIO are valid"
                )));
            }
        };
        if self.inner.get(canonical) == 0 {
            self.present.remove(canonical);
        } else {
            self.present.insert(canonical);
        }
        Ok(())
    }

    pub fn magnitude_base_units(
        &self,
        registry: &BTreeMap<String, ResourceDimension>,
    ) -> VResult<u128> {
        let canonical_registry = Self::canonical_registry(registry);
        self.inner.magnitude_base_units(&canonical_registry)
    }

    pub fn magnitude_base_units_at(
        &self,
        registry: &BTreeMap<String, ResourceDimension>,
        now_ms: u64,
    ) -> VResult<u128> {
        let canonical_registry = Self::canonical_registry(registry);
        self.inner
            .magnitude_base_units_at(&canonical_registry, now_ms)
    }

    pub fn direction_bps(
        &self,
        registry: &BTreeMap<String, ResourceDimension>,
    ) -> VResult<BTreeMap<String, u16>> {
        let canonical_registry = Self::canonical_registry(registry);
        self.inner.direction_bps(&canonical_registry)
    }

    pub fn direction_bps_at(
        &self,
        registry: &BTreeMap<String, ResourceDimension>,
        now_ms: u64,
    ) -> VResult<BTreeMap<String, u16>> {
        let canonical_registry = Self::canonical_registry(registry);
        self.inner.direction_bps_at(&canonical_registry, now_ms)
    }

    fn canonical_registry(
        registry: &BTreeMap<String, ResourceDimension>,
    ) -> BTreeMap<String, ResourceDimension> {
        let mut canonical_registry = registry.clone();
        if !canonical_registry.contains_key("token") {
            if let Some(legacy_token) = canonical_registry.get("currency").cloned() {
                let mut migrated = legacy_token;
                migrated.dimension_id = "token".to_string();
                canonical_registry.insert("token".to_string(), migrated);
            }
        }
        canonical_registry
    }
}

impl From<crate::token::TokenVector> for ResourceVector {
    fn from(vector: crate::token::TokenVector) -> Self {
        Self::new_four(
            vector.token,
            vector.compute,
            vector.energy,
            vector.auth_ratio_au,
        )
    }
}

impl Serialize for ResourceVector {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut dimensions = BTreeMap::new();
        for id in &self.present {
            let amount = if *id == "currency" {
                self.inner.token
            } else {
                self.inner.get(id)
            };
            dimensions.insert((*id).to_string(), amount);
        }
        let mut structure = serializer.serialize_struct("ResourceVector", 1)?;
        structure.serialize_field("dimensions", &dimensions)?;
        structure.end()
    }
}

impl<'de> Deserialize<'de> for ResourceVector {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Wire {
            #[serde(default)]
            dimensions: BTreeMap<String, u128>,
        }
        let wire = Wire::deserialize(deserializer)?;
        let mut result = Self::default();
        for (id, amount) in wire.dimensions {
            match id.as_str() {
                "token" => result
                    .checked_add("token", amount)
                    .map_err(D::Error::custom)?,
                "currency" => {
                    result
                        .inner
                        .checked_add("token", amount)
                        .map_err(D::Error::custom)?;
                    result.present.insert("currency");
                }
                "compute" => result
                    .checked_add("compute", amount)
                    .map_err(D::Error::custom)?,
                "energy" => result
                    .checked_add("energy", amount)
                    .map_err(D::Error::custom)?,
                "authratio" | "auth_ratio_au" => result
                    .checked_add("authratio", amount)
                    .map_err(D::Error::custom)?,
                unsupported => {
                    return Err(D::Error::custom(format!(
                        "legacy resource dimension {unsupported} is unsupported; migrate to TOKEN, COMPUTE, ENERGY or AUTH_RATIO"
                    )));
                }
            }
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
        let fractional_ceil = fractional_product.div_ceil(10_000);
        let threshold = whole + fractional_ceil;
        if threshold <= value {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

/// Per-wallet AuthRatio accrual checkpoint. Evidence remains in the identity
/// profile; this record only prevents repeated accrual of the same elapsed time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthRatioAccrualState {
    pub wallet_id: String,
    pub last_accrued_at_ms: u64,
    /// Fixed-point numerator remainder carried between accrual calls.
    pub fractional_remainder: u128,
    pub total_accrued: u128,
    pub version: u64,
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

/// A single token-asset holding under a wallet address. Token IDs identify
/// assets; they never identify or create wallet addresses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletTokenHolding {
    pub token_id: String,
    pub symbol: String,
    /// Decimal string keeps u128 amounts exact in JavaScript and JSON clients.
    pub amount: String,
    /// Read-only compatibility view of the former token-attached vector.
    /// New shared resources are represented only in `shared_resources`.
    #[serde(default)]
    pub legacy_token_components: BTreeMap<String, String>,
}

/// A committed position whose underlying value is not freely spendable in
/// the wallet's liquid balance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletLockedPosition {
    pub kind: String,
    pub position_id: String,
    pub asset_id: String,
    pub amount: String,
    pub status: String,
}

/// A transferable loan-obligation tag held by this wallet. It is a liability
/// annotation on assets, not a second debit or a second copy of the balance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletLoanObligation {
    pub loan_id: String,
    pub token_id: String,
    pub held_amount: String,
    pub total_outstanding: String,
    #[serde(default)]
    pub unbacked_amount: String,
    pub due_at_ms: Option<u64>,
    pub status: LoanObligationStatus,
}

/// The canonical wallet-facing balance view. It deliberately separates
/// per-token asset holdings, the network numeraire, shared resources, locked
/// positions and loan-obligation annotations. The non-transferable trust score
/// is served separately by the reputation endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletAccountSnapshot {
    pub wallet_id: String,
    pub token_balances: BTreeMap<String, WalletTokenHolding>,
    pub native_token_balance: String,
    pub shared_resources: BTreeMap<String, String>,
    pub locked_positions: Vec<WalletLockedPosition>,
    pub loan_obligations: Vec<WalletLoanObligation>,
    pub valuation_time_ms: u64,
    pub token_balance_version: u64,
    pub resource_balance_version: u64,
    pub resource_updated_at_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ResourceMarketSide {
    Buy,
    Sell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ResourceMarketOrderStatus {
    Open,
    Filled,
    Cancelled,
    Expired,
}

/// Fully collateralized limit order for one resource dimension quoted in
/// the canonical Token dimension. Orders are matched deterministically on-chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceMarketOrder {
    pub order_id: String,
    pub dimension_id: String,
    pub quote_dimension_id: String,
    pub wallet_id: String,
    pub side: ResourceMarketSide,
    pub original_amount: u128,
    pub remaining_amount: u128,
    pub limit_price_base: u128,
    pub escrow_wallet_id: String,
    pub created_at_ms: u64,
    pub expires_at_ms: u64,
    pub status: ResourceMarketOrderStatus,
    pub version: u64,
}

/// Immutable settlement record produced by a deterministic batch clearing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceMarketTrade {
    pub trade_id: String,
    pub dimension_id: String,
    pub quote_dimension_id: String,
    pub buy_order_id: String,
    pub sell_order_id: String,
    pub buyer_wallet_id: String,
    pub seller_wallet_id: String,
    pub amount: u128,
    pub price_base: u128,
    pub quote_amount: u128,
    pub settled_at_ms: u64,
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
pub struct StakeSlashRecord {
    pub amount: u128,
    pub reason: String,
    pub evidence_ref: String,
    pub evidence_hash: String,
    pub actor_pubkey: String,
    pub timestamp_ms: u64,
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
    #[serde(default)]
    pub slash_history: Vec<StakeSlashRecord>,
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
    Cancelled,
}

/// Payout-wallet consent for one projection. The approvals sign every field
/// that can cause a debit, including the asset, beneficiary, principal, limits,
/// settlement start, expiry, network and protocol domain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectionPayoutMandate {
    pub projection_id: String,
    /// Wallet whose principal funds the projection and whose liability is being settled.
    #[serde(default)]
    pub source_wallet_id: String,
    pub destination_wallet_id: String,
    pub payout_wallet_id: String,
    pub asset: EconomicAsset,
    pub principal: u128,
    pub max_gain: u128,
    pub max_loss_bps: u16,
    pub not_before_ms: u64,
    pub expires_at_ms: u64,
    pub nonce: String,
    pub approvals: Vec<(String, String)>,
}

impl Default for ProjectionPayoutMandate {
    fn default() -> Self {
        Self {
            projection_id: String::new(),
            source_wallet_id: String::new(),
            destination_wallet_id: String::new(),
            payout_wallet_id: String::new(),
            asset: EconomicAsset::Token(String::new()),
            principal: 0,
            max_gain: 0,
            max_loss_bps: 0,
            not_before_ms: 0,
            expires_at_ms: 0,
            nonce: String::new(),
            approvals: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectionSettlementOutcome<'a> {
    pub gain: u128,
    pub loss: u128,
    pub outcome_tag: &'a str,
    pub evidence_ref: &'a str,
    pub evidence_hash: &'a str,
}

impl ProjectionPayoutMandate {
    /// Empty mandates are the on-wire representation of projections created
    /// before the v2.2.0 activation. They may be replayed under v2.1.0, but are
    /// cancelled by the activation migration and are never accepted afterwards.
    pub fn is_legacy(&self) -> bool {
        self.projection_id.is_empty()
            && self.source_wallet_id.is_empty()
            && self.destination_wallet_id.is_empty()
            && self.payout_wallet_id.is_empty()
            && self.asset == EconomicAsset::Token(String::new())
            && self.principal == 0
            && self.max_gain == 0
            && self.max_loss_bps == 0
            && self.not_before_ms == 0
            && self.expires_at_ms == 0
            && self.nonce.is_empty()
            && self.approvals.is_empty()
    }

    pub fn is_legacy_box(value: &Self) -> bool {
        value.is_legacy()
    }

    /// Validates mandate terms before the payout wallet signs them.
    /// The approval list is intentionally allowed to be empty at this stage.
    pub fn validate_terms(&self) -> VResult<()> {
        let valid = !self.projection_id.trim().is_empty()
            && !self.source_wallet_id.trim().is_empty()
            && !self.destination_wallet_id.trim().is_empty()
            && !self.payout_wallet_id.trim().is_empty()
            && !self.asset.id().trim().is_empty()
            && self.principal > 0
            && self.max_gain <= self.principal
            && self.max_loss_bps <= 10_000
            && self.not_before_ms > 0
            && self.expires_at_ms > self.not_before_ms
            && !self.nonce.trim().is_empty();
        if !valid {
            return Err(VNetworkError::Validation(
                "projection payout mandate is incomplete or has unsafe limits".to_string(),
            ));
        }
        Ok(())
    }

    /// Validates a complete, persisted mandate including payout-wallet approvals.
    pub fn validate(&self) -> VResult<()> {
        self.validate_terms()?;
        if self.approvals.is_empty()
            || self.approvals.iter().any(|(public_key, signature)| {
                public_key.trim().is_empty() || signature.trim().is_empty()
            })
        {
            return Err(VNetworkError::Validation(
                "projection payout mandate has no valid payout-wallet approvals".to_string(),
            ));
        }
        Ok(())
    }

    pub fn signing_bytes(&self, network_id: &str, protocol_version: &str) -> VResult<Vec<u8>> {
        self.validate_terms()?;
        canonical_json_bytes(&serde_json::json!({
            "asset": &self.asset,
            "destination_wallet_id": &self.destination_wallet_id,
            "domain": "evechain/projection-payout-mandate/v2",
            "expires_at_ms": self.expires_at_ms,
            "max_gain": self.max_gain.to_string(),
            "max_loss_bps": self.max_loss_bps,
            "network_id": network_id,
            "nonce": &self.nonce,
            "not_before_ms": self.not_before_ms,
            "principal": self.principal.to_string(),
            "projection_id": &self.projection_id,
            "protocol_version": protocol_version,
            "source_wallet_id": &self.source_wallet_id,
            "payout_wallet_id": &self.payout_wallet_id,
        }))
    }

    /// Signs one exact settlement result after the payout wallet reviews the
    /// evidence reference and digest. This is counterparty approval, not an
    /// oracle proof: the digest cannot prove arbitrary off-chain data is true.
    pub fn settlement_signing_bytes(
        &self,
        network_id: &str,
        protocol_version: &str,
        outcome: &ProjectionSettlementOutcome<'_>,
    ) -> VResult<Vec<u8>> {
        self.validate()?;
        canonical_json_bytes(&serde_json::json!({
            "asset": &self.asset,
            "destination_wallet_id": &self.destination_wallet_id,
            "domain": "evechain/projection-settlement-approval/v2",
            "evidence_hash": outcome.evidence_hash,
            "evidence_ref": outcome.evidence_ref,
            "expires_at_ms": self.expires_at_ms,
            "gain": outcome.gain.to_string(),
            "loss": outcome.loss.to_string(),
            "max_gain": self.max_gain.to_string(),
            "max_loss_bps": self.max_loss_bps,
            "network_id": network_id,
            "nonce": &self.nonce,
            "not_before_ms": self.not_before_ms,
            "outcome_tag": outcome.outcome_tag,
            "payout_wallet_id": &self.payout_wallet_id,
            "principal": self.principal.to_string(),
            "projection_id": &self.projection_id,
            "protocol_version": protocol_version,
            "source_wallet_id": &self.source_wallet_id,
        }))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectionPosition {
    pub projection_id: String,
    pub wallet_id: String,
    pub asset: EconomicAsset,
    pub principal: u128,
    pub payout_wallet_id: String,
    #[serde(default, skip_serializing_if = "ProjectionPayoutMandate::is_legacy")]
    pub payout_mandate: ProjectionPayoutMandate,
    pub created_at_ms: u64,
    pub settlement_after_ms: u64,
    pub max_loss_bps: u16,
    pub status: ProjectionStatus,
    pub loss_amount: u128,
    pub gain_amount: u128,
    pub outcome_tag: Option<String>,
    pub outcome_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome_evidence_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome_evidence_hash: Option<String>,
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
    /// The portion of outstanding debt that is not represented by tagged
    /// transferable token units (for example accrued interest or fees burned
    /// while tagged value moved between wallets).
    #[serde(default, skip_serializing_if = "is_zero_u128")]
    pub unbacked_amount: u128,
    /// Current holders of units carrying this obligation.
    #[serde(default)]
    pub holdings: BTreeMap<String, u128>,
    pub due_at_ms: Option<u64>,
    pub status: LoanObligationStatus,
    pub created_at_ms: u64,
    pub version: u64,
}

#[cfg(test)]
mod loan_obligation_wire_compatibility_tests {
    use super::*;

    #[test]
    fn zero_unbacked_amount_preserves_legacy_loan_tag_wire_shape() {
        let tag = LoanObligationTag {
            loan_id: "loan-legacy".to_string(),
            token_id: "token".to_string(),
            borrower_wallet_id: "borrower".to_string(),
            outstanding_amount: 100,
            unbacked_amount: 0,
            holdings: BTreeMap::from([("borrower".to_string(), 100)]),
            due_at_ms: Some(10),
            status: LoanObligationStatus::Active,
            created_at_ms: 1,
            version: 1,
        };
        let value = serde_json::to_value(tag).unwrap();
        assert!(value.get("unbacked_amount").is_none());

        let decoded: LoanObligationTag = serde_json::from_value(serde_json::json!({
            "loan_id": "loan-legacy",
            "token_id": "token",
            "borrower_wallet_id": "borrower",
            "outstanding_amount": 100,
            "holdings": {"borrower": 100},
            "due_at_ms": 10,
            "status": "ACTIVE",
            "created_at_ms": 1,
            "version": 1
        }))
        .unwrap();
        assert_eq!(decoded.unbacked_amount, 0);
    }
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
    ConsumeResource {
        dimension_id: String,
        wallet_id: String,
        amount: u128,
        reason: String,
    },
    AccrueAuthRatio {
        wallet_id: String,
    },
    PlaceResourceOrder {
        order_id: String,
        dimension_id: String,
        quote_dimension_id: String,
        wallet_id: String,
        side: ResourceMarketSide,
        amount: u128,
        limit_price_base: u128,
        expires_at_ms: u64,
    },
    CancelResourceOrder {
        order_id: String,
    },
    ClearResourceMarket {
        dimension_id: String,
        quote_dimension_id: String,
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
        evidence_ref: String,
        evidence_hash: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        evidence: Option<Box<EquivocationEvidence>>,
    },
    CreateProjection {
        projection_id: String,
        wallet_id: String,
        asset: EconomicAsset,
        amount: u128,
        payout_wallet_id: String,
        settlement_after_ms: u64,
        max_loss_bps: u16,
        #[serde(
            default,
            skip_serializing_if = "ProjectionPayoutMandate::is_legacy_box"
        )]
        payout_mandate: Box<ProjectionPayoutMandate>,
    },
    SettleProjection {
        projection_id: String,
        gain: u128,
        loss: u128,
        outcome_tag: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        evidence_ref: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        evidence_hash: String,
        /// Exact-outcome approvals from the payout wallet, rechecked at settlement.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        payout_approvals: Vec<(String, String)>,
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
                kind,
                issuer_wallet_id,
                max_supply,
                unit_value_base,
                transferable,
            } if dimension_id != kind.canonical_id()
                || issuer_wallet_id.trim().is_empty()
                || *max_supply == 0
                || *unit_value_base == 0
                || !*transferable
                || (*kind == ResourceDimensionKind::Token && *unit_value_base != 1) =>
            {
                Err(bad("resource dimensions are fixed to token, compute, energy and authratio; each must use its canonical ID, a positive cap, a positive valuation, and transferability (Token is fixed at one base unit)"))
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
            Self::TransferResource {
                from_wallet_id,
                to_wallet_id,
                ..
            } if from_wallet_id == to_wallet_id => {
                Err(bad("resource transfer requires distinct source and destination wallets"))
            }
            Self::ConsumeResource { dimension_id, wallet_id, amount, reason }
                if dimension_id.trim().is_empty()
                    || wallet_id.trim().is_empty()
                    || *amount == 0
                    || reason.trim().is_empty() =>
            {
                Err(bad("resource consumption requires a dimension, wallet, positive amount and reason"))
            }
            Self::AccrueAuthRatio { wallet_id }
                if wallet_id.trim().is_empty() =>
            {
                Err(bad("AuthRatio accrual requires a wallet ID"))
            }
            Self::PlaceResourceOrder {
                order_id,
                dimension_id,
                quote_dimension_id,
                wallet_id,
                amount,
                limit_price_base,
                expires_at_ms,
                ..
            } if order_id.trim().is_empty()
                || dimension_id.trim().is_empty()
                || quote_dimension_id.trim().is_empty()
                || wallet_id.trim().is_empty()
                || dimension_id == quote_dimension_id
                || *amount == 0
                || *limit_price_base == 0
                || *expires_at_ms == 0 =>
            {
                Err(bad("resource market order requires distinct dimensions, an ID, wallet, positive size and price, and expiry"))
            }
            Self::CancelResourceOrder { order_id } if order_id.trim().is_empty() => {
                Err(bad("resource market order ID is required"))
            }
            Self::ClearResourceMarket { dimension_id, quote_dimension_id }
                if dimension_id.trim().is_empty()
                    || quote_dimension_id.trim().is_empty()
                    || dimension_id == quote_dimension_id =>
            {
                Err(bad("market clearing requires distinct resource and quote dimensions"))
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
                evidence_ref,
                evidence_hash,
                evidence,
            } if stake_id.trim().is_empty()
                || *amount == 0
                || reason.trim().is_empty()
                || evidence_ref.trim().is_empty()
                || evidence_hash.len() != 64
                || !evidence_hash.bytes().all(|byte| byte.is_ascii_hexdigit()) =>
            {
                Err(bad(
                    "stake slashing requires an ID, positive amount, reason, evidence reference and 32-byte evidence digest",
                ))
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
            Self::CreateProjection {
                payout_mandate, ..
            } if payout_mandate.is_legacy() => Ok(()),
            Self::CreateProjection {
                projection_id,
                wallet_id,
                asset,
                amount,
                payout_wallet_id,
                settlement_after_ms,
                max_loss_bps,
                payout_mandate,
            } => {
                payout_mandate.validate()?;
                if payout_mandate.projection_id != *projection_id
                    || payout_mandate.destination_wallet_id != *wallet_id
                    || payout_mandate.payout_wallet_id != *payout_wallet_id
                    || payout_mandate.asset != *asset
                    || payout_mandate.principal != *amount
                    || payout_mandate.max_loss_bps != *max_loss_bps
                    || payout_mandate.not_before_ms != *settlement_after_ms
                {
                    return Err(bad(
                        "projection payout mandate does not bind the exact projection terms",
                    ));
                }
                Ok(())
            }
            Self::SettleProjection {
                projection_id,
                outcome_tag,
                evidence_ref,
                evidence_hash,
                ..
            } if projection_id.trim().is_empty() || outcome_tag.trim().is_empty() => {
                Err(bad(
                    "projection settlement requires an ID and outcome tag",
                ))
            }
            Self::SettleProjection {
                evidence_ref,
                evidence_hash,
                ..
            } if evidence_ref.is_empty() && evidence_hash.is_empty() => Ok(()),
            Self::SettleProjection {
                evidence_ref,
                evidence_hash,
                payout_approvals,
                ..
            } if evidence_ref.trim().is_empty()
                || evidence_ref.len() > 2_048
                || evidence_ref.chars().any(char::is_control)
                || evidence_hash.len() != 64
                || !evidence_hash.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
                || payout_approvals.iter().any(|(public_key, signature)| {
                    public_key.trim().is_empty() || signature.trim().is_empty()
                }) =>
            {
                Err(bad(
                    "projection settlement requires a 32-byte evidence digest and reference",
                ))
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
            Self::ConsumeResource { .. } => "VEC_ECONOMY_RESOURCE_CONSUME",
            Self::AccrueAuthRatio { .. } => "VEC_ECONOMY_AUTH_RATIO_ACCRUE",
            Self::PlaceResourceOrder { .. } => "VEC_ECONOMY_MARKET_ORDER_PLACE",
            Self::CancelResourceOrder { .. } => "VEC_ECONOMY_MARKET_ORDER_CANCEL",
            Self::ClearResourceMarket { .. } => "VEC_ECONOMY_MARKET_CLEAR",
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
            | Self::TransferResource { dimension_id, .. }
            | Self::ConsumeResource { dimension_id, .. }
            | Self::ClearResourceMarket { dimension_id, .. } => dimension_id,
            Self::AccrueAuthRatio { wallet_id, .. } => wallet_id,
            Self::PlaceResourceOrder { order_id, .. } | Self::CancelResourceOrder { order_id } => {
                order_id
            }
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

#[cfg(test)]
mod unified_resource_vector_tests {
    use super::*;

    fn dimension(id: &str, kind: ResourceDimensionKind, unit_value: u128) -> ResourceDimension {
        ResourceDimension {
            dimension_id: id.to_string(),
            kind,
            issuer_wallet_id: "issuer".to_string(),
            max_supply: u128::MAX,
            total_supply: 0,
            total_consumed: 0,
            unit_value_base: unit_value,
            market_price_base: None,
            market_price_updated_at_ms: None,
            transferable: true,
            created_at_ms: 1,
            created_by: "issuer".to_string(),
            version: 1,
        }
    }

    #[test]
    fn resource_and_token_vectors_share_the_same_four_coordinates() {
        let vector = ResourceVector::new_four(10, 20, 30, 40);
        assert_eq!(
            vector.as_token_vector(),
            crate::TokenVector::new_four(10, 20, 30, 40)
        );
        assert_eq!(vector.get("token"), 10);
        assert_eq!(vector.get("compute"), 20);
        assert_eq!(vector.get("energy"), 30);
        assert_eq!(vector.get("authratio"), 40);
    }

    #[test]
    fn unified_vector_round_trips_legacy_sparse_map_wire_format() {
        let legacy = serde_json::json!({
            "dimensions": {
                "compute": 120,
                "energy": 35,
                "authratio": 7
            }
        });
        let vector: ResourceVector = serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(
            vector.as_token_vector(),
            crate::TokenVector::new_four(0, 120, 35, 7)
        );
        assert_eq!(serde_json::to_value(&vector).unwrap(), legacy);

        let legacy_currency = serde_json::json!({
            "dimensions": {
                "currency": 50
            }
        });
        let migrated: ResourceVector = serde_json::from_value(legacy_currency.clone()).unwrap();
        assert_eq!(migrated.get("token"), 50);
        assert_eq!(serde_json::to_value(migrated).unwrap(), legacy_currency);
    }

    #[test]
    fn unified_vector_magnitude_and_direction_use_market_prices() {
        let registry = BTreeMap::from([
            (
                "token".to_string(),
                dimension("token", ResourceDimensionKind::Token, 1),
            ),
            (
                "compute".to_string(),
                dimension("compute", ResourceDimensionKind::Compute, 2),
            ),
            (
                "energy".to_string(),
                dimension("energy", ResourceDimensionKind::Energy, 3),
            ),
            (
                "authratio".to_string(),
                dimension("authratio", ResourceDimensionKind::AuthRatio, 4),
            ),
        ]);
        let vector = ResourceVector::new_four(10, 20, 30, 40);
        assert_eq!(vector.magnitude_base_units(&registry).unwrap(), 300);
        let direction = vector.direction_bps(&registry).unwrap();
        assert_eq!(
            direction.values().copied().map(u32::from).sum::<u32>(),
            10_000
        );
        assert_eq!(direction.get("token"), Some(&333));
        assert_eq!(direction.get("compute"), Some(&1_333));
        assert_eq!(direction.get("energy"), Some(&3_000));
        assert_eq!(direction.get("authratio"), Some(&5_334));

        let mut market_registry = registry;
        market_registry.get_mut("energy").unwrap().market_price_base = Some(5);
        assert_eq!(vector.magnitude_base_units(&market_registry).unwrap(), 360);
    }

    #[test]
    fn stale_or_future_market_prices_fall_back_to_committed_valuation() {
        let mut authratio = dimension("authratio", ResourceDimensionKind::AuthRatio, 4);
        authratio.market_price_base = Some(50);
        authratio.market_price_updated_at_ms = Some(1_000);
        let registry = BTreeMap::from([("authratio".to_string(), authratio)]);
        let vector = ResourceVector::new_four(0, 0, 0, 10);

        assert_eq!(
            vector.magnitude_base_units_at(&registry, 1_000).unwrap(),
            500
        );
        assert_eq!(
            vector
                .magnitude_base_units_at(&registry, 1_000 + RESOURCE_MARKET_PRICE_MAX_AGE_MS)
                .unwrap(),
            500
        );
        assert_eq!(
            vector
                .magnitude_base_units_at(&registry, 1_001 + RESOURCE_MARKET_PRICE_MAX_AGE_MS)
                .unwrap(),
            40
        );
        assert_eq!(
            vector
                .direction_bps_at(&registry, 1_001 + RESOURCE_MARKET_PRICE_MAX_AGE_MS)
                .unwrap()
                .get("authratio"),
            Some(&10_000)
        );

        let mut future = registry.clone();
        future
            .get_mut("authratio")
            .unwrap()
            .market_price_updated_at_ms = Some(2_000);
        assert_eq!(vector.magnitude_base_units_at(&future, 1_999).unwrap(), 40);
    }
}
