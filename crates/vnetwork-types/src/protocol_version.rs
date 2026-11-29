use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: &str = "vector-network/2.0.0";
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
pub const DOM_VALIDATOR_EPOCH_V1: &str = "vnetwork/signer-epoch/v1";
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
            "LIVE" | "LIVE" | "PROD" => Some(Self::Live),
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
