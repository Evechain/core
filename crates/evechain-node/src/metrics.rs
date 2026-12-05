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
        format!(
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
        )
    }
}
