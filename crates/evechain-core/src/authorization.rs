use crate::state::NetworkLedgerState;
use evechain_types::*;

/// Version of the replay-checked authorization-decision evidence envelope.
pub const AUTHORIZATION_DECISION_POLICY_VERSION: u16 = 1;

/// A single deterministic input shape for wallet authorization checks. The
/// request is evaluated against the supplied ledger pre-state; it never trusts
/// caller-supplied wallet roles, key status, permission grants or balances.
#[derive(Debug, Clone, Copy)]
pub enum WalletAuthorizationRequest<'a> {
    Permission {
        wallet_id: &'a str,
        actor_pubkey: &'a str,
        permission: WalletPermission,
        asset_scope_id: Option<&'a str>,
        amount: Option<u128>,
        timestamp_ms: u64,
    },
    ReceivePolicy {
        wallet_id: &'a str,
        from_wallet_id: &'a str,
        actor_pubkey: &'a str,
        cosigner_pubkeys: &'a [&'a str],
        timestamp_ms: u64,
    },
}

/// Successful, pre-state-derived authorization result. Higher-level
/// operations still validate transaction-specific signatures, multisig
/// thresholds, source/destination invariants and economic state transitions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalletAuthorizationDecision {
    pub policy_version: u16,
    pub wallet_id: String,
    pub actor_pubkey: String,
    pub permission: Option<WalletPermission>,
    pub asset_scope_id: Option<String>,
    pub amount: Option<u128>,
    pub from_wallet_id: Option<String>,
    pub required_approvals: u16,
}

/// The shared wallet authorization engine used by reducers and API read paths.
/// Every authorization is evaluated against an immutable caller-supplied
/// ledger snapshot and returns the active wallet's current approval threshold.
fn evaluate_wallet_request(
    state: &NetworkLedgerState,
    request: WalletAuthorizationRequest<'_>,
) -> EResult<WalletAuthorizationDecision> {
    match request {
        WalletAuthorizationRequest::Permission {
            wallet_id,
            actor_pubkey,
            permission,
            asset_scope_id,
            amount,
            timestamp_ms,
        } => {
            let wallet = state.wallets.get(wallet_id).ok_or_else(|| {
                EvechainError::NotFound(format!("wallet {wallet_id} was not found"))
            })?;
            wallet.verify_permission(
                actor_pubkey,
                permission,
                asset_scope_id,
                amount,
                timestamp_ms,
            )?;
            Ok(WalletAuthorizationDecision {
                policy_version: AUTHORIZATION_DECISION_POLICY_VERSION,
                wallet_id: wallet.wallet_id.clone(),
                actor_pubkey: actor_pubkey.to_string(),
                permission: Some(permission),
                asset_scope_id: asset_scope_id.map(str::to_string),
                amount,
                from_wallet_id: None,
                required_approvals: wallet.approval_threshold,
            })
        }
        WalletAuthorizationRequest::ReceivePolicy {
            wallet_id,
            from_wallet_id,
            actor_pubkey,
            cosigner_pubkeys,
            timestamp_ms: _,
        } => {
            let wallet = state.wallets.get(wallet_id).ok_or_else(|| {
                EvechainError::NotFound(format!("wallet {wallet_id} was not found"))
            })?;
            wallet.verify_receive_allowed(from_wallet_id, actor_pubkey, cosigner_pubkeys)?;
            Ok(WalletAuthorizationDecision {
                policy_version: AUTHORIZATION_DECISION_POLICY_VERSION,
                wallet_id: wallet.wallet_id.clone(),
                actor_pubkey: actor_pubkey.to_string(),
                permission: None,
                asset_scope_id: None,
                amount: None,
                from_wallet_id: Some(from_wallet_id.to_string()),
                required_approvals: wallet.approval_threshold,
            })
        }
    }
}

