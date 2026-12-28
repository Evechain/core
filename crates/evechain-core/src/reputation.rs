use crate::state::NetworkLedgerState;
use evechain_types::*;

fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn validate_attestation(reference: &str, digest: &str, label: &str) -> EResult<()> {
    if reference.trim().is_empty() || reference.len() > 2_048 || !valid_digest(digest) {
        return Err(EvechainError::Validation(format!(
            "{label} requires a bounded evidence reference and a 32-byte hex digest"
        )));
    }
    Ok(())
}

fn require_attributed_source_event(
    state: &NetworkLedgerState,
    wallet: &WalletEntity,
    source_event_id: &str,
    timestamp_ms: u64,
) -> EResult<u64> {
    let source = state
        .events
        .iter()
        .find(|event| event.event_id == source_event_id)
        .ok_or_else(|| {
            EvechainError::NotFound(format!(
                "reputation evidence source event {source_event_id} was not found"
            ))
        })?;
    if source.network_id != state.network_id
        || source.timestamp_ms > timestamp_ms
        || source.operation.starts_with("WALLET_REPUTATION_EVIDENCE_")
    {
        return Err(EvechainError::Validation(
            "reputation evidence source must be an earlier event from this network, not another reputation attestation"
                .to_string(),
        ));
    }

    let signer_is_attributed = source.actor_pubkey == wallet.owner_pubkey
        || wallet
            .authorized_keys
            .get(&source.actor_pubkey)
            .is_some_and(|binding| binding.is_active_at(source.timestamp_ms));
    if !signer_is_attributed {
        return Err(EvechainError::Authorization(
            "reputation evidence source must be signed by the wallet owner or an active wallet key"
                .to_string(),
        ));
    }
    Ok(source.timestamp_ms)
}

fn append_reputation_event(
    state: &mut NetworkLedgerState,
    evidence: &WalletReputationEvidence,
    operation: &str,
    actor_pubkey: &str,
    before_hash: String,
    timestamp_ms: u64,
) -> EResult<LedgerEvent> {
    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let payload = serde_json::json!({ "evidence": evidence });
    let after_hash = state.compute_state_root()?;
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "wallet_reputation_evidence",
        &evidence.evidence_id,
        operation,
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

/// Complete, typed input for governance-adjudicated reputation evidence.
#[derive(Debug, Clone, Copy)]
pub struct WalletReputationEvidenceRecordRequest<'a> {
    pub evidence_id: &'a str,
    pub wallet_id: &'a str,
    pub kind: WalletReputationEvidenceKind,
    pub source_event_id: &'a str,
    pub evidence_ref: &'a str,
    pub evidence_hash: &'a str,
    pub actor_pubkey: &'a str,
    pub timestamp_ms: u64,
}

/// Complete, typed input for governance resolution of a reputation appeal.
#[derive(Debug, Clone, Copy)]
pub struct WalletReputationEvidenceAppealResolutionRequest<'a> {
    pub evidence_id: &'a str,
    pub upheld: bool,
    pub reason: &'a str,
    pub evidence_ref: &'a str,
    pub evidence_hash: &'a str,
    pub actor_pubkey: &'a str,
    pub timestamp_ms: u64,
}

