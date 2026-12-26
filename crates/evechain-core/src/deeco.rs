use crate::state::NetworkLedgerState;
use crate::token::apply_transfer_token;
use evechain_types::*;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU128;

const PRICE_OBSERVATION_WINDOW_MS: u64 = 90 * 24 * 60 * 60 * 1_000;
const MAX_PRICE_REPORTERS_PER_TOKEN: usize = 128;
const MAX_PRODUCTION_RECORDS: usize = 100_000;
const MAX_TRADE_RECORDS: usize = 100_000;

pub struct CreateDeEcoEconomyParams<'a> {
    pub economy_id: &'a str,
    pub name: &'a str,
    pub space_id: &'a str,
    pub region_id: Option<&'a str>,
    pub base_token_id: &'a str,
    pub treasury_wallet_id: &'a str,
    pub reserve_wallet_id: &'a str,
    pub policy: DeEcoPolicy,
    pub cpi_basket: Vec<DeEcoBasketItem>,
    pub ppi_basket: Vec<DeEcoBasketItem>,
    pub actor_pubkey: &'a str,
    pub timestamp_ms: u64,
}

pub struct RecordDeEcoPriceObservationParams<'a> {
    pub economy_id: &'a str,
    pub token_id: &'a str,
    pub consumer_price: u128,
    pub producer_price: u128,
    pub observer_wallet_id: &'a str,
    pub actor_pubkey: &'a str,
    pub timestamp_ms: u64,
}

pub struct RecordDeEcoProductionParams<'a> {
    pub economy_id: &'a str,
    pub activity_id: &'a str,
    pub sector: &'a str,
    pub output_token_id: &'a str,
    pub output_quantity: u128,
    pub gross_output_value: u128,
    pub intermediate_input_value: u128,
    pub producer_wallet_id: &'a str,
    pub actor_pubkey: &'a str,
    pub timestamp_ms: u64,
}

pub struct DeEcoTradeParams<'a> {
    pub economy_id: &'a str,
    pub trade_id: &'a str,
    pub commodity_token_id: &'a str,
    pub seller_wallet_id: &'a str,
    pub buyer_wallet_id: &'a str,
    pub quantity: u128,
    pub unit_price: u128,
    pub counterparty_economy_id: Option<&'a str>,
    pub cosignatures: &'a [(String, String)],
    pub actor_pubkey: &'a str,
    pub timestamp_ms: u64,
}

fn checked_add(a: u128, b: u128, label: &str) -> EResult<u128> {
    a.checked_add(b)
        .ok_or_else(|| EvechainError::Validation(format!("{label} overflow")))
}

fn checked_mul(a: u128, b: u128, label: &str) -> EResult<u128> {
    a.checked_mul(b)
        .ok_or_else(|| EvechainError::Validation(format!("{label} overflow")))
}

fn ceil_bps(value: u128, bps: u16) -> EResult<u128> {
    if bps == 0 || value == 0 {
        return Ok(0);
    }
    let numerator = checked_mul(value, bps as u128, "basis-point calculation")?;
    Ok(numerator / 10_000 + u128::from(numerator % 10_000 != 0))
}

fn append_deeco_event(
    state: &mut NetworkLedgerState,
    economy_id: &str,
    operation: &str,
    actor_pubkey: &str,
    timestamp_ms: u64,
    payload: serde_json::Value,
) -> EResult<LedgerEvent> {
    state.logical_clock = state
        .logical_clock
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("logical_clock overflow".to_string()))?;
    let sequence = (state.events.len() as u64)
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("event sequence overflow".to_string()))?;
    let parents = state.latest_event_hash().into_iter().collect();
    let after_hash = blake3_hex(&canonical_json_bytes(&payload)?);
    let event = LedgerEvent::build(
        sequence,
        parents,
        &state.network_id,
        "deeco_economy",
        economy_id,
        operation,
        actor_pubkey,
        state.logical_clock,
        timestamp_ms,
        payload,
        "",
        after_hash,
    )?;
    state.events.push(event.clone());
    Ok(event)
}

fn validate_basket(
    state: &NetworkLedgerState,
    basket: &[DeEcoBasketItem],
    label: &str,
) -> EResult<()> {
    if basket.is_empty() {
        return Err(EvechainError::Validation(format!(
            "{label} basket cannot be empty"
        )));
    }
    let mut total_weight = 0u32;
    let mut seen = BTreeSet::new();
    for item in basket {
        if item.token_id.trim().is_empty() || item.base_price == 0 || item.weight_bps == 0 {
            return Err(EvechainError::Validation(format!(
                "{label} basket items require a token, positive base price and positive weight"
            )));
        }
        if !seen.insert(item.token_id.as_str()) {
            return Err(EvechainError::Validation(format!(
                "{label} basket contains duplicate token {}",
                item.token_id
            )));
        }
        if !state.tokens.contains_key(&item.token_id) {
            return Err(EvechainError::NotFound(format!(
                "basket token {} not found",
                item.token_id
            )));
        }
        total_weight = total_weight
            .checked_add(item.weight_bps as u32)
            .ok_or_else(|| EvechainError::Validation(format!("{label} basket weight overflow")))?;
    }
    if total_weight != 10_000 {
        return Err(EvechainError::Validation(format!(
            "{label} basket weights must sum to 10000 bps; found {total_weight}"
        )));
    }
    Ok(())
}

