use crate::bootstrap::parse_bootstrap_multiaddrs;
use evechain_types::*;
use libp2p::Multiaddr;

pub fn parse_listen_multiaddrs(addrs: &[String]) -> VResult<Vec<Multiaddr>> {
    parse_bootstrap_multiaddrs(addrs)
}