/// Only explicit Network-governance adjudicators may add score-affecting
/// evidence. The source must be a committed, wallet-attributable ledger event;
/// score deltas are fixed by the protocol evidence kind, never supplied by
/// the caller.
pub fn apply_record_wallet_reputation_evidence(
    state: &mut NetworkLedgerState,
    request: WalletReputationEvidenceRecordRequest<'_>,
) -> EResult<(WalletReputationEvidence, LedgerEvent)> {
    let WalletReputationEvidenceRecordRequest {
        evidence_id,
        wallet_id,
        kind,
        source_event_id,
        evidence_ref,
        evidence_hash,
        actor_pubkey,
        timestamp_ms,
    } = request;
    crate::authorization::authorize_core_request(
        state,
        crate::authorization::CoreAuthorizationRequest::NetworkGovernance {
            actor_pubkey,
            timestamp_ms,
        },
    )?;
    if evidence_id.trim().is_empty()
        || evidence_id.len() > 128
        || wallet_id.trim().is_empty()
        || source_event_id.trim().is_empty()
    {
        return Err(EvechainError::Validation(
            "reputation evidence requires evidence_id, wallet_id and source_event_id".to_string(),
        ));
    }
    validate_attestation(evidence_ref, evidence_hash, "reputation evidence")?;
    if state.wallet_reputation_evidence.contains_key(evidence_id) {
        return Err(EvechainError::AlreadyExists(format!(
            "wallet reputation evidence {evidence_id} already exists"
        )));
    }
    let wallet = state
        .wallets
        .get(wallet_id)
        .ok_or_else(|| EvechainError::NotFound(format!("wallet {wallet_id} was not found")))?;
    if wallet.owner_pubkey == actor_pubkey {
        return Err(EvechainError::Authorization(
            "a wallet owner cannot adjudicate reputation evidence about itself".to_string(),
        ));
    }
    let source_timestamp_ms =
        require_attributed_source_event(state, wallet, source_event_id, timestamp_ms)?;

    // A wallet owner may split activity across many wallet IDs. One adjudicated
    // incident can affect that owner identity only once for a given kind/source.
    if state.wallet_reputation_evidence.values().any(|existing| {
        existing.kind == kind
            && existing.source_event_id == source_event_id
            && state
                .wallets
                .get(&existing.wallet_id)
                .is_some_and(|other| other.owner_pubkey == wallet.owner_pubkey)
    }) {
        return Err(EvechainError::Validation(
            "this evidence source has already been adjudicated for the same owner and evidence kind"
                .to_string(),
        ));
    }

    let mut staged = state.clone();
    let before_hash = staged.compute_state_root()?;
    let evidence = WalletReputationEvidence {
        evidence_id: evidence_id.to_string(),
        wallet_id: wallet_id.to_string(),
        kind,
        source_event_id: source_event_id.to_string(),
        evidence_ref: evidence_ref.to_string(),
        evidence_hash: evidence_hash.to_ascii_lowercase(),
        adjudicator_pubkey: actor_pubkey.to_string(),
        source_timestamp_ms,
        recorded_at_ms: timestamp_ms,
        status: WalletReputationEvidenceStatus::Active,
        appeal: None,
    };
    staged
        .wallet_reputation_evidence
        .insert(evidence_id.to_string(), evidence.clone());
    let event = append_reputation_event(
        &mut staged,
        &evidence,
        "WALLET_REPUTATION_EVIDENCE_RECORDED",
        actor_pubkey,
        before_hash,
        timestamp_ms,
    )?;
    *state = staged;
    Ok((evidence, event))
}

