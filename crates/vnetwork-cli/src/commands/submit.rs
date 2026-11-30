use crate::config::{load_cli_identity, load_cli_state, save_cli_state};
use std::path::PathBuf;
use vnetwork_sdk::VectorNetworkClient;
use vnetwork_types::ProgramLifecycleStatus;

pub async fn run_program_submit(
    file: PathBuf,
    endpoint: Option<&str>,
    passphrase: Option<&str>,
    allow_plaintext_fallback: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut state = load_cli_state()?;
    if let Some(endpoint) = endpoint {
        let endpoint = endpoint.trim();
        if !(endpoint.starts_with("http://") || endpoint.starts_with("https://"))
            || endpoint.chars().any(char::is_whitespace)
        {
            return Err(
                "program submit --endpoint must be an absolute HTTP(S) URL without whitespace"
                    .into(),
            );
        }
        state.endpoint = endpoint.trim_end_matches('/').to_string();
    }
    let id = load_cli_identity(&state, passphrase, allow_plaintext_fallback)?;
    let mut client = VectorNetworkClient::new(&state.endpoint, id);
    client.set_nonce(state.nonce);
    if let Some(net) = &state.network_id {
        client = client.with_expected_network(net);
    }
    // Reserve and persist the nonce before sending the signed request. A timeout
    // may occur after the node commits it; saving only after a successful response
    // would then reuse a consumed nonce on the next CLI invocation.
    state.nonce = state
        .nonce
        .checked_add(1)
        .ok_or("CLI request nonce exhausted")?;
    save_cli_state(&state)?;
    let sub = client.submit_vx_file(&file).await?;
    println!("{}", serde_json::to_string_pretty(&sub)?);
    if sub.status != ProgramLifecycleStatus::Committed {
        let detail = sub
            .error_message
            .as_deref()
            .unwrap_or("no additional execution or consensus error detail");
        return Err(std::io::Error::other(format!(
            "program submission did not commit (status={:?}): {detail}",
            sub.status
        ))
        .into());
    }
    Ok(())
}
