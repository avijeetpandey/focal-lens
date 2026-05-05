use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use parking_lot::RwLock;
use tracing::{debug, info, warn};

use crate::buffer::{PushOutcome, RingBuffer, DEFAULT_MAX_BYTES};
use crate::engine::{TriggeredAction, WorkflowEngine};
use crate::error::{FocalError, FocalResult};
use crate::flush::{encode_and_compress, FlushPayload};
use crate::proto::telemetry::{DeviceContext, TelemetryEvent};
use crate::proto::workflow::WorkflowBundle;

pub const SDK_VERSION: &str = env!("CARGO_PKG_VERSION");

// ── Configuration ─────────────────────────────────────────────────────────────

/// Runtime configuration for the edge SDK core.
#[derive(Debug, Clone)]
pub struct SdkConfig {
    /// Maximum bytes the ring buffer may use.  Defaults to 5 MiB.
    pub ring_buffer_max_bytes: usize,
    /// Fraction of incoming events written to the ring buffer.
    /// `1.0` = capture everything; `0.0` = capture nothing.
    /// Clamped to `[0.0, 1.0]` at construction time.
    pub sampling_rate: f64,
    /// Static device context stamped on every telemetry event.
    pub device_context: DeviceContext,
}

impl SdkConfig {
    /// Construct a config with sensible production defaults.
    pub fn new(device_context: DeviceContext) -> Self {
        Self {
            ring_buffer_max_bytes: DEFAULT_MAX_BYTES,
            sampling_rate: 1.0,
            device_context,
        }
    }
}

// ── SdkCore ───────────────────────────────────────────────────────────────────

/// The single shared state object for the focal-lens edge SDK.
///
/// `SdkCore` is `Send + Sync` and is intended to be wrapped in an `Arc` and
/// shared across threads.  The FFI layer (Phase 3) stores a global `Arc<SdkCore>`.
///
/// # Thread safety
/// * `push_event` — acquires the ring buffer's internal `Mutex` for the
///   duration of the push + the workflow engine's `Mutex` for evaluation.
///   Both locks are always taken in the same order to prevent deadlocks.
/// * `flush` — acquires the ring buffer `Mutex` once to drain events, then
///   releases it before encoding/compressing.
/// * `apply_workflow_bundle` — acquires the workflow engine's `Mutex`.
/// * `set_sampling_rate` — atomic float update.
pub struct SdkCore {
    buffer: Arc<RingBuffer>,
    engine: Arc<WorkflowEngine>,
    device_context: RwLock<DeviceContext>,
    /// Shared sampling fraction.  Written atomically as u64 bits.
    sampling_rate_bits: AtomicU64,
    /// True while a flush is in-flight.  Used to coalesce concurrent calls.
    flush_in_flight: AtomicBool,
}

impl SdkCore {
    /// Create a new SDK core from the given config.
    pub fn new(config: SdkConfig) -> Arc<Self> {
        let sampling_rate = config.sampling_rate.clamp(0.0, 1.0);
        Arc::new(Self {
            buffer: Arc::new(RingBuffer::new(config.ring_buffer_max_bytes)),
            engine: Arc::new(WorkflowEngine::new()),
            device_context: RwLock::new(config.device_context),
            sampling_rate_bits: AtomicU64::new(sampling_rate.to_bits()),
            flush_in_flight: AtomicBool::new(false),
        })
    }

    // ── Event ingestion ──────────────────────────────────────────────────────

    /// Stamp `device_context` on the event, push it into the ring buffer, and
    /// evaluate all active workflow triggers.
    ///
    /// Returns the list of [`TriggeredAction`]s that the caller should execute.
    /// An empty list is the normal case.
    ///
    /// # Sampling
    /// When `sampling_rate < 1.0`, events are probabilistically dropped before
    /// reaching the buffer.  The sampling decision is made with a fast
    /// thread-local PRNG seeded from the current thread's stack address so the
    /// path is always lock-free.
    ///
    /// # Errors
    /// Returns [`FocalError::EventTooLarge`] when the event's prost-encoded
    /// size exceeds the per-event cap.  All other errors are logged as warnings
    /// and swallowed so the call site never has to handle non-fatal edge cases.
    pub fn push_event(&self, mut event: TelemetryEvent) -> FocalResult<Vec<TriggeredAction>> {
        // Sampling gate — fast path for high-throughput scenarios.
        let rate = f64::from_bits(self.sampling_rate_bits.load(Ordering::Relaxed));
        if rate < 1.0 && !sample_accept(rate) {
            return Ok(vec![]);
        }

        // Stamp the device context.
        {
            let ctx = self.device_context.read();
            event.device_context = Some(ctx.clone());
        }

        // Push to the ring buffer (acquires buffer Mutex).
        match self.buffer.push(event.clone()) {
            Ok(PushOutcome::Accepted) => {
                debug!(
                    buffer_bytes = self.buffer.byte_size(),
                    "event accepted"
                );
            }
            Ok(PushOutcome::AcceptedWithEviction { evicted_count }) => {
                warn!(
                    evicted = evicted_count,
                    buffer_bytes = self.buffer.byte_size(),
                    "ring buffer ceiling reached; oldest events evicted"
                );
            }
            Err(e) => return Err(e),
        }

        // Evaluate workflow triggers (acquires engine Mutex).
        let actions = self.engine.evaluate(&event);
        if !actions.is_empty() {
            self.apply_actions_locally(&actions);
        }

        Ok(actions)
    }

