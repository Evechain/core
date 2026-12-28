use crate::state::NetworkLedgerState;
use evechain_types::*;
use std::collections::{BTreeMap, BTreeSet};

/// Request metadata shared by a Web4 state transition.
#[derive(Debug, Clone, Copy)]
pub struct Web4ActorContext<'a> {
    pub actor_pubkey: &'a str,
    pub timestamp_ms: u64,
}

/// Authorization facts evaluated against one immutable ledger snapshot.
#[derive(Debug, Clone, Copy)]
pub struct AuthorizationRequest<'a> {
    pub actor: &'a PrincipalRef,
    pub actor_pubkey: &'a str,
    pub scope: &'a ResourceScope,
    pub right: Web4Right,
    pub operation: &'a str,
    pub amount: Option<u128>,
    pub now_ms: u64,
}

struct Web4EventInput<'a> {
    entity_kind: &'a str,
    entity_id: &'a str,
    operation: &'a str,
    actor_pubkey: &'a str,
    payload: serde_json::Value,
    before_hash: String,
    timestamp_ms: u64,
}

pub fn apply_create_entity(
    state: &mut NetworkLedgerState,
    entity_id: &str,
    entity_type: EntityType,
    name: &str,
    parent_entity_id: Option<&str>,
    metadata: &BTreeMap<String, String>,
    context: Web4ActorContext<'_>,
) -> EResult<(EntityRecord, LedgerEvent)> {
    ensure_web4_enabled(state)?;
    validate_metadata(metadata)?;
    let actor = resolve_actor(state, context.actor_pubkey)?;
    if actor.kind == PrincipalKind::Agent {
        return Err(EvechainError::Authorization(
            "agents cannot create or own entities".to_string(),
        ));
    }
    if !entity_id.starts_with("ent_") || state.entities.contains_key(entity_id) {
        return Err(EvechainError::AlreadyExists(format!(
            "entity id {entity_id} is invalid or already registered"
        )));
    }
    if let Some(parent_id) = parent_entity_id {
        let parent = state.entities.get(parent_id).ok_or_else(|| {
            EvechainError::NotFound(format!("parent entity {parent_id} not found"))
        })?;
        if parent.status != EntityStatus::Active
            || !can_control_entity(state, &actor, parent_id, context.timestamp_ms)
        {
            return Err(EvechainError::Authorization(
                "creating a child entity requires OWN authority over its parent".to_string(),
            ));
        }
    }
    let before_hash = state.compute_state_root()?;
    let entity = EntityRecord {
        entity_id: entity_id.to_string(),
        entity_type,
        name: name.trim().to_string(),
        creator: actor.clone(),
        owner: actor.clone(),
        controller: actor,
        parent_entity_id: parent_entity_id.map(str::to_string),
        status: EntityStatus::Active,
        metadata: metadata.clone(),
        created_at_ms: context.timestamp_ms,
        updated_at_ms: context.timestamp_ms,
        version: 1,
    };
    entity.validate()?;
    state
        .entities
        .insert(entity.entity_id.clone(), entity.clone());
    let event = append_web4_event(
        state,
        Web4EventInput {
            entity_kind: "entity",
            entity_id: &entity.entity_id,
            operation: "WEB4_ENTITY_CREATE",
            actor_pubkey: context.actor_pubkey,
            payload: serde_json::json!({ "entity": entity }),
            before_hash,
            timestamp_ms: context.timestamp_ms,
        },
    )?;
    Ok((entity, event))
}

pub fn apply_update_entity_metadata(
    state: &mut NetworkLedgerState,
    entity_id: &str,
    metadata: &BTreeMap<String, String>,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(EntityRecord, LedgerEvent)> {
    ensure_web4_enabled(state)?;
    validate_metadata(metadata)?;
    let actor = resolve_actor(state, actor_pubkey)?;
    let mut entity = state
        .entities
        .get(entity_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("entity {entity_id} not found")))?;
    if entity.status != EntityStatus::Active
        || !authorize_actor(
            state,
            AuthorizationRequest {
                actor: &actor,
                actor_pubkey,
                scope: &ResourceScope::exact("ENTITY", entity_id),
                right: Web4Right::Write,
                operation: "update_metadata",
                amount: None,
                now_ms: timestamp_ms,
            },
        )?
    {
        return Err(EvechainError::Authorization(
            "WRITE authority is required to update entity metadata".to_string(),
        ));
    }
    let before_hash = state.compute_state_root()?;
    entity.metadata = metadata.clone();
    entity.updated_at_ms = timestamp_ms;
    entity.version = entity
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("entity version overflow".to_string()))?;
    entity.validate()?;
    state.entities.insert(entity_id.to_string(), entity.clone());
    let event = append_web4_event(
        state,
        Web4EventInput {
            entity_kind: "entity",
            entity_id,
            operation: "WEB4_ENTITY_METADATA_UPDATE",
            actor_pubkey,
            payload: serde_json::json!({ "entity": entity }),
            before_hash,
            timestamp_ms,
        },
    )?;
    Ok((entity, event))
}

