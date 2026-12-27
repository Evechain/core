use crate::bootstrap::parse_bootstrap_multiaddrs;
use crate::config::NodeConfig;
use crate::discovery::parse_listen_multiaddrs;
use crate::health::NodeHealthReport;
use crate::identity::NodeIdentity;
use crate::metrics::{NodeMetrics, PendingGossipDelivery};
use crate::networking::{
    build_behaviour, VNetworkBehaviour, VNetworkBehaviourEvent, MAX_GOSSIP_MESSAGE_BYTES,
};
use crate::peer::PeerRegistry;
use crate::shutdown::ShutdownSignal;
use crate::signer::{evaluate_and_sign_proposal, ProposalValidationContext};
use crate::synchronization::reconcile_sync_commits;
use crate::transport::{ForwardedApiKind, P2pGossipMessage, P2pSyncRequest, P2pSyncResponse};
use async_trait::async_trait;
use evechain_api::{
    ApiError, NetworkNodeBackend, NetworkWsEvent, SignedOperationHttpRequest, StatusCode,
};
use evechain_consensus::{
    finalize_and_commit, proposer_for_round, verify_certificate_strict, EquivocationStore,
    QuorumTracker, RoundChangeTracker, SignerMembership,
};
use evechain_core::engine::ProtocolEngine;
use evechain_core::identity::{
    commit_participant_join_intent_event, verify_and_register_participant,
    verify_participant_join_intent, JoinNetworkRequest,
};
use evechain_core::language::SubmitProgramRequest;
use evechain_core::ledger::LedgerProofReport;
use evechain_core::reconstruction::ReconstructionReport;
use evechain_core::replay::ReplayVerificationReport;
use evechain_core::state::{GenesisConfig, NetworkLedgerState, TransactionReceipt};
use evechain_core::supply::SupplyConservationBreakdown;
use evechain_storage::{CommittedProposalRecord, StorageDatabase};
use evechain_types::*;
use futures::StreamExt;
use libp2p::{
    gossipsub, identify, multiaddr::Protocol, request_response, swarm::SwarmEvent, Multiaddr,
    PeerId,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc, oneshot, RwLock};

fn consensus_timeout_ms() -> u64 {
    std::env::var("NETWORK_CONSENSUS_TIMEOUT_MS")
        .or_else(|_| std::env::var("EVECHAIN_CONSENSUS_TIMEOUT_MS"))
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&ms| ms >= 500)
        .unwrap_or(8_000)
}

fn arm_round_change_deadline(deadline_ms: &mut Option<u64>, now_ms: u64) {
    deadline_ms.get_or_insert(now_ms.saturating_add(consensus_timeout_ms()));
}

/// Validate a join on a cloned state before allowing it to trigger a consensus view change.
fn validate_join_request_for_round_change(
    state: &NetworkLedgerState,
    req: &JoinNetworkRequest,
    timestamp_ms: u64,
) -> VResult<()> {
    let mut staged = state.clone();
    let challenge = staged
        .challenges
        .get(&req.challenge_id)
        .cloned()
        .ok_or_else(|| {
            EvechainError::Authorization(
                "challenge was not issued by this node; obtain it from the network RPC".to_string(),
            )
        })?;
    commit_participant_join_intent_event(&mut staged, &challenge, req, timestamp_ms)?;
    verify_and_register_participant(&mut staged, req, timestamp_ms)?;
    Ok(())
}

/// Verify the join's self-contained challenge proof before routing it to the
/// elected proposer. State-dependent membership and scope checks stay on the
/// proposer so a slightly lagging RPC node cannot reject a valid new join.
fn verify_join_request_proof(
    state: &NetworkLedgerState,
    req: &JoinNetworkRequest,
    timestamp_ms: u64,
) -> VResult<()> {
    let challenge = state
        .challenges
        .get(&req.challenge_id)
        .cloned()
        .or_else(|| req.challenge.clone())
        .ok_or_else(|| {
            EvechainError::Authorization(
                "join challenge is not available; send the challenge envelope returned by the API"
                    .to_string(),
            )
        })?;
    verify_participant_join_intent(&challenge, req, &state.network_id, timestamp_ms)
}

/// Validate a program on cloned state before allowing it to trigger a view change.
/// The placeholder proposer signature is never persisted or broadcast.
fn validate_program_submission_for_round_change(
    engine: &ProtocolEngine,
    req: &SubmitProgramRequest,
    timestamp_ms: u64,
) -> VResult<Result<(), ProgramSubmission>> {
    let mut staged = engine.clone();
    match staged.stage_program_submission(
        req,
        None,
        "round-change-validation",
        |_| Ok(String::new()),
        timestamp_ms,
    )? {
        Ok(_) => Ok(Ok(())),
        Err(failed_submission) => Ok(Err(failed_submission)),
    }
}

/// Validate a signed operation and its authorization on cloned state. The
/// placeholder proposer signature is discarded with the cloned engine.
fn validate_signed_operation_for_round_change(
    engine: &ProtocolEngine,
    envelope: &SignedRequestEnvelope,
    operation: &NetworkOperation,
    timestamp_ms: u64,
) -> VResult<()> {
    let mut staged = engine.clone();
    staged
        .stage_signed_operation(
            envelope,
            operation,
            "round-change-validation",
            |_| Ok(String::new()),
            timestamp_ms,
        )
        .map(|_| ())
}

fn bind_proposal_to_round(
    proposal: &mut ConsensusProposal,
    round: u64,
    signer_id: &str,
    signer_provider: &dyn SigningProvider,
    membership: &SignerMembership,
) -> VResult<()> {
    let scheduled = proposer_for_round(membership, round)?;
    if scheduled.signer_id != signer_id {
        return Err(EvechainError::Consensus(format!(
            "signer `{signer_id}` is not scheduled to propose round {round}"
        )));
    }
    proposal.round = round;
    proposal.proposer_signer_id = signer_id.to_string();
    proposal.finalize_digest_and_id()?;
    proposal.proposer_signature = signer_provider.sign(&proposal.canonical_signing_bytes()?)?;
    let signer = membership.get(signer_id).ok_or_else(|| {
        EvechainError::Consensus(format!("unknown proposal signer `{signer_id}`"))
    })?;
    proposal.verify_proposer_signature(signer)
}

pub enum NodeCommand {
    IssueChallenge {
        forward_hops: u8,
        reply: oneshot::Sender<Result<ParticipantChallenge, ApiError>>,
    },
    JoinParticipant {
        req: JoinNetworkRequest,
        forward_hops: u8,
        reply: oneshot::Sender<Result<serde_json::Value, ApiError>>,
    },
    SubmitProgram {
        req: SubmitProgramRequest,
        forward_hops: u8,
        reply: oneshot::Sender<Result<ProgramSubmission, ApiError>>,
    },
    SubmitSignedOp {
        req: Box<SignedOperationHttpRequest>,
        forward_hops: u8,
        reply: oneshot::Sender<Result<TransactionReceipt, ApiError>>,
    },
    SendP2pResponse {
        channel: request_response::ResponseChannel<P2pSyncResponse>,
        response: P2pSyncResponse,
    },
    ConnectPeer {
        multiaddr: String,
        reply: oneshot::Sender<Result<serde_json::Value, ApiError>>,
    },
}

struct PendingWaiter {
    _proposal_id: String,
    kind: PendingKind,
    deadline_ms: u64,
}

enum PendingKind {
    Join {
        participant: Box<ParticipantRecord>,
        node: NodeRecord,
        receipt: Box<TransactionReceipt>,
        reply: oneshot::Sender<Result<serde_json::Value, ApiError>>,
    },
    Program {
        program_id: String,
        reply: oneshot::Sender<Result<ProgramSubmission, ApiError>>,
    },
    Transaction {
        tx_id: String,
        reply: oneshot::Sender<Result<TransactionReceipt, ApiError>>,
    },
}

const MAX_API_FORWARD_HOPS: u8 = 2;
const MAX_PENDING_PROPOSALS: usize = 256;
const MAX_PENDING_WAITERS: usize = 256;
const MAX_PENDING_API_FORWARDS: usize = 256;
const MAX_PENDING_GOSSIP_DELIVERIES: usize = 256;
const MAX_PENDING_GOSSIP_DELIVERY_BYTES: usize = 16 * 1024 * 1024;
const MAX_GOSSIP_DIRECT_RETRIES: u8 = 3;
const GOSSIP_DIRECT_TTL: Duration = Duration::from_secs(15);
const GOSSIP_DIRECT_RETRY_BASE: Duration = Duration::from_millis(500);

fn pending_capacity_error(queue: &str, limit: usize) -> ApiError {
    ApiError::new(
        StatusCode::TOO_MANY_REQUESTS,
        "NODE_PENDING_CAPACITY_REACHED",
        format!(
            "node {queue} is at its configured pending limit ({limit}); retry after work completes"
        ),
    )
}

fn node_proposal_capacity_available(proposals: usize, waiters: usize) -> bool {
    proposals < MAX_PENDING_PROPOSALS && waiters < MAX_PENDING_WAITERS
}

fn api_forward_capacity_available(pending_forwards: usize) -> bool {
    pending_forwards < MAX_PENDING_API_FORWARDS
}

const PEER_GOSSIP_RATE_WINDOW: Duration = Duration::from_secs(1);
const MAX_PEER_GOSSIP_MESSAGES_PER_WINDOW: usize = 256;
const MAX_TRACKED_GOSSIP_PEERS: usize = 4_096;
const MAX_GLOBAL_GOSSIP_MESSAGES_PER_WINDOW: usize = 8_192;
const PEER_GOSSIP_ABUSE_WINDOW: Duration = Duration::from_secs(60);
const MAX_PEER_GOSSIP_VIOLATIONS_PER_WINDOW: usize = 8;

fn record_peer_gossip_message(
    windows: &mut HashMap<PeerId, VecDeque<Instant>>,
    peer_id: PeerId,
    now: Instant,
) -> bool {
    if !windows.contains_key(&peer_id) && windows.len() >= MAX_TRACKED_GOSSIP_PEERS {
        // Buckets are useful only for the current rolling window. Prune idle
        // peers before admitting another identity; never evict a peer that is
        // still inside the window because that would reset its rate budget.
        windows.retain(|_, recent| {
            recent.back().is_some_and(|timestamp| {
                now.saturating_duration_since(*timestamp) < PEER_GOSSIP_RATE_WINDOW
            })
        });
        if windows.len() >= MAX_TRACKED_GOSSIP_PEERS {
            return false;
        }
    }

    let recent = windows.entry(peer_id).or_default();
    while recent.front().is_some_and(|timestamp| {
        now.saturating_duration_since(*timestamp) >= PEER_GOSSIP_RATE_WINDOW
    }) {
        recent.pop_front();
    }
    if recent.len() >= MAX_PEER_GOSSIP_MESSAGES_PER_WINDOW {
        return false;
    }
    recent.push_back(now);
    true
}

/// Count objectively invalid ingress from an authenticated transport peer.
/// This counter is transport-level only and never changes wallet reputation.
fn record_peer_gossip_violation(
    windows: &mut HashMap<PeerId, VecDeque<Instant>>,
    peer_id: PeerId,
    now: Instant,
) -> bool {
    if !windows.contains_key(&peer_id) && windows.len() >= MAX_TRACKED_GOSSIP_PEERS {
        windows.retain(|_, recent| {
            recent.back().is_some_and(|timestamp| {
                now.saturating_duration_since(*timestamp) < PEER_GOSSIP_ABUSE_WINDOW
            })
        });
        if windows.len() >= MAX_TRACKED_GOSSIP_PEERS {
            return false;
        }
    }

    let recent = windows.entry(peer_id).or_default();
    while recent.front().is_some_and(|timestamp| {
        now.saturating_duration_since(*timestamp) >= PEER_GOSSIP_ABUSE_WINDOW
    }) {
        recent.pop_front();
    }
    if recent.len() < MAX_PEER_GOSSIP_VIOLATIONS_PER_WINDOW {
        recent.push_back(now);
    }
    recent.len() >= MAX_PEER_GOSSIP_VIOLATIONS_PER_WINDOW
}

fn record_global_gossip_message(recent: &mut VecDeque<Instant>, now: Instant) -> bool {
    while recent.front().is_some_and(|timestamp| {
        now.saturating_duration_since(*timestamp) >= PEER_GOSSIP_RATE_WINDOW
    }) {
        recent.pop_front();
    }
    if recent.len() >= MAX_GLOBAL_GOSSIP_MESSAGES_PER_WINDOW {
        return false;
    }
    recent.push_back(now);
    true
}

enum PendingApiForward {
    Challenge(oneshot::Sender<Result<ParticipantChallenge, ApiError>>),
    Join(oneshot::Sender<Result<serde_json::Value, ApiError>>),
    Program(oneshot::Sender<Result<ProgramSubmission, ApiError>>),
    Transaction(oneshot::Sender<Result<TransactionReceipt, ApiError>>),
}

impl PendingApiForward {
    fn complete(self, kind: ForwardedApiKind, result: serde_json::Value) {
        match (self, kind) {
            (Self::Challenge(reply), ForwardedApiKind::Challenge) => {
                let _ = reply.send(decode_forwarded_api_result(result));
            }
            (Self::Join(reply), ForwardedApiKind::Join) => {
                let _ = reply.send(decode_forwarded_api_result(result));
            }
            (Self::Program(reply), ForwardedApiKind::Program) => {
                let _ = reply.send(decode_forwarded_api_result(result));
            }
            (Self::Transaction(reply), ForwardedApiKind::Transaction) => {
                let _ = reply.send(decode_forwarded_api_result(result));
            }
            (pending, received_kind) => {
                let error = ApiError::new(
                    StatusCode::BAD_GATEWAY,
                    "PROPOSER_FORWARD_RESPONSE_MISMATCH",
                    format!("received unexpected forwarded API response kind {received_kind:?}"),
                );
                match pending {
                    Self::Challenge(reply) => {
                        let _ = reply.send(Err(error));
                    }
                    Self::Join(reply) => {
                        let _ = reply.send(Err(error));
                    }
                    Self::Program(reply) => {
                        let _ = reply.send(Err(error));
                    }
                    Self::Transaction(reply) => {
                        let _ = reply.send(Err(error));
                    }
                }
            }
        }
    }

    fn fail(self, error: ApiError) {
        match self {
            Self::Challenge(reply) => {
                let _ = reply.send(Err(error));
            }
            Self::Join(reply) => {
                let _ = reply.send(Err(error));
            }
            Self::Program(reply) => {
                let _ = reply.send(Err(error));
            }
            Self::Transaction(reply) => {
                let _ = reply.send(Err(error));
            }
        }
    }
}

fn forwarded_api_result<T: serde::Serialize>(result: Result<T, ApiError>) -> serde_json::Value {
    match result {
        Ok(data) => serde_json::json!({"ok": true, "data": data}),
        Err(error) => serde_json::json!({
            "ok": false,
            "error": {
                "status": error.status.as_u16(),
                "code": error.code,
                "message": error.message,
                "details": error.details,
            }
        }),
    }
}

fn decode_forwarded_api_result<T: serde::de::DeserializeOwned>(
    result: serde_json::Value,
) -> Result<T, ApiError> {
    if result.get("ok").and_then(serde_json::Value::as_bool) == Some(true) {
        let data = result.get("data").cloned().ok_or_else(|| {
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "INVALID_PROPOSER_RESPONSE",
                "forwarded proposer response is missing its data field",
            )
        })?;
        return serde_json::from_value(data).map_err(|error| {
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "INVALID_PROPOSER_RESPONSE",
                format!("could not decode forwarded proposer result: {error}"),
            )
        });
    }

    let error = result.get("error").cloned().unwrap_or_default();
    let status = error
        .get("status")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| u16::try_from(value).ok())
        .and_then(|value| StatusCode::from_u16(value).ok())
        .unwrap_or(StatusCode::BAD_GATEWAY);
    let code = error
        .get("code")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("PROPOSER_REQUEST_FAILED");
    let message = error
        .get("message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("the scheduled proposer rejected the forwarded request");
    let mut api_error = ApiError::new(status, code, message);
    if let Some(details) = error.get("details").filter(|value| !value.is_null()) {
        api_error = api_error.with_details(details.clone());
    }
    Err(api_error)
}

fn api_forward_error(error: ApiError) -> serde_json::Value {
    forwarded_api_result::<serde_json::Value>(Err(error))
}

fn send_forwarded_api_error(
    swarm: &mut libp2p::Swarm<VNetworkBehaviour>,
    channel: request_response::ResponseChannel<P2pSyncResponse>,
    kind: ForwardedApiKind,
    error: ApiError,
) {
    let response = P2pSyncResponse::ForwardedApiResult {
        kind,
        result: api_forward_error(error),
    };
    let _ = swarm.behaviour_mut().sync.send_response(channel, response);
}

async fn scheduled_proposer_peer(
    membership: &SignerMembership,
    peers: &Arc<RwLock<PeerRegistry>>,
    round: u64,
    local_node_id: &str,
) -> Result<(PeerId, ConsensusSigner), ApiError> {
    let expected = proposer_for_round(membership, round)
        .map_err(ApiError::from)?
        .clone();
    if expected.node_id == local_node_id {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "PROPOSER_SIGNER_UNAVAILABLE",
            format!(
                "this node has the scheduled proposer node ID {} but does not hold signer key {}",
                expected.node_id, expected.signer_id
            ),
        )
        .with_details(serde_json::json!({
            "expected_signer_id": expected.signer_id,
            "expected_node_id": expected.node_id,
            "round": round,
        })));
    }
    let registry = peers.read().await;
    let peer = registry.peers.values().find(|peer| {
        peer.connected
            && peer.node_id.as_deref() == Some(expected.node_id.as_str())
            && PeerRegistry::supports_api_forward(&peer.agent_version)
    });
    let peer_id = peer
        .and_then(|peer| peer.peer_id.parse::<PeerId>().ok())
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "PROPOSER_UNAVAILABLE",
                format!(
                    "scheduled proposer {} (node {}) is not connected or does not advertise api-forward-v1",
                    expected.signer_id, expected.node_id
                ),
            )
            .with_details(serde_json::json!({
                "expected_signer_id": expected.signer_id,
                "expected_node_id": expected.node_id,
                "round": round,
            }))
        })?;
    Ok((peer_id, expected))
}

fn spawn_remote_api_response<T>(
    cmd_tx: mpsc::Sender<NodeCommand>,
    channel: request_response::ResponseChannel<P2pSyncResponse>,
    kind: ForwardedApiKind,
    reply: oneshot::Receiver<Result<T, ApiError>>,
) where
    T: serde::Serialize + Send + 'static,
{
    tokio::spawn(async move {
        let result = reply.await.unwrap_or_else(|_| {
            Err(ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "NODE_COMMAND_DROPPED",
                "the scheduled proposer dropped the forwarded request",
            ))
        });
        let response = P2pSyncResponse::ForwardedApiResult {
            kind,
            result: forwarded_api_result(result),
        };
        let _ = cmd_tx
            .send(NodeCommand::SendP2pResponse { channel, response })
            .await;
    });
}

#[derive(Clone)]
pub struct NodeHandle {
    pub config: NodeConfig,
    pub identity: NodeIdentity,
    pub cmd_tx: mpsc::Sender<NodeCommand>,
    pub shared_state: Arc<RwLock<NetworkLedgerState>>,
    pub shared_peers: Arc<RwLock<PeerRegistry>>,
    pub shared_membership: Arc<RwLock<SignerMembership>>,
    pub shared_equivocations: Arc<RwLock<Vec<EquivocationEvidence>>>,
    pub storage: StorageDatabase,
    pub storage_healthy: Arc<AtomicBool>,
    pub equivocation_store_healthy: Arc<AtomicBool>,
    pub current_round: Arc<AtomicU64>,
    pub metrics: Arc<NodeMetrics>,
    pub ws_tx: broadcast::Sender<NetworkWsEvent>,
    pub genesis: GenesisConfig,
    pub listen_addrs: Arc<RwLock<Vec<String>>>,
}

