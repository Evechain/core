use evechain_types::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectedPeerInfo {
    pub peer_id: String,
    pub node_id: Option<String>,
    pub addresses: Vec<String>,
    pub sync_height: u64,
    pub agent_version: String,
    pub connected: bool,
    pub last_seen_ms: u64,
}

#[derive(Debug, Default, Clone)]
pub struct PeerRegistry {
    pub peers: BTreeMap<String, ConnectedPeerInfo>,
}

impl PeerRegistry {
    /// Bind the self-advertised Evechain node ID to the public key that
    /// authenticated the libp2p connection. Identify's agent-version string
    /// is not itself authenticated as an Evechain node identity.
    pub fn verify_identify_node_binding(
        peer_id: &libp2p::PeerId,
        public_key: &libp2p::identity::PublicKey,
        advertised_node_id: &str,
    ) -> Result<(), String> {
        if libp2p::PeerId::from_public_key(public_key) != *peer_id {
            return Err("Identify public key does not derive the authenticated PeerId".to_string());
        }

        // The libp2p Ed25519 public-key protobuf is:
        // field 1 (KeyType=Ed25519), field 2 (32-byte public key).
        let encoded = public_key.encode_protobuf();
        if encoded.len() != 36 || encoded[..4] != [0x08, 0x01, 0x12, 0x20] {
            return Err(
                "Evechain node transport identity must use a 32-byte Ed25519 key".to_string(),
            );
        }
        let public_key_hex = hex::encode(&encoded[4..]);
        let derived_node_id = derive_node_id(&public_key_hex);
        if derived_node_id != advertised_node_id {
            return Err(format!(
                "advertised node ID does not match Identify public key-derived node ID {derived_node_id}"
            ));
        }
        Ok(())
    }

    pub fn upsert_connected(&mut self, peer_id: String, addr: Option<String>, timestamp_ms: u64) {
        let entry = self
            .peers
            .entry(peer_id.clone())
            .or_insert(ConnectedPeerInfo {
                peer_id,
                node_id: None,
                addresses: Vec::new(),
                sync_height: 0,
                agent_version: String::new(),
                connected: true,
                last_seen_ms: timestamp_ms,
            });
        entry.connected = true;
        entry.last_seen_ms = timestamp_ms;
        if let Some(a) = addr {
            if !entry.addresses.contains(&a) {
                entry.addresses.push(a);
            }
        }
    }

    pub fn mark_disconnected(&mut self, peer_id: &str, timestamp_ms: u64) {
        if let Some(p) = self.peers.get_mut(peer_id) {
            p.connected = false;
            p.last_seen_ms = timestamp_ms;
        }
    }

    pub fn update_identify(
        &mut self,
        peer_id: &str,
        node_id: Option<String>,
        agent_version: String,
        listen_addrs: Vec<String>,
        timestamp_ms: u64,
    ) {
        let entry = self
            .peers
            .entry(peer_id.to_string())
            .or_insert(ConnectedPeerInfo {
                peer_id: peer_id.to_string(),
                node_id: node_id.clone(),
                addresses: Vec::new(),
                sync_height: 0,
                agent_version: agent_version.clone(),
                connected: true,
                last_seen_ms: timestamp_ms,
            });
        entry.node_id = node_id.or_else(|| entry.node_id.clone());
        entry.agent_version = agent_version;
        entry.last_seen_ms = timestamp_ms;
        for a in listen_addrs {
            if !entry.addresses.contains(&a) {
                entry.addresses.push(a);
            }
        }
    }

    pub fn connected_count(&self) -> usize {
        self.peers.values().filter(|p| p.connected).count()
    }

    /// Whether a peer advertises the proposer-forwarding RPC extension.
    /// Only the current identity-bound handshake version is accepted.
    pub fn supports_api_forward(agent: &str) -> bool {
        agent.split('|').next_back() == Some("api-forward-v2")
    }

    /// Advertise the complete immutable network identity during libp2p Identify.
    /// A network ID by itself is not sufficient: a twin genesis can reuse it.
    pub fn parse_agent_header(
        profile: NetworkProfile,
        network_id: &str,
        genesis_commitment: &str,
        node_id: &str,
        height: u64,
    ) -> String {
        format!(
            "evechain|{}|{}|{}|{}|{}|{}|api-forward-v2",
            profile.as_str(),
            network_id,
            PROTOCOL_VERSION,
            genesis_commitment.to_ascii_lowercase(),
            node_id,
            height
        )
    }

