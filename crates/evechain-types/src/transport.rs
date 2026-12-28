use crate::canonical::{blake3_hex, canonical_json_bytes};
use crate::consensus::{QuorumCertificate, SupportPhase};
use crate::error::{VNetworkError, VResult};
use serde::{Deserialize, Serialize};

/// A cross-network movement request. Its digest binds both network identities,
/// both genesis commitments, the asset mapping, recipient, amount and expiry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenTransportIntent {
    pub source_network_id: String,
    pub source_protocol_version: String,
    pub source_genesis_commitment: String,
    pub source_token_id: String,
    pub source_wallet_id: String,
    pub source_authority_pubkey: String,
    pub source_authority_signature: String,
    pub destination_network_id: String,
    pub destination_protocol_version: String,
    pub destination_genesis_commitment: String,
    pub destination_token_id: String,
    pub destination_wallet_id: String,
    pub amount: u128,
    pub nonce: String,
    pub expires_at_ms: u64,
}

impl TokenTransportIntent {
    pub fn validate(&self, now_ms: u64) -> VResult<()> {
        for (field, value) in [
            ("source_network_id", self.source_network_id.as_str()),
            (
                "source_protocol_version",
                self.source_protocol_version.as_str(),
            ),
            (
                "source_genesis_commitment",
                self.source_genesis_commitment.as_str(),
            ),
            (
                "source_authority_pubkey",
                self.source_authority_pubkey.as_str(),
            ),
            (
                "source_authority_signature",
                self.source_authority_signature.as_str(),
            ),
            (
                "destination_protocol_version",
                self.destination_protocol_version.as_str(),
            ),
            ("source_token_id", self.source_token_id.as_str()),
            ("source_wallet_id", self.source_wallet_id.as_str()),
            (
                "destination_network_id",
                self.destination_network_id.as_str(),
            ),
            (
                "destination_genesis_commitment",
                self.destination_genesis_commitment.as_str(),
            ),
            ("destination_token_id", self.destination_token_id.as_str()),
            ("destination_wallet_id", self.destination_wallet_id.as_str()),
            ("nonce", self.nonce.as_str()),
        ] {
            if value.trim().is_empty() {
                return Err(VNetworkError::Validation(format!(
                    "transport {field} is required"
                )));
            }
        }
        if !crate::protocol_version::is_protocol_version_supported(&self.source_protocol_version)
            || !crate::protocol_version::is_protocol_version_supported(
                &self.destination_protocol_version,
            )
        {
            return Err(VNetworkError::ProfileMismatch(
                "transport intent uses an unsupported source or destination protocol version"
                    .to_string(),
            ));
        }
        if self.source_network_id == self.destination_network_id {
            return Err(VNetworkError::Validation(
                "token transport requires distinct source and destination networks".to_string(),
            ));
        }
        if self.amount == 0 {
            return Err(VNetworkError::Validation(
                "transport amount must be positive".to_string(),
            ));
        }
        if self.expires_at_ms <= now_ms {
            return Err(VNetworkError::Validation(
                "transport intent is expired".to_string(),
            ));
        }
        if self.source_genesis_commitment.len() != 64
            || self.destination_genesis_commitment.len() != 64
            || !self
                .source_genesis_commitment
                .chars()
                .all(|c| c.is_ascii_hexdigit())
            || !self
                .destination_genesis_commitment
                .chars()
                .all(|c| c.is_ascii_hexdigit())
        {
            return Err(VNetworkError::Validation(
                "transport genesis commitments must be 64-character hashes".to_string(),
            ));
        }
        self.verify_source_authorization()?;
        Ok(())
    }