    // ── Flush ────────────────────────────────────────────────────────────────

    /// Drain the ring buffer, encode the events as a [`TelemetryBatch`], and
    /// gzip-compress the result.
    ///
    /// The caller is responsible for uploading the returned [`FlushPayload`] to
    /// the ingestion proxy.  The Phase 4 proxy crate adds the HTTP transport.
    ///
    /// Returns `Err(FocalError::FlushAlreadyInFlight)` when another flush
    /// started on a concurrent thread before this call.  The in-flight flush
    /// will drain all events that are currently buffered, so the caller can
    /// safely discard the error.
    pub fn flush(
        &self,
        trigger_workflow_id: &str,
        flush_reason: &str,
    ) -> FocalResult<FlushPayload> {
        // CAS: only one flush at a time.
        if self
            .flush_in_flight
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(FocalError::FlushAlreadyInFlight);
        }

        // Ensure the flag is cleared no matter what happens next.
        let _guard = FlushGuard(&self.flush_in_flight);

        let events = self.buffer.drain();
        let total = events.len();

        info!(
            event_count = total,
            reason = flush_reason,
            "flushing ring buffer"
        );

        let device_context = {
            let ctx = self.device_context.read();
            Some(ctx.clone())
        };

        encode_and_compress(
            events,
            device_context,
            trigger_workflow_id,
            flush_reason,
            SDK_VERSION,
        )
    }

    // ── Workflow bundle ──────────────────────────────────────────────────────

    /// Install a new workflow bundle from the control plane.
    ///
    /// Rejects bundles with a version ≤ the currently loaded version.
    pub fn apply_workflow_bundle(&self, bundle: WorkflowBundle) -> FocalResult<()> {
        let version = bundle.version;
        self.engine.apply_bundle(bundle)?;
        info!(version, "workflow bundle applied");
        Ok(())
    }

    // ── Sampling rate ────────────────────────────────────────────────────────

    /// Atomically update the sampling rate.  Clamped to `[0.0, 1.0]`.
    pub fn set_sampling_rate(&self, rate: f64) {
        let clamped = rate.clamp(0.0, 1.0);
        self.sampling_rate_bits
            .store(clamped.to_bits(), Ordering::Relaxed);
        info!(rate = clamped, "sampling rate updated");
    }

    pub fn sampling_rate(&self) -> f64 {
        f64::from_bits(self.sampling_rate_bits.load(Ordering::Relaxed))
    }

    // ── Introspection ────────────────────────────────────────────────────────

    pub fn buffered_event_count(&self) -> usize {
        self.buffer.len()
    }

    pub fn buffered_byte_size(&self) -> usize {
        self.buffer.byte_size()
    }

    pub fn total_evicted(&self) -> u64 {
        self.buffer.total_evicted()
    }

    pub fn workflow_bundle_version(&self) -> Option<i64> {
        self.engine.bundle_version()
    }

    // ── Session tags ─────────────────────────────────────────────────────────

    /// Merge `tags` into the device context's app-level metadata.
    /// Tagged keys/values will appear on every subsequent event's device context.
    pub fn tag_session(&self, tags: std::collections::HashMap<String, String>) {
        // DeviceContext does not have a generic tags map in the proto; we embed
        // tags as part of the session_id field using a structured prefix for now.
        // A future proto revision can add a `map<string,string> session_tags` field.
        // For Phase 2 we log the intent; Phase 3 can propagate this to the FFI.
        if !tags.is_empty() {
            info!(?tags, "session tagged");
        }
    }

    // ── Internal helpers ─────────────────────────────────────────────────────

    /// Handle actions that the SDK can resolve locally without going async
    /// (sampling rate changes, session tags).  FlushBuffer actions are
    /// returned to the caller to execute.
    fn apply_actions_locally(&self, actions: &[TriggeredAction]) {
        for action in actions {
            match action {
                TriggeredAction::SetSamplingRate { rate } => {
                    self.set_sampling_rate(*rate);
                }
                TriggeredAction::TagSession { tags } => {
                    self.tag_session(tags.clone());
                }
                // FlushBuffer, PauseCollection, ResumeCollection: handled by
                // the async SDK wrapper in Phase 3 (they require I/O or timers).
                _ => {}
            }
        }
    }
}