/// All state-backed authorization domains enter through this typed
/// dispatcher. Domain-specific evaluators remain authoritative for their own
/// rules, but callers cannot bypass this common decision boundary.
#[derive(Debug, Clone, Copy)]
pub enum CoreAuthorizationRequest<'a> {
    Wallet(WalletAuthorizationRequest<'a>),
    ParticipantScope {
        actor_pubkey: &'a str,
        required_level: ParticipationLevel,
        target_id: Option<&'a str>,
        timestamp_ms: u64,
    },
    NetworkGovernance {
        actor_pubkey: &'a str,
        timestamp_ms: u64,
    },
    Web4Capability {
        actor: &'a PrincipalRef,
        actor_pubkey: &'a str,
        scope: &'a ResourceScope,
        right: Web4Right,
        operation: &'a str,
        amount: Option<u128>,
        timestamp_ms: u64,
    },
    ContractCapability {
        contract_id: &'a str,
        actor_pubkey: &'a str,
        timestamp_ms: u64,
    },
    StorageProvider {
        provider_node_id: &'a str,
        owner_pubkey_hex: &'a str,
        provider_pubkey_hex: &'a str,
    },
}

#[derive(Debug, Clone)]
pub enum CoreAuthorizationDecision {
    Wallet(WalletAuthorizationDecision),
    ParticipantScope {
        policy_version: u16,
        actor_pubkey: String,
        required_level: ParticipationLevel,
        target_id: Option<String>,
    },
    NetworkGovernance {
        policy_version: u16,
        actor_pubkey: String,
    },
    Web4Capability {
        policy_version: u16,
        actor_pubkey: String,
        allowed: bool,
    },
    ContractCapability {
        policy_version: u16,
        actor_pubkey: String,
        contract_id: String,
    },
    StorageProvider {
        policy_version: u16,
        owner_pubkey_hex: String,
        provider_node_id: String,
        provider_pubkey_hex: String,
        participant_id: String,
    },
}

/// Evaluate wallet, participant, network-governance or Web4 capability
/// authority against one immutable deterministic ledger pre-state.
pub fn authorize_core_request(
    state: &NetworkLedgerState,
    request: CoreAuthorizationRequest<'_>,
) -> EResult<CoreAuthorizationDecision> {
    match request {
        CoreAuthorizationRequest::Wallet(wallet_request) => Ok(CoreAuthorizationDecision::Wallet(
            evaluate_wallet_request(state, wallet_request)?,
        )),
        CoreAuthorizationRequest::ParticipantScope {
            actor_pubkey,
            required_level,
            target_id,
            timestamp_ms,
        } => {
            crate::identity::check_participant_scope_at(
                state,
                actor_pubkey,
                required_level,
                target_id,
                timestamp_ms,
            )?;
            Ok(CoreAuthorizationDecision::ParticipantScope {
                policy_version: AUTHORIZATION_DECISION_POLICY_VERSION,
                actor_pubkey: actor_pubkey.to_string(),
                required_level,
                target_id: target_id.map(str::to_string),
            })
        }
        CoreAuthorizationRequest::NetworkGovernance {
            actor_pubkey,
            timestamp_ms,
        } => {
            crate::identity::check_network_governance_at(state, actor_pubkey, timestamp_ms)?;
            Ok(CoreAuthorizationDecision::NetworkGovernance {
                policy_version: AUTHORIZATION_DECISION_POLICY_VERSION,
                actor_pubkey: actor_pubkey.to_string(),
            })
        }
        CoreAuthorizationRequest::Web4Capability {
            actor,
            actor_pubkey,
            scope,
            right,
            operation,
            amount,
            timestamp_ms,
        } => {
            let allowed = crate::web4::check_actor_capability(
                state,
                crate::web4::AuthorizationRequest {
                    actor,
                    actor_pubkey,
                    scope,
                    right,
                    operation,
                    amount,
                    now_ms: timestamp_ms,
                },
            )?;
            Ok(CoreAuthorizationDecision::Web4Capability {
                policy_version: AUTHORIZATION_DECISION_POLICY_VERSION,
                actor_pubkey: actor_pubkey.to_string(),
                allowed,
            })
        }
        CoreAuthorizationRequest::ContractCapability {
            contract_id,
            actor_pubkey,
            timestamp_ms,
        } => {
            let contract = state.contracts.get(contract_id).ok_or_else(|| {
                EvechainError::NotFound(format!("contract {contract_id} was not found"))
            })?;
            if !contract.active {
                return Err(EvechainError::Validation(
                    "contract is inactive".to_string(),
                ));
            }
            if let Some(expires_at_ms) = contract.expires_at_ms {
                if timestamp_ms >= expires_at_ms {
                    return Err(EvechainError::Validation(format!(
                        "contract `{}` expired at {expires_at_ms}",
                        contract.name
                    )));
                }
            }
            if let Some(max_executions) = contract.max_executions {
                if contract.execution_count >= max_executions {
                    return Err(EvechainError::Validation(format!(
                        "contract `{}` reached max_executions ({max_executions})",
                        contract.name
                    )));
                }
            }
            let allow_public = contract
                .rules
                .get("allow_public_execution")
                .and_then(serde_json::Value::as_bool)
                == Some(true);
            if !allow_public
                && contract.creator_pubkey != actor_pubkey
                && !contract.authorized_actors.contains(actor_pubkey)
            {
                return Err(EvechainError::Authorization(format!(
                    "actor {actor_pubkey} is not authorized to execute contract {}",
                    contract.name
                )));
            }
            Ok(CoreAuthorizationDecision::ContractCapability {
                policy_version: AUTHORIZATION_DECISION_POLICY_VERSION,
                actor_pubkey: actor_pubkey.to_string(),
                contract_id: contract.contract_id.clone(),
            })
        }
        CoreAuthorizationRequest::StorageProvider {
            provider_node_id,
            owner_pubkey_hex,
            provider_pubkey_hex,
        } => {
            let participant = state
                .participants
                .values()
                .find(|participant| {
                    participant.public_key_hex == owner_pubkey_hex
                        && participant.node_id == provider_node_id
                        && participant.node_pubkey_hex == provider_pubkey_hex
                        && participant.status == ParticipationStatus::Active
                })
                .ok_or_else(|| {
                    EvechainError::Authorization(
                        "storage provider must be an active enrolled participant bound to the declared node"
                            .to_string(),
                    )
                })?;
            let node = state.nodes.get(provider_node_id).ok_or_else(|| {
                EvechainError::NotFound("storage provider node is not enrolled".to_string())
            })?;
            if node.node_id != provider_node_id
                || node.participant_id.as_deref() != Some(participant.participant_id.as_str())
                || node.node_pubkey_hex != provider_pubkey_hex
                || node.node_kind != participant.node_kind
                || !node.healthy
                || node.node_kind == NodeKind::LightParticipant
            {
                return Err(EvechainError::Authorization(
                    "storage agreement must be bound to an enrolled full node and participant"
                        .to_string(),
                ));
            }
            Ok(CoreAuthorizationDecision::StorageProvider {
                policy_version: AUTHORIZATION_DECISION_POLICY_VERSION,
                owner_pubkey_hex: owner_pubkey_hex.to_string(),
                provider_node_id: provider_node_id.to_string(),
                provider_pubkey_hex: provider_pubkey_hex.to_string(),
                participant_id: participant.participant_id.clone(),
            })
        }
    }
}

