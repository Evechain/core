use async_trait::async_trait;
use axum::http::StatusCode;
use clap::Parser;
use evechain_api::{
    serve_api, ApiError, ApiServerConfig, NetworkNodeBackend, NetworkWsEvent,
    SignedOperationHttpRequest,
};
use evechain_core::identity::JoinNetworkRequest;
use evechain_core::language::SubmitProgramRequest;
use evechain_core::ledger::LedgerProofReport;
use evechain_core::reconstruction::ReconstructionReport;
use evechain_core::replay::ReplayVerificationReport;
use evechain_core::state::{GenesisConfig, NetworkLedgerState, TransactionReceipt};
use evechain_core::supply::SupplyConservationBreakdown;
use evechain_types::*;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::broadcast;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(
    name = "evechain-api",
    about = "Evechain standalone Language & Health API service (attach evechain-node for full ledger consensus)"
)]
struct Args {
    #[arg(
        long,
        env = "NETWORK_API_LISTEN_ADDR",
        default_value = "127.0.0.1:8080"
    )]
    bind: String,

    #[arg(long, env = "NETWORK_ID", default_value = "vector-sandbox-1")]
    network_id: String,

    #[arg(long, env = "NETWORK_PROFILE", default_value = "SANDBOX")]
    profile: String,
}

fn validate_standalone_bind(profile: NetworkProfile, bind: &str) -> Result<(), EvechainError> {
    let address = bind.parse::<SocketAddr>().map_err(|error| {
        EvechainError::Validation(format!(
            "invalid standalone API bind address `{bind}`: {error}"
        ))
    })?;
    if profile == NetworkProfile::Live && !address.ip().is_loopback() {
        return Err(EvechainError::Authorization(
            "standalone evechain-api has no TLS termination; LIVE mode must bind loopback or use evechain-node with configured TLS"
                .to_string(),
        ));
    }
    Ok(())
}

struct DetachedApiBackend {
    network_id: String,
    profile: NetworkProfile,
    genesis: GenesisConfig,
    ws_tx: broadcast::Sender<NetworkWsEvent>,
}

impl DetachedApiBackend {
    fn detached_err() -> ApiError {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "NODE_UNATTACHED",
            "evechain-api standalone binary has no attached consensus node; run evechain-node for full ledger execution",
        )
    }
}

#[async_trait]
impl NetworkNodeBackend for DetachedApiBackend {
    async fn health_report(&self) -> serde_json::Value {
        serde_json::json!({
            "healthy": false,
            "ready": false,
            "storage_ok": false,
            "wal_consistency_ok": false,
            "equivocation_store_ok": false,
            "verification_status": VerificationStatus::Unverified,
            "mode": "standalone-language-only",
            "network_id": self.network_id,
            "profile": self.profile,
            "protocol_version": PROTOCOL_VERSION,
            "kernel_version": format!("evechain-api/{}", env!("CARGO_PKG_VERSION")),
        })
    }

    async fn ready_report(&self) -> (bool, serde_json::Value) {
        (
            false,
            serde_json::json!({
                "ready": false,
                "mode": "standalone-language-only",
                "reason": "no attached consensus node",
            }),
        )
    }

    async fn metrics_prometheus(&self) -> String {
        format!(
            "# HELP evechain_api_standalone Standalone API mode (1 = no consensus node attached)\n\
             # TYPE evechain_api_standalone gauge\n\
             evechain_api_standalone{{network_id=\"{}\"}} 1\n",
            self.network_id
        )
    }

    async fn network_info(&self) -> serde_json::Value {
        serde_json::json!({
            "network_id": self.network_id,
            "profile": self.profile,
            "protocol_version": PROTOCOL_VERSION,
            "mode": "standalone-language-only",
        })
    }

    async fn network_status(&self) -> serde_json::Value {
        serde_json::json!({
            "network_id": self.network_id,
            "profile": self.profile,
            "protocol_version": PROTOCOL_VERSION,
            "mode": "standalone-language-only",
            "ready": false,
        })
    }

    async fn state_snapshot(&self) -> NetworkLedgerState {
        NetworkLedgerState::new(&self.genesis)
    }

