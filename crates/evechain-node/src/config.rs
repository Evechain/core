use evechain_core::state::GenesisConfig;
use evechain_types::*;
use libp2p::{multiaddr::Protocol, Multiaddr};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TlsConfig {
    pub enabled: bool,
    pub cert_path: String,
    pub key_path: String,
    /// Explicit declaration that plaintext loopback/bridge traffic terminates behind
    /// an audited TLS-terminating reverse proxy (e.g., Caddy, Nginx, Ingress).
    pub terminated_by_reverse_proxy: bool,
}

impl TlsConfig {
    pub fn validate(&self) -> VResult<()> {
        if self.enabled {
            let cert = self.cert_path.trim();
            let key = self.key_path.trim();
            if cert.is_empty() || key.is_empty() {
                return Err(EvechainError::Validation(
                    "tls.enabled=true requires non-empty tls.cert_path and tls.key_path"
                        .to_string(),
                ));
            }
            let cert_p = Path::new(cert);
            let key_p = Path::new(key);
            let cert_raw = std::fs::read_to_string(cert_p).map_err(|e| {
                EvechainError::Storage(format!(
                    "read tls.cert_path `{}` failed: {e}",
                    cert_p.display()
                ))
            })?;
            if !cert_raw.contains("-----BEGIN CERTIFICATE-----") {
                return Err(EvechainError::Validation(format!(
                    "tls.cert_path `{}` does not contain a PEM certificate",
                    cert_p.display()
                )));
            }
            crate::identity::enforce_strict_key_file_permissions(key_p)?;
            let key_raw = std::fs::read_to_string(key_p).map_err(|e| {
                EvechainError::Storage(format!(
                    "read tls.key_path `{}` failed: {e}",
                    key_p.display()
                ))
            })?;
            if !key_raw.contains("-----BEGIN ") || !key_raw.contains("PRIVATE KEY-----") {
                return Err(EvechainError::Validation(format!(
                    "tls.key_path `{}` does not contain a PEM private key",
                    key_p.display()
                )));
            }
        } else if !self.cert_path.trim().is_empty() || !self.key_path.trim().is_empty() {
            return Err(EvechainError::Validation(
                "tls.cert_path / tls.key_path are set while tls.enabled=false".to_string(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NodeConfig {
    pub network_id: String,
    pub network_name: String,
    pub profile: NetworkProfile,
    pub protocol_version: String,
    pub node_name: String,
    pub node_kind: NodeKind,
    pub enable_p2p: bool,
    pub enable_public_api: bool,
    pub enable_signer: bool,
    pub enable_relay_server: bool,
    pub p2p_listen_addresses: Vec<String>,
    pub advertised_addresses: Vec<String>,
    pub bootstrap_peers: Vec<String>,
    pub discovery_mode: String,
    pub public_api_bind: String,
    pub public_api_url: String,
    pub storage_path: PathBuf,
    pub node_identity_path: PathBuf,
    pub signer_key_path: Option<PathBuf>,
    pub signer_id: Option<String>,
    pub genesis_signers: Vec<ConsensusSigner>,
    pub quorum_threshold_bps: u16,
    pub allow_bootstrap_atlas: Option<bool>,
    pub web4_enabled: Option<bool>,
    pub genesis_file: Option<PathBuf>,
    pub network_manifest_file: Option<PathBuf>,
    pub key_passphrase_env: String,
    pub key_passphrase_file: Option<PathBuf>,
    pub allow_plaintext_key_fallback: bool,
    pub allow_local_p2p: bool,
    pub drain_policy: DrainPolicy,
    pub tls: TlsConfig,
}

fn env_var_any(names: &[&str]) -> Result<String, std::env::VarError> {
    for name in names {
        if let Ok(value) = std::env::var(name) {
            return Ok(value);
        }
    }
    Err(std::env::VarError::NotPresent)
}

fn default_passphrase_env() -> String {
    "EVECHAIN_KEY_PASSPHRASE".to_string()
}

impl Default for NodeConfig {
    fn default() -> Self {
        Self {
            network_id: "vector-sandbox-1".to_string(),
            network_name: "Vector Sandbox Network".to_string(),
            profile: NetworkProfile::Sandbox,
            protocol_version: PROTOCOL_VERSION.to_string(),
            node_name: "vn-node-1".to_string(),
            node_kind: NodeKind::FullNode,
            enable_p2p: true,
            enable_public_api: true,
            enable_signer: false,
            enable_relay_server: false,
            p2p_listen_addresses: vec!["/ip4/127.0.0.1/tcp/7001".to_string()],
            advertised_addresses: Vec::new(),
            bootstrap_peers: Vec::new(),
            discovery_mode: "hybrid".to_string(),
            public_api_bind: "127.0.0.1:8080".to_string(),
            public_api_url: "http://127.0.0.1:8080".to_string(),
            storage_path: PathBuf::from("./data/node1"),
            node_identity_path: PathBuf::from("./data/node1/node.key.json"),
            signer_key_path: None,
            signer_id: None,
            genesis_signers: Vec::new(),
            quorum_threshold_bps: DEFAULT_BFT_QUORUM_BPS,
            allow_bootstrap_atlas: None,
            web4_enabled: None,
            genesis_file: None,
            network_manifest_file: None,
            key_passphrase_env: default_passphrase_env(),
            key_passphrase_file: None,
            allow_plaintext_key_fallback: false,
            allow_local_p2p: false,
            drain_policy: DrainPolicy::unconfigured(),
            tls: TlsConfig::default(),
        }
    }
}

impl NodeConfig {
    pub fn from_toml_file(path: &Path) -> VResult<Self> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| EvechainError::Storage(format!("read config {:?} failed: {e}", path)))?;
        let mut cfg: Self = toml::from_str(&raw).map_err(|e| {
            EvechainError::Validation(format!("parse config {:?} failed: {e}", path))
        })?;
        cfg.apply_env_overrides()?;
        Ok(cfg)
    }

    pub fn apply_env_overrides(&mut self) -> VResult<()> {
        if let Ok(v) = env_var_any(&["EVECHAIN_ID", "NETWORK_ID"]) {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return Err(EvechainError::Validation(
                    "EVECHAIN_ID env override cannot be empty".to_string(),
                ));
            }
            self.network_id = trimmed.to_string();
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_NAME", "NETWORK_NAME"]) {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return Err(EvechainError::Validation(
                    "EVECHAIN_NAME env override cannot be empty".to_string(),
                ));
            }
            self.network_name = trimmed.to_string();
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_PROFILE", "NETWORK_PROFILE"]) {
            let p = NetworkProfile::parse(&v).ok_or_else(|| {
                EvechainError::Validation(format!(
                    "invalid EVECHAIN_PROFILE `{}`; expected SANDBOX, BETA, or LIVE",
                    v.trim()
                ))
            })?;
            self.profile = p;
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_PROTOCOL_VERSION", "NETWORK_PROTOCOL_VERSION"]) {
            let trimmed = v.trim();
            if trimmed != PROTOCOL_VERSION {
                return Err(EvechainError::ProfileMismatch(format!(
                    "unsupported EVECHAIN_PROTOCOL_VERSION `{trimmed}`; expected `{PROTOCOL_VERSION}`"
                )));
            }
            self.protocol_version = trimmed.to_string();
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_BOOTSTRAP_PEERS", "NETWORK_BOOTSTRAP_PEERS"]) {
            self.bootstrap_peers = split_csv(&v);
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_LISTEN_ADDRESSES", "NETWORK_LISTEN_ADDRESSES"])
            .or_else(|_| env_var_any(&["EVECHAIN_P2P_LISTEN_ADDRS", "NETWORK_P2P_LISTEN_ADDRS"]))
        {
            let list = split_csv(&v);
            if list.is_empty() {
                return Err(EvechainError::Validation(
                    "EVECHAIN_P2P_LISTEN_ADDRS / EVECHAIN_LISTEN_ADDRESSES cannot be empty when set"
                        .to_string(),
                ));
            }
            self.p2p_listen_addresses = list;
        }
        if let Ok(v) = env_var_any(&[
            "EVECHAIN_ADVERTISED_ADDRESSES",
            "NETWORK_ADVERTISED_ADDRESSES",
        ])
        .or_else(|_| env_var_any(&["EVECHAIN_ADVERTISED_ADDRS", "NETWORK_ADVERTISED_ADDRS"]))
        {
            self.advertised_addresses = split_csv(&v);
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_PUBLIC_API", "NETWORK_PUBLIC_API"])
            .or_else(|_| env_var_any(&["EVECHAIN_PUBLIC_API_URL", "NETWORK_PUBLIC_API_URL"]))
        {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return Err(EvechainError::Validation(
                    "EVECHAIN_PUBLIC_API_URL cannot be empty when set".to_string(),
                ));
            }
            self.public_api_url = trimmed.to_string();
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_PUBLIC_API_BIND", "NETWORK_PUBLIC_API_BIND"])
            .or_else(|_| env_var_any(&["EVECHAIN_API_LISTEN_ADDR", "NETWORK_API_LISTEN_ADDR"]))
        {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return Err(EvechainError::Validation(
                    "EVECHAIN_PUBLIC_API_BIND / EVECHAIN_API_LISTEN_ADDR cannot be empty when set"
                        .to_string(),
                ));
            }
            self.public_api_bind = trimmed.to_string();
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_NODE_IDENTITY", "NETWORK_NODE_IDENTITY"])
            .or_else(|_| env_var_any(&["EVECHAIN_IDENTITY_PATH", "NETWORK_IDENTITY_PATH"]))
        {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return Err(EvechainError::Validation(
                    "EVECHAIN_IDENTITY_PATH cannot be empty when set".to_string(),
                ));
            }
            self.node_identity_path = PathBuf::from(trimmed);
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_SIGNER_KEY_PATH", "NETWORK_SIGNER_KEY_PATH"]) {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return Err(EvechainError::Validation(
                    "EVECHAIN_SIGNER_KEY_PATH cannot be empty when set".to_string(),
                ));
            }
            self.signer_key_path = Some(PathBuf::from(trimmed));
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_SIGNER_ID", "NETWORK_SIGNER_ID"]) {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return Err(EvechainError::Validation(
                    "EVECHAIN_SIGNER_ID cannot be empty when set".to_string(),
                ));
            }
            self.signer_id = Some(trimmed.to_string());
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_STORAGE_PATH", "NETWORK_STORAGE_PATH"]) {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return Err(EvechainError::Validation(
                    "EVECHAIN_STORAGE_PATH cannot be empty when set".to_string(),
                ));
            }
            self.storage_path = PathBuf::from(trimmed);
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_DISCOVERY_MODE", "NETWORK_DISCOVERY_MODE"]) {
            let trimmed = v.trim();
            validate_discovery_mode(trimmed)?;
            self.discovery_mode = trimmed.to_string();
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_GENESIS_FILE", "NETWORK_GENESIS_FILE"])
            .or_else(|_| env_var_any(&["EVECHAIN_GENESIS_PATH", "NETWORK_GENESIS_PATH"]))
        {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return Err(EvechainError::Validation(
                    "EVECHAIN_GENESIS_FILE cannot be empty when set".to_string(),
                ));
            }
            self.genesis_file = Some(PathBuf::from(trimmed));
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_NETWORK_MANIFEST_FILE", "NETWORK_MANIFEST_FILE"]) {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return Err(EvechainError::Validation(
                    "EVECHAIN_NETWORK_MANIFEST_FILE cannot be empty when set".to_string(),
                ));
            }
            self.network_manifest_file = Some(PathBuf::from(trimmed));
        }
        if let Ok(v) = env_var_any(&[
            "EVECHAIN_QUORUM_THRESHOLD_BPS",
            "NETWORK_QUORUM_THRESHOLD_BPS",
        ]) {
            let bps = v.trim().parse::<u16>().map_err(|_| {
                EvechainError::Validation(format!(
                    "invalid EVECHAIN_QUORUM_THRESHOLD_BPS `{}`: expected integer between {DEFAULT_BFT_QUORUM_BPS} and 10000",
                    v.trim()
                ))
            })?;
            if !(DEFAULT_BFT_QUORUM_BPS..=10_000).contains(&bps) {
                return Err(EvechainError::Validation(format!(
                    "EVECHAIN_QUORUM_THRESHOLD_BPS `{bps}` must be between {DEFAULT_BFT_QUORUM_BPS} and 10000"
                )));
            }
            self.quorum_threshold_bps = bps;
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_ENABLE_PUBLIC_API", "NETWORK_ENABLE_PUBLIC_API"]) {
            self.enable_public_api = parse_strict_bool(&v, "EVECHAIN_ENABLE_PUBLIC_API")?;
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_ENABLE_P2P", "NETWORK_ENABLE_P2P"]) {
            self.enable_p2p = parse_strict_bool(&v, "EVECHAIN_ENABLE_P2P")?;
        }

        let mut explicit_node_kind: Option<NodeKind> = None;
        if let Ok(v) = env_var_any(&["EVECHAIN_NODE_KIND", "NETWORK_NODE_KIND"]) {
            let kind = match v.trim().to_ascii_uppercase().as_str() {
                "SIGNER" | "SIGNER_NODE" | "SIGNERNODE" => NodeKind::SignerNode,
                "BOOTSTRAP" | "BOOTSTRAP_SEED" | "BOOTSTRAPSEED" | "BOOTSTRAP_NODE" => {
                    NodeKind::BootstrapSeed
                }
                "FULL" | "FULL_NODE" | "FULLNODE" | "GATEWAY" | "GATEWAY_NODE" => {
                    NodeKind::FullNode
                }
                "LIGHT" | "LIGHT_PARTICIPANT" | "LIGHTPARTICIPANT" | "OBSERVER"
                | "OBSERVER_NODE" => NodeKind::LightParticipant,
                other => {
                    return Err(EvechainError::Validation(format!(
                        "invalid EVECHAIN_NODE_KIND `{other}`"
                    )));
                }
            };
            self.node_kind = kind;
            if kind == NodeKind::SignerNode {
                self.enable_signer = true;
            }
            explicit_node_kind = Some(kind);
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_ENABLE_SIGNER", "NETWORK_ENABLE_SIGNER"]) {
            let enabled = parse_strict_bool(&v, "EVECHAIN_ENABLE_SIGNER")?;
            if let Some(kind) = explicit_node_kind {
                if enabled && kind != NodeKind::SignerNode {
                    return Err(EvechainError::Validation(format!(
                        "conflicting env configuration: EVECHAIN_ENABLE_SIGNER=true conflicts with EVECHAIN_NODE_KIND={:?}",
                        kind
                    )));
                }
                if !enabled && kind == NodeKind::SignerNode {
                    return Err(EvechainError::Validation(
                        "conflicting env configuration: EVECHAIN_ENABLE_SIGNER=false conflicts with EVECHAIN_NODE_KIND=SIGNER_NODE".to_string(),
                    ));
                }
            } else if enabled {
                self.node_kind = NodeKind::SignerNode;
            } else if self.node_kind == NodeKind::SignerNode {
                self.node_kind = NodeKind::FullNode;
            }
            self.enable_signer = enabled;
        }
        if let Ok(v) = env_var_any(&[
            "EVECHAIN_ALLOW_BOOTSTRAP_ATLAS",
            "NETWORK_ALLOW_BOOTSTRAP_ATLAS",
        ]) {
            self.allow_bootstrap_atlas =
                Some(parse_strict_bool(&v, "EVECHAIN_ALLOW_BOOTSTRAP_ATLAS")?);
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_WEB4_ENABLED", "NETWORK_WEB4_ENABLED"]) {
            self.web4_enabled = Some(parse_strict_bool(&v, "EVECHAIN_WEB4_ENABLED")?);
        }
        if let Ok(v) = env_var_any(&[
            "EVECHAIN_KEY_PASSPHRASE_FILE",
            "NETWORK_KEY_PASSPHRASE_FILE",
        ]) {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return Err(EvechainError::Validation(
                    "EVECHAIN_KEY_PASSPHRASE_FILE cannot be empty when set".to_string(),
                ));
            }
            self.key_passphrase_file = Some(PathBuf::from(trimmed));
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_DRAIN_POLICY", "NETWORK_DRAIN_POLICY"]) {
            let dp = serde_json::from_str::<DrainPolicy>(&v).map_err(|e| {
                EvechainError::Validation(format!("invalid EVECHAIN_DRAIN_POLICY JSON: {e}"))
            })?;
            dp.validate()?;
            self.drain_policy = dp;
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_ALLOW_LOCAL_P2P", "NETWORK_ALLOW_LOCAL_P2P"]) {
            self.allow_local_p2p = parse_strict_bool(&v, "EVECHAIN_ALLOW_LOCAL_P2P")?;
        }
        if let Ok(v) = env_var_any(&["EVECHAIN_TLS_CONFIGURATION", "NETWORK_TLS_CONFIGURATION"]) {
            let tls = serde_json::from_str::<TlsConfig>(&v).map_err(|e| {
                EvechainError::Validation(format!("invalid EVECHAIN_TLS_CONFIGURATION JSON: {e}"))
            })?;
            self.tls = tls;
        }
        Ok(())
    }

    pub fn resolve_key_passphrase(&self) -> VResult<Option<zeroize::Zeroizing<String>>> {
        if let Some(path) = &self.key_passphrase_file {
            crate::identity::enforce_strict_key_file_permissions(path)?;
            let raw = zeroize::Zeroizing::new(std::fs::read_to_string(path).map_err(|e| {
                EvechainError::Storage(format!("read key passphrase file {:?} failed: {e}", path))
            })?);
            let trimmed = raw.trim().to_string();
            if !trimmed.is_empty() {
                return Ok(Some(zeroize::Zeroizing::new(trimmed)));
            }
        }
        if !self.key_passphrase_env.trim().is_empty() {
            if let Ok(val) = std::env::var(self.key_passphrase_env.trim()) {
                if !val.is_empty() {
                    return Ok(Some(zeroize::Zeroizing::new(val)));
                }
            }
        }
        if let Ok(val) = env_var_any(&["EVECHAIN_KEY_PASSPHRASE", "NETWORK_KEY_PASSPHRASE"]) {
            if !val.is_empty() {
                return Ok(Some(zeroize::Zeroizing::new(val)));
            }
        }
        Ok(None)
    }

    pub fn validate(&self) -> VResult<()> {
        if self.network_id.trim().is_empty() {
            return Err(EvechainError::Validation(
                "EVECHAIN_ID cannot be empty".to_string(),
            ));
        }
        if self.network_name.trim().is_empty() {
            return Err(EvechainError::Validation(
                "network_name cannot be empty".to_string(),
            ));
        }
        if self.node_name.trim().is_empty() {
            return Err(EvechainError::Validation(
                "node_name cannot be empty".to_string(),
            ));
        }
        if self.protocol_version != PROTOCOL_VERSION {
            return Err(EvechainError::ProfileMismatch(format!(
                "unsupported protocol version `{}`; expected `{PROTOCOL_VERSION}`",
                self.protocol_version
            )));
        }
        if self.quorum_threshold_bps < DEFAULT_BFT_QUORUM_BPS || self.quorum_threshold_bps > 10_000
        {
            return Err(EvechainError::Validation(format!(
                "quorum_threshold_bps `{}` must be between {DEFAULT_BFT_QUORUM_BPS} and 10000",
                self.quorum_threshold_bps
            )));
        }
        validate_discovery_mode(&self.discovery_mode)?;

        if self.enable_relay_server {
            return Err(EvechainError::Validation(
                "enable_relay_server=true is not supported by this node binary; deploy a dedicated libp2p relay service instead"
                    .to_string(),
            ));
        }
        if self.discovery_mode == "none" && !self.bootstrap_peers.is_empty() {
            return Err(EvechainError::Validation(
                "discovery_mode=none cannot be combined with bootstrap_peers; use bootstrap, kademlia, or hybrid"
                    .to_string(),
            ));
        }
        if !self.enable_p2p && !self.advertised_addresses.is_empty() {
            return Err(EvechainError::Validation(
                "advertised_addresses require enable_p2p=true".to_string(),
            ));
        }

        if self.enable_signer && self.node_kind != NodeKind::SignerNode {
            return Err(EvechainError::Validation(format!(
                "enable_signer=true conflicts with node_kind `{:?}`",
                self.node_kind
            )));
        }
        if !self.enable_signer && self.node_kind == NodeKind::SignerNode {
            return Err(EvechainError::Validation(
                "node_kind=SIGNER_NODE requires enable_signer=true".to_string(),
            ));
        }

        if self.enable_p2p {
            if self.p2p_listen_addresses.is_empty() {
                return Err(EvechainError::Validation(
                    "enable_p2p=true requires at least one p2p_listen_addresses entry".to_string(),
                ));
            }
            for addr in &self.p2p_listen_addresses {
                validate_multiaddr(addr, "p2p_listen_addresses")?;
            }
            for addr in &self.advertised_addresses {
                validate_multiaddr(addr, "advertised_addresses")?;
            }
            for addr in &self.bootstrap_peers {
                validate_multiaddr(addr, "bootstrap_peers")?;
            }
        }

        let parsed_api_bind = if self.enable_public_api {
            let sock = self.public_api_bind.parse::<SocketAddr>().map_err(|e| {
                EvechainError::Validation(format!(
                    "invalid public_api_bind `{}`: {e}",
                    self.public_api_bind
                ))
            })?;
            let api_url = self.public_api_url.trim();
            if !api_url.starts_with("http://") && !api_url.starts_with("https://") {
                return Err(EvechainError::Validation(format!(
                    "invalid public_api_url `{api_url}`: must begin with http:// or https://"
                )));
            }
            Some(sock)
        } else {
            None
        };

        self.tls.validate()?;
        self.drain_policy.validate()?;

        if !self.genesis_signers.is_empty() {
            validate_signer_set(&self.genesis_signers)?;
        }

        if self.profile == NetworkProfile::Live {
            if self.allow_plaintext_key_fallback {
                return Err(EvechainError::Authorization(
                    "allow_plaintext_key_fallback is forbidden in LIVE profile".to_string(),
                ));
            }
            if self.allow_bootstrap_atlas == Some(true) {
                return Err(EvechainError::Authorization(
                    "allow_bootstrap_atlas=true is forbidden in LIVE profile".to_string(),
                ));
            }
            if self.network_id.to_ascii_lowercase().contains("sandbox") {
                return Err(EvechainError::ProfileMismatch(
                    "LIVE profile cannot use a sandbox network_id".to_string(),
                ));
            }
            if let Some(sock) = parsed_api_bind {
                if !sock.ip().is_loopback()
                    && !self.tls.enabled
                    && !self.tls.terminated_by_reverse_proxy
                {
                    return Err(EvechainError::Authorization(format!(
                        "LIVE public_api_bind `{}` exposes plaintext HTTP/WS on non-loopback interface without tls.enabled=true or tls.terminated_by_reverse_proxy=true",
                        self.public_api_bind
                    )));
                }
                let url_lower = self.public_api_url.trim().to_ascii_lowercase();
                if url_lower.starts_with("http://")
                    && !url_lower.starts_with("http://127.0.0.1")
                    && !url_lower.starts_with("http://localhost")
                    && !url_lower.starts_with("http://[::1]")
                {
                    return Err(EvechainError::Authorization(format!(
                        "LIVE public_api_url `{}` must use https:// for non-loopback endpoints",
                        self.public_api_url
                    )));
                }
            }
        }
        Ok(())
    }

    /// Ensures the local node configuration does not contradict the authoritative GenesisConfig.
    pub fn validate_against_genesis(&self, genesis: &GenesisConfig) -> VResult<()> {
        self.validate()?;
        genesis.validate()?;
        if self.profile == NetworkProfile::Live {
            genesis.validate_live_safety()?;
        }

        if self.network_id != genesis.network_id {
            return Err(EvechainError::ProfileMismatch(format!(
                "config network_id `{}` conflicts with genesis network_id `{}`",
                self.network_id, genesis.network_id
            )));
        }
        if self.network_name != genesis.network_name {
            return Err(EvechainError::ProfileMismatch(format!(
                "config network_name `{}` conflicts with genesis network_name `{}`",
                self.network_name, genesis.network_name
            )));
        }
        if self.profile != genesis.profile {
            return Err(EvechainError::ProfileMismatch(format!(
                "config profile `{:?}` conflicts with genesis profile `{:?}`",
                self.profile, genesis.profile
            )));
        }
        // The local runtime must be this binary's compiled protocol version
        // (checked by validate()). Genesis may intentionally be older after
        // an on-ledger protocol activation; the binary must still support it
        // so it can replay the immutable pre-activation history.
        if !is_protocol_version_supported(&genesis.protocol_version) {
            return Err(EvechainError::ProfileMismatch(format!(
                "genesis protocol_version `{}` is not supported by runtime `{}`",
                genesis.protocol_version, PROTOCOL_VERSION
            )));
        }
        if self.quorum_threshold_bps != genesis.consensus_parameters.quorum_threshold_bps {
            return Err(EvechainError::ProfileMismatch(format!(
                "config quorum_threshold_bps `{}` conflicts with genesis consensus_parameters.quorum_threshold_bps `{}`",
                self.quorum_threshold_bps, genesis.consensus_parameters.quorum_threshold_bps
            )));
        }
        if !self.genesis_signers.is_empty() && self.genesis_signers != genesis.initial_signers {
            return Err(EvechainError::ProfileMismatch(
                "config genesis_signers list conflicts with genesis initial_signers".to_string(),
            ));
        }
        if self.drain_policy != DrainPolicy::unconfigured()
            && self.drain_policy != genesis.drain_policy
        {
            return Err(EvechainError::ProfileMismatch(
                "config drain_policy conflicts with genesis drain_policy".to_string(),
            ));
        }
        if self.profile == NetworkProfile::Live && genesis.allow_bootstrap_atlas {
            return Err(EvechainError::Authorization(
                "genesis.allow_bootstrap_atlas is forbidden in LIVE profile".to_string(),
            ));
        }
        if let Some(local_allow) = self.allow_bootstrap_atlas {
            if local_allow != genesis.allow_bootstrap_atlas {
                return Err(EvechainError::ProfileMismatch(format!(
                    "config allow_bootstrap_atlas `{local_allow}` conflicts with genesis allow_bootstrap_atlas `{}`",
                    genesis.allow_bootstrap_atlas
                )));
            }
        }
        if let Some(local_web4) = self.web4_enabled {
            if local_web4 != genesis.web4_enabled {
                return Err(EvechainError::ProfileMismatch(format!(
                    "config EVECHAIN_WEB4_ENABLED `{local_web4}` conflicts with genesis web4_enabled `{}`",
                    genesis.web4_enabled
                )));
            }
        }
        Ok(())
    }
}

