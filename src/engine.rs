use crate::certification::certify_state;
use crate::consensus::{
    accept_record, ConsensusPolicy, ConsensusRound, EventAttestation, QuorumConsensusState,
    SignerNode, DEFAULT_QUORUM_BPS,
};
use crate::drain::{apply_drain, DrainRewardDistribution};
use crate::error::KernelXError;
use crate::event::{OperationType, VectorEvent, VectorState};
use crate::hash::{canonical_event_hash, canonical_payload_hash};
use crate::origin::create_origin_vector;
use crate::projection::project_vector;
use crate::query::{get_event_by_hash, get_vector, list_records, list_vectors};
use crate::reconstruction::{reconstruct_vector, SettlementOutcome};
use crate::record::{make_record_id, OperationKind, VectorRecordV1};
use crate::region::{
    authorize_region_access, build_region_genesis_event, find_region_by_lookup_key,
    is_region_create_event, list_regions_from_events, region_state_from_event,
    validate_region_create_request, verify_region_create_request_signature, RegionCreateRequest,
    RegionState,
};
use crate::replay::{replay_events, ReplayResult};
use crate::state::{compute_state_root, now_ms, StateRoot, VectorStateV1};
use crate::storage::{EventStore, KernelStore, MemoryStore, ReplayStore, StateStore};
use crate::transfer::{
    transfer_components, transfer_components_with_drain, transfer_record, transport_components,
};
use crate::validation::{validate_event, validate_state};
use crate::wallet::{WalletContext, WalletKeypair};

#[derive(Clone)]
pub struct KernelEngine<S: KernelStore> {
    pub store: S,
    pub consensus: ConsensusPolicy,
    pub quorum_consensus: QuorumConsensusState,
}

impl KernelEngine<MemoryStore> {
    pub fn new() -> Self {
        Self {
            store: MemoryStore::default(),
            consensus: ConsensusPolicy::default(),
            quorum_consensus: QuorumConsensusState::new(DEFAULT_QUORUM_BPS),
        }
    }
}

impl Default for KernelEngine<MemoryStore> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: KernelStore> KernelEngine<S> {
    pub fn with_store(store: S) -> Self {
        Self {
            store,
            consensus: ConsensusPolicy::default(),
            quorum_consensus: QuorumConsensusState::new(DEFAULT_QUORUM_BPS),
        }
    }

    pub fn create_open_wallet(&self) -> Result<WalletKeypair, KernelXError> {
        WalletContext::generate().export_keypair()
    }

    pub fn register_signer(&mut self, signer: SignerNode) -> Result<(), KernelXError> {
        self.quorum_consensus.register_signer(signer)
    }

    pub fn record_attestation(
        &mut self,
        attestation: EventAttestation,
    ) -> Result<ConsensusRound, KernelXError> {
        self.quorum_consensus.record_attestation(attestation)
    }

    pub fn evaluate_consensus(&self, event_hash: &str) -> ConsensusRound {
        self.quorum_consensus.evaluate_round(event_hash)
    }

    fn op_kind_to_event_kind(kind: &OperationKind) -> OperationType {
        match kind {
            OperationKind::OriginCreate => OperationType::OriginCreate,
            OperationKind::Certify => OperationType::Certify,
            OperationKind::Transfer => OperationType::Transfer,
            OperationKind::Drain => OperationType::Drain,
            OperationKind::Project => OperationType::Project,
            OperationKind::Reconstruct => OperationType::Reconstruct,
            OperationKind::Query => OperationType::Query,
            OperationKind::Custom(name) => OperationType::Other(name.clone()),
        }
    }

    fn assert_record_operation_kind(record: &VectorRecordV1, expected: OperationType) {
        debug_assert_eq!(
            Self::op_kind_to_event_kind(&record.operation).canonical_name(),
            expected.canonical_name()
        );
    }

