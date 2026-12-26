use serde::{Deserialize, Serialize};

pub const LEGACY_PROTOCOL_VERSION: &str = "vector-network/2.1.0";
pub const PROTOCOL_VERSION: &str = "vector-network/2.2.0";
/// Exact migration policy committed in the v2.2.0 release manifest.
pub const LEGACY_PROJECTION_MANDATE_MIGRATION_DESCRIPTOR: &str =
    "evechain/protocol-migration/vector-network/2.1.0-to-2.2.0/refund-legacy-projections-without-payout-mandate-and-normalize-loan-obligation-backed-holdings/v2";
pub const LEGACY_PROJECTION_MANDATE_MIGRATION_DIGEST: &str =
    "ff16c7b1a337481329ac682974f394c6b64021a38ae8ed35df952bc86c8c174d";
pub const LANGUAGE_VERSION: &str = "v-langx/1.2.0";
pub const COMPILER_VERSION: &str = "vectorspace-compiler/1.2.0";
// Version 2 requires every program proposal to carry an actor-authenticated submitter signature.
pub const PROPOSAL_VERSION: u16 = 2;
pub const CHECKPOINT_VERSION: u16 = 1;

// Explicit cryptographic domain separation tags
pub const DOM_PROPOSAL_DIGEST_V1: &str = "vnetwork/proposal-digest/v1";
pub const DOM_PROPOSAL_SIGN_V1: &str = "vnetwork/proposal-sign/v1";
pub const DOM_SUPPORT_SIGN_V1: &str = "vnetwork/consensus-support/v1";
pub const DOM_QC_V1: &str = "vnetwork/quorum-certificate/v1";
pub const DOM_CHECKPOINT_V1: &str = "vnetwork/certified-checkpoint/v1";
pub const DOM_EVENT_HISTORY_V1: &str = "vnetwork/event-history/v1";
pub const DOM_SIGNER_EPOCH_V1: &str = "vnetwork/signer-epoch/v1";
pub const DOM_EPOCH_TRANSITION_V1: &str = "vnetwork/epoch-transition/v1";
pub const DOM_CONSENSUS_PARAMS_V1: &str = "vnetwork/consensus-params/v1";
pub const DOM_KEY_ENVELOPE_V1: &str = "vnetwork/key-envelope/v1";
pub const DOM_EQUIVOCATION_RECORD_V1: &str = "vnetwork/equivocation-record/v1";
pub const DOM_EQUIVOCATION_INCIDENT_V1: &str = "vnetwork/equivocation-incident/v1";
pub const DOM_TRANSFER_APPROVAL_V1: &str = "vnetwork/transfer-approval/v1";

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum VerificationStatus {
    Verified,
    #[default]
    Unverified,
    Invalid,
    Unavailable,
    Unknown,
    Pending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NetworkProfile {
    Sandbox,
    Beta,
    Live,
}

impl NetworkProfile {
    pub fn as_str(&self) -> &'static str {
        match self {
            NetworkProfile::Sandbox => "SANDBOX",
            NetworkProfile::Beta => "BETA",
            NetworkProfile::Live => "LIVE",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "SANDBOX" | "DEV" => Some(Self::Sandbox),
            "BETA" | "TEST" => Some(Self::Beta),
            "LIVE" | "PROD" => Some(Self::Live),
            _ => None,
        }
    }

    pub fn default_network_id(&self) -> &'static str {
        match self {
            NetworkProfile::Sandbox => "vector-sandbox-1",
            NetworkProfile::Beta => "vector-beta-1",
            NetworkProfile::Live => "vector-main",
        }
    }

    pub fn allows_dev_atlas_fixture(&self) -> bool {
        matches!(self, NetworkProfile::Sandbox | NetworkProfile::Beta)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolCompatibility {
    pub protocol_version: String,
    pub language_version: String,
    pub compiler_version: String,
    pub network_id: String,
    pub profile: NetworkProfile,
}

// A release must explicitly retain compatible historic protocol versions.
// When publishing a new protocol version, keep the previous version here so
// upgraded nodes can replay the old ledger through the on-ledger activation.
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &[PROTOCOL_VERSION, LEGACY_PROTOCOL_VERSION];

pub fn is_protocol_version_supported(value: &str) -> bool {
    SUPPORTED_PROTOCOL_VERSIONS.contains(&value)
}

pub fn is_protocol_version_identifier_valid(value: &str) -> bool {
    let Some(version) = value.strip_prefix("vector-network/") else {
        return false;
    };
    let mut parts = version.split('.');
    let Some(major) = parts.next() else {
        return false;
    };
    let Some(minor) = parts.next() else {
        return false;
    };
    let Some(patch) = parts.next() else {
        return false;
    };
    parts.next().is_none()
        && [major, minor, patch].iter().all(|part| {
            !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (part == &"0" || !part.starts_with('0'))
        })
}

pub fn compare_protocol_versions(left: &str, right: &str) -> Option<std::cmp::Ordering> {
    fn parse(value: &str) -> Option<[u64; 3]> {
        let value = value.strip_prefix("vector-network/")?;
        let mut parts = value.split('.');
        let parsed = [
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        ];
        if parts.next().is_some() {
            return None;
        }
        Some(parsed)
    }
    Some(parse(left)?.cmp(&parse(right)?))
}

/// Bytes of the release manifest embedded in every Evechain types/core build.
/// Upgrade activation compares the on-ledger digest to this exact compiled file.
pub const PROTOCOL_RELEASE_MANIFEST_BYTES: &[u8] =
    include_bytes!("../protocol-release-manifest.json");

pub fn compiled_release_manifest_hash() -> String {
    blake3::hash(PROTOCOL_RELEASE_MANIFEST_BYTES)
        .to_hex()
        .to_string()
}

/// An activation is accepted only when this binary's embedded release manifest
/// declares the exact migration digest. New releases must list reviewed,
/// deterministic migration implementations here; an empty list fails closed.
pub fn compiled_migration_digest_supported(digest: &str) -> bool {
    let Ok(manifest) = serde_json::from_slice::<serde_json::Value>(PROTOCOL_RELEASE_MANIFEST_BYTES)
    else {
        return false;
    };
    manifest
        .get("protocol_version")
        .and_then(|value| value.as_str())
        == Some(PROTOCOL_VERSION)
        && manifest
            .get("supported_migration_digests")
            .and_then(|value| value.as_array())
            .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(digest)))
}