pub fn apply_execute_entity_action(
    state: &mut NetworkLedgerState,
    entity_id: &str,
    action: &str,
    args: &BTreeMap<String, String>,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(EntityRecord, LedgerEvent)> {
    let mut staged = state.clone();
    let result = apply_execute_entity_action_inner(
        &mut staged,
        entity_id,
        action,
        args,
        actor_pubkey,
        timestamp_ms,
    )?;
    crate::supply::verify_all_economic_supply_conservation(&staged)?;
    *state = staged;
    Ok(result)
}

fn apply_execute_entity_action_inner(
    state: &mut NetworkLedgerState,
    entity_id: &str,
    action: &str,
    args: &BTreeMap<String, String>,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(EntityRecord, LedgerEvent)> {
    ensure_web4_enabled(state)?;
    let actor = resolve_actor(state, actor_pubkey)?;
    // The payer is protocol metadata carried by the signed operation, not an
    // argument visible to the entity action implementation.
    let mut action_args = args.clone();
    let requested_compute_payer = action_args.remove("compute_payer_wallet_id");
    let entity = state
        .entities
        .get(entity_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("entity {entity_id} not found")))?;
    if entity.status != EntityStatus::Active {
        return Err(EvechainError::Authorization(
            "inactive entities cannot execute Web4 actions".to_string(),
        ));
    }
    let amount = match action {
        "set_metadata" | "remove_metadata" => None,
        "increment_counter" => {
            let delta = args
                .get("delta")
                .ok_or_else(|| {
                    EvechainError::Validation(
                        "increment_counter requires a decimal delta argument".to_string(),
                    )
                })?
                .parse::<u128>()
                .map_err(|_| {
                    EvechainError::Validation(
                        "increment_counter delta must be a valid u128 decimal string".to_string(),
                    )
                })?;
            if delta == 0 {
                return Err(EvechainError::Validation(
                    "increment_counter delta must be greater than zero".to_string(),
                ));
            }
            Some(delta)
        }
        _ => {
            return Err(EvechainError::Validation(format!(
                "unsupported deterministic Web4 entity action {action}"
            )));
        }
    };
    let scope = ResourceScope::exact("ENTITY", entity_id);
    if !authorize_actor(
        state,
        AuthorizationRequest {
            actor: &actor,
            actor_pubkey,
            scope: &scope,
            right: Web4Right::Act,
            operation: action,
            amount,
            now_ms: timestamp_ms,
        },
    )? {
        return Err(EvechainError::Authorization(format!(
            "ACT capability does not permit {action} on entity {entity_id}"
        )));
    }
    let input_bytes = canonical_json_bytes(args)?.len() as u128;
    let compute_base = match action {
        "increment_counter" => 2u128,
        "set_metadata" | "remove_metadata" => 1u128,
        _ => 1u128,
    };
    let compute_units = compute_base
        .checked_add(input_bytes.div_ceil(64))
        .ok_or_else(|| EvechainError::Validation("entity Compute cost overflow".to_string()))?;
    let before_hash = state.compute_state_root()?;
    let compute_payer_wallet = crate::economy::consume_resource_from_explicit_wallet(
        state,
        "compute",
        requested_compute_payer.as_deref(),
        compute_units,
        actor_pubkey,
        "entity_action_execution",
        timestamp_ms,
    )?;
    let updated = apply_entity_action_to_record(entity, action, &action_args, timestamp_ms)?;
    updated.validate()?;
    state
        .entities
        .insert(entity_id.to_string(), updated.clone());
    let event = append_web4_event(
        state,
        Web4EventInput {
            entity_kind: "entity",
            entity_id,
            operation: "WEB4_ENTITY_ACTION_EXECUTE",
            actor_pubkey,
            payload: serde_json::json!({
                "action": action,
                "args": args,
                "compute_consumed": if compute_payer_wallet.is_some() { compute_units.to_string() } else { "0".to_string() },
                "compute_payer_wallet": compute_payer_wallet,
                "entity": updated,
            }),
            before_hash,
            timestamp_ms,
        },
    )?;
    Ok((updated, event))
}

pub fn apply_entity_action_to_record(
    mut entity: EntityRecord,
    action: &str,
    args: &BTreeMap<String, String>,
    timestamp_ms: u64,
) -> EResult<EntityRecord> {
    match action {
        "set_metadata" => {
            if args.len() != 2 {
                return Err(EvechainError::Validation(
                    "set_metadata requires exactly key and value arguments".to_string(),
                ));
            }
            let key = args.get("key").ok_or_else(|| {
                EvechainError::Validation("set_metadata requires key".to_string())
            })?;
            let value = args.get("value").ok_or_else(|| {
                EvechainError::Validation("set_metadata requires value".to_string())
            })?;
            entity.metadata.insert(key.clone(), value.clone());
        }
        "remove_metadata" => {
            if args.len() != 1 {
                return Err(EvechainError::Validation(
                    "remove_metadata requires exactly one key argument".to_string(),
                ));
            }
            let key = args.get("key").ok_or_else(|| {
                EvechainError::Validation("remove_metadata requires key".to_string())
            })?;
            if entity.metadata.remove(key).is_none() {
                return Err(EvechainError::NotFound(format!(
                    "metadata key {key} does not exist"
                )));
            }
        }
        "increment_counter" => {
            if args.len() != 2 {
                return Err(EvechainError::Validation(
                    "increment_counter requires exactly key and delta arguments".to_string(),
                ));
            }
            let key = args.get("key").ok_or_else(|| {
                EvechainError::Validation("increment_counter requires key".to_string())
            })?;
            let delta = args
                .get("delta")
                .ok_or_else(|| {
                    EvechainError::Validation("increment_counter requires delta".to_string())
                })?
                .parse::<u128>()
                .map_err(|_| {
                    EvechainError::Validation(
                        "increment_counter delta must be a valid u128 decimal string".to_string(),
                    )
                })?;
            if delta == 0 {
                return Err(EvechainError::Validation(
                    "increment_counter delta must be greater than zero".to_string(),
                ));
            }
            let current = entity
                .metadata
                .get(key)
                .map(|value| value.parse::<u128>())
                .transpose()
                .map_err(|_| {
                    EvechainError::Validation(
                        "increment_counter target metadata must contain a u128 decimal string"
                            .to_string(),
                    )
                })?
                .unwrap_or(0);
            let next = current
                .checked_add(delta)
                .ok_or_else(|| EvechainError::Validation("entity counter overflow".to_string()))?;
            entity.metadata.insert(key.clone(), next.to_string());
        }
        _ => {
            return Err(EvechainError::Validation(format!(
                "unsupported deterministic Web4 entity action {action}"
            )));
        }
    }
    validate_metadata(&entity.metadata)?;
    entity.updated_at_ms = timestamp_ms;
    entity.version = entity
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("entity version overflow".to_string()))?;
    Ok(entity)
}

