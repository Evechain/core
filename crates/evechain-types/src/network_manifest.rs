use crate::canonical::{blake3_hex, canonical_json_bytes};
use crate::consensus::{
    compute_signer_set_hash, validate_signer_set, ConsensusSigner, DEFAULT_BFT_QUORUM_BPS,
};
use crate::error::{VNetworkError, VResult};
use crate::identity::verify_ed25519;
use crate::identity::KeypairMaterial;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const NETWORK_MANIFEST_DOMAIN: &str = "evechain/network-manifest/v2";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkRpcEndpoint {
    pub url: String,
    pub operator_id: String,
    pub node_id: String,
    pub peer_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkManifestSignature {
    pub signer_id: String,
    pub signature: String,
}

#[derive(Debug, Clone, Copy)]
pub struct NetworkManifestVerification<'a> {
    pub expected_profile: crate::protocol_version::NetworkProfile,
    pub expected_network_id: &'a str,
    pub expected_genesis_commitment: &'a str,
    pub expected_protocol_version: &'a str,
    pub expected_signer_epoch: u64,
    pub trusted_signers: &'a [ConsensusSigner],
    pub now_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkManifest {
    pub manifest_version: u16,
    pub profile: crate::protocol_version::NetworkProfile,
    pub network_id: String,
    pub genesis_commitment: String,
    pub protocol_version: String,
    pub signer_epoch: u64,
    pub signer_set_hash: String,
    pub quorum_threshold_bps: u16,
    pub sequence: u64,
    pub previous_manifest_hash: Option<String>,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
    pub rpc_endpoints: Vec<NetworkRpcEndpoint>,
    pub bootstrap_peers: Vec<String>,
    pub signatures: Vec<NetworkManifestSignature>,
}

impl NetworkManifest {
    pub fn signing_payload(&self) -> VResult<Vec<u8>> {
        let mut unsigned = self.clone();
        unsigned.signatures.clear();
        canonical_json_bytes(&serde_json::json!({
            "domain": NETWORK_MANIFEST_DOMAIN,
            "manifest": unsigned,
        }))
    }

    pub fn manifest_hash(&self) -> VResult<String> {
        Ok(blake3_hex(&canonical_json_bytes(self)?))
    }

    /// Validate the unsigned manifest envelope before any operator signs it.
    /// Operator IDs are asserted metadata; external due diligence is still required
    /// to establish that operators are genuinely independent organisations.
    pub fn validate_for_signing(
        &self,
        trusted_signers: &[ConsensusSigner],
        now_ms: u64,
    ) -> VResult<()> {
        if self.manifest_version != 2
            || self.network_id.trim().is_empty()
            || !(DEFAULT_BFT_QUORUM_BPS..=10_000).contains(&self.quorum_threshold_bps)
            || self.genesis_commitment.len() != 64
            || !self
                .genesis_commitment
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
            || self.protocol_version.trim().is_empty()
            || self.signer_epoch == 0
        {
            return Err(VNetworkError::Validation(
                "manifest identity fields are incomplete or malformed".into(),
            ));
        }
        if self.sequence == 0
            || self.issued_at_ms > now_ms
            || self.expires_at_ms <= now_ms
            || self.expires_at_ms <= self.issued_at_ms
            || self.expires_at_ms.saturating_sub(self.issued_at_ms) > 31 * 24 * 60 * 60 * 1000
        {
            return Err(VNetworkError::Validation(
                "network manifest sequence or validity window is invalid".into(),
            ));
        }
        if (self.sequence == 1 && self.previous_manifest_hash.is_some())
            || (self.sequence > 1
                && self
                    .previous_manifest_hash
                    .as_deref()
                    .map(|hash| hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()))
                    != Some(false))
        {
            return Err(VNetworkError::Validation(
                "manifest sequence and previous_manifest_hash linkage are inconsistent".into(),
            ));
        }
        if self.rpc_endpoints.len() < 2 {
            return Err(VNetworkError::Validation(
                "network manifest requires at least two independently operated RPC providers"
                    .into(),
            ));
        }
        if self.bootstrap_peers.len() < 2 {
            return Err(VNetworkError::Validation("shared network manifest requires at least two independently operated bootstrap peers".into()));
        }
        let mut urls = BTreeSet::new();
        let mut nodes = BTreeSet::new();
        let mut peers = BTreeSet::new();
        let mut operators = BTreeSet::new();
        for endpoint in &self.rpc_endpoints {
            let parsed = url::Url::parse(&endpoint.url)
                .map_err(|_| VNetworkError::Validation("manifest RPC URL is invalid".into()))?;
            let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
            let blocked_host = host == "localhost"
                || host.ends_with(".localhost")
                || host.ends_with(".local")
                || host.ends_with(".internal");
            let blocked_ip = host
                .parse::<std::net::IpAddr>()
                .map(|ip| match ip {
                    std::net::IpAddr::V4(v4) => {
                        v4.is_loopback()
                            || v4.is_private()
                            || v4.is_link_local()
                            || v4.is_unspecified()
                            || v4.is_multicast()
                            || v4 == std::net::Ipv4Addr::BROADCAST
                            || v4.is_documentation()
                    }
                    std::net::IpAddr::V6(v6) => {
                        let first = v6.segments()[0];
                        v6.is_loopback()
                            || v6.is_unspecified()
                            || v6.is_multicast()
                            || (first & 0xfe00) == 0xfc00
                            || (first & 0xffc0) == 0xfe80
                    }
                })
                .unwrap_or(false);
            if parsed.scheme() != "https"
                || parsed.host_str().is_none()
                || !parsed.username().is_empty()
                || parsed.password().is_some()
                || parsed.fragment().is_some()
                || parsed.query().is_some()
                || !matches!(parsed.path(), "" | "/")
                || blocked_host
                || blocked_ip
                || endpoint.operator_id.trim().is_empty()
                || endpoint.node_id.trim().is_empty()
                || endpoint.peer_id.trim().is_empty()
                || endpoint.operator_id.chars().any(char::is_control)
                || endpoint.node_id.chars().any(char::is_control)
                || endpoint.peer_id.chars().any(char::is_control)
                || !urls.insert(endpoint.url.trim_end_matches('/').to_ascii_lowercase())
                || !nodes.insert(endpoint.node_id.as_str())
                || !peers.insert(endpoint.peer_id.as_str())
                || !operators.insert(endpoint.operator_id.as_str())
            {
                return Err(VNetworkError::Validation(
                    "manifest RPC providers must have unique operators, nodes and peers and safe public HTTPS URLs".into()
                ));
            }
        }
        let mut bootstrap_seen = BTreeSet::new();
        for peer in &self.bootstrap_peers {
            if !peer.starts_with('/')
                || peer.chars().any(char::is_control)
                || !bootstrap_seen.insert(peer.as_str())
            {
                return Err(VNetworkError::Validation(
                    "bootstrap peer multiaddresses must be unique, non-empty strings".into(),
                ));
            }
        }
        validate_signer_set(trusted_signers)?;
        let signer_hash = compute_signer_set_hash(trusted_signers)?;
        if signer_hash != self.signer_set_hash {
            return Err(VNetworkError::Consensus(
                "manifest signer-set hash mismatch".into(),
            ));
        }
        Ok(())
    }

    pub fn sign(
        &mut self,
        signer_id: &str,
        key: &KeypairMaterial,
        trusted_signers: &[ConsensusSigner],
    ) -> VResult<()> {
        self.validate_for_signing(trusted_signers, crate::now_ms())?;
        let signer = trusted_signers
            .iter()
            .find(|s| s.active && s.signer_id == signer_id)
            .ok_or_else(|| {
                VNetworkError::Authorization(
                    "manifest signer is not active in trusted signer set".into(),
                )
            })?;
        if signer.signer_pubkey_hex != key.public_key_hex {
            return Err(VNetworkError::Authorization(
                "manifest signing key does not match trusted signer public key".into(),
            ));
        }
        if self.signatures.iter().any(|s| s.signer_id == signer_id) {
            return Err(VNetworkError::Consensus(
                "duplicate manifest signature".into(),
            ));
        }
        let signature = key.sign(&self.signing_payload()?)?;
        self.signatures.push(NetworkManifestSignature {
            signer_id: signer_id.to_string(),
            signature,
        });
        self.signatures
            .sort_by(|a, b| a.signer_id.cmp(&b.signer_id));
        Ok(())
    }

    pub fn verify(&self, verification: NetworkManifestVerification<'_>) -> VResult<()> {
        let NetworkManifestVerification {
            expected_profile,
            expected_network_id,
            expected_genesis_commitment,
            expected_protocol_version,
            expected_signer_epoch,
            trusted_signers,
            now_ms,
        } = verification;
        if self.manifest_version != 2
            || self.profile != expected_profile
            || self.network_id != expected_network_id
            || self.genesis_commitment != expected_genesis_commitment
            || self.protocol_version != expected_protocol_version
            || self.signer_epoch != expected_signer_epoch
        {
            return Err(VNetworkError::ProfileMismatch("network manifest identity does not match the independently trusted network identity".into()));
        }
        if self.sequence == 0
            || self.issued_at_ms > now_ms
            || self.expires_at_ms <= now_ms
            || self.expires_at_ms <= self.issued_at_ms
            || self.expires_at_ms.saturating_sub(self.issued_at_ms) > 31 * 24 * 60 * 60 * 1000
        {
            return Err(VNetworkError::Validation(
                "network manifest sequence or validity window is invalid".into(),
            ));
        }
        if !(DEFAULT_BFT_QUORUM_BPS..=10_000).contains(&self.quorum_threshold_bps) {
            return Err(VNetworkError::Consensus(
                "manifest quorum threshold is outside the protocol-supported range".into(),
            ));
        }
        if self.rpc_endpoints.is_empty() {
            return Err(VNetworkError::Validation(
                "network manifest has no RPC endpoints".into(),
            ));
        }
        let mut urls = BTreeSet::new();
        let mut nodes = BTreeSet::new();
        let mut peers = BTreeSet::new();
        let mut operators = BTreeSet::new();
        if self.rpc_endpoints.len() < 2 {
            return Err(VNetworkError::Validation(
                "network manifest requires at least two independently operated RPC providers"
                    .into(),
            ));
        }
        for endpoint in &self.rpc_endpoints {
            let parsed = url::Url::parse(&endpoint.url)
                .map_err(|_| VNetworkError::Validation("manifest RPC URL is invalid".into()))?;
            let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
            let blocked_host = host == "localhost"
                || host.ends_with(".localhost")
                || host.ends_with(".local")
                || host.ends_with(".internal");
            let blocked_ip = host
                .parse::<std::net::IpAddr>()
                .map(|ip| match ip {
                    std::net::IpAddr::V4(v4) => {
                        v4.is_loopback()
                            || v4.is_private()
                            || v4.is_link_local()
                            || v4.is_unspecified()
                            || v4.is_multicast()
                            || v4 == std::net::Ipv4Addr::BROADCAST
                            || v4.is_documentation()
                    }
                    std::net::IpAddr::V6(v6) => {
                        let first = v6.segments()[0];
                        v6.is_loopback()
                            || v6.is_unspecified()
                            || v6.is_multicast()
                            || (first & 0xfe00) == 0xfc00
                            || (first & 0xffc0) == 0xfe80
                    }
                })
                .unwrap_or(false);
            if parsed.scheme() != "https"
                || parsed.host_str().is_none()
                || !parsed.username().is_empty()
                || parsed.password().is_some()
                || parsed.fragment().is_some()
                || parsed.query().is_some()
                || !matches!(parsed.path(), "" | "/")
                || blocked_host
                || blocked_ip
                || endpoint.operator_id.trim().is_empty()
                || endpoint.node_id.trim().is_empty()
                || endpoint.peer_id.trim().is_empty()
                || endpoint.operator_id.chars().any(char::is_control)
                || endpoint.node_id.chars().any(char::is_control)
                || endpoint.peer_id.chars().any(char::is_control)
                || !urls.insert(endpoint.url.trim_end_matches('/').to_ascii_lowercase())
                || !nodes.insert(endpoint.node_id.as_str())
                || !peers.insert(endpoint.peer_id.as_str())
                || !operators.insert(endpoint.operator_id.as_str())
            {
                return Err(VNetworkError::Validation(
                    "manifest RPC providers must have unique operators, nodes and peers and safe public HTTPS URLs".into()
                ));
            }
        }
        if (self.sequence == 1 && self.previous_manifest_hash.is_some())
            || (self.sequence > 1
                && self
                    .previous_manifest_hash
                    .as_deref()
                    .map(|hash| hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()))
                    != Some(false))
        {
            return Err(VNetworkError::Validation(
                "manifest sequence and previous_manifest_hash linkage are inconsistent".into(),
            ));
        }
        if self.bootstrap_peers.len() < 2 {
            return Err(VNetworkError::Validation("shared network manifest requires at least two independently operated bootstrap peers".into()));
        }
        let mut bootstrap_seen = BTreeSet::new();
        for peer in &self.bootstrap_peers {
            if !peer.starts_with('/')
                || peer.chars().any(char::is_control)
                || !bootstrap_seen.insert(peer.as_str())
            {
                return Err(VNetworkError::Validation(
                    "bootstrap peer multiaddresses must be unique, non-empty multiaddress strings"
                        .into(),
                ));
            }
        }
        let signer_hash = compute_signer_set_hash(trusted_signers)?;
        if signer_hash != self.signer_set_hash {
            return Err(VNetworkError::Consensus(
                "manifest signer-set hash mismatch".into(),
            ));
        }
        validate_signer_set(trusted_signers)?;
        let payload = self.signing_payload()?;
        let mut seen = BTreeSet::new();
        let mut weight = 0u64;
        let total = trusted_signers
            .iter()
            .filter(|s| s.active)
            .try_fold(0u64, |n, s| {
                n.checked_add(s.weight)
                    .ok_or_else(|| VNetworkError::Consensus("signer weight overflow".into()))
            })?;
        for signature in &self.signatures {
            if !seen.insert(signature.signer_id.as_str()) {
                return Err(VNetworkError::Consensus("duplicate manifest signer".into()));
            }
            let signer = trusted_signers
                .iter()
                .find(|s| s.active && s.signer_id == signature.signer_id)
                .ok_or_else(|| {
                    VNetworkError::Authorization(
                        "manifest signature is not from an active trusted signer".into(),
                    )
                })?;
            verify_ed25519(&signer.signer_pubkey_hex, &payload, &signature.signature)?;
            weight = weight.checked_add(signer.weight).ok_or_else(|| {
                VNetworkError::Consensus("manifest signature weight overflow".into())
            })?;
        }
        if total == 0
            || (weight as u128) * 10_000 < (total as u128) * (self.quorum_threshold_bps as u128)
        {
            return Err(VNetworkError::Consensus(
                "manifest lacks the active signer quorum".into(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol_version::{NetworkProfile, PROTOCOL_VERSION};

    fn fixture() -> (NetworkManifest, Vec<KeypairMaterial>, Vec<ConsensusSigner>) {
        let now = crate::now_ms();
        let keys: Vec<_> = (0..4)
            .map(|_| KeypairMaterial::generate("signer"))
            .collect();
        let signers: Vec<_> = keys
            .iter()
            .enumerate()
            .map(|(i, k)| ConsensusSigner {
                signer_id: format!("signer_{}", i + 1),
                node_id: format!("node_{}", i + 1),
                signer_pubkey_hex: k.public_key_hex.clone(),
                weight: 100,
                active: true,
                joined_epoch: 1,
            })
            .collect();
        let manifest = NetworkManifest {
            manifest_version: 2,
            profile: NetworkProfile::Beta,
            network_id: "evechain-beta".into(),
            genesis_commitment: "a".repeat(64),
            protocol_version: PROTOCOL_VERSION.into(),
            signer_epoch: 1,
            signer_set_hash: compute_signer_set_hash(&signers).unwrap(),
            quorum_threshold_bps: 6667,
            sequence: 1,
            previous_manifest_hash: None,
            issued_at_ms: now.saturating_sub(1000),
            expires_at_ms: now.saturating_add(60_000),
            rpc_endpoints: vec![
                NetworkRpcEndpoint {
                    url: "https://rpc-a.example.org".into(),
                    operator_id: "op-a".into(),
                    node_id: "node-a".into(),
                    peer_id: "peer-a".into(),
                },
                NetworkRpcEndpoint {
                    url: "https://rpc-b.example.org".into(),
                    operator_id: "op-b".into(),
                    node_id: "node-b".into(),
                    peer_id: "peer-b".into(),
                },
            ],
            bootstrap_peers: vec![
                "/dns4/seed-a.example.org/tcp/7001/p2p/12D3KooWExample".into(),
                "/dns4/seed-b.example.org/tcp/7001/p2p/12D3KooWExample2".into(),
            ],
            signatures: vec![],
        };
        (manifest, keys, signers)
    }

    fn verification<'a>(
        network_id: &'a str,
        genesis_commitment: &'a str,
        signers: &'a [ConsensusSigner],
    ) -> NetworkManifestVerification<'a> {
        NetworkManifestVerification {
            expected_profile: NetworkProfile::Beta,
            expected_network_id: network_id,
            expected_genesis_commitment: genesis_commitment,
            expected_protocol_version: PROTOCOL_VERSION,
            expected_signer_epoch: 1,
            trusted_signers: signers,
            now_ms: crate::now_ms(),
        }
    }

    #[test]
    fn manifest_requires_threshold_signatures_and_pinned_identity() {
        let (mut m, keys, signers) = fixture();
        m.sign("signer_1", &keys[0], &signers).unwrap();
        m.sign("signer_2", &keys[1], &signers).unwrap();
        assert!(m
            .verify(verification("evechain-beta", &"a".repeat(64), &signers))
            .is_err());
        m.sign("signer_3", &keys[2], &signers).unwrap();
        assert!(m
            .verify(verification("evechain-beta", &"a".repeat(64), &signers))
            .is_ok());
        assert!(m.validate_for_signing(&signers, crate::now_ms()).is_ok());
        assert!(m
            .verify(verification("twin-network", &"a".repeat(64), &signers))
            .is_err());
        assert!(m
            .verify(verification("evechain-beta", &"b".repeat(64), &signers))
            .is_err());
    }

    #[test]
    fn manifest_rejects_private_rpc_hosts_duplicate_peers_and_broken_sequence_links() {
        let (mut private_host, _keys, signers) = fixture();
        private_host.rpc_endpoints[0].url = "https://127.0.0.1:8080".into();
        assert!(private_host
            .validate_for_signing(&signers, crate::now_ms())
            .is_err());

        let (mut duplicate_peer, _keys, signers) = fixture();
        duplicate_peer.rpc_endpoints[1].peer_id = "peer-a".into();
        assert!(duplicate_peer
            .validate_for_signing(&signers, crate::now_ms())
            .is_err());

        let (mut broken_sequence, _keys, signers) = fixture();
        broken_sequence.sequence = 2;
        broken_sequence.previous_manifest_hash = None;
        assert!(broken_sequence
            .validate_for_signing(&signers, crate::now_ms())
            .is_err());
    }

    #[test]
    fn manifest_rejects_http_duplicate_endpoints_and_expired_documents() {
        let (mut m, _keys, signers) = fixture();
        m.rpc_endpoints[0].url = "http://rpc-a.example.org".into();
        assert!(m.validate_for_signing(&signers, crate::now_ms()).is_err());
        let (mut m, _keys, signers) = fixture();
        m.expires_at_ms = crate::now_ms();
        assert!(m.validate_for_signing(&signers, crate::now_ms()).is_err());
    }
}
