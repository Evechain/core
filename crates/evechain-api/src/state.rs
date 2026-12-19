use crate::authentication::SignedOperationHttpRequest;
use crate::errors::ApiError;
use crate::rate_limits::RateLimiter;
use async_trait::async_trait;
use evechain_core::identity::JoinNetworkRequest;
use evechain_core::language::SubmitProgramRequest;
use evechain_core::ledger::LedgerProofReport;
use evechain_core::reconstruction::ReconstructionReport;
use evechain_core::replay::ReplayVerificationReport;
use evechain_core::state::{NetworkLedgerState, TransactionReceipt};
use evechain_core::supply::SupplyConservationBreakdown;
use evechain_ipfs::KuboPool;
use evechain_types::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkWsEvent {
    pub event_type: String,
    pub network_id: String,
    pub height: u64,
    pub data: serde_json::Value,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeConnectHttpRequest {
    pub multiaddr: String,
}

/// A bounded page of the append-only ledger event stream.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LedgerEventPage {
    pub network_id: String,
    pub height: u64,
    pub count: usize,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub has_more: bool,
    pub next_offset: Option<usize>,
    pub event_history_root: String,
    pub events: Vec<LedgerEvent>,
}

#[async_trait]
pub trait NetworkNodeBackend: Send + Sync {
    async fn health_report(&self) -> serde_json::Value;
    async fn ready_report(&self) -> (bool, serde_json::Value);
    async fn metrics_prometheus(&self) -> String;
    async fn network_info(&self) -> serde_json::Value;
    async fn network_status(&self) -> serde_json::Value;
    async fn state_snapshot(&self) -> NetworkLedgerState;
    async fn ledger_events_page(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<LedgerEventPage, ApiError>;
    async fn list_peers_and_nodes(&self) -> serde_json::Value;
    async fn get_node_details(&self, node_id: &str) -> Result<serde_json::Value, ApiError>;
    async fn connect_peer(&self, multiaddr: &str) -> Result<serde_json::Value, ApiError>;
    async fn issue_challenge(&self) -> Result<ParticipantChallenge, ApiError>;
    async fn join_participant(
        &self,
        req: JoinNetworkRequest,
    ) -> Result<serde_json::Value, ApiError>;
    async fn submit_program(
        &self,
        req: SubmitProgramRequest,
    ) -> Result<ProgramSubmission, ApiError>;
    async fn submit_signed_operation(
        &self,
        req: SignedOperationHttpRequest,
    ) -> Result<TransactionReceipt, ApiError>;
    async fn consensus_status(&self) -> serde_json::Value;
    async fn verify_ledger_proofs(&self) -> Result<LedgerProofReport, ApiError>;
    async fn verify_replay(&self) -> Result<ReplayVerificationReport, ApiError>;
    async fn verify_token_supply(
        &self,
        token_id: &str,
    ) -> Result<SupplyConservationBreakdown, ApiError>;
    async fn list_equivocations(&self) -> Vec<EquivocationEvidence>;
    async fn verify_reconstruction(
        &self,
        entity_kind: &str,
        entity_id: &str,
    ) -> Result<ReconstructionReport, ApiError>;
    fn subscribe_ws(&self) -> broadcast::Receiver<NetworkWsEvent>;
}

#[derive(Clone)]
pub struct ApiAppState {
    pub backend: Arc<dyn NetworkNodeBackend>,
    pub rate_limiter: Arc<RateLimiter>,
    pub ipfs: Option<Arc<KuboPool>>,
    pub ipfs_config_error: Option<String>,
}
