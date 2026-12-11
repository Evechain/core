use evechain_core::state::GenesisConfig;
use evechain_types::{
    derive_node_id, validate_signer_set, ConsensusSigner, DrainPolicy, EvechainError,
    NetworkProfile, TransferScope, PROTOCOL_VERSION,
};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn required_string<'a>(value: &'a Value, path: &str) -> Result<&'a str, EvechainError> {
    path.split('.')
        .try_fold(value, |current, key| current.get(key))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| EvechainError::Validation(format!("operator metadata is missing {path}")))
}

fn contains_secret_material(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(key, child)| {
            let k = key.to_ascii_lowercase();
            k.contains("private")
                || k.contains("secret")
                || k.contains("passphrase")
                || k.contains("ciphertext")
                || contains_secret_material(child)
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
    drain_policy: DrainPolicy,
    output: &Path,
) -> Result<String, EvechainError> {
    if !matches!(profile, NetworkProfile::Beta | NetworkProfile::Live) {
        return Err(EvechainError::Validation(
            "shared genesis assembly accepts only BETA or LIVE".into(),
        ));
    }
    if network_id.trim().is_empty() || network_name.trim().is_empty() {
        return Err(EvechainError::Validation(
            "network ID and name are required".into(),
        ));
    }
    for scope in [
        TransferScope::SameWallet,
        TransferScope::DifferentWalletsSameRegion,
        TransferScope::DifferentRegionsSameSpace,
        TransferScope::DifferentSpaces,
    ] {
        drain_policy.rate_for_scope(scope)?;
    }
    let mut files = fs::read_dir(metadata_dir)
        .map_err(|e| EvechainError::Storage(format!("read operator metadata directory: {e}")))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|v| v.to_str()) == Some("json"))
        .collect::<Vec<_>>();
    files.sort();
    if files.len() < 4 {
        return Err(EvechainError::Consensus(format!(
            "shared BETA/LIVE genesis requires at least four operator metadata files; found {}",
            files.len()
        )));
    }

    let mut signers = Vec::with_capacity(files.len());
    let mut peer_ids = BTreeSet::new();
    let mut node_ids = BTreeSet::new();
    let mut operator_ids = BTreeSet::new();
    let mut signer_ids = BTreeSet::new();
    let mut operator_records = Vec::with_capacity(files.len());
    for path in files {
        let raw = fs::read_to_string(&path)
            .map_err(|e| EvechainError::Storage(format!("read {:?}: {e}", path)))?;
        let metadata: Value = serde_json::from_str(&raw)
            .map_err(|e| EvechainError::Validation(format!("invalid JSON in {:?}: {e}", path)))?;
        if contains_secret_material(&metadata) {
            return Err(EvechainError::Authorization(format!(
                "{} contains secret/private key material; provide only redacted public metadata",
                path.display()
            )));
        }
        if metadata
            .get("public_metadata_version")
            .and_then(Value::as_u64)
            != Some(1)
        {
            return Err(EvechainError::Validation(format!(
                "{} has an unsupported or missing public_metadata_version (expected 1)",
                path.display()
            )));
        }
        let operator_id = required_string(&metadata, "operator_id")?;
        if operator_id.len() > 128
            || operator_id.trim() != operator_id
            || operator_id.chars().any(char::is_control)
        {
            return Err(EvechainError::Validation(format!(
                "operator_id in {} must be at most 128 printable characters",
                path.display()
            )));
        }
        if !operator_ids.insert(operator_id.to_string()) {
            return Err(EvechainError::Consensus(format!(
                "duplicate operator_id {}; each initial signer must be controlled by a distinct operator",
                operator_id
            )));
        }
        let node_id = required_string(&metadata, "node_id")?;
        let peer_id = required_string(&metadata, "peer_id")?;
        let signer_id = required_string(&metadata, "signer_id")?;
        if !signer_ids.insert(signer_id.to_string()) {
            return Err(EvechainError::Consensus(format!(
                "duplicate signer_id {}",
                signer_id
            )));
        }
        peer_id.parse::<libp2p::PeerId>().map_err(|e| {
            EvechainError::Validation(format!(
                "invalid libp2p peer ID in {}: {}",
                path.display(),
                e
            ))
        })?;
        let node_pk = required_string(&metadata, "node_metadata.public_key_hex")?;
        let signer_pk = required_string(&metadata, "signer_metadata.public_key_hex")?;
        let operator_signature = required_string(&metadata, "operator_signature")?;
        let weight = match metadata.get("weight") {
            Some(value) => value.as_u64().filter(|weight| *weight > 0).ok_or_else(|| {
                EvechainError::Validation(format!(
                    "weight in {} must be a positive unsigned integer",
                    path.display()
                ))
            })?,
            None => {
                return Err(EvechainError::Validation(format!(
                    "weight is missing from operator metadata in {}",
                    path.display()
                )))
            }
        };
        let operator_payload = serde_json::json!({
            "domain": "evechain/operator-metadata/v1",
            "public_metadata_version": 1,
            "operator_id": operator_id,
            "node_id": node_id,
            "peer_id": peer_id,
            "signer_id": signer_id,
            "node_public_key_hex": node_pk.to_ascii_lowercase(),
            "signer_public_key_hex": signer_pk.to_ascii_lowercase(),
            "weight": weight
        });
        let operator_payload_bytes = evechain_types::canonical_json_bytes(&operator_payload)?;
        evechain_types::verify_ed25519(node_pk, &operator_payload_bytes, operator_signature)
            .map_err(|e| {
                EvechainError::Authorization(format!(
                    "operator metadata signature is invalid in {}: {}",
                    path.display(),
                    e
                ))
            })?;
        let node_public_key_bytes = hex::decode(node_pk).map_err(|e| {
            EvechainError::Validation(format!(
                "invalid node public key in {}: {}",
                path.display(),
                e
            ))
        })?;
        if node_public_key_bytes.len() != 32 {
            return Err(EvechainError::Validation(format!(
                "node public key in {} must be 32 bytes",
                path.display()
            )));
        }
        let mut node_key_protobuf = vec![0x08, 0x01, 0x12, 0x20];
        node_key_protobuf.extend_from_slice(&node_public_key_bytes);
        let node_public_key = libp2p::identity::PublicKey::try_decode_protobuf(&node_key_protobuf)
            .map_err(|e| {
                EvechainError::Validation(format!(
                    "invalid node transport public key in {}: {}",
                    path.display(),
                    e
                ))
            })?;
        let derived_peer_id = libp2p::PeerId::from_public_key(&node_public_key).to_string();
        if derived_peer_id != peer_id {
            return Err(EvechainError::Authorization(format!(
                "peer ID does not match the node's authenticated Ed25519 identity in {}",
                path.display()
            )));
        }
        if derive_node_id(node_pk) != node_id {
            return Err(EvechainError::Authorization(format!(
                "node ID does not match node public key in {}",
                path.display()
            )));
        }
        if !node_ids.insert(node_id.to_string()) {
            return Err(EvechainError::Consensus(format!(
                "duplicate node ID {node_id}"
            )));
        }
        if !peer_ids.insert(peer_id.to_string()) {
            return Err(EvechainError::Consensus(format!(
                "duplicate libp2p peer ID {peer_id}"
            )));
        }
        signers.push(ConsensusSigner {
            signer_id: signer_id.to_string(),
            node_id: node_id.to_string(),
            signer_pubkey_hex: signer_pk.to_string(),
            weight,
            active: true,
            joined_epoch: 1,
        });
        operator_records.push(serde_json::json!({
            "operator_id": operator_id,
            "signer_id": signer_id,
            "node_id": node_id,
            "peer_id": peer_id,
            "node_public_key_hex": node_pk,
            "signer_public_key_hex": signer_pk,
            "operator_signature": operator_signature,
            "weight": weight
        }));
    }
    validate_signer_set(&signers)?;
    let mut genesis = GenesisConfig::for_profile(profile, network_id, network_name, signers)
        .with_drain_policy(drain_policy);
    genesis.genesis_timestamp_ms = evechain_types::now_ms();
    genesis.allow_bootstrap_atlas = false;
    genesis.protocol_version = PROTOCOL_VERSION.to_string();
    genesis.validate()?;
    if profile == NetworkProfile::Live {
        genesis.validate_live_safety()?;
    }
    let commitment = genesis.commitment_hash()?;
    let operators_output = output.with_file_name(format!(
        "{}.operators.json",
        output
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("genesis")
    ));
    if output.exists() || operators_output.exists() {
        return Err(EvechainError::Storage(
            "genesis or operator-set output already exists; refusing to overwrite a published network identity".into()
        ));
    }
    let bytes = serde_json::to_vec_pretty(&genesis)
        .map_err(|e| EvechainError::Serialization(format!("serialize genesis: {e}")))?;
    let operators = serde_json::json!({
        "format_version": 1,
        "profile": profile.as_str(),
        "network_id": network_id,
        "genesis_commitment": commitment,
        "operators": operator_records
    });
    let operators_bytes = serde_json::to_vec_pretty(&operators)
        .map_err(|e| EvechainError::Serialization(format!("serialize operator set: {e}")))?;
    use std::io::Write;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|e| {
            EvechainError::Storage(format!(
                "create genesis output without overwriting existing file: {e}"
            ))
        })?;
    file.write_all(&bytes)
        .map_err(|e| EvechainError::Storage(format!("write genesis: {e}")))?;
    file.write_all(b"\n")
        .map_err(|e| EvechainError::Storage(format!("finish genesis: {e}")))?;
    let mut operator_file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&operators_output)
        .map_err(|e| {
            EvechainError::Storage(format!(
                "create public operator-set output without overwriting: {e}"
            ))
        })?;
    operator_file
        .write_all(&operators_bytes)
        .map_err(|e| EvechainError::Storage(format!("write public operator set: {e}")))?;
    operator_file
        .write_all(b"\n")
        .map_err(|e| EvechainError::Storage(format!("finish public operator set: {e}")))?;
    Ok(commitment)
}

