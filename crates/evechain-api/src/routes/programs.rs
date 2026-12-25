use crate::authentication::verify_program_submission_auth;
use crate::errors::{ApiError, ApiResult};
use crate::state::ApiAppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use evechain_core::language::SubmitProgramRequest;
use evechain_types::{
    canonical_json_bytes, now_ms, verify_ed25519, ProgramSubmission,
};
use serde::{Deserialize, Serialize};

const PROGRAM_READ_WINDOW_MS: u64 = 5 * 60 * 1_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedProgramReadRequest {
    pub request_id: String,
    pub network_id: String,
    pub program_id: String,
    pub actor_pubkey: String,
    pub timestamp_ms: u64,
    pub signature: String,
}

impl SignedProgramReadRequest {
    pub fn canonical_signing_bytes(
        request_id: &str,
        network_id: &str,
        program_id: &str,
        actor_pubkey: &str,
        timestamp_ms: u64,
    ) -> Result<Vec<u8>, evechain_types::VNetworkError> {
        canonical_json_bytes(&serde_json::json!({
            "actor_pubkey": actor_pubkey,
            "domain": "evechain/program-read/v1",
            "network_id": network_id,
            "program_id": program_id,
            "request_id": request_id,
            "timestamp_ms": timestamp_ms,
        }))
    }

    pub fn signing_bytes(&self) -> Result<Vec<u8>, evechain_types::VNetworkError> {
        Self::canonical_signing_bytes(
            &self.request_id,
            &self.network_id,
            &self.program_id,
            &self.actor_pubkey,
            self.timestamp_ms,
        )
    }

    fn verify_for_program(&self, program: &ProgramSubmission) -> ApiResult<()> {
        let now = now_ms();
        if self.request_id.trim().is_empty()
            || self.request_id.len() > 256
            || self.network_id != program.network_id
            || self.program_id != program.program_id
            || self.actor_pubkey != program.submitter_pubkey
            || self.timestamp_ms > now
            || now.saturating_sub(self.timestamp_ms) > PROGRAM_READ_WINDOW_MS
        {
            return Err(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "PROGRAM_READ_SCOPE_INVALID",
                "program read request is stale or does not match the program submitter, network and ID",
            ));
        }
        verify_ed25519(
            &self.actor_pubkey,
            &self.signing_bytes().map_err(ApiError::from)?,
            &self.signature,
        )
        .map_err(ApiError::from)
    }
}

fn public_program_summary(program: &ProgramSubmission) -> serde_json::Value {
    // The anonymous representation contains commitments and lifecycle state
    // only. Source, imports, execution arguments, outputs, IDs created during
    // execution and quorum certificates remain submitter-authorized data.
    serde_json::json!({
        "program_id": program.program_id,
        "file_kind": program.file_kind,
        "source_hash": program.source_hash,
        "compiled_program_hash": program.compiled_program_hash,
        "language_version": program.language_version,
        "compiler_version": program.compiler_version,
        "protocol_version": program.protocol_version,
        "network_id": program.network_id,
        "status": program.status,
        "failed_operation_index": program.failed_operation_index,
        "submitted_at_ms": program.submitted_at_ms,
        "updated_at_ms": program.updated_at_ms,
    })
}

pub async fn submit_program(
    State(app): State<ApiAppState>,
    Json(req): Json<SubmitProgramRequest>,
) -> ApiResult<Json<ProgramSubmission>> {
    verify_program_submission_auth(&req)?;
    let sub = app.backend.submit_program(req).await?;
    Ok(Json(sub))
}

pub async fn get_program(
    State(app): State<ApiAppState>,
    Path(program_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    let sub = state.programs.get(&program_id).ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "PROGRAM_NOT_FOUND",
            format!("program `{program_id}` not found"),
        )
    })?;
    Ok(Json(public_program_summary(sub)))
}

pub async fn get_program_status(
    State(app): State<ApiAppState>,
    Path(program_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    let sub = state.programs.get(&program_id).ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "PROGRAM_NOT_FOUND",
            format!("program `{program_id}` not found"),
        )
    })?;
    Ok(Json(public_program_summary(sub)))
}

pub async fn get_program_authorized(
    State(app): State<ApiAppState>,
    Path(program_id): Path<String>,
    Json(request): Json<SignedProgramReadRequest>,
) -> ApiResult<Json<ProgramSubmission>> {
    let state = app.backend.state_snapshot().await;
    let program = state.programs.get(&program_id).ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "PROGRAM_NOT_FOUND",
            format!("program `{program_id}` not found"),
        )
    })?;
    request.verify_for_program(program)?;
    Ok(Json(program.clone()))
}

