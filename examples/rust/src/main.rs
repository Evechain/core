use std::collections::BTreeMap;
use std::path::PathBuf;
use vnetwork_sdk::{ClientIdentity, VectorNetworkClient};
use vnetwork_types::{ParticipationLevel, ProgramLifecycleStatus};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let endpoint =
        std::env::var("VNETWORK_ENDPOINT").unwrap_or_else(|_| "http://127.0.0.1:8080".to_string());
    let network_id =
        std::env::var("VNETWORK_NETWORK_ID").unwrap_or_else(|_| "vector-devnet-1".to_string());
    let vx_path = std::env::args().nth(1).map(PathBuf::from);

    let identity = ClientIdentity::generate("rust-sdk-participant");
    assert_ne!(
        identity.participant_key.public_key_hex, identity.node_key.public_key_hex,
        "participant and node keys must remain distinct"
    );

    let mut client =
        VectorNetworkClient::new(&endpoint, identity).with_expected_network(&network_id);
    let info = client.connect().await?;
    println!("Connected to network {} (profile={}, height={})", info.network_id, info.profile, info.height);

    let mut events_rx = client.subscribe_events().await?;
    let join_res = client.join(vec![ParticipationLevel::Network]).await?;
    println!("Joined NETWORK-only participant: {}", join_res["participant"]["participant_id"]);

    let submission = if let Some(path) = vx_path {
        client.submit_vx_file(path).await?
    } else {
        client.submit_program(
            "rust_read_only_acceptance.vx",
            "query network;\nverify proof network;\n",
            BTreeMap::new(),
        ).await?
    };

    assert_eq!(
        submission.status,
        ProgramLifecycleStatus::Committed,
        "read-only NETWORK-authorized program must commit"
    );
    assert!(submission.consensus_certificate.is_some(), "committed program must carry a quorum certificate");
    assert!(submission.final_state_root.as_deref().is_some_and(|root| !root.is_empty()));
    assert!(!submission.resulting_event_ids.is_empty());
    println!(
        "Committed Rust SDK program {} (state_root={}, events={})",
        submission.program_id,
        submission.final_state_root.as_deref().unwrap_or(""),
        submission.resulting_event_ids.len()
    );

    if let Ok(Some(evt)) =
        tokio::time::timeout(std::time::Duration::from_secs(2), events_rx.recv()).await
    {
        println!("Received WebSocket event: {}", evt["event_type"]);
    }
    Ok(())
}
