use std::sync::Arc;

use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, HeaderMap, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use bytes::Bytes;
use prost::Message;
use sha2::{Digest, Sha256};
use tracing::{info, warn};
use uuid::Uuid;

use serde::Deserialize;

use crate::{config::ProxyConfig, error::ProxyError, storage::StorageBackend};

// ── Application state ─────────────────────────────────────────────────────────

/// Shared state injected into every handler via axum `State`.
/// Cheaply cloneable because both fields are `Arc`-wrapped.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<ProxyConfig>,
    pub storage: Arc<dyn StorageBackend>,
}

// ── Router ────────────────────────────────────────────────────────────────────

pub fn build_router(state: AppState) -> Router {
    use axum::extract::DefaultBodyLimit;
    use tower_http::{cors::CorsLayer, trace::TraceLayer};

    Router::new()
        .route("/v1/flush", post(handle_flush))
        .route("/v1/health", get(handle_health))
        // Default app bundle (for single-app deployments)
        .route(
            "/v1/workflows",
            get(handle_get_bundle_default).put(handle_put_bundle_default),
        )
        // Per-app bundle (for multi-tenant deployments)
        .route(
            "/v1/workflows/:app_id",
            get(handle_get_bundle).put(handle_put_bundle),
        )
        // Dashboard read endpoints
        .route("/v1/batches", get(handle_list_batches))
        .route("/v1/batches/:batch_id/events", get(handle_get_batch_events))
        .route("/v1/stats", get(handle_stats))
        .with_state(state.clone())
        // Enforce the configured body size limit on all routes.
        .layer(DefaultBodyLimit::max(state.config.max_batch_bytes))
        .layer(CorsLayer::permissive())
        .layer(
            TraceLayer::new_for_http().make_span_with(
                |req: &Request<Body>| {
                    let request_id = req
                        .headers()
                        .get("X-Request-Id")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_owned)
                        .unwrap_or_else(|| Uuid::new_v4().to_string());
                    tracing::info_span!(
                        "http_request",
                        method  = %req.method(),
                        uri     = %req.uri(),
                        request_id,
                    )
                },
            ),
        )
}

// ── POST /v1/flush ────────────────────────────────────────────────────────────

async fn handle_flush(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<impl IntoResponse, ProxyError> {
    // Belt-and-suspenders size check (axum's DefaultBodyLimit already enforces
    // this at the framework level, but we keep the explicit check so the error
    // path is tested and the intent is documented).
    if body.len() > state.config.max_batch_bytes {
        return Err(ProxyError::BodyTooLarge);
    }

    let is_gzip = headers
        .get(header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.eq_ignore_ascii_case("gzip"))
        .unwrap_or(false);

    // Decompress (if gzip) then proto-decode the TelemetryBatch.
    let batch = if is_gzip {
        focal_core::decompress_and_decode(&body).map_err(|e| {
            warn!(error = ?e, "batch decompression/decode failed");
            use focal_core::error::FocalError;
            match e {
                FocalError::Compression(_) => ProxyError::DecompressionFailed(e.to_string()),
                _ => ProxyError::DecodeError(e.to_string()),
            }
        })?
    } else {
        focal_core::TelemetryBatch::decode(body.as_ref())
            .map_err(|e| ProxyError::DecodeError(e.to_string()))?
    };

    // Validate SHA-256 checksum when configured.
    // The SDK computes the checksum by hashing each event's encoded bytes in
    // order and storing the raw digest bytes in TelemetryBatch.checksum_sha256.
    if state.config.require_checksum && !batch.checksum_sha256.is_empty() {
        let mut hasher = Sha256::new();
        for event in &batch.events {
            let mut buf = Vec::with_capacity(event.encoded_len());
            event
                .encode(&mut buf)
                .map_err(|e| ProxyError::Internal(format!("re-encode event: {e}")))?;
            hasher.update(&buf);
        }
        let computed: Vec<u8> = hasher.finalize().to_vec();
        if computed != batch.checksum_sha256 {
            let expected_hex = hex_encode(&batch.checksum_sha256);
            let actual_hex = hex_encode(&computed);
            warn!(expected = expected_hex.as_str(), actual = actual_hex.as_str(), "checksum mismatch");
            return Err(ProxyError::ChecksumMismatch {
                expected_hex,
                actual_hex,
            });
        }
    }

    let batch_id = batch.batch_id.clone();
    let event_count = batch.events.len();

    info!(
        batch_id = batch_id.as_str(),
        event_count,
        sdk_version = batch.sdk_version.as_str(),
        flush_reason = batch.flush_reason.as_str(),
        "telemetry batch accepted"
    );

    state.storage.store_batch(&batch, &body).await?;

    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "status": "accepted",
            "batch_id": batch_id,
            "event_count": event_count,
        })),
    ))
}