fn economy_wallet<'a>(
    state: &'a NetworkLedgerState,
    wallet_id: &str,
    economy: &DeEcoEconomy,
) -> EResult<&'a WalletEntity> {
    let wallet = state
        .wallets
        .get(wallet_id)
        .ok_or_else(|| EvechainError::NotFound(format!("wallet {wallet_id} not found")))?;
    if wallet.space_id != economy.space_id {
        return Err(EvechainError::Authorization(format!(
            "wallet {wallet_id} is outside Evechain economy {}",
            economy.economy_id
        )));
    }
    if let Some(region_id) = &economy.region_id {
        if wallet.region_id != *region_id {
            return Err(EvechainError::Authorization(format!(
                "wallet {wallet_id} is outside the economy's designated Region {region_id}"
            )));
        }
    }
    Ok(wallet)
}

fn verify_wallet_economic_permission(
    state: &NetworkLedgerState,
    wallet_id: &str,
    actor_pubkey: &str,
    token_id: &str,
    amount: Option<u128>,
    timestamp_ms: u64,
) -> EResult<()> {
    let wallet = state
        .wallets
        .get(wallet_id)
        .ok_or_else(|| EvechainError::NotFound(format!("wallet {wallet_id} not found")))?;
    wallet.verify_permission(
        actor_pubkey,
        WalletPermission::ContractInteract,
        Some(token_id),
        amount,
        timestamp_ms,
    )
}

pub fn apply_create_deeco_economy(
    state: &mut NetworkLedgerState,
    params: CreateDeEcoEconomyParams<'_>,
) -> EResult<(DeEcoEconomy, LedgerEvent)> {
    let CreateDeEcoEconomyParams {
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
        actor_pubkey,
        timestamp_ms,
    } = params;
    let economy_id = economy_id.trim();
    let name = name.trim();
    if economy_id.is_empty() || name.is_empty() {
        return Err(EvechainError::Validation(
            "DeEco economy_id and name are required".to_string(),
        ));
    }
    if state.deeco_economies.contains_key(economy_id) {
        return Err(EvechainError::AlreadyExists(format!(
            "DeEco economy {economy_id} already exists"
        )));
    }
    policy.validate().map_err(EvechainError::Validation)?;
    let space = state
        .spaces
        .get(space_id)
        .ok_or_else(|| EvechainError::NotFound(format!("Space {space_id} not found")))?;
    if space.owner_pubkey != actor_pubkey {
        return Err(EvechainError::Authorization(
            "only the owning Space principal may create its DeEco economy".to_string(),
        ));
    }
    if let Some(rid) = region_id {
        let region = state
            .regions
            .get(rid)
            .ok_or_else(|| EvechainError::NotFound(format!("Region {rid} not found")))?;
        if region.space_id != space_id {
            return Err(EvechainError::Hierarchy(
                "DeEco Region must belong to the selected Space".to_string(),
            ));
        }
    }
    let base_token = state.tokens.get(base_token_id).ok_or_else(|| {
        EvechainError::NotFound(format!("base currency token {base_token_id} not found"))
    })?;
    if base_token.total_supply == 0 {
        return Err(EvechainError::Validation(
            "DeEco base currency must have a non-zero issued supply".to_string(),
        ));
    }
    if treasury_wallet_id == reserve_wallet_id {
        return Err(EvechainError::Validation(
            "DeEco treasury and monetary reserve must be separate wallets".to_string(),
        ));
    }
    for wallet_id in [treasury_wallet_id, reserve_wallet_id] {
        let wallet = state.wallets.get(wallet_id).ok_or_else(|| {
            EvechainError::NotFound(format!("DeEco wallet {wallet_id} not found"))
        })?;
        if wallet.space_id != space_id {
            return Err(EvechainError::Hierarchy(format!(
                "DeEco wallet {wallet_id} must belong to Space {space_id}"
            )));
        }
    }
    validate_basket(state, &cpi_basket, "CPI")?;
    validate_basket(state, &ppi_basket, "PPI")?;

    let economy = DeEcoEconomy {
        schema_version: DEECO_SCHEMA_VERSION,
        economy_id: economy_id.to_string(),
        name: name.to_string(),
        space_id: space_id.to_string(),
        region_id: region_id.map(str::to_string),
        base_token_id: base_token_id.to_string(),
        treasury_wallet_id: treasury_wallet_id.to_string(),
        reserve_wallet_id: reserve_wallet_id.to_string(),
        owner_pubkey: actor_pubkey.to_string(),
        policy,
        cpi_basket,
        ppi_basket,
        price_observations: BTreeMap::new(),
        production: Vec::new(),
        trades: Vec::new(),
        markets: BTreeMap::new(),
        created_at_ms: timestamp_ms,
        updated_at_ms: timestamp_ms,
        version: 1,
    };
    state
        .deeco_economies
        .insert(economy_id.to_string(), economy.clone());
    let event = append_deeco_event(
        state,
        economy_id,
        "DEECO_ECONOMY_CREATE",
        actor_pubkey,
        timestamp_ms,
        serde_json::to_value(&economy)
            .map_err(|error| EvechainError::Serialization(error.to_string()))?,
    )?;
    Ok((economy, event))
}

