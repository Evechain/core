use crate::state::ApiAppState;
use axum::extract::State;
use axum::Json;
use evechain_core::supply::compute_token_supply_breakdown;
use evechain_types::{LedgerEvent, ProgramSubmission};
use std::collections::{BTreeMap, BTreeSet};

fn value_references_private_id(value: &serde_json::Value, private_ids: &BTreeSet<String>) -> bool {
    match value {
        serde_json::Value::String(value) => private_ids.contains(value),
        serde_json::Value::Array(values) => values
            .iter()
            .any(|value| value_references_private_id(value, private_ids)),
        serde_json::Value::Object(values) => values
            .values()
            .any(|value| value_references_private_id(value, private_ids)),
        _ => false,
    }
}

fn event_is_public(event: &LedgerEvent, private_ids: &BTreeSet<String>) -> bool {
    !private_ids.contains(&event.entity_id)
        && !private_ids.iter().any(|id| {
            event.event_id.contains(&format!("::{id}::"))
                || event.event_id.ends_with(&format!("::{id}"))
        })
        && !value_references_private_id(&event.payload, private_ids)
}

fn public_program_summary(program: &ProgramSubmission) -> serde_json::Value {
    // Source code, resolved imports, arbitrary execution parameters, output
    // strings and certificates are deliberately not part of the public summary.
    serde_json::json!({
        "program_id": program.program_id,
        "file_name": program.file_name,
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

pub async fn explorer_network(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    let state = app.backend.state_snapshot().await;
    let health = app.backend.health_report().await;
    let info = app.backend.network_info().await;
    let status = app.backend.network_status().await;
    let consensus = app.backend.consensus_status().await;
    let peers = app.backend.list_peers_and_nodes().await;
    let (proofs, proofs_error) = match app.backend.verify_ledger_proofs().await {
        Ok(p) => (Some(p), None),
        Err(e) => (None, Some(e.message)),
    };
    let (replay, replay_error) = match app.backend.verify_replay().await {
        Ok(r) => (Some(r), None),
        Err(e) => (None, Some(e.message)),
    };
    let equivocations = app.backend.list_equivocations().await;

    // Public Explorer data is a projection of records whose owning scope is
    // explicitly public. Missing wallets, regions or spaces fail closed.
    let spaces: Vec<_> = state
        .spaces
        .values()
        .filter(|space| space.visibility == evechain_types::Visibility::Public)
        .collect();
    let regions: Vec<_> = state
        .regions
        .values()
        .filter(|region| {
            region.visibility == evechain_types::Visibility::Public
                && state
                    .spaces
                    .get(&region.space_id)
                    .is_some_and(|space| space.visibility == evechain_types::Visibility::Public)
        })
        .collect();
    let wallets: Vec<_> = state
        .wallets
        .values()
        .filter(|wallet| super::wallets::wallet_is_public(&state, wallet))
        .collect();
    let tokens: Vec<_> = state
        .tokens
        .values()
        .filter(|token| super::wallets::token_is_public(&state, token))
        .collect();
    let balances: Vec<_> = state
        .balances
        .values()
        .filter(|balance| {
            state
                .wallets
                .get(&balance.wallet_id)
                .is_some_and(|wallet| super::wallets::wallet_is_public(&state, wallet))
                && state
                    .tokens
                    .get(&balance.token_id)
                    .is_some_and(|token| super::wallets::token_is_public(&state, token))
        })
        .collect();
    let contracts: Vec<_> = state
        .contracts
        .values()
        .filter(|contract| super::wallets::contract_is_public(&state, contract))
        .collect();
    let loans: Vec<_> = state
        .loans
        .values()
        .filter(|loan| super::wallets::loan_is_public(&state, loan))
        .collect();

    let mut private_ids: BTreeSet<String> = BTreeSet::new();
    private_ids.extend(
        state
            .wallets
            .values()
            .filter(|wallet| !super::wallets::wallet_is_public(&state, wallet))
            .map(|wallet| wallet.wallet_id.clone()),
    );
    private_ids.extend(
        state
            .spaces
            .values()
            .filter(|space| space.visibility != evechain_types::Visibility::Public)
            .map(|space| space.space_id.clone()),
    );
    private_ids.extend(
        state
            .regions
            .values()
            .filter(|region| {
                region.visibility != evechain_types::Visibility::Public
                    || !state
                        .spaces
                        .get(&region.space_id)
                        .is_some_and(|space| space.visibility == evechain_types::Visibility::Public)
            })
            .map(|region| region.region_id.clone()),
    );
    private_ids.extend(
        state
            .tokens
            .values()
            .filter(|token| !super::wallets::token_is_public(&state, token))
            .map(|token| token.token_id.clone()),
    );
    private_ids.extend(
        state
            .contracts
            .values()
            .filter(|contract| !super::wallets::contract_is_public(&state, contract))
            .map(|contract| contract.contract_id.clone()),
    );
    private_ids.extend(
        state
            .loans
            .values()
            .filter(|loan| !super::wallets::loan_is_public(&state, loan))
            .map(|loan| loan.loan_id.clone()),
    );
    private_ids.extend(
        state
            .resource_dimensions
            .values()
            .filter(|dimension| {
                !super::wallets::wallet_id_is_public(&state, &dimension.issuer_wallet_id)
            })
            .map(|dimension| dimension.dimension_id.clone()),
    );
    private_ids.extend(
        state
            .stakes
            .values()
            .filter(|stake| !super::wallets::wallet_id_is_public(&state, &stake.wallet_id))
            .map(|stake| stake.stake_id.clone()),
    );
    private_ids.extend(
        state
            .projections
            .values()
            .filter(|projection| {
                !super::wallets::wallet_id_is_public(&state, &projection.wallet_id)
                    || !super::wallets::wallet_id_is_public(&state, &projection.payout_wallet_id)
            })
            .map(|projection| projection.projection_id.clone()),
    );
    private_ids.extend(
        state
            .insurance_pools
            .values()
            .filter(|pool| {
                !super::wallets::wallet_id_is_public(&state, &pool.owner_wallet_id)
                    || pool
                        .provider_contributions
                        .keys()
                        .any(|wallet_id| !super::wallets::wallet_id_is_public(&state, wallet_id))
                    || pool
                        .provider_rewards_accrued
                        .keys()
                        .any(|wallet_id| !super::wallets::wallet_id_is_public(&state, wallet_id))
            })
            .map(|pool| pool.pool_id.clone()),
    );
    private_ids.extend(
        state
            .insurance_coverages
            .values()
            .filter(|coverage| {
                !super::wallets::wallet_id_is_public(&state, &coverage.insured_wallet_id)
                    || state
                        .insurance_pools
                        .get(&coverage.pool_id)
                        .is_some_and(|pool| {
                            !super::wallets::wallet_id_is_public(&state, &pool.owner_wallet_id)
                                || pool.provider_contributions.keys().any(|wallet_id| {
                                    !super::wallets::wallet_id_is_public(&state, wallet_id)
                                })
                                || pool.provider_rewards_accrued.keys().any(|wallet_id| {
                                    !super::wallets::wallet_id_is_public(&state, wallet_id)
                                })
                        })
            })
            .map(|coverage| coverage.coverage_id.clone()),
    );
    private_ids.extend(
        state
            .loan_obligations
            .values()
            .filter(|obligation| {
                !super::wallets::wallet_id_is_public(&state, &obligation.borrower_wallet_id)
                    || obligation
                        .holdings
                        .keys()
                        .any(|wallet_id| !super::wallets::wallet_id_is_public(&state, wallet_id))
            })
            .map(|obligation| obligation.loan_id.clone()),
    );
    private_ids.extend(
        state
            .resource_market_orders
            .values()
            .filter(|order| !super::wallets::wallet_id_is_public(&state, &order.wallet_id))
            .map(|order| order.order_id.clone()),
    );
    private_ids.extend(
        state
            .resource_market_trades
            .values()
            .filter(|trade| {
                !super::wallets::wallet_id_is_public(&state, &trade.buyer_wallet_id)
                    || !super::wallets::wallet_id_is_public(&state, &trade.seller_wallet_id)
            })
            .map(|trade| trade.trade_id.clone()),
    );

    let events: Vec<_> = state
        .events
        .iter()
        .filter(|event| event_is_public(event, &private_ids))
        .collect();
    let event_ids: BTreeSet<_> = events.iter().map(|event| event.event_id.as_str()).collect();
    let certificates: Vec<_> = state
        .certificates
        .values()
        .filter(|certificate| {
            certificate
                .ordered_event_ids
                .iter()
                .all(|event_id| event_ids.contains(event_id.as_str()))
        })
        .collect();

    let programs: Vec<_> = state
        .programs
        .values()
        .map(public_program_summary)
        .collect();

    let mut supply_breakdowns = BTreeMap::new();
    for token in &tokens {
        if let Ok(breakdown) = compute_token_supply_breakdown(&state, &token.token_id) {
            supply_breakdowns.insert(token.token_id.clone(), breakdown);
        }
    }

    let (state_root, state_root_error) = match state.compute_state_root() {
        Ok(root) => (Some(root), None),
        Err(error) => (None, Some(error.to_string())),
    };

    let ghost_spaces: Vec<_> = spaces.iter().filter(|space| space.ghost).collect();
    let ghost_regions: Vec<_> = regions.iter().filter(|region| region.ghost).collect();
    let ghost_wallets: Vec<_> = wallets.iter().filter(|wallet| wallet.ghost).collect();
    let ghost_tokens: Vec<_> = tokens.iter().filter(|token| token.ghost).collect();
    let ghost_entities = serde_json::json!({
        "spaces": ghost_spaces,
        "regions": ghost_regions,
        "wallets": ghost_wallets,
        "tokens": ghost_tokens
    });
    let ghost_assessment = serde_json::json!({
        "network_id": state.network_id,
        "total_ghost_entities": ghost_spaces.len()
            + ghost_regions.len()
            + ghost_wallets.len()
            + ghost_tokens.len(),
        "ghost_spaces": ghost_spaces.iter().map(|space| &space.space_id).collect::<Vec<_>>(),
        "ghost_regions": ghost_regions.iter().map(|region| &region.region_id).collect::<Vec<_>>(),
        "ghost_wallets": ghost_wallets.iter().map(|wallet| &wallet.wallet_id).collect::<Vec<_>>(),
        "ghost_tokens": ghost_tokens.iter().map(|token| &token.token_id).collect::<Vec<_>>()
    });

    Json(serde_json::json!({
        "kernel_version": format!("evechain-node/{}", env!("CARGO_PKG_VERSION")),
        "protocol_version": state.protocol_version,
        "health": health,
        "network_info": info,
        "status": status,
        "consensus": consensus,
        "equivocations": equivocations,
        "peers": peers,
        "participants": state.participants.values().collect::<Vec<_>>(),
        "nodes": state.nodes.values().collect::<Vec<_>>(),
        "proofs": proofs,
        "proofs_error": proofs_error,
        "replay": replay,
        "replay_error": replay_error,
        "storage_engine": "evechain-wal-json",
        "drain_policy": state.drain_policy,
        "spaces": spaces,
        "regions": regions,
        "wallets": wallets,
        "tokens": tokens,
        "balances": balances,
        "supply_breakdowns": supply_breakdowns,
        "contracts": contracts,
        "loans": loans,
        "programs": programs,
        "ghost_entities": ghost_entities,
        "ghost_assessment": ghost_assessment,
        "events": events,
        "event_history_root": state.event_history_root,
        "certificates": certificates,
        "state_root": state_root,
        "state_root_error": state_root_error,
        "replay_hash": state.compute_replay_hash(),
    }))
}
