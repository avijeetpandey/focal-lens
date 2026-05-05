-- focal-proxy initial schema
-- Replaces the flat-file JSON sidecar + pb.gz pattern with relational tables
-- that support full-text search, JSONB filtering, and SQL aggregation.

CREATE TABLE IF NOT EXISTS batches (
    batch_id                   TEXT        PRIMARY KEY,
    received_at                TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    device_id                  TEXT        NOT NULL DEFAULT '',
    app_version                TEXT        NOT NULL DEFAULT '',
    os_name                    TEXT        NOT NULL DEFAULT '',
    event_count                INTEGER     NOT NULL DEFAULT 0,
    flush_reason               TEXT        NOT NULL DEFAULT '',
    flush_trigger_workflow_id  TEXT        NOT NULL DEFAULT '',
    sdk_version                TEXT        NOT NULL DEFAULT '',
    compressed_bytes           BIGINT      NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS batches_received_at_idx ON batches (received_at DESC);
CREATE INDEX IF NOT EXISTS batches_device_id_idx   ON batches (device_id);
CREATE INDEX IF NOT EXISTS batches_flush_reason_idx ON batches (flush_reason);

-- Individual telemetry events extracted from each batch.
-- `extra` is JSONB so the dashboard can filter by method/url/status etc.
CREATE TABLE IF NOT EXISTS events (
    id               BIGSERIAL   PRIMARY KEY,
    batch_id         TEXT        NOT NULL REFERENCES batches(batch_id) ON DELETE CASCADE,
    event_id         TEXT        NOT NULL,
    sequence_number  INTEGER     NOT NULL DEFAULT 0,
    monotonic_ns     BIGINT      NOT NULL DEFAULT 0,
    kind             TEXT        NOT NULL DEFAULT 'unknown',
    severity         TEXT        NOT NULL DEFAULT 'info',
    message          TEXT        NOT NULL DEFAULT '',
    extra            JSONB       NOT NULL DEFAULT '{}'
);

CREATE INDEX IF NOT EXISTS events_batch_id_idx  ON events (batch_id);
CREATE INDEX IF NOT EXISTS events_kind_idx      ON events (kind);
CREATE INDEX IF NOT EXISTS events_severity_idx  ON events (severity);
CREATE INDEX IF NOT EXISTS events_extra_gin_idx ON events USING GIN (extra);

-- One row per app_id; the bundle proto bytes and its ETag are stored together.
CREATE TABLE IF NOT EXISTS workflow_bundles (
    app_id     TEXT        PRIMARY KEY,
    bundle_pb  BYTEA       NOT NULL,
    etag       TEXT        NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