pub fn apply_record_deeco_price_observation(
    state: &mut NetworkLedgerState,
    params: RecordDeEcoPriceObservationParams<'_>,
) -> EResult<(DeEcoPriceObservation, LedgerEvent)> {
    let RecordDeEcoPriceObservationParams {
        economy_id,
        token_id,
        consumer_price,
        producer_price,
        observer_wallet_id,
        actor_pubkey,
        timestamp_ms,
    } = params;
    if consumer_price == 0 || producer_price == 0 {
        return Err(EvechainError::Validation(
            "consumer and producer prices must be positive".to_string(),
        ));
    }
    let mut economy = state
        .deeco_economies
        .get(economy_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("DeEco economy {economy_id}")))?;
    if !economy
        .cpi_basket
        .iter()
        .any(|item| item.token_id == token_id)
        && !economy
            .ppi_basket
            .iter()
            .any(|item| item.token_id == token_id)
    {
        return Err(EvechainError::Validation(format!(
            "token {token_id} is not included in this economy's CPI or PPI baskets"
        )));
    }
    economy_wallet(state, observer_wallet_id, &economy)?;
    verify_wallet_economic_permission(
        state,
        observer_wallet_id,
        actor_pubkey,
        token_id,
        None,
        timestamp_ms,
    )?;
    let observation = DeEcoPriceObservation {
        token_id: token_id.to_string(),
        consumer_price,
        producer_price,
        reporter_pubkey: actor_pubkey.to_string(),
        observer_wallet_id: observer_wallet_id.to_string(),
        observed_at_ms: timestamp_ms,
    };
    let observations = economy
        .price_observations
        .entry(token_id.to_string())
        .or_default();
    if let Some(existing) = observations
        .iter_mut()
        .find(|item| item.reporter_pubkey == actor_pubkey)
    {
        if timestamp_ms <= existing.observed_at_ms {
            return Err(EvechainError::ReplayRejected(
                "price observer timestamp must advance monotonically".to_string(),
            ));
        }
        *existing = observation.clone();
    } else {
        if observations.len() >= MAX_PRICE_REPORTERS_PER_TOKEN {
            return Err(EvechainError::Validation(format!(
                "price reporter limit reached for token {token_id}"
            )));
        }
        observations.push(observation.clone());
    }
    observations.sort_by(|a, b| {
        a.reporter_pubkey
            .cmp(&b.reporter_pubkey)
            .then(a.observed_at_ms.cmp(&b.observed_at_ms))
    });
    economy.updated_at_ms = timestamp_ms;
    economy.version = economy
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("DeEco version overflow".to_string()))?;
    state
        .deeco_economies
        .insert(economy_id.to_string(), economy);
    let event = append_deeco_event(
        state,
        economy_id,
        "DEECO_PRICE_OBSERVATION",
        actor_pubkey,
        timestamp_ms,
        serde_json::to_value(&observation)
            .map_err(|error| EvechainError::Serialization(error.to_string()))?,
    )?;
    Ok((observation, event))
}

pub fn apply_record_deeco_production(
    state: &mut NetworkLedgerState,
    params: RecordDeEcoProductionParams<'_>,
) -> EResult<(DeEcoProductionRecord, LedgerEvent)> {
    let RecordDeEcoProductionParams {
        economy_id,
        activity_id,
        sector,
        output_token_id,
        output_quantity,
        gross_output_value,
        intermediate_input_value,
        producer_wallet_id,
        actor_pubkey,
        timestamp_ms,
    } = params;
    if activity_id.trim().is_empty() || sector.trim().is_empty() {
        return Err(EvechainError::Validation(
            "production activity_id and sector are required".to_string(),
        ));
    }
    if output_quantity == 0 || gross_output_value == 0 {
        return Err(EvechainError::Validation(
            "production quantity and gross output value must be positive".to_string(),
        ));
    }
    if intermediate_input_value >= gross_output_value {
        return Err(EvechainError::Validation(
            "intermediate inputs must be less than gross output; value added must be positive"
                .to_string(),
        ));
    }
    if !state.tokens.contains_key(output_token_id) {
        return Err(EvechainError::NotFound(format!(
            "output token {output_token_id} not found"
        )));
    }
    let mut economy = state
        .deeco_economies
        .get(economy_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("DeEco economy {economy_id}")))?;
    if economy
        .production
        .iter()
        .any(|item| item.activity_id == activity_id)
    {
        return Err(EvechainError::AlreadyExists(format!(
            "production activity {activity_id} already exists"
        )));
    }
    if economy.production.len() >= MAX_PRODUCTION_RECORDS {
        return Err(EvechainError::Validation(
            "DeEco production record limit reached".to_string(),
        ));
    }
    economy_wallet(state, producer_wallet_id, &economy)?;
    verify_wallet_economic_permission(
        state,
        producer_wallet_id,
        actor_pubkey,
        output_token_id,
        Some(output_quantity),
        timestamp_ms,
    )?;
    let record = DeEcoProductionRecord {
        activity_id: activity_id.to_string(),
        sector: sector.trim().to_string(),
        output_token_id: output_token_id.to_string(),
        output_quantity,
        gross_output_value,
        intermediate_input_value,
        value_added: gross_output_value - intermediate_input_value,
        producer_wallet_id: producer_wallet_id.to_string(),
        reported_by: actor_pubkey.to_string(),
        recorded_at_ms: timestamp_ms,
    };
    economy.production.push(record.clone());
    economy.updated_at_ms = timestamp_ms;
    economy.version = economy
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("DeEco version overflow".to_string()))?;
    state
        .deeco_economies
        .insert(economy_id.to_string(), economy);
    let event = append_deeco_event(
        state,
        economy_id,
        "DEECO_PRODUCTION_RECORDED",
        actor_pubkey,
        timestamp_ms,
        serde_json::to_value(&record)
            .map_err(|error| EvechainError::Serialization(error.to_string()))?,
    )?;
    Ok((record, event))
}

