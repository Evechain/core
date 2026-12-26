use crate::error::{VNetworkError, VResult};
use serde::de::Error as DeError;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

pub const TOKEN_VECTOR_DIMENSIONS: usize = 4;
pub const TOKEN_SCHEMA_VERSION: u16 = 4;

/// Legacy per-token vector attached to one `TokenEntity` holding.
/// Every `TokenBalanceRecord` is keyed by both TokenId and WalletId; its
/// Compute/Energy/AuthRatio coordinates are scoped to that token and are not
/// the wallet's shared resource balances. Those shared balances live in
/// `ResourceVectorBalance` and must never be added to these coordinates.
/// The four names are preserved in this wire type for v2.1 replay compatibility.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
pub struct TokenVector {
    pub token: u128,
    #[serde(default, skip_serializing_if = "is_zero_u128")]
    pub compute: u128,
    pub energy: u128,
    pub auth_ratio_au: u128,
}

fn is_zero_u128(value: &u128) -> bool {
    *value == 0
}

/// Wire representation for canonical vectors and pre-v4 extensible maps.
/// A single struct is used instead of an untagged enum so replay from
/// serde_json::Value follows the same deserialization path as direct JSON input.
#[derive(Deserialize)]
struct TokenVectorWire {
    #[serde(default)]
    token: Option<u128>,
    #[serde(default)]
    compute: u128,
    #[serde(default)]
    energy: u128,
    #[serde(default, alias = "authratio")]
    auth_ratio_au: u128,
    #[serde(default)]
    dimensions: Option<BTreeMap<String, u128>>,
}

impl<'de> Deserialize<'de> for TokenVector {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = TokenVectorWire::deserialize(deserializer)?;
        if let Some(dimensions) = wire.dimensions {
            let mut vector = Self::zero();
            for (dimension, amount) in dimensions {
                match dimension.as_str() {
                    "token" | "currency" => vector.token = amount,
                    "compute" => vector.compute = amount,
                    "energy" => vector.energy = amount,
                    "authratio" | "auth_ratio_au" => vector.auth_ratio_au = amount,
                    unsupported => {
                        return Err(D::Error::custom(format!(
                            "legacy resource dimension {unsupported} is unsupported; migrate to TOKEN, COMPUTE, ENERGY or AUTH_RATIO"
                        )));
                    }
                }
            }
            return Ok(vector);
        }

        let token = wire.token.ok_or_else(|| D::Error::missing_field("token"))?;
        Ok(Self::new_four(
            token,
            wire.compute,
            wire.energy,
            wire.auth_ratio_au,
        ))
    }
}

impl TokenVector {
    pub fn zero() -> Self {
        Self {
            token: 0,
            compute: 0,
            energy: 0,
            auth_ratio_au: 0,
        }
    }

    /// Backwards-compatible three-argument constructor for legacy callers.
    /// New code should prefer `new_four` and supply all dimensions explicitly.
    pub fn new(token: u128, auth_ratio_au: u128, energy: u128) -> Self {
        Self {
            token,
            compute: 0,
            energy,
            auth_ratio_au,
        }
    }

    pub fn new_four(token: u128, compute: u128, energy: u128, auth_ratio_au: u128) -> Self {
        Self {
            token,
            compute,
            energy,
            auth_ratio_au,
        }
    }

    pub fn from_slice(components: &[u128]) -> VResult<Self> {
        if components.len() != TOKEN_VECTOR_DIMENSIONS {
            return Err(VNetworkError::DimensionInvariant(format!(
                "token vector must have exactly 4 dimensions [token, compute, energy, authratio], got {}",
                components.len()
            )));
        }
        Ok(Self::new_four(
            components[0],
            components[1],
            components[2],
            components[3],
        ))
    }

    /// Explicit migration helper for legacy 2D [token, energy] records.
    pub fn migrate_legacy_2d(components: &[u128], initial_auth_ratio_au: u128) -> VResult<Self> {
        if components.len() != 2 {
            return Err(VNetworkError::DimensionInvariant(format!(
                "legacy 2D migration requires exactly 2 dimensions, got {}",
                components.len()
            )));
        }
        Ok(Self::new_four(
            components[0],
            0,
            components[1],
            initial_auth_ratio_au,
        ))
    }

    /// Explicit migration from schema v3 ordering [token, auth_ratio, energy].
    pub fn migrate_legacy_3d(components: &[u128]) -> VResult<Self> {
        if components.len() != 3 {
            return Err(VNetworkError::DimensionInvariant(format!(
                "legacy 3D migration requires exactly 3 dimensions, got {}",
                components.len()
            )));
        }
        Ok(Self::new_four(
            components[0],
            0,
            components[2],
            components[1],
        ))
    }

    pub fn as_array(&self) -> [u128; 4] {
        [self.token, self.compute, self.energy, self.auth_ratio_au]
    }

