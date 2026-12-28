use crate::state::NetworkLedgerState;
use evechain_types::*;

pub fn validate_operation_preconditions(
    state: &NetworkLedgerState,
    op: &NetworkOperation,
) -> EResult<()> {
    validate_operation_preconditions_with_policy(
        state,
        state.profile.allows_dev_atlas_fixture(),
        op,
    )
}

pub fn validate_operation_preconditions_with_policy(
    state: &NetworkLedgerState,
    allow_bootstrap_atlas: bool,
    op: &NetworkOperation,
) -> EResult<()> {
    let atlas_allowed = state.profile.allows_dev_atlas_fixture() || allow_bootstrap_atlas;
    match op {
        NetworkOperation::CreateSpace {
            name, visibility, ..
        } => {
            if name.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "space name cannot be empty".to_string(),
                ));
            }
            Visibility::parse(visibility).ok_or_else(|| {
                EvechainError::Validation(format!("invalid visibility `{visibility}`"))
            })?;
            if !atlas_allowed && name.trim().eq_ignore_ascii_case("Atlas Core Space") {
                return Err(EvechainError::ProfileMismatch(
                    "ATLAS sandbox bootstrap is forbidden in LIVE profile unless explicitly genesis-authorized".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::CreateRegion {
            space_id,
            name,
            prefix,
            visibility,
            ghost,
            ..
        } => {
            if (!*ghost && space_id.trim().is_empty()) || name.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "region name is required, and non-ghost regions require space_id".to_string(),
                ));
            }
            Visibility::parse(visibility).ok_or_else(|| {
                EvechainError::Validation(format!("invalid visibility `{visibility}`"))
            })?;
            let is_atlas = name.trim().eq_ignore_ascii_case("ATLAS")
                || name.trim().eq_ignore_ascii_case("Atlas Genesis Region")
                || prefix
                    .as_deref()
                    .map(|p| {
                        let up = p.trim();
                        up.eq_ignore_ascii_case("ATL") || up.eq_ignore_ascii_case("ATLAS")
                    })
                    .unwrap_or(false);
            if !atlas_allowed && is_atlas {
                return Err(EvechainError::ProfileMismatch(
                    "ATLAS sandbox bootstrap is forbidden in LIVE profile unless explicitly genesis-authorized".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::CreateWallet {
            region_id,
            name,
            ghost,
            approval_threshold,
        } => {
            if (!*ghost && region_id.trim().is_empty()) || name.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "wallet name is required, and non-ghost wallets require region_id".to_string(),
                ));
            }
            if let Some(t) = approval_threshold {
                if *t == 0 {
                    return Err(EvechainError::Validation(
                        "approval_threshold must be >= 1".to_string(),
                    ));
                }
            }
            Ok(())
        }
        NetworkOperation::AuthorizeWalletKey {
            wallet_id,
            authorized_pubkey,
            pop_nonce,
            pop_signature,
            ..
        } => {
            if wallet_id.trim().is_empty() || authorized_pubkey.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "wallet_id and authorized_pubkey are required".to_string(),
                ));
            }
            if pop_nonce.as_deref().map(str::trim).unwrap_or("").is_empty()
                || pop_signature
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or("")
                    .is_empty()
            {
                return Err(EvechainError::Authorization(
                    "AuthorizeWalletKey requires non-empty pop_nonce and pop_signature".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::RevokeWalletKey {
            wallet_id,
            target_pubkey,
        } => {
            if wallet_id.trim().is_empty() || target_pubkey.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "wallet_id and target_pubkey are required".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::RotateWalletKey {
            wallet_id,
            old_pubkey,
            new_pubkey,
            pop_nonce,
            pop_signature,
            ..
        } => {
            if wallet_id.trim().is_empty()
                || old_pubkey.trim().is_empty()
                || new_pubkey.trim().is_empty()
            {
                return Err(EvechainError::Validation(
                    "wallet_id, old_pubkey, and new_pubkey are required".to_string(),
                ));
            }
            if pop_nonce.as_deref().map(str::trim).unwrap_or("").is_empty()
                || pop_signature
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or("")
                    .is_empty()
            {
                return Err(EvechainError::Authorization(
                    "RotateWalletKey requires non-empty pop_nonce and pop_signature".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::ReinstateParticipant {
            target_participant_id,
        } => {
            if target_participant_id.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "target_participant_id is required".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::GrantParticipantScope {
            target_participant_id,
            level,
            ..
        }
        | NetworkOperation::RevokeParticipantScope {
            target_participant_id,
            level,
            ..
        } => {
            if target_participant_id.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "target_participant_id is required".to_string(),
                ));
            }
            ParticipationLevel::parse(level).ok_or_else(|| {
                EvechainError::Validation(format!("invalid participation level `{level}`"))
            })?;
            Ok(())
        }
        NetworkOperation::CreateToken {
            wallet_id,
            name,
            symbol,
            initial_supply,
            max_supply,
            unlimited_supply,
            drain_bps,
            ghost,
            ..
        } => {
            if (!*ghost && wallet_id.trim().is_empty())
                || name.trim().is_empty()
                || symbol.trim().is_empty()
            {
                return Err(EvechainError::Validation(
                    "token name and symbol are required, and non-ghost tokens require wallet_id"
                        .to_string(),
                ));
            }
            if !atlas_allowed
                && (name.trim().eq_ignore_ascii_case("ATLAS")
                    || name.trim().eq_ignore_ascii_case("ATLAS TOKEN")
                    || symbol.trim().eq_ignore_ascii_case("ATLAS"))
            {
                return Err(EvechainError::ProfileMismatch(
                    "ATLAS sandbox bootstrap is forbidden in LIVE profile unless explicitly genesis-authorized".to_string(),
                ));
            }
            if !*unlimited_supply {
                if *max_supply == 0 {
                    return Err(EvechainError::Validation(
                        "max_supply must be > 0 unless unlimited_supply is true".to_string(),
                    ));
                }
                if *initial_supply > *max_supply {
                    return Err(EvechainError::Validation(
                        "initial_supply exceeds max_supply".to_string(),
                    ));
                }
            }
            if *drain_bps > 10_000 {
                return Err(EvechainError::Validation(
                    "drain_bps cannot exceed 10000".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::TransferToken {
            token_id,
            from_wallet_id,
            to_wallet_id,
            amount,
            ..
        } => {
            if token_id.trim().is_empty()
                || from_wallet_id.trim().is_empty()
                || to_wallet_id.trim().is_empty()
            {
                return Err(EvechainError::Validation(
                    "token_id, from_wallet_id, and to_wallet_id are required".to_string(),
                ));
            }
            if *amount == 0 {
                return Err(EvechainError::Validation(
                    "transfer amount must be positive".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::TransferTokenVector {
            token_id,
            from_wallet_id,
            to_wallet_id,
            amount,
            ..
        } => {
            if token_id.trim().is_empty()
                || from_wallet_id.trim().is_empty()
                || to_wallet_id.trim().is_empty()
            {
                return Err(EvechainError::Validation(
                    "token_id, source and destination wallets are required".to_string(),
                ));
            }
            if amount.token == 0
                && amount.compute == 0
                && amount.energy == 0
                && amount.auth_ratio_au == 0
            {
                return Err(EvechainError::Validation(
                    "token vector transfer must move at least one dimension".to_string(),
                ));
            }
            if from_wallet_id == to_wallet_id
                && (amount.compute > 0 || amount.auth_ratio_au > 0 || amount.energy > 0)
            {
                return Err(EvechainError::Validation(
                    "Compute, Energy and AuthRatio vector transfers require distinct wallets"
                        .to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::UpdateWalletReceivePolicy {
            wallet_id,
            mode,
            allowed_senders,
        } => {
            if wallet_id.trim().is_empty() || mode.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "wallet_id and mode are required".to_string(),
                ));
            }
            let norm = mode.trim().to_ascii_uppercase();
            if !matches!(norm.as_str(), "OPEN" | "RESTRICTED" | "FROZEN") {
                return Err(EvechainError::Validation(format!(
                    "unsupported receive policy mode `{mode}`"
                )));
            }
            if norm == "RESTRICTED" && allowed_senders.iter().all(|s| s.trim().is_empty()) {
                return Err(EvechainError::Validation(
                    "RESTRICTED receive policy requires at least one allowed sender".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::DrainToken {
            token_id,
            wallet_id,
            amount,
        } => {
            if token_id.trim().is_empty() || wallet_id.trim().is_empty() || *amount == 0 {
                return Err(EvechainError::Validation(
                    "token_id, wallet_id, and positive amount required for drain".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::AdjustNonTransferableDimensions {
            token_id,
            wallet_id,
            new_auth_ratio_au,
            new_energy,
            reason,
        } => {
            if token_id.trim().is_empty()
                || wallet_id.trim().is_empty()
                || reason.trim().is_empty()
                || (new_auth_ratio_au.is_none() && new_energy.is_none())
            {
                return Err(EvechainError::Validation(
                    "token_id, wallet_id, reason, and at least one non-transferable dimension required"
                        .to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::CreateContract { name, .. } => {
            if name.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "contract name cannot be empty".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::ExecuteContract {
            contract_id,
            action,
            ..
        } => {
            if contract_id.trim().is_empty() || action.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "contract_id and action are required".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::CreateLoan {
            name,
            token_id,
            lender_wallet_id,
            borrower_wallet_id,
            principal,
            interest_bps,
            ..
        } => {
            if name.trim().is_empty()
                || token_id.trim().is_empty()
                || lender_wallet_id.trim().is_empty()
                || borrower_wallet_id.trim().is_empty()
                || *principal == 0
                || *interest_bps > 10_000
            {
                return Err(EvechainError::Validation(
                    "invalid loan parameters".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::ExecuteLoan {
            loan_id, action, ..
        } => {
            if loan_id.trim().is_empty() || action.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "loan_id and action are required".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::CreateEntity {
            entity_id,
            name,
            parent_entity_id,
            metadata,
            ..
        } => {
            if !state.web4_enabled
                || !entity_id.starts_with("ent_")
                || name.trim().is_empty()
                || metadata.len() > 64
                || metadata.iter().any(|(key, value)| {
                    key.trim().is_empty() || key.len() > 128 || value.len() > 4096
                })
                || parent_entity_id.as_deref().is_some_and(str::is_empty)
            {
                return Err(EvechainError::Validation(
                    "invalid or disabled Web4 entity creation request".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::UpdateEntityMetadata {
            entity_id,
            metadata,
        } => {
            if !state.web4_enabled
                || entity_id.trim().is_empty()
                || metadata.len() > 64
                || metadata.iter().any(|(key, value)| {
                    key.trim().is_empty() || key.len() > 128 || value.len() > 4096
                })
            {
                return Err(EvechainError::Validation(
                    "invalid or disabled Web4 entity metadata update".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::ExecuteEntityAction {
            entity_id,
            action,
            args,
        } => {
            // Compute payer selection is signed protocol metadata. The execution
            // layer removes it before dispatching the entity action, so it must
            // not consume one of the action's two argument slots here.
            let has_compute_payer = args.contains_key("compute_payer_wallet_id");
            let action_argument_count =
                args.len()
                    .saturating_sub(if has_compute_payer { 1 } else { 0 });
            let compute_payer_is_valid = args
                .get("compute_payer_wallet_id")
                .is_none_or(|wallet_id| !wallet_id.trim().is_empty());
            if !state.web4_enabled
                || entity_id.trim().is_empty()
                || action.trim().is_empty()
                || action_argument_count > 2
                || !compute_payer_is_valid
                || args.iter().any(|(key, value)| {
                    key.trim().is_empty() || key.len() > 128 || value.len() > 4096
                })
            {
                return Err(EvechainError::Validation(
                    "invalid or disabled Web4 entity action".to_string(),
                ));
            }
            match action.as_str() {
                "set_metadata"
                    if action_argument_count == 2
                        && args.contains_key("key")
                        && args.contains_key("value") =>
                {
                    Ok(())
                }
                "remove_metadata" if action_argument_count == 1 && args.contains_key("key") => {
                    Ok(())
                }
                "increment_counter"
                    if action_argument_count == 2
                        && args.contains_key("key")
                        && args.contains_key("delta") =>
                {
                    let delta = args
                        .get("delta")
                        .ok_or_else(|| {
                            EvechainError::Validation(
                                "increment_counter requires delta".to_string(),
                            )
                        })?
                        .parse::<u128>()
                        .map_err(|_| {
                            EvechainError::Validation(
                                "increment_counter delta must be a valid u128 decimal string"
                                    .to_string(),
                            )
                        })?;
                    if delta == 0 {
                        return Err(EvechainError::Validation(
                            "increment_counter delta must be greater than zero".to_string(),
                        ));
                    }
                    Ok(())
                }
                _ => Err(EvechainError::Validation(format!(
                    "unsupported or malformed Web4 entity action {action}"
                ))),
            }
        }
        NetworkOperation::TransferEntityOwnership {
            entity_id,
            new_owner,
            new_controller,
        } => {
            if !state.web4_enabled
                || entity_id.trim().is_empty()
                || new_owner.validate().is_err()
                || new_controller.validate().is_err()
                || new_owner.kind == PrincipalKind::Agent
            {
                return Err(EvechainError::Validation(
                    "invalid or disabled Web4 entity ownership transfer".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::RegisterAgent {
            agent_id,
            controller,
            metadata,
        } => {
            if !state.web4_enabled
                || !agent_id.starts_with("agt_")
                || controller.validate().is_err()
                || controller.kind == PrincipalKind::Agent
                || metadata.len() > 64
                || metadata.iter().any(|(key, value)| {
                    key.trim().is_empty() || key.len() > 128 || value.len() > 4096
                })
            {
                return Err(EvechainError::Validation(
                    "invalid or disabled Web4 agent registration".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::EnrollAgentKey {
            agent_id,
            public_key_hex,
            pop_nonce,
            pop_signature,
        } => {
            if !state.web4_enabled
                || agent_id.trim().is_empty()
                || public_key_hex.trim().is_empty()
                || pop_nonce.trim().is_empty()
                || pop_signature.trim().is_empty()
            {
                return Err(EvechainError::Validation(
                    "invalid or disabled Web4 agent key enrollment".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::RotateAgentKey {
            agent_id,
            new_public_key_hex,
            pop_nonce,
            pop_signature,
        } => {
            if !state.web4_enabled
                || agent_id.trim().is_empty()
                || new_public_key_hex.trim().is_empty()
                || pop_nonce.trim().is_empty()
                || pop_signature.trim().is_empty()
            {
                return Err(EvechainError::Validation(
                    "invalid or disabled Web4 agent key rotation".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::RevokeAgent { agent_id } => {
            if !state.web4_enabled || agent_id.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "invalid or disabled Web4 agent revocation".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::AssignAgent {
            assignment_id,
            entity_id,
            agent_id,
            expires_at_ms,
            ..
        } => {
            if !state.web4_enabled
                || !assignment_id.starts_with("asg_")
                || entity_id.trim().is_empty()
                || agent_id.trim().is_empty()
                || expires_at_ms.is_some_and(|expiry| expiry == 0)
            {
                return Err(EvechainError::Validation(
                    "invalid or disabled Web4 agent assignment".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::RevokeAgentAssignment { assignment_id } => {
            if !state.web4_enabled || assignment_id.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "invalid or disabled Web4 assignment revocation".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::UpdateAgentAssignment {
            assignment_id,
            expires_at_ms,
            ..
        } => {
            if !state.web4_enabled
                || assignment_id.trim().is_empty()
                || expires_at_ms.is_some_and(|expiry| expiry == 0)
            {
                return Err(EvechainError::Validation(
                    "invalid or disabled Web4 assignment update".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::MigrateLegacyParticipant { participant_id } => {
            if !state.web4_enabled || participant_id.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "invalid or disabled Web4 legacy participant migration".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::GrantCapability { grant } => {
            if !state.web4_enabled {
                return Err(EvechainError::ProfileMismatch(
                    "Web4 capabilities are disabled by network genesis".to_string(),
                ));
            }
            grant.validate()
        }
        NetworkOperation::RevokeCapability { grant_id } => {
            if !state.web4_enabled || grant_id.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "invalid or disabled Web4 capability revocation".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::CreateDeEcoEconomy {
            economy_id,
            name,
            space_id,
            base_token_id,
            treasury_wallet_id,
            reserve_wallet_id,
            policy,
            cpi_basket,
            ppi_basket,
            ..
        } => {
            if economy_id.trim().is_empty()
                || name.trim().is_empty()
                || space_id.trim().is_empty()
                || base_token_id.trim().is_empty()
                || treasury_wallet_id.trim().is_empty()
                || reserve_wallet_id.trim().is_empty()
                || cpi_basket.is_empty()
                || ppi_basket.is_empty()
            {
                return Err(EvechainError::Validation("DeEco economy requires identity, Space, base token, treasury, reserve and CPI/PPI baskets".to_string()));
            }
            policy.validate().map_err(EvechainError::Validation)
        }
        NetworkOperation::RecordDeEcoPriceObservation {
            economy_id,
            token_id,
            consumer_price,
            producer_price,
            observer_wallet_id,
            ..
        } => {
            if economy_id.trim().is_empty()
                || token_id.trim().is_empty()
                || *consumer_price == 0
                || *producer_price == 0
                || observer_wallet_id.trim().is_empty()
            {
                return Err(EvechainError::Validation(
                    "invalid DeEco price observation".to_string(),
                ));
            }
            Ok(())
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
            if economy_id.trim().is_empty()
                || activity_id.trim().is_empty()
                || sector.trim().is_empty()
                || output_token_id.trim().is_empty()
                || producer_wallet_id.trim().is_empty()
                || *output_quantity == 0
                || *gross_output_value == 0
                || intermediate_input_value >= gross_output_value
            {
                return Err(EvechainError::Validation(
                    "invalid DeEco production record; gross output must exceed intermediate inputs"
                        .to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::DeEcoTrade {
            economy_id,
            trade_id,
            commodity_token_id,
            seller_wallet_id,
            buyer_wallet_id,
            quantity,
            unit_price,
            ..
        } => {
            if economy_id.trim().is_empty()
                || trade_id.trim().is_empty()
                || commodity_token_id.trim().is_empty()
                || seller_wallet_id.trim().is_empty()
                || buyer_wallet_id.trim().is_empty()
                || seller_wallet_id == buyer_wallet_id
                || *quantity == 0
                || *unit_price == 0
            {
                return Err(EvechainError::Validation(
                    "invalid DeEco trade operation".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::DeEcoOpenMarket {
            economy_id,
            action,
            wallet_id,
            amount,
        } => {
            if economy_id.trim().is_empty()
                || wallet_id.trim().is_empty()
                || *amount == 0
                || !matches!(
                    action.trim().to_ascii_uppercase().as_str(),
                    "INJECT" | "BUY" | "ABSORB" | "SELL"
                )
            {
                return Err(EvechainError::Validation(
                    "invalid DeEco open-market operation".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::DeEcoMarketShock {
            economy_id,
            market_id,
            magnitude_bps,
            ..
        } => {
            if economy_id.trim().is_empty() || market_id.trim().is_empty() || *magnitude_bps == 0 {
                return Err(EvechainError::Validation(
                    "invalid DeEco market shock".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::UpdateDeEcoPolicy { economy_id, policy } => {
            if economy_id.trim().is_empty() {
                return Err(EvechainError::Validation(
                    "economy_id is required for DeEco policy updates".to_string(),
                ));
            }
            policy.validate().map_err(EvechainError::Validation)
        }
        NetworkOperation::RotateSignerSet {
            new_epoch,
            new_signers,
            new_signer_acceptances,
        } => {
            let expected_epoch = state
                .signer_epoch
                .checked_add(1)
                .ok_or_else(|| EvechainError::Validation("signer epoch overflow".to_string()))?;
            if *new_epoch != expected_epoch || new_signers.is_empty() {
                return Err(EvechainError::Validation(
                    "signer rotation must advance exactly one epoch and include a signer set"
                        .to_string(),
                ));
            }
            validate_signer_set(new_signers)?;
            let expected_acceptances = new_signers
                .iter()
                .filter(|signer| {
                    state
                        .signers
                        .iter()
                        .find(|current| current.signer_id == signer.signer_id)
                        .is_none_or(|current| {
                            current.signer_pubkey_hex != signer.signer_pubkey_hex
                                || current.node_id != signer.node_id
                        })
                })
                .count();
            if new_signer_acceptances.len() != expected_acceptances {
                return Err(EvechainError::Authorization(
                    "signer rotation has missing or unexpected new-key acceptances".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::ScheduleProtocolUpgrade { schedule } => {
            if state.pending_protocol_upgrade.is_some() {
                return Err(EvechainError::Consensus(
                    "a protocol upgrade is already scheduled".to_string(),
                ));
            }
            schedule.validate(state.height, &state.protocol_version, &state.network_id)
        }
        NetworkOperation::CancelProtocolUpgrade { upgrade_id } => {
            let Some(schedule) = state.pending_protocol_upgrade.as_ref() else {
                return Err(EvechainError::NotFound(
                    "no pending protocol upgrade is scheduled".to_string(),
                ));
            };
            let next_height = state
                .height
                .checked_add(1)
                .ok_or_else(|| EvechainError::Validation("height overflow".to_string()))?;
            if schedule.upgrade_id != *upgrade_id || next_height >= schedule.activation_height {
                return Err(EvechainError::Consensus(
                    "protocol upgrade cancellation must match the pending id and precede activation"
                        .to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::ActivateProtocolUpgrade {
            upgrade_id,
            release_manifest_hash,
        } => {
            if upgrade_id.trim().is_empty()
                || release_manifest_hash.len() != 64
                || !release_manifest_hash
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(EvechainError::Validation(
                    "protocol upgrade activation requires an upgrade id and 32-byte manifest digest".to_string(),
                ));
            }
            if state
                .pending_protocol_upgrade
                .as_ref()
                .is_none_or(|schedule| {
                    schedule.upgrade_id != *upgrade_id
                        || schedule.release_manifest_hash != *release_manifest_hash
                })
            {
                return Err(EvechainError::Consensus(
                    "activation does not match the currently approved upgrade".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::RegisterStorageAgreement { agreement } => {
            agreement.validate()?;
            if agreement.network_id != state.network_id
                || agreement.created_height != state.height.saturating_add(1)
            {
                return Err(EvechainError::Validation(
                    "storage agreement must bind this network, next height, and actor".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::IssueStorageChallenge { challenge } => {
            challenge.validate()?;
            if !state
                .storage_agreements
                .contains_key(&challenge.agreement_id)
                || state
                    .storage_challenges
                    .contains_key(&challenge.challenge_id)
            {
                return Err(EvechainError::Validation(
                    "storage challenge references a missing agreement or duplicate challenge"
                        .to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::ExpireStorageChallenge { challenge_id } => {
            if challenge_id.trim().is_empty()
                || !state.storage_challenges.contains_key(challenge_id)
            {
                return Err(EvechainError::Validation(
                    "storage challenge expiration requires a pending challenge id".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::SubmitStorageProof { response } => {
            if response.challenge_id.trim().is_empty()
                || response.agreement_id.trim().is_empty()
                || response.proofs.is_empty()
                || response.proofs.len() > MAX_STORAGE_AUDIT_SAMPLES
            {
                return Err(EvechainError::Validation(
                    "storage proof response has invalid challenge/agreement binding or sample count".to_string(),
                ));
            }
            if response.provider_signature.len() != 128
                || !response
                    .provider_signature
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(EvechainError::Validation(
                    "storage proof response requires a 64-byte hex provider signature".to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::VectorEconomy { action } => {
            action.validate()?;
            Ok(())
        }
        NetworkOperation::RecordWalletReputationEvidence {
            evidence_id,
            wallet_id,
            source_event_id,
            evidence_ref,
            evidence_hash,
            ..
        } => {
            if evidence_id.trim().is_empty()
                || evidence_id.len() > 128
                || wallet_id.trim().is_empty()
                || source_event_id.trim().is_empty()
                || evidence_ref.trim().is_empty()
                || evidence_ref.len() > 2_048
                || evidence_hash.len() != 64
                || !evidence_hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(EvechainError::Validation(
                    "reputation evidence requires bounded identifiers, a reference and a 32-byte hex digest"
                        .to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::AppealWalletReputationEvidence {
            evidence_id,
            reason,
            evidence_ref,
            evidence_hash,
        } => {
            if evidence_id.trim().is_empty()
                || reason.trim().is_empty()
                || reason.len() > 2_048
                || evidence_ref.trim().is_empty()
                || evidence_ref.len() > 2_048
                || evidence_hash.len() != 64
                || !evidence_hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(EvechainError::Validation(
                    "reputation appeal requires an evidence id, bounded reason, reference and digest"
                        .to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::ResolveWalletReputationEvidenceAppeal {
            evidence_id,
            reason,
            evidence_ref,
            evidence_hash,
            ..
        } => {
            if evidence_id.trim().is_empty()
                || reason.trim().is_empty()
                || reason.len() > 2_048
                || evidence_ref.trim().is_empty()
                || evidence_ref.len() > 2_048
                || evidence_hash.len() != 64
                || !evidence_hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(EvechainError::Validation(
                    "reputation appeal resolution requires an evidence id, bounded reason, reference and digest"
                        .to_string(),
                ));
            }
            Ok(())
        }
        NetworkOperation::NodeHeartbeat {
            node_id,
            node_signature,
            ..
        } => {
            let signature = node_signature.trim();
            if node_id.trim().is_empty()
                || signature.len() != 128
                || !signature.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(EvechainError::Validation(
                    "node heartbeat requires a node_id and 64-byte hex node_signature".to_string(),
                ));
            }
            Ok(())
        }
    }
}
