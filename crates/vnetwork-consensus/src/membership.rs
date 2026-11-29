use std::collections::BTreeMap;
use vnetwork_types::*;

#[derive(Debug, Clone)]
pub struct SignerMembership {
    signers: BTreeMap<String, ConsensusSigner>,
    consensus_parameters: NetworkConsensusParameters,
}

impl SignerMembership {
    pub fn try_new(
        signers: Vec<ConsensusSigner>,
        quorum_threshold_bps: u16,
    ) -> VResult<Self> {
        let params = NetworkConsensusParameters::with_quorum_threshold_bps(quorum_threshold_bps)?;
        Self::try_new_with_parameters(signers, params)
    }

    pub fn try_new_with_parameters(
        signers: Vec<ConsensusSigner>,
        consensus_parameters: NetworkConsensusParameters,
    ) -> VResult<Self> {
        validate_signer_set(&signers)?;
        consensus_parameters.validate()?;
        let mut map = BTreeMap::new();
        for v in signers {
            map.insert(v.signer_id.clone(), v);
        }
        Ok(Self {
            signers: map,
            consensus_parameters,
        })
    }

    pub fn signer_set_hash(&self) -> VResult<String> {
        validate_signer_set(&self.all_signers())
    }

    pub fn consensus_parameters(&self) -> &NetworkConsensusParameters {
        &self.consensus_parameters
    }

    pub fn consensus_parameters_hash(&self) -> VResult<String> {
        self.consensus_parameters.parameters_hash()
    }

    pub fn active_signers(&self) -> Vec<ConsensusSigner> {
        self.signers
            .values()
            .filter(|v| v.active)
            .cloned()
            .collect()
    }

    pub fn all_signers(&self) -> Vec<ConsensusSigner> {
        self.signers.values().cloned().collect()
    }

    pub fn get(&self, signer_id: &str) -> Option<&ConsensusSigner> {
        self.signers.get(signer_id)
    }

    pub fn get_by_pubkey(&self, pubkey_hex: &str) -> Option<&ConsensusSigner> {
        let Ok(target_bytes) = canonical_ed25519_pubkey_bytes(pubkey_hex) else {
            return None;
        };
        self.signers.values().find(|v| {
            canonical_ed25519_pubkey_bytes(&v.signer_pubkey_hex).is_ok_and(|b| b == target_bytes)
        })
    }

    pub fn total_active_weight(&self) -> VResult<u64> {
        self.signers
            .values()
            .filter(|v| v.active)
            .try_fold(0u64, |acc, v| acc.checked_add(v.weight))
            .ok_or_else(|| VNetworkError::Consensus("active signer weight overflow".to_string()))
    }

    pub fn quorum_threshold_bps(&self) -> u16 {
        self.consensus_parameters.quorum_threshold_bps
    }

    pub fn required_weight(&self) -> VResult<u64> {
        let total = self.total_active_weight()? as u128;
        let bps = self.consensus_parameters.quorum_threshold_bps as u128;
        let weighted = total
            .checked_mul(bps)
            .and_then(|v| v.checked_add(9_999))
            .map(|v| v / 10_000)
            .ok_or_else(|| {
                VNetworkError::Consensus("required quorum weight overflow".to_string())
            })?;
        u64::try_from(weighted)
            .map_err(|_| VNetworkError::Consensus("required quorum weight exceeds u64".to_string()))
    }

    pub fn upsert_signer(&mut self, signer: ConsensusSigner) -> VResult<()> {
        let mut next = self.signers.clone();
        next.insert(signer.signer_id.clone(), signer);
        let list: Vec<ConsensusSigner> = next.values().cloned().collect();
        validate_signer_set(&list)?;
        self.signers = next;
        Ok(())
    }

    pub fn deactivate_signer(&mut self, signer_id: &str) -> VResult<()> {
        let mut next = self.signers.clone();
        let v = next
            .get_mut(signer_id)
            .ok_or_else(|| VNetworkError::NotFound(format!("signer `{signer_id}`")))?;
        v.active = false;
        let list: Vec<ConsensusSigner> = next.values().cloned().collect();
        validate_signer_set(&list)?;
        self.signers = next;
        Ok(())
    }
}