    pub fn checked_add_token(self, amount: u128) -> VResult<Self> {
        let token = self
            .token
            .checked_add(amount)
            .ok_or_else(|| VNetworkError::Validation("token balance overflow".to_string()))?;
        Ok(Self { token, ..self })
    }

    pub fn checked_sub_token(self, amount: u128) -> VResult<Self> {
        let token = self.token.checked_sub(amount).ok_or_else(|| {
            VNetworkError::InsufficientBalance(format!(
                "insufficient token balance: available {}, required {}",
                self.token, amount
            ))
        })?;
        Ok(Self { token, ..self })
    }

    pub fn checked_add_vector(self, amount: TokenVector) -> VResult<Self> {
        Ok(Self {
            token: self.token.checked_add(amount.token).ok_or_else(|| {
                VNetworkError::Validation("token vector Token overflow".to_string())
            })?,
            compute: self.compute.checked_add(amount.compute).ok_or_else(|| {
                VNetworkError::Validation("token vector Compute overflow".to_string())
            })?,
            energy: self.energy.checked_add(amount.energy).ok_or_else(|| {
                VNetworkError::Validation("token vector Energy overflow".to_string())
            })?,
            auth_ratio_au: self
                .auth_ratio_au
                .checked_add(amount.auth_ratio_au)
                .ok_or_else(|| {
                    VNetworkError::Validation("token vector AuthRatio overflow".to_string())
                })?,
        })
    }

    pub fn checked_sub_vector(self, amount: TokenVector) -> VResult<Self> {
        Ok(Self {
            token: self.token.checked_sub(amount.token).ok_or_else(|| {
                VNetworkError::InsufficientBalance("insufficient Token component".to_string())
            })?,
            compute: self.compute.checked_sub(amount.compute).ok_or_else(|| {
                VNetworkError::InsufficientBalance("insufficient Compute component".to_string())
            })?,
            energy: self.energy.checked_sub(amount.energy).ok_or_else(|| {
                VNetworkError::InsufficientBalance("insufficient Energy component".to_string())
            })?,
            auth_ratio_au: self
                .auth_ratio_au
                .checked_sub(amount.auth_ratio_au)
                .ok_or_else(|| {
                    VNetworkError::InsufficientBalance(
                        "insufficient AuthRatio component".to_string(),
                    )
                })?,
        })
    }

