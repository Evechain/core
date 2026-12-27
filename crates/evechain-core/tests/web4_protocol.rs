use std::collections::{BTreeMap, BTreeSet};

use evechain_core::identity::{
    canonical_join_signing_bytes, issue_participant_challenge, verify_and_register_participant,
    JoinNetworkRequest,
};
use evechain_core::state::{GenesisConfig, NetworkLedgerState};
use evechain_core::transition::apply_network_operation_with_genesis;
use evechain_core::web4::{
    agent_key_enrollment_signing_bytes, apply_execute_entity_action, authorize_actor,
    resolve_actor, AuthorizationRequest,
};
use evechain_types::*;

fn web4_state_with_person() -> (
    GenesisConfig,
    NetworkLedgerState,
    KeypairMaterial,
    KeypairMaterial,
    PersonIdentity,
) {
    let signer = KeypairMaterial::generate("web4-integration-signer");
    let genesis = GenesisConfig::for_profile(
        NetworkProfile::Sandbox,
        "vector-web4-integration",
        "Vector Web4 Integration",
        vec![ConsensusSigner {
            signer_id: "signer-1".to_string(),
            node_id: "node-1".to_string(),
            signer_pubkey_hex: signer.public_key_hex.clone(),
            weight: 100,
            active: true,
            joined_epoch: 1,
        }],
    )
    .with_web4_enabled(true);
    let mut state = NetworkLedgerState::try_new(&genesis).expect("valid Web4 genesis");
    let participant_key = KeypairMaterial::generate("web4-integration-person");
    let node_key = KeypairMaterial::generate("web4-integration-node");
    let challenge = issue_participant_challenge(&mut state, 100);
    let scopes = Vec::new();
    let signing_bytes = canonical_join_signing_bytes(
        &challenge,
        &participant_key.public_key_hex,
        &node_key.public_key_hex,
        &scopes,
    )
    .expect("canonical join signing bytes");
    let request = JoinNetworkRequest {
        challenge_id: challenge.challenge_id,
        participant_pubkey: participant_key.public_key_hex.clone(),
        node_pubkey: node_key.public_key_hex.clone(),
        display_name: "Web4 Integration Person".to_string(),
        node_kind: NodeKind::FullNode,
        requested_scopes: scopes,
        advertised_addresses: Vec::new(),
        participant_signature: participant_key
            .sign(&signing_bytes)
            .expect("participant signature"),
        node_signature: node_key.sign(&signing_bytes).expect("node signature"),
        challenge: None,
        scope_authorizations: Vec::new(),
    };
    verify_and_register_participant(&mut state, &request, 100).expect("participant join");
    let person = state
        .persons
        .values()
        .next()
        .expect("personal identity")
        .clone();
    (genesis, state, signer, participant_key, person)
}