#[cfg(test)]
mod tests {
    use super::*;
    use evechain_types::{canonical_json_bytes, KeypairMaterial, ScopeDrainRate};

    fn metadata(operator_id: &str) -> Value {
        let node_key = KeypairMaterial::generate("node");
        let signer_key = KeypairMaterial::generate("signer");
        let node_id = derive_node_id(&node_key.public_key_hex);
        let mut protobuf = vec![0x08, 0x01, 0x12, 0x20];
        protobuf.extend_from_slice(&hex::decode(&node_key.public_key_hex).unwrap());
        let public_key = libp2p::identity::PublicKey::try_decode_protobuf(&protobuf).unwrap();
        let peer_id = libp2p::PeerId::from_public_key(&public_key).to_string();
        let signer_id = format!("signer-{}", &signer_key.public_key_hex[..12]);
        let payload = serde_json::json!({
            "domain": "evechain/operator-metadata/v1",
            "public_metadata_version": 1,
            "operator_id": operator_id,
            "node_id": node_id,
            "peer_id": peer_id,
            "signer_id": signer_id,
            "node_public_key_hex": node_key.public_key_hex.to_ascii_lowercase(),
            "signer_public_key_hex": signer_key.public_key_hex.to_ascii_lowercase(),
            "weight": 100
        });
        let signature = node_key
            .sign(&canonical_json_bytes(&payload).unwrap())
            .unwrap();
        serde_json::json!({
            "public_metadata_version": 1,
            "operator_id": operator_id,
            "weight": 100,
            "operator_signature": signature,
            "node_id": node_id,
            "node_metadata": {"public_key_hex": node_key.public_key_hex},
            "peer_id": peer_id,
            "signer_id": signer_id,
            "signer_metadata": {"public_key_hex": signer_key.public_key_hex},
            "storage_security_mode": "encrypted"
        })
    }

