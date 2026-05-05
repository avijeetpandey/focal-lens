use std::io::Write as IoWrite;

use bytes::Bytes;
use flate2::{write::GzEncoder, Compression};
use prost::Message;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::{FocalError, FocalResult};
use crate::proto::telemetry::{DeviceContext, TelemetryBatch, TelemetryEvent};

// ── Payload ───────────────────────────────────────────────────────────────────

/// The ready-to-upload artifact produced by [`encode_and_compress`].
///
/// This is the exact body that the mobile SDK POSTs to
/// `POST /v1/flush` on the ingestion proxy.
pub struct FlushPayload {
    /// gzip-compressed prost-encoded [`TelemetryBatch`].
    pub compressed_bytes: Bytes,
    /// RFC-4122 v4 UUID identifying this upload attempt.
    pub batch_id: String,
    /// Number of telemetry events included in the batch.
    pub event_count: usize,
    /// Uncompressed size in bytes, for logging and metrics.
    pub uncompressed_size: usize,
}

// ── Public API ────────────────────────────────────────────────────────────────

/// Assemble a [`TelemetryBatch`] from drained events, encode it with prost,
/// compute its SHA-256 checksum, and gzip-compress the result.
///
/// `trigger_workflow_id` is the ID of the workflow that caused the flush, or
/// an empty string for manual / periodic flushes.
///
/// `flush_reason` is a short human-readable label: `"crash"`, `"manual"`,
/// `"threshold"`, `"periodic"`, etc.
pub fn encode_and_compress(
    events: Vec<TelemetryEvent>,
    device_context: Option<DeviceContext>,
    trigger_workflow_id: &str,
    flush_reason: &str,
    sdk_version: &str,
) -> FocalResult<FlushPayload> {
    let event_count = events.len();
    let batch_id = Uuid::new_v4().to_string();

    // Compute a SHA-256 checksum over each serialised event independently so
    // the server can verify that the batch was not corrupted in transit.
    let mut hasher = Sha256::new();
    for event in &events {
        let mut buf = Vec::with_capacity(event.encoded_len());
        event.encode(&mut buf).map_err(FocalError::ProtoEncode)?;
        hasher.update(&buf);
    }
    let checksum: Vec<u8> = hasher.finalize().to_vec();

    let total_events_in_buffer = events.len() as u32;

    let batch = TelemetryBatch {
        batch_id: batch_id.clone(),
        flushed_at: Some(current_timestamp()),
        flush_trigger_workflow_id: trigger_workflow_id.to_owned(),
        flush_reason: flush_reason.to_owned(),
        events,
        device_context,
        checksum_sha256: checksum,
        total_events_in_buffer,
        sdk_version: sdk_version.to_owned(),
    };

    // Encode the batch to protobuf binary format.
    let mut proto_bytes = Vec::with_capacity(batch.encoded_len());
    batch.encode(&mut proto_bytes).map_err(FocalError::ProtoEncode)?;

    let uncompressed_size = proto_bytes.len();

    // gzip-compress with the default compression level (a good balance between
    // CPU cost and wire size for typical mobile payloads).
    let compressed_bytes = gzip_compress(&proto_bytes)?;

    Ok(FlushPayload {
        compressed_bytes: Bytes::from(compressed_bytes),
        batch_id,
        event_count,
        uncompressed_size,
    })
}

/// Decompress a gzip payload and decode it as a [`TelemetryBatch`].
///
/// Used by the ingestion proxy to parse incoming flush requests.
pub fn decompress_and_decode(compressed: &[u8]) -> FocalResult<TelemetryBatch> {
    let decompressed = gzip_decompress(compressed)?;
    TelemetryBatch::decode(decompressed.as_slice()).map_err(FocalError::ProtoDecode)
}

// ── Internal helpers ──────────────────────────────────────────────────────────

fn gzip_compress(data: &[u8]) -> FocalResult<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(data)
        .map_err(FocalError::Compression)?;
    encoder.finish().map_err(FocalError::Compression)
}

fn gzip_decompress(data: &[u8]) -> FocalResult<Vec<u8>> {
    use flate2::read::GzDecoder;
    use std::io::Read;
    let mut decoder = GzDecoder::new(data);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out).map_err(FocalError::Compression)?;
    Ok(out)
}

fn current_timestamp() -> prost_wkt_types::Timestamp {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    prost_wkt_types::Timestamp {
        seconds: now.as_secs() as i64,
        nanos: now.subsec_nanos() as i32,
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::telemetry::{telemetry_event::Payload, LogEvent, LogSeverity};

    fn sample_event(msg: &str) -> TelemetryEvent {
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
    fn encode_then_decode_roundtrip() {
        let events = vec![sample_event("hello"), sample_event("world")];
        let payload = encode_and_compress(events, None, "wf-1", "manual", "0.1.0").unwrap();

        assert_eq!(payload.event_count, 2);
        assert!(!payload.compressed_bytes.is_empty());
        assert!(payload.uncompressed_size > 0);

        let batch = decompress_and_decode(&payload.compressed_bytes).unwrap();
        assert_eq!(batch.events.len(), 2);
        assert_eq!(batch.flush_reason, "manual");
        assert_eq!(batch.flush_trigger_workflow_id, "wf-1");
        assert!(!batch.checksum_sha256.is_empty());
    }

    #[test]
    fn empty_event_list_produces_valid_batch() {
        let payload =
            encode_and_compress(vec![], None, "", "periodic", "0.1.0").unwrap();
        assert_eq!(payload.event_count, 0);
        let batch = decompress_and_decode(&payload.compressed_bytes).unwrap();
        assert_eq!(batch.events.len(), 0);
    }

    #[test]
    fn batch_id_is_unique_per_call() {
        let p1 = encode_and_compress(vec![], None, "", "manual", "0.1.0").unwrap();
        let p2 = encode_and_compress(vec![], None, "", "manual", "0.1.0").unwrap();
        assert_ne!(p1.batch_id, p2.batch_id);
    }

    #[test]
    fn checksum_changes_when_events_change() {
        let p1 = encode_and_compress(vec![sample_event("a")], None, "", "manual", "0.1.0").unwrap();
        let p2 = encode_and_compress(vec![sample_event("b")], None, "", "manual", "0.1.0").unwrap();

        let b1 = decompress_and_decode(&p1.compressed_bytes).unwrap();
        let b2 = decompress_and_decode(&p2.compressed_bytes).unwrap();
        assert_ne!(b1.checksum_sha256, b2.checksum_sha256);
    }
}