/// Wallet-domain adapter routed through the common authorization dispatcher.
/// All wallet consumers and API read paths use the same top-level evaluator
/// as participant, governance and Web4 authorization.
pub fn authorize_wallet_request(
    state: &NetworkLedgerState,
    request: WalletAuthorizationRequest<'_>,
) -> EResult<WalletAuthorizationDecision> {
    match authorize_core_request(state, CoreAuthorizationRequest::Wallet(request))? {
        CoreAuthorizationDecision::Wallet(decision) => Ok(decision),
        _ => Err(EvechainError::Validation(
            "wallet authorization returned a non-wallet decision".to_string(),
        )),
    }
}

pub fn verify_non_replay(
    state: &NetworkLedgerState,
    request_id: &str,
    actor_pubkey: &str,
    nonce: u64,
    network_id: &str,
) -> EResult<()> {
    if network_id != state.network_id {
        return Err(EvechainError::ProfileMismatch(format!(
            "request network_id `{network_id}` does not match node network `{}`",
            state.network_id
        )));
    }
    if request_id.trim().is_empty() {
        return Err(EvechainError::Validation(
            "request_id cannot be empty".to_string(),
        ));
    }
    if state.seen_request_ids.contains(request_id) {
        return Err(EvechainError::ReplayRejected(format!(
            "duplicate request_id `{request_id}`"
        )));
    }
    if let Some(&prev_nonce) = state.actor_nonces.get(actor_pubkey) {
        if nonce <= prev_nonce {
            return Err(EvechainError::ReplayRejected(format!(
                "stale nonce {nonce} <= last accepted {prev_nonce} for actor"
            )));
        }
    } else if nonce == 0 {
        return Err(EvechainError::ReplayRejected(
            "first request nonce must be >= 1".to_string(),
        ));
    }
    Ok(())
}