    fn vector_v1_to_event_state(state: &VectorStateV1) -> Result<VectorState, KernelXError> {
        let mut components = Vec::with_capacity(state.components.len());
        for component in &state.components {
            let value = u64::try_from(*component).map_err(|_| {
                KernelXError::InvalidState(
                    "component value exceeds u64 canonical event limit".to_string(),
                )
            })?;
            components.push(value);
        }

        let mut metadata = std::collections::BTreeMap::new();
        for (k, v) in &state.type_metadata {
            metadata.insert(k.clone(), v.clone());
        }

        Ok(VectorState::new(
            components,
            state.owner_pubkey.clone(),
            format!("{:?}", state.vector_type),
            metadata,
        ))
    }

    fn latest_parent_hash_for_entity(&self, entity_id: &str) -> Result<Vec<String>, KernelXError> {
        let mut events = <S as ReplayStore>::load_events_for_replay(&self.store)?;
        events.sort_by(|a, b| {
            a.logical_clock
                .cmp(&b.logical_clock)
                .then_with(|| a.timestamp.cmp(&b.timestamp))
                .then_with(|| a.event_hash.cmp(&b.event_hash))
                .then_with(|| a.event_id.cmp(&b.event_id))
        });

        let parent = events
            .into_iter()
            .rev()
            .find(|event| event.entity_id == entity_id)
            .map(|event| event.event_hash);

        Ok(parent.into_iter().collect())
    }

    fn next_event_sequence_for_entity(
        &self,
        entity_id: &str,
        region_id: &str,
    ) -> Result<u64, KernelXError> {
        let events = <S as ReplayStore>::load_events_for_replay(&self.store)?;
        let count = events
            .iter()
            .filter(|event| event.entity_id == entity_id && event.region_id == region_id)
            .count();

        let next = count
            .checked_add(1)
            .ok_or_else(|| KernelXError::InvalidState("event sequence overflow".to_string()))?;

        u64::try_from(next)
            .map_err(|_| KernelXError::InvalidState("event sequence overflow".to_string()))
    }

    fn next_logical_clock(&self) -> Result<u64, KernelXError> {
        let events = self.query_events()?;
        Ok(events
            .last()
            .map(|event| event.logical_clock.saturating_add(1))
            .unwrap_or(0))
    }

    fn build_transition_event(
        &self,
        before: Option<&VectorStateV1>,
        after: &VectorStateV1,
        operation: OperationType,
        logical_clock: u64,
        timestamp: u64,
        parent_hashes: Vec<String>,
    ) -> Result<VectorEvent, KernelXError> {
        let vector_before = match before {
            Some(state) => Self::vector_v1_to_event_state(state)?,
            None => VectorState::zero(
                after.components.len(),
                after.owner_pubkey.clone(),
                format!("{:?}", after.vector_type),
            ),
        };

        let vector_after = Self::vector_v1_to_event_state(after)?;
        let auth_ratio = after.certification.auth_ratio as f64 / 1000.0;
        let certified = after.certification.certified;

        let sequence = self.next_event_sequence_for_entity(&after.vector_id, &after.space_id)?;
        let event_id = VectorEvent::canonical_event_id(
            &after.vector_id,
            &after.space_id,
            &operation,
            logical_clock,
            sequence,
        );

        let mut event = VectorEvent::new(
            event_id,
            parent_hashes,
            after.space_id.clone(),
            after.vector_id.clone(),
            operation,
            vector_before,
            vector_after,
            auth_ratio,
            certified,
            after.owner_pubkey.clone(),
            logical_clock,
            timestamp,
        );

        event.payload_hash = canonical_payload_hash(&event);
        event.event_hash = canonical_event_hash(&event);
        Ok(event)
    }

    fn ensure_parent_closure(&self, event: &VectorEvent) -> Result<(), KernelXError> {
        for parent_hash in &event.parent_hashes {
            if <S as EventStore>::get_event_by_hash(&self.store, parent_hash)?.is_none() {
                return Err(KernelXError::InvalidState(format!(
                    "orphan event {} references missing parent {}",
                    event.event_hash, parent_hash
                )));
            }
        }
        Ok(())
    }

