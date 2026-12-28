use crate::contracts::{apply_create_contract, apply_execute_contract};
use crate::deeco::{
    apply_create_deeco_economy, apply_deeco_market_shock, apply_deeco_open_market,
    apply_deeco_trade, apply_record_deeco_price_observation, apply_record_deeco_production,
    apply_update_deeco_policy, CreateDeEcoEconomyParams, DeEcoTradeParams,
    RecordDeEcoPriceObservationParams, RecordDeEcoProductionParams,
};
use crate::governance::{
    apply_protocol_upgrade_activation, apply_protocol_upgrade_cancellation,
    apply_protocol_upgrade_schedule, apply_signer_epoch_transition_event,
};
use crate::identity::{
    apply_grant_participant_scope, apply_node_heartbeat, apply_reinstate_participant,
    apply_revoke_participant_scope,
};
use crate::loans::{apply_create_loan, apply_execute_loan};
use crate::region::apply_create_region;
use crate::space::apply_create_space;
use crate::state::{GenesisConfig, NetworkLedgerState, SignerEpochTransition};
use crate::storage::{
    apply_expire_storage_challenge, apply_issue_storage_challenge,
    apply_register_storage_agreement, apply_submit_storage_proof,
};
use crate::token::{
    apply_adjust_non_transferable_dimensions, apply_create_token, apply_drain_token,
    apply_transfer_token, apply_transfer_token_vector,
};
use crate::validation::validate_operation_preconditions_with_policy;
use crate::wallet::{
    apply_authorize_wallet_key, apply_create_wallet, apply_revoke_wallet_key,
    apply_rotate_wallet_key, apply_update_wallet_receive_policy,
};
use crate::web4::{
    apply_assign_agent, apply_create_entity, apply_enroll_agent_key, apply_execute_entity_action,
    apply_grant_capability, apply_migrate_legacy_participant, apply_register_agent,
    apply_revoke_agent, apply_revoke_agent_assignment, apply_revoke_capability,
    apply_rotate_agent_key, apply_transfer_entity_ownership, apply_update_agent_assignment,
    apply_update_entity_metadata, Web4ActorContext,
};
use evechain_types::*;
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct TransitionOutcome {
    pub events: Vec<LedgerEvent>,
    pub created_entities: Vec<CreatedEntitySummary>,
    pub outputs: Vec<String>,
}