    /// The source wallet signs every field that affects the cross-network
    /// debit. The signature is excluded from this payload to avoid circularity.
    pub fn signing_bytes(&self) -> VResult<Vec<u8>> {
        canonical_json_bytes(&serde_json::json!({
            "amount": self.amount.to_string(),
            "destination_genesis_commitment": &self.destination_genesis_commitment,
            "destination_network_id": &self.destination_network_id,
            "destination_protocol_version": &self.destination_protocol_version,
            "destination_token_id": &self.destination_token_id,
            "destination_wallet_id": &self.destination_wallet_id,
            "domain": "evechain/token-transport-source-authorization/v1",
            "expires_at_ms": self.expires_at_ms,
            "nonce": &self.nonce,
            "source_genesis_commitment": &self.source_genesis_commitment,
            "source_network_id": &self.source_network_id,
            "source_protocol_version": &self.source_protocol_version,
            "source_token_id": &self.source_token_id,
            "source_wallet_id": &self.source_wallet_id,
            "source_authority_pubkey": &self.source_authority_pubkey,
        }))
    }

    pub fn verify_source_authorization(&self) -> VResult<()> {
        let bytes = self.signing_bytes()?;
        crate::verify_ed25519(
            &self.source_authority_pubkey,
            &bytes,
            &self.source_authority_signature,
        )
    }

    pub fn digest(&self) -> VResult<String> {
        Ok(blake3_hex(&canonical_json_bytes(self)?))
    }

    pub fn transport_id(&self) -> VResult<String> {
        Ok(blake3_hex(
            format!("evechain/token-transport/v1:{}", self.digest()?).as_bytes(),
        ))
    }
}

/// A transport can only complete after two independent network quorums commit:
/// origin locks the source vector; destination accepts the corresponding mint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenTransportCertificate {
    pub transport_id: String,
    pub intent: TokenTransportIntent,
    pub intent_digest: String,
    pub origin_lock_certificate: QuorumCertificate,
    pub destination_acceptance_certificate: QuorumCertificate,
    pub created_at_ms: u64,
}

impl TokenTransportCertificate {
    /// Checks canonical intent, network, phase and ordering bindings. This is not a
    /// substitute for signer/quorum cryptographic verification; use the
    /// evechain-consensus transport verifier before accepting or minting value.
    pub fn validate_bindings(&self, _now_ms: u64) -> VResult<()> {
        self.intent.validate(self.created_at_ms)?;
        let digest = self.intent.digest()?;
        let id = self.intent.transport_id()?;
        if self.intent_digest != digest || self.transport_id != id {
            return Err(VNetworkError::Consensus(
                "transport certificate does not bind the canonical intent digest and identifier"
                    .to_string(),
            ));
        }
        self.validate_network_certificate(
            &self.origin_lock_certificate,
            &self.intent.source_network_id,
            &self.intent.source_genesis_commitment,
            &self.intent.source_protocol_version,
            &self.intent_digest,
            "TOKEN_TRANSPORT_LOCK",
        )?;
        self.validate_network_certificate(
            &self.destination_acceptance_certificate,
            &self.intent.destination_network_id,
            &self.intent.destination_genesis_commitment,
            &self.intent.destination_protocol_version,
            &self.acceptance_digest()?,
            "TOKEN_TRANSPORT_ACCEPT",
        )?;
        if self.origin_lock_certificate.height == 0
            || self.destination_acceptance_certificate.height == 0
        {
            return Err(VNetworkError::Consensus(
                "transport certificates must reference committed non-genesis heights".to_string(),
            ));
        }
        if self.destination_acceptance_certificate.finalized_at_ms
            < self.origin_lock_certificate.finalized_at_ms
            || self.origin_lock_certificate.finalized_at_ms >= self.intent.expires_at_ms
            || self.destination_acceptance_certificate.finalized_at_ms >= self.intent.expires_at_ms
            || self.created_at_ms < self.destination_acceptance_certificate.finalized_at_ms
            || self.created_at_ms >= self.intent.expires_at_ms
        {
            return Err(VNetworkError::Consensus(
                "transport certificate timestamp is outside the intent validity window".to_string(),
            ));
        }
        Ok(())
    }

    pub fn acceptance_digest(&self) -> VResult<String> {
        Ok(blake3_hex(
            format!(
                "evechain/token-transport-accept/v1:{}:{}",
                self.intent_digest, self.origin_lock_certificate.certificate_id
            )
            .as_bytes(),
        ))
    }

