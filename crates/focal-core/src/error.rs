use thiserror::Error;

/// All errors that can originate from the focal-core crate.
///
/// Variants are non-exhaustive so callers must use a catch-all arm when
/// pattern-matching; this lets us add variants in future phases without
/// breaking downstream crates.
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum FocalError {
    // ── Ring buffer errors ────────────────────────────────────────────────────

    /// The caller attempted to push an event whose serialised size exceeds the
    /// per-event cap (default 256 KiB).  The event is rejected; the buffer
    /// is not modified.
    #[error("event exceeds maximum per-event size: {size_bytes} bytes (limit: {limit_bytes})")]
    EventTooLarge { size_bytes: usize, limit_bytes: usize },

    /// The buffer's total memory ceiling was hit.  The oldest event was evicted
    /// to make room — this error is informational, not fatal.
    #[error("ring buffer full; oldest event evicted to accommodate new write")]
    BufferEviction,

    // ── Encoding / serialisation errors ──────────────────────────────────────

    /// prost failed to encode a protobuf message.
    #[error("protobuf encode error: {0}")]
    ProtoEncode(#[from] prost::EncodeError),

    /// prost failed to decode a protobuf message.
    #[error("protobuf decode error: {0}")]
    ProtoDecode(#[from] prost::DecodeError),

    /// serde_json serialisation or deserialisation failed.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// gzip compression or decompression failed.
    #[error("compression error: {0}")]
    Compression(std::io::Error),

    // ── Workflow engine errors ────────────────────────────────────────────────

    /// A workflow bundle arrived whose `version` is not greater than the
    /// version currently loaded.  The bundle is rejected without applying.
    #[error("stale workflow bundle: incoming version {incoming} <= current {current}")]
    StaleWorkflowBundle { incoming: i64, current: i64 },

    /// The SHA-256 checksum of the received workflow bundle does not match the
    /// `checksum_sha256` field in the bundle envelope.
    #[error("workflow bundle checksum mismatch")]
    WorkflowChecksumMismatch,

    /// A condition referenced an unrecognised or unsupported field.
    #[error("unsupported condition field: {field_value}")]
    UnsupportedConditionField { field_value: i32 },

    /// A condition referenced an unrecognised or unsupported operator.
    #[error("unsupported condition operator: {operator_value}")]
    UnsupportedConditionOperator { operator_value: i32 },

    /// The regex pattern in a MATCHES_REGEX condition is invalid.
    #[error("invalid regex pattern '{pattern}': {reason}")]
    InvalidRegex {
        pattern: String,
        reason: String,
    },

    // ── Flush errors ─────────────────────────────────────────────────────────

    /// The HTTP request to the ingestion proxy failed at the transport level
    /// (DNS, TLS, timeout).
    #[error("flush transport error: {0}")]
    FlushTransport(String),

    /// The ingestion proxy returned a non-2xx status code.
    #[error("flush rejected by proxy: HTTP {status_code} — {body}")]
    FlushRejected { status_code: u16, body: String },

    /// A flush is already in-flight; the new flush was coalesced into it.
    #[error("flush already in-flight; new flush coalesced")]
    FlushAlreadyInFlight,

    // ── SDK lifecycle errors ──────────────────────────────────────────────────

    /// `EdgeSdk::start()` was called more than once without an intervening
    /// `EdgeSdk::stop()`.
    #[error("SDK is already initialised; call stop() before calling start() again")]
    AlreadyInitialised,

    /// An operation was attempted before `EdgeSdk::start()` was called.
    #[error("SDK is not initialised; call EdgeSdk::start() first")]
    NotInitialised,

    // ── Generic fallback ──────────────────────────────────────────────────────

    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

pub type FocalResult<T> = Result<T, FocalError>;
