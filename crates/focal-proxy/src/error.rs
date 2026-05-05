use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProxyError {
    #[error("request body exceeds the maximum allowed size")]
    BodyTooLarge,

    #[error("gzip decompression failed: {0}")]
    DecompressionFailed(String),

    #[error("protobuf decode failed: {0}")]
    DecodeError(String),

    #[error("checksum mismatch: expected {expected_hex}, got {actual_hex}")]
    ChecksumMismatch {
        expected_hex: String,
        actual_hex: String,
    },

    #[error("storage operation failed: {0}")]
    StorageFailed(String),

    #[error("workflow bundle not found for this app_id")]
    BundleNotFound,

    #[error("invalid workflow bundle: {0}")]
    InvalidBundleFormat(String),

    #[error("internal proxy error: {0}")]
    Internal(String),
}

impl IntoResponse for ProxyError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            ProxyError::BodyTooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "BODY_TOO_LARGE"),
            ProxyError::DecompressionFailed(_) => {
                (StatusCode::BAD_REQUEST, "DECOMPRESSION_FAILED")
            }
            ProxyError::DecodeError(_) => (StatusCode::BAD_REQUEST, "DECODE_ERROR"),
            ProxyError::ChecksumMismatch { .. } => (StatusCode::BAD_REQUEST, "CHECKSUM_MISMATCH"),
            ProxyError::StorageFailed(_) => {
                (StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_FAILED")
            }
            ProxyError::BundleNotFound => (StatusCode::NOT_FOUND, "BUNDLE_NOT_FOUND"),
            ProxyError::InvalidBundleFormat(_) => {
                (StatusCode::BAD_REQUEST, "INVALID_BUNDLE_FORMAT")
            }
            ProxyError::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR"),
        };

        let body = Json(serde_json::json!({
            "error": {
                "code": code,
                "message": self.to_string(),
            }
        }));
        (status, body).into_response()
    }
}