    fn validate_network_certificate(
        &self,
        certificate: &QuorumCertificate,
        network_id: &str,
        genesis_commitment: &str,
        protocol_version: &str,
        expected_digest: &str,
        phase: &str,
    ) -> VResult<()> {
        let expected_scope = format!("{phase}:{expected_digest}");
        certificate.verify_certificate_id()?;
        if certificate.network_id != network_id
            || certificate.genesis_commitment != genesis_commitment
            || certificate.protocol_version != protocol_version
            || certificate.proposal_digest != expected_digest
            || certificate.operation_scope != expected_scope
            || certificate.support_phase != SupportPhase::Commit
            || certificate.approving_weight == 0
            || certificate.approving_weight > certificate.total_weight
            || certificate.quorum_threshold_bps == 0
            || certificate.quorum_threshold_bps > 10_000
            || certificate.event_hashes.is_empty()
        {
            return Err(VNetworkError::Consensus(format!(
                "{phase} quorum certificate is not bound to the expected network, genesis, intent, phase, and committed event"
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intent() -> TokenTransportIntent {
        TokenTransportIntent {
            source_network_id: "eve-beta-a".to_string(),
            source_protocol_version: crate::protocol_version::PROTOCOL_VERSION.to_string(),
            source_genesis_commitment: "a".repeat(64),
            source_token_id: "token-a".to_string(),
            source_wallet_id: "wallet-a".to_string(),
            source_authority_pubkey: String::new(),
            source_authority_signature: String::new(),
            destination_network_id: "eve-beta-b".to_string(),
            destination_protocol_version: crate::protocol_version::PROTOCOL_VERSION.to_string(),
            destination_genesis_commitment: "b".repeat(64),
            destination_token_id: "token-b".to_string(),
            destination_wallet_id: "wallet-b".to_string(),
            amount: 250,
            nonce: "unique-transport-nonce".to_string(),
            expires_at_ms: 2_000,
        }
    }

    fn signed_intent() -> TokenTransportIntent {
        let keypair = crate::KeypairMaterial::generate("transport-source");
        let mut intent = intent();
        intent.source_authority_pubkey = keypair.public_key_hex.clone();
        let bytes = intent.signing_bytes().unwrap();
        intent.source_authority_signature = keypair.sign(&bytes).unwrap();
        intent
    }

    fn quorum_certificate(
        network_id: &str,
        genesis_commitment: &str,
        proposal_digest: &str,
        operation_scope: String,
        finalized_at_ms: u64,
    ) -> QuorumCertificate {
        let mut certificate = QuorumCertificate {
            certificate_id: String::new(),
            proposal_id: format!("transport-test-{proposal_digest}"),
            proposal_digest: proposal_digest.to_string(),
            network_id: network_id.to_string(),
            genesis_commitment: genesis_commitment.to_string(),
            protocol_version: crate::protocol_version::PROTOCOL_VERSION.to_string(),
            height: 1,
            round: 0,
            epoch: 0,
            signer_set_hash: "signers".to_string(),
            consensus_parameters_hash: "parameters".to_string(),
            parent_commitment: "parent".to_string(),
            pre_state_root: "before".to_string(),
            post_state_root: "after".to_string(),
            operation_scope,
            support_phase: SupportPhase::Commit,
            ordered_event_ids: vec!["event-1".to_string()],
            event_hashes: vec!["event-hash-1".to_string()],
            total_weight: 3,
            approving_weight: 2,
            quorum_threshold_bps: 6_667,
            supports: Vec::new(),
            finalized_at_ms,
        };
        certificate.finalize_certificate_id().unwrap();
        certificate
    }

    #[test]
    fn transport_acceptance_commits_origin_certificate_and_survives_expiry() {
        let intent = signed_intent();
        let intent_digest = intent.digest().unwrap();
        let origin = quorum_certificate(
            &intent.source_network_id,
            &intent.source_genesis_commitment,
            &intent_digest,
            format!("TOKEN_TRANSPORT_LOCK:{intent_digest}"),
            1_000,
        );
        let placeholder_destination = quorum_certificate(
            &intent.destination_network_id,
            &intent.destination_genesis_commitment,
            "placeholder",
            "TOKEN_TRANSPORT_ACCEPT:placeholder".to_string(),
            1_400,
        );
        let mut certificate = TokenTransportCertificate {
            transport_id: intent.transport_id().unwrap(),
            intent,
            intent_digest,
            origin_lock_certificate: origin,
            destination_acceptance_certificate: placeholder_destination,
            created_at_ms: 1_500,
        };
        let acceptance_digest = certificate.acceptance_digest().unwrap();
        certificate.destination_acceptance_certificate = quorum_certificate(
            &certificate.intent.destination_network_id,
            &certificate.intent.destination_genesis_commitment,
            &acceptance_digest,
            format!("TOKEN_TRANSPORT_ACCEPT:{acceptance_digest}"),
            1_400,
        );

        // The intent must be live when the destination commits, but a later
        // relay must not invalidate an already finalized transport.
        assert!(certificate.validate_bindings(3_000).is_ok());
        let mut altered = certificate.clone();
        altered.origin_lock_certificate.certificate_id.push('x');
        assert_ne!(
            certificate.acceptance_digest().unwrap(),
            altered.acceptance_digest().unwrap()
        );
    }

    #[test]
    fn transport_intent_digest_is_deterministic() {
        let first = signed_intent();
        let second = first.clone();
        assert_eq!(first.digest().unwrap(), second.digest().unwrap());
        assert_eq!(
            first.transport_id().unwrap(),
            second.transport_id().unwrap()
        );
    }

    #[test]
    fn transport_intent_rejects_same_network_and_expiry() {
        let mut same_network = intent();
        same_network.destination_network_id = same_network.source_network_id.clone();
        assert!(same_network.validate(1_000).is_err());

        let expired = intent();
        assert!(expired.validate(2_000).is_err());
    }

    #[test]
    fn source_wallet_signature_binds_the_complete_transport_intent() {
        let mut altered = signed_intent();
        altered.destination_wallet_id = "attacker-wallet".to_string();
        assert!(altered.validate(1_000).is_err());

        let mut missing_signature = signed_intent();
        missing_signature.source_authority_signature.clear();
        assert!(missing_signature.validate(1_000).is_err());
    }

    #[test]
    fn transport_quorums_must_match_each_network_protocol_version() {
        let mut certificate = {
            let intent = signed_intent();
            let intent_digest = intent.digest().unwrap();
            let origin = quorum_certificate(
                &intent.source_network_id,
                &intent.source_genesis_commitment,
                &intent_digest,
                format!("TOKEN_TRANSPORT_LOCK:{intent_digest}"),
                1_000,
            );
            let placeholder = quorum_certificate(
                &intent.destination_network_id,
                &intent.destination_genesis_commitment,
                "placeholder",
                "TOKEN_TRANSPORT_ACCEPT:placeholder".to_string(),
                1_400,
            );
            let mut certificate = TokenTransportCertificate {
                transport_id: intent.transport_id().unwrap(),
                intent,
                intent_digest,
                origin_lock_certificate: origin,
                destination_acceptance_certificate: placeholder,
                created_at_ms: 1_500,
            };
            let acceptance_digest = certificate.acceptance_digest().unwrap();
            certificate.destination_acceptance_certificate = quorum_certificate(
                &certificate.intent.destination_network_id,
                &certificate.intent.destination_genesis_commitment,
                &acceptance_digest,
                format!("TOKEN_TRANSPORT_ACCEPT:{acceptance_digest}"),
                1_400,
            );
            certificate
        };
        certificate
            .destination_acceptance_certificate
            .protocol_version = "vector-network/2.1.0".to_string();
        certificate
            .destination_acceptance_certificate
            .finalize_certificate_id()
            .unwrap();
        assert!(certificate.validate_bindings(1_500).is_err());
    }

    #[test]
    fn transport_intent_rejects_non_hex_genesis_commitment() {
        let mut invalid = intent();
        invalid.source_genesis_commitment = "z".repeat(64);
        assert!(invalid.validate(1_000).is_err());
    }
}
