use crate::authentication::SignedOperationHttpRequest;
use crate::errors::{ApiError, ApiResult};
use crate::state::ApiAppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use vnetwork_core::state::TransactionReceipt;
use vnetwork_core::web4::{authorize_actor, resolve_actor};
use vnetwork_types::*;

const READ_REQUEST_WINDOW_MS: u64 = 300_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedWeb4ReadRequest {
    pub network_id: String,
    pub actor_pubkey: String,
    pub timestamp_ms: u64,
    pub signature: String,
}

impl SignedWeb4ReadRequest {
    pub fn signing_bytes(&self, scope: &ResourceScope) -> Result<Vec<u8>, ApiError> {
        canonical_json_bytes(&serde_json::json!({
            "actor_pubkey": self.actor_pubkey,
            "domain": "vnetwork/web4/read/v1",
            "network_id": self.network_id,
            "resource_scope": scope,
            "timestamp_ms": self.timestamp_ms,
        }))
        .map_err(ApiError::from)
    }

    fn verify(&self, state: &NetworkLedgerState, scope: &ResourceScope) -> ApiResult<()> {
        if !state.web4_enabled || self.network_id != state.network_id {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "WEB4_DISABLED_OR_WRONG_NETWORK",
                "Web4 reads require the matching network with Web4 enabled",
            ));
        }
        let now = now_ms();
        if now.abs_diff(self.timestamp_ms) > READ_REQUEST_WINDOW_MS {
            return Err(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "WEB4_READ_EXPIRED",
                "signed Web4 read request is outside the accepted time window",
            ));
        }
        let bytes = self.signing_bytes(scope)?;
        verify_ed25519(&self.actor_pubkey, &bytes, &self.signature).map_err(ApiError::from)?;
        let actor = resolve_actor(state, &self.actor_pubkey).map_err(ApiError::from)?;
        let permitted = authorize_actor(
            state,
            &actor,
            &self.actor_pubkey,
            scope,
            Web4Right::Read,
            "read",
            None,
            now,
        )
        .map_err(ApiError::from)?;
        if !permitted {
            return Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "WEB4_READ_DENIED",
                "actor does not have READ authority for this entity",
            ));
        }
        Ok(())
    }
}

pub async fn manage_operations(
    State(app): State<ApiAppState>,
    Json(req): Json<SignedOperationHttpRequest>,
) -> ApiResult<Json<TransactionReceipt>> {
    match &req.operation {
        NetworkOperation::CreateEntity { .. }
        | NetworkOperation::UpdateEntityMetadata { .. }
        | NetworkOperation::TransferEntityOwnership { .. }
        | NetworkOperation::RegisterAgent { .. }
        | NetworkOperation::EnrollAgentKey { .. }
        | NetworkOperation::RotateAgentKey { .. }
        | NetworkOperation::RevokeAgent { .. }
        | NetworkOperation::AssignAgent { .. }
        | NetworkOperation::RevokeAgentAssignment { .. }
        | NetworkOperation::UpdateAgentAssignment { .. }
        | NetworkOperation::MigrateLegacyParticipant { .. }
        | NetworkOperation::GrantCapability { .. }
        | NetworkOperation::RevokeCapability { .. } => {}
        _ => {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "INVALID_WEB4_OPERATION",
                "endpoint requires a Web4 entity, agent, assignment, migration or capability operation",
            ));
        }
    }
    let receipt = app.backend.submit_signed_operation(req).await?;
    Ok(Json(receipt))
}

pub async fn read_entity(
    State(app): State<ApiAppState>,
    Path(entity_id): Path<String>,
    Json(auth): Json<SignedWeb4ReadRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    let scope = ResourceScope::exact("ENTITY", &entity_id);
    auth.verify(&state, &scope)?;
    let entity = state.entities.get(&entity_id).cloned().ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "WEB4_ENTITY_NOT_FOUND",
            "entity not found",
        )
    })?;
    if entity.status != EntityStatus::Active {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "WEB4_ENTITY_INACTIVE",
            "inactive entities are not available through the Web4 read endpoint",
        ));
    }
    let assignments: Vec<_> = state
        .agent_assignments
        .values()
        .filter(|assignment| assignment.entity_id == entity_id)
        .cloned()
        .collect();
    let agents: Vec<_> = assignments
        .iter()
        .filter_map(|assignment| {
            state.agents.get(&assignment.agent_id).map(|agent| {
                serde_json::json!({
                    "assignment": assignment,
                    "agent": agent,
                })
            })
        })
        .collect();
    let capabilities: Vec<_> = state
        .capability_grants
        .values()
        .filter(|grant| grant.scope == scope)
        .cloned()
        .collect();
    Ok(Json(serde_json::json!({
        "entity": entity,
        "assignments": assignments,
        "agents": agents,
        "capabilities": capabilities,
    })))
}

pub async fn read_person(
    State(app): State<ApiAppState>,
    Path(person_id): Path<String>,
    Json(auth): Json<SignedWeb4ReadRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    if !state.web4_enabled {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "WEB4_DISABLED",
            "Web4 is not enabled on this network",
        ));
    }
    let person = state.persons.get(&person_id).cloned().ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "WEB4_PERSON_NOT_FOUND",
            "person not found",
        )
    })?;
    let scope = ResourceScope::exact("ENTITY", &person.personal_entity_id);
    auth.verify(&state, &scope)?;
    let entity = state.entities.get(&person.personal_entity_id).ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "WEB4_PERSONAL_ENTITY_NOT_FOUND",
            "personal entity not found",
        )
    })?;
    let agent = state.agents.get(&person.personal_agent_id).ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "WEB4_PERSONAL_AGENT_NOT_FOUND",
            "personal agent not found",
        )
    })?;
    let assignment = state
        .agent_assignments
        .values()
        .find(|assignment| {
            assignment.entity_id == person.personal_entity_id
                && assignment.agent_id == person.personal_agent_id
        })
        .cloned();
    let safe_person = serde_json::json!({
        "person_id": person.person_id,
        "participant_id": person.participant_id,
        "display_name": person.display_name,
        "personal_entity_id": person.personal_entity_id,
        "personal_agent_id": person.personal_agent_id,
        "created_at_ms": person.created_at_ms,
    });
    Ok(Json(serde_json::json!({
        "person": safe_person,
        "entity": entity,
        "agent": agent,
        "assignment": assignment,
    })))
}

pub async fn list_public_summary(
    State(app): State<ApiAppState>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    if !state.web4_enabled {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "WEB4_DISABLED",
            "Web4 is not enabled on this network",
        ));
    }
    let entities: Vec<_> = state.entities.values().map(|entity| {
        serde_json::json!({
            "entity_id": entity.entity_id,
            "entity_type": entity.entity_type,
            "status": entity.status,
            "version": entity.version,
        })
    }).collect();
    let agents: Vec<_> = state.agents.values().map(|agent| {
        serde_json::json!({
            "agent_id": agent.agent_id,
            "status": agent.status,
            "controller": agent.controller,
            "key_version": agent.key_version,
        })
    }).collect();
    let mut counts = BTreeMap::new();
    counts.insert("persons", state.persons.len());
    counts.insert("entities", state.entities.len());
    counts.insert("agents", state.agents.len());
    counts.insert("assignments", state.agent_assignments.len());
    counts.insert("capability_grants", state.capability_grants.len());
    Ok(Json(serde_json::json!({
        "network_id": state.network_id,
        "web4_enabled": state.web4_enabled,
        "counts": counts,
        "entities": entities,
        "agents": agents,
    })))
}