pub fn record_nonce_and_request(
    state: &mut NetworkLedgerState,
    request_id: &str,
    actor_pubkey: &str,
    nonce: u64,
) {
    state.seen_request_ids.insert(request_id.to_string());
    state.actor_nonces.insert(actor_pubkey.to_string(), nonce);
}

pub fn validate_signed_envelope(
    state: &NetworkLedgerState,
    envelope: &SignedRequestEnvelope,
) -> EResult<()> {
    envelope.verify()?;
    verify_non_replay(
        state,
        &envelope.request_id,
        &envelope.actor_pubkey,
        envelope.nonce,
        &envelope.network_id,
    )
}

/// Bind the original actor-signed operation to the proposal event stream.
/// Signers use this intent event to re-run authorization and semantic
/// preconditions from the exact pre-state before supporting on the result.
pub fn commit_signed_operation_intent_event(
    state: &mut NetworkLedgerState,
    envelope: &SignedRequestEnvelope,
    operation: &NetworkOperation,
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    validate_signed_envelope(state, envelope)?;
    let actual_payload_hash = blake3_hex(&canonical_json_bytes(operation)?);
    if actual_payload_hash != envelope.payload_hash {
        return Err(EvechainError::Signature(
            "signed operation payload hash does not match canonical operation".to_string(),
        ));
    }

    let before_hash = state.compute_state_root()?;
    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    // This is the exact state against which the operation reducers run. The
    // logical clock is advanced for the intent event before committing the
    // context, matching the state visible to the deterministic transition.
    let authorization_pre_state_root = state.compute_state_root()?;
    let payload = serde_json::json!({
        "authorization_context": {
            "actor_pubkey": envelope.actor_pubkey,
            "network_id": state.network_id,
            "nonce": envelope.nonce,
            "operation_hash": actual_payload_hash,
            "policy_version": AUTHORIZATION_DECISION_POLICY_VERSION,
            "pre_state_root": authorization_pre_state_root,
            "protocol_version": state.protocol_version,
            "request_id": envelope.request_id,
        },
        "envelope": envelope,
        "operation": operation,
    });
    let after_hash = blake3_hex(&canonical_json_bytes(&payload)?);
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "request",
        &envelope.request_id,
        "SIGNED_OPERATION_INTENT",
        &envelope.actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        payload,
        before_hash,
        after_hash,
    )?;
    state.events.push(event.clone());
    Ok(event)
}

