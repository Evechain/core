use crate::config::{load_cli_identity, load_cli_state, save_cli_state};
use std::path::PathBuf;
use vnetwork_sdk::{ClientIdentity, VectorNetworkClient};
use vnetwork_types::NetworkOperation;

pub async fn run_web4_summary() -> Result<(), Box<dyn std::error::Error>> {
    let state = load_cli_state()?;
    let client = VectorNetworkClient::new(
        &state.endpoint,
        ClientIdentity::generate("vn-web4-summary"),
    );
    let result = client.get_web4_summary().await?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

pub async fn run_web4_operation(
    file: PathBuf,
    passphrase: Option<&str>,
    allow_plaintext_fallback: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut state = load_cli_state()?;
    let identity = load_cli_identity(&state, passphrase, allow_plaintext_fallback)?;
    let payload = std::fs::read(&file)?;
    let operation: NetworkOperation = serde_json::from_slice(&payload)?;
    let mut client = VectorNetworkClient::new(&state.endpoint, identity);
    client.set_nonce(state.nonce);
    if let Some(network_id) = &state.network_id {
        client = client.with_expected_network(network_id);
    }

    // Reserve and persist the request nonce before submitting, matching the
    // existing CLI transaction/program submission safety rule.
    state.nonce = state
        .nonce
        .checked_add(1)
        .ok_or("CLI request nonce exhausted")?;
    save_cli_state(&state)?;

    let result = client.submit_operation(operation).await?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