    /// Reject peers that do not identify the exact same profile, network ID,
    /// protocol and genesis commitment as this node.
    pub fn check_agent_compatible(
        expected_profile: NetworkProfile,
        expected_network: &str,
        expected_genesis_commitment: &str,
        agent: &str,
    ) -> Result<(String, u64), String> {
        let parts: Vec<&str> = agent.split('|').collect();
        if parts.len() != 8
            || parts[0] != "evechain"
            || parts[1].trim().is_empty()
            || parts[2].trim().is_empty()
            || parts[4].trim().is_empty()
            || parts[5].trim().is_empty()
            || parts[7] != "api-forward-v2"
        {
            return Err("unrecognized or obsolete peer identity header".to_string());
        }
        if parts[1] != expected_profile.as_str() {
            return Err(format!(
                "profile mismatch: expected {}, peer {}",
                expected_profile.as_str(),
                parts[1]
            ));
        }
        if parts[2] != expected_network {
            return Err(format!(
                "network mismatch: expected {}, peer {}",
                expected_network, parts[2]
            ));
        }
        if parts[3] != PROTOCOL_VERSION {
            return Err(format!(
                "protocol mismatch: expected {}, peer {}",
                PROTOCOL_VERSION, parts[3]
            ));
        }
        if parts[4].len() != 64
            || !parts[4].bytes().all(|b| b.is_ascii_hexdigit())
            || !parts[4].eq_ignore_ascii_case(expected_genesis_commitment)
        {
            return Err("genesis commitment mismatch".to_string());
        }
        if expected_network.contains('|') || expected_network.chars().any(char::is_control) {
            return Err(
                "local network ID contains characters not representable in peer identity header"
                    .to_string(),
            );
        }
        let height = parts[6]
            .parse::<u64>()
            .map_err(|_| format!("invalid peer height: {}", parts[6]))?;
        Ok((parts[5].to_string(), height))
    }
}

#[cfg(test)]
mod tests {
    use super::PeerRegistry;
    use evechain_types::{NetworkProfile, PROTOCOL_VERSION};

    #[test]
    fn identify_node_id_is_bound_to_authenticated_transport_key() {
        let keypair = libp2p::identity::Keypair::generate_ed25519();
        let public_key = keypair.public();
        let peer_id = libp2p::PeerId::from_public_key(&public_key);
        let encoded = public_key.encode_protobuf();
        let public_key_hex = hex::encode(&encoded[4..]);
        let node_id = evechain_types::derive_node_id(&public_key_hex);

        assert!(
            PeerRegistry::verify_identify_node_binding(&peer_id, &public_key, &node_id,).is_ok()
        );
        assert!(PeerRegistry::verify_identify_node_binding(
            &peer_id,
            &public_key,
            "nod_attacker_claim",
        )
        .is_err());

        let other_peer = libp2p::identity::Keypair::generate_ed25519();
        let other_peer_id = libp2p::PeerId::from_public_key(&other_peer.public());
        assert!(
            PeerRegistry::verify_identify_node_binding(&other_peer_id, &public_key, &node_id,)
                .is_err()
        );
    }

    #[test]
    fn parses_only_exact_network_identity_and_peer_metadata() {
        let genesis = "a".repeat(64);
        let agent = PeerRegistry::parse_agent_header(
            NetworkProfile::Live,
            "eve-live",
            &genesis,
            "nod_123",
            42,
        );
        assert_eq!(
            PeerRegistry::check_agent_compatible(
                NetworkProfile::Live,
                "eve-live",
                &genesis,
                &agent,
            )
            .unwrap(),
            ("nod_123".to_string(), 42)
        );
        assert!(PeerRegistry::supports_api_forward(&agent));
    }

    #[test]
    fn rejects_same_network_id_with_a_twin_genesis_or_wrong_profile() {
        let genesis = "a".repeat(64);
        let twin_genesis = "b".repeat(64);
        let agent = PeerRegistry::parse_agent_header(
            NetworkProfile::Beta,
            "eve-beta",
            &twin_genesis,
            "nod_123",
            42,
        );
        assert!(PeerRegistry::check_agent_compatible(
            NetworkProfile::Beta,
            "eve-beta",
            &genesis,
            &agent
        )
        .unwrap_err()
        .contains("genesis commitment mismatch"));
        assert!(PeerRegistry::check_agent_compatible(
            NetworkProfile::Live,
            "eve-beta",
            &twin_genesis,
            &agent
        )
        .unwrap_err()
        .contains("profile mismatch"));
    }

    #[test]
    fn rejects_malformed_peer_heights_and_legacy_unbound_headers() {
        let genesis = "a".repeat(64);
        let malformed = format!(
            "evechain|LIVE|eve-live|{}|{}|nod_123|not-a-height|api-forward-v2",
            PROTOCOL_VERSION, genesis
        );
        assert!(PeerRegistry::check_agent_compatible(
            NetworkProfile::Live,
            "eve-live",
            &genesis,
            &malformed
        )
        .unwrap_err()
        .contains("invalid peer height"));

        let legacy = format!(
            "evechain|eve-live|{}|nod_123|42|api-forward-v1",
            PROTOCOL_VERSION
        );
        assert!(PeerRegistry::check_agent_compatible(
            NetworkProfile::Live,
            "eve-live",
            &genesis,
            &legacy
        )
        .is_err());
        assert!(!PeerRegistry::supports_api_forward(&legacy));
    }
}