#[async_trait]
impl NetworkNodeBackend for NodeHandle {
    async fn health_report(&self) -> serde_json::Value {
        let state = self.shared_state.read().await;
        let peers = self.shared_peers.read().await;
        let equivocations = self.shared_equivocations.read().await;
        let wal_ok = self.storage.check_health().is_ok();
        let storage_ok = self.storage_healthy.load(Ordering::Relaxed) && wal_ok;
        let eq_ok = self.equivocation_store_healthy.load(Ordering::Relaxed);
        let state_root_res = state.compute_state_root();
        let healthy = storage_ok && eq_ok && state_root_res.is_ok();
        let state_root = match state_root_res {
            Ok(root) => root,
            Err(e) => {
                tracing::error!(error = %e, "compute_state_root failed in health_report");
                String::new()
            }
        };
        let ready = healthy
            && (state.height > 0
                || peers.connected_count() > 0
                || !self.config.enable_p2p
                || self.config.bootstrap_peers.is_empty());
        let report = NodeHealthReport {
            healthy,
            ready,
            node_id: self.identity.node_id.clone(),
            peer_id: self.identity.libp2p_peer_id.to_string(),
            network_id: self.config.network_id.clone(),
            profile: self.config.profile,
            node_kind: self.config.node_kind,
            height: state.height,
            state_root,
            connected_peers: peers.connected_count(),
            signer_active: self.config.enable_signer,
            storage_ok,
            wal_consistency_ok: wal_ok,
            equivocation_store_ok: eq_ok,
            equivocation_count: equivocations.len(),
            key_storage_mode: self.identity.storage_security_mode.clone(),
            verification_status: if healthy {
                VerificationStatus::Verified
            } else {
                VerificationStatus::Invalid
            },
            api_enabled: self.config.enable_public_api,
            p2p_enabled: self.config.enable_p2p,
            protocol_version: self.config.protocol_version.clone(),
            kernel_version: format!("evechain-node/{}", env!("CARGO_PKG_VERSION")),
        };
        serde_json::to_value(report).unwrap_or_else(|e| {
            serde_json::json!({
                "healthy": false,
                "ready": false,
                "verification_status": "INVALID",
                "error": format!("serialize health report failed: {e}")
            })
        })
    }

    async fn ready_report(&self) -> (bool, serde_json::Value) {
        let state = self.shared_state.read().await;
        let peers = self.shared_peers.read().await;
        let wal_ok = self.storage.check_health().is_ok();
        let storage_ok = self.storage_healthy.load(Ordering::Relaxed) && wal_ok;
        let eq_ok = self.equivocation_store_healthy.load(Ordering::Relaxed);
        let ready = storage_ok
            && eq_ok
            && (!self.config.enable_p2p
                || self.config.bootstrap_peers.is_empty()
                || peers.connected_count() > 0
                || state.height > 0);
        (
            ready,
            serde_json::json!({
                "ready": ready,
                "storage_ok": storage_ok,
                "wal_consistency_ok": wal_ok,
                "equivocation_store_ok": eq_ok,
                "node_id": self.identity.node_id,
                "network_id": self.config.network_id,
                "height": state.height,
                "connected_peers": peers.connected_count(),
            }),
        )
    }

    async fn metrics_prometheus(&self) -> String {
        let state = self.shared_state.read().await;
        let peers = self.shared_peers.read().await;
        let membership = self.shared_membership.read().await;
        self.metrics.render_prometheus(
            &self.config.network_id,
            &self.identity.node_id,
            state.height,
            state.events.len(),
            peers.connected_count(),
            membership.active_signers().len(),
        )
    }

    async fn network_info(&self) -> serde_json::Value {
        let state = self.shared_state.read().await;
        let addrs = self.listen_addrs.read().await;
        let membership = self.shared_membership.read().await;
        let state_root = state.compute_state_root().ok();
        let round = self.current_round.load(Ordering::Relaxed);
        let expected_proposer_signer_id = proposer_for_round(&membership, round)
            .ok()
            .map(|signer| signer.signer_id);
        serde_json::json!({
            "network_id": self.config.network_id,
            "network_name": self.config.network_name,
            "profile": self.config.profile,
            "protocol_version": state.protocol_version,
            "web4_enabled": state.web4_enabled,
            "kernel_version": format!("evechain-node/{}", env!("CARGO_PKG_VERSION")),
            "genesis_commitment": state.genesis_commitment,
            "node_id": self.identity.node_id,
            "peer_id": self.identity.libp2p_peer_id.to_string(),
            "node_metadata": self.identity.node_metadata,
            "signer_id": self.identity.signer_id,
            "signer_metadata": self.identity.signer_metadata,
            "key_storage_mode": self.identity.storage_security_mode,
            "listen_addresses": *addrs,
            "advertised_addresses": self.config.advertised_addresses,
            "bootstrap_peers": self.config.bootstrap_peers,
            "discovery_mode": self.config.discovery_mode,
            "public_api_url": self.config.public_api_url,
            "height": state.height,
            "epoch": state.signer_epoch,
            "current_round": round,
            "expected_proposer_signer_id": expected_proposer_signer_id,
            "state_root": state_root,
            "event_history_root": state.event_history_root,
            "drain_policy": state.drain_policy,
            "quorum_threshold_bps": membership.quorum_threshold_bps(),
            "signer_count": membership.active_signers().len(),
            "allow_bootstrap_atlas": self.genesis.allow_bootstrap_atlas,
            "web4_enabled": self.genesis.web4_enabled,
        })
    }

    async fn network_status(&self) -> serde_json::Value {
        let state = self.shared_state.read().await;
        let peers = self.shared_peers.read().await;
        let membership = self.shared_membership.read().await;
        let wal_ok = self.storage.check_health().is_ok();
        let storage_ok = self.storage_healthy.load(Ordering::Relaxed) && wal_ok;
        let eq_ok = self.equivocation_store_healthy.load(Ordering::Relaxed);
        let round = self.current_round.load(Ordering::Relaxed);
        let expected_proposer_signer_id = proposer_for_round(&membership, round)
            .ok()
            .map(|signer| signer.signer_id);
        serde_json::json!({
            "network_id": self.config.network_id,
            "profile": self.config.profile,
            "protocol_version": self.config.protocol_version,
            "kernel_version": format!("evechain-node/{}", env!("CARGO_PKG_VERSION")),
            "node_id": self.identity.node_id,
            "peer_id": self.identity.libp2p_peer_id.to_string(),
            "genesis_commitment": state.genesis_commitment,
            "height": state.height,
            "epoch": state.signer_epoch,
            "current_round": round,
            "expected_proposer_signer_id": expected_proposer_signer_id,
            "logical_clock": state.logical_clock,
            "committed_events": state.events.len(),
            "certificates": state.certificates.len(),
            "connected_peers": peers.connected_count(),
            "participants": state.participants.len(),
            "spaces": state.spaces.len(),
            "regions": state.regions.len(),
            "wallets": state.wallets.len(),
            "tokens": state.tokens.len(),
            "contracts": state.contracts.len(),
            "loans": state.loans.len(),
            "programs": state.programs.len(),
            "active_signers": membership.active_signers().len(),
            "required_quorum_weight": membership.required_weight().unwrap_or(0),
            "total_signer_weight": membership.total_active_weight().unwrap_or(0),
            "state_root": state.compute_state_root().ok(),
            "event_history_root": state.event_history_root,
            "replay_hash": state.compute_replay_hash(),
            "storage_engine": "evechain-wal-json",
            "storage_ok": storage_ok,
            "wal_consistency_ok": wal_ok,
            "equivocation_store_ok": eq_ok,
        })
    }

    async fn state_snapshot(&self) -> NetworkLedgerState {
        self.shared_state.read().await.clone()
    }

    async fn ledger_events_page(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<evechain_api::state::LedgerEventPage, ApiError> {
        let state = self.shared_state.read().await;
        let total = state.events.len();
        let page = state.events.get(offset..).unwrap_or(&[]);
        let events: Vec<_> = page.iter().take(limit).cloned().collect();
        let next_offset = offset.saturating_add(events.len());
        let has_more = next_offset < total;
        Ok(evechain_api::state::LedgerEventPage {
            network_id: state.network_id.clone(),
            height: state.height,
            count: events.len(),
            total,
            offset,
            limit,
            has_more,
            next_offset: if has_more { Some(next_offset) } else { None },
            event_history_root: state.event_history_root.clone(),
            events,
        })
    }

    async fn list_peers_and_nodes(&self) -> serde_json::Value {
        let state = self.shared_state.read().await;
        let peers = self.shared_peers.read().await;
        let addrs = self.listen_addrs.read().await;
        let p2p_peers: Vec<_> = peers.peers.values().cloned().collect();
        let reg_nodes: Vec<_> = state.nodes.values().cloned().collect();
        serde_json::json!({
            "local_node": {
                "node_id": self.identity.node_id,
                "peer_id": self.identity.libp2p_peer_id.to_string(),
                "node_kind": self.config.node_kind,
                "listen_addresses": *addrs,
                "height": state.height,
            },
            "connected_p2p_peers": p2p_peers,
            "registered_nodes": reg_nodes,
        })
    }

    async fn get_node_details(&self, node_id: &str) -> Result<serde_json::Value, ApiError> {
        if node_id == self.identity.node_id {
            return Ok(self.health_report().await);
        }
        let state = self.shared_state.read().await;
        if let Some(n) = state.nodes.get(node_id) {
            return serde_json::to_value(n).map_err(|e| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "SERIALIZATION_ERROR",
                    format!("failed to serialize node record: {e}"),
                )
            });
        }
        let peers = self.shared_peers.read().await;
        if let Some(p) = peers
            .peers
            .values()
            .find(|p| p.node_id.as_deref() == Some(node_id) || p.peer_id == node_id)
        {
            return serde_json::to_value(p).map_err(|e| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "SERIALIZATION_ERROR",
                    format!("failed to serialize peer record: {e}"),
                )
            });
        }
        Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "NODE_NOT_FOUND",
            format!("node `{node_id}` not found"),
        ))
    }

    async fn connect_peer(&self, multiaddr: &str) -> Result<serde_json::Value, ApiError> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(NodeCommand::ConnectPeer {
                multiaddr: multiaddr.to_string(),
                reply: tx,
            })
            .await
            .map_err(|_| {
                ApiError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "NODE_STOPPED",
                    "node runtime stopped",
                )
            })?;
        rx.await.map_err(|_| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "CHANNEL_CLOSED",
                "command dropped",
            )
        })?
    }

    async fn issue_challenge(&self) -> Result<ParticipantChallenge, ApiError> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(NodeCommand::IssueChallenge {
                forward_hops: 0,
                reply: tx,
            })
            .await
            .map_err(|_| {
                ApiError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "NODE_STOPPED",
                    "node runtime stopped",
                )
            })?;
        rx.await.map_err(|_| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "CHANNEL_CLOSED",
                "command dropped",
            )
        })?
    }

    async fn join_participant(
        &self,
        req: JoinNetworkRequest,
    ) -> Result<serde_json::Value, ApiError> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(NodeCommand::JoinParticipant {
                req,
                forward_hops: 0,
                reply: tx,
            })
            .await
            .map_err(|_| {
                ApiError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "NODE_STOPPED",
                    "node runtime stopped",
                )
            })?;
        rx.await.map_err(|_| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "CHANNEL_CLOSED",
                "command dropped",
            )
        })?
    }

    async fn submit_program(
        &self,
        req: SubmitProgramRequest,
    ) -> Result<ProgramSubmission, ApiError> {
        self.metrics
            .programs_submitted
            .fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(NodeCommand::SubmitProgram {
                req,
                forward_hops: 0,
                reply: tx,
            })
            .await
            .map_err(|_| {
                ApiError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "NODE_STOPPED",
                    "node runtime stopped",
                )
            })?;
        let res = rx.await.map_err(|_| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "CHANNEL_CLOSED",
                "command dropped",
            )
        })?;
        if res.is_err() {
            self.metrics.programs_failed.fetch_add(1, Ordering::Relaxed);
        }
        res
    }

    async fn submit_signed_operation(
        &self,
        req: SignedOperationHttpRequest,
    ) -> Result<TransactionReceipt, ApiError> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(NodeCommand::SubmitSignedOp {
                req: Box::new(req),
                forward_hops: 0,
                reply: tx,
            })
            .await
            .map_err(|_| {
                ApiError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "NODE_STOPPED",
                    "node runtime stopped",
                )
            })?;
        rx.await.map_err(|_| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "CHANNEL_CLOSED",
                "command dropped",
            )
        })?
    }

    async fn consensus_status(&self) -> serde_json::Value {
        let state = self.shared_state.read().await;
        let membership = self.shared_membership.read().await;
        let equivocations = self.shared_equivocations.read().await;
        let round = self.current_round.load(Ordering::Relaxed);
        let expected_proposer_signer_id = proposer_for_round(&membership, round)
            .ok()
            .map(|signer| signer.signer_id);
        serde_json::json!({
            "profile": self.config.profile,
            "protocol_version": self.config.protocol_version,
            "network_id": self.config.network_id,
            "genesis_commitment": state.genesis_commitment,
            "height": state.height,
            "epoch": state.signer_epoch,
            "current_round": round,
            "expected_proposer_signer_id": expected_proposer_signer_id,
            "signer_set_hash": compute_signer_set_hash(&state.signers).ok(),
            "genesis_epoch": self.genesis.genesis_epoch,
            "genesis_signers": self.genesis.initial_signers,
            "signer_membership_history": state.signer_membership_history,
            "quorum_threshold_bps": membership.quorum_threshold_bps(),
            "required_weight": membership.required_weight().unwrap_or(0),
            "total_active_weight": membership.total_active_weight().unwrap_or(0),
            "signers": membership.all_signers(),
            "certificate_count": state.certificates.len(),
            "equivocation_count": equivocations.len(),
            "equivocations": *equivocations,
            "equivocation_store_ok": self.equivocation_store_healthy.load(Ordering::Relaxed),
            "proposals_committed": self.metrics.proposals_committed.load(Ordering::Relaxed),
            "proposals_rejected": self.metrics.proposals_rejected.load(Ordering::Relaxed),
            "supports_cast": self.metrics.supports_cast.load(Ordering::Relaxed),
        })
    }

    async fn verify_ledger_proofs(&self) -> Result<LedgerProofReport, ApiError> {
        let state = self.shared_state.read().await;
        evechain_core::ledger::build_verified_ledger_proof_report(&state, Some(&self.genesis))
            .map_err(ApiError::from)
    }

    async fn verify_replay(&self) -> Result<ReplayVerificationReport, ApiError> {
        let state = self.shared_state.read().await;
        evechain_core::replay::verify_replay_equivalence(&state, &self.genesis)
            .map_err(ApiError::from)
    }

    async fn verify_token_supply(
        &self,
        token_id: &str,
    ) -> Result<SupplyConservationBreakdown, ApiError> {
        let state = self.shared_state.read().await;
        evechain_core::supply::compute_token_supply_breakdown(&state, token_id)
            .map_err(ApiError::from)
    }

    async fn list_equivocations(&self) -> Vec<EquivocationEvidence> {
        self.shared_equivocations.read().await.clone()
    }

    async fn verify_reconstruction(
        &self,
        entity_kind: &str,
        entity_id: &str,
    ) -> Result<ReconstructionReport, ApiError> {
        let state = self.shared_state.read().await;
        evechain_core::reconstruction::reconstruct_entity(
            &state,
            &self.genesis,
            entity_kind,
            entity_id,
        )
        .map_err(ApiError::from)
    }

    fn subscribe_ws(&self) -> broadcast::Receiver<NetworkWsEvent> {
        self.ws_tx.subscribe()
    }
}

pub fn build_genesis_from_config(
    cfg: &NodeConfig,
    identity: &NodeIdentity,
) -> VResult<GenesisConfig> {
    let mut signers = cfg.genesis_signers.clone();
    if signers.is_empty() && cfg.enable_signer {
        if let (Some(vid), Some(vmeta)) = (&identity.signer_id, &identity.signer_metadata) {
            signers.push(ConsensusSigner {
                signer_id: vid.clone(),
                node_id: identity.node_id.clone(),
                signer_pubkey_hex: vmeta.public_key_hex.clone(),
                weight: 100,
                active: true,
                joined_epoch: 1,
            });
        }
    }
    if cfg.web4_enabled == Some(false) {
        return Err(EvechainError::ProfileMismatch(
            "new network genesis cannot disable Web4; load the original shared genesis to run a historical pre-Web4 network".to_string(),
        ));
    }
    let params = NetworkConsensusParameters::with_quorum_threshold_bps(cfg.quorum_threshold_bps)?;
    let mut g =
        GenesisConfig::for_profile(cfg.profile, &cfg.network_id, &cfg.network_name, signers)
            .with_web4_enabled(true)
            .with_drain_policy(cfg.drain_policy.clone())
            .with_consensus_parameters(params)?;
    if let Some(allow) = cfg.allow_bootstrap_atlas {
        if cfg.profile == NetworkProfile::Live && allow {
            return Err(EvechainError::Authorization(
                "allow_bootstrap_atlas cannot be enabled in LIVE".to_string(),
            ));
        }
        g.allow_bootstrap_atlas = allow;
    }
    g.validate()?;
    Ok(g)
}

fn requires_shared_genesis(profile: NetworkProfile) -> bool {
    matches!(profile, NetworkProfile::Beta | NetworkProfile::Live)
}

pub async fn start_node_runtime(
    cfg: NodeConfig,
    explicit_genesis: Option<GenesisConfig>,
    shutdown: ShutdownSignal,
) -> Result<
    (NodeHandle, tokio::task::JoinHandle<VResult<()>>),
    Box<dyn std::error::Error + Send + Sync>,