pub fn apply_deeco_trade(
    state: &mut NetworkLedgerState,
    params: DeEcoTradeParams<'_>,
) -> EResult<(DeEcoTradeRecord, Vec<LedgerEvent>)> {
    let mut staged = state.clone();
    let result = apply_deeco_trade_inner(&mut staged, params)?;
    *state = staged;
    Ok(result)
}

fn apply_deeco_trade_inner(
    state: &mut NetworkLedgerState,
    params: DeEcoTradeParams<'_>,
) -> EResult<(DeEcoTradeRecord, Vec<LedgerEvent>)> {
    let DeEcoTradeParams {
        economy_id,
        trade_id,
        commodity_token_id,
        seller_wallet_id,
        buyer_wallet_id,
        quantity,
        unit_price,
        counterparty_economy_id,
        cosignatures,
        actor_pubkey,
        timestamp_ms,
    } = params;
    if trade_id.trim().is_empty() || quantity == 0 || unit_price == 0 {
        return Err(EvechainError::Validation(
            "trade_id, quantity and unit_price must be positive".to_string(),
        ));
    }
    let mut economy = state
        .deeco_economies
        .get(economy_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("DeEco economy {economy_id}")))?;
    if economy
        .trades
        .iter()
        .any(|trade| trade.trade_id == trade_id)
    {
        return Err(EvechainError::AlreadyExists(format!(
            "trade {trade_id} already settled"
        )));
    }
    if economy.trades.len() >= MAX_TRADE_RECORDS {
        return Err(EvechainError::Validation(
            "DeEco trade record limit reached".to_string(),
        ));
    }
    if commodity_token_id == economy.base_token_id {
        return Err(EvechainError::Validation(
            "trade commodity token and base currency token must be different".to_string(),
        ));
    }
    if economy
        .policy
        .blocked_token_ids
        .contains(commodity_token_id)
    {
        return Err(EvechainError::Authorization(format!(
            "commodity token {commodity_token_id} is restricted by DeEco policy"
        )));
    }
    let gross_value = checked_mul(quantity, unit_price, "trade gross value")?;
    if economy
        .policy
        .maximum_trade_value
        .is_some_and(|limit| gross_value > limit)
    {
        return Err(EvechainError::Validation(
            "trade exceeds the economy's maximum_trade_value policy".to_string(),
        ));
    }
    let seller = state.wallets.get(seller_wallet_id).ok_or_else(|| {
        EvechainError::NotFound(format!("seller wallet {seller_wallet_id} not found"))
    })?;
    let buyer = state.wallets.get(buyer_wallet_id).ok_or_else(|| {
        EvechainError::NotFound(format!("buyer wallet {buyer_wallet_id} not found"))
    })?;
    if seller_wallet_id == buyer_wallet_id {
        return Err(EvechainError::Validation(
            "seller and buyer wallets must be different".to_string(),
        ));
    }
    let seller_inside = seller.space_id == economy.space_id
        && economy
            .region_id
            .as_ref()
            .is_none_or(|rid| seller.region_id == *rid);
    let buyer_inside = buyer.space_id == economy.space_id
        && economy
            .region_id
            .as_ref()
            .is_none_or(|rid| buyer.region_id == *rid);
    if !seller_inside && !buyer_inside {
        return Err(EvechainError::Authorization(
            "at least one trade party must belong to the DeEco economy".to_string(),
        ));
    }
    let direction = match (seller_inside, buyer_inside) {
        (true, true) => DeEcoTradeDirection::Domestic,
        (true, false) => DeEcoTradeDirection::Export,
        (false, true) => DeEcoTradeDirection::Import,
        (false, false) => unreachable!(),
    };
    match direction {
        DeEcoTradeDirection::Import if !economy.policy.allow_imports => {
            return Err(EvechainError::Authorization(
                "imports are disabled by DeEco policy".to_string(),
            ));
        }
        DeEcoTradeDirection::Export if !economy.policy.allow_exports => {
            return Err(EvechainError::Authorization(
                "exports are disabled by DeEco policy".to_string(),
            ));
        }
        _ => {}
    }
    if let Some(partner_id) = counterparty_economy_id {
        if economy
            .policy
            .blocked_counterparty_economies
            .contains(partner_id)
        {
            return Err(EvechainError::Authorization(format!(
                "counterparty economy {partner_id} is restricted by DeEco policy"
            )));
        }
        let partner = state.deeco_economies.get(partner_id).ok_or_else(|| {
            EvechainError::NotFound(format!("counterparty DeEco economy {partner_id} not found"))
        })?;
        let external_space = if seller_inside {
            &buyer.space_id
        } else {
            &seller.space_id
        };
        if partner.space_id != *external_space || partner.economy_id == economy.economy_id {
            return Err(EvechainError::Hierarchy(
                "counterparty economy does not match the external trade wallet's Space".to_string(),
            ));
        }
    }
    let tariff_bps = match direction {
        DeEcoTradeDirection::Import => economy.policy.import_tariff_bps,
        DeEcoTradeDirection::Export => economy.policy.export_levy_bps,
        DeEcoTradeDirection::Domestic => 0,
    };
    let tariff = ceil_bps(gross_value, tariff_bps)?;
    if tariff > 0
        && (direction == DeEcoTradeDirection::Import
            && buyer_wallet_id == economy.treasury_wallet_id
            || direction == DeEcoTradeDirection::Export
                && seller_wallet_id == economy.treasury_wallet_id)
    {
        return Err(EvechainError::Validation(
            "trade tariff payer cannot be the economy treasury".to_string(),
        ));
    }
    let mut events = Vec::new();
    let (_, _, _, goods_event) = apply_transfer_token(
        state,
        commodity_token_id,
        seller_wallet_id,
        buyer_wallet_id,
        quantity,
        cosignatures,
        actor_pubkey,
        timestamp_ms,
    )?;
    events.push(goods_event);
    let (_, _, _, payment_event) = apply_transfer_token(
        state,
        &economy.base_token_id,
        buyer_wallet_id,
        seller_wallet_id,
        gross_value,
        &[],
        actor_pubkey,
        timestamp_ms,
    )?;
    events.push(payment_event);
    if tariff > 0 {
        let payer_wallet = if direction == DeEcoTradeDirection::Import {
            buyer_wallet_id
        } else {
            seller_wallet_id
        };
        let (_, _, _, tariff_event) = apply_transfer_token(
            state,
            &economy.base_token_id,
            payer_wallet,
            &economy.treasury_wallet_id,
            tariff,
            &[],
            actor_pubkey,
            timestamp_ms,
        )?;
        events.push(tariff_event);
    }
    let record = DeEcoTradeRecord {
        trade_id: trade_id.to_string(),
        commodity_token_id: commodity_token_id.to_string(),
        currency_token_id: economy.base_token_id.clone(),
        seller_wallet_id: seller_wallet_id.to_string(),
        buyer_wallet_id: buyer_wallet_id.to_string(),
        counterparty_economy_id: counterparty_economy_id.map(str::to_string),
        direction,
        quantity,
        unit_price,
        gross_value,
        tariff_or_levy: tariff,
        recorded_at_ms: timestamp_ms,
    };
    economy.trades.push(record.clone());
    economy.updated_at_ms = timestamp_ms;
    economy.version = economy
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("DeEco version overflow".to_string()))?;
    state
        .deeco_economies
        .insert(economy_id.to_string(), economy);
    let event = append_deeco_event(
        state,
        economy_id,
        "DEECO_TRADE_SETTLED",
        actor_pubkey,
        timestamp_ms,
        serde_json::to_value(&record)
            .map_err(|error| EvechainError::Serialization(error.to_string()))?,
    )?;
    events.push(event);
    Ok((record, events))
}