    fn append_canonical_event(&mut self, event: VectorEvent) -> Result<(), KernelXError> {
        validate_event(&event)?;
        self.ensure_parent_closure(&event)?;
        <S as EventStore>::append_event(&mut self.store, event)?;
        Ok(())
    }

    pub fn query_events(&self) -> Result<Vec<VectorEvent>, KernelXError> {
        let mut events = <S as ReplayStore>::load_events_for_replay(&self.store)?;
        events.sort_by(|a, b| {
            a.logical_clock
                .cmp(&b.logical_clock)
                .then_with(|| a.timestamp.cmp(&b.timestamp))
                .then_with(|| a.event_hash.cmp(&b.event_hash))
                .then_with(|| a.event_id.cmp(&b.event_id))
        });
        Ok(events)
    }

    pub fn latest_event(&self) -> Result<Option<VectorEvent>, KernelXError> {
        let mut events = self.query_events()?;
        Ok(events.pop())
    }

    pub fn query_regions(&self) -> Result<Vec<RegionState>, KernelXError> {
        let events = self.query_events()?;
        list_regions_from_events(&events)
    }

    pub fn query_region(&self, region_id: &str) -> Result<Option<RegionState>, KernelXError> {
        let regions = self.query_regions()?;
        Ok(regions
            .into_iter()
            .find(|region| region.region_id == region_id))
    }

    pub fn query_region_by_name(
        &self,
        region_name: &str,
        region_prefix: Option<&str>,
    ) -> Result<Option<RegionState>, KernelXError> {
        let events = self.query_events()?;
        find_region_by_lookup_key(&events, region_name, region_prefix)
    }

    pub fn resolve_region_id(
        &self,
        region_name: &str,
        region_prefix: Option<&str>,
    ) -> Result<Option<String>, KernelXError> {
        Ok(self
            .query_region_by_name(region_name, region_prefix)?
            .map(|region| region.region_id))
    }

    pub fn region_exists(
        &self,
        region_name: &str,
        region_prefix: Option<&str>,
    ) -> Result<bool, KernelXError> {
        Ok(self
            .query_region_by_name(region_name, region_prefix)?
            .is_some())
    }

    pub fn authorize_region(
        &self,
        region_id: &str,
        access_key: Option<&str>,
    ) -> Result<bool, KernelXError> {
        match self.query_region(region_id)? {
            Some(region) => Ok(authorize_region_access(&region, access_key)),
            None => Err(KernelXError::InvalidState("region not found".to_string())),
        }
    }

    pub fn create_region(
        &mut self,
        request: RegionCreateRequest,
        actor_public_key: impl Into<String>,
    ) -> Result<RegionState, KernelXError> {
        let actor_public_key = actor_public_key.into();
        validate_region_create_request(&request)?;
        verify_region_create_request_signature(&actor_public_key, &request)?;

        if self
            .query_region_by_name(&request.region_name, request.region_prefix.as_deref())?
            .is_some()
        {
            return Err(KernelXError::InvalidState(
                "region already exists for this lookup key".to_string(),
            ));
        }

        if actor_public_key.trim().is_empty() {
            return Err(KernelXError::InvalidState(
                "actor_public_key cannot be empty".to_string(),
            ));
        }

        let logical_clock = self.next_logical_clock()?;
        let timestamp = now_ms();
        let sequence = 1_u64;

        let event = build_region_genesis_event(
            &request,
            &actor_public_key,
            logical_clock,
            timestamp,
            sequence,
        )?;

        if !is_region_create_event(&event) {
            return Err(KernelXError::InvalidState(
                "failed to build canonical region create event".to_string(),
            ));
        }

        validate_event(&event)?;
        self.append_canonical_event(event.clone())?;

        region_state_from_event(&event)
    }

    pub fn replay_canonical_history(&self) -> Result<ReplayResult, KernelXError> {
        let events = <S as ReplayStore>::load_events_for_replay(&self.store)?;
        replay_events(&events).map_err(KernelXError::InvalidState)
    }