// ── GET /v1/health ────────────────────────────────────────────────────────────

async fn handle_health() -> impl IntoResponse {
    Json(serde_json::json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

// ── Workflow bundle routes ────────────────────────────────────────────────────

async fn handle_get_bundle_default(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, ProxyError> {
    get_bundle_inner(&state, "default", &headers).await
}

async fn handle_put_bundle_default(
    State(state): State<AppState>,
    body: Bytes,
) -> Result<impl IntoResponse, ProxyError> {
    put_bundle_inner(&state, "default", &body).await
}

async fn handle_get_bundle(
    State(state): State<AppState>,
    Path(app_id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ProxyError> {
    get_bundle_inner(&state, &app_id, &headers).await
}

async fn handle_put_bundle(
    State(state): State<AppState>,
    Path(app_id): Path<String>,
    body: Bytes,
) -> Result<impl IntoResponse, ProxyError> {
    put_bundle_inner(&state, &app_id, &body).await
}

// ── Bundle helpers ────────────────────────────────────────────────────────────

async fn get_bundle_inner(
    state: &AppState,
    app_id: &str,
    headers: &HeaderMap,
) -> Result<Response, ProxyError> {
    let (bundle, etag) = match state.storage.get_workflow_bundle(app_id).await? {
        Some(pair) => pair,
        None => return Err(ProxyError::BundleNotFound),
    };

    // Conditional GET: return 304 if the client's cached ETag still matches.
    // ETags are sent and compared without quotes for simplicity.
    if let Some(if_none_match) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    {
        let client_etag = if_none_match.trim_matches('"');
        if client_etag == etag {
            return Ok(StatusCode::NOT_MODIFIED.into_response());
        }
    }

    // RFC 7232: ETag header value must be a quoted string.
    let quoted_etag = format!("\"{etag}\"");

    // Return JSON so the dashboard (and any REST client) can consume the bundle
    // without a proto decoder.  The ETag is also injected as a top-level field
    // so the dashboard can cache it alongside the payload.
    let mut json_value = serde_json::to_value(&bundle)
        .map_err(|e| ProxyError::Internal(format!("serialize bundle: {e}")))?;
    if let serde_json::Value::Object(ref mut map) = json_value {
        map.insert("etag".to_owned(), serde_json::Value::String(etag.clone()));
    }

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ETAG, quoted_etag)
        .body(Body::from(serde_json::to_vec(&json_value).unwrap_or_default()))
        .map_err(|e| ProxyError::Internal(format!("build bundle response: {e}")))
}

async fn put_bundle_inner(
    state: &AppState,
    app_id: &str,
    body: &[u8],
) -> Result<impl IntoResponse, ProxyError> {
    // Accept both JSON (dashboard editor) and raw proto (SDK/CLI).
    // Try JSON first; fall back to proto decode.
    let (bundle, canonical_bytes) =
        if let Ok(b) = serde_json::from_slice::<focal_core::WorkflowBundle>(body) {
            let mut proto_bytes = Vec::with_capacity(b.encoded_len());
            b.encode(&mut proto_bytes)
                .map_err(|e| ProxyError::InvalidBundleFormat(format!("re-encode JSON bundle: {e}")))?;
            (b, proto_bytes)
        } else {
            let b = focal_core::WorkflowBundle::decode(body)
                .map_err(|e| ProxyError::InvalidBundleFormat(e.to_string()))?;
            (b, body.to_vec())
        };

    let etag = state
        .storage
        .put_workflow_bundle(app_id, &bundle, &canonical_bytes)
        .await?;

    info!(
        app_id,
        bundle_version = bundle.version,
        etag = etag.as_str(),
        workflow_count = bundle.workflows.len(),
        "workflow bundle updated"
    );

    Ok((
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "ok",
            "app_id": app_id,
            "version": bundle.version,
            "etag": etag,
        })),
    ))
}

// ── Dashboard read endpoints ─────────────────────────────────────────────────

#[derive(Deserialize)]
struct BatchListQuery {
    #[serde(default = "default_limit")]
    limit: usize,
}

fn default_limit() -> usize { 50 }

async fn handle_list_batches(
    State(state): State<AppState>,
    Query(q): Query<BatchListQuery>,
) -> Result<impl IntoResponse, ProxyError> {
    let limit = q.limit.min(200);
    let batches = state.storage.list_batches(limit).await?;
    Ok(Json(batches))
}

async fn handle_get_batch_events(
    State(state): State<AppState>,
    Path(batch_id): Path<String>,
) -> Result<impl IntoResponse, ProxyError> {
    let events = state.storage.get_batch_events(&batch_id).await?;
    Ok(Json(serde_json::json!({ "batch_id": batch_id, "events": events })))
}

async fn handle_stats(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ProxyError> {
    let stats = state.storage.stats().await?;
    Ok(Json(stats))
}

// ── Utility ───────────────────────────────────────────────────────────────────

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request;
    use focal_core::{
        encode_and_compress,
        proto::{
            telemetry::{telemetry_event::Payload, LogEvent, LogSeverity, TelemetryEvent},
            workflow::WorkflowBundle,
        },
    };
    use std::collections::HashMap;
    use tower::ServiceExt; // for .oneshot()

    use crate::storage::LocalDiskStorage;

    // ── Test infrastructure ───────────────────────────────────────────────────

    struct TempDir(std::path::PathBuf);
    impl TempDir {
        fn new() -> Self {
            let p = std::env::temp_dir()
                .join(format!("focal_routes_test_{}", Uuid::new_v4()));
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn test_state(dir: &TempDir) -> AppState {
        AppState {
            config: Arc::new(ProxyConfig {
                listen_addr: "127.0.0.1:0".to_owned(),
                storage_dir: dir.0.clone(),
                max_batch_bytes: 50 * 1024 * 1024,
                require_checksum: true,
            }),
            storage: Arc::new(LocalDiskStorage::new(dir.0.clone()).unwrap()),
        }
    }

    fn sample_event(msg: &str) -> TelemetryEvent {
        TelemetryEvent {
            event_id: Uuid::new_v4().to_string(),
            payload: Some(Payload::Log(LogEvent {
                severity: LogSeverity::Info as i32,
                message: msg.to_owned(),
                attributes: HashMap::new(),
                ..Default::default()
            })),
            ..Default::default()
        }
    }

    fn sample_bundle() -> WorkflowBundle {
        WorkflowBundle {
            bundle_id: Uuid::new_v4().to_string(),
            version: 1,
            ..Default::default()
        }
    }

    // ── Tests ─────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn health_returns_ok() {
        let dir = TempDir::new();
        let app = build_router(test_state(&dir));

        let req = Request::builder()
            .uri("/v1/health")
            .body(Body::empty())
            .unwrap();

        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn flush_accepts_valid_gzip_batch() {
        let dir = TempDir::new();
        let app = build_router(test_state(&dir));

        let payload = encode_and_compress(
            vec![sample_event("hello"), sample_event("world")],
            None,
            "",
            "test",
            "0.1.0",
        )
        .unwrap();

        let req = Request::builder()
            .method("POST")
            .uri("/v1/flush")
            .header("Content-Type", "application/x-protobuf")
            .header("Content-Encoding", "gzip")
            .body(Body::from(payload.compressed_bytes.to_vec()))
            .unwrap();

        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::ACCEPTED);

        let body_bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(json["status"], "accepted");
        assert_eq!(json["event_count"], 2);
    }

    #[tokio::test]
    async fn flush_accepts_uncompressed_batch() {
        let dir = TempDir::new();
        let app = build_router(test_state(&dir));

        // Build and encode a batch without compression.
        let events = vec![sample_event("uncompressed")];
        let payload = encode_and_compress(events.clone(), None, "", "test", "0.1.0").unwrap();
        // Decompress to get the raw proto bytes.
        let raw = focal_core::decompress_and_decode(&payload.compressed_bytes).unwrap();
        let mut proto_bytes = Vec::new();
        raw.encode(&mut proto_bytes).unwrap();

        let req = Request::builder()
            .method("POST")
            .uri("/v1/flush")
            .header("Content-Type", "application/x-protobuf")
            // No Content-Encoding header → proxy treats body as raw proto
            .body(Body::from(proto_bytes))
            .unwrap();

        let resp = app.oneshot(req).await.unwrap();
        // Uncompressed batch has no checksum (we built it via decompress path)
        // so it passes checksum validation (empty checksum_sha256 is skipped).
        assert_eq!(resp.status(), StatusCode::ACCEPTED);
    }

    #[tokio::test]
    async fn flush_rejects_garbage_body() {
        let dir = TempDir::new();
        let app = build_router(test_state(&dir));

        let req = Request::builder()
            .method("POST")
            .uri("/v1/flush")
            .header("Content-Encoding", "gzip")
            .body(Body::from(b"this is not gzip".to_vec()))
            .unwrap();

        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn workflow_bundle_put_and_get_roundtrip() {
        let dir = TempDir::new();
        let app = build_router(test_state(&dir));

        let bundle = sample_bundle();
        let mut bundle_bytes = Vec::new();
        bundle.encode(&mut bundle_bytes).unwrap();

        // PUT the bundle.
        let put_req = Request::builder()
            .method("PUT")
            .uri("/v1/workflows/my-app")
            .header("Content-Type", "application/x-protobuf")
            .body(Body::from(bundle_bytes.clone()))
            .unwrap();

        let put_resp = app.clone().oneshot(put_req).await.unwrap();
        assert_eq!(put_resp.status(), StatusCode::OK);

        let put_body = axum::body::to_bytes(put_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let put_json: serde_json::Value = serde_json::from_slice(&put_body).unwrap();
        let etag = put_json["etag"].as_str().unwrap().to_owned();

        // GET the bundle.
        let get_req = Request::builder()
            .uri("/v1/workflows/my-app")
            .body(Body::empty())
            .unwrap();

        let get_resp = app.clone().oneshot(get_req).await.unwrap();
        assert_eq!(get_resp.status(), StatusCode::OK);

        // Verify the ETag header is present and quoted.
        let etag_header = get_resp
            .headers()
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert_eq!(etag_header, format!("\"{etag}\""));
    }

    #[tokio::test]
    async fn workflow_conditional_get_returns_304() {
        let dir = TempDir::new();
        let app = build_router(test_state(&dir));

        let bundle = sample_bundle();
        let mut bundle_bytes = Vec::new();
        bundle.encode(&mut bundle_bytes).unwrap();

        // PUT the bundle first.
        let put_req = Request::builder()
            .method("PUT")
            .uri("/v1/workflows")
            .body(Body::from(bundle_bytes.clone()))
            .unwrap();
        let put_resp = app.clone().oneshot(put_req).await.unwrap();
        let put_body = axum::body::to_bytes(put_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let etag = serde_json::from_slice::<serde_json::Value>(&put_body).unwrap()["etag"]
            .as_str()
            .unwrap()
            .to_owned();

        // Conditional GET with matching ETag → 304.
        let cond_req = Request::builder()
            .uri("/v1/workflows")
            .header(header::IF_NONE_MATCH, format!("\"{etag}\""))
            .body(Body::empty())
            .unwrap();
        let cond_resp = app.clone().oneshot(cond_req).await.unwrap();
        assert_eq!(cond_resp.status(), StatusCode::NOT_MODIFIED);

        // Conditional GET with a stale ETag → 200.
        let stale_req = Request::builder()
            .uri("/v1/workflows")
            .header(header::IF_NONE_MATCH, "\"stale_etag\"")
            .body(Body::empty())
            .unwrap();
        let stale_resp = app.oneshot(stale_req).await.unwrap();
        assert_eq!(stale_resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn get_missing_bundle_returns_404() {
        let dir = TempDir::new();
        let app = build_router(test_state(&dir));

        let req = Request::builder()
            .uri("/v1/workflows/nonexistent")
            .body(Body::empty())
            .unwrap();

        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }
}
