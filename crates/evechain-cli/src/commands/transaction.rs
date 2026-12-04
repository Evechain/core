use crate::config::load_cli_state;
use evechain_sdk::{ClientIdentity, EvechainClient};

pub async fn run_tx_status(tx_id: &str) -> Result<(), Box<dyn std::error::Error>> {
    let state = load_cli_state()?;
    let client = EvechainClient::new(&state.endpoint, ClientIdentity::generate("vn-tx"));
    let val = client
        .get_json(&format!("/v1/transactions/{tx_id}"))
        .await?;
    println!("{}", serde_json::to_string_pretty(&val)?);
    Ok(())
}
