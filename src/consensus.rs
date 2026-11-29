use crate::error::KernelXError;
use crate::record::VectorRecordV1;
use crate::state::now_ms;
use crate::wallet::verify_signature;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DEFAULT_QUORUM_BPS: u16 = 6667; // >= 2/3 supermajority

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConsensusPolicy {
    pub min_auth_ratio: u16,
    pub require_certified: bool,
}

impl Default for ConsensusPolicy {
    fn default() -> Self {
        Self {
            min_auth_ratio: 700,
            require_certified: true,
        }
    }
}

/// Local admissibility filter preserved for compatibility with v0.1.4 engine callers.
pub fn accept_record(record: &VectorRecordV1, policy: &ConsensusPolicy) -> bool {
    if policy.require_certified && !record.certification.certified {
        return false;
    }
    record.certification.auth_ratio >= policy.min_auth_ratio
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SignerNode {
    pub node_id: String,
    pub public_key_hex: String,
    pub weight: u64,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EventAttestation {
    pub event_hash: String,
    pub signer_id: String,
    pub signer_pubkey: String,
    pub support_accept: bool,
    pub state_root_hash: String,
    pub signature: String,
    pub timestamp_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConsensusRound {
    pub event_hash: String,
    pub total_weight: u64,
    pub approving_weight: u64,
    pub quorum_threshold_bps: u16,
    pub finalized: bool,
    pub attestations: Vec<EventAttestation>,
}

pub fn canonical_attestation_bytes(
    event_hash: &str,
    signer_id: &str,
    signer_pubkey: &str,
    support_accept: bool,
    state_root_hash: &str,
    timestamp_ms: u64,
) -> Vec<u8> {
    let payload = serde_json::json!({
        "event_hash": event_hash,
        "state_root_hash": state_root_hash,
        "timestamp_ms": timestamp_ms,
        "signer_id": signer_id,
        "signer_pubkey": signer_pubkey,
        "support_accept": support_accept,
    });
    serde_json::to_vec(&payload).unwrap_or_default()
}

pub fn verify_attestation(
    attestation: &EventAttestation,
    signer: &SignerNode,
) -> Result<(), KernelXError> {
    if !signer.active {
        return Err(KernelXError::Rejected("signer is inactive".to_string()));
    }
    if attestation.signer_id != signer.node_id
        || attestation.signer_pubkey != signer.public_key_hex
    {
        return Err(KernelXError::Signature);
    }
    let bytes = canonical_attestation_bytes(
        &attestation.event_hash,
        &attestation.signer_id,
        &attestation.signer_pubkey,
        attestation.support_accept,
        &attestation.state_root_hash,
        attestation.timestamp_ms,
    );
    verify_signature(
        &attestation.signer_pubkey,
        &bytes,
        &attestation.signature,
    )
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct QuorumConsensusState {
    pub signers: BTreeMap<String, SignerNode>,
    pub attestations: BTreeMap<String, Vec<EventAttestation>>,
    pub quorum_threshold_bps: u16,
}

impl QuorumConsensusState {
    pub fn new(quorum_threshold_bps: u16) -> Self {
        let validated = quorum_threshold_bps.clamp(DEFAULT_QUORUM_BPS, 10_000);
        Self {
            signers: BTreeMap::new(),
            attestations: BTreeMap::new(),
            quorum_threshold_bps: validated,
        }
    }

    pub fn try_new(quorum_threshold_bps: u16) -> Result<Self, KernelXError> {
        if !(DEFAULT_QUORUM_BPS..=10_000).contains(&quorum_threshold_bps) {
            return Err(KernelXError::Rejected(format!(
                "quorum_threshold_bps `{quorum_threshold_bps}` must be in [{DEFAULT_QUORUM_BPS}..=10000]"
            )));
        }
        Ok(Self {
            signers: BTreeMap::new(),
            attestations: BTreeMap::new(),
            quorum_threshold_bps,
        })
    }

    pub fn register_signer(&mut self, signer: SignerNode) -> Result<(), KernelXError> {
        if signer.node_id.trim().is_empty() || signer.public_key_hex.trim().is_empty() {
            return Err(KernelXError::InvalidState(
                "signer node_id and public_key_hex are required".to_string(),
            ));
        }
        if signer.weight == 0 {
            return Err(KernelXError::InvalidState(
                "signer weight must be > 0".to_string(),
            ));
        }
        let vk = crate::wallet::verifying_key_from_hex(&signer.public_key_hex)?;
        let canonical_pk = vk.to_bytes();
        for existing in self.signers.values() {
            if existing.node_id != signer.node_id {
                if let Ok(other_vk) =
                    crate::wallet::verifying_key_from_hex(&existing.public_key_hex)
                {
                    if other_vk.to_bytes() == canonical_pk {
                        return Err(KernelXError::Rejected(format!(
                            "duplicate canonical signer public key across `{}` and `{}`",
                            existing.node_id, signer.node_id
                        )));
                    }
                }
            }
        }
        self.signers.insert(signer.node_id.clone(), signer);
        Ok(())
    }

    pub fn record_attestation(
        &mut self,
        attestation: EventAttestation,
    ) -> Result<ConsensusRound, KernelXError> {
        let signer = self
            .signers
            .get(&attestation.signer_id)
            .ok_or(KernelXError::WalletNotFound)?
            .clone();
        verify_attestation(&attestation, &signer)?;

        let list = self
            .attestations
            .entry(attestation.event_hash.clone())
            .or_default();
        if let Some(existing) = list
            .iter()
            .find(|a| a.signer_id == attestation.signer_id)
        {
            if existing.support_accept != attestation.support_accept
                || existing.state_root_hash != attestation.state_root_hash
            {
                return Err(KernelXError::Rejected(format!(
                    "signer `{}` attempted conflicting attestation for event `{}`",
                    attestation.signer_id, attestation.event_hash
                )));
            }
            // Idempotent identical retry: do not overwrite existing signed record
        } else {
            list.push(attestation.clone());
        }

        Ok(self.evaluate_round(&attestation.event_hash))
    }

    pub fn evaluate_round(&self, event_hash: &str) -> ConsensusRound {
        let total_weight: u64 = self
            .signers
            .values()
            .filter(|v| v.active)
            .map(|v| v.weight)
            .sum();
        let attestations = self
            .attestations
            .get(event_hash)
            .cloned()
            .unwrap_or_default();
        let approving_weight: u64 = attestations
            .iter()
            .filter(|a| a.support_accept)
            .filter_map(|a| self.signers.get(&a.signer_id))
            .filter(|v| v.active)
            .map(|v| v.weight)
            .sum();
        let threshold_bps = if self.quorum_threshold_bps < DEFAULT_QUORUM_BPS {
            DEFAULT_QUORUM_BPS
        } else {
            self.quorum_threshold_bps
        };
        let finalized = total_weight > 0
            && (approving_weight as u128).saturating_mul(10_000)
                >= (total_weight as u128).saturating_mul(threshold_bps as u128);

        ConsensusRound {
            event_hash: event_hash.to_string(),
            total_weight,
            approving_weight,
            quorum_threshold_bps: threshold_bps,
            finalized,
            attestations,
        }
    }

    pub fn build_local_attestation(
        signer_id: impl Into<String>,
        signer_pubkey: impl Into<String>,
        event_hash: impl Into<String>,
        state_root_hash: impl Into<String>,
        support_accept: bool,
        signature: impl Into<String>,
    ) -> EventAttestation {
        EventAttestation {
            event_hash: event_hash.into(),
            signer_id: signer_id.into(),
            signer_pubkey: signer_pubkey.into(),
            support_accept,
            state_root_hash: state_root_hash.into(),
            signature: signature.into(),
            timestamp_ms: now_ms(),
        }
    }
}