#[test]
fn web4_entity_agent_capability_lifecycle_is_authoritative_and_replayable() {
    let (genesis, mut state, _signer_key, person_key, person) = web4_state_with_person();
    let organization_id = "ent_integration_org";
    let agent_id = "agt_integration_worker";
    let assignment_id = "asg_integration_worker";

    apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::CreateEntity {
            entity_id: organization_id.to_string(),
            entity_type: EntityType::Organization,
            name: "Integration Organization".to_string(),
            parent_entity_id: None,
            metadata: BTreeMap::new(),
        },
        &person_key.public_key_hex,
        200,
    )
    .expect("entity creation");

    apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::RegisterAgent {
            agent_id: agent_id.to_string(),
            controller: PrincipalRef::new(PrincipalKind::Person, person.person_id.clone()),
            metadata: BTreeMap::from([("purpose".to_string(), "integration-test".to_string())]),
        },
        &person_key.public_key_hex,
        210,
    )
    .expect("agent registration");

    let agent_key = KeypairMaterial::generate("web4-integration-agent-key");
    let pop_nonce = "integration-enrollment-nonce-v1";
    let pop_bytes = agent_key_enrollment_signing_bytes(
        &genesis.network_id,
        agent_id,
        &agent_key.public_key_hex,
        1,
        pop_nonce,
    )
    .expect("agent key enrollment signing bytes");
    apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::EnrollAgentKey {
            agent_id: agent_id.to_string(),
            public_key_hex: agent_key.public_key_hex.clone(),
            pop_nonce: pop_nonce.to_string(),
            pop_signature: agent_key
                .sign(&pop_bytes)
                .expect("agent proof of possession"),
        },
        &person_key.public_key_hex,
        220,
    )
    .expect("agent key enrollment");

    apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::AssignAgent {
            assignment_id: assignment_id.to_string(),
            entity_id: organization_id.to_string(),
            agent_id: agent_id.to_string(),
            capability_grant_ids: BTreeSet::new(),
            expires_at_ms: Some(4_000),
        },
        &person_key.public_key_hex,
        225,
    )
    .expect("initial agent assignment");

    let grant_id = "cap_integration_act";
    let grant = CapabilityGrant {
        grant_id: grant_id.to_string(),
        issuer: PrincipalRef::new(PrincipalKind::Person, person.person_id.clone()),
        subject: PrincipalRef::new(PrincipalKind::Agent, agent_id),
        scope: ResourceScope::exact("ENTITY", organization_id),
        rights: BTreeSet::from([Web4Right::Act]),
        effect: CapabilityEffect::Allow,
        constraints: CapabilityConstraints {
            allowed_operations: BTreeSet::from(["increment_counter".to_string()]),
            not_before_ms: Some(220),
            expires_at_ms: Some(5_000),
            max_amount_per_operation: Some(25),
            allow_delegation: false,
        },
        parent_grant_id: None,
        delegation_depth: 0,
        created_at_ms: 230,
        revoked_at_ms: None,
    };
    apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::GrantCapability { grant },
        &person_key.public_key_hex,
        230,
    )
    .expect("capability grant");

    apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::UpdateAgentAssignment {
            assignment_id: assignment_id.to_string(),
            capability_grant_ids: BTreeSet::from([grant_id.to_string()]),
            expires_at_ms: None,
        },
        &person_key.public_key_hex,
        240,
    )
    .expect("attach capability to existing assignment");

    let agent_principal =
        resolve_actor(&state, &agent_key.public_key_hex).expect("active agent principal");
    let organization_scope = ResourceScope::exact("ENTITY", organization_id);
    assert!(authorize_actor(
        &state,
        AuthorizationRequest {
            actor: &agent_principal,
            actor_pubkey: &agent_key.public_key_hex,
            scope: &organization_scope,
            right: Web4Right::Act,
            operation: "increment_counter",
            amount: Some(25),
            now_ms: 250,
        }
    )
    .expect("bounded ACT authorization"));
    assert!(!authorize_actor(
        &state,
        AuthorizationRequest {
            actor: &agent_principal,
            actor_pubkey: &agent_key.public_key_hex,
            scope: &organization_scope,
            right: Web4Right::Read,
            operation: "inspect",
            amount: None,
            now_ms: 250,
        }
    )
    .expect("separate READ right"));
    assert!(!authorize_actor(
        &state,
        AuthorizationRequest {
            actor: &agent_principal,
            actor_pubkey: &agent_key.public_key_hex,
            scope: &organization_scope,
            right: Web4Right::Act,
            operation: "increment_counter",
            amount: Some(26),
            now_ms: 250,
        }
    )
    .expect("ACT amount limit"));
    assert!(!authorize_actor(
        &state,
        AuthorizationRequest {
            actor: &agent_principal,
            actor_pubkey: &agent_key.public_key_hex,
            scope: &ResourceScope::exact("ENTITY", &person.personal_entity_id),
            right: Web4Right::Act,
            operation: "increment_counter",
            amount: Some(1),
            now_ms: 250,
        }
    )
    .expect("entity isolation"));

    let rotated_agent_key = KeypairMaterial::generate("web4-integration-rotated-agent-key");
    let rotation_nonce = "integration-key-rotation-v2";
    let rotation_bytes = agent_key_enrollment_signing_bytes(
        &genesis.network_id,
        agent_id,
        &rotated_agent_key.public_key_hex,
        2,
        rotation_nonce,
    )
    .expect("agent key rotation signing bytes");
    apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::RotateAgentKey {
            agent_id: agent_id.to_string(),
            new_public_key_hex: rotated_agent_key.public_key_hex.clone(),
            pop_nonce: rotation_nonce.to_string(),
            pop_signature: rotated_agent_key
                .sign(&rotation_bytes)
                .expect("rotation proof"),
        },
        &person_key.public_key_hex,
        255,
    )
    .expect("agent key rotation");
    assert!(resolve_actor(&state, &agent_key.public_key_hex).is_err());
    let rotated_principal = resolve_actor(&state, &rotated_agent_key.public_key_hex)
        .expect("rotated key resolves to the same agent");
    assert_eq!(rotated_principal, agent_principal);
    assert!(authorize_actor(
        &state,
        AuthorizationRequest {
            actor: &rotated_principal,
            actor_pubkey: &rotated_agent_key.public_key_hex,
            scope: &organization_scope,
            right: Web4Right::Act,
            operation: "increment_counter",
            amount: Some(25),
            now_ms: 256,
        }
    )
    .expect("rotated key retains only the existing bounded capability"));

    // This fixture seeds a synthetic wallet and Compute resource below. Preserve
    // the real event history prefix so replay can resume from this deliberate
    // checkpoint without pretending those fixture records came from genesis.
    let replay_prefix_event_count = state.events.len();

    // The public core action function also owns its failure-atomic boundary.
    // A valid ACT grant and valid Compute payer are used; the entity update then
    // overflows after the Compute debit would have occurred.
    let compute_payer_wallet = "wallet_web4_compute_payer";
    state.wallets.insert(
        compute_payer_wallet.to_string(),
        WalletEntity {
            wallet_id: compute_payer_wallet.to_string(),
            name: "Web4 Compute Payer".to_string(),
            region_id: String::new(),
            space_id: String::new(),
            ghost: false,
            owner_pubkey: person_key.public_key_hex.clone(),
            authorized_keys: BTreeMap::from([(
                rotated_agent_key.public_key_hex.clone(),
                WalletKeyBinding {
                    public_key_hex: rotated_agent_key.public_key_hex.clone(),
                    role: "sender".to_string(),
                    permissions: vec![WalletPermission::Send],
                    allowed_token_ids: Vec::new(),
                    max_amount_per_op: None,
                    expires_at_ms: None,
                    revoked: false,
                    revoked_at_ms: None,
                    pop_nonce: None,
                    added_by: person_key.public_key_hex.clone(),
                    added_at_ms: 250,
                },
            )]),
            approval_threshold: 1,
            receive_policy: WalletReceivePolicy::Open,
            created_at_ms: 250,
            version: 1,
        },
    );
    state.resource_dimensions.insert(
        "compute".to_string(),
        ResourceDimension {
            dimension_id: "compute".to_string(),
            kind: ResourceDimensionKind::Compute,
            issuer_wallet_id: compute_payer_wallet.to_string(),
            max_supply: 1_000,
            total_supply: 100,
            total_consumed: 0,
            unit_value_base: 1,
            market_price_base: None,
            market_price_updated_at_ms: None,
            transferable: true,
            created_at_ms: 250,
            created_by: person_key.public_key_hex.clone(),
            version: 1,
        },
    );
    state.resource_balances.insert(
        compute_payer_wallet.to_string(),
        ResourceVectorBalance {
            wallet_id: compute_payer_wallet.to_string(),
            vector: ResourceVector::new_four(0, 100, 0, 0),
            updated_at_ms: 250,
            version: 1,
        },
    );

    // An entity ACT capability is not wallet debit consent. A second wallet
    // owned by the person but not delegated to this agent must not be charged.
    let ungranted_compute_payer = "wallet_web4_ungranted_compute_payer";
    state.wallets.insert(
        ungranted_compute_payer.to_string(),
        WalletEntity {
            wallet_id: ungranted_compute_payer.to_string(),
            name: "Unpermissioned Compute Payer".to_string(),
            region_id: String::new(),
            space_id: String::new(),
            ghost: false,
            owner_pubkey: person_key.public_key_hex.clone(),
            authorized_keys: BTreeMap::new(),
            approval_threshold: 1,
            receive_policy: WalletReceivePolicy::Open,
            created_at_ms: 250,
            version: 1,
        },
    );
    let before_ungranted_compute = state.clone();
    let ungranted_compute_result = apply_execute_entity_action(
        &mut state,
        organization_id,
        "increment_counter",
        &BTreeMap::from([
            ("key".to_string(), "agent_tasks".to_string()),
            ("delta".to_string(), "1".to_string()),
            (
                "compute_payer_wallet_id".to_string(),
                ungranted_compute_payer.to_string(),
            ),
        ]),
        &rotated_agent_key.public_key_hex,
        257,
    );
    assert!(matches!(
        ungranted_compute_result,
        Err(EvechainError::Authorization(_))
    ));
    assert_eq!(state, before_ungranted_compute);

    // An entity ACT capability is not wallet debit consent. A second wallet
    // owned by the person but not delegated to this agent must not be charged.
    let ungranted_compute_payer = "wallet_web4_ungranted_compute_payer";
    state.wallets.insert(
        ungranted_compute_payer.to_string(),
        WalletEntity {
            wallet_id: ungranted_compute_payer.to_string(),
            name: "Unpermissioned Compute Payer".to_string(),
            region_id: String::new(),
            space_id: String::new(),
            ghost: false,
            owner_pubkey: person_key.public_key_hex.clone(),
            authorized_keys: BTreeMap::new(),
            approval_threshold: 1,
            receive_policy: WalletReceivePolicy::Open,
            created_at_ms: 250,
            version: 1,
        },
    );
    let before_ungranted_compute = state.clone();
    let ungranted_compute_result = apply_execute_entity_action(
        &mut state,
        organization_id,
        "increment_counter",
        &BTreeMap::from([
            ("key".to_string(), "agent_tasks".to_string()),
            ("delta".to_string(), "1".to_string()),
            (
                "compute_payer_wallet_id".to_string(),
                ungranted_compute_payer.to_string(),
            ),
        ]),
        &rotated_agent_key.public_key_hex,
        257,
    );
    assert!(matches!(
        ungranted_compute_result,
        Err(EvechainError::Authorization(_))
    ));
    assert_eq!(state, before_ungranted_compute);
    state
        .entities
        .get_mut(organization_id)
        .expect("organization")
        .metadata
        .insert("agent_tasks".to_string(), u128::MAX.to_string());
    let before_direct_web4_failure = state.clone();
    let direct_web4_failure = apply_execute_entity_action(
        &mut state,
        organization_id,
        "increment_counter",
        &BTreeMap::from([
            ("key".to_string(), "agent_tasks".to_string()),
            ("delta".to_string(), "1".to_string()),
            (
                "compute_payer_wallet_id".to_string(),
                compute_payer_wallet.to_string(),
            ),
        ]),
        &rotated_agent_key.public_key_hex,
        257,
    );
    assert!(matches!(
        direct_web4_failure,
        Err(EvechainError::Validation(_))
    ));
    assert_eq!(state, before_direct_web4_failure);
    state
        .entities
        .get_mut(organization_id)
        .expect("organization")
        .metadata
        .insert("agent_tasks".to_string(), "0".to_string());

    let replay_seed_entity = state.entities.get(organization_id).unwrap().clone();
    let replay_seed_wallet = state.wallets.get(compute_payer_wallet).unwrap().clone();
    let replay_seed_dimension = state.resource_dimensions.get("compute").unwrap().clone();
    let replay_seed_balance = state
        .resource_balances
        .get(compute_payer_wallet)
        .unwrap()
        .clone();

    apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::ExecuteEntityAction {
            entity_id: organization_id.to_string(),
            action: "increment_counter".to_string(),
            args: BTreeMap::from([
                ("key".to_string(), "agent_tasks".to_string()),
                ("delta".to_string(), "5".to_string()),
                (
                    "compute_payer_wallet_id".to_string(),
                    compute_payer_wallet.to_string(),
                ),
            ]),
        },
        &rotated_agent_key.public_key_hex,
        257,
    )
    .expect("agent ACT operation");
    assert_eq!(
        state
            .entities
            .get(organization_id)
            .expect("organization")
            .metadata
            .get("agent_tasks"),
        Some(&"5".to_string())
    );

    assert!(apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::ExecuteEntityAction {
            entity_id: organization_id.to_string(),
            action: "set_metadata".to_string(),
            args: BTreeMap::from([
                ("key".to_string(), "unauthorized".to_string()),
                ("value".to_string(), "no".to_string()),
            ]),
        },
        &rotated_agent_key.public_key_hex,
        258,
    )
    .is_err());

    let self_escalation = CapabilityGrant {
        grant_id: "cap_agent_escalation".to_string(),
        issuer: agent_principal.clone(),
        subject: PrincipalRef::new(PrincipalKind::Person, person.person_id.clone()),
        scope: organization_scope.clone(),
        rights: BTreeSet::from([Web4Right::Own, Web4Right::Act]),
        effect: CapabilityEffect::Allow,
        constraints: CapabilityConstraints::default(),
        parent_grant_id: None,
        delegation_depth: 0,
        created_at_ms: 260,
        revoked_at_ms: None,
    };
    assert!(apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::GrantCapability {
            grant: self_escalation
        },
        &rotated_agent_key.public_key_hex,
        260,
    )
    .is_err());

    apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::RevokeCapability {
            grant_id: grant_id.to_string(),
        },
        &person_key.public_key_hex,
        270,
    )
    .expect("capability revocation");
    assert!(apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::ExecuteEntityAction {
            entity_id: organization_id.to_string(),
            action: "increment_counter".to_string(),
            args: BTreeMap::from([
                ("key".to_string(), "agent_tasks".to_string()),
                ("delta".to_string(), "1".to_string()),
            ]),
        },
        &rotated_agent_key.public_key_hex,
        275,
    )
    .is_err());
    assert_eq!(
        state
            .entities
            .get(organization_id)
            .expect("organization")
            .metadata
            .get("agent_tasks"),
        Some(&"5".to_string())
    );
    assert!(!authorize_actor(
        &state,
        AuthorizationRequest {
            actor: &agent_principal,
            actor_pubkey: &rotated_agent_key.public_key_hex,
            scope: &organization_scope,
            right: Web4Right::Act,
            operation: "increment_counter",
            amount: Some(1),
            now_ms: 280,
        }
    )
    .expect("revoked capability denial"));

    let mut replayed = evechain_core::replay::replay_from_events(
        &genesis,
        &state.events[..replay_prefix_event_count],
    )
    .expect("Web4 event-prefix replay");
    replayed
        .entities
        .insert(organization_id.to_string(), replay_seed_entity);
    replayed
        .wallets
        .insert(compute_payer_wallet.to_string(), replay_seed_wallet);
    replayed
        .resource_dimensions
        .insert("compute".to_string(), replay_seed_dimension);
    replayed
        .resource_balances
        .insert(compute_payer_wallet.to_string(), replay_seed_balance);
    for event in state.events.iter().skip(replay_prefix_event_count) {
        evechain_core::replay::apply_event_to_state(&mut replayed, event)
            .expect("Web4 event replay from fixture checkpoint");
    }
    assert_eq!(
        replayed.compute_state_root().expect("replayed root"),
        state.compute_state_root().expect("live root")
    );
    assert_eq!(replayed.entities, state.entities);
    assert_eq!(replayed.agents, state.agents);
    assert_eq!(replayed.agent_assignments, state.agent_assignments);
    assert_eq!(replayed.capability_grants, state.capability_grants);
}