    /// The Token component may incur a protocol drain. Compute, Energy and
    /// AuthRatio units are conserved across a vector transfer.
    pub fn verify_transfer_invariant(
        before_from: &TokenVector,
        after_from: &TokenVector,
        before_to: &TokenVector,
        after_to: &TokenVector,
    ) -> VResult<()> {
        let conserve =
            |before_a: u128, before_b: u128, after_a: u128, after_b: u128, name: &str| {
                let before = before_a.checked_add(before_b).ok_or_else(|| {
                    VNetworkError::Validation(format!("{name} conservation check overflow"))
                })?;
                let after = after_a.checked_add(after_b).ok_or_else(|| {
                    VNetworkError::Validation(format!("{name} conservation check overflow"))
                })?;
                if before != after {
                    return Err(VNetworkError::DimensionInvariant(format!(
                        "{name} must be conserved across a vector transfer"
                    )));
                }
                Ok(())
            };
        conserve(
            before_from.compute,
            before_to.compute,
            after_from.compute,
            after_to.compute,
            "Compute",
        )?;
        conserve(
            before_from.energy,
            before_to.energy,
            after_from.energy,
            after_to.energy,
            "Energy",
        )?;
        conserve(
            before_from.auth_ratio_au,
            before_to.auth_ratio_au,
            after_from.auth_ratio_au,
            after_to.auth_ratio_au,
            "AuthRatio",
        )?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TransferScope {
    SameWallet,
    DifferentWalletsSameRegion,
    DifferentRegionsSameSpace,
    DifferentSpaces,
}

impl TransferScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            TransferScope::SameWallet => "SAME_WALLET",
            TransferScope::DifferentWalletsSameRegion => "DIFFERENT_WALLETS_SAME_REGION",
            TransferScope::DifferentRegionsSameSpace => "DIFFERENT_REGIONS_SAME_SPACE",
            TransferScope::DifferentSpaces => "DIFFERENT_SPACES",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "status", content = "bps", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ScopeDrainRate {
    #[default]
    Unconfigured,
    ConfiguredBps(u16),
}

impl ScopeDrainRate {
    pub fn validate(&self) -> VResult<()> {
        if let ScopeDrainRate::ConfiguredBps(bps) = self {
            if *bps > 10_000 {
                return Err(VNetworkError::Validation(format!(
                    "drain rate bps `{bps}` exceeds maximum 10000"
                )));
            }
        }
        Ok(())
    }
}

pub const DRAIN_POLICY_VERSION: u16 = 1;

fn default_drain_policy_version() -> u16 {
    DRAIN_POLICY_VERSION
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrainPolicy {
    #[serde(default = "default_drain_policy_version")]
    pub policy_version: u16,
    #[serde(default)]
    pub same_wallet: ScopeDrainRate,
    #[serde(default)]
    pub different_wallets_same_region: ScopeDrainRate,
    #[serde(default)]
    pub different_regions_same_space: ScopeDrainRate,
    #[serde(default)]
    pub different_spaces: ScopeDrainRate,
}

impl Default for DrainPolicy {
    fn default() -> Self {
        Self::unconfigured()
    }
}

impl DrainPolicy {
    pub fn unconfigured() -> Self {
        Self {
            policy_version: DRAIN_POLICY_VERSION,
            same_wallet: ScopeDrainRate::Unconfigured,
            different_wallets_same_region: ScopeDrainRate::Unconfigured,
            different_regions_same_space: ScopeDrainRate::Unconfigured,
            different_spaces: ScopeDrainRate::Unconfigured,
        }
    }

    pub fn new(
        same_wallet: ScopeDrainRate,
        different_wallets_same_region: ScopeDrainRate,
        different_regions_same_space: ScopeDrainRate,
        different_spaces: ScopeDrainRate,
    ) -> VResult<Self> {
        same_wallet.validate()?;
        different_wallets_same_region.validate()?;
        different_regions_same_space.validate()?;
        different_spaces.validate()?;
        Ok(Self {
            policy_version: DRAIN_POLICY_VERSION,
            same_wallet,
            different_wallets_same_region,
            different_regions_same_space,
            different_spaces,
        })
    }

    pub fn validate(&self) -> VResult<()> {
        if self.policy_version != DRAIN_POLICY_VERSION {
            return Err(VNetworkError::Validation(format!(
                "unsupported drain policy version {}",
                self.policy_version
            )));
        }
        self.same_wallet.validate()?;
        self.different_wallets_same_region.validate()?;
        self.different_regions_same_space.validate()?;
        self.different_spaces.validate()?;
        Ok(())
    }

    pub fn rate_for_scope(&self, scope: TransferScope) -> VResult<u16> {
        self.validate()?;
        let rate = match scope {
            TransferScope::SameWallet => self.same_wallet,
            TransferScope::DifferentWalletsSameRegion => self.different_wallets_same_region,
            TransferScope::DifferentRegionsSameSpace => self.different_regions_same_space,
            TransferScope::DifferentSpaces => self.different_spaces,
        };
        match rate {
            ScopeDrainRate::ConfiguredBps(bps) => Ok(bps),
            ScopeDrainRate::Unconfigured => Err(VNetworkError::Validation(format!(
                "drain rate for transfer scope `{}` is UNCONFIGURED; refusing transfer (fail-closed)",
                scope.as_str()
            ))),
        }
    }

    pub fn compute_drain(&self, scope: TransferScope, amount: u128) -> VResult<(u16, u128, u128)> {
        if amount == 0 {
            return Err(VNetworkError::Validation(
                "transfer amount must be positive".to_string(),
            ));
        }
        let bps = self.rate_for_scope(scope)?;
        let fee = amount
            .checked_mul(bps as u128)
            .ok_or_else(|| VNetworkError::Validation("drain fee overflow".to_string()))?
            / 10_000;
        let net = amount
            .checked_sub(fee)
            .ok_or_else(|| VNetworkError::Validation("drain net underflow".to_string()))?;
        Ok((bps, fee, net))
    }
}

#[cfg(test)]
mod token_vector_schema_tests {
    use super::*;

    #[test]
    fn legacy_resource_map_deserializes_into_the_fixed_four_coordinate_vector() {
        let vector: TokenVector = serde_json::from_str(
            r#"{"dimensions":{"token":10,"compute":20,"energy":30,"authratio":40}}"#,
        )
        .unwrap();
        assert_eq!(vector, TokenVector::new_four(10, 20, 30, 40));
    }

    #[test]
    fn legacy_three_coordinate_token_vectors_default_compute_to_zero() {
        let vector: TokenVector =
            serde_json::from_str(r#"{"token":10,"auth_ratio_au":30,"energy":20}"#).unwrap();
        assert_eq!(vector, TokenVector::new_four(10, 0, 20, 30));
    }

    #[test]
    fn event_replay_vector_shape_deserializes_from_json_value() {
        let payload = serde_json::json!({
            "token": 20_000,
            "energy": 10,
            "auth_ratio_au": 100
        });
        let vector: TokenVector = serde_json::from_value(payload).unwrap();
        assert_eq!(vector, TokenVector::new_four(20_000, 0, 10, 100));
    }

    #[test]
    fn legacy_resource_dimensions_outside_the_four_category_model_are_rejected() {
        let result =
            serde_json::from_str::<TokenVector>(r#"{"dimensions":{"token":10,"reputation":20}}"#);
        assert!(result.is_err());
    }
}