pub fn apply_transfer_entity_ownership(
    state: &mut NetworkLedgerState,
    entity_id: &str,
    new_owner: &PrincipalRef,
    new_controller: &PrincipalRef,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(EntityRecord, LedgerEvent)> {
    ensure_web4_enabled(state)?;
    let actor = resolve_actor(state, actor_pubkey)?;
    let mut entity = state
        .entities
        .get(entity_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("entity {entity_id} not found")))?;
    if entity.status != EntityStatus::Active
        || !can_control_entity(state, &actor, entity_id, timestamp_ms)
    {
        return Err(EvechainError::Authorization(
            "OWN authority is required to transfer entity ownership".to_string(),
        ));
    }
    ensure_principal_exists(state, new_owner)?;
    ensure_principal_exists(state, new_controller)?;
    if new_owner.kind == PrincipalKind::Agent {
        return Err(EvechainError::Authorization(
            "an agent cannot become an entity owner".to_string(),
        ));
    }
    if new_controller.kind == PrincipalKind::Agent {
        let controller_agent = state.agents.get(&new_controller.id).ok_or_else(|| {
            EvechainError::NotFound("new entity controller agent not found".to_string())
        })?;
        if !controller_agent.is_active_at(timestamp_ms) {
            return Err(EvechainError::Authorization(
                "a pending, suspended or revoked agent cannot control an entity".to_string(),
            ));
        }
    }
    let before_hash = state.compute_state_root()?;
    entity.owner = new_owner.clone();
    entity.controller = new_controller.clone();
    entity.updated_at_ms = timestamp_ms;
    entity.version = entity
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("entity version overflow".to_string()))?;
    entity.validate()?;
    state.entities.insert(entity_id.to_string(), entity.clone());
    let event = append_web4_event(
        state,
        Web4EventInput {
            entity_kind: "entity",
            entity_id,
            operation: "WEB4_ENTITY_OWNERSHIP_TRANSFER",
            actor_pubkey,
            payload: serde_json::json!({ "entity": entity }),
            before_hash,
            timestamp_ms,
        },
    )?;
    Ok((entity, event))
}

pub fn apply_register_agent(
    state: &mut NetworkLedgerState,
    agent_id: &str,
    controller: &PrincipalRef,
    metadata: &BTreeMap<String, String>,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(AgentIdentity, LedgerEvent)> {
    ensure_web4_enabled(state)?;
    validate_metadata(metadata)?;
    let actor = resolve_actor(state, actor_pubkey)?;
    if !agent_id.starts_with("agt_") || state.agents.contains_key(agent_id) {
        return Err(EvechainError::AlreadyExists(format!(
            "agent id {agent_id} is invalid or already registered"
        )));
    }
    ensure_principal_exists(state, controller)?;
    match controller.kind {
        PrincipalKind::Person if controller != &actor => {
            return Err(EvechainError::Authorization(
                "only a person may register an agent under their own control".to_string(),
            ));
        }
        PrincipalKind::Entity
            if !can_control_entity(state, &actor, &controller.id, timestamp_ms) =>
        {
            return Err(EvechainError::Authorization(
                "registering an entity-controlled agent requires OWN authority over that entity"
                    .to_string(),
            ));
        }
        PrincipalKind::Agent => {
            return Err(EvechainError::Authorization(
                "an agent cannot register another agent as its controller".to_string(),
            ));
        }
        _ => {}
    }
    let before_hash = state.compute_state_root()?;
    let agent = AgentIdentity {
        agent_id: agent_id.to_string(),
        controller: controller.clone(),
        public_key_hex: None,
        status: AgentStatus::PendingKey,
        key_version: 1,
        key_rotation_history: Vec::new(),
        created_at_ms: timestamp_ms,
        activated_at_ms: None,
        revoked_at_ms: None,
        metadata: metadata.clone(),
    };
    agent.validate()?;
    state.agents.insert(agent_id.to_string(), agent.clone());
    let event = append_web4_event(
        state,
        Web4EventInput {
            entity_kind: "agent",
            entity_id: agent_id,
            operation: "WEB4_AGENT_REGISTER",
            actor_pubkey,
            payload: serde_json::json!({ "agent": agent }),
            before_hash,
            timestamp_ms,
        },
    )?;
    Ok((agent, event))
}

pub fn apply_enroll_agent_key(
    state: &mut NetworkLedgerState,
    agent_id: &str,
    public_key_hex: &str,
    pop_nonce: &str,
    pop_signature: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(AgentIdentity, LedgerEvent)> {
    ensure_web4_enabled(state)?;
    if pop_nonce.trim().is_empty() || pop_signature.trim().is_empty() {
        return Err(EvechainError::Authorization(
            "agent key enrollment requires proof-of-possession nonce and signature".to_string(),
        ));
    }
    canonical_ed25519_pubkey_bytes(public_key_hex)?;
    let actor = resolve_actor(state, actor_pubkey)?;
    let mut agent = state
        .agents
        .get(agent_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("agent {agent_id} not found")))?;
    if agent.status != AgentStatus::PendingKey || agent.public_key_hex.is_some() {
        return Err(EvechainError::Authorization(
            "agent key can only be enrolled once while PENDING_KEY".to_string(),
        ));
    }
    ensure_controller_authority(state, &agent.controller, &actor, timestamp_ms)?;
    if state.agents.values().any(|existing| {
        existing.agent_id != agent_id
            && (existing.public_key_hex.as_deref() == Some(public_key_hex)
                || existing.key_rotation_history.iter().any(|record| {
                    record.previous_public_key_hex == public_key_hex
                        || record.new_public_key_hex == public_key_hex
                }))
    }) || state
        .persons
        .values()
        .any(|person| person.public_key_hex == public_key_hex)
    {
        return Err(EvechainError::AlreadyExists(
            "agent public key is already registered or historically bound to another principal"
                .to_string(),
        ));
    }
    let message = agent_key_enrollment_signing_bytes(
        &state.network_id,
        agent_id,
        public_key_hex,
        agent.key_version,
        pop_nonce,
    )?;
    verify_ed25519(public_key_hex, &message, pop_signature)?;
    let before_hash = state.compute_state_root()?;
    agent.public_key_hex = Some(public_key_hex.to_string());
    agent.status = AgentStatus::Active;
    agent.activated_at_ms = Some(timestamp_ms);
    agent.validate()?;
    state.agents.insert(agent_id.to_string(), agent.clone());
    let event = append_web4_event(
        state,
        Web4EventInput {
            entity_kind: "agent",
            entity_id: agent_id,
            operation: "WEB4_AGENT_KEY_ENROLL",
            actor_pubkey,
            payload: serde_json::json!({
                "agent": agent,
                "proof_of_possession": {
                    "public_key_hex": public_key_hex,
                    "key_version": 1,
                    "pop_nonce": pop_nonce,
                    "pop_signature": pop_signature,
                }
            }),
            before_hash,
            timestamp_ms,
        },
    )?;
    Ok((agent, event))
}

pub fn apply_rotate_agent_key(
    state: &mut NetworkLedgerState,
    agent_id: &str,
    new_public_key_hex: &str,
    pop_nonce: &str,
    pop_signature: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(AgentIdentity, LedgerEvent)> {
    ensure_web4_enabled(state)?;
    if pop_nonce.trim().is_empty() || pop_signature.trim().is_empty() {
        return Err(EvechainError::Authorization(
            "agent key rotation requires proof-of-possession nonce and signature".to_string(),
        ));
    }
    canonical_ed25519_pubkey_bytes(new_public_key_hex)?;
    let actor = resolve_actor(state, actor_pubkey)?;
    let mut agent = state
        .agents
        .get(agent_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("agent {agent_id} not found")))?;
    if agent.status != AgentStatus::Active {
        return Err(EvechainError::Authorization(
            "only an active agent can rotate its enrolled key".to_string(),
        ));
    }
    ensure_controller_authority(state, &agent.controller, &actor, timestamp_ms)?;
    if agent.public_key_hex.as_deref() == Some(new_public_key_hex)
        || state
            .persons
            .values()
            .any(|person| person.public_key_hex == new_public_key_hex)
        || state.agents.values().any(|existing| {
            existing.agent_id != agent_id
                && (existing.public_key_hex.as_deref() == Some(new_public_key_hex)
                    || existing.key_rotation_history.iter().any(|record| {
                        record.previous_public_key_hex == new_public_key_hex
                            || record.new_public_key_hex == new_public_key_hex
                    }))
        })
        || agent.key_rotation_history.iter().any(|record| {
            record.previous_public_key_hex == new_public_key_hex
                || record.new_public_key_hex == new_public_key_hex
        })
    {
        return Err(EvechainError::AlreadyExists(
            "agent rotation key has already been used by another principal or in this agent's history"
                .to_string(),
        ));
    }
    let next_version = agent
        .key_version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("agent key version overflow".to_string()))?;
    let message = agent_key_enrollment_signing_bytes(
        &state.network_id,
        agent_id,
        new_public_key_hex,
        next_version,
        pop_nonce,
    )?;
    verify_ed25519(new_public_key_hex, &message, pop_signature)?;
    let previous_key = agent.public_key_hex.clone().ok_or_else(|| {
        EvechainError::Authorization("active agent has no current public key".to_string())
    })?;
    let before_hash = state.compute_state_root()?;
    agent.key_rotation_history.push(AgentKeyRotationRecord {
        key_version: next_version,
        previous_public_key_hex: previous_key,
        new_public_key_hex: new_public_key_hex.to_string(),
        rotated_at_ms: timestamp_ms,
    });
    agent.public_key_hex = Some(new_public_key_hex.to_string());
    agent.key_version = next_version;
    agent.validate()?;
    state.agents.insert(agent_id.to_string(), agent.clone());
    let event = append_web4_event(
        state,
        Web4EventInput {
            entity_kind: "agent",
            entity_id: agent_id,
            operation: "WEB4_AGENT_KEY_ROTATE",
            actor_pubkey,
            payload: serde_json::json!({
                "agent": agent,
                "proof_of_possession": {
                    "public_key_hex": new_public_key_hex,
                    "key_version": next_version,
                    "pop_nonce": pop_nonce,
                    "pop_signature": pop_signature,
                },
            }),
            before_hash,
            timestamp_ms,
        },
    )?;
    Ok((agent, event))
}

