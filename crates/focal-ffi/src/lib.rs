// focal-ffi: UniFFI proc-macro scaffolding + full adapter layer over focal-core.
//
// Architecture
// ─────────────
//  ┌─────────────────────────────────────────────────────────────────┐
//  │  Swift / Kotlin caller                                          │
//  └─────────────────────────┬───────────────────────────────────────┘
//                            │  uniffi-generated language bindings
//  ┌─────────────────────────▼───────────────────────────────────────┐
//  │  focal-ffi (this crate)                                         │
//  │  • uniffi::setup_scaffolding!() — extern "C" ABI               │
//  │  • Global state: OnceLock<RwLock<Option<Arc<SdkGlobalState>>>>  │
//  │  • Background tokio runtime for polling + triggered flushes     │
//  └─────────────────────────┬───────────────────────────────────────┘
//                            │  Arc<SdkCore>
//  ┌─────────────────────────▼───────────────────────────────────────┐
//  │  focal-core                                                     │
//  │  • RingBuffer, WorkflowEngine, FlushPipeline, SdkCore           │
//  └─────────────────────────────────────────────────────────────────┘

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use focal_core::error::FocalError;
use focal_core::flush::FlushPayload;
use prost::Message as _;
use focal_core::proto::telemetry::{
    telemetry_event::Payload, DeviceContext, HttpMethod as ProtoHttpMethod, LogEvent, LogSeverity,
    NetworkRequest, TelemetryEvent, UserInteraction,
};
use focal_core::{SdkConfig as CoreSdkConfig, SdkCore};
use parking_lot::RwLock;
use tracing::{error, info, warn};
use uuid::Uuid;

uniffi::setup_scaffolding!();

// ── Public types (uniffi-exported) ────────────────────────────────────────────

