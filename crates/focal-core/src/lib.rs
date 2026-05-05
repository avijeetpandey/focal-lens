// focal-core: cross-platform edge observability brain.
//
// Module layout:
//   proto   — prost-generated types for telemetry and workflow schemas
//   error   — unified error type used across all focal-* crates
//   buffer  — memory-bounded ring buffer (FIFO, auto-eviction on overflow)
//   engine  — workflow rule evaluation engine with sliding-window aggregates
//   flush   — payload encoding (prost), checksum, and gzip compression pipeline
//   sdk     — SdkCore: top-level coordinator binding buffer + engine + flush

pub mod proto {
    /// Generated from `proto/telemetry.proto`.
    /// Package: `focal_lens.telemetry.v1`
    pub mod telemetry {
        include!(concat!(env!("OUT_DIR"), "/focal_lens.telemetry.v1.rs"));
    }

    /// Generated from `proto/workflow.proto`.
    /// Package: `focal_lens.workflow.v1`
    pub mod workflow {
        include!(concat!(env!("OUT_DIR"), "/focal_lens.workflow.v1.rs"));
    }
}

pub mod buffer;
pub mod engine;
pub mod error;
pub mod flush;
pub mod sdk;

// ── Convenient re-exports ─────────────────────────────────────────────────────

pub use buffer::RingBuffer;
pub use engine::{TriggeredAction, WorkflowEngine};
pub use error::{FocalError, FocalResult};
pub use flush::{decompress_and_decode, encode_and_compress, FlushPayload};
pub use sdk::{SdkConfig, SdkCore};

pub use proto::telemetry::{
    AppLifecycleEvent, DeviceContext, LogEvent, NetworkRequest, TelemetryBatch, TelemetryEvent,
    UserInteraction,
};
pub use proto::workflow::{Workflow, WorkflowBundle};
