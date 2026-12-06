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

    /// Whether a peer advertises the proposer-forwarding RPC extension. Older
    /// binaries remain connected but are never sent extension request variants.
    pub fn supports_api_forward(agent: &str) -> bool {
        agent.split('|').nth(5) == Some("api-forward-v1")
    }

    pub fn parse_agent_header(network_id: &str, node_id: &str, height: u64) -> String {
        format!(
            "evechain|{}|{}|{}|{}|api-forward-v1",
            network_id, PROTOCOL_VERSION, node_id, height
        )
    }

    pub fn check_agent_compatible(
        expected_network: &str,
        agent: &str,
    ) -> Result<(String, u64), String> {
        let parts: Vec<&str> = agent.split('|').collect();
        if !(parts.len() == 5 || (parts.len() == 6 && parts[5] == "api-forward-v1"))
            || parts[0] != "evechain"
            || parts[1].trim().is_empty()
            || parts[3].trim().is_empty()
        {
            return Err("unrecognized peer agent string".to_string());
        }
        if parts[1] != expected_network {
            return Err(format!(
                "network mismatch: expected `{expected_network}`, peer `{}`",
                parts[1]
            ));
        }
        if parts[2] != PROTOCOL_VERSION {
            return Err(format!(
                "protocol mismatch: expected `{PROTOCOL_VERSION}`, peer `{}`",
                parts[2]
            ));
        }
        let h = parts[4]
            .parse::<u64>()
            .map_err(|_| format!("invalid peer height: {}", parts[4]))?;
        Ok((parts[3].to_string(), h))
    }
}

#[cfg(test)]
mod tests {
    use super::PeerRegistry;
    use evechain_types::PROTOCOL_VERSION;

    #[test]
    fn parses_compatible_peer_metadata() {
        let agent = PeerRegistry::parse_agent_header("eve-live", "nod_123", 42);
        assert_eq!(
            PeerRegistry::check_agent_compatible("eve-live", &agent).unwrap(),
            ("nod_123".to_string(), 42)
        );
        assert!(PeerRegistry::supports_api_forward(&agent));
    }

    #[test]
    fn rejects_malformed_peer_heights_instead_of_treating_them_as_zero() {
        let agent = format!("evechain|eve-live|{PROTOCOL_VERSION}|nod_123|not-a-height");
        assert!(PeerRegistry::check_agent_compatible("eve-live", &agent)
            .unwrap_err()
            .contains("invalid peer height"));
    }

    #[test]
    fn rejects_missing_or_extra_peer_metadata_fields() {
        let missing = format!("evechain|eve-live|{PROTOCOL_VERSION}|nod_123");
        let extra = format!("evechain|eve-live|{PROTOCOL_VERSION}|nod_123|42|extra");
        let legacy = format!("evechain|eve-live|{PROTOCOL_VERSION}|nod_123|42");
        assert!(PeerRegistry::check_agent_compatible("eve-live", &missing).is_err());
        assert!(PeerRegistry::check_agent_compatible("eve-live", &extra).is_err());
        assert!(PeerRegistry::check_agent_compatible("eve-live", &legacy).is_ok());
        assert!(!PeerRegistry::supports_api_forward(&legacy));
    }
}