    pub fn current_state_root(&self) -> Result<StateRoot, KernelXError> {
        let mut states = <S as StateStore>::list_states(&self.store)?;
        states.sort_by(|a, b| a.vector_id.cmp(&b.vector_id));
        let logical_clock = states.iter().map(|s| s.updated_at_ms).max().unwrap_or(0);
        Ok(compute_state_root(&states, logical_clock))
    }

    pub fn metrics(&self) -> Result<serde_json::Value, KernelXError> {
        let vectors = self.query_vectors()?;
        let records = self.query_records()?;
        let regions = self.query_regions().ok();
        let replay = self.replay_canonical_history().ok();
        let state_root = self.current_state_root().ok();

        Ok(serde_json::json!({
            "vector_count": vectors.len(),
            "record_count": records.len(),
            "region_count": regions.as_ref().map(|v| v.len()).unwrap_or(0),
            "event_count": replay
                .as_ref()
                .map(|r| r.applied_event_hashes.len())
                .unwrap_or(0),
            "replay_hash": replay
                .as_ref()
                .map(|r| r.replay_hash.clone())
                .unwrap_or_default(),
            "state_root": state_root,
            "healthy": true
        }))
    }

    pub fn certify(&mut self, vector_id: &str) -> Result<VectorStateV1, KernelXError> {
        let state = self
            .store
            .get_state(vector_id)?
            .ok_or(KernelXError::VectorNotFound)?;
        let mut updated = state.clone();
        updated.certification = certify_state(&state, true, true);
        updated.updated_at_ms = now_ms();
        updated.version += 1;

        validate_state(&updated)?;
        self.store.put_state(updated.clone())?;

        let record = VectorRecordV1::new(
            make_record_id(
                "certify",
                vector_id,
                format!(
                    "version={};auth={}",
                    updated.version, updated.certification.auth_ratio
                ),
            ),
            vector_id.to_string(),
            Some(state.clone()),
            updated.clone(),
            OperationKind::Certify,
            serde_json::json!({}),
        );
        Self::assert_record_operation_kind(&record, OperationType::Certify);

        if accept_record(&record, &self.consensus) {
            self.store.put_record(record)?;
        }

        let event = self.build_transition_event(
            Some(&state),
            &updated,
            OperationType::Certify,
            updated.version,
            updated.updated_at_ms,
            self.latest_parent_hash_for_entity(&updated.vector_id)?,
        )?;
        self.append_canonical_event(event)?;

        Ok(updated)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn origin_create(
        &mut self,
        vector_id: impl Into<String>,
        owner_pubkey: impl Into<String>,
        space_id: impl Into<String>,
        components: Vec<u128>,
        seed: impl Into<String>,
        nonce: u64,
        difficulty: u32,
    ) -> Result<VectorStateV1, KernelXError> {
        let mut state = create_origin_vector(
            vector_id,
            owner_pubkey,
            space_id,
            components,
            seed,
            nonce,
            difficulty,
        )?;
        validate_state(&state)?;
        state.certification = certify_state(&state, true, true);
        validate_state(&state)?;
        self.store.put_state(state.clone())?;

        let record = VectorRecordV1::new(
            make_record_id(
                "origin",
                &state.vector_id,
                format!("difficulty={};version={}", difficulty, state.version),
            ),
            state.vector_id.clone(),
            None,
            state.clone(),
            OperationKind::OriginCreate,
            serde_json::json!({ "difficulty": difficulty }),
        );
        Self::assert_record_operation_kind(&record, OperationType::OriginCreate);

        if accept_record(&record, &self.consensus) {
            self.store.put_record(record)?;
        }

        let event = self.build_transition_event(
            None,
            &state,
            OperationType::OriginCreate,
            state.version,
            state.created_at_ms,
            Vec::new(),
        )?;
        self.append_canonical_event(event)?;

        Ok(state)
    }

    pub fn transfer(
        &mut self,
        from_id: &str,
        to_id: &str,
        amount: Vec<u128>,
    ) -> Result<(VectorStateV1, VectorStateV1), KernelXError> {
        let from = self
            .store
            .get_state(from_id)?
            .ok_or(KernelXError::VectorNotFound)?;
        let to = self
            .store
            .get_state(to_id)?
            .ok_or(KernelXError::VectorNotFound)?;
        let before_from = from.clone();
        let before_to = to.clone();

        let (mut after_from, mut after_to) = transfer_components(from, to, amount.clone())?;
        after_from.certification = certify_state(&after_from, true, true);
        after_to.certification = certify_state(&after_to, true, true);

        validate_state(&after_from)?;
        validate_state(&after_to)?;

        self.store.put_state(after_from.clone())?;
        self.store.put_state(after_to.clone())?;

        let (mut sender_record, mut receiver_record) =
            transfer_record(&before_from, &before_to, &after_from, &after_to, amount);
        sender_record.certification = after_from.certification.clone();
        receiver_record.certification = after_to.certification.clone();

        Self::assert_record_operation_kind(&sender_record, OperationType::Transfer);
        Self::assert_record_operation_kind(&receiver_record, OperationType::Transfer);

        if accept_record(&sender_record, &self.consensus) {
            self.store.put_record(sender_record)?;
        }
        if accept_record(&receiver_record, &self.consensus) {
            self.store.put_record(receiver_record)?;
        }

        let sender_event = self.build_transition_event(
            Some(&before_from),
            &after_from,
            OperationType::Transfer,
            after_from.version,
            now_ms(),
            self.latest_parent_hash_for_entity(&after_from.vector_id)?,
        )?;
        self.append_canonical_event(sender_event)?;

        let receiver_event = self.build_transition_event(
            Some(&before_to),
            &after_to,
            OperationType::Transfer,
            after_to.version,
            now_ms(),
            self.latest_parent_hash_for_entity(&after_to.vector_id)?,
        )?;
        self.append_canonical_event(receiver_event)?;

        Ok((after_from, after_to))
    }

    pub fn transport(
        &mut self,
        from_reserve_id: &str,
        to_id: &str,
        amount: Vec<u128>,
    ) -> Result<(VectorStateV1, VectorStateV1), KernelXError> {
        let reserve = self
            .store
            .get_state(from_reserve_id)?
            .ok_or(KernelXError::VectorNotFound)?;
        let recipient = self
            .store
            .get_state(to_id)?
            .ok_or(KernelXError::VectorNotFound)?;
        let before_reserve = reserve.clone();
        let before_recipient = recipient.clone();

        let (mut after_reserve, mut after_recipient) =
            transport_components(reserve, recipient, amount.clone())?;
        after_reserve.certification = certify_state(&after_reserve, true, true);
        after_recipient.certification = certify_state(&after_recipient, true, true);

        validate_state(&after_reserve)?;
        validate_state(&after_recipient)?;

        self.store.put_state(after_reserve.clone())?;
        self.store.put_state(after_recipient.clone())?;

        let transport_op = OperationType::Other("VECTOR_TRANSPORT".to_string());
        let reserve_params = serde_json::json!({
            "custom_operation": "VECTOR_TRANSPORT",
            "direction": "out",
            "amount": amount,
            "to_vector_id": to_id
        });
        let recipient_params = serde_json::json!({
            "custom_operation": "VECTOR_TRANSPORT",
            "direction": "in",
            "amount": amount,
            "from_reserve_id": from_reserve_id
        });

        let reserve_rec = VectorRecordV1::new(
            make_record_id("transport-out", from_reserve_id, reserve_params.to_string()),
            from_reserve_id.to_string(),
            Some(before_reserve.clone()),
            after_reserve.clone(),
            OperationKind::Custom("VECTOR_TRANSPORT".to_string()),
            reserve_params,
        );
        let recipient_rec = VectorRecordV1::new(
            make_record_id("transport-in", to_id, recipient_params.to_string()),
            to_id.to_string(),
            Some(before_recipient.clone()),
            after_recipient.clone(),
            OperationKind::Custom("VECTOR_TRANSPORT".to_string()),
            recipient_params,
        );

        if accept_record(&reserve_rec, &self.consensus) {
            self.store.put_record(reserve_rec)?;
        }
        if accept_record(&recipient_rec, &self.consensus) {
            self.store.put_record(recipient_rec)?;
        }

        let reserve_ev = self.build_transition_event(
            Some(&before_reserve),
            &after_reserve,
            transport_op.clone(),
            after_reserve.version,
            now_ms(),
            self.latest_parent_hash_for_entity(&after_reserve.vector_id)?,
        )?;
        self.append_canonical_event(reserve_ev)?;

        let recipient_ev = self.build_transition_event(
            Some(&before_recipient),
            &after_recipient,
            transport_op,
            after_recipient.version,
            now_ms(),
            self.latest_parent_hash_for_entity(&after_recipient.vector_id)?,
        )?;
        self.append_canonical_event(recipient_ev)?;

        Ok((after_reserve, after_recipient))
    }

    pub fn transfer_with_drain(
        &mut self,
        from_id: &str,
        to_id: &str,
        amount: Vec<u128>,
        drain_basis_points: u16,
    ) -> Result<(VectorStateV1, VectorStateV1, DrainRewardDistribution), KernelXError> {
        let from = self
            .store
            .get_state(from_id)?
            .ok_or(KernelXError::VectorNotFound)?;
        let to = self
            .store
            .get_state(to_id)?
            .ok_or(KernelXError::VectorNotFound)?;
        let before_from = from.clone();
        let before_to = to.clone();

        let (mut after_from, mut after_to, dist) =
            transfer_components_with_drain(from, to, amount.clone(), drain_basis_points)?;
        after_from.certification = certify_state(&after_from, true, true);
        after_to.certification = certify_state(&after_to, true, true);

        validate_state(&after_from)?;
        validate_state(&after_to)?;

        self.store.put_state(after_from.clone())?;
        self.store.put_state(after_to.clone())?;

        let (mut sender_record, mut receiver_record) =
            transfer_record(&before_from, &before_to, &after_from, &after_to, amount);
        sender_record.certification = after_from.certification.clone();
        receiver_record.certification = after_to.certification.clone();

        if accept_record(&sender_record, &self.consensus) {
            self.store.put_record(sender_record)?;
        }
        if accept_record(&receiver_record, &self.consensus) {
            self.store.put_record(receiver_record)?;
        }

        let sender_event = self.build_transition_event(
            Some(&before_from),
            &after_from,
            OperationType::Transfer,
            after_from.version,
            now_ms(),
            self.latest_parent_hash_for_entity(&after_from.vector_id)?,
        )?;
        self.append_canonical_event(sender_event)?;

        let receiver_event = self.build_transition_event(
            Some(&before_to),
            &after_to,
            OperationType::Transfer,
            after_to.version,
            now_ms(),
            self.latest_parent_hash_for_entity(&after_to.vector_id)?,
        )?;
        self.append_canonical_event(receiver_event)?;

        Ok((after_from, after_to, dist))
    }

    pub fn drain(
        &mut self,
        vector_id: &str,
        basis_points: u16,
    ) -> Result<VectorStateV1, KernelXError> {
        let mut state = self
            .store
            .get_state(vector_id)?
            .ok_or(KernelXError::VectorNotFound)?;

        let before = state.clone();

        let (_drained, remaining) = apply_drain(
            &before.components,
            basis_points,
            before.certification.auth_ratio,
            before.certification.threshold,
        )?;

        state.components = remaining;
        state.certification = certify_state(&state, true, true);
        state.updated_at_ms = now_ms();
        state.version += 1;

        validate_state(&state)?;
        self.store.put_state(state.clone())?;

        let record_params = serde_json::json!({
            "basis_points": basis_points,
            "remaining": state.components.clone()
        });

        let record = VectorRecordV1::new(
            make_record_id("drain", vector_id, record_params.to_string()),
            vector_id.to_string(),
            Some(before.clone()),
            state.clone(),
            OperationKind::Drain,
            record_params,
        );
        Self::assert_record_operation_kind(&record, OperationType::Drain);

        if accept_record(&record, &self.consensus) {
            self.store.put_record(record)?;
        }

        let event = self.build_transition_event(
            Some(&before),
            &state,
            OperationType::Drain,
            state.version,
            state.updated_at_ms,
            self.latest_parent_hash_for_entity(&state.vector_id)?,
        )?;
        self.append_canonical_event(event)?;

        Ok(state)
    }

    pub fn project(
        &mut self,
        vector_id: &str,
        projected_components: Vec<u128>,
        escrow_id: impl Into<String>,
    ) -> Result<VectorStateV1, KernelXError> {
        let state = self
            .store
            .get_state(vector_id)?
            .ok_or(KernelXError::VectorNotFound)?;
        let before = state.clone();
        let mut after = project_vector(state, projected_components.clone(), escrow_id)?;
        after.certification = certify_state(&after, true, true);

        validate_state(&after)?;
        self.store.put_state(after.clone())?;

        let record = VectorRecordV1::new(
            make_record_id(
                "project",
                vector_id,
                serde_json::to_string(
                    &serde_json::json!({ "projected_components": projected_components }),
                )
                .unwrap_or_default(),
            ),
            vector_id.to_string(),
            Some(before.clone()),
            after.clone(),
            OperationKind::Project,
            serde_json::json!({ "projected_components": projected_components }),
        );
        Self::assert_record_operation_kind(&record, OperationType::Project);

        if accept_record(&record, &self.consensus) {
            self.store.put_record(record)?;
        }

        let event = self.build_transition_event(
            Some(&before),
            &after,
            OperationType::Project,
            after.version,
            after.updated_at_ms,
            self.latest_parent_hash_for_entity(&after.vector_id)?,
        )?;
        self.append_canonical_event(event)?;

        Ok(after)
    }

    pub fn reconstruct(
        &mut self,
        vector_id: &str,
        outcome: SettlementOutcome,
    ) -> Result<VectorStateV1, KernelXError> {
        let state = self
            .store
            .get_state(vector_id)?
            .ok_or(KernelXError::VectorNotFound)?;
        let before = state.clone();
        let outcome_tag = outcome.outcome_tag.clone();
        let gains = outcome.gains.clone();
        let losses = outcome.losses.clone();
        let mut after = reconstruct_vector(state, outcome)?;
        after.certification = certify_state(&after, true, true);

        validate_state(&after)?;
        self.store.put_state(after.clone())?;

        let record_params = serde_json::json!({
            "outcome_tag": outcome_tag,
            "gains": gains,
            "losses": losses
        });

        let record = VectorRecordV1::new(
            make_record_id("reconstruct", vector_id, record_params.to_string()),
            vector_id.to_string(),
            Some(before.clone()),
            after.clone(),
            OperationKind::Reconstruct,
            record_params,
        );
        Self::assert_record_operation_kind(&record, OperationType::Reconstruct);

        if accept_record(&record, &self.consensus) {
            self.store.put_record(record)?;
        }

        let event = self.build_transition_event(
            Some(&before),
            &after,
            OperationType::Reconstruct,
            after.version,
            after.updated_at_ms,
            self.latest_parent_hash_for_entity(&after.vector_id)?,
        )?;
        self.append_canonical_event(event)?;

        Ok(after)
    }

    pub fn query_vector(&self, vector_id: &str) -> Result<Option<VectorStateV1>, KernelXError> {
        get_vector(&self.store, vector_id)
    }

    pub fn query_vectors(&self) -> Result<Vec<VectorStateV1>, KernelXError> {
        list_vectors(&self.store)
    }

    pub fn query_records(&self) -> Result<Vec<VectorRecordV1>, KernelXError> {
        list_records(&self.store)
    }

    pub fn query_event_by_hash(
        &self,
        event_hash: &str,
    ) -> Result<Option<VectorEvent>, KernelXError> {
        get_event_by_hash(&self.store, event_hash)
    }
}
