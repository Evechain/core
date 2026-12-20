use evechain_api::SignedOperationHttpRequest;
use evechain_core::identity::JoinNetworkRequest;
use evechain_core::language::SubmitProgramRequest;
use evechain_storage::CommittedProposalRecord;
use evechain_types::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum P2pGossipMessage {
    Proposal(Box<ConsensusProposal>),
    TokenTransportIntent(Box<TokenTransportIntent>),
    TokenTransportCertificate(Box<TokenTransportCertificate>),
    Support(ConsensusSupport),
    Certificate {
        proposal_id: String,
        certificate: QuorumCertificate,
    },
    Heartbeat {
        node_id: String,
        height: u64,
        state_root: String,
        timestamp_ms: u64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum P2pSyncRequest {
    GetMissingCommits {
        network_id: String,
        from_height: u64,
    },
    GetRoundChangeSupports {
        network_id: String,
        height: u64,
    },
    RelayProposal(Box<ConsensusProposal>),
    RelaySupport(ConsensusSupport),
    RelayCertificate {
        proposal_id: String,
        certificate: QuorumCertificate,
    },
    RelayTokenTransportIntent {
        network_id: String,
        forward_hops: u8,
        intent: Box<TokenTransportIntent>,
    },
    RelayTokenTransportCertificate {
        network_id: String,
        forward_hops: u8,
        certificate: Box<TokenTransportCertificate>,
    },
    RelayProgramSubmission {
        request_json: serde_json::Value,
    },
    /// Obtain a challenge from the scheduled proposer, which records it in
    /// the state used to validate the subsequent participant join.
    RelayIssueChallenge {
        network_id: String,
        forward_hops: u8,
    },
    /// Signed application requests sent only to a peer that advertises
    /// api-forward-v1 in its Identify agent metadata.
    RelayJoinParticipant {
        network_id: String,
        forward_hops: u8,
        request: Box<JoinNetworkRequest>,
    },
    RelayProgramSubmissionV1 {
        network_id: String,
        forward_hops: u8,
        request: Box<SubmitProgramRequest>,
    },
    RelaySignedOperation {
        network_id: String,
        forward_hops: u8,
        request: Box<SignedOperationHttpRequest>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForwardedApiKind {
    Challenge,
    Join,
    Program,
    Transaction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum P2pSyncResponse {
    Commits {
        network_id: String,
        head_height: u64,
        commits: Vec<CommittedProposalRecord>,
    },
    RoundChangeSupports {
        network_id: String,
        height: u64,
        supports: Vec<ConsensusSupport>,
    },
    Ack {
        accepted: bool,
        message: String,
    },
    ProgramForwardResult {
        ok: bool,
        response: serde_json::Value,
    },
    ForwardedApiResult {
        kind: ForwardedApiKind,
        result: serde_json::Value,
    },
}
