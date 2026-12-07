use crate::state::ApiAppState;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;

pub async fn healthz(State(app): State<ApiAppState>) -> impl IntoResponse {
    let report = app.backend.health_report().await;
    let healthy = report
        .get("healthy")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let storage_ok = report
        .get("storage_ok")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let wal_ok = report
        .get("wal_consistency_ok")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let eq_ok = report
        .get("equivocation_store_ok")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let code = if healthy && storage_ok && wal_ok && eq_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (code, Json(report))
}

pub async fn readyz(State(app): State<ApiAppState>) -> impl IntoResponse {
    let (ready, body) = app.backend.ready_report().await;
    let code = if ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (code, Json(body))
}

pub async fn metrics(State(app): State<ApiAppState>) -> impl IntoResponse {
    let txt = app.backend.metrics_prometheus().await;
    (
        StatusCode::OK,
        [("content-type", "text/plain; version=0.0.4; charset=utf-8")],
        txt,
    )
}

pub async fn network_info(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    Json(app.backend.network_info().await)
}

pub async fn network_status(State(app): State<ApiAppState>) -> Json<serde_json::Value> {
    Json(app.backend.network_status().await)
}

/// Serves only a manifest that verifies against this node's loaded network
/// identity and active signer set. The manifest file is public; its signing
/// keys must never be stored on this node unless it is an authorized signer.
pub async fn network_manifest(State(app): State<ApiAppState>) -> impl IntoResponse {
    let path = match std::env::var("EVECHAIN_NETWORK_MANIFEST_FILE") {
        Ok(value) if !value.trim().is_empty() => value,
        _ => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({"error":"network manifest is not configured"})),
            )
        }
    };
    let raw = match std::fs::read_to_string(path) {
        Ok(value) => value,
        Err(_) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({"error":"network manifest is unavailable"})),
            )
        }
    };
    let manifest: evechain_types::NetworkManifest = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(_) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({"error":"network manifest is malformed"})),
            )
        }
    };
    let info = app.backend.network_info().await;
    let consensus = app.backend.consensus_status().await;
    let profile = info
        .get("profile")
        .and_then(|v| v.as_str())
        .and_then(evechain_types::NetworkProfile::parse);
    let network_id = info
        .get("network_id")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let genesis = info
        .get("genesis_commitment")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let protocol = info
        .get("protocol_version")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let quorum = info
        .get("quorum_threshold_bps")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let epoch = info.get("epoch").and_then(|v| v.as_u64()).unwrap_or(0);
    let signers: Vec<evechain_types::ConsensusSigner> = consensus
        .get("signers")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let Some(profile) = profile else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"error":"node identity is incomplete"})),
        );
    };
    if quorum != manifest.quorum_threshold_bps as u64 {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(
                serde_json::json!({"error":"manifest quorum threshold does not match the running genesis"}),
            ),
        );
    }
    if let Err(error) = manifest.verify(evechain_types::NetworkManifestVerification {
        expected_profile: profile,
        expected_network_id: network_id,
        expected_genesis_commitment: genesis,
        expected_protocol_version: protocol,
        expected_signer_epoch: epoch,
        trusted_signers: &signers,
        now_ms: evechain_types::now_ms(),
    }) {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"error":error.to_string()})),
        );
    }
    (
        StatusCode::OK,
        Json(serde_json::to_value(manifest).unwrap_or(serde_json::Value::Null)),
    )
}