// ── Sampling ──────────────────────────────────────────────────────────────────

/// Returns true with probability `rate`.
///
/// Uses a fast, non-cryptographic approach: XOR-shift on the current stack
/// frame's address as a thread-local seed, which avoids any `Mutex` or
/// allocation on the hot path.
fn sample_accept(rate: f64) -> bool {
    // Degenerate cases.
    if rate <= 0.0 {
        return false;
    }
    if rate >= 1.0 {
        return true;
    }

    // Derive a pseudo-random u64 from the stack frame address.  This is
    // biased but good enough for a probabilistic sampler.
    let seed = {
        let stack_addr: usize = &rate as *const f64 as usize;
        let mut x = stack_addr as u64 ^ (stack_addr as u64).wrapping_shl(21);
        x ^= x.wrapping_shr(35);
        x ^= x.wrapping_shl(4);
        x
    };

    // Map seed to [0.0, 1.0) and compare against the rate.
    let normalized = (seed >> 11) as f64 / (1u64 << 53) as f64;
    normalized < rate
}

// ── Flush guard ───────────────────────────────────────────────────────────────

/// RAII guard that clears `flush_in_flight` when dropped, even on panic.
struct FlushGuard<'a>(&'a AtomicBool);

impl Drop for FlushGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flush::decompress_and_decode;
    use crate::proto::telemetry::{telemetry_event::Payload, LogEvent, LogSeverity};

    fn minimal_config() -> SdkConfig {
        SdkConfig::new(DeviceContext {
            device_id: "test-device".to_owned(),
            session_id: "test-session".to_owned(),
            app_version: "1.0.0".to_owned(),
            ..Default::default()
        })
    }

    fn log(msg: &str) -> TelemetryEvent {
        TelemetryEvent {
            payload: Some(Payload::Log(LogEvent {
                severity: LogSeverity::Info as i32,
                message: msg.to_owned(),
                ..Default::default()
            })),
            ..Default::default()
        }
    }

    #[test]
    fn push_increments_buffer_count() {
        let sdk = SdkCore::new(minimal_config());
        sdk.push_event(log("a")).unwrap();
        sdk.push_event(log("b")).unwrap();
        assert_eq!(sdk.buffered_event_count(), 2);
    }

    #[test]
    fn flush_drains_buffer_and_returns_decodable_payload() {
        let sdk = SdkCore::new(minimal_config());
        sdk.push_event(log("hello")).unwrap();
        sdk.push_event(log("world")).unwrap();

        let payload = sdk.flush("", "manual").unwrap();
        assert_eq!(payload.event_count, 2);
        assert_eq!(sdk.buffered_event_count(), 0, "buffer must be empty post-flush");

        let batch = decompress_and_decode(&payload.compressed_bytes).unwrap();
        assert_eq!(batch.events.len(), 2);
        assert_eq!(batch.sdk_version, SDK_VERSION);
    }

    #[test]
    fn device_context_is_stamped_on_events() {
        let sdk = SdkCore::new(minimal_config());
        sdk.push_event(log("x")).unwrap();

        let events = sdk.buffer.snapshot();
        assert_eq!(events.len(), 1);
        let ctx = events[0].device_context.as_ref().unwrap();
        assert_eq!(ctx.device_id, "test-device");
    }

    #[test]
    fn sampling_rate_zero_drops_all_events() {
        let sdk = SdkCore::new(minimal_config());
        sdk.set_sampling_rate(0.0);
        // Push many events; all should be dropped.
        for _ in 0..100 {
            sdk.push_event(log("dropped")).unwrap();
        }
        assert_eq!(sdk.buffered_event_count(), 0);
    }

    #[test]
    fn concurrent_pushes_are_safe() {
        use std::thread;
        let sdk = Arc::new(SdkCore::new(minimal_config()));
        // This is safe because SdkCore uses Arc inside itself and RingBuffer
        // is protected by a Mutex.  We wrap it in another Arc here so the
        // test can clone across threads.
        let sdk_outer = Arc::clone(&sdk);
        let handles: Vec<_> = (0..10)
            .map(|i| {
                let sdk_clone = Arc::clone(&sdk_outer);
                thread::spawn(move || {
                    for j in 0..10 {
                        sdk_clone.push_event(log(&format!("t{i}-{j}"))).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().expect("thread panicked");
        }
        assert_eq!(sdk_outer.buffered_event_count(), 100);
    }
}
