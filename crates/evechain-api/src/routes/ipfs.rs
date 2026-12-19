use crate::authentication::constant_time_eq;
use crate::errors::{ApiError, ApiResult};
use crate::state::ApiAppState;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;

fn verify_upload_token(headers: &HeaderMap) -> ApiResult<()> {
    let expected = std::env::var("EVECHAIN_IPFS_UPLOAD_TOKEN")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| value.len() >= 32)
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "IPFS_UPLOAD_AUTH_UNCONFIGURED",
                "IPFS uploads require EVECHAIN_IPFS_UPLOAD_TOKEN to be configured with at least 32 characters",
            )
        })?;
    let provided = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .trim()
                .strip_prefix("Bearer ")
                .or_else(|| value.trim().strip_prefix("bearer "))
        })
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::UNAUTHORIZED,
                "IPFS_UPLOAD_TOKEN_REQUIRED",
                "upload requires Authorization: Bearer <token>",
            )
        })?;
    if !constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "IPFS_UPLOAD_TOKEN_INVALID",
            "invalid IPFS upload token",
        ));
    }
    Ok(())
}

pub async fn ipfs_status(State(app): State<ApiAppState>) -> impl IntoResponse {
    if app.ipfs_config_error.is_some() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({
                "enabled": false,
                "ready": false,
                "error": "IPFS configuration is invalid; inspect node logs"
            })),
        );
    }
    let Some(pool) = app.ipfs else {
        return (
            StatusCode::OK,
            Json(serde_json::json!({
                "enabled": false,
                "ready": false,
                "reason": "EVECHAIN_IPFS_API_URLS is not configured"
            })),
        );
    };
    let status = pool.status().await;
    let code = if status.ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (code, Json(serde_json::to_value(status).unwrap_or_default()))
}

pub async fn upload_ipfs(
    State(app): State<ApiAppState>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<impl IntoResponse> {
    verify_upload_token(&headers)?;
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if !content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .eq_ignore_ascii_case("application/octet-stream")
    {
        return Err(ApiError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "IPFS_CONTENT_TYPE_INVALID",
            "upload Content-Type must be application/octet-stream",
        ));
    }
    if body.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "IPFS_EMPTY_CONTENT",
            "upload body cannot be empty",
        ));
    }
    let pool = app.ipfs.ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "IPFS_NOT_CONFIGURED",
            "IPFS storage is not configured on this node",
        )
    })?;
    let receipt = pool
        .upload(&body, "content.bin")
        .await
        .map_err(|error| match error {
            evechain_ipfs::IpfsError::TooLarge { .. } => ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "IPFS_CONTENT_TOO_LARGE",
                "content exceeds the configured IPFS upload limit",
            ),
            evechain_ipfs::IpfsError::InvalidCid | evechain_ipfs::IpfsError::CidMismatch => {
                ApiError::new(
                    StatusCode::BAD_GATEWAY,
                    "IPFS_CONTENT_ADDRESS_INVALID",
                    "Kubo replicas did not return a consistent content identifier",
                )
            }
            _ => ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "IPFS_REPLICATION_FAILED",
                "content was not pinned on the required number of IPFS replicas",
            ),
        })?;
    Ok((StatusCode::CREATED, Json(receipt)))
}

pub async fn get_ipfs(
    State(app): State<ApiAppState>,
    Path(cid): Path<String>,
) -> ApiResult<impl IntoResponse> {
    if !evechain_ipfs::is_cid_v1(&cid) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "IPFS_CID_INVALID",
            "expected a CIDv1 base32 content identifier",
        ));
    }
    let pool = app.ipfs.ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "IPFS_NOT_CONFIGURED",
            "IPFS storage is not configured on this node",
        )
    })?;
    let content = pool.get(&cid).await.map_err(|error| match error {
        evechain_ipfs::IpfsError::TooLarge { .. } => ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "IPFS_CONTENT_TOO_LARGE",
            "content exceeds the configured retrieval limit",
        ),
        _ => ApiError::new(
            StatusCode::NOT_FOUND,
            "IPFS_CONTENT_UNAVAILABLE",
            "content is not available from the configured IPFS replicas",
        ),
    })?;
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/octet-stream")],
        content,
    ))
}