fn economy_local_money_supply(
    state: &NetworkLedgerState,
    economy: &DeEcoEconomy,
) -> EResult<(u128, u128)> {
    let mut circulating = 0u128;
    for wallet in state.wallets.values().filter(|w| {
        w.space_id == economy.space_id
            && w.wallet_id != economy.reserve_wallet_id
            && economy
                .region_id
                .as_ref()
                .is_none_or(|rid| w.region_id == *rid)
    }) {
        if let Some(balance) = state.get_balance(&economy.base_token_id, &wallet.wallet_id) {
            circulating = checked_add(circulating, balance.vector.token, "local money supply")?;
        }
    }
    let reserve = state
        .get_balance(&economy.base_token_id, &economy.reserve_wallet_id)
        .map(|balance| balance.vector.token)
        .unwrap_or(0);
    Ok((circulating, reserve))
}

pub fn apply_deeco_open_market(
    state: &mut NetworkLedgerState,
    economy_id: &str,
    action: &str,
    wallet_id: &str,
    amount: u128,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<Vec<LedgerEvent>> {
    let mut staged = state.clone();
    let events = apply_deeco_open_market_inner(
        &mut staged,
        economy_id,
        action,
        wallet_id,
        amount,
        actor_pubkey,
        timestamp_ms,
    )?;
    *state = staged;
    Ok(events)
}

fn apply_deeco_open_market_inner(
    state: &mut NetworkLedgerState,
    economy_id: &str,
    action: &str,
    wallet_id: &str,
    amount: u128,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<Vec<LedgerEvent>> {
    if amount == 0 {
        return Err(EvechainError::Validation(
            "open-market amount must be positive".to_string(),
        ));
    }
    let economy = state
        .deeco_economies
        .get(economy_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("DeEco economy {economy_id}")))?;
    if wallet_id == economy.reserve_wallet_id {
        return Err(EvechainError::Validation(
            "open-market counterparty wallet must differ from the reserve wallet".to_string(),
        ));
    }
    economy_wallet(state, wallet_id, &economy)?;
    let normalized = action.trim().to_ascii_uppercase();
    let (from_wallet, to_wallet) = match normalized.as_str() {
        "INJECT" | "BUY" => {
            let (circulating, reserve) = economy_local_money_supply(state, &economy)?;
            let total = checked_add(circulating, reserve, "local money supply")?;
            let reserve_after = reserve.checked_sub(amount).ok_or_else(|| {
                EvechainError::InsufficientBalance(
                    "DeEco reserve has insufficient funds".to_string(),
                )
            })?;
            let floor = checked_mul(
                total,
                economy.policy.minimum_reserve_ratio_bps as u128,
                "reserve floor",
            )? / 10_000;
            if reserve_after < floor {
                return Err(EvechainError::Authorization(format!(
                    "liquidity injection would breach the {} bps minimum reserve ratio",
                    economy.policy.minimum_reserve_ratio_bps
                )));
            }
            (economy.reserve_wallet_id.as_str(), wallet_id)
        }
        "ABSORB" | "SELL" => (wallet_id, economy.reserve_wallet_id.as_str()),
        _ => {
            return Err(EvechainError::Validation(
                "open-market action must be INJECT or ABSORB".to_string(),
            ));
        }
    };
    let (_, _, _, transfer_event) = apply_transfer_token(
        state,
        &economy.base_token_id,
        from_wallet,
        to_wallet,
        amount,
        &[],
        actor_pubkey,
        timestamp_ms,
    )?;
    let event = append_deeco_event(
        state,
        economy_id,
        if normalized == "INJECT" || normalized == "BUY" {
            "DEECO_LIQUIDITY_INJECTED"
        } else {
            "DEECO_LIQUIDITY_ABSORBED"
        },
        actor_pubkey,
        timestamp_ms,
        serde_json::json!({
            "action": normalized,
            "wallet_id": wallet_id,
            "amount": amount.to_string(),
            "base_token_id": economy.base_token_id,
            "reserve_wallet_id": economy.reserve_wallet_id
        }),
    )?;
    Ok(vec![transfer_event, event])
}

pub fn apply_deeco_market_shock(
    state: &mut NetworkLedgerState,
    economy_id: &str,
    market_id: &str,
    shock_type: DeEcoShockType,
    magnitude_bps: i32,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(DeEcoMarketState, LedgerEvent)> {
    if market_id.trim().is_empty() || magnitude_bps == 0 {
        return Err(EvechainError::Validation(
            "market_id is required and shock magnitude must be non-zero".to_string(),
        ));
    }
    let mut economy = state
        .deeco_economies
        .get(economy_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("DeEco economy {economy_id}")))?;
    if magnitude_bps.unsigned_abs() > economy.policy.maximum_price_shock_bps as u32 {
        return Err(EvechainError::Authorization(
            "market shock exceeds the economy's maximum_price_shock_bps policy".to_string(),
        ));
    }
    let market = economy
        .markets
        .entry(market_id.to_string())
        .or_insert_with(|| DeEcoMarketState::new(market_id, timestamp_ms));
    let old_price = market.indicative_price_index_bps as u128;
    let next_index = |old: u32| -> EResult<u32> {
        let value = (old as i64)
            .checked_add(magnitude_bps as i64)
            .ok_or_else(|| EvechainError::Validation("market index overflow".to_string()))?;
        if !(1_000..=100_000).contains(&value) {
            return Err(EvechainError::Validation(
                "supply and demand indices must remain between 1000 and 100000 bps".to_string(),
            ));
        }
        Ok(value as u32)
    };
    match shock_type {
        DeEcoShockType::Demand => market.demand_index_bps = next_index(market.demand_index_bps)?,
        DeEcoShockType::Supply => market.supply_index_bps = next_index(market.supply_index_bps)?,
    }
    let next_price = checked_mul(
        market.demand_index_bps as u128,
        DEECO_INDEX_SCALE,
        "indicative market price index",
    )? / market.supply_index_bps as u128;
    let movement_bps = checked_mul(
        next_price.abs_diff(old_price),
        DEECO_INDEX_SCALE,
        "market price movement",
    )? / old_price.max(1);
    if movement_bps > economy.policy.maximum_price_shock_bps as u128 {
        return Err(EvechainError::Authorization(
            "combined supply/demand shock exceeds the permitted indicative price movement"
                .to_string(),
        ));
    }
    market.indicative_price_index_bps = u32::try_from(next_price)
        .map_err(|_| EvechainError::Validation("market index exceeds u32".to_string()))?;
    market.last_shock = Some(shock_type);
    market.last_shock_magnitude_bps = magnitude_bps;
    market.updated_at_ms = timestamp_ms;
    let market = market.clone();
    economy.updated_at_ms = timestamp_ms;
    economy.version = economy
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("DeEco version overflow".to_string()))?;
    economy
        .markets
        .insert(market_id.to_string(), market.clone());
    state
        .deeco_economies
        .insert(economy_id.to_string(), economy);
    let event = append_deeco_event(
        state,
        economy_id,
        "DEECO_MARKET_SHOCK",
        actor_pubkey,
        timestamp_ms,
        serde_json::to_value(&market)
            .map_err(|error| EvechainError::Serialization(error.to_string()))?,
    )?;
    Ok((market, event))
}