/// Record a successful authorization decision after the operation reducers
/// have re-executed their wallet, capability, participant and asset checks.
/// The decision binds those action events to the actor-signed intent and to
/// both sides of the exact deterministic state transition.
pub fn commit_authorization_decision_event(
    state: &mut NetworkLedgerState,
    envelope: &SignedRequestEnvelope,
    operation: &NetworkOperation,
    action_events: &[LedgerEvent],
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    if action_events.is_empty() {
        return Err(EvechainError::Validation(
            "an authorization decision must bind at least one successful action event".to_string(),
        ));
    }
    let operation_hash = blake3_hex(&canonical_json_bytes(operation)?);
    if envelope.payload_hash != operation_hash {
        return Err(EvechainError::Signature(
            "authorization decision operation hash does not match the signed envelope".to_string(),
        ));
    }

    let intent_index = state
        .events
        .iter()
        .rposition(|event| {
            event.operation == "SIGNED_OPERATION_INTENT"
                && event.entity_id == envelope.request_id
                && event.actor_pubkey == envelope.actor_pubkey
        })
        .ok_or_else(|| {
            EvechainError::Validation(
                "authorization decision has no matching signed operation intent".to_string(),
            )
        })?;
    let intent = &state.events[intent_index];
    let context = intent.payload.get("authorization_context").ok_or_else(|| {
        EvechainError::Validation(
            "signed operation intent is missing its authorization context".to_string(),
        )
    })?;
    let pre_state_root = context
        .get("pre_state_root")
        .and_then(|value| value.as_str())
        .ok_or_else(|| {
            EvechainError::Serialization(
                "authorization context is missing pre_state_root".to_string(),
            )
        })?
        .to_string();
    let recorded_action_ids: Vec<String> = action_events
        .iter()
        .map(|event| event.event_id.clone())
        .collect();
    let persisted_action_ids: Vec<String> = state.events[intent_index + 1..]
        .iter()
        .map(|event| event.event_id.clone())
        .collect();
    if recorded_action_ids != persisted_action_ids
        || action_events
            .iter()
            .any(|event| event.timestamp_ms != timestamp_ms)
    {
        return Err(EvechainError::Validation(
            "authorization decision action events are not the contiguous result of its signed intent"
                .to_string(),
        ));
    }

    let post_state_root = state.compute_state_root()?;
    let payload = serde_json::json!({
        "action_event_ids": recorded_action_ids,
        "actor_pubkey": envelope.actor_pubkey,
        "decision": "ALLOW",
        "network_id": state.network_id,
        "nonce": envelope.nonce,
        "operation_hash": operation_hash,
        "policy_version": AUTHORIZATION_DECISION_POLICY_VERSION,
        "post_state_root": post_state_root,
        "pre_state_root": pre_state_root,
        "protocol_version": state.protocol_version,
        "request_id": envelope.request_id,
    });
    let before_hash = post_state_root;
    let after_hash = blake3_hex(&canonical_json_bytes(&payload)?);
    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "request",
        &envelope.request_id,
        "AUTHORIZATION_DECISION",
        &envelope.actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        payload,
        before_hash,
        after_hash,
    )?;
    state.events.push(event.clone());
    Ok(event)
}

/// Fields committed by a signed program authorization-intent event.
pub struct ProgramAuthorizationIntentRequest<'a> {
    pub actor_pubkey: &'a str,
    pub request_id: &'a str,
    pub nonce: u64,
    pub compiled_program_hash: &'a str,
    pub language_version: &'a str,
    pub compiler_version: &'a str,
    pub timestamp_ms: u64,
}

/// Commit the authenticated, compiled program context before its reducers run.
/// The signed source bundle is independently checked by every consensus signer;
/// this event binds the deterministic compiled program, actor nonce and exact
/// execution pre-state into the ledger event stream.
pub fn commit_program_authorization_intent_event(
    state: &mut NetworkLedgerState,
    request: ProgramAuthorizationIntentRequest<'_>,
) -> EResult<LedgerEvent> {
    let ProgramAuthorizationIntentRequest {
        actor_pubkey,
        request_id,
        nonce,
        compiled_program_hash,
        language_version,
        compiler_version,
        timestamp_ms,
    } = request;
    verify_non_replay(state, request_id, actor_pubkey, nonce, &state.network_id)?;
    if compiled_program_hash.trim().is_empty()
        || language_version.trim().is_empty()
        || compiler_version.trim().is_empty()
    {
        return Err(EvechainError::Validation(
            "program authorization intent requires compiled hash and compiler versions".to_string(),
        ));
    }

    let before_hash = state.compute_state_root()?;
    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let pre_state_root = state.compute_state_root()?;
    let operation_hash = blake3_hex(&canonical_json_bytes(&serde_json::json!({
        "compiled_program_hash": compiled_program_hash,
        "compiler_version": compiler_version,
        "language_version": language_version,
    }))?);
    let payload = serde_json::json!({
        "authorization_context": {
            "actor_pubkey": actor_pubkey,
            "compiled_program_hash": compiled_program_hash,
            "compiler_version": compiler_version,
            "language_version": language_version,
            "network_id": state.network_id,
            "nonce": nonce,
            "operation_hash": operation_hash,
            "policy_version": AUTHORIZATION_DECISION_POLICY_VERSION,
            "pre_state_root": pre_state_root,
            "protocol_version": state.protocol_version,
            "request_id": request_id,
        },
    });
    let after_hash = blake3_hex(&canonical_json_bytes(&payload)?);
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "request",
        request_id,
        "PROGRAM_AUTHORIZATION_INTENT",
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        payload,
        before_hash,
        after_hash,
    )?;
    state.events.push(event.clone());
    Ok(event)
}

