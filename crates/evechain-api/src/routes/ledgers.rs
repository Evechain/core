use crate::errors::{ApiError, ApiResult};
use crate::state::{ApiAppState, LedgerEventPage};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;

#[derive(Debug, Clone, Copy, Default, serde::Deserialize)]
pub struct EventListQuery {
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

fn json_references_private_id(
    value: &serde_json::Value,
    private_ids: &std::collections::BTreeSet<String>,
) -> bool {
    match value {
        serde_json::Value::String(text) => private_ids.contains(text),
        serde_json::Value::Array(values) => values
            .iter()
            .any(|value| json_references_private_id(value, private_ids)),
        serde_json::Value::Object(values) => values
            .values()
            .any(|value| json_references_private_id(value, private_ids)),
        _ => false,
    }
}

fn public_ledger_events(
    state: &evechain_core::state::NetworkLedgerState,
) -> Vec<evechain_types::LedgerEvent> {
    let mut private_ids = std::collections::BTreeSet::new();
    private_ids.extend(
        state
            .wallets
            .values()
            .filter(|wallet| !super::wallets::wallet_is_public(state, wallet))
            .map(|wallet| wallet.wallet_id.clone()),
    );
    private_ids.extend(
        state
            .tokens
            .values()
            .filter(|token| !super::wallets::token_is_public(state, token))
            .map(|token| token.token_id.clone()),
    );
    private_ids.extend(
        state
            .contracts
            .values()
            .filter(|contract| !super::wallets::contract_is_public(state, contract))
            .map(|contract| contract.contract_id.clone()),
    );
    private_ids.extend(
        state
            .loans
            .values()
            .filter(|loan| !super::wallets::loan_is_public(state, loan))
            .map(|loan| loan.loan_id.clone()),
    );
    private_ids.extend(
        state
            .resource_dimensions
            .values()
            .filter(|dimension| {
                !super::wallets::wallet_id_is_public(state, &dimension.issuer_wallet_id)
            })
            .map(|dimension| dimension.dimension_id.clone()),
    );
    state
        .events
        .iter()
        .filter(|event| {
            !private_ids.contains(&event.entity_id)
                && !private_ids.iter().any(|id| {
                    event.event_id.contains(&format!("::{id}::"))
                        || event.event_id.ends_with(&format!("::{id}"))
                })
                && !json_references_private_id(&event.payload, &private_ids)
        })
        .cloned()
        .collect()
}

const DEFAULT_EVENT_PAGE_SIZE: usize = 100;
const MAX_EVENT_PAGE_SIZE: usize = 1_000;

#[cfg(test)]
mod public_event_visibility_tests {
    use super::*;
    use evechain_core::state::NetworkLedgerState;
    use evechain_types::{
        GenesisConfig, NetworkProfile, RegionEntity, SpaceEntity, Visibility, WalletEntity,
        WalletReceivePolicy,
    };
    use std::collections::BTreeMap;

    fn insert_wallet_scope(
        state: &mut NetworkLedgerState,
        wallet_id: &str,
        visibility: Visibility,
    ) {
        let space_id = format!("space-{wallet_id}");
        let region_id = format!("region-{wallet_id}");
        state.spaces.insert(
            space_id.clone(),
            SpaceEntity {
                space_id: space_id.clone(),
                name: space_id.clone(),
                visibility,
                ghost: false,
                owner_pubkey: "owner".to_string(),
                created_at_ms: 1,
                version: 1,
                metadata: BTreeMap::new(),
            },
        );
        state.regions.insert(
            region_id.clone(),
            RegionEntity {
                region_id: region_id.clone(),
                space_id: space_id.clone(),
                name: region_id.clone(),
                prefix: None,
                title: None,
                visibility,
                section: 1,
                ghost: false,
                auth_ratio_bps: 0,
                creator_pubkey: "owner".to_string(),
                created_at_ms: 1,
                version: 1,
                metadata: BTreeMap::new(),
            },
        );
        state.wallets.insert(
            wallet_id.to_string(),
            WalletEntity {
                wallet_id: wallet_id.to_string(),
                name: wallet_id.to_string(),
                region_id,
                space_id,
                ghost: false,
                owner_pubkey: "owner".to_string(),
                authorized_keys: BTreeMap::new(),
                approval_threshold: 1,
                receive_policy: WalletReceivePolicy::Open,
                created_at_ms: 1,
                version: 1,
            },
        );
    }