pub fn apply_network_operation(
    state: &mut NetworkLedgerState,
    op: &NetworkOperation,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<TransitionOutcome> {
    apply_network_operation_with_policy(
        state,
        state.profile.allows_dev_atlas_fixture(),
        op,
        actor_pubkey,
        timestamp_ms,
    )
}

pub fn apply_network_operation_with_genesis(
    state: &mut NetworkLedgerState,
    genesis: &GenesisConfig,
    op: &NetworkOperation,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<TransitionOutcome> {
    apply_network_operation_with_policy(
        state,
        genesis.allow_bootstrap_atlas,
        op,
        actor_pubkey,
        timestamp_ms,
    )
}

pub fn apply_network_operation_with_policy(
    state: &mut NetworkLedgerState,
    allow_bootstrap_atlas: bool,
    op: &NetworkOperation,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<TransitionOutcome> {
    // Operations may touch multiple ledgers (balances, entities, escrow, and
    // event history). Commit the working state only after every step succeeds.
    let mut staged = state.clone();
    let outcome = apply_network_operation_inner(
        &mut staged,
        allow_bootstrap_atlas,
        op,
        actor_pubkey,
        timestamp_ms,
    )?;
    *state = staged;
    Ok(outcome)
}

fn apply_network_operation_inner(
    state: &mut NetworkLedgerState,
    allow_bootstrap_atlas: bool,
    op: &NetworkOperation,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<TransitionOutcome> {
    validate_operation_preconditions_with_policy(state, allow_bootstrap_atlas, op)?;
    let mut events = Vec::new();
    let mut created_entities = Vec::new();
    let mut outputs = Vec::new();

    match op {
        NetworkOperation::CreateSpace {
            name,
            visibility,
            ghost,
        } => {
            if *ghost {
                crate::ghost::validate_ghost_permissions(state, actor_pubkey, timestamp_ms)?;
            }
            let vis = Visibility::parse(visibility).ok_or_else(|| {
                EvechainError::Validation(format!("invalid visibility `{visibility}`"))
            })?;
            let (space, ev) = apply_create_space(
                state,
                name,
                vis,
                *ghost,
                actor_pubkey,
                BTreeMap::new(),
                timestamp_ms,
            )?;
            created_entities.push(CreatedEntitySummary {
                kind: "space".to_string(),
                id: space.space_id.clone(),
                name: space.name.clone(),
            });
            outputs.push(format!(
                "space created: {} ({})",
                space.name, space.space_id
            ));
            events.push(ev);
        }
        NetworkOperation::CreateRegion {
            space_id,
            name,
            prefix,
            title,
            visibility,
            section,
            ghost,
        } => {
            if *ghost {
                crate::ghost::validate_ghost_permissions(state, actor_pubkey, timestamp_ms)?;
            }
            let vis = Visibility::parse(visibility).ok_or_else(|| {
                EvechainError::Validation(format!("invalid visibility `{visibility}`"))
            })?;
            let (region, ev) = apply_create_region(
                state,
                space_id,
                name,
                prefix.clone(),
                title.clone(),
                vis,
                *section,
                *ghost,
                actor_pubkey,
                BTreeMap::new(),
                timestamp_ms,
            )?;
            created_entities.push(CreatedEntitySummary {
                kind: "region".to_string(),
                id: region.region_id.clone(),
                name: region.name.clone(),
            });
            outputs.push(format!(
                "region created: {} ({})",
                region.name, region.region_id
            ));
            events.push(ev);
        }
        NetworkOperation::CreateWallet {
            region_id,
            name,
            ghost,
            approval_threshold,
        } => {
            if *ghost {
                crate::ghost::validate_ghost_permissions(state, actor_pubkey, timestamp_ms)?;
            }
            let (wallet, ev) = apply_create_wallet(
                state,
                region_id,
                name,
                *ghost,
                *approval_threshold,
                actor_pubkey,
                timestamp_ms,
            )?;
            created_entities.push(CreatedEntitySummary {
                kind: "wallet".to_string(),
                id: wallet.wallet_id.clone(),
                name: wallet.name.clone(),
            });
            outputs.push(format!(
                "wallet created: {} ({})",
                wallet.name, wallet.wallet_id
            ));
            events.push(ev);
        }
        NetworkOperation::AuthorizeWalletKey {
            wallet_id,
            authorized_pubkey,
            role,
            permissions,
            allowed_token_ids,
            max_amount_per_op,
            expires_at_ms,
            pop_nonce,
            pop_signature,
            participant_identity,
        } => {
            let (wallet, ev) = apply_authorize_wallet_key(
                state,
                wallet_id,
                authorized_pubkey,
                role,
                permissions,
                allowed_token_ids,
                *max_amount_per_op,
                *expires_at_ms,
                pop_nonce.as_deref(),
                pop_signature.as_deref(),
                participant_identity.as_deref(),
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "wallet key authorized on {} ({})",
                wallet.name, authorized_pubkey
            ));
            events.push(ev);
        }
        NetworkOperation::RevokeWalletKey {
            wallet_id,
            target_pubkey,
        } => {
            let (wallet, ev) = apply_revoke_wallet_key(
                state,
                wallet_id,
                target_pubkey,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "wallet key revoked on {} ({})",
                wallet.name, target_pubkey
            ));
            events.push(ev);
        }
        NetworkOperation::RotateWalletKey {
            wallet_id,
            old_pubkey,
            new_pubkey,
            role,
            pop_nonce,
            pop_signature,
            participant_identity,
        } => {
            let (wallet, ev) = apply_rotate_wallet_key(
                state,
                wallet_id,
                old_pubkey,
                new_pubkey,
                role.as_deref(),
                pop_nonce.as_deref(),
                pop_signature.as_deref(),
                participant_identity.as_deref(),
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "wallet key rotated on {} ({} -> {})",
                wallet.name, old_pubkey, new_pubkey
            ));
            events.push(ev);
        }
        NetworkOperation::GrantParticipantScope {
            target_participant_id,
            level,
            target_id,
            expires_at_ms,
        } => {
            let (participant, ev) = apply_grant_participant_scope(
                state,
                target_participant_id,
                level,
                target_id.clone(),
                *expires_at_ms,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "participant scope granted: {} level={level}",
                participant.participant_id
            ));
            events.push(ev);
        }
        NetworkOperation::RevokeParticipantScope {
            target_participant_id,
            level,
            target_id,
        } => {
            let (participant, ev) = apply_revoke_participant_scope(
                state,
                target_participant_id,
                level,
                target_id.as_deref(),
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "participant scope revoked: {} level={level}",
                participant.participant_id
            ));
            events.push(ev);
        }
        NetworkOperation::ReinstateParticipant {
            target_participant_id,
        } => {
            let (participant, node, ev) = apply_reinstate_participant(
                state,
                target_participant_id,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "participant reinstated with Network-only membership: {} ({})",
                participant.participant_id, node.node_id
            ));
            events.push(ev);
        }
        NetworkOperation::CreateToken {
            wallet_id,
            name,
            symbol,
            initial_supply,
            max_supply,
            unlimited_supply,
            initial_compute,
            auth_ratio_au,
            energy,
            drain_bps,
            purpose,
            external_monetary_value,
            ghost,
        } => {
            if *ghost {
                crate::ghost::validate_ghost_permissions(state, actor_pubkey, timestamp_ms)?;
            }
            let initial_vector =
                TokenVector::new_four(*initial_supply, *initial_compute, *energy, *auth_ratio_au);
            let (token, ev) = apply_create_token(
                state,
                wallet_id,
                name,
                symbol,
                TOKEN_VECTOR_DIMENSIONS,
                initial_vector,
                *max_supply,
                *unlimited_supply,
                *drain_bps,
                purpose,
                external_monetary_value,
                *ghost,
                actor_pubkey,
                timestamp_ms,
            )?;
            created_entities.push(CreatedEntitySummary {
                kind: "token".to_string(),
                id: token.token_id.clone(),
                name: token.symbol.clone(),
            });
            outputs.push(format!(
                "token created: {} [{}] ({}) vec=[token={}, compute={}, energy={}, authratio={}]",
                token.name,
                token.symbol,
                token.token_id,
                token.initial_vector.token,
                token.initial_vector.compute,
                token.initial_vector.energy,
                token.initial_vector.auth_ratio_au
            ));
            events.push(ev);
        }
        NetworkOperation::TransferToken {
            token_id,
            from_wallet_id,
            to_wallet_id,
            amount,
            cosignatures,
        } => {
            let (from_bal, to_bal, fee, ev) = apply_transfer_token(
                state,
                token_id,
                from_wallet_id,
                to_wallet_id,
                *amount,
                cosignatures,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "transfer: {} -> {} amount={} fee={} from_token={} to_token={}",
                from_bal.wallet_id,
                to_bal.wallet_id,
                amount,
                fee,
                from_bal.vector.token,
                to_bal.vector.token
            ));
            events.push(ev);
            if from_bal.wallet_id != to_bal.wallet_id {
                let net_received = amount.saturating_sub(fee);
                let mut repayment_events = crate::loans::apply_flow_capture_for_incoming(
                    state,
                    token_id,
                    &to_bal.wallet_id,
                    net_received,
                    timestamp_ms,
                )?;
                events.append(&mut repayment_events);
            }
        }
        NetworkOperation::TransferTokenVector {
            token_id,
            from_wallet_id,
            to_wallet_id,
            amount,
            cosignatures,
        } => {
            let (from_bal, to_bal, fee, ev) = apply_transfer_token_vector(
                state,
                token_id,
                from_wallet_id,
                to_wallet_id,
                *amount,
                cosignatures,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "vector transfer: {} -> {} vector=[token={}, compute={}, energy={}, authratio={}] token_fee={} recipient=[token={}, compute={}, energy={}, authratio={}]",
                from_bal.wallet_id,
                to_bal.wallet_id,
                amount.token,
                amount.compute,
                amount.energy,
                amount.auth_ratio_au,
                fee,
                to_bal.vector.token,
                to_bal.vector.compute,
                to_bal.vector.energy,
                to_bal.vector.auth_ratio_au,
            ));
            events.push(ev);
            let net_received = amount.token.checked_sub(fee).ok_or_else(|| {
                EvechainError::Validation("vector transfer fee exceeds token component".to_string())
            })?;
            if from_bal.wallet_id != to_bal.wallet_id && net_received > 0 {
                let mut repayment_events = crate::loans::apply_flow_capture_for_incoming(
                    state,
                    token_id,
                    &to_bal.wallet_id,
                    net_received,
                    timestamp_ms,
                )?;
                events.append(&mut repayment_events);
            }
        }
        NetworkOperation::UpdateWalletReceivePolicy {
            wallet_id,
            mode,
            allowed_senders,
        } => {
            let (wallet, ev) = apply_update_wallet_receive_policy(
                state,
                wallet_id,
                mode,
                allowed_senders,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "wallet receive policy updated: {} ({:?})",
                wallet.name, wallet.receive_policy
            ));
            events.push(ev);
        }
        NetworkOperation::DrainToken {
            token_id,
            wallet_id,
            amount,
        } => {
            let (bal, ev) = apply_drain_token(
                state,
                token_id,
                wallet_id,
                *amount,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "drain: wallet={} token={} remaining={}",
                bal.wallet_id, bal.token_id, bal.vector.token
            ));
            events.push(ev);
        }
        NetworkOperation::AdjustNonTransferableDimensions {
            token_id,
            wallet_id,
            new_auth_ratio_au,
            new_energy,
            reason,
        } => {
            let (bal, ev) = apply_adjust_non_transferable_dimensions(
                state,
                token_id,
                wallet_id,
                *new_auth_ratio_au,
                *new_energy,
                reason,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "dimensions adjusted: wallet={} token={} vec=[{}, {}, {}]",
                bal.wallet_id,
                bal.token_id,
                bal.vector.token,
                bal.vector.auth_ratio_au,
                bal.vector.energy
            ));
            events.push(ev);
        }
        NetworkOperation::CreateContract {
            name,
            region_id,
            rules,
            actions,
        } => {
            let mut rules_map = BTreeMap::new();
            if let Some(obj) = rules.as_object() {
                for (k, v) in obj {
                    rules_map.insert(k.clone(), v.clone());
                }
            }
            let (contract, ev) = apply_create_contract(
                state,
                name,
                region_id.as_deref(),
                rules_map,
                actions.clone(),
                actor_pubkey,
                timestamp_ms,
            )?;
            created_entities.push(CreatedEntitySummary {
                kind: "contract".to_string(),
                id: contract.contract_id.clone(),
                name: contract.name.clone(),
            });
            outputs.push(format!(
                "contract created: {} ({})",
                contract.name, contract.contract_id
            ));
            events.push(ev);
        }
        NetworkOperation::ExecuteContract {
            contract_id,
            action,
            args,
        } => {
            let (contract, ev) = apply_execute_contract(
                state,
                contract_id,
                action,
                args.clone(),
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "contract executed: {} action={} count={}",
                contract.name, action, contract.execution_count
            ));
            events.push(ev);
        }
        NetworkOperation::CreateLoan {
            name,
            token_id,
            lender_wallet_id,
            borrower_wallet_id,
            principal,
            collateral,
            interest_bps,
            maturity_at_ms,
        } => {
            let (loan, ev) = apply_create_loan(
                state,
                name,
                token_id,
                lender_wallet_id,
                borrower_wallet_id,
                *principal,
                *collateral,
                *interest_bps,
                *maturity_at_ms,
                actor_pubkey,
                timestamp_ms,
            )?;
            created_entities.push(CreatedEntitySummary {
                kind: "loan".to_string(),
                id: loan.loan_id.clone(),
                name: loan.name.clone(),
            });
            outputs.push(format!("loan created: {} ({})", loan.name, loan.loan_id));
            events.push(ev);
        }
        NetworkOperation::ExecuteLoan {
            loan_id,
            action,
            amount,
        } => {
            let (loan, mut evs) =
                apply_execute_loan(state, loan_id, action, *amount, actor_pubkey, timestamp_ms)?;
            outputs.push(format!(
                "loan executed: {} action={} status={:?}",
                loan.name, action, loan.status
            ));
            events.append(&mut evs);
        }
        NetworkOperation::CreateEntity {
            entity_id,
            entity_type,
            name,
            parent_entity_id,
            metadata,
        } => {
            let (entity, event) = apply_create_entity(
                state,
                entity_id,
                *entity_type,
                name,
                parent_entity_id.as_deref(),
                metadata,
                Web4ActorContext {
                    actor_pubkey,
                    timestamp_ms,
                },
            )?;
            created_entities.push(CreatedEntitySummary {
                kind: "entity".to_string(),
                id: entity.entity_id.clone(),
                name: entity.name.clone(),
            });
            outputs.push(format!(
                "Web4 entity created: {} ({})",
                entity.name, entity.entity_id
            ));
            events.push(event);
        }
        NetworkOperation::UpdateEntityMetadata {
            entity_id,
            metadata,
        } => {
            let (entity, event) = apply_update_entity_metadata(
                state,
                entity_id,
                metadata,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "Web4 entity metadata updated: {}",
                entity.entity_id
            ));
            events.push(event);
        }
        NetworkOperation::ExecuteEntityAction {
            entity_id,
            action,
            args,
        } => {
            let (entity, event) = apply_execute_entity_action(
                state,
                entity_id,
                action,
                args,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "Web4 entity action executed: {} on {} (version {})",
                action, entity.entity_id, entity.version
            ));
            events.push(event);
        }
        NetworkOperation::TransferEntityOwnership {
            entity_id,
            new_owner,
            new_controller,
        } => {
            let (entity, event) = apply_transfer_entity_ownership(
                state,
                entity_id,
                new_owner,
                new_controller,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "Web4 entity ownership transferred: {}",
                entity.entity_id
            ));
            events.push(event);
        }
        NetworkOperation::RegisterAgent {
            agent_id,
            controller,
            metadata,
        } => {
            let (agent, event) = apply_register_agent(
                state,
                agent_id,
                controller,
                metadata,
                actor_pubkey,
                timestamp_ms,
            )?;
            created_entities.push(CreatedEntitySummary {
                kind: "agent".to_string(),
                id: agent.agent_id.clone(),
                name: agent
                    .metadata
                    .get("name")
                    .cloned()
                    .unwrap_or_else(|| agent.agent_id.clone()),
            });
            outputs.push(format!("Web4 agent registered: {}", agent.agent_id));
            events.push(event);
        }
        NetworkOperation::EnrollAgentKey {
            agent_id,
            public_key_hex,
            pop_nonce,
            pop_signature,
        } => {
            let (agent, event) = apply_enroll_agent_key(
                state,
                agent_id,
                public_key_hex,
                pop_nonce,
                pop_signature,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!("Web4 agent key enrolled: {}", agent.agent_id));
            events.push(event);
        }
        NetworkOperation::RotateAgentKey {
            agent_id,
            new_public_key_hex,
            pop_nonce,
            pop_signature,
        } => {
            let (agent, event) = apply_rotate_agent_key(
                state,
                agent_id,
                new_public_key_hex,
                pop_nonce,
                pop_signature,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "Web4 agent key rotated: {} version {}",
                agent.agent_id, agent.key_version
            ));
            events.push(event);
        }
        NetworkOperation::RevokeAgent { agent_id } => {
            let (agent, mut agent_events) =
                apply_revoke_agent(state, agent_id, actor_pubkey, timestamp_ms)?;
            outputs.push(format!("Web4 agent revoked: {}", agent.agent_id));
            events.append(&mut agent_events);
        }
        NetworkOperation::AssignAgent {
            assignment_id,
            entity_id,
            agent_id,
            capability_grant_ids,
            expires_at_ms,
        } => {
            let (assignment, event) = apply_assign_agent(
                state,
                assignment_id,
                entity_id,
                agent_id,
                capability_grant_ids,
                *expires_at_ms,
                Web4ActorContext {
                    actor_pubkey,
                    timestamp_ms,
                },
            )?;
            outputs.push(format!(
                "Web4 agent {} assigned to entity {}",
                assignment.agent_id, assignment.entity_id
            ));
            events.push(event);
        }
        NetworkOperation::RevokeAgentAssignment { assignment_id } => {
            let (assignment, event) =
                apply_revoke_agent_assignment(state, assignment_id, actor_pubkey, timestamp_ms)?;
            outputs.push(format!(
                "Web4 agent assignment revoked: {}",
                assignment.assignment_id
            ));
            events.push(event);
        }
        NetworkOperation::UpdateAgentAssignment {
            assignment_id,
            capability_grant_ids,
            expires_at_ms,
        } => {
            let (assignment, event) = apply_update_agent_assignment(
                state,
                assignment_id,
                capability_grant_ids,
                *expires_at_ms,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "Web4 agent assignment updated: {}",
                assignment.assignment_id
            ));
            events.push(event);
        }
        NetworkOperation::MigrateLegacyParticipant { participant_id } => {
            let (bootstrap, event) = apply_migrate_legacy_participant(
                state,
                participant_id,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "Web4 identity migrated for participant {}",
                bootstrap.person.participant_id
            ));
            events.push(event);
        }
        NetworkOperation::GrantCapability { grant } => {
            let (grant, event) = apply_grant_capability(state, grant, actor_pubkey, timestamp_ms)?;
            outputs.push(format!("Web4 capability granted: {}", grant.grant_id));
            events.push(event);
        }
        NetworkOperation::RevokeCapability { grant_id } => {
            let (grant, event) =
                apply_revoke_capability(state, grant_id, actor_pubkey, timestamp_ms)?;
            outputs.push(format!("Web4 capability revoked: {}", grant.grant_id));
            events.push(event);
        }
        NetworkOperation::CreateDeEcoEconomy {
            economy_id,
            name,
            space_id,
            region_id,
            base_token_id,
            treasury_wallet_id,
            reserve_wallet_id,
            policy,
            cpi_basket,
            ppi_basket,
        } => {
            let (economy, event) = apply_create_deeco_economy(
                state,
                CreateDeEcoEconomyParams {
                    economy_id,
                    name,
                    space_id,
                    region_id: region_id.as_deref(),
                    base_token_id,
                    treasury_wallet_id,
                    reserve_wallet_id,
                    policy: policy.clone(),
                    cpi_basket: cpi_basket.clone(),
                    ppi_basket: ppi_basket.clone(),
                    actor_pubkey,
                    timestamp_ms,
                },
            )?;
            created_entities.push(CreatedEntitySummary {
                kind: "deeco_economy".to_string(),
                id: economy.economy_id.clone(),
                name: economy.name.clone(),
            });
            outputs.push(format!(
                "DeEco economy created: {} ({})",
                economy.name, economy.economy_id
            ));
            events.push(event);
        }
        NetworkOperation::RecordDeEcoPriceObservation {
            economy_id,
            token_id,
            consumer_price,
            producer_price,
            observer_wallet_id,
        } => {
            let (_, event) = apply_record_deeco_price_observation(
                state,
                RecordDeEcoPriceObservationParams {
                    economy_id,
                    token_id,
                    consumer_price: *consumer_price,
                    producer_price: *producer_price,
                    observer_wallet_id,
                    actor_pubkey,
                    timestamp_ms,
                },
            )?;
            outputs.push(format!("DeEco price observation recorded for {token_id}"));
            events.push(event);
        }
        NetworkOperation::RecordDeEcoProduction {
            economy_id,
            activity_id,
            sector,
            output_token_id,
            output_quantity,
            gross_output_value,
            intermediate_input_value,
            producer_wallet_id,
        } => {
            let (record, event) = apply_record_deeco_production(
                state,
                RecordDeEcoProductionParams {
                    economy_id,
                    activity_id,
                    sector,
                    output_token_id,
                    output_quantity: *output_quantity,
                    gross_output_value: *gross_output_value,
                    intermediate_input_value: *intermediate_input_value,
                    producer_wallet_id,
                    actor_pubkey,
                    timestamp_ms,
                },
            )?;
            outputs.push(format!(
                "DeEco production recorded: {} value-added",
                record.value_added
            ));
            events.push(event);
        }
        NetworkOperation::DeEcoTrade {
            economy_id,
            trade_id,
            commodity_token_id,
            seller_wallet_id,
            buyer_wallet_id,
            quantity,
            unit_price,
            counterparty_economy_id,
            cosignatures,
        } => {
            let (trade, mut trade_events) = apply_deeco_trade(
                state,
                DeEcoTradeParams {
                    economy_id,
                    trade_id,
                    commodity_token_id,
                    seller_wallet_id,
                    buyer_wallet_id,
                    quantity: *quantity,
                    unit_price: *unit_price,
                    counterparty_economy_id: counterparty_economy_id.as_deref(),
                    cosignatures,
                    actor_pubkey,
                    timestamp_ms,
                },
            )?;
            outputs.push(format!(
                "DeEco {:?} trade settled: {} (value {})",
                trade.direction, trade.trade_id, trade.gross_value
            ));
            events.append(&mut trade_events);
        }
        NetworkOperation::DeEcoOpenMarket {
            economy_id,
            action,
            wallet_id,
            amount,
        } => {
            let mut market_events = apply_deeco_open_market(
                state,
                economy_id,
                action,
                wallet_id,
                *amount,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!("DeEco open-market {action} executed for {amount}"));
            events.append(&mut market_events);
        }
        NetworkOperation::DeEcoMarketShock {
            economy_id,
            market_id,
            shock_type,
            magnitude_bps,
        } => {
            let (market, event) = apply_deeco_market_shock(
                state,
                economy_id,
                market_id,
                *shock_type,
                *magnitude_bps,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "DeEco market {market_id} indicative price index is {}",
                market.indicative_price_index_bps
            ));
            events.push(event);
        }
        NetworkOperation::UpdateDeEcoPolicy { economy_id, policy } => {
            let (economy, event) = apply_update_deeco_policy(
                state,
                economy_id,
                policy.clone(),
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!("DeEco policy updated for {}", economy.economy_id));
            events.push(event);
        }
        NetworkOperation::RotateSignerSet {
            new_epoch,
            new_signers,
            new_signer_acceptances,
        } => {
            let prev_epoch = state.signer_epoch;
            let epoch = prev_epoch
                .checked_add(1)
                .ok_or_else(|| EvechainError::Consensus("signer epoch overflow".to_string()))?;
            let height = state
                .height
                .checked_add(1)
                .ok_or_else(|| EvechainError::Consensus("ledger height overflow".to_string()))?;
            if *new_epoch != epoch {
                return Err(EvechainError::Consensus(
                    "proposed signer epoch must advance exactly once".to_string(),
                ));
            }
            let mut transition = SignerEpochTransition {
                prev_epoch,
                epoch: *new_epoch,
                height,
                prev_signer_set_hash: validate_signer_set(&state.signers)?,
                new_signer_set_hash: validate_signer_set(new_signers)?,
                consensus_parameters_hash: state.consensus_parameters_hash.clone(),
                transition_payload_digest: String::new(),
                new_signers: new_signers.clone(),
                new_signer_acceptances: new_signer_acceptances.clone(),
                transition_event_id: String::new(),
                transition_event_hash: String::new(),
                transition_certificate: None,
            };
            transition.finalize_payload_digest()?;
            let event = apply_signer_epoch_transition_event(
                state,
                &transition,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "signer membership advanced to epoch {} with {} active signers",
                transition.epoch,
                transition
                    .new_signers
                    .iter()
                    .filter(|signer| signer.active)
                    .count()
            ));
            events.push(event);
        }
        NetworkOperation::ScheduleProtocolUpgrade { schedule } => {
            let event =
                apply_protocol_upgrade_schedule(state, schedule, actor_pubkey, timestamp_ms)?;
            outputs.push(format!(
                "protocol upgrade {} scheduled for activation height {}",
                schedule.upgrade_id, schedule.activation_height
            ));
            events.push(event);
        }
        NetworkOperation::CancelProtocolUpgrade { upgrade_id } => {
            let event =
                apply_protocol_upgrade_cancellation(state, upgrade_id, actor_pubkey, timestamp_ms)?;
            outputs.push(format!("protocol upgrade {} cancelled", upgrade_id));
            events.push(event);
        }
        NetworkOperation::ActivateProtocolUpgrade {
            upgrade_id,
            release_manifest_hash,
        } => {
            let event = apply_protocol_upgrade_activation(
                state,
                upgrade_id,
                release_manifest_hash,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!("protocol upgrade {} activated", upgrade_id));
            events.push(event);
        }
        NetworkOperation::RegisterStorageAgreement { agreement } => {
            let event =
                apply_register_storage_agreement(state, agreement, actor_pubkey, timestamp_ms)?;
            outputs.push(format!(
                "storage agreement {} registered for CID {}",
                agreement.agreement_id, agreement.commitment.cid
            ));
            events.push(event);
        }
        NetworkOperation::IssueStorageChallenge { challenge } => {
            let event =
                apply_issue_storage_challenge(state, challenge, actor_pubkey, timestamp_ms)?;
            outputs.push(format!(
                "storage challenge {} issued against agreement {}",
                challenge.challenge_id, challenge.agreement_id
            ));
            events.push(event);
        }
        NetworkOperation::ExpireStorageChallenge { challenge_id } => {
            let event =
                apply_expire_storage_challenge(state, challenge_id, actor_pubkey, timestamp_ms)?;
            outputs.push(format!("storage audit challenge {} expired", challenge_id));
            events.push(event);
        }
        NetworkOperation::SubmitStorageProof { response } => {
            let event = apply_submit_storage_proof(state, response, actor_pubkey, timestamp_ms)?;
            outputs.push(format!(
                "storage audit response accepted for challenge {}",
                response.challenge_id
            ));
            events.push(event);
        }
        NetworkOperation::VectorEconomy { action } => {
            let event = crate::economy::apply_vector_economy_action(
                state,
                action,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "vector economy action accepted: {} on {}",
                action.operation_name(),
                action.entity_id()
            ));
            events.push(event);
        }
        NetworkOperation::RecordWalletReputationEvidence {
            evidence_id,
            wallet_id,
            kind,
            source_event_id,
            evidence_ref,
            evidence_hash,
        } => {
            let (evidence, event) = crate::reputation::apply_record_wallet_reputation_evidence(
                state,
                crate::reputation::WalletReputationEvidenceRecordRequest {
                    evidence_id: evidence_id,
                    wallet_id: wallet_id,
                    kind: *kind,
                    source_event_id: source_event_id,
                    evidence_ref: evidence_ref,
                    evidence_hash: evidence_hash,
                    actor_pubkey: actor_pubkey,
                    timestamp_ms: timestamp_ms,
                },
            )?;
            outputs.push(format!(
                "wallet reputation evidence {} recorded for {} ({:?})",
                evidence.evidence_id, evidence.wallet_id, evidence.kind
            ));
            events.push(event);
        }
        NetworkOperation::AppealWalletReputationEvidence {
            evidence_id,
            reason,
            evidence_ref,
            evidence_hash,
        } => {
            let (evidence, event) = crate::reputation::apply_appeal_wallet_reputation_evidence(
                state,
                evidence_id,
                reason,
                evidence_ref,
                evidence_hash,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "wallet reputation evidence {} appealed",
                evidence.evidence_id
            ));
            events.push(event);
        }
        NetworkOperation::ResolveWalletReputationEvidenceAppeal {
            evidence_id,
            upheld,
            reason,
            evidence_ref,
            evidence_hash,
        } => {
            let (evidence, event) =
                crate::reputation::apply_resolve_wallet_reputation_evidence_appeal(
                    state,
                    crate::reputation::WalletReputationEvidenceAppealResolutionRequest {
                        evidence_id: evidence_id,
                        upheld: *upheld,
                        reason: reason,
                        evidence_ref: evidence_ref,
                        evidence_hash: evidence_hash,
                        actor_pubkey: actor_pubkey,
                        timestamp_ms: timestamp_ms,
                    },
                )?;
            outputs.push(format!(
                "wallet reputation evidence {} appeal resolved (upheld={})",
                evidence.evidence_id, upheld
            ));
            events.push(event);
        }
        NetworkOperation::NodeHeartbeat {
            node_id,
            sync_height,
            node_signature,
        } => {
            let (node, event) = apply_node_heartbeat(
                state,
                node_id,
                *sync_height,
                node_signature,
                actor_pubkey,
                timestamp_ms,
            )?;
            outputs.push(format!(
                "node heartbeat accepted: {} height={} healthy={}",
                node.node_id, node.sync_height, node.healthy
            ));
            events.push(event);
        }
    }

    // Every economic operation is a network-wide ledger transition. Check
    // all registered assets, not just the token/resource touched by this
    // operation, before the staged state can be committed.
    crate::supply::verify_all_economic_supply_conservation(state)?;

    Ok(TransitionOutcome {
        events,
        created_entities,
        outputs,
    })
}
