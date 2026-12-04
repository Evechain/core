use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const DEECO_SCHEMA_VERSION: u16 = 1;
pub const DEECO_INDEX_SCALE: u128 = 10_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeEcoPolicy {
    pub allow_imports: bool,
    pub allow_exports: bool,
    pub import_tariff_bps: u16,
    pub export_levy_bps: u16,
    pub minimum_reserve_ratio_bps: u16,
    pub target_inflation_bps: u16,
    pub maximum_price_shock_bps: u16,
    pub maximum_credit_to_gdp_bps: u32,
    pub minimum_price_reporters: u16,
    pub maximum_trade_value: Option<u128>,
    pub blocked_token_ids: BTreeSet<String>,
    pub blocked_counterparty_economies: BTreeSet<String>,
}

impl Default for DeEcoPolicy {
    fn default() -> Self {
        Self {
            allow_imports: true,
            allow_exports: true,
            import_tariff_bps: 0,
            export_levy_bps: 0,
            minimum_reserve_ratio_bps: 1_000,
            target_inflation_bps: 200,
            maximum_price_shock_bps: 3_000,
            maximum_credit_to_gdp_bps: 60_000,
            minimum_price_reporters: 3,
            maximum_trade_value: None,
            blocked_token_ids: BTreeSet::new(),
            blocked_counterparty_economies: BTreeSet::new(),
        }
    }
}

impl DeEcoPolicy {
    pub fn validate(&self) -> Result<(), String> {
        for (field, value) in [
            ("import_tariff_bps", self.import_tariff_bps),
            ("export_levy_bps", self.export_levy_bps),
            ("minimum_reserve_ratio_bps", self.minimum_reserve_ratio_bps),
            ("target_inflation_bps", self.target_inflation_bps),
            ("maximum_price_shock_bps", self.maximum_price_shock_bps),
        ] {
            if value > 10_000 {
                return Err(format!("{field} must not exceed 10000 basis points"));
            }
        }
        if self.minimum_price_reporters == 0 {
            return Err("minimum_price_reporters must be at least one".to_string());
        }
        if self.maximum_credit_to_gdp_bps > 1_000_000 {
            return Err(
                "maximum_credit_to_gdp_bps exceeds the protocol safety ceiling".to_string(),
            );
        }
        if self.maximum_trade_value == Some(0) {
            return Err("maximum_trade_value must be positive when configured".to_string());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeEcoShockType {
    Demand,
    Supply,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeEcoTradeDirection {
    Domestic,
    Import,
    Export,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeEcoBasketItem {
    pub token_id: String,
    pub weight_bps: u16,
    pub base_price: u128,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeEcoPriceObservation {
    pub token_id: String,
    pub consumer_price: u128,
    pub producer_price: u128,
    pub reporter_pubkey: String,
    pub observer_wallet_id: String,
    pub observed_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeEcoProductionRecord {
    pub activity_id: String,
    pub sector: String,
    pub output_token_id: String,
    pub output_quantity: u128,
    pub gross_output_value: u128,
    pub intermediate_input_value: u128,
    pub value_added: u128,
    pub producer_wallet_id: String,
    pub reported_by: String,
    pub recorded_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeEcoTradeRecord {
    pub trade_id: String,
    pub commodity_token_id: String,
    pub currency_token_id: String,
    pub seller_wallet_id: String,
    pub buyer_wallet_id: String,
    pub counterparty_economy_id: Option<String>,
    pub direction: DeEcoTradeDirection,
    pub quantity: u128,
    pub unit_price: u128,
    pub gross_value: u128,
    pub tariff_or_levy: u128,
    pub recorded_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeEcoMarketState {
    pub market_id: String,
    pub demand_index_bps: u32,
    pub supply_index_bps: u32,
    pub indicative_price_index_bps: u32,
    pub last_shock: Option<DeEcoShockType>,
    pub last_shock_magnitude_bps: i32,
    pub updated_at_ms: u64,
}

impl DeEcoMarketState {
    pub fn new(market_id: impl Into<String>, timestamp_ms: u64) -> Self {
        Self {
            market_id: market_id.into(),
            demand_index_bps: 10_000,
            supply_index_bps: 10_000,
            indicative_price_index_bps: 10_000,
            last_shock: None,
            last_shock_magnitude_bps: 0,
            updated_at_ms: timestamp_ms,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeEcoEconomy {
    pub schema_version: u16,
    pub economy_id: String,
    pub name: String,
    pub space_id: String,
    pub region_id: Option<String>,
    pub base_token_id: String,
    pub treasury_wallet_id: String,
    pub reserve_wallet_id: String,
    pub owner_pubkey: String,
    pub policy: DeEcoPolicy,
    pub cpi_basket: Vec<DeEcoBasketItem>,
    pub ppi_basket: Vec<DeEcoBasketItem>,
    pub price_observations: BTreeMap<String, Vec<DeEcoPriceObservation>>,
    pub production: Vec<DeEcoProductionRecord>,
    pub trades: Vec<DeEcoTradeRecord>,
    pub markets: BTreeMap<String, DeEcoMarketState>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeEcoMacroReport {
    pub economy_id: String,
    pub as_of_ms: u64,
    pub cpi_index_bps: Option<u128>,
    pub ppi_index_bps: Option<u128>,
    pub inflation_rate_bps: Option<i128>,
    pub producer_price_change_bps: Option<i128>,
    pub nominal_gdp: u128,
    pub real_gdp: u128,
    pub exports_value: u128,
    pub imports_value: u128,
    pub trade_balance: i128,
    pub tariff_and_levy_revenue: u128,
    pub global_money_supply: u128,
    pub local_circulating_money_supply: u128,
    pub reserve_balance: u128,
    pub reserve_ratio_bps: Option<u128>,
    pub outstanding_credit: u128,
    pub overdue_credit: u128,
    pub defaulted_loans: u64,
    pub credit_to_gdp_bps: Option<u128>,
    pub market_count: usize,
    pub data_quality: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_rejects_unsafe_basis_points_and_zero_reporters() {
        let policy = DeEcoPolicy {
            import_tariff_bps: 10_001,
            ..DeEcoPolicy::default()
        };
        assert!(policy.validate().is_err());

        let policy = DeEcoPolicy {
            minimum_price_reporters: 0,
            ..DeEcoPolicy::default()
        };
        assert!(policy.validate().is_err());
    }

    #[test]
    fn default_policy_is_usable_and_does_not_impose_tariffs() {
        let policy = DeEcoPolicy::default();
        assert_eq!(policy.validate(), Ok(()));
        assert_eq!(policy.import_tariff_bps, 0);
        assert!(policy.allow_imports && policy.allow_exports);
    }

    #[test]
    fn market_starts_at_neutral_equilibrium() {
        let market = DeEcoMarketState::new("food", 123);
        assert_eq!(market.demand_index_bps, 10_000);
        assert_eq!(market.supply_index_bps, 10_000);
        assert_eq!(market.indicative_price_index_bps, 10_000);
    }
}