pub fn apply_revoke_agent(
    state: &mut NetworkLedgerState,
    agent_id: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(AgentIdentity, Vec<LedgerEvent>)> {
    ensure_web4_enabled(state)?;
    let actor = resolve_actor(state, actor_pubkey)?;
    let mut agent = state
        .agents
        .get(agent_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("agent {agent_id} not found")))?;
    ensure_controller_authority(state, &agent.controller, &actor, timestamp_ms)?;
    if agent.status == AgentStatus::Revoked {
        return Err(EvechainError::Authorization(
            "agent is already revoked".to_string(),
        ));
    }
    let before_hash = state.compute_state_root()?;
    agent.status = AgentStatus::Revoked;
    agent.revoked_at_ms = Some(timestamp_ms);
    agent.validate()?;
    state.agents.insert(agent_id.to_string(), agent.clone());
    let mut revoked_assignments = Vec::new();
    for assignment in state.agent_assignments.values_mut() {
        if assignment.agent_id == agent_id && assignment.status != AssignmentStatus::Revoked {
            assignment.status = AssignmentStatus::Revoked;
            assignment.revoked_at_ms = Some(timestamp_ms);
            assignment.version = assignment.version.checked_add(1).ok_or_else(|| {
                EvechainError::Validation("agent assignment version overflow".to_string())
            })?;
            assignment.validate()?;
            revoked_assignments.push(assignment.clone());
        }
    }
    let event = append_web4_event(
        state,
        Web4EventInput {
            entity_kind: "agent",
            entity_id: agent_id,
            operation: "WEB4_AGENT_REVOKE",
            actor_pubkey,
            payload: serde_json::json!({ "agent": agent, "assignments": revoked_assignments }),
            before_hash,
            timestamp_ms,
        },
    )?;
    Ok((agent, vec![event]))
}