pub fn apply_update_deeco_policy(
    state: &mut NetworkLedgerState,
    economy_id: &str,
    policy: DeEcoPolicy,
    actor_pubkey: &str,
    timestamp_ms: u64,
) -> EResult<(DeEcoEconomy, LedgerEvent)> {
    policy.validate().map_err(EvechainError::Validation)?;
    let mut economy = state
        .deeco_economies
        .get(economy_id)
        .cloned()
        .ok_or_else(|| EvechainError::NotFound(format!("DeEco economy {economy_id}")))?;
    if economy.owner_pubkey != actor_pubkey {
        return Err(EvechainError::Authorization(
            "only the DeEco economy owner can update its policy".to_string(),
        ));
    }
    let previous_policy = economy.policy.clone();
    economy.policy = policy;
    economy.updated_at_ms = timestamp_ms;
    economy.version = economy
        .version
        .checked_add(1)
        .ok_or_else(|| EvechainError::Validation("DeEco version overflow".to_string()))?;
    state
        .deeco_economies
        .insert(economy_id.to_string(), economy.clone());
    let event = append_deeco_event(
        state,
        economy_id,
        "DEECO_POLICY_UPDATED",
        actor_pubkey,
        timestamp_ms,
        serde_json::json!({
            "previous_policy": previous_policy,
            "new_policy": economy.policy,
            "version": economy.version
        }),
    )?;
    Ok((economy, event))
}