> {
    cfg.validate()?;
    if requires_shared_genesis(cfg.profile)
        && explicit_genesis.is_none()
        && cfg.genesis_signers.is_empty()
    {
        return Err(Box::new(EvechainError::Validation(format!(
            "{} profile requires a shared genesis_file or a configured genesis_signers set; per-node key-derived genesis is sandbox-only",
            cfg.profile.as_str()
        ))));
    }
    let passphrase = cfg.resolve_key_passphrase()?;
    let id_opts = crate::identity::NodeIdentityLoadOptions {
        profile: cfg.profile,
        passphrase,
        kdf_params: None,
        allow_plaintext_key_fallback: false,
        external_node_signer: None,
        external_signer_provider: None,
        transport_key_path: None,
    };
    let identity = NodeIdentity::load_or_create_secure(
        &cfg.node_identity_path,
        cfg.signer_key_path.as_deref(),
        cfg.signer_id.as_deref(),
        cfg.enable_signer,
        &id_opts,
    )?;

    let genesis = match explicit_genesis {
        Some(g) => g,
        None => build_genesis_from_config(&cfg, &identity)?,
    };
    cfg.validate_against_genesis(&genesis)?;
    let (storage, recovered_state, recovery_report) =
        StorageDatabase::open_and_recover(&cfg.storage_path, &genesis)?;
    let mut equivocation_store = EquivocationStore::open(&cfg.storage_path)?;

    tracing::info!(
        node_id = %identity.node_id,
        peer_id = %identity.libp2p_peer_id,
        network_id = %cfg.network_id,
        height = recovery_report.final_height,
        events = recovery_report.wal_events_verified,
        key_mode = %identity.storage_security_mode,
        "recovered durable node state"
    );

    let active_signers = if recovered_state.signers.is_empty() {
        genesis.initial_signers.clone()
    } else {
        recovered_state.signers.clone()
    };
    let membership = SignerMembership::try_new_with_parameters(
        active_signers,
        recovered_state.consensus_parameters.clone(),
    )?;
    let mut round_tracker = RoundChangeTracker::new(1);
    for support in equivocation_store.round_change_supports(
        &cfg.network_id,
        &recovered_state.genesis_commitment,
        recovered_state.height.saturating_add(1),
    ) {
        round_tracker.observe_support(
            &recovered_state,
            &membership,
            &mut equivocation_store,
            support,
            now_ms(),
        )?;
    }
    let current_round = Arc::new(AtomicU64::new(round_tracker.current_round()));
    let engine = ProtocolEngine::from_restored(genesis.clone(), recovered_state.clone());

    let shared_state = Arc::new(RwLock::new(recovered_state));
    let shared_peers = Arc::new(RwLock::new(PeerRegistry::default()));
    let shared_membership = Arc::new(RwLock::new(membership));
    let shared_equivocations = Arc::new(RwLock::new(equivocation_store.evidence().to_vec()));
    let storage_healthy = Arc::new(AtomicBool::new(storage.check_health().is_ok()));
    let equivocation_store_healthy =
        Arc::new(AtomicBool::new(equivocation_store.check_health().is_ok()));
    let metrics = Arc::new(NodeMetrics::default());
    let (ws_tx, _) = broadcast::channel(512);
    let (cmd_tx, cmd_rx) = mpsc::channel(256);
    let listen_addrs = Arc::new(RwLock::new(cfg.p2p_listen_addresses.clone()));

    let handle = NodeHandle {
        config: cfg.clone(),
        identity: identity.clone(),
        cmd_tx: cmd_tx.clone(),
        shared_state: shared_state.clone(),
        shared_peers: shared_peers.clone(),
        shared_membership: shared_membership.clone(),
        shared_equivocations: shared_equivocations.clone(),
        storage: storage.clone(),
        storage_healthy: storage_healthy.clone(),
        equivocation_store_healthy: equivocation_store_healthy.clone(),
        current_round: current_round.clone(),
        metrics: metrics.clone(),
        ws_tx: ws_tx.clone(),
        genesis: genesis.clone(),
        listen_addrs: listen_addrs.clone(),
    };

    let task = tokio::spawn(run_node_loop(
        cfg,
        identity,
        genesis,
        engine,
        storage,
        equivocation_store,
        storage_healthy,
        equivocation_store_healthy,
        round_tracker,
        current_round,
        shared_state,
        shared_peers,
        shared_membership,
        shared_equivocations,
        metrics,
        ws_tx,
        listen_addrs,
        cmd_tx.clone(),
        cmd_rx,
        shutdown,
    ));

    Ok((handle, task))
}