pub fn apply_assign_agent(
    state: &mut NetworkLedgerState,
    assignment_id: &str,
    entity_id: &str,
    agent_id: &str,
    capability_grant_ids: &BTreeSet<String>,
    expires_at_ms: Option<u64>,
    context: Web4ActorContext<'_>,
) -> EResult<(AgentAssignment, LedgerEvent)> {
    ensure_web4_enabled(state)?;
    let actor = resolve_actor(state, context.actor_pubkey)?;
    let entity = state
        .entities
        .get(entity_id)
        .ok_or_else(|| EvechainError::NotFound(format!("entity {entity_id} not found")))?;
    if entity.status != EntityStatus::Active
        || !can_control_entity(state, &actor, entity_id, context.timestamp_ms)
    {
        return Err(EvechainError::Authorization(
            "OWN authority is required to assign agents to an entity".to_string(),
        ));
    }
    let agent = state
        .agents
        .get(agent_id)
        .ok_or_else(|| EvechainError::NotFound(format!("agent {agent_id} not found")))?;
    if matches!(agent.status, AgentStatus::Revoked | AgentStatus::Suspended) {
        return Err(EvechainError::Authorization(
            "revoked or suspended agents cannot be assigned".to_string(),
        ));
    }
    if state.agent_assignments.values().any(|assignment| {
        assignment.entity_id == entity_id
            && assignment.agent_id == agent_id
            && assignment.is_active_at(context.timestamp_ms)
    }) {
        return Err(EvechainError::AlreadyExists(
            "agent already has an active assignment to this entity".to_string(),
        ));
    }
    for grant_id in capability_grant_ids {
        let grant = state.capability_grants.get(grant_id).ok_or_else(|| {
            EvechainError::NotFound(format!("capability grant {grant_id} not found"))
        })?;
        if grant.subject != PrincipalRef::new(PrincipalKind::Agent, agent_id)
            || grant.scope != ResourceScope::exact("ENTITY", entity_id)
            || !capability_chain_is_active(state, grant, context.timestamp_ms, &mut BTreeSet::new())
        {
            return Err(EvechainError::Authorization(
                "assignment capability must be active, agent-bound and scoped to this entity"
                    .to_string(),
            ));
        }
    }
    let before_hash = state.compute_state_root()?;
    let assignment = AgentAssignment {
        assignment_id: assignment_id.to_string(),
        entity_id: entity_id.to_string(),
        agent_id: agent_id.to_string(),
        grantor: actor,
        capability_grant_ids: capability_grant_ids.clone(),
        status: AssignmentStatus::Active,
        created_at_ms: context.timestamp_ms,
        expires_at_ms,
        revoked_at_ms: None,
        version: 1,
    };
    assignment.validate()?;
    if state.agent_assignments.contains_key(assignment_id) {
        return Err(EvechainError::AlreadyExists(format!(
            "assignment {assignment_id} already exists"
        )));
    }
    state
        .agent_assignments
        .insert(assignment_id.to_string(), assignment.clone());
    let event = append_web4_event(
        state,
        Web4EventInput {
            entity_kind: "agent_assignment",
            entity_id: assignment_id,
            operation: "WEB4_AGENT_ASSIGN",
            actor_pubkey: context.actor_pubkey,
            payload: serde_json::json!({ "assignment": assignment }),
            before_hash,
            timestamp_ms: context.timestamp_ms,
        },
    )?;
    Ok((assignment, event))
}

pub fn apply_revoke_agent_assignment(
    state: &mut NetworkLedgerState,
    assignment_id: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(AgentAssignment, LedgerEvent)> {
    ensure_web4_enabled(state)?;
    let actor = resolve_actor(state, actor_pubkey)?;
    let mut assignment = state
        .agent_assignments
        .get(assignment_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("assignment {assignment_id} not found")))?;
    if !can_control_entity(state, &actor, &assignment.entity_id, timestamp_ms) {
        return Err(EvechainError::Authorization(
            "OWN authority is required to revoke an agent assignment".to_string(),
        ));
    }
    if assignment.status == AssignmentStatus::Revoked {
        return Err(EvechainError::Authorization(
            "agent assignment is already revoked".to_string(),
        ));
    }
    let before_hash = state.compute_state_root()?;
    assignment.status = AssignmentStatus::Revoked;
    assignment.revoked_at_ms = Some(timestamp_ms);
    assignment.version = assignment
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("assignment version overflow".to_string()))?;
    assignment.validate()?;
    state
        .agent_assignments
        .insert(assignment_id.to_string(), assignment.clone());
    let event = append_web4_event(
        state,
        Web4EventInput {
            entity_kind: "agent_assignment",
            entity_id: assignment_id,
            operation: "WEB4_AGENT_ASSIGNMENT_REVOKE",
            actor_pubkey,
            payload: serde_json::json!({ "assignment": assignment }),
            before_hash,
            timestamp_ms,
        },
    )?;
    Ok((assignment, event))
}

pub fn apply_update_agent_assignment(
    state: &mut NetworkLedgerState,
    assignment_id: &str,
    capability_grant_ids: &BTreeSet<String>,
    expires_at_ms: Option<u64>,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(AgentAssignment, LedgerEvent)> {
    ensure_web4_enabled(state)?;
    let actor = resolve_actor(state, actor_pubkey)?;
    let mut assignment = state
        .agent_assignments
        .get(assignment_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("assignment {assignment_id} not found")))?;
    if !assignment.is_active_at(timestamp_ms)
        || !can_control_entity(state, &actor, &assignment.entity_id, timestamp_ms)
    {
        return Err(EvechainError::Authorization(
            "active OWN authority over the assigned entity is required to update an agent assignment".to_string(),
        ));
    }
    let agent = state.agents.get(&assignment.agent_id).ok_or_else(|| {
        EvechainError::NotFound(format!("agent {} not found", assignment.agent_id))
    })?;
    if matches!(agent.status, AgentStatus::Revoked | AgentStatus::Suspended) {
        return Err(EvechainError::Authorization(
            "revoked or suspended agents cannot receive assignment updates".to_string(),
        ));
    }
    for grant_id in capability_grant_ids {
        let grant = state.capability_grants.get(grant_id).ok_or_else(|| {
            EvechainError::NotFound(format!("capability grant {grant_id} not found"))
        })?;
        if grant.subject != PrincipalRef::new(PrincipalKind::Agent, &assignment.agent_id)
            || grant.scope != ResourceScope::exact("ENTITY", &assignment.entity_id)
            || !capability_chain_is_active(state, grant, timestamp_ms, &mut BTreeSet::new())
        {
            return Err(EvechainError::Authorization(
                "updated assignment may only reference active grants for this agent and entity"
                    .to_string(),
            ));
        }
    }
    if let Some(new_expiry) = expires_at_ms {
        if new_expiry <= timestamp_ms
            || assignment
                .expires_at_ms
                .is_some_and(|current| new_expiry > current)
        {
            return Err(EvechainError::Authorization(
                "assignment update cannot expire in the past or extend an existing expiry"
                    .to_string(),
            ));
        }
    }
    let before_hash = state.compute_state_root()?;
    assignment.capability_grant_ids = capability_grant_ids.clone();
    if expires_at_ms.is_some() {
        assignment.expires_at_ms = expires_at_ms;
    }
    assignment.version = assignment
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("assignment version overflow".to_string()))?;
    assignment.validate()?;
    state
        .agent_assignments
        .insert(assignment_id.to_string(), assignment.clone());
    let event = append_web4_event(
        state,
        Web4EventInput {
            entity_kind: "agent_assignment",
            entity_id: assignment_id,
            operation: "WEB4_AGENT_ASSIGNMENT_UPDATE",
            actor_pubkey,
            payload: serde_json::json!({ "assignment": assignment }),
            before_hash,
            timestamp_ms,
        },
    )?;
    Ok((assignment, event))
}