fn median(values: &mut [u128]) -> Option<u128> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some(values[values.len() / 2])
}

fn calculate_basket_index(
    economy: &DeEcoEconomy,
    basket: &[DeEcoBasketItem],
    consumer: bool,
    as_of_ms: u64,
    quality: &mut Vec<String>,
) -> EResult<Option<u128>> {
    let cutoff = as_of_ms.saturating_sub(PRICE_OBSERVATION_WINDOW_MS);
    let mut weighted_total = 0u128;
    for item in basket {
        let mut prices = economy
            .price_observations
            .get(&item.token_id)
            .into_iter()
            .flat_map(|items| items.iter())
            .filter(|obs| obs.observed_at_ms >= cutoff && obs.observed_at_ms <= as_of_ms)
            .map(|obs| {
                if consumer {
                    obs.consumer_price
                } else {
                    obs.producer_price
                }
            })
            .collect::<Vec<_>>();
        if prices.len() < economy.policy.minimum_price_reporters as usize {
            quality.push(format!(
                "{} index lacks {} independent reporters for token {} (found {})",
                if consumer { "CPI" } else { "PPI" },
                economy.policy.minimum_price_reporters,
                item.token_id,
                prices.len()
            ));
            return Ok(None);
        }
        let current_price = median(&mut prices).ok_or_else(|| {
            EvechainError::Validation("median price calculation unexpectedly empty".to_string())
        })?;
        let relative_price_bps =
            checked_mul(current_price, DEECO_INDEX_SCALE, "price index")? / item.base_price;
        let weighted = checked_mul(
            relative_price_bps,
            item.weight_bps as u128,
            "weighted price index",
        )?;
        weighted_total = checked_add(weighted_total, weighted, "weighted basket price index")?;
    }
    Ok(Some(weighted_total / 10_000))
}