/// Record the successful result of an authenticated program execution. This
/// binds every reducer event produced by the program to its signed request and
/// the pre- and post-execution state roots before the request nonce is consumed.
pub fn commit_program_authorization_decision_event(
    state: &mut NetworkLedgerState,
    actor_pubkey: &str,
    request_id: &str,
    nonce: u64,
    action_events: &[LedgerEvent],
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    let intent_index = state
        .events
        .iter()
        .rposition(|event| {
            event.operation == "PROGRAM_AUTHORIZATION_INTENT"
                && event.entity_id == request_id
                && event.actor_pubkey == actor_pubkey
        })
        .ok_or_else(|| {
            EvechainError::Validation(
                "program authorization decision has no matching intent".to_string(),
            )
        })?;
    let context = state.events[intent_index]
        .payload
        .get("authorization_context")
        .ok_or_else(|| {
            EvechainError::Serialization(
                "program authorization intent is missing its context".to_string(),
            )
        })?;
    let pre_state_root = context
        .get("pre_state_root")
        .and_then(|value| value.as_str())
        .ok_or_else(|| {
            EvechainError::Serialization(
                "program authorization context is missing pre_state_root".to_string(),
            )
        })?;
    let compiled_program_hash = context
        .get("compiled_program_hash")
        .and_then(|value| value.as_str())
        .ok_or_else(|| {
            EvechainError::Serialization(
                "program authorization context is missing compiled_program_hash".to_string(),
            )
        })?;
    let operation_hash = context
        .get("operation_hash")
        .and_then(|value| value.as_str())
        .ok_or_else(|| {
            EvechainError::Serialization(
                "program authorization context is missing operation_hash".to_string(),
            )
        })?;
    let action_event_ids: Vec<String> = action_events
        .iter()
        .map(|event| event.event_id.clone())
        .collect();
    let persisted_action_ids: Vec<String> = state.events[intent_index + 1..]
        .iter()
        .map(|event| event.event_id.clone())
        .collect();
    if action_event_ids != persisted_action_ids
        || action_events
            .iter()
            .any(|event| event.timestamp_ms != timestamp_ms)
    {
        return Err(EvechainError::Validation(
            "program authorization actions are not the contiguous result of its intent".to_string(),
        ));
    }
    let post_state_root = state.compute_state_root()?;
    let payload = serde_json::json!({
        "action_event_ids": action_event_ids,
        "actor_pubkey": actor_pubkey,
        "compiled_program_hash": compiled_program_hash,
        "decision": "ALLOW",
        "network_id": state.network_id,
        "nonce": nonce,
        "operation_hash": operation_hash,
        "policy_version": AUTHORIZATION_DECISION_POLICY_VERSION,
        "post_state_root": post_state_root,
        "pre_state_root": pre_state_root,
        "protocol_version": state.protocol_version,
        "request_id": request_id,
    });
    let before_hash = post_state_root;
    let after_hash = blake3_hex(&canonical_json_bytes(&payload)?);
    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "request",
        request_id,
        "PROGRAM_AUTHORIZATION_DECISION",
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        payload,
        before_hash,
        after_hash,
    )?;
    state.events.push(event.clone());
    Ok(event)
}

/// Commit an accepted actor nonce as an event so replay reconstructs anti-replay
/// indexes from the ledger rather than trusting mutable live-state indexes.
pub fn commit_request_nonce_event(
    state: &mut NetworkLedgerState,
    request_id: &str,
    actor_pubkey: &str,
    nonce: u64,
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    verify_non_replay(state, request_id, actor_pubkey, nonce, &state.network_id)?;

    let before = serde_json::json!({
        "actor_pubkey": actor_pubkey,
        "previous_nonce": state.actor_nonces.get(actor_pubkey).copied(),
    });
    let payload = serde_json::json!({
        "actor_pubkey": actor_pubkey,
        "request_id": request_id,
        "nonce": nonce,
    });
    let before_hash = blake3_hex(&canonical_json_bytes(&before)?);
    let after_hash = blake3_hex(&canonical_json_bytes(&payload)?);
    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "request",
        request_id,
        "REQUEST_NONCE_COMMIT",
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        payload,
        before_hash,
        after_hash,
    )?;
    record_nonce_and_request(state, request_id, actor_pubkey, nonce);
    state.events.push(event.clone());
    Ok(event)
}