pub fn apply_migrate_legacy_participant(
    state: &mut NetworkLedgerState,
    participant_id: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(PersonalWeb4Bootstrap, LedgerEvent)> {
    ensure_web4_enabled(state)?;
    let signer_authorized = state.signers.iter().any(|signer| {
        signer.active
            && signer.joined_epoch <= state.signer_epoch
            && signer.signer_pubkey_hex == actor_pubkey
    });
    if !signer_authorized {
        return Err(EvechainError::Authorization(
            "legacy Web4 identity migration requires an active consensus signer".to_string(),
        ));
    }
    let participant = state
        .participants
        .get(participant_id)
        .cloned()
        .ok_or_else(|| {
            EvechainError::NotFound(format!("participant {participant_id} not found"))
        })?;
    if participant.status != ParticipationStatus::Active {
        return Err(EvechainError::Authorization(
            "only active legacy participants can be migrated to Web4 principals".to_string(),
        ));
    }
    let bootstrap = PersonalWeb4Bootstrap::for_participant(&participant)?;
    bootstrap.validate()?;
    if state.persons.contains_key(&bootstrap.person.person_id)
        || state.entities.contains_key(&bootstrap.entity.entity_id)
        || state.agents.contains_key(&bootstrap.agent.agent_id)
        || state
            .agent_assignments
            .contains_key(&bootstrap.assignment.assignment_id)
    {
        return Err(EvechainError::AlreadyExists(
            "legacy participant already has one or more Web4 identity records".to_string(),
        ));
    }
    let before_hash = state.compute_state_root()?;
    state
        .persons
        .insert(bootstrap.person.person_id.clone(), bootstrap.person.clone());
    state
        .entities
        .insert(bootstrap.entity.entity_id.clone(), bootstrap.entity.clone());
    state
        .agents
        .insert(bootstrap.agent.agent_id.clone(), bootstrap.agent.clone());
    state.agent_assignments.insert(
        bootstrap.assignment.assignment_id.clone(),
        bootstrap.assignment.clone(),
    );
    let event = append_web4_event(
        state,
        Web4EventInput {
            entity_kind: "participant",
            entity_id: participant_id,
            operation: "WEB4_PARTICIPANT_MIGRATE",
            actor_pubkey,
            payload: serde_json::json!({
                "participant_id": participant_id,
                "web4_bootstrap": bootstrap,
            }),
            before_hash,
            timestamp_ms,
        },
    )?;
    Ok((bootstrap, event))
}

pub fn apply_grant_capability(
    state: &mut NetworkLedgerState,
    grant: &CapabilityGrant,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(CapabilityGrant, LedgerEvent)> {
    ensure_web4_enabled(state)?;
    grant.validate()?;
    if grant.created_at_ms != timestamp_ms {
        return Err(EvechainError::Validation(
            "capability created_at_ms must equal the signed operation timestamp".to_string(),
        ));
    }
    let actor = resolve_actor(state, actor_pubkey)?;
    let resource_entity_id = require_entity_scope(state, &grant.scope)?;
    ensure_principal_exists(state, &grant.subject)?;
    if grant.revoked_at_ms.is_some() {
        return Err(EvechainError::Validation(
            "new capability grant cannot already be revoked".to_string(),
        ));
    }
    if let Some(parent_id) = &grant.parent_grant_id {
        let parent = state.capability_grants.get(parent_id).ok_or_else(|| {
            EvechainError::NotFound(format!("parent capability {parent_id} not found"))
        })?;
        if parent.subject != actor
            || grant.issuer != actor
            || !parent_grant_is_bound_to_actor(state, parent, &actor, timestamp_ms)
            || !capability_chain_is_active(state, parent, timestamp_ms, &mut BTreeSet::new())
        {
            return Err(EvechainError::Authorization(
                "delegated capability must be issued by an active parent-grant subject".to_string(),
            ));
        }
        validate_capability_delegation(parent, grant, timestamp_ms)?;
    } else {
        let direct_controller = directly_controls_entity(state, &actor, resource_entity_id);
        let valid_issuer = grant.issuer == actor
            || grant.issuer == PrincipalRef::new(PrincipalKind::Entity, resource_entity_id);
        if !valid_issuer || !direct_controller {
            return Err(EvechainError::Authorization(
                "root capabilities may only be issued by a direct entity owner or controller; delegated authority requires a parent grant"
                    .to_string(),
            ));
        }
    }
    if grant.effect == CapabilityEffect::Deny && grant.delegation_depth > 0 {
        return Err(EvechainError::Authorization(
            "deny capabilities cannot be delegated".to_string(),
        ));
    }
    if state.capability_grants.contains_key(&grant.grant_id) {
        return Err(EvechainError::AlreadyExists(format!(
            "capability {} already exists",
            grant.grant_id
        )));
    }
    let before_hash = state.compute_state_root()?;
    state
        .capability_grants
        .insert(grant.grant_id.clone(), grant.clone());
    let event = append_web4_event(
        state,
        Web4EventInput {
            entity_kind: "capability",
            entity_id: &grant.grant_id,
            operation: "WEB4_CAPABILITY_GRANT",
            actor_pubkey,
            payload: serde_json::json!({ "grant": grant }),
            before_hash,
            timestamp_ms,
        },
    )?;
    Ok((grant.clone(), event))
}

pub fn apply_revoke_capability(
    state: &mut NetworkLedgerState,
    grant_id: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(CapabilityGrant, LedgerEvent)> {
    ensure_web4_enabled(state)?;
    let actor = resolve_actor(state, actor_pubkey)?;
    let mut grant = state
        .capability_grants
        .get(grant_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("capability {grant_id} not found")))?;
    let resource_entity_id = require_entity_scope(state, &grant.scope)?;
    let can_revoke = grant.issuer == actor
        || (grant.issuer.kind == PrincipalKind::Entity
            && grant.issuer.id == resource_entity_id
            && directly_controls_entity(state, &actor, resource_entity_id));
    if !can_revoke {
        return Err(EvechainError::Authorization(
            "only the capability issuer or its authorized entity controller may revoke it"
                .to_string(),
        ));
    }
    if grant.revoked_at_ms.is_some() {
        return Err(EvechainError::Authorization(
            "capability is already revoked".to_string(),
        ));
    }
    let before_hash = state.compute_state_root()?;
    grant.revoked_at_ms = Some(timestamp_ms);
    grant.validate()?;
    state
        .capability_grants
        .insert(grant_id.to_string(), grant.clone());
    let event = append_web4_event(
        state,
        Web4EventInput {
            entity_kind: "capability",
            entity_id: grant_id,
            operation: "WEB4_CAPABILITY_REVOKE",
            actor_pubkey,
            payload: serde_json::json!({ "grant": grant }),
            before_hash,
            timestamp_ms,
        },
    )?;
    Ok((grant, event))
}

pub(crate) fn check_actor_capability(
    state: &NetworkLedgerState,
    request: AuthorizationRequest<'_>,
) -> EResult<bool> {
    let AuthorizationRequest {
        actor,
        actor_pubkey,
        scope,
        right,
        operation,
        amount,
        now_ms,
    } = request;

    let entity_id = require_entity_scope(state, scope)?;
    let implicit_owner_allow = state.entities.get(entity_id).is_some_and(|entity| {
        entity.status == EntityStatus::Active
            && (entity.owner == *actor || entity.controller == *actor)
            && matches!(right, Web4Right::Read | Web4Right::Write | Web4Right::Own)
    });

    if actor.kind == PrincipalKind::Agent {
        let agent = state
            .agents
            .get(&actor.id)
            .ok_or_else(|| EvechainError::Authorization("unknown agent principal".to_string()))?;
        if !agent.is_active_at(now_ms) || agent.public_key_hex.as_deref() != Some(actor_pubkey) {
            return Ok(false);
        }
    }

    let mut filtered = BTreeMap::new();
    for grant in state.capability_grants.values() {
        if grant.subject != *actor
            || !capability_chain_is_active(state, grant, now_ms, &mut BTreeSet::new())
        {
            continue;
        }
        if actor.kind == PrincipalKind::Agent && grant.effect == CapabilityEffect::Allow {
            let assigned = state.agent_assignments.values().any(|assignment| {
                assignment.agent_id == actor.id
                    && assignment.entity_id == entity_id
                    && assignment.is_active_at(now_ms)
                    && assignment.capability_grant_ids.contains(&grant.grant_id)
            });
            if !assigned {
                continue;
            }
        }
        // A matching DENY is honored even when it was not added to an agent's
        // assignment allow-list; assignment lists can narrow allows, never erase denies.
        filtered.insert(grant.grant_id.clone(), grant.clone());
    }

    let explicitly_denied = filtered.values().any(|grant| {
        grant.effect == CapabilityEffect::Deny
            && grant.permits(actor, scope, right, operation, amount, now_ms)
    });
    if explicitly_denied {
        return Ok(false);
    }
    let explicit_allow =
        authorize_capability(&filtered, actor, scope, right, operation, amount, now_ms);
    Ok(implicit_owner_allow || explicit_allow)
}

pub fn authorize_actor(
    state: &NetworkLedgerState,
    request: AuthorizationRequest<'_>,
) -> EResult<bool> {
    match crate::authorization::authorize_core_request(
        state,
        crate::authorization::CoreAuthorizationRequest::Web4Capability {
            actor: request.actor,
            actor_pubkey: request.actor_pubkey,
            scope: request.scope,
            right: request.right,
            operation: request.operation,
            amount: request.amount,
            timestamp_ms: request.now_ms,
        },
    )? {
        crate::authorization::CoreAuthorizationDecision::Web4Capability { allowed, .. } => {
            Ok(allowed)
        }
        _ => Err(EvechainError::Validation(
            "Web4 authorization returned a non-capability decision".to_string(),
        )),
    }
}


pub fn resolve_actor(state: &NetworkLedgerState, actor_pubkey: &str) -> EResult<PrincipalRef> {
    if let Some(person) = state
        .persons
        .values()
        .find(|person| person.public_key_hex == actor_pubkey)
    {
        let participant = state
            .participants
            .get(&person.participant_id)
            .ok_or_else(|| {
                EvechainError::Authorization("person participant record is missing".to_string())
            })?;
        if participant.status != ParticipationStatus::Active {
            return Err(EvechainError::Authorization(
                "inactive participant cannot act as a person principal".to_string(),
            ));
        }
        return Ok(PrincipalRef::new(
            PrincipalKind::Person,
            person.person_id.clone(),
        ));
    }
    if let Some(agent) = state.agents.values().find(|agent| {
        agent.public_key_hex.as_deref() == Some(actor_pubkey) && agent.status == AgentStatus::Active
    }) {
        return Ok(PrincipalRef::new(
            PrincipalKind::Agent,
            agent.agent_id.clone(),
        ));
    }
    Err(EvechainError::Authorization(
        "authenticated key is not bound to an active Web4 person or agent principal".to_string(),
    ))
}

pub fn web4_read_signing_bytes(
    network_id: &str,
    actor_pubkey: &str,
    scope: &ResourceScope,
    timestamp_ms: u64,
) -> EResult<Vec<u8>> {
    scope.validate()?;
    canonical_json_bytes(&serde_json::json!({
        "actor_pubkey": actor_pubkey,
        "domain": "vnetwork/web4/read/v1",
        "network_id": network_id,
        "resource_scope": scope,
        "timestamp_ms": timestamp_ms,
    }))
}

pub fn agent_key_enrollment_signing_bytes(
    network_id: &str,
    agent_id: &str,
    public_key_hex: &str,
    key_version: u32,
    pop_nonce: &str,
) -> EResult<Vec<u8>> {
    canonical_json_bytes(&serde_json::json!({
        "agent_id": agent_id,
        "domain": "vnetwork/agent-key-enrollment/v1",
        "key_version": key_version,
        "network_id": network_id,
        "pop_nonce": pop_nonce,
        "public_key_hex": public_key_hex,
    }))
}

fn ensure_web4_enabled(state: &NetworkLedgerState) -> EResult<()> {
    if !state.web4_enabled {
        return Err(EvechainError::ProfileMismatch(
            "Web4 operations are disabled by the committed network genesis".to_string(),
        ));
    }
    Ok(())
}

fn ensure_principal_exists(state: &NetworkLedgerState, principal: &PrincipalRef) -> EResult<()> {
    principal.validate()?;
    let exists = match principal.kind {
        PrincipalKind::Person => state.persons.contains_key(&principal.id),
        PrincipalKind::Entity => state.entities.contains_key(&principal.id),
        PrincipalKind::Agent => state.agents.contains_key(&principal.id),
    };
    if !exists {
        return Err(EvechainError::NotFound(format!(
            "principal {:?}:{} not found",
            principal.kind, principal.id
        )));
    }
    Ok(())
}

fn ensure_controller_authority(
    state: &NetworkLedgerState,
    controller: &PrincipalRef,
    actor: &PrincipalRef,
    now_ms: u64,
) -> EResult<()> {
    ensure_principal_exists(state, controller)?;
    let authorized = match controller.kind {
        PrincipalKind::Person => controller == actor,
        PrincipalKind::Entity => can_control_entity(state, actor, &controller.id, now_ms),
        PrincipalKind::Agent => false,
    };
    if !authorized {
        return Err(EvechainError::Authorization(
            "actor does not control the agent's declared controller".to_string(),
        ));
    }
    Ok(())
}

fn directly_controls_entity(
    state: &NetworkLedgerState,
    actor: &PrincipalRef,
    entity_id: &str,
) -> bool {
    state.entities.get(entity_id).is_some_and(|entity| {
        entity.status == EntityStatus::Active
            && (entity.owner == *actor || entity.controller == *actor)
    })
}

fn parent_grant_is_bound_to_actor(
    state: &NetworkLedgerState,
    parent: &CapabilityGrant,
    actor: &PrincipalRef,
    now_ms: u64,
) -> bool {
    if actor.kind != PrincipalKind::Agent {
        return true;
    }
    state.agent_assignments.values().any(|assignment| {
        assignment.agent_id == actor.id
            && assignment.entity_id == parent.scope.resource_id
            && assignment.is_active_at(now_ms)
            && assignment.capability_grant_ids.contains(&parent.grant_id)
    })
}

fn can_control_entity(
    state: &NetworkLedgerState,
    actor: &PrincipalRef,
    entity_id: &str,
    now_ms: u64,
) -> bool {
    if directly_controls_entity(state, actor, entity_id) {
        return true;
    }
    let Some(entity) = state.entities.get(entity_id) else {
        return false;
    };
    if entity.status != EntityStatus::Active {
        return false;
    }
    let scope = ResourceScope::exact("ENTITY", entity_id);
    let actor_pubkey = match actor.kind {
        PrincipalKind::Agent => state
            .agents
            .get(&actor.id)
            .and_then(|agent| agent.public_key_hex.as_deref())
            .unwrap_or(""),
        PrincipalKind::Person => state
            .persons
            .get(&actor.id)
            .map(|person| person.public_key_hex.as_str())
            .unwrap_or(""),
        PrincipalKind::Entity => "",
    };
    authorize_actor(
        state,
        AuthorizationRequest {
            actor,
            actor_pubkey,
            scope: &scope,
            right: Web4Right::Own,
            operation: "manage_entity",
            amount: None,
            now_ms,
        },
    )
    .unwrap_or(false)
}

fn require_entity_scope<'a>(
    state: &'a NetworkLedgerState,
    scope: &ResourceScope,
) -> EResult<&'a str> {
    scope.validate()?;
    if scope.resource_kind != "ENTITY" {
        return Err(EvechainError::Validation(
            "Web4 capability v1 supports exact ENTITY resource scopes only".to_string(),
        ));
    }
    state
        .entities
        .get_key_value(&scope.resource_id)
        .map(|(entity_id, _)| entity_id.as_str())
        .ok_or_else(|| {
            EvechainError::NotFound(format!("scoped entity {} not found", scope.resource_id))
        })
}

