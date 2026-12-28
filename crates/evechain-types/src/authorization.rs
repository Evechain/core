use crate::canonical::canonical_json_bytes;
use crate::error::VResult;
use crate::identity::verify_ed25519;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedRequestEnvelope {
    pub request_id: String,
    pub network_id: String,
    pub actor_pubkey: String,
    pub nonce: u64,
    pub timestamp_ms: u64,
    pub signature: String,
    pub payload_hash: String,
}

impl SignedRequestEnvelope {
    pub fn canonical_signing_bytes(
        network_id: &str,
        request_id: &str,
        actor_pubkey: &str,
        nonce: u64,
        timestamp_ms: u64,
        payload_hash: &str,
    ) -> VResult<Vec<u8>> {
        let obj = serde_json::json!({
            "actor_pubkey": actor_pubkey,
            "network_id": network_id,
            "nonce": nonce,
            "payload_hash": payload_hash,
            "request_id": request_id,
            "timestamp_ms": timestamp_ms,
        });
        canonical_json_bytes(&obj)
    }

    pub fn verify(&self) -> VResult<()> {
        let bytes = Self::canonical_signing_bytes(
            &self.network_id,
            &self.request_id,
            &self.actor_pubkey,
            self.nonce,
            self.timestamp_ms,
            &self.payload_hash,
        )?;
        verify_ed25519(&self.actor_pubkey, &bytes, &self.signature)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParticipantChallenge {
    pub challenge_id: String,
    pub network_id: String,
    pub nonce: String,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
}

/// A signed, read-only authorization request for private wallet projections.
/// The resource and wallet identifiers are part of the signed payload so a
/// signature for one endpoint cannot be replayed against another wallet view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedWalletViewRequest {
    pub request_id: String,
    pub network_id: String,
    pub wallet_id: String,
    /// The route-specific projection name, for example ACCOUNT or LOAN_DETAILS.
    pub resource: String,
    pub actor_pubkey: String,
    pub nonce: u64,
    pub timestamp_ms: u64,
    pub signature: String,
}

impl SignedWalletViewRequest {
    pub const MAX_AGE_MS: u64 = 5 * 60 * 1_000;

    pub fn canonical_signing_bytes(
        request_id: &str,
        network_id: &str,
        wallet_id: &str,
        resource: &str,
        actor_pubkey: &str,
        nonce: u64,
        timestamp_ms: u64,
    ) -> VResult<Vec<u8>> {
        let obj = serde_json::json!({
            "actor_pubkey": actor_pubkey,
            "domain": "evechain/wallet-view/v1",
            "network_id": network_id,
            "nonce": nonce,
            "request_id": request_id,
            "resource": resource,
            "timestamp_ms": timestamp_ms,
            "wallet_id": wallet_id,
        });
        canonical_json_bytes(&obj)
    }

    pub fn signing_bytes(&self) -> VResult<Vec<u8>> {
        Self::canonical_signing_bytes(
            &self.request_id,
            &self.network_id,
            &self.wallet_id,
            &self.resource,
            &self.actor_pubkey,
            self.nonce,
            self.timestamp_ms,
        )
    }

    pub fn verify_signature(&self) -> VResult<()> {
        verify_ed25519(&self.actor_pubkey, &self.signing_bytes()?, &self.signature)
    }

    pub fn validate_context(
        &self,
        expected_network_id: &str,
        expected_wallet_id: &str,
        expected_resource: &str,
        now_ms: u64,
    ) -> VResult<()> {
        if self.request_id.trim().is_empty()
            || self.request_id.len() > 256
            || self.nonce == 0
            || self.network_id != expected_network_id
            || self.wallet_id != expected_wallet_id
            || self.resource != expected_resource
            || self.timestamp_ms > now_ms
            || now_ms.saturating_sub(self.timestamp_ms) > Self::MAX_AGE_MS
        {
            return Err(crate::error::VNetworkError::Authorization(
                "wallet view request is invalid, stale, or bound to a different network, wallet, or resource"
                    .to_string(),
            ));
        }
        self.verify_signature()
    }
}

#[cfg(test)]
mod wallet_view_request_tests {
    use super::*;
    use crate::identity::KeypairMaterial;

    fn fresh_test_nonce() -> u64 {
        let mut rng = rand_core::OsRng;
        loop {
            let nonce = rand_core::RngCore::next_u64(&mut rng);
            if nonce != 0 {
                return nonce;
            }
        }
    }

    #[test]
    fn signed_wallet_view_binds_network_wallet_resource_and_nonce() {
        let actor = KeypairMaterial::generate("wallet-view-test");
        let mut request = SignedWalletViewRequest {
            request_id: "read-1".to_string(),
            network_id: "network-a".to_string(),
            wallet_id: "wallet-a".to_string(),
            resource: "ACCOUNT".to_string(),
            actor_pubkey: actor.public_key_hex.clone(),
            nonce: fresh_test_nonce(),
            timestamp_ms: 100,
            signature: String::new(),
        };
        request.signature = actor.sign(&request.signing_bytes().unwrap()).unwrap();

        assert!(request
            .validate_context("network-a", "wallet-a", "ACCOUNT", 200)
            .is_ok());

        let mut changed_resource = request.clone();
        changed_resource.resource = "REPUTATION".to_string();
        assert!(changed_resource.verify_signature().is_err());

        assert!(request
            .validate_context("network-b", "wallet-a", "ACCOUNT", 200)
            .is_err());
        assert!(request
            .validate_context("network-a", "wallet-b", "ACCOUNT", 200)
            .is_err());
        assert!(request
            .validate_context("network-a", "wallet-a", "VECTOR", 200)
            .is_err());
        assert!(request
            .validate_context("network-a", "wallet-a", "ACCOUNT", 100 + 300_001)
            .is_err());
    }
}