#[allow(clippy::too_many_arguments)]
async fn run_node_loop(
    cfg: NodeConfig,
    identity: NodeIdentity,
    genesis: GenesisConfig,
    mut engine: ProtocolEngine,
    storage: StorageDatabase,
    mut equivocation_store: EquivocationStore,
    storage_healthy: Arc<AtomicBool>,
    equivocation_store_healthy: Arc<AtomicBool>,
    mut round_tracker: RoundChangeTracker,
    current_round: Arc<AtomicU64>,
    shared_state: Arc<RwLock<NetworkLedgerState>>,
    shared_peers: Arc<RwLock<PeerRegistry>>,
    shared_membership: Arc<RwLock<SignerMembership>>,
    shared_equivocations: Arc<RwLock<Vec<EquivocationEvidence>>>,
    metrics: Arc<NodeMetrics>,
    ws_tx: broadcast::Sender<NetworkWsEvent>,
    listen_addrs: Arc<RwLock<Vec<String>>>,
    cmd_tx: mpsc::Sender<NodeCommand>,
    mut cmd_rx: mpsc::Receiver<NodeCommand>,
    shutdown: ShutdownSignal,
) -> VResult<()> {
    let agent = PeerRegistry::parse_agent_header(
        cfg.profile,
        &cfg.network_id,
        &engine.state.genesis_commitment,
        &identity.node_id,
        engine.state.height,
    );
    // Domain-separate gossip by profile and the exact genesis commitment so
    // same-named twin networks never share the consensus topic.
    let consensus_topic = gossipsub::IdentTopic::new(format!(
        "vnetwork/{}/{}/consensus",
        cfg.profile.as_str().to_ascii_lowercase(),
        engine.state.genesis_commitment,
    ));
    let mut swarm = libp2p::SwarmBuilder::with_existing_identity(identity.libp2p_keypair.clone())
        .with_tokio()
        .with_tcp(
            libp2p::tcp::Config::default(),
            libp2p::noise::Config::new,
            libp2p::yamux::Config::default,
        )
        .expect("tcp/noise/yamux init")
        .with_dns()
        .expect("dns init")
        .with_relay_client(libp2p::noise::Config::new, libp2p::yamux::Config::default)
        .expect("relay client")
        .with_behaviour(|key, relay_client| {
            build_behaviour(key, relay_client, agent.clone()).expect("behaviour init")
        })
        .expect("swarm build")
        .with_swarm_config(|c| c.with_idle_connection_timeout(Duration::from_secs(120)))
        .build();

    if cfg.enable_p2p {
        let _ = swarm.behaviour_mut().gossipsub.subscribe(&consensus_topic);
        let listen_addrs = parse_listen_multiaddrs(&cfg.p2p_listen_addresses)?;
        for addr in listen_addrs {
            if let Err(error) = swarm.listen_on(addr.clone()) {
                shutdown.trigger();
                return Err(EvechainError::Storage(format!(
                    "failed to bind configured P2P listen multiaddress {addr}: {error}"
                )));
            }
        }

        for raw in &cfg.advertised_addresses {
            let addr: Multiaddr = raw.parse().map_err(|error| {
                EvechainError::Validation(format!(
                    "invalid advertised P2P multiaddress '{raw}': {error}"
                ))
            })?;
            swarm.add_external_address(addr.clone());
            tracing::info!(%addr, "registered externally advertised P2P address");
        }

        if cfg.discovery_mode != "none" {
            let boot_addrs = parse_bootstrap_multiaddrs(&cfg.bootstrap_peers)?;
            for ma in boot_addrs {
                if let Some(peer_id) = extract_peer_id(&ma) {
                    if peer_id != identity.libp2p_peer_id {
                        swarm
                            .behaviour_mut()
                            .kademlia
                            .add_address(&peer_id, ma.clone());
                        if let Err(error) = swarm.dial(ma.clone()) {
                            tracing::warn!(%ma, %error, "failed to dial configured bootstrap peer");
                        }
                    }
                } else if let Err(error) = swarm.dial(ma.clone()) {
                    tracing::warn!(%ma, %error, "failed to dial configured bootstrap address");
                }
            }
        }

        if matches!(cfg.discovery_mode.as_str(), "hybrid" | "kademlia") {
            if let Err(error) = swarm.behaviour_mut().kademlia.bootstrap() {
                tracing::debug!(%error, discovery_mode = %cfg.discovery_mode, "Kademlia bootstrap deferred until a peer is connected");
            }
        }
    }

    let mut quorum_tracker = QuorumTracker::new();
    let mut pending_proposals: BTreeMap<String, ConsensusProposal> = BTreeMap::new();
    let mut pending_waiters: BTreeMap<String, PendingWaiter> = BTreeMap::new();
    let mut pending_api_forwards: HashMap<request_response::OutboundRequestId, PendingApiForward> =
        HashMap::new();
    let mut connected_peer_ids: BTreeSet<PeerId> = BTreeSet::new();
    let mut peer_gossip_windows: HashMap<PeerId, VecDeque<Instant>> = HashMap::new();
    let mut peer_gossip_violations: HashMap<PeerId, VecDeque<Instant>> = HashMap::new();
    let mut global_gossip_window: VecDeque<Instant> = VecDeque::new();
    let mut buffered_commits: BTreeMap<u64, CommittedProposalRecord> = BTreeMap::new();
    let mut round_deadline_ms: Option<u64> = None;
    let mut shutdown_rx = shutdown.subscribe();
    let mut tick = tokio::time::interval(Duration::from_millis(200));

    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    tracing::info!(node_id = %identity.node_id, "shutting down node loop");
                    break;
                }
            }
            _ = tick.tick() => {
                retry_due_gossip_deliveries(&mut swarm, metrics.as_ref(), Instant::now());
                let now = now_ms();
                // Timeout any pending consensus rounds that failed to reach quorum
                let expired_ids: Vec<String> = pending_waiters
                    .iter()
                    .filter(|(_, w)| now >= w.deadline_ms)
                    .map(|(k, _)| k.clone())
                    .collect();
                for pid in expired_ids {
                    if let Some(w) = pending_waiters.remove(&pid) {
                        metrics.proposals_rejected.fetch_add(1, Ordering::Relaxed);
                        let err_msg = format!(
                            "consensus quorum not reached for proposal {} (supports={}/{})",
                            pid,
                            quorum_tracker.support_count(&pid),
                            shared_membership.read().await.active_signers().len()
                        );
                        match &w.kind {
                            PendingKind::Program { program_id, .. } => {
                                if let Some(sub) = engine.state.programs.get_mut(program_id) {
                                    sub.status = ProgramLifecycleStatus::Rejected;
                                    sub.error_message = Some(err_msg.clone());
                                    sub.updated_at_ms = now;
                                }
                                if let Some(tx) = engine.state.transactions.get_mut(program_id) {
                                    tx.status = ProgramLifecycleStatus::Rejected;
                                    tx.error = Some(err_msg.clone());
                                }
                                if let Err(e) = storage.persist_metadata_only(&engine.state) {
                                    storage_healthy.store(false, Ordering::Relaxed);
                                    tracing::error!(proposal_id = %pid, error = %e, "failed to persist rejected program metadata");
                                } else {
                                    *shared_state.write().await = engine.state.clone();
                                }
                            }
                            PendingKind::Join { receipt, .. } => {
                                if let Some(tx) = engine.state.transactions.get_mut(&receipt.tx_id) {
                                    tx.status = ProgramLifecycleStatus::Rejected;
                                    tx.error = Some(err_msg.clone());
                                }
                                if let Err(e) = storage.persist_metadata_only(&engine.state) {
                                    storage_healthy.store(false, Ordering::Relaxed);
                                    tracing::error!(proposal_id = %pid, error = %e, "failed to persist rejected join metadata");
                                } else {
                                    *shared_state.write().await = engine.state.clone();
                                }
                            }
                            PendingKind::Transaction { tx_id, .. } => {
                                if let Some(tx) = engine.state.transactions.get_mut(tx_id) {
                                    tx.status = ProgramLifecycleStatus::Rejected;
                                    tx.error = Some(err_msg.clone());
                                }
                                if let Err(e) = storage.persist_metadata_only(&engine.state) {
                                    storage_healthy.store(false, Ordering::Relaxed);
                                    tracing::error!(proposal_id = %pid, error = %e, "failed to persist rejected transaction metadata");
                                } else {
                                    *shared_state.write().await = engine.state.clone();
                                }
                            }
                        }
                        let api_err = ApiError::new(
                            StatusCode::SERVICE_UNAVAILABLE,
                            "INSUFFICIENT_QUORUM",
                            err_msg,
                        );
                        match w.kind {
                            PendingKind::Join { reply, .. } => { let _ = reply.send(Err(api_err)); }
                            PendingKind::Program { reply, .. } => { let _ = reply.send(Err(api_err)); }
                            PendingKind::Transaction { reply, .. } => { let _ = reply.send(Err(api_err)); }
                        }
                    }
                    pending_proposals.remove(&pid);
                    quorum_tracker.remove_proposal(&pid);
                }

                if round_deadline_ms.is_some_and(|deadline| now >= deadline) {
                    round_deadline_ms = None;
                    let state = engine.state.clone();
                    let membership = shared_membership.read().await.clone();
                    if let (Some(signer_id), Some(signer_provider)) =
                        (&identity.signer_id, &identity.signer_provider)
                    {
                        match round_tracker.sign_local_support(
                            &state,
                            &membership,
                            signer_id,
                            signer_provider.as_ref(),
                            &mut equivocation_store,
                            now,
                        ) {
                            Ok((support, advanced_round)) => {
                                equivocation_store_healthy.store(true, Ordering::Relaxed);
                                broadcast_gossip_and_direct(
                                    metrics.as_ref(),
                                    &cfg,
                                    &mut swarm,
                                    &consensus_topic,
                                    &connected_peer_ids,
                                    P2pGossipMessage::Support(support.clone()),
                                    P2pSyncRequest::RelaySupport(support),
                                );
                                if let Some(round) = advanced_round {
                                    current_round.store(round, Ordering::Relaxed);
                                    pending_proposals.clear();
                                    quorum_tracker.clear_pending();
                                    tracing::info!(node_id = %identity.node_id, height = state.height + 1, round, "consensus round advanced after quorum-backed round change");
                                } else {
                                    // Retry dissemination of the same durable Support if peers
                                    // were temporarily unreachable; the signer never signs twice.
                                    round_deadline_ms = Some(now + consensus_timeout_ms());
                                }
                            }
                            Err(e) => {
                                if matches!(e, EvechainError::Storage(_)) {
                                    equivocation_store_healthy.store(false, Ordering::Relaxed);
                                }
                                tracing::warn!(node_id = %identity.node_id, error = %e, "failed to create or broadcast round-change Support");
                                round_deadline_ms = Some(now + consensus_timeout_ms());
                            }
                        }
                    } else {
                        pending_proposals.clear();
                        quorum_tracker.clear_pending();
                    }
                }

                // Request sync from connected peers periodically if behind or on tick
                if cfg.enable_p2p && !connected_peer_ids.is_empty() {
                    match engine.state.compute_state_root() {
                        Ok(root) => {
                            let msg = P2pGossipMessage::Heartbeat {
                                node_id: identity.node_id.clone(),
                                height: engine.state.height,
                                state_root: root,
                                timestamp_ms: now,
                            };
                            if let Ok(bytes) = serde_json::to_vec(&msg) {
                                let _ = swarm.behaviour_mut().gossipsub.publish(consensus_topic.clone(), bytes);
                            }
                        }
                        Err(e) => {
                            tracing::error!(error = %e, "failed to compute state root for P2P heartbeat");
                        }
                    }
                }
            }
            Some(cmd) = cmd_rx.recv() => {
                let now = now_ms();
                match cmd {
                    NodeCommand::SendP2pResponse { channel, response } => {
                        if swarm.behaviour_mut().sync.send_response(channel, response).is_err() {
                            tracing::debug!("forwarded API response channel was already closed");
                        }
                    }
                    NodeCommand::ConnectPeer { multiaddr, reply } => {
                        match multiaddr.parse::<Multiaddr>() {
                            Ok(ma) => {
                                if let Err(err) = crate::config::validate_peer_dial_multiaddr(
                                    &ma,
                                    cfg.profile,
                                    cfg.allow_local_p2p,
                                ) {
                                    let _ = reply.send(Err(ApiError::new(
                                        StatusCode::FORBIDDEN,
                                        "PEER_ADDR_FORBIDDEN",
                                        err.to_string(),
                                    )));
                                    continue;
                                }
                                if let Some(pid) = extract_peer_id(&ma) {
                                    swarm.behaviour_mut().kademlia.add_address(&pid, ma.clone());
                                }
                                match swarm.dial(ma.clone()) {
                                    Ok(_) => {
                                        let _ = reply.send(Ok(serde_json::json!({
                                            "dialing": multiaddr,
                                            "local_peer_id": identity.libp2p_peer_id.to_string(),
                                        })));
                                    }
                                    Err(e) => {
                                        let _ = reply.send(Err(ApiError::new(
                                            StatusCode::BAD_REQUEST,
                                            "DIAL_ERROR",
                                            format!("failed to dial {multiaddr}: {e}"),
                                        )));
                                    }
                                }
                            }
                            Err(e) => {
                                let _ = reply.send(Err(ApiError::new(
                                    StatusCode::BAD_REQUEST,
                                    "INVALID_MULTIADDR",
                                    format!("invalid multiaddr: {e}"),
                                )));
                            }
                        }
                    }
                    NodeCommand::IssueChallenge { forward_hops, reply } => {
                        let membership = shared_membership.read().await.clone();
                        let round = current_round.load(Ordering::Relaxed);
                        let expected = match proposer_for_round(&membership, round) {
                            Ok(signer) => signer.clone(),
                            Err(error) => {
                                let _ = reply.send(Err(ApiError::from(error)));
                                continue;
                            }
                        };
                        let local_is_proposer =
                            identity.signer_id.as_deref() == Some(expected.signer_id.as_str())
                                && identity.signer_provider.is_some();

                        if !local_is_proposer {
                            if !api_forward_capacity_available(pending_api_forwards.len()) {
                                let _ = reply.send(Err(pending_capacity_error(
                                    "API forwarding queue",
                                    MAX_PENDING_API_FORWARDS,
                                )));
                                continue;
                            }
                            if forward_hops >= MAX_API_FORWARD_HOPS {
                                let _ = reply.send(Err(ApiError::new(
                                    StatusCode::SERVICE_UNAVAILABLE,
                                    "PROPOSER_FORWARD_LIMIT",
                                    "the scheduled proposer changed during challenge forwarding; retry the request",
                                )));
                                continue;
                            }
                            match scheduled_proposer_peer(
                                &membership,
                                &shared_peers,
                                round,
                                &identity.node_id,
                            )
                            .await
                            {
                                Ok((peer_id, _)) => {
                                    let request_id = swarm.behaviour_mut().sync.send_request(
                                        &peer_id,
                                        P2pSyncRequest::RelayIssueChallenge {
                                            network_id: cfg.network_id.clone(),
                                            forward_hops: forward_hops.saturating_add(1),
                                        },
                                    );
                                    pending_api_forwards.insert(
                                        request_id,
                                        PendingApiForward::Challenge(reply),
                                    );
                                }
                                Err(error) => {
                                    let _ = reply.send(Err(error));
                                }
                            }
                            continue;
                        }

                        let challenge = engine.issue_challenge(now);
                        *shared_state.write().await = engine.state.clone();
                        let _ = reply.send(Ok(challenge));
                    }
                    NodeCommand::JoinParticipant { req, forward_hops, reply } => {
                        if let Err(error) = verify_join_request_proof(&engine.state, &req, now) {
                            let _ = reply.send(Err(ApiError::from(error)));
                            continue;
                        }

                        let membership = shared_membership.read().await.clone();
                        let round = current_round.load(Ordering::Relaxed);
                        let expected = match proposer_for_round(&membership, round) {
                            Ok(signer) => signer.clone(),
                            Err(error) => {
                                let _ = reply.send(Err(ApiError::from(error)));
                                continue;
                            }
                        };
                        let local_is_proposer =
                            identity.signer_id.as_deref() == Some(expected.signer_id.as_str())
                                && identity.signer_provider.is_some();

                        if !local_is_proposer {
                            if !api_forward_capacity_available(pending_api_forwards.len()) {
                                let _ = reply.send(Err(pending_capacity_error(
                                    "API forwarding queue",
                                    MAX_PENDING_API_FORWARDS,
                                )));
                                continue;
                            }
                            if forward_hops >= MAX_API_FORWARD_HOPS {
                                let error = ApiError::new(
                                    StatusCode::SERVICE_UNAVAILABLE,
                                    "PROPOSER_FORWARD_LIMIT",
                                    "the scheduled proposer changed during request forwarding; retry against the public RPC endpoint",
                                );
                                let _ = reply.send(Err(error));
                                continue;
                            }
                            match scheduled_proposer_peer(
                                &membership,
                                &shared_peers,
                                round,
                                &identity.node_id,
                            ).await {
                                Ok((peer_id, _)) => {
                                    let request_id = swarm.behaviour_mut().sync.send_request(
                                        &peer_id,
                                        P2pSyncRequest::RelayJoinParticipant {
                                            network_id: cfg.network_id.clone(),
                                            forward_hops: forward_hops.saturating_add(1),
                                            request: Box::new(req),
                                        },
                                    );
                                    pending_api_forwards.insert(
                                        request_id,
                                        PendingApiForward::Join(reply),
                                    );
                                }
                                Err(error) => {
                                    match validate_join_request_for_round_change(&engine.state, &req, now) {
                                        Ok(()) => {
                                            arm_round_change_deadline(&mut round_deadline_ms, now);
                                            let _ = reply.send(Err(error));
                                        }
                                        Err(validation_error) => {
                                            let _ = reply.send(Err(ApiError::from(validation_error)));
                                        }
                                    }
                                }
                            }
                            continue;
                        }

                        if !node_proposal_capacity_available(
                            pending_proposals.len(),
                            pending_waiters.len(),
                        ) {
                            let _ = reply.send(Err(pending_capacity_error(
                                "consensus proposal/waiter queue",
                                MAX_PENDING_PROPOSALS.min(MAX_PENDING_WAITERS),
                            )));
                            continue;
                        }
                        let (signer_id, signer_provider) =
                            (&identity.signer_id, &identity.signer_provider)
                                .into_opt_pair()
                                .expect("scheduled proposer must have its configured signer key");
                        match engine.stage_participant_join(&req, signer_id, |b| signer_provider.sign(b), now) {
                            Ok((participant, node, mut proposal, receipt)) => {
                                if let Err(error) = bind_proposal_to_round(
                                    &mut proposal,
                                    round,
                                    signer_id,
                                    signer_provider.as_ref(),
                                    &membership,
                                ) {
                                    let _ = reply.send(Err(ApiError::from(error)));
                                    continue;
                                }
                                if let Err(e) = quorum_tracker.register_proposal(proposal.clone()) {
                                    let _ = reply.send(Err(ApiError::from(e)));
                                    continue;
                                }
                                let pid = proposal.proposal_id.clone();
                                pending_proposals.insert(pid.clone(), proposal.clone());
                                pending_waiters.insert(
                                    pid.clone(),
                                    PendingWaiter {
                                        _proposal_id: pid.clone(),
                                        kind: PendingKind::Join {
                                            participant: Box::new(participant),
                                            node,
                                            receipt: Box::new(receipt),
                                            reply,
                                        },
                                        deadline_ms: now + consensus_timeout_ms(),
                                    },
                                );
                                process_new_proposal(
                                    &cfg,
                                    &identity,
                                    &genesis,
                                    &mut engine,
                                    &storage,
                                    &mut equivocation_store,
                                    &storage_healthy,
                                    &equivocation_store_healthy,
                                    &shared_state,
                                    &shared_membership,
                                    &shared_equivocations,
                                    &metrics,
                                    &ws_tx,
                                    &mut swarm,
                                    &consensus_topic,
                                    &connected_peer_ids,
                                    &mut quorum_tracker,
                                    &mut round_tracker,
                                    &current_round,
                                    &mut pending_proposals,
                                    &mut pending_waiters,
                                    &mut round_deadline_ms,
                                    proposal,
                                    now,
                                )
                                .await;
                            }
                            Err(e) => {
                                let _ = reply.send(Err(ApiError::from(e)));
                            }
                        }
                    }
                    NodeCommand::SubmitProgram { req, forward_hops, reply } => {
                        let membership = shared_membership.read().await.clone();
                        let round = current_round.load(Ordering::Relaxed);
                        let expected = match proposer_for_round(&membership, round) {
                            Ok(signer) => signer.clone(),
                            Err(error) => {
                                let _ = reply.send(Err(ApiError::from(error)));
                                continue;
                            }
                        };
                        let local_is_proposer =
                            identity.signer_id.as_deref() == Some(expected.signer_id.as_str())
                                && identity.signer_provider.is_some();

                        if !local_is_proposer {
                            if !api_forward_capacity_available(pending_api_forwards.len()) {
                                let _ = reply.send(Err(pending_capacity_error(
                                    "API forwarding queue",
                                    MAX_PENDING_API_FORWARDS,
                                )));
                                continue;
                            }
                            if let Err(error) =
                                evechain_api::authentication::verify_program_submission_auth(&req)
                            {
                                let _ = reply.send(Err(error));
                                continue;
                            }
                            if forward_hops >= MAX_API_FORWARD_HOPS {
                                let _ = reply.send(Err(ApiError::new(
                                    StatusCode::SERVICE_UNAVAILABLE,
                                    "PROPOSER_FORWARD_LIMIT",
                                    "the scheduled proposer changed during request forwarding; retry against the public RPC endpoint",
                                )));
                                continue;
                            }
                            match scheduled_proposer_peer(
                                &membership,
                                &shared_peers,
                                round,
                                &identity.node_id,
                            ).await {
                                Ok((peer_id, _)) => {
                                    let request_id = swarm.behaviour_mut().sync.send_request(
                                        &peer_id,
                                        P2pSyncRequest::RelayProgramSubmissionV1 {
                                            network_id: cfg.network_id.clone(),
                                            forward_hops: forward_hops.saturating_add(1),
                                            request: Box::new(req),
                                        },
                                    );
                                    pending_api_forwards.insert(
                                        request_id,
                                        PendingApiForward::Program(reply),
                                    );
                                }
                                Err(error) => {
                                    match validate_program_submission_for_round_change(&engine, &req, now) {
                                        Ok(Ok(())) => {
                                            arm_round_change_deadline(&mut round_deadline_ms, now);
                                            let _ = reply.send(Err(error));
                                        }
                                        Ok(Err(failed_submission)) => {
                                            let detail = failed_submission.error_message.unwrap_or_else(|| {
                                                "program did not pass staged validation".to_string()
                                            });
                                            let _ = reply.send(Err(ApiError::new(
                                                StatusCode::BAD_REQUEST,
                                                "PROGRAM_VALIDATION_FAILED",
                                                detail,
                                            )));
                                        }
                                        Err(validation_error) => {
                                            let _ = reply.send(Err(ApiError::from(validation_error)));
                                        }
                                    }
                                }
                            }
                            continue;
                        }

                        if !node_proposal_capacity_available(
                            pending_proposals.len(),
                            pending_waiters.len(),
                        ) {
                            let _ = reply.send(Err(pending_capacity_error(
                                "consensus proposal/waiter queue",
                                MAX_PENDING_PROPOSALS.min(MAX_PENDING_WAITERS),
                            )));
                            continue;
                        }
                        let (signer_id, signer_provider) =
                            (&identity.signer_id, &identity.signer_provider)
                                .into_opt_pair()
                                .expect("scheduled proposer must have its configured signer key");
                        match engine.stage_program_submission(&req, None, signer_id, |b| signer_provider.sign(b), now) {
                            Ok(Ok(mut staged)) => {
                                if let Err(error) = bind_proposal_to_round(
                                    &mut staged.proposal,
                                    round,
                                    signer_id,
                                    signer_provider.as_ref(),
                                    &membership,
                                ) {
                                    let _ = reply.send(Err(ApiError::from(error)));
                                    continue;
                                }
                                if let Err(e) = quorum_tracker.register_proposal(staged.proposal.clone()) {
                                    let _ = reply.send(Err(ApiError::from(e)));
                                    continue;
                                }
                                let pid = staged.proposal.proposal_id.clone();
                                let prog_id = staged
                                    .program_submission
                                    .as_ref()
                                    .map(|p| p.program_id.clone())
                                    .unwrap_or_default();
                                *shared_state.write().await = engine.state.clone();
                                pending_proposals.insert(pid.clone(), staged.proposal.clone());
                                pending_waiters.insert(
                                    pid.clone(),
                                    PendingWaiter {
                                        _proposal_id: pid,
                                        kind: PendingKind::Program {
                                            program_id: prog_id,
                                            reply,
                                        },
                                        deadline_ms: now + consensus_timeout_ms(),
                                    },
                                );
                                process_new_proposal(
                                    &cfg,
                                    &identity,
                                    &genesis,
                                    &mut engine,
                                    &storage,
                                    &mut equivocation_store,
                                    &storage_healthy,
                                    &equivocation_store_healthy,
                                    &shared_state,
                                    &shared_membership,
                                    &shared_equivocations,
                                    &metrics,
                                    &ws_tx,
                                    &mut swarm,
                                    &consensus_topic,
                                    &connected_peer_ids,
                                    &mut quorum_tracker,
                                    &mut round_tracker,
                                    &current_round,
                                    &mut pending_proposals,
                                    &mut pending_waiters,
                                    &mut round_deadline_ms,
                                    staged.proposal,
                                    now,
                                )
                                .await;
                            }
                            Ok(Err(failed_sub)) => {
                                if let Err(e) = storage.persist_metadata_only(&engine.state) {
                                    storage_healthy.store(false, Ordering::Relaxed);
                                    tracing::error!(error = %e, "failed to persist failed program submission metadata");
                                    let _ = reply.send(Err(ApiError::from(e)));
                                } else {
                                    storage_healthy.store(true, Ordering::Relaxed);
                                    *shared_state.write().await = engine.state.clone();
                                    let _ = reply.send(Ok(failed_sub));
                                }
                            }
                            Err(e) => {
                                let _ = reply.send(Err(ApiError::from(e)));
                            }
                        }
                    }
                    NodeCommand::SubmitSignedOp { req, forward_hops, reply } => {
                        let env = match req.verify_and_extract_envelope() {
                            Ok(envelope) => envelope,
                            Err(error) => {
                                let _ = reply.send(Err(error));
                                continue;
                            }
                        };
                        let membership = shared_membership.read().await.clone();
                        let round = current_round.load(Ordering::Relaxed);
                        let expected = match proposer_for_round(&membership, round) {
                            Ok(signer) => signer.clone(),
                            Err(error) => {
                                let _ = reply.send(Err(ApiError::from(error)));
                                continue;
                            }
                        };
                        let local_is_proposer =
                            identity.signer_id.as_deref() == Some(expected.signer_id.as_str())
                                && identity.signer_provider.is_some();

                        if !local_is_proposer {
                            if !api_forward_capacity_available(pending_api_forwards.len()) {
                                let _ = reply.send(Err(pending_capacity_error(
                                    "API forwarding queue",
                                    MAX_PENDING_API_FORWARDS,
                                )));
                                continue;
                            }
                            if forward_hops >= MAX_API_FORWARD_HOPS {
                                let _ = reply.send(Err(ApiError::new(
                                    StatusCode::SERVICE_UNAVAILABLE,
                                    "PROPOSER_FORWARD_LIMIT",
                                    "the scheduled proposer changed during request forwarding; retry against the public RPC endpoint",
                                )));
                                continue;
                            }
                            match scheduled_proposer_peer(
                                &membership,
                                &shared_peers,
                                round,
                                &identity.node_id,
                            ).await {
                                Ok((peer_id, _)) => {
                                    let request_id = swarm.behaviour_mut().sync.send_request(
                                        &peer_id,
                                        P2pSyncRequest::RelaySignedOperation {
                                            network_id: cfg.network_id.clone(),
                                            forward_hops: forward_hops.saturating_add(1),
                                            request: req,
                                        },
                                    );
                                    pending_api_forwards.insert(
                                        request_id,
                                        PendingApiForward::Transaction(reply),
                                    );
                                }
                                Err(error) => {
                                    match validate_signed_operation_for_round_change(
                                        &engine,
                                        &env,
                                        &req.operation,
                                        now,
                                    ) {
                                        Ok(()) => {
                                            arm_round_change_deadline(&mut round_deadline_ms, now);
                                            let _ = reply.send(Err(error));
                                        }
                                        Err(validation_error) => {
                                            let _ = reply.send(Err(ApiError::from(validation_error)));
                                        }
                                    }
                                }
                            }
                            continue;
                        }

                        if !node_proposal_capacity_available(
                            pending_proposals.len(),
                            pending_waiters.len(),
                        ) {
                            let _ = reply.send(Err(pending_capacity_error(
                                "consensus proposal/waiter queue",
                                MAX_PENDING_PROPOSALS.min(MAX_PENDING_WAITERS),
                            )));
                            continue;
                        }
                        let (signer_id, signer_provider) =
                            (&identity.signer_id, &identity.signer_provider)
                                .into_opt_pair()
                                .expect("scheduled proposer must have its configured signer key");
                        match engine.stage_signed_operation(&env, &req.operation, signer_id, |b| signer_provider.sign(b), now) {
                            Ok(mut staged) => {
                                if let Err(error) = bind_proposal_to_round(
                                    &mut staged.proposal,
                                    round,
                                    signer_id,
                                    signer_provider.as_ref(),
                                    &membership,
                                ) {
                                    let _ = reply.send(Err(ApiError::from(error)));
                                    continue;
                                }
                                if let Err(e) = quorum_tracker.register_proposal(staged.proposal.clone()) {
                                    let _ = reply.send(Err(ApiError::from(e)));
                                    continue;
                                }
                                let pid = staged.proposal.proposal_id.clone();
                                let tx_id = staged.tx_receipt.tx_id.clone();
                                *shared_state.write().await = engine.state.clone();
                                pending_proposals.insert(pid.clone(), staged.proposal.clone());
                                pending_waiters.insert(
                                    pid.clone(),
                                    PendingWaiter {
                                        _proposal_id: pid,
                                        kind: PendingKind::Transaction { tx_id, reply },
                                        deadline_ms: now + consensus_timeout_ms(),
                                    },
                                );
                                process_new_proposal(
                                    &cfg,
                                    &identity,
                                    &genesis,
                                    &mut engine,
                                    &storage,
                                    &mut equivocation_store,
                                    &storage_healthy,
                                    &equivocation_store_healthy,
                                    &shared_state,
                                    &shared_membership,
                                    &shared_equivocations,
                                    &metrics,
                                    &ws_tx,
                                    &mut swarm,
                                    &consensus_topic,
                                    &connected_peer_ids,
                                    &mut quorum_tracker,
                                    &mut round_tracker,
                                    &current_round,
                                    &mut pending_proposals,
                                    &mut pending_waiters,
                                    &mut round_deadline_ms,
                                    staged.proposal,
                                    now,
                                )
                                .await;
                            }
                            Err(e) => {
                                let _ = reply.send(Err(ApiError::from(e)));
                            }
                        }
                    }
                }
            }
            event = swarm.select_next_some() => {
                let now = now_ms();
                match event {
                    SwarmEvent::ListenerError { listener_id, error } => {
                        shutdown.trigger();
                        return Err(EvechainError::Storage(format!(
                            "P2P listener {listener_id:?} failed: {error}"
                        )));
                    }
                    SwarmEvent::NewListenAddr { address, .. } => {
                        let full = format!("{}/p2p/{}", address, identity.libp2p_peer_id);
                        tracing::info!(addr = %full, "libp2p listening");
                        let mut addrs = listen_addrs.write().await;
                        if !addrs.contains(&full) {
                            addrs.push(full);
                        }
                    }
                    SwarmEvent::ConnectionEstablished { peer_id, endpoint, .. } => {
                        connected_peer_ids.insert(peer_id);
                        let addr_str = endpoint.get_remote_address().to_string();
                        shared_peers.write().await.upsert_connected(
                            peer_id.to_string(),
                            Some(addr_str),
                            now,
                        );
                        swarm.behaviour_mut().sync.send_request(
                            &peer_id,
                            P2pSyncRequest::GetMissingCommits {
                                network_id: cfg.network_id.clone(),
                                from_height: engine.state.height + 1,
                            },
                        );
                        swarm.behaviour_mut().sync.send_request(
                            &peer_id,
                            P2pSyncRequest::GetRoundChangeSupports {
                                network_id: cfg.network_id.clone(),
                                height: engine.state.height + 1,
                            },
                        );
                    }
                    SwarmEvent::ConnectionClosed { peer_id, .. } => {
                        connected_peer_ids.remove(&peer_id);
                        peer_gossip_windows.remove(&peer_id);
                        peer_gossip_violations.remove(&peer_id);
                        shared_peers.write().await.mark_disconnected(&peer_id.to_string(), now);
                    }
                    SwarmEvent::Behaviour(VNetworkBehaviourEvent::Identify(identify::Event::Received { peer_id, info, .. })) => {
                        match PeerRegistry::check_agent_compatible(
                            cfg.profile,
                            &cfg.network_id,
                            &engine.state.genesis_commitment,
                            &info.agent_version,
                        ) {
                            Ok((peer_node_id, peer_height)) => {
                                if let Err(reason) = PeerRegistry::verify_identify_node_binding(
                                    &peer_id,
                                    &info.public_key,
                                    &peer_node_id,
                                ) {
                                    tracing::warn!(%peer_id, %reason, "peer failed node identity binding");
                                    let _ = swarm.disconnect_peer_id(peer_id);
                                    continue;
                                }
                                let addrs: Vec<String> = info.listen_addrs.iter().map(|a| a.to_string()).collect();
                                for a in &info.listen_addrs {
                                    swarm.behaviour_mut().kademlia.add_address(&peer_id, a.clone());
                                }
                                shared_peers.write().await.update_identify(
                                    &peer_id.to_string(),
                                    Some(peer_node_id),
                                    info.agent_version,
                                    addrs,
                                    now,
                                );
                                if peer_height > engine.state.height {
                                    swarm.behaviour_mut().sync.send_request(
                                        &peer_id,
                                        P2pSyncRequest::GetMissingCommits {
                                            network_id: cfg.network_id.clone(),
                                            from_height: engine.state.height + 1,
                                        },
                                    );
                                }
                            }
                            Err(reason) => {
                                tracing::warn!(%peer_id, %reason, "incompatible peer identified");
                                let _ = swarm.disconnect_peer_id(peer_id);
                            }
                        }
                    }
                    SwarmEvent::Behaviour(VNetworkBehaviourEvent::Gossipsub(
                        gossipsub::Event::Message {
                            propagation_source,
                            message_id,
                            message,
                            ..
                        },
                    )) => {
                        metrics.gossip_messages_received.fetch_add(1, Ordering::Relaxed);
                        let received_at = Instant::now();
                        let peer_rate_allowed = record_peer_gossip_message(
                            &mut peer_gossip_windows,
                            propagation_source,
                            received_at,
                        );
                        // A global ceiling complements per-peer isolation: a
                        // swarm of fresh PeerIds cannot multiply total message
                        // parsing/validation work without bound.
                        let global_rate_allowed =
                            record_global_gossip_message(&mut global_gossip_window, received_at);
                        let rate_allowed = peer_rate_allowed && global_rate_allowed;
                        let mut accepted_gossip = None;
                        let decision = if message.data.len() > MAX_GOSSIP_MESSAGE_BYTES {
                            tracing::warn!(
                                %propagation_source,
                                bytes = message.data.len(),
                                max_bytes = MAX_GOSSIP_MESSAGE_BYTES,
                                "rejected oversized gossip payload"
                            );
                            gossipsub::MessageAcceptance::Reject
                        } else if !rate_allowed {
                            tracing::debug!(
                                %propagation_source,
                                "ignored gossip payload above per-peer rate limit"
                            );
                            gossipsub::MessageAcceptance::Ignore
                        } else {
                            match serde_json::from_slice::<P2pGossipMessage>(&message.data) {
                                Ok(gossip)
                                    if matches!(&gossip, P2pGossipMessage::Proposal(_))
                                        && pending_proposals.len() >= MAX_PENDING_PROPOSALS =>
                                {
                                    tracing::debug!(
                                        %propagation_source,
                                        pending = pending_proposals.len(),
                                        limit = MAX_PENDING_PROPOSALS,
                                        "ignored gossip proposal because the pending consensus queue is full"
                                    );
                                    gossipsub::MessageAcceptance::Ignore
                                }
                                Ok(gossip) => {
                                    // Heartbeats are useful only after Identify authenticates
                                    // and binds the sender's transport key to its node ID.
                                    // Ignore the initial delivery race; reject an actual mismatch.
                                    let peer_identity = {
                                        let peers = shared_peers.read().await;
                                        validate_gossip_sender_binding(
                                            &gossip,
                                            message.source.as_ref(),
                                            &peers,
                                        )
                                    };
                                    match peer_identity {
                                        Ok(false) => gossipsub::MessageAcceptance::Ignore,
                                        Err(error) => {
                                            tracing::warn!(
                                                %propagation_source,
                                                error = %error,
                                                "rejected gossip from an unbound peer identity"
                                            );
                                            gossipsub::MessageAcceptance::Reject
                                        }
                                        Ok(true) => {
                                            let membership = shared_membership.read().await.clone();
                                            match validate_gossip_message_for_forwarding(
                                                &gossip,
                                                &engine,
                                                &genesis,
                                                &membership,
                                                current_round.load(Ordering::Relaxed),
                                                now,
                                            ) {
                                                Ok(true) => {
                                                    accepted_gossip = Some(gossip);
                                                    gossipsub::MessageAcceptance::Accept
                                                }
                                                Ok(false) => gossipsub::MessageAcceptance::Ignore,
                                                Err(error) => {
                                                    tracing::warn!(
                                                        %propagation_source,
                                                        error = %error,
                                                        "rejected invalid gossip before propagation"
                                                    );
                                                    gossipsub::MessageAcceptance::Reject
                                                }
                                            }
                                        }
                                    }
                                }
                                Err(error) => {
                                    tracing::warn!(
                                        %propagation_source,
                                        error = %error,
                                        "rejected malformed gossip payload"
                                    );
                                    gossipsub::MessageAcceptance::Reject
                                }
                            }
                        };

                        if !rate_allowed {
                            metrics.gossip_messages_rate_limited.fetch_add(1, Ordering::Relaxed);
                        }
                        if matches!(&decision, gossipsub::MessageAcceptance::Reject) {
                            metrics.gossip_messages_rejected.fetch_add(1, Ordering::Relaxed);
                        }

                        let objectively_invalid =
                            matches!(&decision, gossipsub::MessageAcceptance::Reject);

                        // Strict validation is fail-closed: a message is only
                        // dispatched after libp2p confirms that its validation
                        // result was recorded for this message ID.
                        let validation_recorded = match swarm
                            .behaviour_mut()
                            .gossipsub
                            .report_message_validation_result(
                                &message_id,
                                &propagation_source,
                                decision,
                            ) {
                            Ok(recorded) => recorded,
                            Err(error) => {
                                tracing::warn!(
                                    %propagation_source,
                                    message_id = %message_id,
                                    error = %error,
                                    "failed to record gossip validation result"
                                );
                                false
                            }
                        };
                        if !validation_recorded {
                            tracing::debug!(
                                %propagation_source,
                                message_id = %message_id,
                                "gossipsub message aged out before validation result was recorded"
                            );
                        }

                        if !validation_recorded {
                            tracing::debug!(
                                %propagation_source,
                                message_id = %message_id,
                                "gossipsub message aged out before validation result was recorded"
                            );
                        } else if objectively_invalid
                            && record_peer_gossip_violation(
                                &mut peer_gossip_violations,
                                propagation_source,
                                Instant::now(),
                            )
                        {
                            tracing::warn!(
                                %propagation_source,
                                message_id = %message_id,
                                violations = MAX_PEER_GOSSIP_VIOLATIONS_PER_WINDOW,
                                window_secs = PEER_GOSSIP_ABUSE_WINDOW.as_secs(),
                                "disconnecting peer after repeated invalid gossip messages"
                            );
                            let _ = swarm.disconnect_peer_id(propagation_source);
                        }

                        if validation_recorded {
                            if let Some(gossip) = accepted_gossip {
                                handle_gossip_or_relay_message(
                                    gossip,
                                    &cfg,
                                    &identity,
                                    &genesis,
                                    &mut engine,
                                    &storage,
                                    &mut equivocation_store,
                                    &storage_healthy,
                                    &equivocation_store_healthy,
                                    &shared_state,
                                    &shared_membership,
                                    &shared_equivocations,
                                    &metrics,
                                    &ws_tx,
                                    &mut swarm,
                                    &consensus_topic,
                                    &connected_peer_ids,
                                    &mut quorum_tracker,
                                    &mut pending_proposals,
                                    &mut pending_waiters,
                                    &mut buffered_commits,
                                    &mut round_tracker,
                                    &current_round,
                                    &mut round_deadline_ms,
                                    now,
                                )
                                .await;
                            }
                        }
                    }
                    SwarmEvent::Behaviour(VNetworkBehaviourEvent::Sync(request_response::Event::Message { peer, message })) => {
                        match message {
                            request_response::Message::Request { request, channel, .. } => {
                                match request {
                                    P2pSyncRequest::GetMissingCommits { network_id, from_height } => {
                                        let commits = if network_id == cfg.network_id && from_height <= engine.state.height {
                                            match storage.load_committed_proposals_from(
                                                from_height,
                                                MAX_SYNC_BATCH_COMMITS,
                                                MAX_SYNC_BATCH_BYTES,
                                            ) {
                                                Ok(commits) => commits,
                                                Err(e) => {
                                                    storage_healthy.store(false, Ordering::Relaxed);
                                                    tracing::error!(error = %e, "failed to load committed proposals for sync response");
                                                    Vec::new()
                                                }
                                            }
                                        } else {
                                            Vec::new()
                                        };
                                        let _ = swarm.behaviour_mut().sync.send_response(
                                            channel,
                                            P2pSyncResponse::Commits {
                                                network_id: cfg.network_id.clone(),
                                                head_height: engine.state.height,
                                                commits,
                                            },
                                        );
                                    }
                                    P2pSyncRequest::GetRoundChangeSupports { network_id, height } => {
                                        let supports = if network_id == cfg.network_id
                                            && height == engine.state.height.saturating_add(1)
                                        {
                                            equivocation_store.round_change_supports(
                                                &network_id,
                                                &engine.state.genesis_commitment,
                                                height,
                                            )
                                        } else {
                                            Vec::new()
                                        };
                                        let _ = swarm.behaviour_mut().sync.send_response(
                                            channel,
                                            P2pSyncResponse::RoundChangeSupports {
                                                network_id: cfg.network_id.clone(),
                                                height,
                                                supports,
                                            },
                                        );
                                    }
                                    P2pSyncRequest::RelayProposal(proposal) => {
                                        let message = P2pGossipMessage::Proposal(proposal);
                                        let membership = shared_membership.read().await.clone();
                                        let ack = if pending_proposals.len() >= MAX_PENDING_PROPOSALS {
                                            P2pSyncResponse::Ack {
                                                accepted: false,
                                                message: format!(
                                                    "pending consensus proposal queue is full (limit {})",
                                                    MAX_PENDING_PROPOSALS
                                                ),
                                            }
                                        } else {
                                            relay_message_validation_ack(
                                                &message,
                                                &engine,
                                                &genesis,
                                                &membership,
                                                current_round.load(Ordering::Relaxed),
                                                now,
                                            )
                                        };
                                        let accepted = matches!(
                                            &ack,
                                            P2pSyncResponse::Ack { accepted: true, .. }
                                        );
                                        if let P2pSyncResponse::Ack {
                                            accepted: false,
                                            message: detail,
                                        } = &ack
                                        {
                                            tracing::warn!(
                                                %peer,
                                                detail = %detail,
                                                "rejected direct proposal relay before dispatch"
                                            );
                                        }
                                        let _ = swarm.behaviour_mut().sync.send_response(channel, ack);
                                        if accepted {
                                        handle_gossip_or_relay_message(
                                            message,
                                            &cfg,
                                            &identity,
                                            &genesis,
                                            &mut engine,
                                            &storage,
                                            &mut equivocation_store,
                                            &storage_healthy,
                                            &equivocation_store_healthy,
                                            &shared_state,
                                            &shared_membership,
                                            &shared_equivocations,
                                            &metrics,
                                            &ws_tx,
                                            &mut swarm,
                                            &consensus_topic,
                                            &connected_peer_ids,
                                            &mut quorum_tracker,
                                            &mut pending_proposals,
                                            &mut pending_waiters,
                                            &mut buffered_commits,
                                            &mut round_tracker,
                                            &current_round,
                                            &mut round_deadline_ms,
                                            now,
                                        ).await;
                                        }
                                    }
                                    P2pSyncRequest::RelaySupport(support) => {
                                        let message = P2pGossipMessage::Support(support);
                                        let membership = shared_membership.read().await.clone();
                                        let ack = relay_message_validation_ack(
                                            &message,
                                            &engine,
                                            &genesis,
                                            &membership,
                                            current_round.load(Ordering::Relaxed),
                                            now,
                                        );
                                        let accepted = matches!(
                                            &ack,
                                            P2pSyncResponse::Ack { accepted: true, .. }
                                        );
                                        let _ = swarm.behaviour_mut().sync.send_response(channel, ack);
                                        if accepted {
                                        handle_gossip_or_relay_message(
                                            message,
                                            &cfg,
                                            &identity,
                                            &genesis,
                                            &mut engine,
                                            &storage,
                                            &mut equivocation_store,
                                            &storage_healthy,
                                            &equivocation_store_healthy,
                                            &shared_state,
                                            &shared_membership,
                                            &shared_equivocations,
                                            &metrics,
                                            &ws_tx,
                                            &mut swarm,
                                            &consensus_topic,
                                            &connected_peer_ids,
                                            &mut quorum_tracker,
                                            &mut pending_proposals,
                                            &mut pending_waiters,
                                            &mut buffered_commits,
                                            &mut round_tracker,
                                            &current_round,
                                            &mut round_deadline_ms,
                                            now,
                                        ).await;
                                        }
                                    }
                                    P2pSyncRequest::RelayCertificate { proposal_id, certificate } => {
                                        let message = P2pGossipMessage::Certificate { proposal_id, certificate };
                                        let membership = shared_membership.read().await.clone();
                                        let ack = relay_message_validation_ack(
                                            &message,
                                            &engine,
                                            &genesis,
                                            &membership,
                                            current_round.load(Ordering::Relaxed),
                                            now,
                                        );
                                        let accepted = matches!(
                                            &ack,
                                            P2pSyncResponse::Ack { accepted: true, .. }
                                        );
                                        let _ = swarm.behaviour_mut().sync.send_response(channel, ack);
                                        if accepted {
                                        handle_gossip_or_relay_message(
                                            message,
                                            &cfg,
                                            &identity,
                                            &genesis,
                                            &mut engine,
                                            &storage,
                                            &mut equivocation_store,
                                            &storage_healthy,
                                            &equivocation_store_healthy,
                                            &shared_state,
                                            &shared_membership,
                                            &shared_equivocations,
                                            &metrics,
                                            &ws_tx,
                                            &mut swarm,
                                            &consensus_topic,
                                            &connected_peer_ids,
                                            &mut quorum_tracker,
                                            &mut pending_proposals,
                                            &mut pending_waiters,
                                            &mut buffered_commits,
                                            &mut round_tracker,
                                            &current_round,
                                            &mut round_deadline_ms,
                                            now,
                                        ).await;
                                        }
                                    }
                                    P2pSyncRequest::RelayIssueChallenge {
                                        network_id,
                                        forward_hops,
                                    } => {
                                        let peer_supports_forwarding = shared_peers
                                            .read()
                                            .await
                                            .peers
                                            .get(&peer.to_string())
                                            .is_some_and(|info| {
                                                PeerRegistry::supports_api_forward(&info.agent_version)
                                            });
                                        let error = if network_id != cfg.network_id {
                                            Some(ApiError::new(
                                                StatusCode::CONFLICT,
                                                "NETWORK_MISMATCH",
                                                "forwarded participant challenge belongs to a different network",
                                            ))
                                        } else if !(1..=MAX_API_FORWARD_HOPS).contains(&forward_hops) {
                                            Some(ApiError::new(
                                                StatusCode::BAD_REQUEST,
                                                "INVALID_FORWARD_HOPS",
                                                "forwarded participant challenge has an invalid hop count",
                                            ))
                                        } else if !peer_supports_forwarding {
                                            Some(ApiError::new(
                                                StatusCode::FORBIDDEN,
                                                "PEER_FORWARDING_NOT_ADVERTISED",
                                                "peer has not advertised the api-forward-v1 capability",
                                            ))
                                        } else {
                                            None
                                        };
                                        if let Some(error) = error {
                                            send_forwarded_api_error(
                                                &mut swarm,
                                                channel,
                                                ForwardedApiKind::Challenge,
                                                error,
                                            );
                                        } else {
                                            let (reply, receiver) = oneshot::channel();
                                            let _ = cmd_tx
                                                .send(NodeCommand::IssueChallenge {
                                                    forward_hops,
                                                    reply,
                                                })
                                                .await;
                                            spawn_remote_api_response(
                                                cmd_tx.clone(),
                                                channel,
                                                ForwardedApiKind::Challenge,
                                                receiver,
                                            );
                                        }
                                    }
                                    P2pSyncRequest::RelayJoinParticipant {
                                        network_id,
                                        forward_hops,
                                        request,
                                    } => {
                                        let peer_supports_forwarding = shared_peers
                                            .read()
                                            .await
                                            .peers
                                            .get(&peer.to_string())
                                            .is_some_and(|info| PeerRegistry::supports_api_forward(&info.agent_version));
                                        let error = if network_id != cfg.network_id {
                                            Some(ApiError::new(
                                                StatusCode::CONFLICT,
                                                "NETWORK_MISMATCH",
                                                "forwarded join belongs to a different network",
                                            ))
                                        } else if !(1..=MAX_API_FORWARD_HOPS).contains(&forward_hops) {
                                            Some(ApiError::new(
                                                StatusCode::BAD_REQUEST,
                                                "INVALID_FORWARD_HOPS",
                                                "forwarded join has an invalid hop count",
                                            ))
                                        } else if !peer_supports_forwarding {
                                            Some(ApiError::new(
                                                StatusCode::FORBIDDEN,
                                                "PEER_FORWARDING_NOT_ADVERTISED",
                                                "peer has not advertised the api-forward-v1 capability",
                                            ))
                                        } else {
                                            None
                                        };
                                        if let Some(error) = error {
                                            send_forwarded_api_error(
                                                &mut swarm,
                                                channel,
                                                ForwardedApiKind::Join,
                                                error,
                                            );
                                        } else {
                                            let (reply, receiver) = oneshot::channel();
                                            let _ = cmd_tx.send(NodeCommand::JoinParticipant {
                                                req: *request,
                                                forward_hops,
                                                reply,
                                            }).await;
                                            spawn_remote_api_response(
                                                cmd_tx.clone(),
                                                channel,
                                                ForwardedApiKind::Join,
                                                receiver,
                                            );
                                        }
                                    }
                                    P2pSyncRequest::RelayProgramSubmissionV1 {
                                        network_id,
                                        forward_hops,
                                        request,
                                    } => {
                                        let peer_supports_forwarding = shared_peers
                                            .read()
                                            .await
                                            .peers
                                            .get(&peer.to_string())
                                            .is_some_and(|info| PeerRegistry::supports_api_forward(&info.agent_version));
                                        let error = if network_id != cfg.network_id {
                                            Some(ApiError::new(
                                                StatusCode::CONFLICT,
                                                "NETWORK_MISMATCH",
                                                "forwarded program belongs to a different network",
                                            ))
                                        } else if !(1..=MAX_API_FORWARD_HOPS).contains(&forward_hops) {
                                            Some(ApiError::new(
                                                StatusCode::BAD_REQUEST,
                                                "INVALID_FORWARD_HOPS",
                                                "forwarded program has an invalid hop count",
                                            ))
                                        } else if !peer_supports_forwarding {
                                            Some(ApiError::new(
                                                StatusCode::FORBIDDEN,
                                                "PEER_FORWARDING_NOT_ADVERTISED",
                                                "peer has not advertised the api-forward-v1 capability",
                                            ))
                                        } else {
                                            None
                                        };
                                        if let Some(error) = error {
                                            send_forwarded_api_error(
                                                &mut swarm,
                                                channel,
                                                ForwardedApiKind::Program,
                                                error,
                                            );
                                        } else {
                                            let (reply, receiver) = oneshot::channel();
                                            let _ = cmd_tx.send(NodeCommand::SubmitProgram {
                                                req: *request,
                                                forward_hops,
                                                reply,
                                            }).await;
                                            spawn_remote_api_response(
                                                cmd_tx.clone(),
                                                channel,
                                                ForwardedApiKind::Program,
                                                receiver,
                                            );
                                        }
                                    }
                                    P2pSyncRequest::RelaySignedOperation {
                                        network_id,
                                        forward_hops,
                                        request,
                                    } => {
                                        let peer_supports_forwarding = shared_peers
                                            .read()
                                            .await
                                            .peers
                                            .get(&peer.to_string())
                                            .is_some_and(|info| PeerRegistry::supports_api_forward(&info.agent_version));
                                        let error = if network_id != cfg.network_id {
                                            Some(ApiError::new(
                                                StatusCode::CONFLICT,
                                                "NETWORK_MISMATCH",
                                                "forwarded transaction belongs to a different network",
                                            ))
                                        } else if !(1..=MAX_API_FORWARD_HOPS).contains(&forward_hops) {
                                            Some(ApiError::new(
                                                StatusCode::BAD_REQUEST,
                                                "INVALID_FORWARD_HOPS",
                                                "forwarded transaction has an invalid hop count",
                                            ))
                                        } else if !peer_supports_forwarding {
                                            Some(ApiError::new(
                                                StatusCode::FORBIDDEN,
                                                "PEER_FORWARDING_NOT_ADVERTISED",
                                                "peer has not advertised the api-forward-v1 capability",
                                            ))
                                        } else {
                                            None
                                        };
                                        if let Some(error) = error {
                                            send_forwarded_api_error(
                                                &mut swarm,
                                                channel,
                                                ForwardedApiKind::Transaction,
                                                error,
                                            );
                                        } else {
                                            let (reply, receiver) = oneshot::channel();
                                            let _ = cmd_tx.send(NodeCommand::SubmitSignedOp {
                                                req: request,
                                                forward_hops,
                                                reply,
                                            }).await;
                                            spawn_remote_api_response(
                                                cmd_tx.clone(),
                                                channel,
                                                ForwardedApiKind::Transaction,
                                                receiver,
                                            );
                                        }
                                    }
                                    P2pSyncRequest::RelayProgramSubmission { .. } => {
                                        let _ = swarm.behaviour_mut().sync.send_response(
                                            channel,
                                            P2pSyncResponse::Ack { accepted: false, message: "submit directly to signer API".to_string() },
                                        );
                                    }
                                }
                            }
                            request_response::Message::Response { request_id, response } => {
                                if let P2pSyncResponse::Ack { accepted, message } = &response {
                                    let mut pending = metrics
                                        .pending_gossip_deliveries
                                        .lock()
                                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                                    match classify_gossip_delivery_ack(*accepted, &message) {
                                        GossipDeliveryAck::Accepted | GossipDeliveryAck::Stale => {
                                            pending.remove(&request_id);
                                        }
                                        GossipDeliveryAck::Backpressure => {
                                            if let Some(delivery) = pending.get_mut(&request_id) {
                                                delivery.next_retry_at = schedule_gossip_retry_at(
                                                    delivery.attempts,
                                                    delivery.expires_at,
                                                    Instant::now(),
                                                );
                                            }
                                        }
                                        GossipDeliveryAck::Rejected => {
                                            if pending.remove(&request_id).is_some() {
                                                metrics
                                                    .gossip_messages_dead_lettered
                                                    .fetch_add(1, Ordering::Relaxed);
                                                tracing::warn!(%peer, %message, "direct gossip relay was rejected");
                                            }
                                        }
                                    }
                                }
                                if let P2pSyncResponse::ForwardedApiResult { kind, result } = response {
                                    if let Some(pending) = pending_api_forwards.remove(&request_id) {
                                        pending.complete(kind, result);
                                    }
                                } else {
                                    if let P2pSyncResponse::RoundChangeSupports { network_id, height, supports } = &response {
                                    if network_id == &cfg.network_id && *height == engine.state.height.saturating_add(1) {
                                        let membership = shared_membership.read().await.clone();
                                        for support in supports.iter().cloned() {
                                            let support_round = support.round;
                                            match round_tracker.observe_support(
                                                &engine.state,
                                                &membership,
                                                &mut equivocation_store,
                                                support,
                                                now,
                                            ) {
                                                Ok(Some(round)) => {
                                                    current_round.store(round, Ordering::Relaxed);
                                                    pending_proposals.clear();
                                                    quorum_tracker.clear_pending();
                                                    round_deadline_ms = None;
                                                }
                                                Ok(None) => {
                                                    if support_round == current_round.load(Ordering::Relaxed).saturating_add(1)
                                                    {
                                                        arm_round_change_deadline(&mut round_deadline_ms, now);
                                                    }
                                                }
                                                Err(e) => tracing::warn!(error = %e, "rejected peer-synchronized round-change Support"),
                                            }
                                        }
                                    }
                                }
                                if let P2pSyncResponse::Commits { network_id, head_height, commits } = response {
                                    if network_id == cfg.network_id {
                                        shared_peers.write().await.peers.entry(peer.to_string()).and_modify(|p| p.sync_height = head_height);
                                        if !commits.is_empty() {
                                            let membership_guard = shared_membership.read().await;
                                            match reconcile_sync_commits(&mut engine, &storage, &membership_guard, &commits, now) {
                                                Ok(applied) if applied > 0 => {
                                                    storage_healthy.store(true, Ordering::Relaxed);
                                                    metrics.sync_batches_applied.fetch_add(1, Ordering::Relaxed);
                                                    round_tracker.reset_for_next_height();
                                                    current_round.store(1, Ordering::Relaxed);
                                                    *shared_state.write().await = engine.state.clone();
                                                    tracing::info!(node_id = %identity.node_id, applied, height = engine.state.height, "synchronized verified commits from peer");
                                                    if engine.state.height < head_height {
                                                        swarm.behaviour_mut().sync.send_request(
                                                            &peer,
                                                            P2pSyncRequest::GetMissingCommits {
                                                                network_id: cfg.network_id.clone(),
                                                                from_height: engine.state.height.saturating_add(1),
                                                            },
                                                        );
                                                    }
                                                }
                                                Ok(_) => {}
                                                Err(e) => {
                                                    if matches!(e, EvechainError::Storage(_)) {
                                                        storage_healthy.store(false, Ordering::Relaxed);
                                                    }
                                                    tracing::warn!(node_id = %identity.node_id, error = %e, "sync verification or persistence failed");
                                                }
                                            }
                                        }
                                    }
                                }
                                }
                            }
                        }
                    }
                    SwarmEvent::Behaviour(VNetworkBehaviourEvent::Sync(
                        request_response::Event::OutboundFailure { request_id, error, .. }
                    )) => {
                        if let Some(delivery) = metrics
                            .pending_gossip_deliveries
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .get_mut(&request_id)
                        {
                            delivery.next_retry_at = schedule_gossip_retry_at(
                                delivery.attempts,
                                delivery.expires_at,
                                Instant::now(),
                            );
                        }
                        if let Some(pending) = pending_api_forwards.remove(&request_id) {
                            pending.fail(ApiError::new(
                                StatusCode::SERVICE_UNAVAILABLE,
                                "PROPOSER_FORWARD_FAILED",
                                format!("could not reach the scheduled proposer: {error}"),
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

const MAX_SYNC_BATCH_COMMITS: usize = 16;
const MAX_SYNC_BATCH_BYTES: usize = 12 * 1024 * 1024;

#[allow(clippy::too_many_arguments)]
async fn process_new_proposal(
    cfg: &NodeConfig,
    identity: &NodeIdentity,
    genesis: &GenesisConfig,
    engine: &mut ProtocolEngine,
    storage: &StorageDatabase,
    equivocation_store: &mut EquivocationStore,
    storage_healthy: &Arc<AtomicBool>,
    equivocation_store_healthy: &Arc<AtomicBool>,
    shared_state: &Arc<RwLock<NetworkLedgerState>>,
    shared_membership: &Arc<RwLock<SignerMembership>>,
    shared_equivocations: &Arc<RwLock<Vec<EquivocationEvidence>>>,
    metrics: &Arc<NodeMetrics>,
    ws_tx: &broadcast::Sender<NetworkWsEvent>,
    swarm: &mut libp2p::Swarm<VNetworkBehaviour>,
    topic: &gossipsub::IdentTopic,
    connected_peers: &BTreeSet<PeerId>,
    quorum_tracker: &mut QuorumTracker,
    round_tracker: &mut RoundChangeTracker,
    current_round: &Arc<AtomicU64>,
    pending_proposals: &mut BTreeMap<String, ConsensusProposal>,
    pending_waiters: &mut BTreeMap<String, PendingWaiter>,
    round_deadline_ms: &mut Option<u64>,
    proposal: ConsensusProposal,
    now: u64,
) {
    round_deadline_ms.get_or_insert(now + consensus_timeout_ms());
    metrics.proposals_proposed.fetch_add(1, Ordering::Relaxed);
    broadcast_gossip_and_direct(
        metrics.as_ref(),
        cfg,
        swarm,
        topic,
        connected_peers,
        P2pGossipMessage::Proposal(Box::new(proposal.clone())),
        P2pSyncRequest::RelayProposal(Box::new(proposal.clone())),
    );

    // Self-support if local node is an active signer, ALWAYS through durable EquivocationStore
    if let (Some(signer_id), Some(signer_provider)) =
        (&identity.signer_id, &identity.signer_provider)
    {
        let membership = shared_membership.read().await.clone();
        match evaluate_and_sign_proposal(
            ProposalValidationContext {
                state: &engine.state,
                genesis,
                membership: &membership,
            },
            &proposal,
            signer_id,
            signer_provider.as_ref(),
            equivocation_store,
            now,
        ) {
            Ok(support) => {
                equivocation_store_healthy.store(true, Ordering::Relaxed);
                metrics.supports_cast.fetch_add(1, Ordering::Relaxed);
                broadcast_gossip_and_direct(
                    metrics.as_ref(),
                    cfg,
                    swarm,
                    topic,
                    connected_peers,
                    P2pGossipMessage::Support(support.clone()),
                    P2pSyncRequest::RelaySupport(support.clone()),
                );
                match quorum_tracker.record_support_with_store(
                    &membership,
                    support,
                    Some(equivocation_store),
                    now,
                ) {
                    Ok(Some(qc)) => {
                        finalize_proposal_everywhere(
                            cfg,
                            engine,
                            storage,
                            storage_healthy,
                            shared_state,
                            shared_membership,
                            &membership,
                            metrics,
                            ws_tx,
                            swarm,
                            topic,
                            connected_peers,
                            pending_proposals,
                            pending_waiters,
                            quorum_tracker,
                            round_tracker,
                            current_round,
                            round_deadline_ms,
                            &proposal.proposal_id,
                            qc,
                            now,
                        )
                        .await;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        *shared_equivocations.write().await =
                            equivocation_store.evidence().to_vec();
                        tracing::warn!(proposal_id = %proposal.proposal_id, error = %e, "rejected self-support in quorum tracker");
                    }
                }
            }
            Err(e) => {
                if matches!(e, EvechainError::Storage(_)) {
                    equivocation_store_healthy.store(false, Ordering::Relaxed);
                }
                tracing::warn!(proposal_id = %proposal.proposal_id, error = %e, "failed or refused self-support in equivocation store");
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_gossip_or_relay_message(
    msg: P2pGossipMessage,
    cfg: &NodeConfig,
    identity: &NodeIdentity,
    genesis: &GenesisConfig,
    engine: &mut ProtocolEngine,
    storage: &StorageDatabase,
    equivocation_store: &mut EquivocationStore,
    storage_healthy: &Arc<AtomicBool>,
    equivocation_store_healthy: &Arc<AtomicBool>,
    shared_state: &Arc<RwLock<NetworkLedgerState>>,
    shared_membership: &Arc<RwLock<SignerMembership>>,
    shared_equivocations: &Arc<RwLock<Vec<EquivocationEvidence>>>,
    metrics: &Arc<NodeMetrics>,
    ws_tx: &broadcast::Sender<NetworkWsEvent>,
    swarm: &mut libp2p::Swarm<VNetworkBehaviour>,
    topic: &gossipsub::IdentTopic,
    connected_peers: &BTreeSet<PeerId>,
    quorum_tracker: &mut QuorumTracker,
    pending_proposals: &mut BTreeMap<String, ConsensusProposal>,
    pending_waiters: &mut BTreeMap<String, PendingWaiter>,
    buffered_commits: &mut BTreeMap<u64, CommittedProposalRecord>,
    round_tracker: &mut RoundChangeTracker,
    current_round: &Arc<AtomicU64>,
    round_deadline_ms: &mut Option<u64>,
    now: u64,
) {
    match msg {
        P2pGossipMessage::Proposal(proposal) => {
            let proposal = *proposal;
            if proposal.network_id != cfg.network_id || proposal.height <= engine.state.height {
                return;
            }
            let expected_round = current_round.load(Ordering::Relaxed);
            if proposal.round != expected_round {
                tracing::debug!(
                    proposal_id = %proposal.proposal_id,
                    proposal_round = proposal.round,
                    current_round = expected_round,
                    "ignored proposal from a stale or not-yet-authorized round"
                );
                return;
            }
            round_deadline_ms.get_or_insert(now + consensus_timeout_ms());
            if pending_proposals.contains_key(&proposal.proposal_id) {
                return;
            }
            if pending_proposals.len() >= MAX_PENDING_PROPOSALS {
                tracing::warn!(
                    proposal_id = %proposal.proposal_id,
                    pending = pending_proposals.len(),
                    limit = MAX_PENDING_PROPOSALS,
                    "ignored inbound proposal because the pending consensus queue is full"
                );
                return;
            }
            let membership = shared_membership.read().await.clone();
            if let Err(e) = evechain_consensus::validate_proposal_against_state(
                &engine.state,
                genesis,
                &membership,
                &proposal,
            ) {
                tracing::warn!(proposal_id = %proposal.proposal_id, error = %e, "rejected invalid proposal");
                return;
            }
            if let Err(e) = quorum_tracker.register_proposal(proposal.clone()) {
                tracing::warn!(proposal_id = %proposal.proposal_id, error = %e, "rejected proposal registration");
                return;
            }
            pending_proposals.insert(proposal.proposal_id.clone(), proposal.clone());

            if let (Some(signer_id), Some(signer_provider)) =
                (&identity.signer_id, &identity.signer_provider)
            {
                match evaluate_and_sign_proposal(
                    ProposalValidationContext {
                        state: &engine.state,
                        genesis,
                        membership: &membership,
                    },
                    &proposal,
                    signer_id,
                    signer_provider.as_ref(),
                    equivocation_store,
                    now,
                ) {
                    Ok(support) => {
                        equivocation_store_healthy.store(true, Ordering::Relaxed);
                        metrics.supports_cast.fetch_add(1, Ordering::Relaxed);
                        broadcast_gossip_and_direct(
                            metrics.as_ref(),
                            cfg,
                            swarm,
                            topic,
                            connected_peers,
                            P2pGossipMessage::Support(support.clone()),
                            P2pSyncRequest::RelaySupport(support.clone()),
                        );
                        match quorum_tracker.record_support_with_store(
                            &membership,
                            support,
                            Some(equivocation_store),
                            now,
                        ) {
                            Ok(Some(qc)) => {
                                finalize_proposal_everywhere(
                                    cfg,
                                    engine,
                                    storage,
                                    storage_healthy,
                                    shared_state,
                                    shared_membership,
                                    &membership,
                                    metrics,
                                    ws_tx,
                                    swarm,
                                    topic,
                                    connected_peers,
                                    pending_proposals,
                                    pending_waiters,
                                    quorum_tracker,
                                    round_tracker,
                                    current_round,
                                    round_deadline_ms,
                                    &proposal.proposal_id,
                                    qc,
                                    now,
                                )
                                .await;
                            }
                            Ok(None) => {}
                            Err(e) => {
                                *shared_equivocations.write().await =
                                    equivocation_store.evidence().to_vec();
                                tracing::warn!(proposal_id = %proposal.proposal_id, error = %e, "rejected peer proposal support");
                            }
                        }
                    }
                    Err(e) => {
                        if matches!(e, EvechainError::Storage(_)) {
                            equivocation_store_healthy.store(false, Ordering::Relaxed);
                        }
                        tracing::warn!(proposal_id = %proposal.proposal_id, error = %e, "refused support signing via durable equivocation store");
                    }
                }
            }
        }
        P2pGossipMessage::Support(support) => {
            if support.network_id != cfg.network_id || support.height <= engine.state.height {
                return;
            }
            let membership = shared_membership.read().await.clone();
            if support.support_phase == SupportPhase::RoundChange {
                let support_round = support.round;
                match round_tracker.observe_support(
                    &engine.state,
                    &membership,
                    equivocation_store,
                    support,
                    now,
                ) {
                    Ok(Some(round)) => {
                        current_round.store(round, Ordering::Relaxed);
                        pending_proposals.clear();
                        quorum_tracker.clear_pending();
                        *round_deadline_ms = None;
                        tracing::info!(
                            node_id = %identity.node_id,
                            height = engine.state.height + 1,
                            round,
                            "accepted quorum-backed round change"
                        );
                    }
                    Ok(None) => {
                        if support_round == current_round.load(Ordering::Relaxed).saturating_add(1)
                        {
                            // One valid next-round Support is enough to make this signer
                            // participate in the same view change if the leader is offline.
                            arm_round_change_deadline(round_deadline_ms, now);
                        }
                    }
                    Err(e) => {
                        if matches!(e, EvechainError::Storage(_)) {
                            equivocation_store_healthy.store(false, Ordering::Relaxed);
                        }
                        tracing::warn!(support_id = %support_round, error = %e, "rejected round-change Support");
                    }
                }
                *shared_equivocations.write().await = equivocation_store.evidence().to_vec();
                return;
            }
            if support.round != current_round.load(Ordering::Relaxed) {
                tracing::debug!(
                    support_round = support.round,
                    current_round = current_round.load(Ordering::Relaxed),
                    "ignored Support from a stale or not-yet-authorized round"
                );
                return;
            }
            match quorum_tracker.record_support_with_store(
                &membership,
                support.clone(),
                Some(equivocation_store),
                now,
            ) {
                Ok(Some(qc)) => {
                    finalize_proposal_everywhere(
                        cfg,
                        engine,
                        storage,
                        storage_healthy,
                        shared_state,
                        shared_membership,
                        &membership,
                        metrics,
                        ws_tx,
                        swarm,
                        topic,
                        connected_peers,
                        pending_proposals,
                        pending_waiters,
                        quorum_tracker,
                        round_tracker,
                        current_round,
                        round_deadline_ms,
                        &support.proposal_id,
                        qc,
                        now,
                    )
                    .await;
                }
                Ok(None) => {}
                Err(e) => {
                    if matches!(e, EvechainError::Storage(_)) {
                        equivocation_store_healthy.store(false, Ordering::Relaxed);
                    }
                    *shared_equivocations.write().await = equivocation_store.evidence().to_vec();
                    tracing::warn!(proposal_id = %support.proposal_id, signer_id = %support.signer_id, error = %e, "rejected incoming support");
                }
            }
        }
        P2pGossipMessage::Certificate {
            proposal_id,
            certificate,
        } => {
            if certificate.network_id != cfg.network_id || certificate.height <= engine.state.height
            {
                return;
            }
            let membership = shared_membership.read().await.clone();
            if pending_proposals.contains_key(&proposal_id) {
                finalize_proposal_everywhere(
                    cfg,
                    engine,
                    storage,
                    storage_healthy,
                    shared_state,
                    shared_membership,
                    &membership,
                    metrics,
                    ws_tx,
                    swarm,
                    topic,
                    connected_peers,
                    pending_proposals,
                    pending_waiters,
                    quorum_tracker,
                    round_tracker,
                    current_round,
                    round_deadline_ms,
                    &proposal_id,
                    certificate,
                    now,
                )
                .await;
            } else if certificate.height > engine.state.height {
                // Request missing commits from peers
                for p in connected_peers {
                    swarm.behaviour_mut().sync.send_request(
                        p,
                        P2pSyncRequest::GetMissingCommits {
                            network_id: cfg.network_id.clone(),
                            from_height: engine.state.height + 1,
                        },
                    );
                }
                let _ = buffered_commits;
            }
        }
        P2pGossipMessage::TokenTransportIntent(intent) => {
            if intent.validate(now).is_err()
                || (cfg.network_id != intent.source_network_id
                    && cfg.network_id != intent.destination_network_id)
            {
                return;
            }
            tracing::debug!(
                transport_id = %intent.transport_id().unwrap_or_default(),
                source_network = %intent.source_network_id,
                destination_network = %intent.destination_network_id,
                "observed cross-network token transport intent"
            );
        }
        P2pGossipMessage::TokenTransportCertificate(certificate) => {
            if certificate.validate_bindings(now).is_err()
                || (cfg.network_id != certificate.intent.source_network_id
                    && cfg.network_id != certificate.intent.destination_network_id)
            {
                return;
            }
            tracing::debug!(
                transport_id = %certificate.transport_id,
                "observed transport certificate envelope; full dual-network quorum verification is required before ledger acceptance"
            );
        }
        P2pGossipMessage::Heartbeat { height, .. } => {
            if height > engine.state.height && cfg.enable_p2p {
                for p in connected_peers {
                    swarm.behaviour_mut().sync.send_request(
                        p,
                        P2pSyncRequest::GetMissingCommits {
                            network_id: cfg.network_id.clone(),
                            from_height: engine.state.height + 1,
                        },
                    );
                }
            }
        }
    }
}

/// Binds heartbeat node metadata to the authenticated libp2p peer. A heartbeat
/// arriving before Identify completes is ignored; a post-Identify mismatch is
/// rejected and counted as an invalid message.
fn validate_gossip_sender_binding(
    message: &P2pGossipMessage,
    message_source: Option<&PeerId>,
    peers: &PeerRegistry,
) -> Result<bool, EvechainError> {
    let P2pGossipMessage::Heartbeat { node_id, .. } = message else {
        return Ok(true);
    };
    let Some(message_source) = message_source else {
        return Ok(false);
    };
    let Some(peer) = peers
        .peers
        .get(&message_source.to_string())
        .filter(|peer| peer.connected)
    else {
        return Ok(false);
    };
    let Some(authenticated_node_id) = peer.node_id.as_deref() else {
        return Ok(false);
    };
    if authenticated_node_id != node_id.as_str() {
        return Err(EvechainError::Authorization(
            "gossip heartbeat node ID does not match the Identify-authenticated peer".to_string(),
        ));
    }
    Ok(true)
}

/// Performs the inexpensive, deterministic checks required before a signed
/// gossip message may be forwarded. Full proposal/certificate application remains
/// in the normal consensus handlers; this gate prevents malformed or
/// wrong-domain messages from becoming network-wide traffic. Heartbeats have
/// already passed the authenticated PeerId-to-node-ID binding check.
fn validate_gossip_message_for_forwarding(
    message: &P2pGossipMessage,
    engine: &ProtocolEngine,
    genesis: &GenesisConfig,
    membership: &evechain_consensus::SignerMembership,
    current_round: u64,
    now_ms: u64,
) -> Result<bool, EvechainError> {
    let state = &engine.state;
    match message {
        P2pGossipMessage::Proposal(proposal) => {
            if proposal.network_id != state.network_id
                || proposal.genesis_commitment != state.genesis_commitment
                || proposal.protocol_version != state.protocol_version
            {
                return Err(EvechainError::ProfileMismatch(
                    "gossip proposal does not match local network identity".to_string(),
                ));
            }
            if proposal.height <= state.height {
                return Ok(false);
            }
            if proposal.epoch != state.signer_epoch {
                return Ok(false);
            }
            if proposal.height == state.height.saturating_add(1) {
                evechain_consensus::validate_proposal_against_state(
                    state, genesis, membership, proposal,
                )?;
            } else {
                // A peer may be several commits ahead. Validate the signed
                // envelope and active signer schedule before relaying it, but
                // defer pre-state checks until this node catches up.
                proposal.verify_digest_and_metadata()?;
                if proposal.consensus_parameters_hash
                    != genesis.consensus_parameters.parameters_hash()?
                    || proposal.signer_set_hash != membership.signer_set_hash()?
                    || *membership.consensus_parameters() != genesis.consensus_parameters
                {
                    return Err(EvechainError::Consensus(
                        "future gossip proposal does not match the active signer policy"
                            .to_string(),
                    ));
                }
                let proposer = evechain_consensus::eligibility::verify_proposer_eligibility(
                    membership,
                    &proposal.proposer_signer_id,
                )?;
                let scheduled = evechain_consensus::eligibility::proposer_for_round(
                    membership,
                    proposal.round,
                )?;
                if proposer.signer_id != scheduled.signer_id {
                    return Err(EvechainError::Consensus(
                        "future gossip proposal has an unscheduled proposer".to_string(),
                    ));
                }
                proposal.verify_proposer_signature(&proposer)?;
            }
        }
        P2pGossipMessage::Support(support) => {
            if support.network_id != state.network_id
                || support.genesis_commitment != state.genesis_commitment
                || support.protocol_version != state.protocol_version
                || support.signer_set_hash != membership.signer_set_hash()?
                || support.consensus_parameters_hash != membership.consensus_parameters_hash()?
            {
                return Err(EvechainError::ProfileMismatch(
                    "gossip support does not match local network or signer set".to_string(),
                ));
            }
            if support.height <= state.height || support.epoch != state.signer_epoch {
                return Ok(false);
            }
            evechain_consensus::verify_consensus_support(membership, support)?;
            match support.support_phase {
                SupportPhase::RoundChange => {
                    if support.height == state.height.saturating_add(1) {
                        if support.round < current_round {
                            return Ok(false);
                        }
                        if support.round > current_round.saturating_add(1) {
                            return Err(EvechainError::Consensus(
                                "gossip support skips the next consensus round".to_string(),
                            ));
                        }
                        let expected = RoundChangeTracker::round_change_proposal(
                            state,
                            membership,
                            current_round.saturating_add(1),
                        )?;
                        if support.proposal_id != expected.proposal_id
                            || support.proposal_digest != expected.proposal_digest
                            || support.parent_commitment != expected.parent_commitment
                            || support.pre_state_root != expected.pre_state_root
                            || support.post_state_root != expected.post_state_root
                            || support.operation_scope != expected.operation_scope
                        {
                            return Err(EvechainError::Consensus(
                                "round-change gossip does not match the deterministic round commitment"
                                    .to_string(),
                            ));
                        }
                    }
                }
                SupportPhase::Prepare | SupportPhase::PreCommit | SupportPhase::Commit => {
                    if support.height == state.height.saturating_add(1)
                        && support.round != current_round
                    {
                        return Ok(false);
                    }
                }
            }
        }
        P2pGossipMessage::Certificate {
            proposal_id,
            certificate,
        } => {
            if certificate.proposal_id != *proposal_id {
                return Err(EvechainError::Consensus(
                    "gossip certificate ID does not match its relay envelope".to_string(),
                ));
            }
            if certificate.height <= state.height {
                return Ok(false);
            }
            if certificate.epoch != state.signer_epoch {
                return Ok(false);
            }
            let context = state.consensus_context()?;
            evechain_core::consensus_gate::verify_quorum_certificate_strict(
                certificate,
                &membership.all_signers(),
                &context,
            )?;
        }
        P2pGossipMessage::TokenTransportIntent(intent) => {
            if intent.source_network_id != state.network_id
                && intent.destination_network_id != state.network_id
            {
                return Err(EvechainError::ProfileMismatch(
                    "transport intent was gossiped on an unrelated network".to_string(),
                ));
            }
            intent.validate(now_ms)?;
        }
        P2pGossipMessage::TokenTransportCertificate(certificate) => {
            if certificate.intent.source_network_id != state.network_id
                && certificate.intent.destination_network_id != state.network_id
            {
                return Err(EvechainError::ProfileMismatch(
                    "transport certificate was gossiped on an unrelated network".to_string(),
                ));
            }
            // This is a relay gate only. A node must still perform the explicit
            // dual-network quorum verification with trusted remote memberships
            // before accepting a destination credit or source refund.
            certificate.validate_bindings(now_ms)?;
        }
        P2pGossipMessage::Heartbeat {
            node_id,
            height,
            state_root,
            timestamp_ms,
        } => {
            let is_genesis_signer = membership
                .active_signers()
                .iter()
                .any(|signer| signer.node_id == *node_id);
            if !state.nodes.contains_key(node_id) && !is_genesis_signer {
                return Err(EvechainError::Authorization(
                    "gossip heartbeat is not from a registered node or active genesis signer"
                        .to_string(),
                ));
            }
            if state_root.len() != 64
                || !state_root.bytes().all(|byte| byte.is_ascii_hexdigit())
                || *timestamp_ms > now_ms.saturating_add(5_000)
            {
                return Err(EvechainError::Validation(
                    "gossip heartbeat has an invalid state root or future timestamp".to_string(),
                ));
            }
            if now_ms.saturating_sub(*timestamp_ms) > 120_000 || *height <= state.height {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn relay_message_validation_ack(
    message: &P2pGossipMessage,
    engine: &ProtocolEngine,
    genesis: &GenesisConfig,
    membership: &SignerMembership,
    current_round: u64,
    now_ms: u64,
) -> P2pSyncResponse {
    match validate_gossip_message_for_forwarding(
        message,
        engine,
        genesis,
        membership,
        current_round,
        now_ms,
    ) {
        Ok(true) => P2pSyncResponse::Ack {
            accepted: true,
            message: "message passed network, protocol and signature validation".to_string(),
        },
        Ok(false) => P2pSyncResponse::Ack {
            accepted: false,
            message: "message is stale or not applicable to the current consensus state"
                .to_string(),
        },
        Err(error) => P2pSyncResponse::Ack {
            accepted: false,
            message: format!("message rejected by relay validation: {error}"),
        },
    }
}

fn certificate_matches_proposal(proposal: &ConsensusProposal, qc: &QuorumCertificate) -> bool {
    proposal.proposal_id == qc.proposal_id
        && proposal.proposal_digest == qc.proposal_digest
        && proposal.network_id == qc.network_id
        && proposal.genesis_commitment == qc.genesis_commitment
        && proposal.protocol_version == qc.protocol_version
        && proposal.height == qc.height
        && proposal.round == qc.round
        && proposal.epoch == qc.epoch
        && proposal.signer_set_hash == qc.signer_set_hash
        && proposal.consensus_parameters_hash == qc.consensus_parameters_hash
        && proposal.parent_commitment == qc.parent_commitment
        && proposal.pre_state_root == qc.pre_state_root
        && proposal.post_state_root == qc.post_state_root
        && proposal.operation_scope == qc.operation_scope
        && proposal.ordered_event_ids() == qc.ordered_event_ids
        && proposal.ordered_event_hashes() == qc.event_hashes
}

#[allow(clippy::too_many_arguments)]
async fn finalize_proposal_everywhere(
    cfg: &NodeConfig,
    engine: &mut ProtocolEngine,
    storage: &StorageDatabase,
    storage_healthy: &Arc<AtomicBool>,
    shared_state: &Arc<RwLock<NetworkLedgerState>>,
    shared_membership: &Arc<RwLock<SignerMembership>>,
    membership: &SignerMembership,
    metrics: &Arc<NodeMetrics>,
    ws_tx: &broadcast::Sender<NetworkWsEvent>,
    swarm: &mut libp2p::Swarm<VNetworkBehaviour>,
    topic: &gossipsub::IdentTopic,
    connected_peers: &BTreeSet<PeerId>,
    pending_proposals: &mut BTreeMap<String, ConsensusProposal>,
    pending_waiters: &mut BTreeMap<String, PendingWaiter>,
    quorum_tracker: &mut QuorumTracker,
    round_tracker: &mut RoundChangeTracker,
    current_round: &Arc<AtomicU64>,
    round_deadline_ms: &mut Option<u64>,
    proposal_id: &str,
    qc: QuorumCertificate,
    now: u64,
) {
    let Some(proposal) = pending_proposals.get(proposal_id).cloned() else {
        return;
    };
    if proposal.height <= engine.state.height {
        pending_proposals.remove(proposal_id);
        quorum_tracker.remove_proposal(proposal_id);
        return;
    }
    if let Err(error) = proposal.verify_digest_and_metadata() {
        tracing::warn!(proposal_id = %proposal_id, error = %error, "rejected malformed pending proposal during certificate finalization");
        return;
    }
    if !certificate_matches_proposal(&proposal, &qc) {
        tracing::warn!(proposal_id = %proposal_id, certificate_id = %qc.certificate_id, "ignored certificate that does not match the pending proposal");
        return;
    }
    let verification_context = match engine.state.consensus_context() {
        Ok(context) => context,
        Err(error) => {
            tracing::error!(proposal_id = %proposal_id, error = %error, "could not build local consensus context for certificate verification");
            return;
        }
    };
    if let Err(error) = verify_certificate_strict(membership, &qc, &verification_context) {
        tracing::warn!(proposal_id = %proposal_id, certificate_id = %qc.certificate_id, error = %error, "ignored invalid quorum certificate without discarding pending proposal");
        return;
    }

    pending_proposals.remove(proposal_id);
    quorum_tracker.remove_proposal(proposal_id);
    let mut staged_engine = engine.clone();
    match finalize_and_commit(&mut staged_engine, membership, &proposal, &qc, now) {
        Ok(post_root) => {
            *round_deadline_ms = None;
            if let Err(e) = storage.persist_commit(&staged_engine.state, &proposal, &qc) {
                storage_healthy.store(false, Ordering::Relaxed);
                metrics.proposals_rejected.fetch_add(1, Ordering::Relaxed);
                tracing::error!(proposal_id = %proposal_id, error = %e, "storage persist_commit failed; aborting commit finality");
                if let Some(waiter) = pending_waiters.remove(proposal_id) {
                    let err = ApiError::from(e);
                    match waiter.kind {
                        PendingKind::Join { reply, .. } => {
                            let _ = reply.send(Err(err));
                        }
                        PendingKind::Program { reply, .. } => {
                            let _ = reply.send(Err(err));
                        }
                        PendingKind::Transaction { reply, .. } => {
                            let _ = reply.send(Err(err));
                        }
                    }
                }
                return;
            }
            storage_healthy.store(true, Ordering::Relaxed);
            *engine = staged_engine;
            round_tracker.reset_for_next_height();
            current_round.store(1, Ordering::Relaxed);
            *shared_state.write().await = engine.state.clone();
            match SignerMembership::try_new_with_parameters(
                engine.state.signers.clone(),
                engine.state.consensus_parameters.clone(),
            ) {
                Ok(next_membership) => {
                    *shared_membership.write().await = next_membership;
                }
                Err(error) => {
                    storage_healthy.store(false, Ordering::Relaxed);
                    tracing::error!(
                        proposal_id = %proposal_id,
                        error = %error,
                        "committed signer epoch cannot be materialized into runtime membership"
                    );
                    return;
                }
            }
            metrics.proposals_committed.fetch_add(1, Ordering::Relaxed);

            broadcast_gossip_and_direct(
                metrics.as_ref(),
                cfg,
                swarm,
                topic,
                connected_peers,
                P2pGossipMessage::Certificate {
                    proposal_id: proposal_id.to_string(),
                    certificate: qc.clone(),
                },
                P2pSyncRequest::RelayCertificate {
                    proposal_id: proposal_id.to_string(),
                    certificate: qc.clone(),
                },
            );

            let _ = ws_tx.send(NetworkWsEvent {
                event_type: "CONSENSUS_FINALITY".to_string(),
                network_id: cfg.network_id.clone(),
                height: engine.state.height,
                data: serde_json::json!({
                    "proposal_id": proposal_id,
                    "certificate_id": qc.certificate_id,
                    "state_root": post_root,
                    "events": proposal.events.len(),
                }),
                timestamp_ms: now,
            });

            if let Some(waiter) = pending_waiters.remove(proposal_id) {
                match waiter.kind {
                    PendingKind::Join {
                        participant,
                        node,
                        receipt,
                        reply,
                    } => {
                        let mut receipt = *receipt;
                        receipt.status = ProgramLifecycleStatus::Committed;
                        receipt.certificate_id = Some(qc.certificate_id.clone());
                        receipt.state_root = post_root.clone();
                        // Return the Web4 bootstrap created atomically by the
                        // participant join. The caller can now bind Evechain Bots to the
                        // canonical Person, personal Entity and pending-key Personal Agent
                        // without guessing derived IDs.
                        let web4_identity = engine
                            .state
                            .persons
                            .values()
                            .find(|person| person.participant_id == participant.participant_id)
                            .map(|person| {
                                let entity = engine.state.entities.get(&person.personal_entity_id);
                                let agent = engine.state.agents.get(&person.personal_agent_id);
                                let assignment =
                                    engine.state.agent_assignments.values().find(|assignment| {
                                        assignment.entity_id == person.personal_entity_id
                                            && assignment.agent_id == person.personal_agent_id
                                    });
                                serde_json::json!({
                                    "person": person,
                                    "entity": entity,
                                    "agent": agent,
                                    "assignment": assignment,
                                })
                            });
                        let _ = reply.send(Ok(serde_json::json!({
                            "participant": participant,
                            "node": node,
                            "web4_identity": web4_identity,
                            "receipt": receipt,
                            "consensus_certificate": qc,
                            "state_root": post_root,
                        })));
                    }
                    PendingKind::Program { program_id, reply } => {
                        if let Some(sub) = engine.state.programs.get(&program_id).cloned() {
                            let _ = reply.send(Ok(sub));
                        } else {
                            let _ = reply.send(Err(ApiError::new(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "PROGRAM_MISSING",
                                "committed program missing from state",
                            )));
                        }
                    }
                    PendingKind::Transaction { tx_id, reply } => {
                        if let Some(tx) = engine.state.transactions.get(&tx_id).cloned() {
                            let _ = reply.send(Ok(tx));
                        } else {
                            let _ = reply.send(Err(ApiError::new(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "TX_MISSING",
                                "committed transaction missing",
                            )));
                        }
                    }
                }
            }
        }
        Err(e) => {
            metrics.proposals_rejected.fetch_add(1, Ordering::Relaxed);
            if let Some(waiter) = pending_waiters.remove(proposal_id) {
                let err = ApiError::from(e);
                match waiter.kind {
                    PendingKind::Join { reply, .. } => {
                        let _ = reply.send(Err(err));
                    }
                    PendingKind::Program { reply, .. } => {
                        let _ = reply.send(Err(err));
                    }
                    PendingKind::Transaction { reply, .. } => {
                        let _ = reply.send(Err(err));
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GossipDeliveryAck {
    Accepted,
    Backpressure,
    Stale,
    Rejected,
}

fn classify_gossip_delivery_ack(accepted: bool, message: &str) -> GossipDeliveryAck {
    if accepted {
        GossipDeliveryAck::Accepted
    } else if message.contains("queue is full") {
        GossipDeliveryAck::Backpressure
    } else if message.contains("stale") {
        GossipDeliveryAck::Stale
    } else {
        GossipDeliveryAck::Rejected
    }
}

fn gossip_direct_retry_delay(attempts: u8) -> Duration {
    let multiplier = 1u64 << u32::from(attempts.min(2));
    Duration::from_millis(GOSSIP_DIRECT_RETRY_BASE.as_millis() as u64 * multiplier)
}

/// A newly queued delivery is awaiting its first response. Its retry deadline
/// remains at expiry until the transport reports a timeout or the peer reports
/// temporary backpressure; this prevents duplicate sends while a request is in flight.
fn initial_gossip_retry_at(expires_at: Instant) -> Instant {
    expires_at
}

/// Begin the backoff only after a request fails or a peer explicitly asks us to
/// retry. Clamp the deadline to expiry so the retry loop can dead-letter it safely.
fn schedule_gossip_retry_at(attempts: u8, expires_at: Instant, now: Instant) -> Instant {
    if now >= expires_at || attempts >= MAX_GOSSIP_DIRECT_RETRIES {
        return expires_at;
    }
    (now + gossip_direct_retry_delay(attempts)).min(expires_at)
}

fn gossip_outbox_capacity_available(
    pending_count: usize,
    pending_bytes: usize,
    incoming_bytes: usize,
) -> bool {
    pending_count < MAX_PENDING_GOSSIP_DELIVERIES
        && pending_bytes
            .checked_add(incoming_bytes)
            .is_some_and(|total| total <= MAX_PENDING_GOSSIP_DELIVERY_BYTES)
}

fn next_gossip_retry(attempts: u8, expires_at: Instant, now: Instant) -> Option<u8> {
    if now >= expires_at || attempts >= MAX_GOSSIP_DIRECT_RETRIES {
        return None;
    }
    attempts.checked_add(1)
}

/// Retries direct proposal/support/certificate delivery under a strict cap and TTL.
/// Gossipsub fanout remains independent, and receivers deduplicate by protocol identity.
fn retry_due_gossip_deliveries(
    swarm: &mut libp2p::Swarm<VNetworkBehaviour>,
    metrics: &NodeMetrics,
    now: Instant,
) {
    let due_ids = {
        let pending = metrics
            .pending_gossip_deliveries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut due = pending
            .iter()
            .filter(|(_, delivery)| delivery.next_retry_at <= now)
            .map(|(request_id, delivery)| {
                (delivery.priority(), delivery.next_retry_at, *request_id)
            })
            .collect::<Vec<_>>();
        // Lower enum ordering is higher protocol priority: finality
        // certificates, then signer supports, then proposals.
        due.sort_by_key(|(priority, retry_at, _)| (*priority, *retry_at));
        due
    };

    for (_, _, request_id) in due_ids {
        let Some(mut delivery) = metrics
            .pending_gossip_deliveries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&request_id)
        else {
            continue;
        };

        let Some(next_attempt) = next_gossip_retry(delivery.attempts, delivery.expires_at, now)
        else {
            metrics
                .gossip_messages_dead_lettered
                .fetch_add(1, Ordering::Relaxed);
            tracing::warn!(
                peer = %delivery.peer_id,
                attempts = delivery.attempts,
                expired = now >= delivery.expires_at,
                "direct gossip delivery exhausted its retry policy"
            );
            continue;
        };

        delivery.attempts = next_attempt;
        // The retry is now in flight. Do not schedule another one until this
        // request fails or the peer explicitly replies with backpressure.
        delivery.next_retry_at = initial_gossip_retry_at(delivery.expires_at);
        let new_request_id = swarm
            .behaviour_mut()
            .sync
            .send_request(&delivery.peer_id, delivery.request.clone());
        metrics
            .gossip_messages_retried
            .fetch_add(1, Ordering::Relaxed);
        metrics
            .pending_gossip_deliveries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(new_request_id, delivery);
    }
}

fn broadcast_gossip_and_direct(
    metrics: &NodeMetrics,
    cfg: &NodeConfig,
    swarm: &mut libp2p::Swarm<VNetworkBehaviour>,
    topic: &gossipsub::IdentTopic,
    connected_peers: &BTreeSet<PeerId>,
    gossip_msg: P2pGossipMessage,
    direct_req: P2pSyncRequest,
) {
    if !cfg.enable_p2p {
        return;
    }
    if let Ok(bytes) = serde_json::to_vec(&gossip_msg) {
        let _ = swarm
            .behaviour_mut()
            .gossipsub
            .publish(topic.clone(), bytes);
    }
    let direct_bytes = match serde_json::to_vec(&direct_req) {
        Ok(bytes) if bytes.len() <= MAX_GOSSIP_MESSAGE_BYTES => bytes.len(),
        Ok(bytes) => {
            metrics
                .gossip_messages_dead_lettered
                .fetch_add(connected_peers.len() as u64, Ordering::Relaxed);
            tracing::warn!(
                bytes = bytes.len(),
                max_bytes = MAX_GOSSIP_MESSAGE_BYTES,
                "skipping oversized direct gossip relay"
            );
            return;
        }
        Err(error) => {
            tracing::warn!(%error, "failed to serialize direct gossip relay");
            return;
        }
    };

    for peer in connected_peers {
        let now = Instant::now();
        let mut pending = metrics
            .pending_gossip_deliveries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let pending_bytes = pending
            .values()
            .map(|delivery| delivery.bytes)
            .sum::<usize>();
        if !gossip_outbox_capacity_available(pending.len(), pending_bytes, direct_bytes) {
            metrics
                .gossip_messages_dead_lettered
                .fetch_add(1, Ordering::Relaxed);
            tracing::warn!(
                %peer,
                pending_count = pending.len(),
                pending_bytes,
                limit_count = MAX_PENDING_GOSSIP_DELIVERIES,
                limit_bytes = MAX_PENDING_GOSSIP_DELIVERY_BYTES,
                "direct gossip outbox is full; Gossipsub remains the fallback"
            );
            continue;
        }
        let request_id = swarm
            .behaviour_mut()
            .sync
            .send_request(peer, direct_req.clone());
        let expires_at = now + GOSSIP_DIRECT_TTL;
        pending.insert(
            request_id,
            PendingGossipDelivery {
                peer_id: *peer,
                request: direct_req.clone(),
                attempts: 0,
                bytes: direct_bytes,
                next_retry_at: initial_gossip_retry_at(expires_at),
                expires_at,
            },
        );
    }
}

fn extract_peer_id(addr: &Multiaddr) -> Option<PeerId> {
    addr.iter().find_map(|p| match p {
        Protocol::P2p(pid) => Some(pid),
        _ => None,
    })
}

trait OptPair<A, B> {
    fn into_opt_pair(self) -> Option<(A, B)>;
}

impl<'a, A, B> OptPair<&'a A, &'a B> for (&'a Option<A>, &'a Option<B>) {
    fn into_opt_pair(self) -> Option<(&'a A, &'a B)> {
        match (self.0, self.1) {
            (Some(a), Some(b)) => Some((a, b)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod shared_genesis_policy_tests {
    use super::requires_shared_genesis;
    use evechain_types::NetworkProfile;

    #[test]
    fn beta_and_live_require_shared_genesis() {
        assert!(requires_shared_genesis(NetworkProfile::Beta));
        assert!(requires_shared_genesis(NetworkProfile::Live));
        assert!(!requires_shared_genesis(NetworkProfile::Sandbox));
    }
}

#[cfg(test)]
mod gossip_validation_tests {
    use super::*;

    fn test_engine() -> (ProtocolEngine, evechain_consensus::SignerMembership) {
        let validator = KeypairMaterial::generate("gossip-validator");
        let genesis = GenesisConfig::for_profile(
            NetworkProfile::Sandbox,
            "gossip-validation-test",
            "Gossip Validation Test",
            vec![ConsensusSigner {
                signer_id: "validator-1".to_string(),
                node_id: "node-1".to_string(),
                signer_pubkey_hex: validator.public_key_hex.clone(),
                weight: 100,
                active: true,
                joined_epoch: 1,
            }],
        );
        let membership = evechain_consensus::SignerMembership::try_new(
            genesis.initial_signers.clone(),
            genesis.consensus_parameters.quorum_threshold_bps,
        )
        .unwrap();
        (ProtocolEngine::new(genesis), membership)
    }

    fn signed_transport_intent(engine: &ProtocolEngine) -> TokenTransportIntent {
        let source = KeypairMaterial::generate("transport-source-wallet");
        let mut intent = TokenTransportIntent {
            source_network_id: engine.state.network_id.clone(),
            source_protocol_version: engine.state.protocol_version.clone(),
            source_genesis_commitment: engine.state.genesis_commitment.clone(),
            source_token_id: "token-source".to_string(),
            source_wallet_id: "wallet-source".to_string(),
            source_authority_pubkey: source.public_key_hex.clone(),
            source_authority_signature: String::new(),
            destination_network_id: "destination-network".to_string(),
            destination_protocol_version: engine.state.protocol_version.clone(),
            destination_genesis_commitment: "b".repeat(64),
            destination_token_id: "token-wrapped".to_string(),
            destination_wallet_id: "wallet-destination".to_string(),
            amount: 10,
            nonce: "transport-nonce-1".to_string(),
            expires_at_ms: 10_000,
        };
        intent.source_authority_signature = source.sign(&intent.signing_bytes().unwrap()).unwrap();
        intent
    }

    #[test]
    fn genesis_signer_heartbeats_require_an_identify_bound_peer() {
        let (engine, membership) = test_engine();
        let heartbeat = P2pGossipMessage::Heartbeat {
            node_id: "node-1".to_string(),
            height: 1,
            state_root: "a".repeat(64),
            timestamp_ms: 1_000,
        };
        let peer_id = PeerId::random();
        let peer_id_string = peer_id.to_string();
        let mut peers = PeerRegistry::default();
        peers.update_identify(
            &peer_id_string,
            Some("node-1".to_string()),
            "authenticated-test-agent".to_string(),
            Vec::new(),
            1_000,
        );

        assert!(validate_gossip_sender_binding(&heartbeat, Some(&peer_id), &peers).unwrap());
        assert!(validate_gossip_message_for_forwarding(
            &heartbeat,
            &engine,
            &engine.genesis,
            &membership,
            1,
            1_000,
        )
        .unwrap());

        peers.update_identify(
            &peer_id_string,
            Some("different-node".to_string()),
            "authenticated-test-agent".to_string(),
            Vec::new(),
            1_001,
        );
        assert!(validate_gossip_sender_binding(&heartbeat, Some(&peer_id), &peers).is_err());

        let unidentified_peer = PeerId::random();
        assert!(
            !validate_gossip_sender_binding(&heartbeat, Some(&unidentified_peer), &peers,).unwrap()
        );
        assert!(!validate_gossip_sender_binding(&heartbeat, None, &peers).unwrap());
    }

    #[test]
    fn signed_transport_intents_pass_relay_gate_only_on_their_networks() {
        let (engine, membership) = test_engine();
        let intent = signed_transport_intent(&engine);
        let message = P2pGossipMessage::TokenTransportIntent(Box::new(intent));
        assert!(validate_gossip_message_for_forwarding(
            &message,
            &engine,
            &engine.genesis,
            &membership,
            0,
            1_000,
        )
        .unwrap());
        assert!(matches!(
            relay_message_validation_ack(&message, &engine, &engine.genesis, &membership, 0, 1_000,),
            P2pSyncResponse::Ack { accepted: true, .. }
        ));

        let mut altered = signed_transport_intent(&engine);
        altered.destination_wallet_id = "attacker-wallet".to_string();
        let altered_message = P2pGossipMessage::TokenTransportIntent(Box::new(altered));
        assert!(validate_gossip_message_for_forwarding(
            &altered_message,
            &engine,
            &engine.genesis,
            &membership,
            0,
            1_000,
        )
        .is_err());
        let rejected_ack = relay_message_validation_ack(
            &altered_message,
            &engine,
            &engine.genesis,
            &membership,
            0,
            1_000,
        );
        assert!(matches!(
            rejected_ack,
            P2pSyncResponse::Ack {
                accepted: false,
                ..
            }
        ));

        let mut unrelated = signed_transport_intent(&engine);
        unrelated.source_network_id = "unrelated-network".to_string();
        unrelated.source_genesis_commitment = "c".repeat(64);
        unrelated.source_authority_signature.clear();
        let unrelated_key = KeypairMaterial::generate("unrelated-source");
        unrelated.source_authority_pubkey = unrelated_key.public_key_hex.clone();
        unrelated.source_authority_signature = unrelated_key
            .sign(&unrelated.signing_bytes().unwrap())
            .unwrap();
        let unrelated_message = P2pGossipMessage::TokenTransportIntent(Box::new(unrelated));
        assert!(validate_gossip_message_for_forwarding(
            &unrelated_message,
            &engine,
            &engine.genesis,
            &membership,
            0,
            1_000,
        )
        .is_err());
    }
}
#[cfg(test)]
mod gossip_rate_limit_tests {
    use super::*;
    use crate::metrics::GossipDeliveryPriority;

    #[test]
    fn repeated_invalid_gossip_disconnect_threshold_is_peer_scoped_and_expires() {
        let peer = PeerId::random();
        let other_peer = PeerId::random();
        let start = Instant::now();
        let mut windows = HashMap::new();

        for index in 0..MAX_PEER_GOSSIP_VIOLATIONS_PER_WINDOW - 1 {
            assert!(!record_peer_gossip_violation(
                &mut windows,
                peer,
                start + Duration::from_secs(index as u64),
            ));
        }
        assert!(record_peer_gossip_violation(
            &mut windows,
            peer,
            start + Duration::from_secs(8),
        ));
        assert!(!record_peer_gossip_violation(
            &mut windows,
            other_peer,
            start + Duration::from_secs(8),
        ));
        assert!(!record_peer_gossip_violation(
            &mut windows,
            peer,
            start + PEER_GOSSIP_ABUSE_WINDOW + Duration::from_secs(1),
        ));
    }

    #[test]
    fn gossip_delivery_priority_orders_finality_before_votes_and_proposals() {
        assert!(GossipDeliveryPriority::Finality < GossipDeliveryPriority::Support);
        assert!(GossipDeliveryPriority::Support < GossipDeliveryPriority::Proposal);
        assert!(GossipDeliveryPriority::Proposal < GossipDeliveryPriority::Background);
    }

    #[test]
    fn direct_gossip_delivery_retry_policy_has_bounded_exponential_backoff_and_ttl() {
        let start = Instant::now();
        let expires_at = start + GOSSIP_DIRECT_TTL;

        assert_eq!(initial_gossip_retry_at(expires_at), expires_at);
        assert_eq!(gossip_direct_retry_delay(0), Duration::from_millis(500));
        assert_eq!(gossip_direct_retry_delay(1), Duration::from_millis(1_000));
        assert_eq!(gossip_direct_retry_delay(2), Duration::from_millis(2_000));
        assert_eq!(gossip_direct_retry_delay(3), Duration::from_millis(2_000));

        // An in-flight request does not become retryable merely because its
        // backoff interval elapsed. A transport failure starts the backoff.
        assert_eq!(
            schedule_gossip_retry_at(0, expires_at, start),
            start + Duration::from_millis(500)
        );
        assert_eq!(initial_gossip_retry_at(expires_at), expires_at);

        let attempt_one = next_gossip_retry(
            0,
            expires_at,
            schedule_gossip_retry_at(0, expires_at, start),
        )
        .unwrap();
        assert_eq!(attempt_one, 1);
        let failure_one_at = start + Duration::from_millis(1_000);
        assert_eq!(
            schedule_gossip_retry_at(attempt_one, expires_at, failure_one_at),
            start + Duration::from_millis(2_000)
        );

        let attempt_two = next_gossip_retry(
            attempt_one,
            expires_at,
            schedule_gossip_retry_at(attempt_one, expires_at, failure_one_at),
        )
        .unwrap();
        assert_eq!(attempt_two, 2);
        let failure_two_at = start + Duration::from_millis(3_000);
        assert_eq!(
            schedule_gossip_retry_at(attempt_two, expires_at, failure_two_at),
            start + Duration::from_millis(5_000)
        );

        let attempt_three = next_gossip_retry(
            attempt_two,
            expires_at,
            schedule_gossip_retry_at(attempt_two, expires_at, failure_two_at),
        )
        .unwrap();
        assert_eq!(attempt_three, MAX_GOSSIP_DIRECT_RETRIES);
        assert_eq!(
            schedule_gossip_retry_at(
                attempt_three,
                expires_at,
                start + Duration::from_millis(5_500)
            ),
            expires_at
        );
        assert!(next_gossip_retry(attempt_three, expires_at, expires_at).is_none());
        assert!(next_gossip_retry(0, expires_at, expires_at).is_none());

        assert_eq!(MAX_GOSSIP_DIRECT_RETRIES, 3);
        assert_eq!(GOSSIP_DIRECT_TTL, Duration::from_secs(15));
        assert_eq!(MAX_PENDING_GOSSIP_DELIVERIES, 256);
    }

    #[test]
    fn direct_gossip_outbox_applies_count_byte_and_overflow_backpressure() {
        assert!(gossip_outbox_capacity_available(0, 0, 1));
        assert!(gossip_outbox_capacity_available(
            MAX_PENDING_GOSSIP_DELIVERIES - 1,
            MAX_PENDING_GOSSIP_DELIVERY_BYTES - 1,
            1,
        ));
        assert!(!gossip_outbox_capacity_available(
            MAX_PENDING_GOSSIP_DELIVERIES,
            0,
            1,
        ));
        assert!(!gossip_outbox_capacity_available(
            0,
            MAX_PENDING_GOSSIP_DELIVERY_BYTES,
            1,
        ));
        assert!(!gossip_outbox_capacity_available(0, usize::MAX, 1));
    }

    #[test]
    fn direct_gossip_acknowledgements_remove_retry_or_dead_letter_deliveries() {
        assert_eq!(
            classify_gossip_delivery_ack(true, ""),
            GossipDeliveryAck::Accepted
        );
        assert_eq!(
            classify_gossip_delivery_ack(false, "pending proposal queue is full"),
            GossipDeliveryAck::Backpressure
        );
        assert_eq!(
            classify_gossip_delivery_ack(false, "proposal is stale"),
            GossipDeliveryAck::Stale
        );
        assert_eq!(
            classify_gossip_delivery_ack(false, "invalid signer certificate"),
            GossipDeliveryAck::Rejected
        );
    }

    #[test]
    fn pending_node_work_admission_is_bounded() {
        assert!(node_proposal_capacity_available(0, 0));
        assert!(node_proposal_capacity_available(
            MAX_PENDING_PROPOSALS - 1,
            MAX_PENDING_WAITERS - 1,
        ));
        assert!(!node_proposal_capacity_available(MAX_PENDING_PROPOSALS, 0));
        assert!(!node_proposal_capacity_available(0, MAX_PENDING_WAITERS));
        assert!(api_forward_capacity_available(0));
        assert!(api_forward_capacity_available(MAX_PENDING_API_FORWARDS - 1));
        assert!(!api_forward_capacity_available(MAX_PENDING_API_FORWARDS));
    }

    #[test]
    fn per_peer_gossip_rate_window_is_bounded_and_expires() {
        let peer = PeerId::random();
        let start = Instant::now();
        let mut windows = HashMap::new();
        for index in 0..MAX_PEER_GOSSIP_MESSAGES_PER_WINDOW {
            assert!(record_peer_gossip_message(
                &mut windows,
                peer,
                start + Duration::from_millis(index as u64),
            ));
        }
        assert!(!record_peer_gossip_message(
            &mut windows,
            peer,
            start + Duration::from_millis(500),
        ));
        assert!(record_peer_gossip_message(
            &mut windows,
            peer,
            start + PEER_GOSSIP_RATE_WINDOW + Duration::from_millis(1),
        ));
        assert!(windows[&peer].len() <= MAX_PEER_GOSSIP_MESSAGES_PER_WINDOW);
    }

    #[test]
    fn peer_gossip_tracking_has_a_hard_cardinality_bound_and_prunes_idle_peers() {
        let start = Instant::now();
        let mut windows = HashMap::new();
        for _ in 0..MAX_TRACKED_GOSSIP_PEERS {
            let peer = PeerId::random();
            assert!(record_peer_gossip_message(&mut windows, peer, start));
        }
        assert_eq!(windows.len(), MAX_TRACKED_GOSSIP_PEERS);
        assert!(!record_peer_gossip_message(
            &mut windows,
            PeerId::random(),
            start,
        ));
        assert!(record_peer_gossip_message(
            &mut windows,
            PeerId::random(),
            start + PEER_GOSSIP_RATE_WINDOW + Duration::from_millis(1),
        ));
        assert!(windows.len() <= MAX_TRACKED_GOSSIP_PEERS);
    }

    #[test]
    fn global_gossip_window_caps_aggregate_load_and_expires() {
        let start = Instant::now();
        let mut recent = VecDeque::new();
        for index in 0..MAX_GLOBAL_GOSSIP_MESSAGES_PER_WINDOW {
            assert!(record_global_gossip_message(
                &mut recent,
                start + Duration::from_nanos(index as u64),
            ));
        }
        assert_eq!(recent.len(), MAX_GLOBAL_GOSSIP_MESSAGES_PER_WINDOW);
        assert!(!record_global_gossip_message(
            &mut recent,
            start + Duration::from_millis(500),
        ));
        assert!(record_global_gossip_message(
            &mut recent,
            start + PEER_GOSSIP_RATE_WINDOW + Duration::from_millis(1),
        ));
        assert!(recent.len() <= MAX_GLOBAL_GOSSIP_MESSAGES_PER_WINDOW);
    }

    #[test]
    fn per_peer_gossip_limits_remain_isolated() {
        let start = Instant::now();
        let mut windows = HashMap::new();
        let first = PeerId::random();
        let second = PeerId::random();
        for index in 0..MAX_PEER_GOSSIP_MESSAGES_PER_WINDOW {
            assert!(record_peer_gossip_message(
                &mut windows,
                first,
                start + Duration::from_nanos(index as u64),
            ));
        }
        assert!(!record_peer_gossip_message(
            &mut windows,
            first,
            start + Duration::from_millis(500),
        ));
        assert!(record_peer_gossip_message(
            &mut windows,
            second,
            start + Duration::from_millis(500),
        ));
    }
}