#[cfg(test)]
mod program_read_privacy_tests {
    use super::*;
    use evechain_types::KeypairMaterial;

    #[test]
    fn signed_program_read_is_bound_to_submitter_network_and_program() {
        let key = KeypairMaterial::generate("program-read-owner");
        let now = now_ms();
        let program = ProgramSubmission {
            program_id: "program-a".to_string(),
            file_name: "private.src".to_string(),
            file_kind: "source".to_string(),
            source_bytes: "secret source".to_string(),
            source_hash: "a".repeat(64),
            language_version: "1".to_string(),
            compiler_version: "1".to_string(),
            imported_modules: Vec::new(),
            resolved_module_sources: Default::default(),
            compiled_program_hash: "b".repeat(64),
            protocol_version: "vector-network/2.2.0".to_string(),
            network_id: "network-a".to_string(),
            submitter_participant_id: "participant-a".to_string(),
            submitter_pubkey: key.public_key_hex.clone(),
            request_id: "submit-1".to_string(),
            nonce: 1,
            signature: String::new(),
            execution_params: Default::default(),
            status: evechain_types::ProgramLifecycleStatus::Received,
            failed_operation_index: None,
            error_message: None,
            resulting_event_ids: Vec::new(),
            consensus_certificate: None,
            final_state_root: None,
            created_entities: Vec::new(),
            outputs: Vec::new(),
            submitted_at_ms: now,
            updated_at_ms: now,
        };
        let mut request = SignedProgramReadRequest {
            request_id: "read-1".to_string(),
            network_id: "network-a".to_string(),
            program_id: "program-a".to_string(),
            actor_pubkey: key.public_key_hex.clone(),
            timestamp_ms: now,
            signature: String::new(),
        };
        request.signature = key.sign(&request.signing_bytes().unwrap()).unwrap();
        assert!(request.verify_for_program(&program).is_ok());

        let mut wrong_program = request.clone();
        wrong_program.program_id = "program-b".to_string();
        assert!(wrong_program.verify_for_program(&program).is_err());

        let mut wrong_network = request.clone();
        wrong_network.network_id = "network-b".to_string();
        assert!(wrong_network.verify_for_program(&program).is_err());

        let mut wrong_actor = request.clone();
        wrong_actor.actor_pubkey = "00".repeat(32);
        assert!(wrong_actor.verify_for_program(&program).is_err());

        let mut changed_signature = request.clone();
        changed_signature.signature = "00".repeat(64);
        assert!(changed_signature.verify_for_program(&program).is_err());
    }

    #[test]
    fn anonymous_program_summary_omits_source_and_execution_secrets() {
        let key = KeypairMaterial::generate("program-summary-owner");
        let now = now_ms();
        let program = ProgramSubmission {
            program_id: "program-a".to_string(),
            file_name: "private.src".to_string(),
            file_kind: "source".to_string(),
            source_bytes: "do-not-disclose".to_string(),
            source_hash: "a".repeat(64),
            language_version: "1".to_string(),
            compiler_version: "1".to_string(),
            imported_modules: Vec::new(),
            resolved_module_sources: Default::default(),
            compiled_program_hash: "b".repeat(64),
            protocol_version: "vector-network/2.2.0".to_string(),
            network_id: "network-a".to_string(),
            submitter_participant_id: "participant-a".to_string(),
            submitter_pubkey: key.public_key_hex.clone(),
            request_id: "submit-1".to_string(),
            nonce: 1,
            signature: String::new(),
            execution_params: Default::default(),
            status: evechain_types::ProgramLifecycleStatus::Received,
            failed_operation_index: None,
            error_message: Some("private error".to_string()),
            resulting_event_ids: vec!["private-event".to_string()],
            consensus_certificate: None,
            final_state_root: None,
            created_entities: Vec::new(),
            outputs: vec!["private output".to_string()],
            submitted_at_ms: now,
            updated_at_ms: now,
        };
        let summary = public_program_summary(&program);
        assert!(summary.get("source_bytes").is_none());
        assert!(summary.get("resolved_module_sources").is_none());
        assert!(summary.get("execution_params").is_none());
        assert!(summary.get("outputs").is_none());
        assert!(summary.get("error_message").is_none());
        assert_eq!(
            summary.get("source_hash").unwrap(),
            &serde_json::json!("a".repeat(64))
        );
    }
}
