use evechain_types::{
    ConsensusSigner, EvechainError, NetworkManifest, NetworkManifestVerification, NetworkProfile,
    VResult,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct NetworkDiscoveryOptions {
    pub profile: NetworkProfile,
    pub network_id: String,
    pub genesis_commitment: String,
    pub protocol_version: String,
    pub signer_epoch: u64,
    pub signer_set_hash: String,
    pub quorum_threshold_bps: u16,
    pub manifest_sequence: u64,
    pub previous_manifest_hash: Option<String>,
    pub trusted_signers: Vec<ConsensusSigner>,
    pub manifest_urls: Vec<String>,
    pub allowed_rpc_hosts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifiedRpcProvider {
    pub url: String,
    pub operator_id: String,
    pub node_id: String,
    pub peer_id: String,
    pub height: u64,
    pub state_root: String,
}

#[derive(Debug, Clone)]
pub struct DiscoveredNetwork {
    pub manifest: NetworkManifest,
    pub manifest_hash: String,
    pub base_url: String,
    pub providers: Vec<VerifiedRpcProvider>,
}

fn discovery_error(message: impl Into<String>) -> EvechainError {
    EvechainError::Validation(message.into())
}

fn validate_https_url(raw: &str, allow: Option<&BTreeSet<String>>) -> VResult<reqwest::Url> {
    let parsed =
        reqwest::Url::parse(raw).map_err(|_| discovery_error("invalid network discovery URL"))?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(discovery_error(
            "discovery URLs must use HTTPS without credentials, query or fragment",
        ));
    }
    let host = parsed
        .host_str()
        .unwrap_or_default()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return Err(discovery_error(
            "local hostnames are not allowed for public discovery",
        ));
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        let blocked = match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_multicast()
                    || v4 == std::net::Ipv4Addr::BROADCAST
                    || v4.is_documentation()
            }
            IpAddr::V6(v6) => {
                let first = v6.segments()[0];
                v6.is_loopback()
                    || v6.is_unspecified()
                    || v6.is_multicast()
                    || (first & 0xfe00) == 0xfc00
                    || (first & 0xffc0) == 0xfe80
            }
        };
        if blocked {
            return Err(discovery_error(
                "private, reserved or non-global IP endpoints are forbidden",
            ));
        }
    }
    if let Some(allowed) = allow {
        if !allowed.contains(&host) {
            return Err(discovery_error(format!(
                "RPC host {host} is not in the independent allow-list"
            )));
        }
    }
    Ok(parsed)
}

async fn discovery_get_json(client: &reqwest::Client, url: &str) -> VResult<Value> {
    let response = client
        .get(url)
        .header("Accept", "application/json")
        .header("Cache-Control", "no-store")
        .send()
        .await
        .map_err(|e| EvechainError::Storage(format!("network discovery request failed: {e}")))?
        .error_for_status()
        .map_err(|e| {
            EvechainError::Storage(format!(
                "network discovery endpoint returned an HTTP error: {e}"
            ))
        })?;
    let bytes = response.bytes().await.map_err(|e| {
        EvechainError::Storage(format!("read network discovery response failed: {e}"))
    })?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err(discovery_error("network discovery response exceeds 2 MiB"));
    }
    serde_json::from_slice(&bytes)
        .map_err(|e| discovery_error(format!("invalid JSON from network discovery: {e}")))
}