fn validate_discovery_mode(mode: &str) -> VResult<()> {
    match mode {
        "hybrid" | "kademlia" | "bootstrap" | "none" => Ok(()),
        "mdns" => Err(EvechainError::Validation(
            "discovery_mode=mdns is not compiled into this release; use bootstrap, kademlia, hybrid, or none"
                .to_string(),
        )),
        other => Err(EvechainError::Validation(format!(
            "invalid discovery_mode `{other}`; expected hybrid, kademlia, bootstrap, or none"
        ))),
    }
}

fn validate_multiaddr(raw: &str, field: &str) -> VResult<()> {
    raw.trim().parse::<Multiaddr>().map(|_| ()).map_err(|e| {
        EvechainError::Validation(format!("invalid multiaddr `{raw}` in {field}: {e}"))
    })
}

fn split_csv(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_strict_bool(raw: &str, var_name: &str) -> VResult<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        other => Err(EvechainError::Validation(format!(
            "invalid boolean `{other}` for {var_name}; expected true/false/1/0/yes/no/on/off"
        ))),
    }
}

fn is_non_public_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    let is_cgnat = octets[0] == 100 && (octets[1] & 0xc0) == 64;
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || is_cgnat
}

fn is_non_public_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_non_public_ipv4(v4);
    }
    let seg0 = ip.segments()[0];
    let is_unique_local = (seg0 & 0xfe00) == 0xfc00;
    let is_unicast_link_local = (seg0 & 0xffc0) == 0xfe80;
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || is_unique_local
        || is_unicast_link_local
}

