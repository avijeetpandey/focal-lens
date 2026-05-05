use std::collections::VecDeque;

use parking_lot::Mutex;
use prost::Message;

use crate::error::{FocalError, FocalResult};
use crate::proto::telemetry::TelemetryEvent;

/// Default total-memory ceiling: 5 MiB.
pub const DEFAULT_MAX_BYTES: usize = 5 * 1024 * 1024;
/// Hard per-event size cap: 256 KiB.  Events larger than this are rejected
/// rather than accepted and immediately evicting the entire buffer.
pub const MAX_EVENT_BYTES: usize = 256 * 1024;

// ── Outcome ───────────────────────────────────────────────────────────────────

/// Describes the result of a successful [`RingBuffer::push`] call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushOutcome {
    /// Event accepted; no pre-existing events were displaced.
    Accepted,
    /// Event accepted after evicting `evicted_count` of the oldest events to
    /// stay within the memory ceiling.
    AcceptedWithEviction { evicted_count: usize },
}

// ── Internal storage ──────────────────────────────────────────────────────────

struct StoredEvent {
    event: TelemetryEvent,
    /// Pre-computed via [`prost::Message::encoded_len`] so we can track byte
    /// usage without serialising every event on every push.
    encoded_len: usize,
}

struct RingBufferInner {
    events: VecDeque<StoredEvent>,
    /// Running total of `encoded_len` across all stored events.
    total_bytes: usize,
    /// Monotonically increasing; assigned to each pushed event.
    next_sequence: u64,
    /// Cumulative count of events evicted since creation.
    total_evicted: u64,
}

// ── Public API ────────────────────────────────────────────────────────────────

/// A bounded FIFO buffer that stores [`TelemetryEvent`]s and enforces a hard
/// memory ceiling based on prost-encoded size.
///
/// When a new event would push `byte_size()` past `max_bytes`, the oldest
/// event(s) are silently evicted until there is room.  A [`PushOutcome`] tells
/// the caller whether eviction occurred.
///
/// All public methods acquire an internal [`parking_lot::Mutex`] and are safe
/// to call from any thread concurrently.
pub struct RingBuffer {
    inner: Mutex<RingBufferInner>,
    max_bytes: usize,
}