#[test]
fn web4_operations_are_rejected_when_genesis_has_not_enabled_them() {
    let signer = KeypairMaterial::generate("web4-disabled-signer");
    let genesis = GenesisConfig::for_profile(
        NetworkProfile::Sandbox,
        "vector-web4-disabled",
        "Vector Web4 Disabled",
        vec![ConsensusSigner {
            signer_id: "signer-1".to_string(),
            node_id: "node-1".to_string(),
            signer_pubkey_hex: signer.public_key_hex.clone(),
            weight: 100,
            active: true,
            joined_epoch: 1,
        }],
    );
    let mut state = NetworkLedgerState::try_new(&genesis).expect("legacy genesis");
    let operation = NetworkOperation::CreateEntity {
        entity_id: "ent_disabled".to_string(),
        entity_type: EntityType::Organization,
        name: "Should Not Exist".to_string(),
        parent_entity_id: None,
        metadata: BTreeMap::new(),
    };
    assert!(apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &operation,
        &signer.public_key_hex,
        200,
    )
    .is_err());
    assert!(state.entities.is_empty());
    assert!(state.events.is_empty());
}

#[test]
fn explicit_deny_overrides_implicit_entity_owner_rights() {
    let (genesis, mut state, _signer, person_key, person) = web4_state_with_person();
    let entity_id = &person.personal_entity_id;
    let grant = CapabilityGrant {
        grant_id: "cap_deny_person_read".to_string(),
        issuer: PrincipalRef::new(PrincipalKind::Entity, entity_id),
        subject: PrincipalRef::new(PrincipalKind::Person, person.person_id.clone()),
        scope: ResourceScope::exact("ENTITY", entity_id),
        rights: BTreeSet::from([Web4Right::Read]),
        effect: CapabilityEffect::Deny,
        constraints: CapabilityConstraints::default(),
        parent_grant_id: None,
        delegation_depth: 0,
        created_at_ms: 150,
        revoked_at_ms: None,
    };
    apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::GrantCapability { grant },
        &person_key.public_key_hex,
        150,
    )
    .expect("owner may issue a scoped explicit deny");

    let principal = resolve_actor(&state, &person_key.public_key_hex).expect("person principal");
    assert!(!authorize_actor(
        &state,
        AuthorizationRequest {
            actor: &principal,
            actor_pubkey: &person_key.public_key_hex,
            scope: &ResourceScope::exact("ENTITY", entity_id),
            right: Web4Right::Read,
            operation: "inspect",
            amount: None,
            now_ms: 160,
        }
    )
    .expect("deny evaluation"));
}