#[cfg(test)]
mod release_manifest_tests {
    use super::*;

    #[test]
    fn embedded_release_manifest_matches_compiled_protocol() {
        let manifest: serde_json::Value =
            serde_json::from_slice(PROTOCOL_RELEASE_MANIFEST_BYTES).expect("valid manifest JSON");
        assert_eq!(
            manifest
                .get("protocol_version")
                .and_then(|value| value.as_str()),
            Some(PROTOCOL_VERSION)
        );
        let digest = compiled_release_manifest_hash();
        assert_eq!(digest.len(), 64);
        assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn supported_protocol_versions_include_the_replay_compatible_legacy_version() {
        assert!(is_protocol_version_supported(PROTOCOL_VERSION));
        assert!(is_protocol_version_supported(LEGACY_PROTOCOL_VERSION));
        assert!(
            compare_protocol_versions(PROTOCOL_VERSION, LEGACY_PROTOCOL_VERSION)
                == Some(std::cmp::Ordering::Greater)
        );
    }

    #[test]
    fn v2_2_release_manifest_contains_the_exact_legacy_projection_migration() {
        assert_eq!(
            blake3::hash(LEGACY_PROJECTION_MANDATE_MIGRATION_DESCRIPTOR.as_bytes())
                .to_hex()
                .to_string(),
            LEGACY_PROJECTION_MANDATE_MIGRATION_DIGEST
        );
        assert!(compiled_migration_digest_supported(
            LEGACY_PROJECTION_MANDATE_MIGRATION_DIGEST
        ));
    }

    #[test]
    fn unsupported_migration_digest_fails_closed() {
        assert!(!compiled_migration_digest_supported(&"f".repeat(64)));
    }
}
