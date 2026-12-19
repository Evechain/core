use clap::{Parser, Subcommand};
use evechain_api::{serve_api, ApiServerConfig};
use evechain_core::state::GenesisConfig;
use evechain_node::{
    enforce_strict_key_file_permissions, migrate_plaintext_key_to_encrypted, rotate_encrypted_key,
    start_node_runtime, NodeConfig, NodeIdentity, NodeIdentityLoadOptions, ShutdownSignal,
};
use evechain_types::{DrainPolicy, EvechainError, NetworkProfile};
use std::path::PathBuf;
use std::sync::Arc;
use tracing_subscriber::EnvFilter;
use zeroize::Zeroizing;

#[derive(Parser)]
#[command(name = "evechain-node", about = "Evechain P2P + Consensus Node")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    #[arg(long, env = "EVECHAIN_CONFIG_FILE")]
    config: Option<PathBuf>,

    #[arg(long, env = "EVECHAIN_GENESIS_FILE")]
    genesis_file: Option<PathBuf>,

    #[arg(long, env = "EVECHAIN_NETWORK_MANIFEST_FILE")]
    network_manifest_file: Option<PathBuf>,

    #[arg(long, env = "EVECHAIN_ID")]
    network_id: Option<String>,

    #[arg(long, env = "EVECHAIN_STORAGE_PATH")]
    storage_path: Option<PathBuf>,

    #[arg(long, env = "EVECHAIN_PUBLIC_API_BIND")]
    api_bind: Option<String>,

    #[arg(long, env = "EVECHAIN_KEY_PASSPHRASE")]
    key_passphrase: Option<String>,

    #[arg(long, env = "EVECHAIN_KEY_PASSPHRASE_FILE")]
    key_passphrase_file: Option<PathBuf>,
}