impl RingBuffer {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            inner: Mutex::new(RingBufferInner {
                events: VecDeque::new(),
                total_bytes: 0,
                next_sequence: 0,
                total_evicted: 0,
            }),
            max_bytes,
        }
    }

    /// Create a buffer with the default 5 MiB ceiling.
    pub fn with_default_capacity() -> Self {
        Self::new(DEFAULT_MAX_BYTES)
    }

    /// Append a [`TelemetryEvent`] to the tail of the buffer.
    ///
    /// The method sets `event.sequence_number` automatically before storing.
    ///
    /// # Errors
    /// Returns [`FocalError::EventTooLarge`] when the event's encoded size
    /// exceeds [`MAX_EVENT_BYTES`].  In this case the buffer is unchanged.
    pub fn push(&self, mut event: TelemetryEvent) -> FocalResult<PushOutcome> {
        let encoded_len = event.encoded_len();

        if encoded_len > MAX_EVENT_BYTES {
            return Err(FocalError::EventTooLarge {
                size_bytes: encoded_len,
                limit_bytes: MAX_EVENT_BYTES,
            });
        }

        let mut inner = self.inner.lock();

        // Assign a monotonically increasing sequence number.
        event.sequence_number = inner.next_sequence;
        inner.next_sequence += 1;

        let mut evicted_count: usize = 0;

        // Evict oldest events until the incoming event fits within the ceiling.
        while !inner.events.is_empty() && inner.total_bytes + encoded_len > self.max_bytes {
            if let Some(evicted) = inner.events.pop_front() {
                inner.total_bytes = inner.total_bytes.saturating_sub(evicted.encoded_len);
                inner.total_evicted += 1;
                evicted_count += 1;
            }
        }

        inner.total_bytes += encoded_len;
        inner.events.push_back(StoredEvent { event, encoded_len });

        if evicted_count > 0 {
            Ok(PushOutcome::AcceptedWithEviction { evicted_count })
        } else {
            Ok(PushOutcome::Accepted)
        }
    }

    /// Atomically drain every event from the buffer and return them.
    ///
    /// The buffer is empty and `byte_size()` returns 0 after this call.
    /// Used by the flush pipeline to atomically consume the buffer in one
    /// lock acquisition.
    pub fn drain(&self) -> Vec<TelemetryEvent> {
        let mut inner = self.inner.lock();
        let events: Vec<TelemetryEvent> = inner.events.drain(..).map(|s| s.event).collect();
        inner.total_bytes = 0;
        events
    }

    /// Return a snapshot of all buffered events without removing them.
    ///
    /// Each [`TelemetryEvent`] is cloned.  Prefer [`drain`][Self::drain] when
    /// you intend to flush — it is both cheaper and atomic.
    pub fn snapshot(&self) -> Vec<TelemetryEvent> {
        let inner = self.inner.lock();
        inner.events.iter().map(|s| s.event.clone()).collect()
    }

    /// Number of events currently buffered.
    pub fn len(&self) -> usize {
        self.inner.lock().events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Total prost-encoded byte usage of all buffered events.
    pub fn byte_size(&self) -> usize {
        self.inner.lock().total_bytes
    }

    /// Cumulative number of events evicted since the buffer was created.
    pub fn total_evicted(&self) -> u64 {
        self.inner.lock().total_evicted
    }

    /// The memory ceiling this buffer enforces, in bytes.
    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Discard all buffered events without returning them.
    pub fn clear(&self) {
        let mut inner = self.inner.lock();
        inner.events.clear();
        inner.total_bytes = 0;
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::telemetry::{LogEvent, LogSeverity, telemetry_event::Payload};

    fn make_log_event(msg: &str) -> TelemetryEvent {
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
    fn accepts_event_and_tracks_bytes() {
        let buf = RingBuffer::new(DEFAULT_MAX_BYTES);
        let event = make_log_event("hello");
        let expected_len = event.encoded_len();
        let outcome = buf.push(event).unwrap();
        assert_eq!(outcome, PushOutcome::Accepted);
        assert_eq!(buf.len(), 1);
        assert_eq!(buf.byte_size(), expected_len);
    }

    #[test]
    fn rejects_event_exceeding_per_event_cap() {
        let buf = RingBuffer::new(DEFAULT_MAX_BYTES);
        // Build a log event whose message is just over MAX_EVENT_BYTES.
        let big_message = "x".repeat(MAX_EVENT_BYTES + 1);
        let oversized = TelemetryEvent {
            payload: Some(Payload::Log(LogEvent {
                message: big_message,
                ..Default::default()
            })),
            ..Default::default()
        };
        let result = buf.push(oversized);
        assert!(
            matches!(result, Err(FocalError::EventTooLarge { .. })),
            "expected EventTooLarge, got {:?}",
            result
        );
        assert!(buf.is_empty(), "buffer must remain unchanged after rejection");
    }

    #[test]
    fn evicts_oldest_when_ceiling_reached() {
        // Buffer sized to hold exactly 3 events.  Push a 4th; expect 1 eviction.
        let event_a = make_log_event("a");
        let event_size = event_a.encoded_len();
        let buf = RingBuffer::new(event_size * 3);

        buf.push(make_log_event("a")).unwrap();
        buf.push(make_log_event("b")).unwrap();
        buf.push(make_log_event("c")).unwrap();
        assert_eq!(buf.len(), 3);

        let outcome = buf.push(make_log_event("d")).unwrap();
        assert!(
            matches!(outcome, PushOutcome::AcceptedWithEviction { evicted_count: 1 }),
            "expected one eviction, got {:?}",
            outcome
        );
        assert_eq!(buf.len(), 3);
        assert_eq!(buf.byte_size(), event_size * 3);
        assert_eq!(buf.total_evicted(), 1);
    }

    #[test]
    fn drain_empties_buffer_and_returns_events_in_order() {
        let buf = RingBuffer::new(DEFAULT_MAX_BYTES);
        buf.push(make_log_event("first")).unwrap();
        buf.push(make_log_event("second")).unwrap();

        let drained = buf.drain();
        assert_eq!(drained.len(), 2);
        assert!(buf.is_empty());
        assert_eq!(buf.byte_size(), 0);

        // Events must come out in insertion order with ascending sequence numbers.
        assert_eq!(drained[0].sequence_number, 0);
        assert_eq!(drained[1].sequence_number, 1);
    }

    #[test]
    fn snapshot_does_not_remove_events() {
        let buf = RingBuffer::new(DEFAULT_MAX_BYTES);
        buf.push(make_log_event("x")).unwrap();
        let snap = buf.snapshot();
        assert_eq!(snap.len(), 1);
        assert_eq!(buf.len(), 1, "snapshot must not consume events");
    }

    #[test]
    fn sequence_numbers_are_monotonically_increasing_after_evictions() {
        // All events use the same message so their encoded sizes are identical,
        // making the buffer arithmetic deterministic.
        let event_size = make_log_event("same").encoded_len();
        let buf = RingBuffer::new(event_size * 2);

        buf.push(make_log_event("same")).unwrap(); // seq 0, evicted
        buf.push(make_log_event("same")).unwrap(); // seq 1, evicted
        buf.push(make_log_event("same")).unwrap(); // seq 2 — evicts seq 0
        buf.push(make_log_event("same")).unwrap(); // seq 3 — evicts seq 1

        let events = buf.drain();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].sequence_number, 2);
        assert_eq!(events[1].sequence_number, 3);
    }

    #[test]
    fn clear_resets_byte_count() {
        let buf = RingBuffer::new(DEFAULT_MAX_BYTES);
        buf.push(make_log_event("a")).unwrap();
        buf.push(make_log_event("b")).unwrap();
        buf.clear();
        assert!(buf.is_empty());
        assert_eq!(buf.byte_size(), 0);
    }
}
