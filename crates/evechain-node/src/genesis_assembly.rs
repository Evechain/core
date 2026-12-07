use evechain_core::state::GenesisConfig;
use evechain_types::{derive_node_id, validate_signer_set, ConsensusSigner, EvechainError, NetworkProfile, PROTOCOL_VERSION};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn required_string<'a>(value: &'a Value, path: &str) -> Result<&'a str, EvechainError> {
    path.split('.').try_fold(value, |current, key| current.get(key))
        .and_then(Value::as_str).filter(|s| !s.trim().is_empty())
        .ok_or_else(|| EvechainError::Validation(format!("operator metadata is missing {path}")))
}

fn contains_secret_material(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(key, child)| {
            let k = key.to_ascii_lowercase();
            k.contains("private") || k.contains("secret") || k.contains("passphrase")
                || k.contains("ciphertext") || contains_secret_material(child)
        }),
        Value::Array(items) => items.iter().any(contains_secret_material),
        _ => false,
    }
}

/// Assemble a shared genesis using only public metadata independently generated
/// by operators. No private key material is accepted or needed by this tool.
pub fn assemble_genesis_from_operator_metadata(
    profile: NetworkProfile,
    network_id: &str,
    network_name: &str,
    metadata_dir: &Path,
    output: &Path,
) -> Result<String, EvechainError> {
    if !matches!(profile, NetworkProfile::Beta | NetworkProfile::Live) {
        return Err(EvechainError::Validation("shared genesis assembly accepts only BETA or LIVE".into()));
    }
    if network_id.trim().is_empty() || network_name.trim().is_empty() {
        return Err(EvechainError::Validation("network ID and name are required".into()));
    }
    let mut files = fs::read_dir(metadata_dir)
        .map_err(|e| EvechainError::Storage(format!("read operator metadata directory: {e}")))?
        .filter_map(Result::ok).map(|e| e.path())
        .filter(|p| p.extension().and_then(|v| v.to_str()) == Some("json"))
        .collect::<Vec<_>>();
    files.sort();
    if files.len() < 4 {
        return Err(EvechainError::Consensus(format!("shared BETA/LIVE genesis requires at least four operator metadata files; found {}", files.len())));
    }

    let mut signers = Vec::with_capacity(files.len());
    let mut peer_ids = BTreeSet::new();\n    let mut node_ids = BTreeSet::new();
    for path in files {
        let raw = fs::read_to_string(&path).map_err(|e| EvechainError::Storage(format!("read {:?}: {e}", path)))?;
        let metadata: Value = serde_json::from_str(&raw).map_err(|e| EvechainError::Validation(format!("invalid JSON in {:?}: {e}", path)))?;
        if contains_secret_material(&metadata) {
            return Err(EvechainError::Authorization(format!("{} contains secret/private key material; provide only redacted public metadata", path.display())));
        }
        let node_id = required_string(&metadata, "node_id")?;
        let peer_id = required_string(&metadata, "peer_id")?;
        let signer_id = required_string(&metadata, "signer_id")?;
        let node_pk = required_string(&metadata, "node_metadata.public_key_hex")?;
        let signer_pk = required_string(&metadata, "signer_metadata.public_key_hex")?;
        if derive_node_id(node_pk) != node_id {
            return Err(EvechainError::Authorization(format!("node ID does not match node public key in {}", path.display())));
        }
        if !node_ids.insert(node_id.to_string()) {\n            return Err(EvechainError::Consensus(format!("duplicate node ID {node_id}")));\n        }\n        if !peer_ids.insert(peer_id.to_string()) {
            return Err(EvechainError::Consensus(format!("duplicate libp2p peer ID {peer_id}")));
        }
        let weight = metadata.get("weight").and_then(Value::as_u64).unwrap_or(100);
        signers.push(ConsensusSigner {
            signer_id: signer_id.to_string(),
            node_id: node_id.to_string(),
            signer_pubkey_hex: signer_pk.to_string(),
            weight,
            active: true,
            joined_epoch: 1,
        });
    }
    validate_signer_set(&signers)?;
    let mut genesis = GenesisConfig::for_profile(profile, network_id, network_name, signers);
    genesis.genesis_timestamp_ms = evechain_types::now_ms();
    genesis.allow_bootstrap_atlas = false;
    genesis.protocol_version = PROTOCOL_VERSION.to_string();
    genesis.validate()?;
    if profile == NetworkProfile::Live {
        genesis.validate_live_safety()?;
    }
    let commitment = genesis.commitment_hash()?;
    let bytes = serde_json::to_vec_pretty(&genesis)
        .map_err(|e| EvechainError::Serialization(format!("serialize genesis: {e}")))?;
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(output)
        .map_err(|e| EvechainError::Storage(format!("create genesis output without overwriting existing file: {e}")))?;
    use std::io::Write;
    file.write_all(&bytes).map_err(|e| EvechainError::Storage(format!("write genesis: {e}")))?;
    file.write_all(b"\n").map_err(|e| EvechainError::Storage(format!("finish genesis: {e}")))?;
    Ok(commitment)
}