#[derive(Subcommand, Clone)]
enum Commands {
    /// Initialize encrypted node and optional signer keys and output redacted public metadata JSON
    InitKey {
        #[arg(long)]
        node_key: PathBuf,
        #[arg(long)]
        signer_key: Option<PathBuf>,
        #[arg(long)]
        signer_id: Option<String>,
        /// Public operator identifier recorded by the shared genesis assembler.
        #[arg(long)]
        operator_id: Option<String>,
        /// Consensus voting weight to publish in operator metadata.
        #[arg(long, default_value_t = 100)]
        weight: u64,
        #[arg(long, default_value_t = false)]
        signer: bool,
        #[arg(long, default_value = "sandbox")]
        profile: String,
    },
    /// Offline migration converting a legacy plaintext key file into an encrypted envelope
    MigrateKey {
        #[arg(long)]
        legacy_key: PathBuf,
        #[arg(long)]
        dest_key: PathBuf,
        #[arg(long)]
        role: Option<String>,
        #[arg(long)]
        backup_path: Option<PathBuf>,
        #[arg(long, default_value_t = false)]
        remove_legacy_source: bool,
    },
    /// Rotate an encrypted key envelope and record versioned rotation history
    RotateKey {
        #[arg(long)]
        key_path: PathBuf,
        #[arg(long, env = "EVECHAIN_KEY_PASSPHRASE")]
        current_passphrase: String,
        #[arg(long, env = "EVECHAIN_NEW_KEY_PASSPHRASE")]
        new_passphrase: String,
        #[arg(long, default_value = "scheduled_rotation")]
        reason: String,
    },
    /// Assemble one shared BETA/LIVE genesis from independent operators' public metadata
    AssembleGenesis {
        #[arg(long, default_value = "BETA")]
        profile: String,
        #[arg(long)]
        network_id: String,
        #[arg(long, default_value = "Evechain Beta")]
        network_name: String,
        #[arg(long)]
        operator_metadata_dir: PathBuf,
        /// Fully configured, operator-approved transfer drain policy JSON.
        #[arg(long)]
        drain_policy_file: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    /// Create the unsigned first or next signed discovery manifest from a verified genesis.
    CreateManifest {
        #[arg(long)]
        genesis_file: PathBuf,
        #[arg(long)]
        rpc_endpoints_file: PathBuf,
        #[arg(long)]
        bootstrap_peers_file: Option<PathBuf>,
        #[arg(long, default_value_t = 1)]
        sequence: u64,
        #[arg(long)]
        previous_manifest_hash: Option<String>,
        #[arg(long, default_value_t = 86400)]
        validity_seconds: u64,
        #[arg(long)]
        output: PathBuf,
    },
    /// Add this operator's signature to a shared network manifest (offline)
    SignManifest {
        #[arg(long)]
        manifest_file: PathBuf,
        #[arg(long)]
        genesis_file: PathBuf,
        #[arg(long)]
        signer_key: PathBuf,
        #[arg(long)]
        signer_id: String,
    },
    /// Verify a newly assembled shared Beta genesis and its initial signer set.
    VerifyGenesis {
        #[arg(long)]
        genesis_file: PathBuf,
    },
    /// Verify a signed network manifest against its canonical genesis file.
    VerifyManifest {
        #[arg(long)]
        manifest_file: PathBuf,
        #[arg(long)]
        genesis_file: PathBuf,
    },
    /// Run the node runtime and optional public HTTP/WebSocket API
    Run,
}

fn read_passphrase(
    inline: Option<String>,
    file: Option<PathBuf>,
) -> Result<Option<Zeroizing<String>>, Box<dyn std::error::Error + Send + Sync>> {
    if let Some(p) = inline {
        if !p.is_empty() {
            return Ok(Some(Zeroizing::new(p)));
        }
    }
    if let Some(path) = file {
        enforce_strict_key_file_permissions(&path)?;
        let raw = Zeroizing::new(std::fs::read_to_string(&path)?);
        let trimmed = raw.trim().to_string();
        if !trimmed.is_empty() {
            return Ok(Some(Zeroizing::new(trimmed)));
        }
    }
    Ok(None)
}

fn cli_error<E>(error: E) -> Box<dyn std::error::Error + Send + Sync>
where
    E: std::error::Error + Send + Sync + 'static,
{
    Box::new(error)
}

fn validate_beta_runtime_trust(
    configured_profile: NetworkProfile,
    genesis_profile: Option<NetworkProfile>,
    has_explicit_genesis: bool,
    has_manifest: bool,
) -> Result<(), EvechainError> {
    let beta_runtime =
        configured_profile == NetworkProfile::Beta || genesis_profile == Some(NetworkProfile::Beta);
    if beta_runtime && !has_explicit_genesis {
        return Err(EvechainError::Validation(
            "BETA runtime requires the explicit canonical genesis file and a quorum-signed NetworkManifest v2".into(),
        ));
    }
    if beta_runtime && !has_manifest {
        return Err(EvechainError::Authorization(
            "BETA runtime cannot start without EVECHAIN_NETWORK_MANIFEST_FILE; unsigned bootstrap configuration is not trusted".into(),
        ));
    }
    Ok(())
}

fn select_manifest_bootstrap_peers(
    configured_peers: &[String],
    signed_peers: &[String],
) -> Result<Vec<String>, EvechainError> {
    if signed_peers.len() < 2 {
        return Err(EvechainError::Validation(
            "quorum-signed network manifest must provide at least two bootstrap peers".into(),
        ));
    }
    if !configured_peers.is_empty() && configured_peers != signed_peers {
        return Err(EvechainError::Authorization(
            "unsigned bootstrap_peers configuration conflicts with the quorum-signed NetworkManifest; the manifest is the only trusted source".into(),
        ));
    }
    Ok(signed_peers.to_vec())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let mut cli = Cli::parse();
    let passphrase = read_passphrase(cli.key_passphrase.take(), cli.key_passphrase_file.clone())?;

    if let Some(Commands::InitKey {
        node_key,
        signer_key,
        signer_id,
        operator_id,
        weight,
        signer,
        profile,
    }) = cli.command.clone()
    {
        let parsed_profile = NetworkProfile::parse(&profile).ok_or_else(|| {
            EvechainError::Validation(format!("invalid network profile `{profile}`"))
        })?;
        let opts = NodeIdentityLoadOptions {
            profile: parsed_profile,
            passphrase,
            kdf_params: None,
            allow_plaintext_key_fallback: false,
            external_node_signer: None,
            external_signer_provider: None,
            transport_key_path: None,
        };
        let id = NodeIdentity::load_or_create_secure(
            &node_key,
            signer_key.as_deref(),
            signer_id.as_deref(),
            signer,
            &opts,
        )?;
        if weight == 0 {
            return Err(cli_error(EvechainError::Validation(
                "--weight must be a positive integer".to_string(),
            )));
        }
        if signer && operator_id.is_none() {
            return Err(cli_error(EvechainError::Validation(
                "signer identity provisioning requires --operator-id; shared genesis assembly requires an operator-signed public metadata record".to_string(),
            )));
        }
        if let Some(operator) = operator_id.as_deref() {
            if operator.trim().is_empty()
                || operator.len() > 128
                || operator.chars().any(char::is_control)
            {
                return Err(cli_error(EvechainError::Validation(
                    "operator_id must be 1-128 printable characters".to_string(),
                )));
            }
        }
        let operator_signature = if let Some(operator) = operator_id.as_deref() {
            let signer_id = id.signer_id.as_deref().ok_or_else(|| {
                EvechainError::Validation(
                    "operator-signed metadata requires an enabled signer identity".to_string(),
                )
            })?;
            let signer_public_key_hex = id
                .signer_metadata
                .as_ref()
                .map(|metadata| metadata.public_key_hex.as_str())
                .ok_or_else(|| {
                    EvechainError::Validation("signer public metadata is unavailable".to_string())
                })?;
            let payload = serde_json::json!({
                "domain": "evechain/operator-metadata/v1",
                "public_metadata_version": 1,
                "operator_id": operator,
                "node_id": id.node_id,
                "peer_id": id.libp2p_peer_id.to_string(),
                "signer_id": signer_id,
                "node_public_key_hex": id.node_metadata.public_key_hex.to_ascii_lowercase(),
                "signer_public_key_hex": signer_public_key_hex.to_ascii_lowercase(),
                "weight": weight
            });
            let bytes = evechain_types::canonical_json_bytes(&payload)?;
            Some(id.node_signer.sign(&bytes)?)
        } else {
            None
        };
        let out = serde_json::json!({
            "public_metadata_version": 1,
            "operator_id": operator_id,
            "weight": weight,
            "operator_signature": operator_signature,
            "node_id": id.node_id,
            "node_metadata": id.node_metadata,
            "peer_id": id.libp2p_peer_id.to_string(),
            "signer_id": id.signer_id,
            "signer_metadata": id.signer_metadata,
            "storage_security_mode": id.storage_security_mode,
        });
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }

    if let Some(Commands::AssembleGenesis {
        profile,
        network_id,
        network_name,
        operator_metadata_dir,
        drain_policy_file,
        output,
    }) = cli.command.clone()
    {
        let parsed_profile = NetworkProfile::parse(&profile).ok_or_else(|| {
            EvechainError::Validation(format!("invalid network profile `{profile}`"))
        })?;
        let drain_policy: DrainPolicy =
            serde_json::from_slice(&std::fs::read(&drain_policy_file)?)?;
        let commitment = evechain_node::assemble_genesis_from_operator_metadata(
            parsed_profile,
            &network_id,
            &network_name,
            &operator_metadata_dir,
            drain_policy,
            &output,
        )?;
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "profile": parsed_profile.as_str(),
                "network_id": network_id,
                "genesis_commitment": commitment,
                "genesis_file": output,
            }))?
        );
        return Ok(());
    }

    if let Some(Commands::CreateManifest {
        genesis_file,
        rpc_endpoints_file,
        bootstrap_peers_file,
        sequence,
        previous_manifest_hash,
        validity_seconds,
        output,
    }) = cli.command.clone()
    {
        let genesis: GenesisConfig = serde_json::from_slice(&std::fs::read(&genesis_file)?)?;
        genesis.validate()?;
        let rpc_endpoints: Vec<evechain_types::NetworkRpcEndpoint> =
            serde_json::from_slice(&std::fs::read(&rpc_endpoints_file)?)?;
        let bootstrap_peers: Vec<String> = match bootstrap_peers_file {
            Some(path) => serde_json::from_slice(&std::fs::read(path)?)?,
            None => Vec::new(),
        };
        if sequence == 0 || validity_seconds == 0 || validity_seconds > 31 * 24 * 60 * 60 {
            return Err(cli_error(EvechainError::Validation(
                "manifest sequence must be positive and validity must be 1 second to 31 days"
                    .to_string(),
            )));
        }
        if (sequence == 1 && previous_manifest_hash.is_some())
            || (sequence > 1
                && previous_manifest_hash
                    .as_deref()
                    .map(|hash| hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()))
                    != Some(false))
        {
            return Err(cli_error(EvechainError::Validation(
                "sequence 1 requires no predecessor; later sequences require a 64-character previous manifest hash".to_string(),
            )));
        }
        let issued_at_ms = evechain_types::now_ms();
        let expires_at_ms = issued_at_ms
            .checked_add(validity_seconds.saturating_mul(1000))
            .ok_or_else(|| {
                EvechainError::Validation("manifest expiry timestamp overflow".to_string())
            })?;
        let manifest = evechain_types::NetworkManifest {
            manifest_version: 2,
            profile: genesis.profile,
            network_id: genesis.network_id.clone(),
            genesis_commitment: genesis.commitment_hash()?,
            protocol_version: genesis.protocol_version.clone(),
            signer_epoch: genesis.genesis_epoch,
            signer_set_hash: evechain_types::compute_signer_set_hash(&genesis.initial_signers)?,
            quorum_threshold_bps: genesis.consensus_parameters.quorum_threshold_bps,
            sequence,
            previous_manifest_hash,
            issued_at_ms,
            expires_at_ms,
            rpc_endpoints,
            bootstrap_peers,
            signatures: Vec::new(),
        };
        manifest.validate_for_signing(&genesis.initial_signers, issued_at_ms)?;
        let bytes = serde_json::to_vec_pretty(&manifest)?;
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output)
            .map_err(|error| {
                EvechainError::Storage(format!(
                    "create unsigned manifest without overwriting existing file: {}",
                    error
                ))
            })?;
        file.write_all(&bytes)?;
        file.write_all(b"\n")?;
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "profile": genesis.profile.as_str(),
                "network_id": genesis.network_id,
                "genesis_commitment": manifest.genesis_commitment,
                "manifest_file": output,
                "sequence": manifest.sequence,
                "expires_at_ms": manifest.expires_at_ms,
                "rpc_providers": manifest.rpc_endpoints.len(),
                "status": "UNSIGNED"
            }))?
        );
        return Ok(());
    }

    if let Some(Commands::SignManifest {
        manifest_file,
        genesis_file,
        signer_key,
        signer_id,
    }) = cli.command.clone()
    {
        let pass = passphrase.ok_or_else(|| {
            EvechainError::Authorization("manifest signing requires --key-passphrase-file".into())
        })?;
        let envelope: evechain_types::EncryptedKeyEnvelope =
            serde_json::from_slice(&std::fs::read(&signer_key)?)?;
        let protected =
            evechain_types::ProtectedSigningKey::from_envelope(&envelope, pass.as_str())?;
        let key = protected.to_keypair_material_in_memory();
        let genesis: GenesisConfig = serde_json::from_slice(&std::fs::read(&genesis_file)?)?;
        genesis.validate()?;
        let mut manifest: evechain_types::NetworkManifest =
            serde_json::from_slice(&std::fs::read(&manifest_file)?)?;
        let genesis_commitment = genesis.commitment_hash()?;
        let signer_set_hash = evechain_types::compute_signer_set_hash(&genesis.initial_signers)?;
        if manifest.profile != genesis.profile
            || manifest.network_id != genesis.network_id
            || manifest.genesis_commitment != genesis_commitment
            || manifest.protocol_version != genesis.protocol_version
            || manifest.signer_epoch != genesis.genesis_epoch
            || manifest.signer_set_hash != signer_set_hash
            || manifest.quorum_threshold_bps != genesis.consensus_parameters.quorum_threshold_bps
        {
            return Err(cli_error(EvechainError::ProfileMismatch(
                "manifest identity, genesis commitment, epoch or signer-set hash does not match the supplied genesis".to_string(),
            )));
        }
        if (manifest.sequence == 1 && manifest.previous_manifest_hash.is_some())
            || (manifest.sequence > 1
                && manifest
                    .previous_manifest_hash
                    .as_deref()
                    .map(|h| h.len() != 64 || !h.bytes().all(|b| b.is_ascii_hexdigit()))
                    != Some(false))
        {
            return Err(cli_error(EvechainError::Validation(
                "manifest sequence and previous_manifest_hash linkage are inconsistent".to_string(),
            )));
        }
        manifest.sign(&signer_id, &key, &genesis.initial_signers)?;
        let bytes = serde_json::to_vec_pretty(&manifest)?;
        let temporary = manifest_file.with_extension("json.tmp");
        std::fs::write(&temporary, bytes)?;
        std::fs::rename(&temporary, &manifest_file)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "manifest_file": manifest_file,
                "signer_id": signer_id,
                "manifest_hash": manifest.manifest_hash()?,
                "signature_count": manifest.signatures.len(),
            }))?
        );
        return Ok(());
    }

    if let Some(Commands::VerifyGenesis { genesis_file }) = cli.command.clone() {
        let genesis: GenesisConfig = serde_json::from_slice(&std::fs::read(&genesis_file)?)?;
        genesis.validate()?;
        if genesis.profile != NetworkProfile::Beta {
            return Err(cli_error(EvechainError::ProfileMismatch(
                "this ceremony verifier accepts shared BETA genesis only".into(),
            )));
        }
        let active: Vec<_> = genesis
            .initial_signers
            .iter()
            .filter(|signer| signer.active)
            .collect();
        if active.len() < 4 {
            return Err(cli_error(EvechainError::Consensus(
                "shared BETA genesis requires at least four active initial signers".into(),
            )));
        }
        let mut node_ids = std::collections::BTreeSet::new();
        let total_weight = active.iter().try_fold(0u64, |sum, signer| {
            sum.checked_add(signer.weight)
                .ok_or_else(|| EvechainError::Consensus("genesis signer weight overflow".into()))
        })?;
        for signer in &active {
            if !node_ids.insert(signer.node_id.as_str()) {
                return Err(cli_error(EvechainError::Consensus(
                    "shared BETA genesis reuses a node identity across signers".into(),
                )));
            }
            if (signer.weight as u128) * 3 > total_weight as u128 {
                return Err(cli_error(EvechainError::Consensus(
                    "shared BETA genesis assigns more than one-third voting weight to one signer"
                        .into(),
                )));
            }
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "valid": true,
                "profile": genesis.profile.as_str(),
                "network_id": genesis.network_id,
                "genesis_commitment": genesis.commitment_hash()?,
                "signer_set_hash": evechain_types::compute_signer_set_hash(&genesis.initial_signers)?,
                "initial_signers": genesis.initial_signers.len(),
                "active_signers": active.len(),
                "quorum_threshold_bps": genesis.consensus_parameters.quorum_threshold_bps,
                "genesis_file": genesis_file
            }))?
        );
        return Ok(());
    }

    if let Some(Commands::VerifyManifest {
        manifest_file,
        genesis_file,
    }) = cli.command.clone()
    {
        let genesis: GenesisConfig = serde_json::from_slice(&std::fs::read(&genesis_file)?)?;
        genesis.validate()?;
        let manifest: evechain_types::NetworkManifest =
            serde_json::from_slice(&std::fs::read(&manifest_file)?)?;
        if manifest.quorum_threshold_bps != genesis.consensus_parameters.quorum_threshold_bps {
            return Err(cli_error(EvechainError::Consensus(
                "manifest quorum threshold does not match canonical genesis consensus parameters"
                    .into(),
            )));
        }
        manifest.verify(evechain_types::NetworkManifestVerification {
            expected_profile: genesis.profile,
            expected_network_id: &genesis.network_id,
            expected_genesis_commitment: &genesis.commitment_hash()?,
            expected_protocol_version: &genesis.protocol_version,
            expected_signer_epoch: genesis.genesis_epoch,
            trusted_signers: &genesis.initial_signers,
            now_ms: evechain_types::now_ms(),
        })?;
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "valid": true,
                "profile": genesis.profile.as_str(),
                "network_id": genesis.network_id,
                "genesis_commitment": genesis.commitment_hash()?,
                "manifest_hash": manifest.manifest_hash()?,
                "sequence": manifest.sequence,
                "quorum_threshold_bps": manifest.quorum_threshold_bps,
                "valid_signatures": manifest.signatures.len(),
                "rpc_provider_count": manifest.rpc_endpoints.len(),
                "bootstrap_peer_count": manifest.bootstrap_peers.len()
            }))?
        );
        return Ok(());
    }

    if let Some(Commands::MigrateKey {
        legacy_key,
        dest_key,
        role,
        backup_path,
        remove_legacy_source,
    }) = cli.command.clone()
    {
        let pass = passphrase.ok_or_else(|| {
            EvechainError::Authorization(
                "offline key migration requires --key-passphrase-file or passphrase env"
                    .to_string(),
            )
        })?;
        let meta = migrate_plaintext_key_to_encrypted(
            &legacy_key,
            &dest_key,
            role.as_deref(),
            &pass,
            None,
            backup_path.as_deref(),
            remove_legacy_source,
            evechain_types::now_ms(),
        )?;
        println!("{}", serde_json::to_string_pretty(&meta)?);
        return Ok(());
    }

    if let Some(Commands::RotateKey {
        key_path,
        current_passphrase,
        new_passphrase,
        reason,
    }) = cli.command.clone()
    {
        let current_z = Zeroizing::new(current_passphrase);
        let new_z = Zeroizing::new(new_passphrase);
        let (_, meta) = rotate_encrypted_key(
            &key_path,
            current_z.as_str(),
            new_z.as_str(),
            None,
            &reason,
            evechain_types::now_ms(),
        )?;
        println!("{}", serde_json::to_string_pretty(&meta)?);
        return Ok(());
    }

    let mut cfg = if let Some(path) = &cli.config {
        NodeConfig::from_toml_file(path)?
    } else {
        let mut c = NodeConfig::default();
        c.apply_env_overrides()?;
        c
    };

    if let Some(nid) = cli.network_id {
        if nid.trim().is_empty() {
            return Err(cli_error(EvechainError::Validation(
                "--network-id cannot be empty".to_string(),
            )));
        }
        cfg.network_id = nid;
    }
    if let Some(sp) = cli.storage_path {
        cfg.storage_path = sp;
    }
    if let Some(bind) = cli.api_bind {
        cfg.public_api_bind = bind;
    }
    if cli.key_passphrase_file.is_some() {
        cfg.key_passphrase_file = cli.key_passphrase_file;
    }
    if cli.network_manifest_file.is_some() {
        cfg.network_manifest_file = cli.network_manifest_file;
    }

    let explicit_genesis: Option<GenesisConfig> =
        if let Some(gpath) = cli.genesis_file.as_ref().or(cfg.genesis_file.as_ref()) {
            let raw = std::fs::read_to_string(gpath)?;
            Some(serde_json::from_str(&raw)?)
        } else {
            None
        };

    validate_beta_runtime_trust(
        cfg.profile,
        explicit_genesis.as_ref().map(|genesis| genesis.profile),
        explicit_genesis.is_some(),
        cfg.network_manifest_file.is_some(),
    )
    .map_err(cli_error)?;

    if let Some(manifest_path) = cfg.network_manifest_file.as_ref() {
        let genesis = explicit_genesis.as_ref().ok_or_else(|| {
            EvechainError::Validation(
                "authenticated manifest bootstrap requires EVECHAIN_GENESIS_FILE".to_string(),
            )
        })?;
        let manifest: evechain_types::NetworkManifest =
            serde_json::from_slice(&std::fs::read(manifest_path)?)?;
        if manifest.quorum_threshold_bps != genesis.consensus_parameters.quorum_threshold_bps {
            return Err(cli_error(EvechainError::Consensus(
                "network manifest quorum threshold differs from the loaded genesis".into(),
            )));
        }
        manifest.verify(evechain_types::NetworkManifestVerification {
            expected_profile: genesis.profile,
            expected_network_id: &genesis.network_id,
            expected_genesis_commitment: &genesis.commitment_hash()?,
            expected_protocol_version: &genesis.protocol_version,
            expected_signer_epoch: genesis.genesis_epoch,
            trusted_signers: &genesis.initial_signers,
            now_ms: evechain_types::now_ms(),
        })?;
        cfg.bootstrap_peers =
            select_manifest_bootstrap_peers(&cfg.bootstrap_peers, &manifest.bootstrap_peers)
                .map_err(cli_error)?;
    }

    let shutdown = ShutdownSignal::new();

    // Unix service managers and container runtimes send SIGTERM; interactive
    // terminals send SIGINT. Register both signals before starting node tasks
    // so startup cannot race signal-handler installation.
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};

        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut terminate = signal(SignalKind::terminate())?;
        let shutdown_clone = shutdown.clone();

        tokio::spawn(async move {
            tokio::select! {
                _ = interrupt.recv() => {
                    tracing::info!("received SIGINT; requesting graceful shutdown");
                }
                _ = terminate.recv() => {
                    tracing::info!("received SIGTERM; requesting graceful shutdown");
                }
            }
            shutdown_clone.trigger();
        });
    }

    #[cfg(not(unix))]
    {
        let shutdown_clone = shutdown.clone();
        tokio::spawn(async move {
            match tokio::signal::ctrl_c().await {
                Ok(()) => shutdown_clone.trigger(),
                Err(error) => tracing::error!(%error, "failed to receive console shutdown signal"),
            }
        });
    }

    let (handle, node_task) =
        start_node_runtime(cfg.clone(), explicit_genesis, shutdown.clone()).await?;

    let api_task = if cfg.enable_public_api {
        let api_cfg = ApiServerConfig {
            bind_addr: cfg.public_api_bind.clone(),
            max_body_bytes: 32 * 1024 * 1024,
            rate_limit_per_min: 3000,
            network_profile: Some(format!("{:?}", cfg.profile).to_ascii_uppercase()),
            tls_enabled: cfg.tls.enabled,
            tls_cert_path: (!cfg.tls.cert_path.is_empty())
                .then(|| PathBuf::from(&cfg.tls.cert_path)),
            tls_key_path: (!cfg.tls.key_path.is_empty()).then(|| PathBuf::from(&cfg.tls.key_path)),
        };
        let backend: Arc<dyn evechain_api::NetworkNodeBackend> = Arc::new(handle);
        Some(tokio::spawn(
            async move { serve_api(backend, api_cfg).await },
        ))
    } else {
        None
    };

    let mut node_task = node_task;
    if let Some(mut api_task) = api_task {
        tokio::select! {
            node_result = &mut node_task => {
                shutdown.trigger();
                api_task.abort();
                node_result??;
            }
            api_result = &mut api_task => {
                shutdown.trigger();
                match api_result {
                    Ok(Ok(())) => {
                        let _ = node_task.await;
                        return Err(cli_error(std::io::Error::other(
                            "API server exited unexpectedly",
                        )));
                    }
                    Ok(Err(error)) => {
                        let _ = node_task.await;
                        return Err(error);
                    }
                    Err(join_error) => {
                        let _ = node_task.await;
                        return Err(cli_error(join_error));
                    }
                }
            }
        }
    } else {
        node_task.await??;
    }
    Ok(())
}