#[derive(Debug, Clone, uniffi::Record)]
pub struct SdkConfig {
    pub proxy_url: String,
    pub device_info: DeviceInfoRecord,
    pub ring_buffer_max_bytes: u64,
    pub sampling_rate: f64,
    pub workflow_poll_url: String,
    pub workflow_poll_interval_secs: u64,
    pub min_log_level: LogLevel,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DeviceInfoRecord {
    pub device_id: String,
    pub session_id: String,
    pub app_version: String,
    pub app_build_number: String,
    pub os_name: String,
    pub os_version: String,
    pub device_model: String,
    pub device_manufacturer: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
    Fatal,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum SdkError {
    #[error("SDK is already initialised; call sdk_stop() before calling sdk_start() again")]
    AlreadyInitialised,
    #[error("SDK is not initialised; call sdk_start() first")]
    NotInitialised,
    #[error("event payload exceeds the per-event size limit")]
    EventTooLarge,
    #[error("failed to reach the ingestion proxy")]
    FlushTransport,
    #[error("ingestion proxy rejected the flush payload")]
    FlushRejected,
    #[error("an internal SDK error occurred")]
    Internal,
}

impl From<FocalError> for SdkError {
    fn from(err: FocalError) -> Self {
        match err {
            FocalError::AlreadyInitialised => SdkError::AlreadyInitialised,
            FocalError::NotInitialised => SdkError::NotInitialised,
            FocalError::EventTooLarge { .. } => SdkError::EventTooLarge,
            FocalError::FlushTransport(_) => SdkError::FlushTransport,
            FocalError::FlushRejected { .. } => SdkError::FlushRejected,
            FocalError::FlushAlreadyInFlight => {
                // Not an error from the caller's perspective — in-flight flush
                // covers all currently buffered events.
                SdkError::Internal
            }
            _ => SdkError::Internal,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct NetworkRequestRecord {
    pub method: HttpMethod,
    pub url: String,
    pub status_code: i32,
    pub duration_ms: i64,
    pub request_body_bytes: i64,
    pub response_body_bytes: i64,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct UserInteractionRecord {
    pub interaction_type: String,
    pub element_id: String,
    pub screen_name: String,
    pub properties: HashMap<String, String>,
}

// ── Global SDK state ──────────────────────────────────────────────────────────

/// The full runtime state of the SDK, owned for the duration of a session.
struct SdkGlobalState {
    core: Arc<SdkCore>,
    /// Base URL of the ingestion proxy, e.g. "https://ingest.focal-lens.io"
    proxy_url: String,
    /// Minimum log severity; events below this are discarded at the FFI layer.
    min_log_level: i32,
    /// Dedicated single-worker background runtime used for:
    ///   • Workflow bundle polling
    ///   • Workflow-triggered async flushes (from synchronous push_event callers)
    ///
    /// `Arc` so tasks spawned on it can reference it without a lifetime bound.
    runtime: Arc<tokio::runtime::Runtime>,
    /// Shared HTTP client scoped to the background runtime.
    /// A separate client is created for flush_now (uniffi async runtime).
    bg_client: reqwest::Client,
}

/// Lazily initialised global lock.
/// `OnceLock` gives us a one-time allocation; the `RwLock` guards the Option
/// so `sdk_start` and `sdk_stop` get exclusive access while all other callers
/// take a read lock.
static GLOBAL: OnceLock<RwLock<Option<Arc<SdkGlobalState>>>> = OnceLock::new();

fn global() -> &'static RwLock<Option<Arc<SdkGlobalState>>> {
    GLOBAL.get_or_init(|| RwLock::new(None))
}

/// Acquire a reference to the global state, returning `SdkError::NotInitialised`
/// if `sdk_start()` has not been called yet.
fn get_state() -> Result<Arc<SdkGlobalState>, SdkError> {
    global()
        .read()
        .as_ref()
        .cloned()
        .ok_or(SdkError::NotInitialised)
}

// ── SDK lifecycle ──────────────────────────────────────────────────────────────

#[uniffi::export]
pub fn sdk_start(config: SdkConfig) -> Result<(), SdkError> {
    // Take the write lock for the entire initialisation sequence so that
    // concurrent calls from separate threads can't race to initialise twice.
    let mut guard = global().write();

    if guard.is_some() {
        return Err(SdkError::AlreadyInitialised);
    }

    // Validate proxy URL so the error is surfaced early with a clear message.
    if config.proxy_url.trim().is_empty() {
        error!("sdk_start: proxy_url must not be empty");
        return Err(SdkError::Internal);
    }

    // Build focal-core DeviceContext from the caller-supplied record.
    let device_context = DeviceContext {
        device_id: config.device_info.device_id.clone(),
        session_id: config.device_info.session_id.clone(),
        app_version: config.device_info.app_version.clone(),
        app_build_number: config.device_info.app_build_number.clone(),
        os_name: config.device_info.os_name.clone(),
        os_version: config.device_info.os_version.clone(),
        device_model: config.device_info.device_model.clone(),
        device_manufacturer: config.device_info.device_manufacturer.clone(),
        ..Default::default()
    };

    let core_config = CoreSdkConfig {
        ring_buffer_max_bytes: config.ring_buffer_max_bytes as usize,
        sampling_rate: config.sampling_rate,
        device_context,
    };
    let core = SdkCore::new(core_config);

    // Create a dedicated 1-worker background runtime.  Using a single worker
    // keeps CPU overhead minimal on battery-constrained mobile devices.
    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("focal-lens-bg")
            .enable_all()
            .build()
            .map_err(|e| {
                error!(error = ?e, "failed to build background runtime");
                SdkError::Internal
            })?,
    );

    // The background HTTP client is created inside the background runtime so
    // its connection pool lives on the correct reactor.
    let bg_client = runtime.block_on(async {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .connection_verbose(false)
            .build()
    }).map_err(|e| {
        error!(error = ?e, "failed to build HTTP client");
        SdkError::Internal
    })?;

    // Start background workflow bundle polling when configured.
    if !config.workflow_poll_url.is_empty() && config.workflow_poll_interval_secs > 0 {
        let core_clone = Arc::clone(&core);
        let poll_url = config.workflow_poll_url.clone();
        let poll_interval = config.workflow_poll_interval_secs;
        let client_clone = bg_client.clone();

        runtime.spawn(async move {
            poll_workflow_bundle_loop(core_clone, client_clone, poll_url, poll_interval).await;
        });
    }

    let min_log_level = log_level_to_severity(&config.min_log_level) as i32;

    *guard = Some(Arc::new(SdkGlobalState {
        core,
        proxy_url: config.proxy_url,
        min_log_level,
        runtime,
        bg_client,
    }));

    info!(
        device_id = config.device_info.device_id,
        app_version = config.device_info.app_version,
        "focal-lens SDK started"
    );
    Ok(())
}

#[uniffi::export]
pub fn sdk_stop() -> Result<(), SdkError> {
    let mut guard = global().write();
    let state = guard.take().ok_or(SdkError::NotInitialised)?;

    // Best-effort final flush: encode and upload whatever is still buffered.
    // We ignore the result so that a network error never prevents clean shutdown.
    if state.core.buffered_event_count() > 0 {
        match state.core.flush("", "sdk_stop") {
            Ok(payload) => {
                let client = state.bg_client.clone();
                let proxy_url = state.proxy_url.clone();
                // Block on the upload so the buffer is drained before we
                // destroy the runtime.
                let _ = state.runtime.block_on(upload_payload(&client, &proxy_url, payload));
            }
            Err(e) => {
                warn!(error = ?e, "final flush failed; some events may be lost");
            }
        }
    }

    // Dropping `state` here shuts down the background runtime and all tasks.
    drop(state);
    info!("focal-lens SDK stopped");
    Ok(())
}

// ── Event logging ──────────────────────────────────────────────────────────────

#[uniffi::export]
pub fn log_event(
    level: LogLevel,
    message: String,
    attributes: HashMap<String, String>,
) -> Result<(), SdkError> {
    let state = get_state()?;

    // Fast-path severity filter: discard events below the configured minimum
    // before they ever reach the ring buffer lock.
    let severity = log_level_to_severity(&level);
    if (severity as i32) < state.min_log_level {
        return Ok(());
    }

    let event = TelemetryEvent {
        event_id: Uuid::new_v4().to_string(),
        occurred_at: Some(now_as_proto_timestamp()),
        monotonic_ns: monotonic_ns(),
        payload: Some(Payload::Log(LogEvent {
            severity: severity as i32,
            message,
            attributes,
            ..Default::default()
        })),
        ..Default::default()
    };

    let actions = state.core.push_event(event).map_err(SdkError::from)?;
    dispatch_triggered_actions(&state, actions);
    Ok(())
}

#[uniffi::export]
pub fn log_network_request(request: NetworkRequestRecord) -> Result<(), SdkError> {
    let state = get_state()?;

    let event = TelemetryEvent {
        event_id: Uuid::new_v4().to_string(),
        occurred_at: Some(now_as_proto_timestamp()),
        monotonic_ns: monotonic_ns(),
        payload: Some(Payload::NetworkRequest(NetworkRequest {
            method: map_http_method(&request.method) as i32,
            url: request.url,
            status_code: request.status_code,
            duration_ms: request.duration_ms,
            request_body_bytes: request.request_body_bytes,
            response_body_bytes: request.response_body_bytes,
            error_message: request.error_message.unwrap_or_default(),
            ..Default::default()
        })),
        ..Default::default()
    };

    let actions = state.core.push_event(event).map_err(SdkError::from)?;
    dispatch_triggered_actions(&state, actions);
    Ok(())
}

#[uniffi::export]
pub fn log_user_interaction(interaction: UserInteractionRecord) -> Result<(), SdkError> {
    let state = get_state()?;

    let event = TelemetryEvent {
        event_id: Uuid::new_v4().to_string(),
        occurred_at: Some(now_as_proto_timestamp()),
        monotonic_ns: monotonic_ns(),
        payload: Some(Payload::UserInteraction(UserInteraction {
            r#type: map_interaction_type(&interaction.interaction_type),
            element_id: interaction.element_id,
            screen_name: interaction.screen_name,
            properties: interaction.properties,
            ..Default::default()
        })),
        ..Default::default()
    };

    let actions = state.core.push_event(event).map_err(SdkError::from)?;
    dispatch_triggered_actions(&state, actions);
    Ok(())
}

// ── Flush ──────────────────────────────────────────────────────────────────────

/// Drain the buffer, encode + compress, and POST to the ingestion proxy.
///
/// Runs on the uniffi-managed tokio runtime; the HTTP call uses a fresh client
/// scoped to that runtime to avoid cross-runtime connection-pool confusion.
#[uniffi::export]
pub async fn flush_now() -> Result<(), SdkError> {
    let state = get_state()?;

    let payload = state.core.flush("", "manual").map_err(SdkError::from)?;

    // Fresh client scoped to the uniffi async runtime.
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| {
            error!(error = ?e, "failed to build flush HTTP client");
            SdkError::Internal
        })?;

    upload_payload(&client, &state.proxy_url, payload).await
}

// ── Workflow bundles ───────────────────────────────────────────────────────────

#[uniffi::export]
pub fn apply_workflow_bundle_json(bundle_json: String) -> Result<(), SdkError> {
    use focal_core::proto::workflow::WorkflowBundle;

    let state = get_state()?;

    // Accept either proto3 JSON (serde) or raw base64-encoded proto bytes.
    // Try JSON first; on failure fall back to base64-encoded proto.
    let bundle: WorkflowBundle = if let Ok(b) = serde_json::from_str::<WorkflowBundle>(&bundle_json) {
        b
    } else {
        let bytes = base64_decode(&bundle_json).map_err(|e| {
            error!(error = %e, "workflow bundle is neither valid JSON nor valid base64");
            SdkError::Internal
        })?;
        WorkflowBundle::decode(bytes.as_slice()).map_err(|e| {
            error!(error = ?e, "workflow bundle proto decode failed");
            SdkError::Internal
        })?
    };

    state.core.apply_workflow_bundle(bundle).map_err(SdkError::from)
}

// ── Introspection ──────────────────────────────────────────────────────────────

#[uniffi::export]
pub fn buffered_event_count() -> u64 {
    global()
        .read()
        .as_ref()
        .map_or(0, |s| s.core.buffered_event_count() as u64)
}

#[uniffi::export]
pub fn buffered_byte_size() -> u64 {
    global()
        .read()
        .as_ref()
        .map_or(0, |s| s.core.buffered_byte_size() as u64)
}

// ── HTTP upload helper ────────────────────────────────────────────────────────

async fn upload_payload(
    client: &reqwest::Client,
    proxy_url: &str,
    payload: FlushPayload,
) -> Result<(), SdkError> {
    // Normalise the proxy URL so callers don't need to worry about trailing slashes.
    let url = format!("{}/v1/flush", proxy_url.trim_end_matches('/'));

    let response = client
        .post(&url)
        .header("Content-Type", "application/x-protobuf")
        .header("Content-Encoding", "gzip")
        .header("X-Focal-Batch-Id", &payload.batch_id)
        .header("X-Focal-Event-Count", payload.event_count.to_string())
        .header("X-Focal-SDK-Version", focal_core::sdk::SDK_VERSION)
        .body(payload.compressed_bytes.to_vec())
        .send()
        .await
        .map_err(|e| {
            error!(error = ?e, url, "flush transport error");
            SdkError::FlushTransport
        })?;

    if response.status().is_success() {
        info!(
            batch_id = payload.batch_id,
            event_count = payload.event_count,
            uncompressed_bytes = payload.uncompressed_size,
            "flush acknowledged by proxy"
        );
        Ok(())
    } else {
        let status = response.status().as_u16();
        let body = response
            .text()
            .await
            .unwrap_or_else(|_| "<unreadable>".to_owned());
        error!(status, body = body.as_str(), url, "proxy rejected flush payload");
        Err(SdkError::FlushRejected)
    }
}

// ── Workflow-triggered actions ────────────────────────────────────────────────

/// Dispatch any actions that the workflow engine decided to fire after a push.
///
/// `SetSamplingRate` and `TagSession` are handled by `SdkCore` itself before
/// the actions reach here.  We handle `FlushBuffer` by spawning an async task
/// on the background runtime so the calling thread is never blocked.
fn dispatch_triggered_actions(
    state: &Arc<SdkGlobalState>,
    actions: Vec<focal_core::engine::TriggeredAction>,
) {
    use focal_core::engine::TriggeredAction;
    for action in actions {
        match action {
            TriggeredAction::FlushBuffer {
                workflow_id,
                clear_after_flush: _,
            } => {
                let core = Arc::clone(&state.core);
                let client = state.bg_client.clone();
                let proxy_url = state.proxy_url.clone();

                state.runtime.spawn(async move {
                    match core.flush(&workflow_id, "threshold") {
                        Ok(payload) => {
                            if let Err(e) = upload_payload(&client, &proxy_url, payload).await {
                                error!(
                                    error = ?e,
                                    workflow_id,
                                    "workflow-triggered flush upload failed"
                                );
                            }
                        }
                        Err(FocalError::FlushAlreadyInFlight) => {
                            // Another flush is covering the buffer — this is fine.
                        }
                        Err(e) => {
                            error!(error = ?e, workflow_id, "workflow-triggered flush encode failed");
                        }
                    }
                });
            }
            TriggeredAction::PauseCollection { duration } => {
                let core = Arc::clone(&state.core);
                state.runtime.spawn(async move {
                    core.set_sampling_rate(0.0);
                    if let Some(dur) = duration {
                        tokio::time::sleep(dur).await;
                        core.set_sampling_rate(1.0);
                        info!("collection resumed after pause");
                    }
                });
            }
            TriggeredAction::ResumeCollection => {
                state.core.set_sampling_rate(1.0);
            }
            // SetSamplingRate and TagSession are handled inside SdkCore::push_event.
            _ => {}
        }
    }
}

// ── Background workflow bundle polling ────────────────────────────────────────

async fn poll_workflow_bundle_loop(
    core: Arc<SdkCore>,
    client: reqwest::Client,
    poll_url: String,
    interval_secs: u64,
) {
    // Track the ETag from the last successful response for conditional GETs.
    let mut etag: Option<String> = None;
    let mut interval = tokio::time::interval(Duration::from_secs(interval_secs));
    // The first tick fires immediately; skip it so we don't poll at startup
    // before the app has finished initialising.
    interval.tick().await;

    loop {
        interval.tick().await;

        match fetch_workflow_bundle(&client, &poll_url, etag.as_deref()).await {
            PollResult::Updated { bundle, new_etag } => {
                etag = new_etag;
                let version = bundle.version;
                match core.apply_workflow_bundle(bundle) {
                    Ok(()) => info!(version, "workflow bundle updated"),
                    Err(focal_core::error::FocalError::StaleWorkflowBundle { .. }) => {
                        // Server sent an older version — treat as a no-op.
                    }
                    Err(e) => warn!(error = ?e, "failed to apply workflow bundle"),
                }
            }
            PollResult::NotModified => {
                // ETag matched; bundle unchanged.
            }
            PollResult::Error(e) => {
                warn!(error = ?e, url = poll_url.as_str(), "workflow bundle poll failed");
            }
        }
    }
}

enum PollResult {
    Updated {
        bundle: focal_core::proto::workflow::WorkflowBundle,
        new_etag: Option<String>,
    },
    NotModified,
    Error(String),
}

async fn fetch_workflow_bundle(
    client: &reqwest::Client,
    url: &str,
    etag: Option<&str>,
) -> PollResult {
    use focal_core::proto::workflow::WorkflowBundle;

    let mut builder = client
        .get(url)
        .header("Accept", "application/x-protobuf");

    if let Some(tag) = etag {
        builder = builder.header("If-None-Match", tag);
    }

    let response = match builder.send().await {
        Ok(r) => r,
        Err(e) => return PollResult::Error(e.to_string()),
    };

    if response.status().as_u16() == 304 {
        return PollResult::NotModified;
    }

    if !response.status().is_success() {
        return PollResult::Error(format!("HTTP {}", response.status()));
    }

    let new_etag = response
        .headers()
        .get("ETag")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);

    let bytes = match response.bytes().await {
        Ok(b) => b,
        Err(e) => return PollResult::Error(e.to_string()),
    };

    match WorkflowBundle::decode(bytes.as_ref()) {
        Ok(bundle) => PollResult::Updated { bundle, new_etag },
        Err(e) => PollResult::Error(format!("proto decode: {e}")),
    }
}

// ── Mapping helpers ───────────────────────────────────────────────────────────

fn log_level_to_severity(level: &LogLevel) -> LogSeverity {
    match level {
        LogLevel::Trace => LogSeverity::Trace,
        LogLevel::Debug => LogSeverity::Debug,
        LogLevel::Info => LogSeverity::Info,
        LogLevel::Warn => LogSeverity::Warn,
        LogLevel::Error => LogSeverity::Error,
        LogLevel::Fatal => LogSeverity::Fatal,
    }
}

fn map_http_method(method: &HttpMethod) -> ProtoHttpMethod {
    match method {
        HttpMethod::Get => ProtoHttpMethod::Get,
        HttpMethod::Post => ProtoHttpMethod::Post,
        HttpMethod::Put => ProtoHttpMethod::Put,
        HttpMethod::Patch => ProtoHttpMethod::Patch,
        HttpMethod::Delete => ProtoHttpMethod::Delete,
        HttpMethod::Head => ProtoHttpMethod::Head,
        HttpMethod::Options => ProtoHttpMethod::Options,
    }
}

fn map_interaction_type(s: &str) -> i32 {
    use focal_core::proto::telemetry::user_interaction::InteractionType;
    let t = match s.to_lowercase().as_str() {
        "tap" => InteractionType::Tap,
        "double_tap" | "doubletap" => InteractionType::DoubleTap,
        "long_press" | "longpress" => InteractionType::LongPress,
        "swipe" => InteractionType::Swipe,
        "pinch" => InteractionType::Pinch,
        "scroll" => InteractionType::Scroll,
        "focus" => InteractionType::Focus,
        "blur" => InteractionType::Blur,
        "navigation" => InteractionType::Navigation,
        _ => InteractionType::Unspecified,
    };
    t as i32
}

// ── Time helpers ──────────────────────────────────────────────────────────────

fn now_as_proto_timestamp() -> prost_wkt_types::Timestamp {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    prost_wkt_types::Timestamp {
        seconds: dur.as_secs() as i64,
        nanos: dur.subsec_nanos() as i32,
    }
}

fn monotonic_ns() -> i64 {
    // std::time::Instant is monotonic but its absolute value is meaningless;
    // we store nanoseconds elapsed since some unspecified epoch.  The server
    // uses this only for within-session ordering, not wall-clock comparisons.
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    let start = START.get_or_init(std::time::Instant::now);
    start.elapsed().as_nanos() as i64
}

// ── Base64 helper ─────────────────────────────────────────────────────────────

fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    // Use the standard alphabet; strip whitespace first.
    let s = s.split_whitespace().collect::<String>();
    // Manual MIME base64 decode using only std.
    // We use a simple 4-byte → 3-byte lookup to avoid adding a dep.
    let chars: Vec<u8> = s
        .chars()
        .filter_map(|c| {
            match c {
                'A'..='Z' => Some(c as u8 - b'A'),
                'a'..='z' => Some(c as u8 - b'a' + 26),
                '0'..='9' => Some(c as u8 - b'0' + 52),
                '+' => Some(62),
                '/' => Some(63),
                '=' => Some(255), // padding sentinel
                _ => None,
            }
        })
        .collect();

    if chars.len() % 4 != 0 {
        return Err("invalid base64: length not a multiple of 4".into());
    }

    let mut out = Vec::with_capacity(chars.len() / 4 * 3);
    for chunk in chars.chunks(4) {
        let a = chunk[0] as u32;
        let b = chunk[1] as u32;
        let c = chunk[2] as u32;
        let d = chunk[3] as u32;
        if a == 255 || b == 255 {
            return Err("invalid base64: unexpected padding".into());
        }
        out.push(((a << 2) | (b >> 4)) as u8);
        if c != 255 {
            out.push(((b << 4) | (c >> 2)) as u8);
        }
        if d != 255 {
            out.push(((c << 6) | d) as u8);
        }
    }
    Ok(out)
}

// ── Tests ──────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // The global SDK state is shared across the process.  Rust's test harness
    // runs tests in parallel by default, so we use a process-wide serial lock
    // to ensure each test gets exclusive access to the global state.
    fn serial_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
        LOCK.get_or_init(|| std::sync::Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn test_config(proxy_url: &str) -> SdkConfig {
        SdkConfig {
            proxy_url: proxy_url.to_owned(),
            device_info: DeviceInfoRecord {
                device_id: Uuid::new_v4().to_string(),
                session_id: Uuid::new_v4().to_string(),
                app_version: "1.0.0".to_owned(),
                app_build_number: "42".to_owned(),
                os_name: "TestOS".to_owned(),
                os_version: "14.0".to_owned(),
                device_model: "TestDevice".to_owned(),
                device_manufacturer: "TestCo".to_owned(),
            },
            ring_buffer_max_bytes: 5 * 1024 * 1024,
            sampling_rate: 1.0,
            workflow_poll_url: String::new(),
            workflow_poll_interval_secs: 0,
            min_log_level: LogLevel::Trace,
        }
    }

    /// Reset global state between tests.
    fn reset() {
        let mut guard = global().write();
        *guard = None;
    }

    #[test]
    fn start_and_stop_lifecycle() {
        let _lock = serial_lock();
        reset();
        sdk_start(test_config("http://localhost:8080")).unwrap();
        assert!(get_state().is_ok());
        sdk_stop().unwrap();
        assert!(matches!(get_state(), Err(SdkError::NotInitialised)));
    }

    #[test]
    fn double_start_returns_error() {
        let _lock = serial_lock();
        reset();
        sdk_start(test_config("http://localhost:8080")).unwrap();
        let result = sdk_start(test_config("http://localhost:8080"));
        assert!(matches!(result, Err(SdkError::AlreadyInitialised)));
        reset();
    }

    #[test]
    fn stop_without_start_returns_error() {
        let _lock = serial_lock();
        reset();
        let result = sdk_stop();
        assert!(matches!(result, Err(SdkError::NotInitialised)));
    }

    #[test]
    fn log_event_increments_buffer() {
        let _lock = serial_lock();
        reset();
        sdk_start(test_config("http://localhost:8080")).unwrap();

        log_event(LogLevel::Info, "hello".into(), HashMap::new()).unwrap();
        log_event(LogLevel::Error, "world".into(), HashMap::new()).unwrap();

        assert_eq!(buffered_event_count(), 2);
        reset();
    }

    #[test]
    fn min_log_level_filters_events() {
        let _lock = serial_lock();
        reset();
        let mut config = test_config("http://localhost:8080");
        config.min_log_level = LogLevel::Error;
        sdk_start(config).unwrap();

        log_event(LogLevel::Debug, "filtered".into(), HashMap::new()).unwrap();
        log_event(LogLevel::Info, "filtered".into(), HashMap::new()).unwrap();
        log_event(LogLevel::Warn, "filtered".into(), HashMap::new()).unwrap();
        log_event(LogLevel::Error, "kept".into(), HashMap::new()).unwrap();
        log_event(LogLevel::Fatal, "kept".into(), HashMap::new()).unwrap();

        assert_eq!(
            buffered_event_count(),
            2,
            "only Error and Fatal should pass the min_log_level filter"
        );
        reset();
    }

    #[test]
    fn log_network_request_increments_buffer() {
        let _lock = serial_lock();
        reset();
        sdk_start(test_config("http://localhost:8080")).unwrap();

        log_network_request(NetworkRequestRecord {
            method: HttpMethod::Get,
            url: "https://api.example.com/v1/data".to_owned(),
            status_code: 200,
            duration_ms: 142,
            request_body_bytes: 0,
            response_body_bytes: 512,
            error_message: None,
        })
        .unwrap();

        assert_eq!(buffered_event_count(), 1);
        reset();
    }

    #[test]
    fn log_user_interaction_increments_buffer() {
        let _lock = serial_lock();
        reset();
        sdk_start(test_config("http://localhost:8080")).unwrap();

        log_user_interaction(UserInteractionRecord {
            interaction_type: "tap".to_owned(),
            element_id: "btn_checkout".to_owned(),
            screen_name: "CartScreen".to_owned(),
            properties: HashMap::from([("item_count".into(), "3".into())]),
        })
        .unwrap();

        assert_eq!(buffered_event_count(), 1);
        reset();
    }

    #[test]
    fn buffered_byte_size_is_nonzero_after_push() {
        let _lock = serial_lock();
        reset();
        sdk_start(test_config("http://localhost:8080")).unwrap();
        log_event(LogLevel::Info, "measure me".into(), HashMap::new()).unwrap();
        assert!(buffered_byte_size() > 0);
        reset();
    }

    #[test]
    fn base64_decode_roundtrip() {
        let original = b"focal-lens SDK test payload";
        let encoded = {
            let alphabet =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut out = String::new();
            for chunk in original.chunks(3) {
                let b0 = chunk[0] as u32;
                let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
                let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
                out.push(alphabet[((b0 >> 2) & 0x3f) as usize] as char);
                out.push(alphabet[((b0 << 4 | b1 >> 4) & 0x3f) as usize] as char);
                if chunk.len() > 1 {
                    out.push(alphabet[((b1 << 2 | b2 >> 6) & 0x3f) as usize] as char);
                } else {
                    out.push('=');
                }
                if chunk.len() > 2 {
                    out.push(alphabet[(b2 & 0x3f) as usize] as char);
                } else {
                    out.push('=');
                }
            }
            out
        };
        let decoded = base64_decode(&encoded).unwrap();
        assert_eq!(decoded, original);
    }
}