pub fn compute_deeco_macro_report(
    state: &NetworkLedgerState,
    economy_id: &str,
    as_of_ms: u64,
) -> EResult<DeEcoMacroReport> {
    let economy = state
        .deeco_economies
        .get(economy_id)
        .ok_or_else(|| EvechainError::NotFound(format!("DeEco economy {economy_id}")))?;
    let mut data_quality = Vec::new();
    let cpi = calculate_basket_index(
        economy,
        &economy.cpi_basket,
        true,
        as_of_ms,
        &mut data_quality,
    )?;
    let ppi = calculate_basket_index(
        economy,
        &economy.ppi_basket,
        false,
        as_of_ms,
        &mut data_quality,
    )?;
    let inflation = cpi.map(|index| index as i128 - DEECO_INDEX_SCALE as i128);
    let ppi_change = ppi.map(|index| index as i128 - DEECO_INDEX_SCALE as i128);

    let mut nominal_gdp = 0u128;
    for record in &economy.production {
        nominal_gdp = checked_add(nominal_gdp, record.value_added, "nominal GDP")?;
    }
    let real_gdp = if let Some(deflator) = ppi.filter(|value| *value > 0) {
        checked_mul(nominal_gdp, DEECO_INDEX_SCALE, "real GDP")? / deflator
    } else {
        data_quality.push(
            "real GDP is provisional until PPI observations meet the reporter threshold"
                .to_string(),
        );
        nominal_gdp
    };

    let mut exports_value = 0u128;
    let mut imports_value = 0u128;
    let mut tariff_and_levy_revenue = 0u128;
    for trade in &economy.trades {
        tariff_and_levy_revenue = checked_add(
            tariff_and_levy_revenue,
            trade.tariff_or_levy,
            "tariff and levy revenue",
        )?;
        match trade.direction {
            DeEcoTradeDirection::Export => {
                exports_value = checked_add(exports_value, trade.gross_value, "exports")?
            }
            DeEcoTradeDirection::Import => {
                imports_value = checked_add(imports_value, trade.gross_value, "imports")?
            }
            DeEcoTradeDirection::Domestic => {}
        }
    }
    let trade_balance = (exports_value as i128)
        .checked_sub(imports_value as i128)
        .ok_or_else(|| EvechainError::Validation("trade balance overflow".to_string()))?;

    let base_token = state.tokens.get(&economy.base_token_id).ok_or_else(|| {
        EvechainError::NotFound(format!("base token {} not found", economy.base_token_id))
    })?;
    let (local_circulating_money_supply, reserve_balance) =
        economy_local_money_supply(state, economy)?;
    let local_total = checked_add(
        local_circulating_money_supply,
        reserve_balance,
        "local money supply",
    )?;
    let reserve_ratio_bps = NonZeroU128::new(local_total)
        .map(|denominator| {
            checked_mul(reserve_balance, DEECO_INDEX_SCALE, "reserve ratio")?
                .checked_div(denominator.get())
                .ok_or_else(|| {
                    EvechainError::Validation("reserve ratio division failed".to_string())
                })
        })
        .transpose()?;

    let mut outstanding_credit = 0u128;
    let mut overdue_credit = 0u128;
    let mut defaulted_loans = 0u64;
    for loan in state.loans.values() {
        let Some(borrower) = state.wallets.get(&loan.borrower_wallet_id) else {
            continue;
        };
        let inside = borrower.space_id == economy.space_id
            && economy
                .region_id
                .as_ref()
                .is_none_or(|rid| borrower.region_id == *rid);
        if !inside {
            continue;
        }
        let debt = loan
            .disbursed_amount
            .saturating_sub(loan.repaid_amount)
            .saturating_sub(loan.obligations_recovered)
            .saturating_add(loan.accrued_interest);
        outstanding_credit = checked_add(outstanding_credit, debt, "outstanding credit")?;
        if loan.defaulted {
            defaulted_loans = defaulted_loans.saturating_add(1);
        }
        if debt > 0
            && loan
                .maturity_at_ms
                .is_some_and(|maturity| maturity <= as_of_ms)
        {
            overdue_credit = checked_add(overdue_credit, debt, "overdue credit")?;
        }
    }
    let credit_to_gdp_bps = match NonZeroU128::new(nominal_gdp) {
        Some(denominator) => Some(
            checked_mul(outstanding_credit, DEECO_INDEX_SCALE, "credit-to-GDP ratio")?
                .checked_div(denominator.get())
                .ok_or_else(|| {
                    EvechainError::Validation("credit-to-GDP ratio division failed".to_string())
                })?,
        ),
        None => {
            data_quality.push(
                "credit-to-GDP ratio is unavailable until production is recorded".to_string(),
            );
            None
        }
    };

    Ok(DeEcoMacroReport {
        economy_id: economy.economy_id.clone(),
        as_of_ms,
        cpi_index_bps: cpi,
        ppi_index_bps: ppi,
        inflation_rate_bps: inflation,
        producer_price_change_bps: ppi_change,
        nominal_gdp,
        real_gdp,
        exports_value,
        imports_value,
        trade_balance,
        tariff_and_levy_revenue,
        global_money_supply: base_token.total_supply,
        local_circulating_money_supply,
        reserve_balance,
        reserve_ratio_bps,
        outstanding_credit,
        overdue_credit,
        defaulted_loans,
        credit_to_gdp_bps,
        market_count: economy.markets.len(),
        data_quality,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tariff_rounds_up_and_never_undercharges() {
        assert_eq!(ceil_bps(100_001, 100).unwrap(), 1_001);
        assert_eq!(ceil_bps(100, 0).unwrap(), 0);
    }

    #[test]
    fn weighted_price_index_uses_base_price_and_weight() {
        let economy = DeEcoEconomy {
            schema_version: DEECO_SCHEMA_VERSION,
            economy_id: "econ".into(),
            name: "Economy".into(),
            space_id: "spc".into(),
            region_id: None,
            base_token_id: "usd".into(),
            treasury_wallet_id: "treasury".into(),
            reserve_wallet_id: "reserve".into(),
            owner_pubkey: "owner".into(),
            policy: DeEcoPolicy {
                minimum_price_reporters: 1,
                ..DeEcoPolicy::default()
            },
            cpi_basket: vec![DeEcoBasketItem {
                token_id: "food".into(),
                weight_bps: 10_000,
                base_price: 100,
            }],
            ppi_basket: vec![],
            price_observations: std::collections::BTreeMap::from([(
                "food".into(),
                vec![DeEcoPriceObservation {
                    token_id: "food".into(),
                    consumer_price: 125,
                    producer_price: 110,
                    reporter_pubkey: "a".into(),
                    observer_wallet_id: "w1".into(),
                    observed_at_ms: 10,
                }],
            )]),
            production: vec![],
            trades: vec![],
            markets: BTreeMap::new(),
            created_at_ms: 1,
            updated_at_ms: 1,
            version: 1,
        };
        let mut quality = vec![];
        let index =
            calculate_basket_index(&economy, &economy.cpi_basket, true, 100, &mut quality).unwrap();
        assert_eq!(index, Some(12_500));
        assert!(quality.is_empty());
    }

    #[test]
    fn market_indices_use_demand_over_supply() {
        let demand = 12_000u128;
        let supply = 8_000u128;
        assert_eq!(demand * DEECO_INDEX_SCALE / supply, 15_000);
    }
}