    fn configured_drain_policy() -> DrainPolicy {
        DrainPolicy::new(
            ScopeDrainRate::ConfiguredBps(0),
            ScopeDrainRate::ConfiguredBps(10),
            ScopeDrainRate::ConfiguredBps(20),
            ScopeDrainRate::ConfiguredBps(30),
        )
        .expect("test drain policy is valid")
    }

    fn temp_root(label: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "evechain-genesis-assembly-{}-{}-{}",
            label,
            std::process::id(),
            evechain_types::now_ms()
        ))
    }

    #[test]
    fn assembles_shared_beta_genesis_from_four_signed_operator_records() {
        let root = temp_root("valid");
        let metadata_dir = root.join("operators");
        std::fs::create_dir_all(&metadata_dir).unwrap();
        for index in 0..4 {
            let value = metadata(&format!("operator-{index}"));
            std::fs::write(
                metadata_dir.join(format!("operator-{index}.json")),
                serde_json::to_vec_pretty(&value).unwrap(),
            )
            .unwrap();
        }

        let output = root.join("genesis.json");
        let commitment = assemble_genesis_from_operator_metadata(
            NetworkProfile::Beta,
            "evechain-beta-assembly-test",
            "Evechain Beta",
            &metadata_dir,
            configured_drain_policy(),
            &output,
        )
        .unwrap();
        let genesis: GenesisConfig =
            serde_json::from_slice(&std::fs::read(&output).unwrap()).unwrap();
        assert_eq!(genesis.profile, NetworkProfile::Beta);
        assert_eq!(genesis.network_id, "evechain-beta-assembly-test");
        assert_eq!(genesis.commitment_hash().unwrap(), commitment);
        assert_eq!(genesis.initial_signers.len(), 4);
        assert_eq!(
            genesis.drain_policy.same_wallet,
            ScopeDrainRate::ConfiguredBps(0)
        );
        assert_eq!(
            genesis.drain_policy.different_wallets_same_region,
            ScopeDrainRate::ConfiguredBps(10)
        );
        assert_eq!(
            genesis.drain_policy.different_regions_same_space,
            ScopeDrainRate::ConfiguredBps(20)
        );
        assert_eq!(
            genesis.drain_policy.different_spaces,
            ScopeDrainRate::ConfiguredBps(30)
        );
        assert!(output.with_file_name("genesis.operators.json").exists());

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_unconfigured_drain_policy_before_writing_genesis() {
        let root = temp_root("unconfigured-policy");
        let metadata_dir = root.join("operators");
        std::fs::create_dir_all(&metadata_dir).unwrap();
        for index in 0..4 {
            let value = metadata(&format!("operator-{index}"));
            std::fs::write(
                metadata_dir.join(format!("operator-{index}.json")),
                serde_json::to_vec_pretty(&value).unwrap(),
            )
            .unwrap();
        }

        let output = root.join("genesis.json");
        let result = assemble_genesis_from_operator_metadata(
            NetworkProfile::Beta,
            "evechain-beta-unconfigured-policy-test",
            "Evechain Beta",
            &metadata_dir,
            DrainPolicy::unconfigured(),
            &output,
        );
        assert!(result.is_err());
        assert!(!output.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_duplicate_operator_identity_and_tampered_weight() {
        let root = temp_root("reject");
        let metadata_dir = root.join("operators");
        std::fs::create_dir_all(&metadata_dir).unwrap();

        let first = metadata("operator-duplicate");
        let second = metadata("operator-duplicate");
        let third = metadata("operator-3");
        let fourth = metadata("operator-4");
        for (index, value) in [first, second, third, fourth].into_iter().enumerate() {
            std::fs::write(
                metadata_dir.join(format!("operator-{index}.json")),
                serde_json::to_vec_pretty(&value).unwrap(),
            )
            .unwrap();
        }
        let duplicate_output = root.join("duplicate-genesis.json");
        assert!(assemble_genesis_from_operator_metadata(
            NetworkProfile::Beta,
            "evechain-beta-duplicate-test",
            "Evechain Beta",
            &metadata_dir,
            configured_drain_policy(),
            &duplicate_output,
        )
        .is_err());

        let mut tampered = metadata("operator-tamper");
        tampered["weight"] = serde_json::Value::from(200u64);
        std::fs::write(
            metadata_dir.join("operator-0.json"),
            serde_json::to_vec_pretty(&tampered).unwrap(),
        )
        .unwrap();
        let tampered_output = root.join("tampered-genesis.json");
        assert!(assemble_genesis_from_operator_metadata(
            NetworkProfile::Beta,
            "evechain-beta-tampered-test",
            "Evechain Beta",
            &metadata_dir,
            configured_drain_policy(),
            &tampered_output,
        )
        .is_err());

        std::fs::remove_dir_all(root).unwrap();
    }
}