#[cfg(test)]
mod beta_manifest_startup_tests {
    use super::{select_manifest_bootstrap_peers, validate_beta_runtime_trust};
    use evechain_types::NetworkProfile;

    #[test]
    fn beta_runtime_requires_explicit_genesis_and_signed_manifest() {
        assert!(validate_beta_runtime_trust(NetworkProfile::Beta, None, false, false).is_err());
        assert!(validate_beta_runtime_trust(
            NetworkProfile::Beta,
            Some(NetworkProfile::Beta),
            true,
            false
        )
        .is_err());
        assert!(validate_beta_runtime_trust(
            NetworkProfile::Sandbox,
            Some(NetworkProfile::Beta),
            true,
            true
        )
        .is_ok());
        assert!(validate_beta_runtime_trust(
            NetworkProfile::Sandbox,
            Some(NetworkProfile::Sandbox),
            true,
            false
        )
        .is_ok());
    }

    #[test]
    fn signed_manifest_is_the_only_beta_bootstrap_peer_source() {
        let signed = vec![
            "/dns4/seed-a.evechain.net/tcp/9000/p2p/QmYwAPJzv5CZsnAzt8auVTLV7E4g6C3zG5C7P4uR7JX9f1"
                .to_string(),
            "/dns4/seed-b.evechain.net/tcp/9000/p2p/QmYwAPJzv5CZsnAzt8auVTLV7E4g6C3zG5C7P4uR7JX9f2"
                .to_string(),
        ];
        assert_eq!(
            select_manifest_bootstrap_peers(&[], &signed).unwrap(),
            signed
        );
        assert!(select_manifest_bootstrap_peers(
            &["/ip4/1.1.1.1/tcp/9000/p2p/QmYwAPJzv5CZsnAzt8auVTLV7E4g6C3zG5C7P4uR7JX9f3".into()],
            &signed
        )
        .is_err());
        assert!(select_manifest_bootstrap_peers(&[], &signed[..1]).is_err());
    }
}