fn capability_chain_is_active(
    state: &NetworkLedgerState,
    grant: &CapabilityGrant,
    now_ms: u64,
    visited: &mut BTreeSet<String>,
) -> bool {
    if !visited.insert(grant.grant_id.clone()) || !grant.is_active_at(now_ms) {
        return false;
    }
    let Some(parent_id) = &grant.parent_grant_id else {
        return true;
    };
    let Some(parent) = state.capability_grants.get(parent_id) else {
        return false;
    };
    validate_capability_delegation(parent, grant, now_ms).is_ok()
        && capability_chain_is_active(state, parent, now_ms, visited)
}

pub fn capability_chain_is_active_for_replay(
    state: &NetworkLedgerState,
    grant: &CapabilityGrant,
    now_ms: u64,
) -> bool {
    capability_chain_is_active(state, grant, now_ms, &mut BTreeSet::new())
}

fn validate_metadata(metadata: &BTreeMap<String, String>) -> EResult<()> {
    if metadata.len() > 64
        || metadata
            .iter()
            .any(|(key, value)| key.trim().is_empty() || key.len() > 128 || value.len() > 4096)
    {
        return Err(EvechainError::Validation(
            "Web4 metadata exceeds entry or key/value size limits".to_string(),
        ));
    }
    Ok(())
}

fn append_web4_event(
    state: &mut NetworkLedgerState,
    input: Web4EventInput<'_>,
) -> EResult<LedgerEvent> {
    let Web4EventInput {
        entity_kind,
        entity_id,
        operation,
        actor_pubkey,
        payload,
        before_hash,
        timestamp_ms,
    } = input;

    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical clock overflow".to_string()))?;
    let sequence = u64::try_from(state.events.len())
        .ok()
        .and_then(|count| count.checked_add(1))
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let after_hash = state.compute_state_root()?;
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        entity_kind,
        entity_id,
        operation,
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        payload,
        before_hash,
        after_hash,
    )?;
    state.events.push(event.clone());
    state.event_history_root = state.compute_event_history_root();
    Ok(event)
}