/// Resolve a genesis-pinned network identity to a quorum-signed manifest and live RPC pool.
pub async fn discover_network(options: &NetworkDiscoveryOptions) -> VResult<DiscoveredNetwork> {
    if options.manifest_urls.is_empty() {
        return Err(discovery_error(
            "at least one signed manifest mirror URL is required",
        ));
    }
    if options.quorum_threshold_bps < 6667 || options.quorum_threshold_bps > 10000 {
        return Err(discovery_error(
            "pinned genesis quorum threshold is invalid",
        ));
    }
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| EvechainError::Storage(format!("create discovery HTTP client failed: {e}")))?;

    let mut selected: Option<NetworkManifest> = None;
    let mut selected_hash = String::new();
    for mirror in &options.manifest_urls {
        validate_https_url(mirror, None)?;
        let value = match discovery_get_json(&http, mirror).await {
            Ok(value) => value,
            Err(_) => continue,
        };
        let manifest: NetworkManifest = match serde_json::from_value(value) {
            Ok(manifest) => manifest,
            Err(_) => continue,
        };
        if manifest.quorum_threshold_bps != options.quorum_threshold_bps
            || manifest.sequence != options.manifest_sequence
            || manifest.previous_manifest_hash != options.previous_manifest_hash
        {
            continue;
        }
        if manifest
            .verify(NetworkManifestVerification {
                expected_profile: options.profile,
                expected_network_id: &options.network_id,
                expected_genesis_commitment: &options.genesis_commitment,
                expected_protocol_version: &options.protocol_version,
                expected_signer_epoch: options.signer_epoch,
                trusted_signers: &options.trusted_signers,
                now_ms: evechain_types::now_ms(),
            })
            .is_err()
        {
            continue;
        }
        let digest = manifest.manifest_hash()?;
        if !selected_hash.is_empty() && digest != selected_hash {
            return Err(discovery_error(
                "manifest mirrors disagree on the pinned signed document",
            ));
        }
        selected_hash = digest;
        selected = Some(manifest);
    }
    let manifest = selected
        .ok_or_else(|| discovery_error("no manifest mirror returned a valid signed manifest"))?;

    let allowed: BTreeSet<String> = options
        .allowed_rpc_hosts
        .iter()
        .map(|host| host.trim_end_matches('.').to_ascii_lowercase())
        .collect();
    if allowed.is_empty() {
        return Err(discovery_error(
            "an explicit allow-list of approved RPC hostnames is required",
        ));
    }
    let mut providers = Vec::new();
    let mut roots_at_height: BTreeMap<u64, String> = BTreeMap::new();
    for endpoint in &manifest.rpc_endpoints {
        let parsed = match validate_https_url(&endpoint.url, Some(&allowed)) {
            Ok(url) => url,
            Err(_) => continue,
        };
        if !matches!(parsed.path(), "" | "/") {
            continue;
        }
        let base = parsed.as_str().trim_end_matches('/').to_string();
        let info = match discovery_get_json(&http, &format!("{base}/v1/network/info")).await {
            Ok(v) => v,
            Err(_) => continue,
        };
        let status = match discovery_get_json(&http, &format!("{base}/v1/network/status")).await {
            Ok(v) => v,
            Err(_) => continue,
        };
        let consensus =
            match discovery_get_json(&http, &format!("{base}/v1/consensus/status")).await {
                Ok(v) => v,
                Err(_) => continue,
            };
        let records = [&info, &status, &consensus];
        if records.iter().any(|record| {
            record
                .get("profile")
                .and_then(Value::as_str)
                .unwrap_or("")
            !record
                .get("profile")
                .and_then(Value::as_str)
                .unwrap_or("")
                .eq_ignore_ascii_case(options.profile.as_str())

                || record.get("network_id").and_then(Value::as_str)
                    != Some(options.network_id.as_str())
                || record.get("genesis_commitment").and_then(Value::as_str)
                    != Some(options.genesis_commitment.as_str())
                || record.get("protocol_version").and_then(Value::as_str)
                    != Some(options.protocol_version.as_str())
        }) {
            continue;
        }
        if info.get("node_id").and_then(Value::as_str) != Some(endpoint.node_id.as_str())
            || info.get("peer_id").and_then(Value::as_str) != Some(endpoint.peer_id.as_str())
            || info.get("quorum_threshold_bps").and_then(Value::as_u64)
                != Some(options.quorum_threshold_bps as u64)
            || consensus.get("epoch").and_then(Value::as_u64) != Some(options.signer_epoch)
            || consensus.get("signer_set_hash").and_then(Value::as_str)
                != Some(manifest.signer_set_hash.as_str())
        {
            continue;
        }
        let height = match status.get("height").and_then(Value::as_u64) {
            Some(v) => v,
            None => continue,
        };
        let state_root = match status.get("state_root").and_then(Value::as_str) {
            Some(v) if v.len() == 64 => v.to_ascii_lowercase(),
            _ => continue,
        };
        if let Some(prior) = roots_at_height.get(&height) {
            if prior != &state_root {
                return Err(discovery_error(format!(
                    "verified RPC providers disagree on state root at height {height}"
                )));
            }
        } else {
            roots_at_height.insert(height, state_root.clone());
        }
        providers.push(VerifiedRpcProvider {
            url: base,
            operator_id: endpoint.operator_id.clone(),
            node_id: endpoint.node_id.clone(),
            peer_id: endpoint.peer_id.clone(),
            height,
            state_root,
        });
    }
    if providers.len() < 2 {
        return Err(discovery_error(
            "fewer than two manifest-approved RPC providers passed live verification",
        ));
    }
    providers.sort_by_key(|provider| std::cmp::Reverse(provider.height));
    Ok(DiscoveredNetwork {
        manifest,
        manifest_hash: selected_hash,
        base_url: providers[0].url.clone(),
        providers,
    })
}