/// The wallet owner may lodge one evidence-backed appeal. A pending appeal
/// does not erase the adjudicated evidence; only a later governance decision
/// can uphold it or mark it corrected.
pub fn apply_appeal_wallet_reputation_evidence(
    state: &mut NetworkLedgerState,
    evidence_id: &str,
    reason: &str,
    evidence_ref: &str,
    evidence_hash: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(WalletReputationEvidence, LedgerEvent)> {
    validate_attestation(evidence_ref, evidence_hash, "reputation appeal")?;
    if reason.trim().is_empty() || reason.len() > 2_048 {
        return Err(EvechainError::Validation(
            "reputation appeal requires a bounded reason".to_string(),
        ));
    }
    let current = state
        .wallet_reputation_evidence
        .get(evidence_id)
        .ok_or_else(|| {
            EvechainError::NotFound(format!(
                "wallet reputation evidence {evidence_id} was not found"
            ))
        })?;
    let wallet = state.wallets.get(&current.wallet_id).ok_or_else(|| {
        EvechainError::NotFound(format!("wallet {} was not found", current.wallet_id))
    })?;
    if wallet.owner_pubkey != actor_pubkey {
        return Err(EvechainError::Authorization(
            "only the wallet owner may appeal its reputation evidence".to_string(),
        ));
    }
    if current.status != WalletReputationEvidenceStatus::Active || current.appeal.is_some() {
        return Err(EvechainError::Validation(
            "reputation evidence is already corrected or has already been appealed".to_string(),
        ));
    }

    let mut staged = state.clone();
    let before_hash = staged.compute_state_root()?;
    let mut evidence = current.clone();
    evidence.appeal = Some(WalletReputationEvidenceAppeal {
        appellant_pubkey: actor_pubkey.to_string(),
        reason: reason.trim().to_string(),
        evidence_ref: evidence_ref.to_string(),
        evidence_hash: evidence_hash.to_ascii_lowercase(),
        submitted_at_ms: timestamp_ms,
        resolved_at_ms: None,
        upheld: None,
        resolved_by: None,
        resolution_reason: None,
        resolution_ref: None,
        resolution_hash: None,
    });
    staged
        .wallet_reputation_evidence
        .insert(evidence_id.to_string(), evidence.clone());
    let event = append_reputation_event(
        &mut staged,
        &evidence,
        "WALLET_REPUTATION_EVIDENCE_APPEALED",
        actor_pubkey,
        before_hash,
        timestamp_ms,
    )?;
    *state = staged;
    Ok((evidence, event))
}

/// Network governance resolves a submitted appeal with a verifiable
/// resolution reference. An upheld appeal keeps the evidence active; a
/// successful appeal marks it corrected without deleting its audit history.
pub fn apply_resolve_wallet_reputation_evidence_appeal(
    state: &mut NetworkLedgerState,
    request: WalletReputationEvidenceAppealResolutionRequest<'_>,
) -> EResult<(WalletReputationEvidence, LedgerEvent)> {
    let WalletReputationEvidenceAppealResolutionRequest {
        evidence_id,
        upheld,
        reason,
        evidence_ref,
        evidence_hash,
        actor_pubkey,
        timestamp_ms,
    } = request;
    crate::authorization::authorize_core_request(
        state,
        crate::authorization::CoreAuthorizationRequest::NetworkGovernance {
            actor_pubkey,
            timestamp_ms,
        },
    )?;
    validate_attestation(evidence_ref, evidence_hash, "reputation appeal resolution")?;
    if reason.trim().is_empty() || reason.len() > 2_048 {
        return Err(EvechainError::Validation(
            "reputation appeal resolution requires a bounded reason".to_string(),
        ));
    }
    let current = state
        .wallet_reputation_evidence
        .get(evidence_id)
        .ok_or_else(|| {
            EvechainError::NotFound(format!(
                "wallet reputation evidence {evidence_id} was not found"
            ))
        })?;
    let appeal = current.appeal.as_ref().ok_or_else(|| {
        EvechainError::Validation("reputation evidence has no appeal to resolve".to_string())
    })?;
    if appeal.resolved_at_ms.is_some() || current.status != WalletReputationEvidenceStatus::Active {
        return Err(EvechainError::Validation(
            "reputation evidence appeal has already been resolved".to_string(),
        ));
    }

    let mut staged = state.clone();
    let before_hash = staged.compute_state_root()?;
    let mut evidence = current.clone();
    let appeal = evidence.appeal.as_mut().ok_or_else(|| {
        EvechainError::Validation("reputation evidence appeal disappeared".to_string())
    })?;
    appeal.resolved_at_ms = Some(timestamp_ms);
    appeal.upheld = Some(upheld);
    appeal.resolved_by = Some(actor_pubkey.to_string());
    appeal.resolution_reason = Some(reason.trim().to_string());
    appeal.resolution_ref = Some(evidence_ref.to_string());
    appeal.resolution_hash = Some(evidence_hash.to_ascii_lowercase());
    if !upheld {
        evidence.status = WalletReputationEvidenceStatus::Corrected;
    }
    staged
        .wallet_reputation_evidence
        .insert(evidence_id.to_string(), evidence.clone());
    let event = append_reputation_event(
        &mut staged,
        &evidence,
        "WALLET_REPUTATION_EVIDENCE_APPEAL_RESOLVED",
        actor_pubkey,
        before_hash,
        timestamp_ms,
    )?;
    *state = staged;
    Ok((evidence, event))
}

/// Re-executes evidence and appeal transitions from replay pre-state. The
/// regenerated event must match byte-for-byte before its state change commits.
pub fn replay_wallet_reputation_event(
    state: &mut NetworkLedgerState,
    event: &LedgerEvent,
) -> EResult<()> {
    if event.network_id != state.network_id || event.entity_kind != "wallet_reputation_evidence" {
        return Err(EvechainError::ProfileMismatch(
            "wallet reputation evidence event has the wrong network or entity kind".to_string(),
        ));
    }
    let evidence: WalletReputationEvidence =
        serde_json::from_value(event.payload.get("evidence").cloned().ok_or_else(|| {
            EvechainError::Serialization(
                "wallet reputation evidence event is missing its evidence record".to_string(),
            )
        })?)
        .map_err(|error| EvechainError::Serialization(error.to_string()))?;
    if evidence.evidence_id != event.entity_id {
        return Err(EvechainError::Validation(
            "wallet reputation evidence id does not match its event envelope".to_string(),
        ));
    }

    let mut staged = state.clone();
    let (_, generated) = match event.operation.as_str() {
        "WALLET_REPUTATION_EVIDENCE_RECORDED" => {
            if evidence.status != WalletReputationEvidenceStatus::Active
                || evidence.appeal.is_some()
            {
                return Err(EvechainError::Validation(
                    "new reputation evidence must start active and unappealed".to_string(),
                ));
            }
            apply_record_wallet_reputation_evidence(
                &mut staged,
                WalletReputationEvidenceRecordRequest {
                    evidence_id: &evidence.evidence_id,
                    wallet_id: &evidence.wallet_id,
                    kind: evidence.kind,
                    source_event_id: &evidence.source_event_id,
                    evidence_ref: &evidence.evidence_ref,
                    evidence_hash: &evidence.evidence_hash,
                    actor_pubkey: &event.actor_pubkey,
                    timestamp_ms: event.timestamp_ms,
                },
            )?
        }
        "WALLET_REPUTATION_EVIDENCE_APPEALED" => {
            let appeal = evidence.appeal.as_ref().ok_or_else(|| {
                EvechainError::Validation("appeal event is missing appeal details".to_string())
            })?;
            if appeal.appellant_pubkey != event.actor_pubkey
                || appeal.submitted_at_ms != event.timestamp_ms
                || appeal.resolved_at_ms.is_some()
            {
                return Err(EvechainError::Validation(
                    "appeal event does not match its signer or timestamp".to_string(),
                ));
            }
            apply_appeal_wallet_reputation_evidence(
                &mut staged,
                &evidence.evidence_id,
                &appeal.reason,
                &appeal.evidence_ref,
                &appeal.evidence_hash,
                &event.actor_pubkey,
                event.timestamp_ms,
            )?
        }
        "WALLET_REPUTATION_EVIDENCE_APPEAL_RESOLVED" => {
            let appeal = evidence.appeal.as_ref().ok_or_else(|| {
                EvechainError::Validation("appeal resolution is missing appeal details".to_string())
            })?;
            if appeal.resolved_by.as_deref() != Some(event.actor_pubkey.as_str())
                || appeal.resolved_at_ms != Some(event.timestamp_ms)
            {
                return Err(EvechainError::Validation(
                    "appeal resolution does not match its signer or timestamp".to_string(),
                ));
            }
            apply_resolve_wallet_reputation_evidence_appeal(
                &mut staged,
                WalletReputationEvidenceAppealResolutionRequest {
                    evidence_id: &evidence.evidence_id,
                    upheld: appeal.upheld.ok_or_else(|| {
                    EvechainError::Validation(
                        "appeal resolution is missing its outcome".to_string(),
                    )
                })?,
                    reason: appeal.resolution_reason.as_deref().unwrap_or(""),
                    evidence_ref: appeal.resolution_ref.as_deref().unwrap_or(""),
                    evidence_hash: appeal.resolution_hash.as_deref().unwrap_or(""),
                    actor_pubkey: &event.actor_pubkey,
                    timestamp_ms: event.timestamp_ms,
                },
            )?
        }
        other => {
            return Err(EvechainError::Validation(format!(
                "unknown wallet reputation evidence event operation {other}"
            )));
        }
    };
    if generated != *event {
        return Err(EvechainError::Validation(
            "wallet reputation evidence event does not match its deterministic replay".to_string(),
        ));
    }
    *state = staged;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::GenesisConfig;
    use std::collections::{BTreeMap, BTreeSet};

    fn test_state() -> NetworkLedgerState {
        let signer = KeypairMaterial::generate("reputation-governance-signer");
        let genesis = GenesisConfig::for_profile(
            NetworkProfile::Sandbox,
            "reputation-evidence-regression",
            "Reputation Evidence Regression",
            vec![ConsensusSigner {
                signer_id: "signer-1".to_string(),
                node_id: "node-1".to_string(),
                signer_pubkey_hex: signer.public_key_hex.clone(),
                weight: 100,
                active: true,
                joined_epoch: 1,
            }],
        );
        let mut state = NetworkLedgerState::try_new(&genesis).expect("valid genesis");
        state.wallets.insert(
            "wallet-target".to_string(),
            WalletEntity {
                wallet_id: "wallet-target".to_string(),
                name: "Target".to_string(),
                region_id: String::new(),
                space_id: String::new(),
                ghost: false,
                owner_pubkey: "wallet-owner".to_string(),
                authorized_keys: BTreeMap::new(),
                approval_threshold: 1,
                receive_policy: WalletReceivePolicy::Open,
                created_at_ms: 1,
                version: 1,
            },
        );
        state
    }

    fn add_governance(state: &mut NetworkLedgerState, key: &KeypairMaterial) {
        let participant_id = derive_participant_id(&key.public_key_hex);
        let mut scope = ParticipationScope {
            levels: BTreeSet::new(),
            grants: vec![ScopeGrant {
                level: ParticipationLevel::Network,
                target_id: None,
                granted_at_ms: 1,
                grantor_pubkey: key.public_key_hex.clone(),
                expires_at_ms: None,
                authorization_basis: "network_governance".to_string(),
                revoked: false,
            }],
            signer_eligible: false,
        };
        scope.recompute_levels(2);
        state.participants.insert(
            participant_id.clone(),
            ParticipantRecord {
                participant_id,
                public_key_hex: key.public_key_hex.clone(),
                node_id: "governance-node".to_string(),
                node_pubkey_hex: "governance-node-key".to_string(),
                display_name: "governance".to_string(),
                node_kind: NodeKind::FullNode,
                status: ParticipationStatus::Active,
                scope,
                joined_at_ms: 1,
                last_seen_ms: 1,
            },
        );
    }

    fn add_source_event(state: &mut NetworkLedgerState, actor: &str) -> String {
        state.logical_clock += 1;
        let payload =
            serde_json::json!({"wallet_id":"wallet-target","action":"signed-wallet-action"});
        let event = LedgerEvent::build(
            state.events.len() as u64 + 1,
            state.latest_event_hash().into_iter().collect(),
            &state.network_id,
            "wallet",
            "wallet-target",
            "VX_RECORD",
            actor,
            state.logical_clock,
            10,
            payload.clone(),
            "before",
            blake3_hex(&canonical_json_bytes(&payload).unwrap()),
        )
        .unwrap();
        let id = event.event_id.clone();
        state.events.push(event);
        id
    }

    #[test]
    fn empty_evidence_registry_is_omitted_from_state_serialization() {
        let state = test_state();
        let value = serde_json::to_value(&state).expect("state serialization");
        assert!(
            value.get("wallet_reputation_evidence").is_none(),
            "empty reputation evidence must not change historical state-root serialization"
        );
    }

    #[test]
    fn only_governance_can_record_attributed_evidence_and_owner_can_appeal() {
        let mut state = test_state();
        let governance = KeypairMaterial::generate("reputation-governance");
        add_governance(&mut state, &governance);
        let source_id = add_source_event(&mut state, "wallet-owner");

        let mut sybil_wallet = state.wallets.get("wallet-target").unwrap().clone();
        sybil_wallet.wallet_id = "wallet-target-sybil".to_string();
        sybil_wallet.name = "Target alternate wallet".to_string();
        state
            .wallets
            .insert(sybil_wallet.wallet_id.clone(), sybil_wallet);

        let reporter = KeypairMaterial::generate("untrusted-reporter");
        let unrelated_source_id = add_source_event(&mut state, &reporter.public_key_hex);
        assert!(
            apply_record_wallet_reputation_evidence(
                &mut state,
                WalletReputationEvidenceRecordRequest {
                    evidence_id: "evidence-unattributed-source",
                    wallet_id: "wallet-target",
                    kind: WalletReputationEvidenceKind::ConfirmedSpam,
                    source_event_id: &unrelated_source_id,
                    evidence_ref: "evidence://case/unattributed",
                    evidence_hash: &"f".repeat(64),
                    actor_pubkey: &governance.public_key_hex,
                    timestamp_ms: 20,
                },
            )
            .is_err(),
            "a transfer or report signed by an unrelated actor must not be attributed to the recipient"
        );
        assert!(state.wallet_reputation_evidence.is_empty());

        assert!(apply_record_wallet_reputation_evidence(
                &mut state,
                WalletReputationEvidenceRecordRequest {
                    evidence_id: "evidence-1",
                    wallet_id: "wallet-target",
                    kind: WalletReputationEvidenceKind::ConfirmedAbuse,
                    source_event_id: &source_id,
                    evidence_ref: "evidence://case/1",
                    evidence_hash: &"a".repeat(64),
                    actor_pubkey: &reporter.public_key_hex,
                    timestamp_ms: 20,
                },
            )
        .is_err());
        assert!(state.wallet_reputation_evidence.is_empty());

        let before_record = state.clone();
        let (evidence, record_event) = apply_record_wallet_reputation_evidence(
                &mut state,
                WalletReputationEvidenceRecordRequest {
                    evidence_id: "evidence-1",
                    wallet_id: "wallet-target",
                    kind: WalletReputationEvidenceKind::ConfirmedAbuse,
                    source_event_id: &source_id,
                    evidence_ref: "evidence://case/1",
                    evidence_hash: &"a".repeat(64),
                    actor_pubkey: &governance.public_key_hex,
                    timestamp_ms: 20,
                },
            )
        .expect("governance adjudication");
        assert_eq!(evidence.status, WalletReputationEvidenceStatus::Active);
        let mut replayed = before_record;
        replay_wallet_reputation_event(&mut replayed, &record_event)
            .expect("reputation evidence replays deterministically");
        assert_eq!(
            replayed.wallet_reputation_evidence,
            state.wallet_reputation_evidence
        );

        let penalized =
            crate::loans::compute_wallet_auth_ratio_score_confidence(&state, "wallet-target", 20)
                .expect("penalized reputation");
        // The attributed source event predates this snapshot by 10 milliseconds.
        assert_eq!(penalized.0, 8_101);
        assert!(penalized.1 > 0);

        assert!(
            apply_record_wallet_reputation_evidence(
                &mut state,
                WalletReputationEvidenceRecordRequest {
                    evidence_id: "evidence-sybil-duplicate",
                    wallet_id: "wallet-target-sybil",
                    kind: WalletReputationEvidenceKind::ConfirmedAbuse,
                    source_event_id: &source_id,
                    evidence_ref: "evidence://case/sybil",
                    evidence_hash: &"d".repeat(64),
                    actor_pubkey: &governance.public_key_hex,
                    timestamp_ms: 20,
                },
            )
            .is_err(),
            "one owner cannot multiply one source incident across wallet IDs"
        );

        let injection_source_id = add_source_event(&mut state, "wallet-owner");
        apply_record_wallet_reputation_evidence(
                &mut state,
                WalletReputationEvidenceRecordRequest {
                    evidence_id: "evidence-injection",
                    wallet_id: "wallet-target",
                    kind: WalletReputationEvidenceKind::SignedInjectionAttempt,
                    source_event_id: &injection_source_id,
                    evidence_ref: "evidence://injection/1",
                    evidence_hash: &"e".repeat(64),
                    actor_pubkey: &governance.public_key_hex,
                    timestamp_ms: 20,
                },
            )
        .expect("signed injection adjudication");
        let injection_score =
            crate::loans::compute_wallet_auth_ratio_score_confidence(&state, "wallet-target", 20)
                .expect("injection penalty");
        assert_eq!(injection_score.0, 5_100);

        apply_record_wallet_reputation_evidence(
                &mut state,
                WalletReputationEvidenceRecordRequest {
                    evidence_id: "evidence-service",
                    wallet_id: "wallet-target",
                    kind: WalletReputationEvidenceKind::VerifiedServiceDelivery,
                    source_event_id: &source_id,
                    evidence_ref: "evidence://service/1",
                    evidence_hash: &"e".repeat(64),
                    actor_pubkey: &governance.public_key_hex,
                    timestamp_ms: 20,
                },
            )
        .expect("verified service evidence");
        let recovered =
            crate::loans::compute_wallet_auth_ratio_score_confidence(&state, "wallet-target", 20)
                .expect("recovered reputation");
        assert!(recovered.0 > injection_score.0);
        assert!(recovered.0 <= 10_000);

        let before_appeal = state.clone();
        let (appealed, appeal_event) = apply_appeal_wallet_reputation_evidence(
            &mut state,
            "evidence-1",
            "The cited evidence does not identify my wallet",
            "appeal://case/1",
            &"b".repeat(64),
            "wallet-owner",
            20,
        )
        .expect("owner appeal");
        assert!(appealed.appeal.is_some());
        assert_eq!(appealed.status, WalletReputationEvidenceStatus::Active);
        let appealed_score =
            crate::loans::compute_wallet_auth_ratio_score_confidence(&state, "wallet-target", 20)
                .expect("appealed reputation");
        assert_eq!(appealed_score.0, recovered.0);
        let mut replayed_appeal = before_appeal;
        replay_wallet_reputation_event(&mut replayed_appeal, &appeal_event)
            .expect("appeal replays deterministically");

        let before_resolution = state.clone();
        let (corrected, correction_event) = apply_resolve_wallet_reputation_evidence_appeal(
                &mut state,
                WalletReputationEvidenceAppealResolutionRequest {
                    evidence_id: "evidence-1",
                    upheld: false,
                    reason: "Review confirms mistaken attribution",
                    evidence_ref: "resolution://case/1",
                    evidence_hash: &"c".repeat(64),
                    actor_pubkey: &governance.public_key_hex,
                    timestamp_ms: 21,
                },
            )
        .expect("governance correction");
        assert_eq!(corrected.status, WalletReputationEvidenceStatus::Corrected);
        assert_eq!(corrected.appeal.as_ref().unwrap().upheld, Some(false));
        let mut replayed_correction = before_resolution;
        replay_wallet_reputation_event(&mut replayed_correction, &correction_event)
            .expect("correction replays deterministically");

        let corrected_score =
            crate::loans::compute_wallet_auth_ratio_score_confidence(&state, "wallet-target", 21)
                .expect("corrected reputation");
        assert_eq!(corrected_score.0, 7_425);
        let snapshot =
            crate::loans::compute_wallet_reputation_snapshot(&state, "wallet-target", 21)
                .expect("reputation snapshot");
        assert_eq!(snapshot.adjudicated_evidence_count, 3);
        assert_eq!(snapshot.appealed_evidence_count, 1);
        assert_eq!(snapshot.corrected_evidence_count, 1);
        assert!(snapshot.score_bps <= 10_000);
    }

    #[test]
    fn old_source_event_cannot_become_recent_when_governance_adjudicates_it_late() {
        let mut state = test_state();
        let governance = KeypairMaterial::generate("stale-reputation-governance");
        add_governance(&mut state, &governance);
        let source_id = add_source_event(&mut state, "wallet-owner");
        let now_ms = 7_776_000_011;

        apply_record_wallet_reputation_evidence(
                &mut state,
                WalletReputationEvidenceRecordRequest {
                    evidence_id: "stale-evidence",
                    wallet_id: "wallet-target",
                    kind: WalletReputationEvidenceKind::ConfirmedFraud,
                    source_event_id: &source_id,
                    evidence_ref: "evidence://stale/1",
                    evidence_hash: &"a".repeat(64),
                    actor_pubkey: &governance.public_key_hex,
                    timestamp_ms: now_ms,
                },
            )
        .expect("old source can be adjudicated for audit");

        let score = crate::loans::compute_wallet_auth_ratio_score_confidence(
            &state,
            "wallet-target",
            now_ms,
        )
        .expect("stale source reputation");
        assert_eq!(
            score.0, 10_000,
            "adjudication time must not refresh an incident that is outside the 90-day source window"
        );
        assert_eq!(score.1, 0);
    }

    #[test]
    fn reputation_evidence_uses_fixed_weights_for_supported_security_and_recovery_classes() {
        assert_eq!(
            WalletReputationEvidenceKind::ConfirmedFraud.negative_penalty_bps(),
            4_000
        );
        assert_eq!(
            WalletReputationEvidenceKind::ConfirmedFraud.confidence_bps(),
            10_000
        );
        assert_eq!(
            WalletReputationEvidenceKind::ConfirmedSpam.confidence_bps(),
            9_000
        );
        assert_eq!(
            WalletReputationEvidenceKind::MaliciousPayload.negative_penalty_bps(),
            2_500
        );
        assert_eq!(
            WalletReputationEvidenceKind::PolicyBypassAttempt.negative_penalty_bps(),
            3_000
        );
        assert_eq!(
            WalletReputationEvidenceKind::SignedInjectionAttempt.negative_penalty_bps(),
            3_000
        );
        assert_eq!(
            WalletReputationEvidenceKind::SignedInjectionAttempt.confidence_bps(),
            10_000
        );
        assert_eq!(
            WalletReputationEvidenceKind::SuccessfulDisputeResolution.positive_recovery_bps(),
            1_000
        );
        assert_eq!(
            WalletReputationEvidenceKind::VerifiedServiceDelivery.positive_recovery_bps(),
            500
        );
    }
}