#[test]
fn active_signer_can_migrate_existing_participant_once() {
    let (genesis, mut state, signer_key, _person_key, person) = web4_state_with_person();
    state.persons.clear();
    state.entities.clear();
    state.agents.clear();
    state.agent_assignments.clear();

    apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::MigrateLegacyParticipant {
            participant_id: person.participant_id.clone(),
        },
        &signer_key.public_key_hex,
        180,
    )
    .expect("active signer migration");

    assert_eq!(state.persons.len(), 1);
    assert_eq!(state.entities.len(), 1);
    assert_eq!(state.agents.len(), 1);
    assert_eq!(state.agent_assignments.len(), 1);
    assert_eq!(
        state
            .persons
            .values()
            .next()
            .expect("migrated person")
            .participant_id,
        person.participant_id
    );

    assert!(apply_network_operation_with_genesis(
        &mut state,
        &genesis,
        &NetworkOperation::MigrateLegacyParticipant {
            participant_id: person.participant_id.clone(),
        },
        &signer_key.public_key_hex,
        190,
    )
    .is_err());
    assert_eq!(state.persons.len(), 1);
    assert_eq!(state.entities.len(), 1);
    assert_eq!(state.agents.len(), 1);
    assert_eq!(state.agent_assignments.len(), 1);
}