    async fn ledger_events_page(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<evechain_api::state::LedgerEventPage, ApiError> {
        let state = NetworkLedgerState::new(&self.genesis);
        let total = state.events.len();
        let page = state.events.get(offset..).unwrap_or(&[]);
        let events: Vec<_> = page.iter().take(limit).cloned().collect();
        let next_offset = offset.saturating_add(events.len());
        let has_more = next_offset < total;
        Ok(evechain_api::state::LedgerEventPage {
            network_id: state.network_id,
            height: state.height,
            count: events.len(),
            total,
            offset,
            limit,
            has_more,
            next_offset: if has_more { Some(next_offset) } else { None },
            event_history_root: state.event_history_root,
            events,
        })
    }

    async fn list_peers_and_nodes(&self) -> serde_json::Value {
        serde_json::json!({ "connected_p2p_peers": [], "registered_nodes": [] })
    }

    async fn get_node_details(&self, _node_id: &str) -> Result<serde_json::Value, ApiError> {
        Err(Self::detached_err())
    }

    async fn connect_peer(&self, _multiaddr: &str) -> Result<serde_json::Value, ApiError> {
        Err(Self::detached_err())
    }

    async fn issue_challenge(&self) -> Result<ParticipantChallenge, ApiError> {
        Err(Self::detached_err())
    }

    async fn join_participant(
        &self,
        _req: JoinNetworkRequest,
    ) -> Result<serde_json::Value, ApiError> {
        Err(Self::detached_err())
    }

    async fn submit_program(
        &self,
        _req: SubmitProgramRequest,
    ) -> Result<ProgramSubmission, ApiError> {
        Err(Self::detached_err())
    }

    async fn submit_signed_operation(
        &self,
        _req: SignedOperationHttpRequest,
    ) -> Result<TransactionReceipt, ApiError> {
        Err(Self::detached_err())
    }

    async fn consensus_status(&self) -> serde_json::Value {
        serde_json::json!({
            "network_id": self.network_id,
            "mode": "standalone-language-only",
            "ready": false,
        })
    }

    async fn verify_ledger_proofs(&self) -> Result<LedgerProofReport, ApiError> {
        Err(Self::detached_err())
    }

    async fn verify_replay(&self) -> Result<ReplayVerificationReport, ApiError> {
        Err(Self::detached_err())
    }

    async fn verify_token_supply(
        &self,
        _token_id: &str,
    ) -> Result<SupplyConservationBreakdown, ApiError> {
        Err(Self::detached_err())
    }

    async fn list_equivocations(&self) -> Vec<EquivocationEvidence> {
        Vec::new()
    }

    async fn verify_reconstruction(
        &self,
        _entity_kind: &str,
        _entity_id: &str,
    ) -> Result<ReconstructionReport, ApiError> {
        Err(Self::detached_err())
    }

    fn subscribe_ws(&self) -> broadcast::Receiver<NetworkWsEvent> {
        self.ws_tx.subscribe()
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let args = Args::parse();
    let profile = NetworkProfile::parse(&args.profile).ok_or_else(|| {
        EvechainError::Validation(format!(
            "invalid NETWORK_PROFILE `{}`; expected SANDBOX, BETA, or LIVE",
            args.profile
        ))
    })?;
    if profile == NetworkProfile::Live && args.network_id.to_ascii_lowercase().contains("sandbox") {
        return Err(Box::new(EvechainError::ProfileMismatch(
            "LIVE profile cannot use a sandbox network_id".to_string(),
        )) as Box<dyn std::error::Error + Send + Sync>);
    }
    validate_standalone_bind(profile, &args.bind)?;
    let genesis = GenesisConfig::for_profile(profile, &args.network_id, "Evechain", Vec::new());
    let (ws_tx, _) = broadcast::channel(64);
    let backend: Arc<dyn NetworkNodeBackend> = Arc::new(DetachedApiBackend {
        network_id: args.network_id,
        profile,
        genesis,
        ws_tx,
    });

    tracing::warn!(
        bind = %args.bind,
        "starting evechain-api in standalone language/health mode; run evechain-node for full P2P and consensus endpoints"
    );

    serve_api(
        backend,
        ApiServerConfig {
            bind_addr: args.bind,
            ..ApiServerConfig::default()
        },
    )
    .await
}


#[cfg(test)]
mod standalone_bind_tests {
    use super::*;

    #[test]
    fn live_standalone_api_rejects_plaintext_public_bind() {
        assert!(validate_standalone_bind(NetworkProfile::Live, "0.0.0.0:8080").is_err());
        assert!(validate_standalone_bind(NetworkProfile::Live, "[::]:8080").is_err());
        assert!(validate_standalone_bind(NetworkProfile::Live, "127.0.0.1:8080").is_ok());
    }

    #[test]
    fn standalone_api_rejects_invalid_bind_addresses() {
        assert!(validate_standalone_bind(NetworkProfile::Sandbox, "not-an-address").is_err());
    }
}
