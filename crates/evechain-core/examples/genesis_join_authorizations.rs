use std::env;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use evechain_core::identity::SignedScopeAuthorization;
use evechain_core::state::GenesisConfig;
use evechain_types::{
    EncryptedKeyEnvelope, NetworkProfile, ParticipationLevel, ProtectedSigningKey,
};

fn invalid_input(message: impl Into<String>) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, message.into())
}

fn sign_authorization(
    target_pubkey: &str,
    network_id: &str,
    signer: &ProtectedSigningKey,
    scopes: Vec<ParticipationLevel>,
    basis: &str,
) -> Result<SignedScopeAuthorization, Box<dyn std::error::Error>> {
    let mut authorization = SignedScopeAuthorization {
        target_participant_pubkey: target_pubkey.to_string(),
        grantor_pubkey: signer.public_key_hex.clone(),
        scopes,
        target_id: None,
        expires_at_ms: None,
        authorization_basis: basis.to_string(),
        signature: String::new(),
    };
    let bytes = authorization.canonical_signing_bytes(network_id)?;
    authorization.signature = signer.sign(&bytes)?;
    authorization.verify_signature(network_id)?;
    Ok(authorization)
}

fn write_new_private_file(path: &Path, bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() != 4 {
        return Err(invalid_input(
            "usage: genesis_join_authorizations <genesis.json> <signer-key.json> <target-participant-pubkey-hex> <output.json>",
        )
        .into());
    }

    let genesis_path = Path::new(&args[0]);
    let signer_key_path = Path::new(&args[1]);
    let target_pubkey = args[2].trim();
    let output_path = Path::new(&args[3]);
    if target_pubkey.len() != 64
        || hex::decode(target_pubkey)
            .map(|bytes| bytes.len() != 32)
            .unwrap_or(true)
    {
        return Err(
            invalid_input("target participant public key must be 32-byte Ed25519 hex").into(),
        );
    }

    let genesis: GenesisConfig = serde_json::from_slice(&std::fs::read(genesis_path)?)?;
    genesis.validate()?;
    if genesis.profile != NetworkProfile::Sandbox {
        return Err(invalid_input(
            "this helper is restricted to SANDBOX sandbox acceptance fixtures",
        )
        .into());
    }

    // Use the canonical Evechain key-passphrase variable first, while keeping
    // the legacy NETWORK_* name available for existing operator scripts.
    let passphrase = env::var("EVECHAIN_KEY_PASSPHRASE")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| {
            env::var("NETWORK_KEY_PASSPHRASE")
                .ok()
                .filter(|value| !value.is_empty())
        })
        .ok_or_else(|| {
            invalid_input(
                "EVECHAIN_KEY_PASSPHRASE (or legacy NETWORK_KEY_PASSPHRASE) must be set to unlock the genesis signer key",
            )
        })?;
    let envelope: EncryptedKeyEnvelope = serde_json::from_slice(&std::fs::read(signer_key_path)?)?;
    if envelope.key_role != "signer" {
        return Err(invalid_input("the supplied encrypted key is not a signer key").into());
    }

    let signer = ProtectedSigningKey::from_envelope(&envelope, &passphrase)?;
    if !genesis.initial_signers.iter().any(|genesis_signer| {
        genesis_signer.active
            && genesis_signer.joined_epoch == genesis.genesis_epoch
            && genesis_signer.signer_pubkey_hex == signer.public_key_hex
    }) {
        return Err(invalid_input(
            "the decrypted key does not belong to an active genesis signer in the initial epoch",
        )
        .into());
    }

    let authorizations = vec![
        sign_authorization(
            target_pubkey,
            &genesis.network_id,
            &signer,
            vec![ParticipationLevel::Network],
            "genesis_governance",
        )?,
        sign_authorization(
            target_pubkey,
            &genesis.network_id,
            &signer,
            vec![
                ParticipationLevel::Space,
                ParticipationLevel::Region,
                ParticipationLevel::Wallet,
                ParticipationLevel::Token,
            ],
            "genesis_signer_delegation",
        )?,
    ];

    write_new_private_file(output_path, &serde_json::to_vec_pretty(&authorizations)?)?;
    println!(
        "Created verified SANDBOX genesis authorizations for {} on {}.",
        target_pubkey, genesis.network_id
    );
    Ok(())
}