    #[test]
    fn public_event_pages_do_not_disclose_private_wallet_event_payloads() {
        let genesis = GenesisConfig::for_profile(
            NetworkProfile::Sandbox,
            "public-event-test",
            "Public Event Test",
            Vec::new(),
        );
        let mut state = NetworkLedgerState::try_new(&genesis).unwrap();
        insert_wallet_scope(&mut state, "private-wallet", Visibility::Private);
        insert_wallet_scope(&mut state, "public-wallet", Visibility::Public);

        state.events.push(
            evechain_types::LedgerEvent::build(
                1,
                Vec::new(),
                state.network_id.clone(),
                "wallet",
                "private-wallet",
                "WALLET_TRANSFER",
                "actor",
                1,
                1,
                serde_json::json!({"from_wallet_id":"private-wallet","amount":123}),
                "before",
                "after",
            )
            .unwrap(),
        );
        state.events.push(
            evechain_types::LedgerEvent::build(
                2,
                Vec::new(),
                state.network_id.clone(),
                "wallet",
                "public-wallet",
                "WALLET_TRANSFER",
                "actor",
                2,
                2,
                serde_json::json!({"from_wallet_id":"public-wallet","amount":456}),
                "before",
                "after",
            )
            .unwrap(),
        );

        let visible = public_ledger_events(&state);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].entity_id, "public-wallet");
        assert_eq!(visible[0].payload["amount"], 456);
    }
}

/// Returns a bounded page of the append-only ledger event history.
/// Use ?limit=100&offset=0 and advance offset by next_offset.
pub async fn list_events(
    State(app): State<ApiAppState>,
    Query(query): Query<EventListQuery>,
) -> Result<Json<LedgerEventPage>, ApiError> {
    let limit = query.limit.unwrap_or(DEFAULT_EVENT_PAGE_SIZE);
    let offset = query.offset.unwrap_or(0);
    if limit == 0 || limit > MAX_EVENT_PAGE_SIZE {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "INVALID_EVENT_PAGE_SIZE",
            format!("limit must be between 1 and {MAX_EVENT_PAGE_SIZE}"),
        ));
    }

    let state = app.backend.state_snapshot().await;
    let events = public_ledger_events(&state);
    let total = events.len();
    let page_events: Vec<_> = events.into_iter().skip(offset).take(limit).collect();
    let count = page_events.len();
    let next_offset = offset.checked_add(count).filter(|next| *next < total);
    let page = LedgerEventPage {
        network_id: state.network_id,
        height: state.height,
        count,
        total,
        offset,
        limit,
        has_more: next_offset.is_some(),
        next_offset,
        event_history_root: state.event_history_root,
        events: page_events,
    };
    Ok(Json(page))
}

pub async fn ledger_proofs(State(app): State<ApiAppState>) -> ApiResult<Json<serde_json::Value>> {
    let report = app.backend.verify_ledger_proofs().await?;
    serde_json::to_value(report).map(Json).map_err(|e| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "SERIALIZATION_ERROR",
            e.to_string(),
        )
    })
}

pub async fn verify_replay(State(app): State<ApiAppState>) -> ApiResult<Json<serde_json::Value>> {
    let report = app.backend.verify_replay().await?;
    serde_json::to_value(report).map(Json).map_err(|e| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "SERIALIZATION_ERROR",
            e.to_string(),
        )
    })
}
