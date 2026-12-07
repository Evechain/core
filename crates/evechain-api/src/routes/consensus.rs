use crate::state::ApiAppState;
use axum::extract::State;
use axum::Json;

pub async fn consensus_status(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    Json(app.backend.consensus_status().await)
}

pub async fn list_certificates(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    let state = app.backend.state_snapshot().await;
    let certs: Vec<_> = state.certificates.values().collect();
    Json(serde_json::json!({
        "count": certs.len(),
        "certificates": certs,
    }))
}

pub async fn list_equivocations(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    let evidence = app.backend.list_equivocations().await;
    Json(serde_json::json!({
        "count": evidence.len(),
        "equivocations": evidence,
    }))
}

/// Verify the append-only signer membership chain against the genesis signer set.
pub async fn signer_membership_history(
    State(app): State<ApiAppState>,
) -> impl axum::response::IntoResponse {
    let state = app.backend.state_snapshot().await;
    let status = app.backend.consensus_status().await;
    let genesis_signers: Vec<evechain_types::ConsensusSigner> =
        match status.get("genesis_signers").and_then(|value| {
            serde_json::from_value::<Vec<evechain_types::ConsensusSigner>>(value.clone()).ok()
        }) {
            Some(signers) if !signers.is_empty() => signers,
            _ => {
                return (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    axum::Json(serde_json::json!({
                        "verified": false,
                        "error": "genesis signer trust anchor is unavailable"
                    })),
                );
            }
        };
    let genesis_epoch = status
        .get("genesis_epoch")
        .and_then(|value| value.as_u64())
        .unwrap_or(0);
    if genesis_epoch == 0 {
        return (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(serde_json::json!({
                "verified": false,
                "error": "genesis signer epoch is unavailable"
            })),
        );
    }

    let context = match evechain_types::ConsensusVerificationContext::new(
        state.network_id.clone(),
        state.genesis_commitment.clone(),
        state.protocol_version.clone(),
        None,
        state.consensus_parameters.clone(),
    ) {
        Ok(context) => context,
        Err(error) => {
            return (
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                axum::Json(serde_json::json!({
                    "verified": false,
                    "error": error.to_string()
                })),
            );
        }
    };
    let target_hash = match evechain_types::compute_signer_set_hash(&state.signers) {
        Ok(hash) => hash,
        Err(error) => {
            return (
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                axum::Json(serde_json::json!({
                    "verified": false,
                    "error": error.to_string()
                })),
            );
        }
    };
    let verification = evechain_core::consensus_gate::verify_membership_chain_from_genesis(
        &genesis_signers,
        genesis_epoch,
        &context,
        &state.signer_membership_history,
        state.signer_epoch,
        &target_hash,
        &state.signers,
    );
    match verification {
        Ok(replayed_signers) if replayed_signers == state.signers => (
            axum::http::StatusCode::OK,
            axum::Json(serde_json::json!({
                "verified": true,
                "network_id": state.network_id,
                "genesis_commitment": state.genesis_commitment,
                "genesis_epoch": genesis_epoch,
                "current_epoch": state.signer_epoch,
                "current_signer_set_hash": target_hash,
                "consensus_parameters_hash": state.consensus_parameters_hash,
                "transition_count": state.signer_membership_history.len(),
                "transitions": state.signer_membership_history
            })),
        ),
        Ok(_) => (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(serde_json::json!({
                "verified": false,
                "error": "membership replay differs from the current signer set"
            })),
        ),
        Err(error) => (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(serde_json::json!({
                "verified": false,
                "error": error.to_string()
            })),
        ),
    }
}
