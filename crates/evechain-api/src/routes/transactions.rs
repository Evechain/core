use crate::authentication::SignedOperationHttpRequest;
use crate::errors::{ApiError, ApiResult};
use crate::state::ApiAppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use evechain_core::state::TransactionReceipt;
use evechain_types::{canonical_json_bytes, now_ms, verify_ed25519};
use serde::{Deserialize, Serialize};

const TRANSACTION_READ_WINDOW_MS: u64 = 5 * 60 * 1_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedTransactionReadRequest {
    pub request_id: String,
    pub network_id: String,
    pub transaction_id: String,
    pub actor_pubkey: String,
    pub timestamp_ms: u64,
    pub signature: String,
}

impl SignedTransactionReadRequest {
    pub fn signing_bytes(&self) -> Result<Vec<u8>, evechain_types::VNetworkError> {
        canonical_json_bytes(&serde_json::json!({
            "actor_pubkey": self.actor_pubkey,
            "domain": "evechain/transaction-read/v1",
            "network_id": self.network_id,
            "request_id": self.request_id,
            "timestamp_ms": self.timestamp_ms,
            "transaction_id": self.transaction_id,
        }))
    }

    fn verify_for_transaction(
        &self,
        network_id: &str,
        transaction: &TransactionReceipt,
    ) -> ApiResult<()> {
        let now = now_ms();
        if self.request_id.trim().is_empty()
            || self.request_id.len() > 256
            || self.network_id != network_id
            || self.transaction_id != transaction.tx_id
            || self.actor_pubkey != transaction.actor_pubkey
            || self.timestamp_ms > now
            || now.saturating_sub(self.timestamp_ms) > TRANSACTION_READ_WINDOW_MS
        {
            return Err(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "TRANSACTION_READ_SCOPE_INVALID",
                "transaction read request is stale or does not match the transaction submitter, network and ID",
            ));
        }
        verify_ed25519(
            &self.actor_pubkey,
            &self.signing_bytes().map_err(ApiError::from)?,
            &self.signature,
        )
        .map_err(ApiError::from)
    }
}

fn public_transaction_summary(transaction: &TransactionReceipt) -> serde_json::Value {
    // Full operation JSON, validation errors and event references can reveal
    // private wallet/token parameters. Public lookup is a metadata-only view.
    serde_json::json!({
        "tx_id": transaction.tx_id,
        "actor_pubkey": transaction.actor_pubkey,
        "status": transaction.status,
        "certificate_id": transaction.certificate_id,
        "state_root": transaction.state_root,
        "timestamp_ms": transaction.timestamp_ms,
    })
}

pub async fn submit_transaction(
    State(app): State<ApiAppState>,
    Json(req): Json<SignedOperationHttpRequest>,
) -> ApiResult<Json<TransactionReceipt>> {
    let receipt = app.backend.submit_signed_operation(req).await?;
    Ok(Json(receipt))
}

pub async fn get_transaction(
    State(app): State<ApiAppState>,
    Path(transaction_id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let state = app.backend.state_snapshot().await;
    let tx = state.transactions.get(&transaction_id).ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "TRANSACTION_NOT_FOUND",
            format!("transaction `{transaction_id}` not found"),
        )
    })?;
    Ok(Json(public_transaction_summary(tx)))
}

pub async fn get_transaction_authorized(
    State(app): State<ApiAppState>,
    Path(transaction_id): Path<String>,
    Json(request): Json<SignedTransactionReadRequest>,
) -> ApiResult<Json<TransactionReceipt>> {
    let state = app.backend.state_snapshot().await;
    let transaction = state.transactions.get(&transaction_id).ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "TRANSACTION_NOT_FOUND",
            format!("transaction `{transaction_id}` not found"),
        )
    })?;
    request.verify_for_transaction(&state.network_id, transaction)?;
    Ok(Json(transaction.clone()))
}

#[cfg(test)]
mod transaction_read_privacy_tests {
    use super::*;
    use evechain_types::KeypairMaterial;

    fn transaction(actor_pubkey: String) -> TransactionReceipt {
        TransactionReceipt {
            tx_id: "tx-a".to_string(),
            request_id: "request-a".to_string(),
            actor_pubkey,
            operation: "{\"TransferToken\":{\"from_wallet_id\":\"private-wallet\"}}".to_string(),
            status: evechain_types::ProgramLifecycleStatus::Committed,
            event_ids: vec!["private-event".to_string()],
            certificate_id: Some("certificate-a".to_string()),
            state_root: "a".repeat(64),
            error: Some("private operation detail".to_string()),
            timestamp_ms: now_ms(),
        }
    }

    #[test]
    fn signed_transaction_read_is_bound_to_network_transaction_and_actor() {
        let key = KeypairMaterial::generate("transaction-read-owner");
        let tx = transaction(key.public_key_hex.clone());
        let mut request = SignedTransactionReadRequest {
            request_id: "read-1".to_string(),
            network_id: "network-a".to_string(),
            transaction_id: tx.tx_id.clone(),
            actor_pubkey: key.public_key_hex.clone(),
            timestamp_ms: now_ms(),
            signature: String::new(),
        };
        request.signature = key.sign(&request.signing_bytes().unwrap()).unwrap();
        assert!(request.verify_for_transaction("network-a", &tx).is_ok());

        let mut wrong_network = request.clone();
        wrong_network.network_id = "network-b".to_string();
        assert!(wrong_network
            .verify_for_transaction("network-a", &tx)
            .is_err());

        let mut wrong_transaction = request.clone();
        wrong_transaction.transaction_id = "tx-b".to_string();
        assert!(wrong_transaction
            .verify_for_transaction("network-a", &tx)
            .is_err());

        let mut wrong_actor = request.clone();
        wrong_actor.actor_pubkey = "00".repeat(32);
        assert!(wrong_actor
            .verify_for_transaction("network-a", &tx)
            .is_err());
    }

    #[test]
    fn public_transaction_summary_omits_operation_errors_and_event_ids() {
        let tx = transaction("11".repeat(32));
        let summary = public_transaction_summary(&tx);
        assert!(summary.get("operation").is_none());
        assert!(summary.get("error").is_none());
        assert!(summary.get("event_ids").is_none());
        assert!(summary.get("request_id").is_none());
    }
}