pub fn validate_peer_dial_multiaddr(
    ma: &Multiaddr,
    profile: NetworkProfile,
    allow_local_p2p: bool,
) -> VResult<()> {
    let permit_local = profile == NetworkProfile::Sandbox || allow_local_p2p;
    let mut has_host_proto = false;

    for proto in ma.iter() {
        match proto {
            Protocol::Ip4(ip) => {
                has_host_proto = true;
                if !permit_local && is_non_public_ipv4(ip) {
                    return Err(EvechainError::Authorization(format!(
                        "refusing non-public IPv4 peer multiaddr `{ma}` under {:?} profile without EVECHAIN_ALLOW_LOCAL_P2P=true",
                        profile
                    )));
                }
            }
            Protocol::Ip6(ip) => {
                has_host_proto = true;
                if !permit_local && is_non_public_ipv6(ip) {
                    return Err(EvechainError::Authorization(format!(
                        "refusing non-public IPv6 peer multiaddr `{ma}` under {:?} profile without EVECHAIN_ALLOW_LOCAL_P2P=true",
                        profile
                    )));
                }
            }
            Protocol::Dns(host)
            | Protocol::Dns4(host)
            | Protocol::Dns6(host)
            | Protocol::Dnsaddr(host) => {
                has_host_proto = true;
                let lower = host.trim().to_ascii_lowercase();
                if lower.is_empty() {
                    return Err(EvechainError::Validation(
                        "peer multiaddr DNS host cannot be empty".to_string(),
                    ));
                }
                if let Ok(parsed_ip) = lower.parse::<IpAddr>() {
                    let blocked = match parsed_ip {
                        IpAddr::V4(v4) => is_non_public_ipv4(v4),
                        IpAddr::V6(v6) => is_non_public_ipv6(v6),
                    };
                    if !permit_local && blocked {
                        return Err(EvechainError::Authorization(format!(
                            "refusing non-public IP DNS target `{ma}` under {:?} profile",
                            profile
                        )));
                    }
                }
                if !permit_local
                    && (lower == "localhost"
                        || lower.ends_with(".localhost")
                        || lower.ends_with(".local")
                        || lower.ends_with(".internal"))
                {
                    return Err(EvechainError::Authorization(format!(
                        "refusing local/internal DNS peer multiaddr `{ma}` under {:?} profile without EVECHAIN_ALLOW_LOCAL_P2P=true",
                        profile
                    )));
                }
            }
            _ => {}
        }
    }

    if !has_host_proto {
        return Err(EvechainError::Validation(format!(
            "peer multiaddr `{ma}` must contain an /ip4, /ip6, or /dns* network address component"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod operational_config_tests {
    use super::{validate_discovery_mode, NodeConfig};

    #[test]
    fn discovery_modes_are_explicitly_supported_or_rejected() {
        for mode in ["hybrid", "kademlia", "bootstrap", "none"] {
            assert!(validate_discovery_mode(mode).is_ok(), "{mode}");
        }
        assert!(validate_discovery_mode("mdns")
            .unwrap_err()
            .to_string()
            .contains("not compiled"));
        assert!(validate_discovery_mode("unknown").is_err());
    }

    #[test]
    fn unsupported_relay_server_mode_fails_fast() {
        let config = NodeConfig {
            enable_relay_server: true,
            ..NodeConfig::default()
        };
        assert!(config
            .validate()
            .unwrap_err()
            .to_string()
            .contains("not supported"));
    }

    #[test]
    fn none_discovery_rejects_ignored_bootstrap_peers() {
        let config = NodeConfig {
            discovery_mode: "none".to_string(),
            bootstrap_peers: vec!["/ip4/127.0.0.1/tcp/9000".to_string()],
            ..NodeConfig::default()
        };
        assert!(config
            .validate()
            .unwrap_err()
            .to_string()
            .contains("cannot be combined"));
    }
}
