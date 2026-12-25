use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Default)]
pub struct NodeMetrics {
    pub proposals_proposed: AtomicU64,
    pub proposals_committed: AtomicU64,
    pub proposals_rejected: AtomicU64,
    pub supports_cast: AtomicU64,
    pub programs_submitted: AtomicU64,
    pub programs_failed: AtomicU64,
    pub sync_batches_applied: AtomicU64,
    pub api_requests_total: AtomicU64,
    pub gossip_messages_received: AtomicU64,
    pub gossip_messages_rate_limited: AtomicU64,
    pub gossip_messages_rejected: AtomicU64,
}

impl NodeMetrics {
    pub fn render_prometheus(
        &self,
        network_id: &str,
        node_id: &str,
        height: u64,
        committed_events: usize,
        connected_peers: usize,
        active_signers: usize,
    ) -> String {
        let base = format!(
            "# HELP evechain_height Current finalized consensus height\n\
             # TYPE evechain_height gauge\n\
             evechain_height{{network_id=\"{network_id}\",node_id=\"{node_id}\"}} {height}\n\
             # HELP evechain_committed_events Total committed ledger events\n\
             # TYPE evechain_committed_events counter\n\
             evechain_committed_events{{network_id=\"{network_id}\",node_id=\"{node_id}\"}} {committed_events}\n\
             # HELP evechain_connected_peers Connected authenticated P2P peers\n\
             # TYPE evechain_connected_peers gauge\n\
             evechain_connected_peers{{network_id=\"{network_id}\",node_id=\"{node_id}\"}} {connected_peers}\n\
             # HELP evechain_active_signers Active signers in consensus set\n\
             # TYPE evechain_active_signers gauge\n\
             evechain_active_signers{{network_id=\"{network_id}\",node_id=\"{node_id}\"}} {active_signers}\n\
             # HELP evechain_proposals_committed Committed consensus proposals\n\
             # TYPE evechain_proposals_committed counter\n\
             evechain_proposals_committed{{network_id=\"{network_id}\",node_id=\"{node_id}\"}} {}\n\
             # HELP evechain_proposals_rejected Rejected or failed consensus proposals\n\
             # TYPE evechain_proposals_rejected counter\n\
             evechain_proposals_rejected{{network_id=\"{network_id}\",node_id=\"{node_id}\"}} {}\n\
             # HELP evechain_supports_cast Consensus supports signed by this signer\n\
             # TYPE evechain_supports_cast counter\n\
             evechain_supports_cast{{network_id=\"{network_id}\",node_id=\"{node_id}\"}} {}\n\
             # HELP evechain_programs_submitted Total Vector Language programs submitted\n\
             # TYPE evechain_programs_submitted counter\n\
             evechain_programs_submitted{{network_id=\"{network_id}\",node_id=\"{node_id}\"}} {}\n",
            self.proposals_committed.load(Ordering::Relaxed),
            self.proposals_rejected.load(Ordering::Relaxed),
            self.supports_cast.load(Ordering::Relaxed),
            self.programs_submitted.load(Ordering::Relaxed),
        );
        format!(
            "{base}# HELP evechain_gossip_messages_received Total inbound Gossipsub messages\n\
             # TYPE evechain_gossip_messages_received counter\n\
             evechain_gossip_messages_received{{network_id=\"{network_id}\",node_id=\"{node_id}\"}} {}\n\
             # HELP evechain_gossip_messages_rate_limited Inbound gossip messages ignored by peer or global rate limits\n\
             # TYPE evechain_gossip_messages_rate_limited counter\n\
             evechain_gossip_messages_rate_limited{{network_id=\"{network_id}\",node_id=\"{node_id}\"}} {}\n\
             # HELP evechain_gossip_messages_rejected Malformed, oversized or wrong-domain gossip messages rejected before dispatch\n\
             # TYPE evechain_gossip_messages_rejected counter\n\
             evechain_gossip_messages_rejected{{network_id=\"{network_id}\",node_id=\"{node_id}\"}} {}\n",
            self.gossip_messages_received.load(Ordering::Relaxed),
            self.gossip_messages_rate_limited.load(Ordering::Relaxed),
            self.gossip_messages_rejected.load(Ordering::Relaxed),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_prometheus_exposes_gossip_ingress_counters() {
        let metrics = NodeMetrics::default();
        metrics
            .gossip_messages_received
            .store(12, Ordering::Relaxed);
        metrics
            .gossip_messages_rate_limited
            .store(3, Ordering::Relaxed);
        metrics.gossip_messages_rejected.store(2, Ordering::Relaxed);

        let rendered = metrics.render_prometheus("network-a", "node-a", 7, 5, 2, 1);
        assert!(rendered.contains("evechain_gossip_messages_received"));
        assert!(rendered.contains(
            "evechain_gossip_messages_received{network_id=\"network-a\",node_id=\"node-a\"} 12"
        ));
        assert!(rendered.contains(
            "evechain_gossip_messages_rate_limited{network_id=\"network-a\",node_id=\"node-a\"} 3"
        ));
        assert!(rendered.contains(
            "evechain_gossip_messages_rejected{network_id=\"network-a\",node_id=\"node-a\"} 2"
        ));
    }
}
