use async_trait::async_trait;
use focal_core::proto::{
    telemetry::{TelemetryBatch, TelemetryEvent},
    workflow::WorkflowBundle,
};
use prost::Message;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row as _};
use std::path::PathBuf;
use tracing::{debug, warn};

use crate::error::ProxyError;

// ── BatchMeta ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchMeta {
    pub batch_id: String,
    pub received_at: String,  // ISO-8601 UTC
    pub device_id: String,
    pub app_version: String,
    pub os_name: String,
    pub event_count: u32,
    pub flush_reason: String,
    pub flush_trigger_workflow_id: String,
    pub sdk_version: String,
    pub compressed_bytes: u64,
}

// ── BatchEventRow ─────────────────────────────────────────────────────────────

/// JSON-serialisable event row returned by `get_batch_events`.
/// Both `LocalDiskStorage` (proto decode → convert) and `PgStorage`
/// (SQL row → convert) produce this shape; routes.rs serialises it directly.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchEventRow {
    pub event_id: String,
    pub sequence_number: i64,
    pub monotonic_ns: i64,
    pub kind: String,
    pub severity: String,
    pub message: String,
    pub extra: serde_json::Value,
}

// ── ProxyStats ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyStats {
    pub total_batches: i64,
    pub total_events: i64,
    pub total_compressed_bytes: i64,
    pub unique_device_count: i64,
}

// ── Trait ─────────────────────────────────────────────────────────────────────

#[async_trait]
pub trait StorageBackend: Send + Sync + 'static {
    async fn store_batch(&self, batch: &TelemetryBatch, raw_bytes: &[u8]) -> Result<(), ProxyError>;
    async fn list_batches(&self, limit: usize) -> Result<Vec<BatchMeta>, ProxyError>;
    async fn get_batch_events(&self, batch_id: &str) -> Result<Vec<BatchEventRow>, ProxyError>;
    async fn stats(&self) -> Result<ProxyStats, ProxyError>;
    async fn get_workflow_bundle(&self, app_id: &str) -> Result<Option<(WorkflowBundle, String)>, ProxyError>;
    async fn put_workflow_bundle(&self, app_id: &str, bundle: &WorkflowBundle, raw_bytes: &[u8]) -> Result<String, ProxyError>;
}

// ── LocalDiskStorage ──────────────────────────────────────────────────────────

pub struct LocalDiskStorage {
    root: PathBuf,
}

impl LocalDiskStorage {
    pub fn new(root: PathBuf) -> std::io::Result<Self> {
        std::fs::create_dir_all(root.join("batches"))?;
        std::fs::create_dir_all(root.join("bundles"))?;
        Ok(Self { root })
    }

    fn batches_dir(&self) -> PathBuf { self.root.join("batches") }
    fn bundles_dir(&self) -> PathBuf { self.root.join("bundles") }
}

#[async_trait]
impl StorageBackend for LocalDiskStorage {
    async fn store_batch(&self, batch: &TelemetryBatch, raw_bytes: &[u8]) -> Result<(), ProxyError> {
        use chrono::Utc;

        let date = Utc::now().format("%Y-%m-%d").to_string();
        let dir = self.batches_dir().join(&date);
        tokio::fs::create_dir_all(&dir).await.map_err(|e| {
            ProxyError::StorageFailed(format!("create batch dir {}: {e}", dir.display()))
        })?;

        let batch_id = if batch.batch_id.is_empty() {
            uuid::Uuid::new_v4().to_string()
        } else {
            batch.batch_id.clone()
        };

        let gz_path = dir.join(format!("{batch_id}.pb.gz"));
        tokio::fs::write(&gz_path, raw_bytes).await.map_err(|e| {
            ProxyError::StorageFailed(format!("write batch {}: {e}", gz_path.display()))
        })?;

        let device_id = batch.device_context.as_ref().map(|d| d.device_id.as_str()).unwrap_or("").to_owned();
        let app_version = batch.device_context.as_ref().map(|d| d.app_version.as_str()).unwrap_or("").to_owned();
        let os_name = batch.device_context.as_ref().map(|d| d.os_name.as_str()).unwrap_or("").to_owned();

        let meta = BatchMeta {
            batch_id: batch_id.clone(),
            received_at: Utc::now().to_rfc3339(),
            device_id,
            app_version,
            os_name,
            event_count: batch.events.len() as u32,
            flush_reason: batch.flush_reason.clone(),
            flush_trigger_workflow_id: batch.flush_trigger_workflow_id.clone(),
            sdk_version: batch.sdk_version.clone(),
            compressed_bytes: raw_bytes.len() as u64,
        };
        let json = serde_json::to_string(&meta)
            .map_err(|e| ProxyError::StorageFailed(format!("serialize batch meta: {e}")))?;
        let json_path = dir.join(format!("{batch_id}.json"));
        tokio::fs::write(&json_path, json).await.map_err(|e| {
            ProxyError::StorageFailed(format!("write batch meta {}: {e}", json_path.display()))
        })?;

        debug!(batch_id = batch_id.as_str(), bytes = raw_bytes.len(), "batch written to disk");
        Ok(())
    }

    async fn list_batches(&self, limit: usize) -> Result<Vec<BatchMeta>, ProxyError> {
        let batches_dir = self.batches_dir();
        if !batches_dir.exists() { return Ok(vec![]); }

        let mut date_dirs: Vec<PathBuf> = vec![];
        let mut rd = match tokio::fs::read_dir(&batches_dir).await {
            Ok(rd) => rd,
            Err(_) => return Ok(vec![]),
        };
        while let Ok(Some(entry)) = rd.next_entry().await {
            if entry.path().is_dir() { date_dirs.push(entry.path()); }
        }
        date_dirs.sort_by(|a, b| b.cmp(a));

        let mut metas: Vec<BatchMeta> = vec![];
        'outer: for dir in date_dirs {
            let mut rd = match tokio::fs::read_dir(&dir).await { Ok(rd) => rd, Err(_) => continue };
            let mut json_files: Vec<PathBuf> = vec![];
            while let Ok(Some(entry)) = rd.next_entry().await {
                let p = entry.path();
                if p.extension().map(|e| e == "json").unwrap_or(false) { json_files.push(p); }
            }
            json_files.sort_by(|a, b| b.cmp(a));
            for path in json_files {
                if metas.len() >= limit { break 'outer; }
                match tokio::fs::read_to_string(&path).await {
                    Ok(text) => match serde_json::from_str::<BatchMeta>(&text) {
                        Ok(m) => metas.push(m),
                        Err(e) => warn!(path = ?path, error = %e, "invalid batch meta JSON"),
                    },
                    Err(e) => warn!(path = ?path, error = %e, "read batch meta failed"),
                }
            }
        }

        metas.sort_by(|a, b| b.received_at.cmp(&a.received_at));
        metas.truncate(limit);
        Ok(metas)
    }

    async fn get_batch_events(&self, batch_id: &str) -> Result<Vec<BatchEventRow>, ProxyError> {
        let batches_dir = self.batches_dir();
        let target = format!("{batch_id}.pb.gz");

        let mut rd = match tokio::fs::read_dir(&batches_dir).await {
            Ok(rd) => rd,
            Err(_) => return Err(ProxyError::BundleNotFound),
        };
        while let Ok(Some(entry)) = rd.next_entry().await {
            let dir = entry.path();
            if !dir.is_dir() { continue; }
            let candidate = dir.join(&target);
            if candidate.exists() {
                let compressed = tokio::fs::read(&candidate).await
                    .map_err(|e| ProxyError::StorageFailed(format!("read batch file: {e}")))?;
                let batch = focal_core::decompress_and_decode(&compressed)
                    .map_err(|e| ProxyError::DecodeError(e.to_string()))?;
                return Ok(batch.events.iter().map(proto_event_to_row).collect());
            }
        }
        Err(ProxyError::BundleNotFound)
    }

    async fn stats(&self) -> Result<ProxyStats, ProxyError> {
        // LocalDisk has no aggregation index — load a generous slice for stats.
        let batches = self.list_batches(10_000).await?;
        let total_batches = batches.len() as i64;
        let total_events = batches.iter().map(|b| b.event_count as i64).sum();
        let total_compressed_bytes = batches.iter().map(|b| b.compressed_bytes as i64).sum();
        let unique_device_count = batches.iter()
            .map(|b| b.device_id.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len() as i64;
        Ok(ProxyStats { total_batches, total_events, total_compressed_bytes, unique_device_count })
    }

    async fn get_workflow_bundle(&self, app_id: &str) -> Result<Option<(WorkflowBundle, String)>, ProxyError> {
        let safe_id = sanitize_app_id(app_id);
        let bundle_path = self.bundles_dir().join(format!("{safe_id}.pb"));
        let etag_path   = self.bundles_dir().join(format!("{safe_id}.etag"));

        if !bundle_path.exists() { return Ok(None); }

        let bytes = tokio::fs::read(&bundle_path).await.map_err(|e| {
            ProxyError::StorageFailed(format!("read bundle {}: {e}", bundle_path.display()))
        })?;
        let etag = tokio::fs::read_to_string(&etag_path).await.unwrap_or_else(|e| {
            warn!(app_id, error = %e, "bundle .etag missing; regenerating");
            format!("{:x}", Sha256::digest(&bytes))
        });
        let bundle = WorkflowBundle::decode(bytes.as_slice())
            .map_err(|e| ProxyError::StorageFailed(format!("decode stored bundle {app_id}: {e}")))?;
        Ok(Some((bundle, etag.trim().to_owned())))
    }

    async fn put_workflow_bundle(&self, app_id: &str, _bundle: &WorkflowBundle, raw_bytes: &[u8]) -> Result<String, ProxyError> {
        let safe_id = sanitize_app_id(app_id);
        let bundle_path = self.bundles_dir().join(format!("{safe_id}.pb"));
        let etag_path   = self.bundles_dir().join(format!("{safe_id}.etag"));
        let etag = format!("{:x}", Sha256::digest(raw_bytes));
        tokio::fs::write(&bundle_path, raw_bytes).await
            .map_err(|e| ProxyError::StorageFailed(format!("write bundle {}: {e}", bundle_path.display())))?;
        tokio::fs::write(&etag_path, &etag).await
            .map_err(|e| ProxyError::StorageFailed(format!("write etag {}: {e}", etag_path.display())))?;
        debug!(app_id, etag = etag.as_str(), "workflow bundle stored");
        Ok(etag)
    }
}

// ── PgStorage ─────────────────────────────────────────────────────────────────

/// PostgreSQL-backed storage.  Persists batch metadata and individual events
/// as relational rows; workflow bundles are stored as raw proto bytes in the
/// `workflow_bundles` table.
pub struct PgStorage {
    pool: PgPool,
}

impl PgStorage {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl StorageBackend for PgStorage {
    async fn store_batch(&self, batch: &TelemetryBatch, raw_bytes: &[u8]) -> Result<(), ProxyError> {
        use chrono::Utc;

        let batch_id = if batch.batch_id.is_empty() {
            uuid::Uuid::new_v4().to_string()
        } else {
            batch.batch_id.clone()
        };

        let device_id = batch.device_context.as_ref().map(|d| d.device_id.as_str()).unwrap_or("").to_owned();
        let app_version = batch.device_context.as_ref().map(|d| d.app_version.as_str()).unwrap_or("").to_owned();
        let os_name = batch.device_context.as_ref().map(|d| d.os_name.as_str()).unwrap_or("").to_owned();

        let received_at = Utc::now();
        let event_count = batch.events.len() as i32;
        let compressed_bytes = raw_bytes.len() as i64;

        let mut tx = self.pool.begin().await
            .map_err(|e| ProxyError::StorageFailed(format!("begin tx: {e}")))?;

        sqlx::query(
            "INSERT INTO batches (
                batch_id, received_at, device_id, app_version, os_name,
                event_count, flush_reason, flush_trigger_workflow_id,
                sdk_version, compressed_bytes
             ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)
             ON CONFLICT (batch_id) DO NOTHING"
        )
        .bind(&batch_id)
        .bind(received_at)
        .bind(&device_id)
        .bind(&app_version)
        .bind(&os_name)
        .bind(event_count)
        .bind(&batch.flush_reason)
        .bind(&batch.flush_trigger_workflow_id)
        .bind(&batch.sdk_version)
        .bind(compressed_bytes)
        .execute(&mut *tx)
        .await
        .map_err(|e| ProxyError::StorageFailed(format!("insert batch: {e}")))?;

        for ev in &batch.events {
            let row = proto_event_to_row(ev);
            let extra_json = serde_json::to_value(&row.extra)
                .unwrap_or(serde_json::Value::Object(Default::default()));
            sqlx::query(
                "INSERT INTO events (batch_id, event_id, sequence_number, monotonic_ns, kind, severity, message, extra)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
                 ON CONFLICT DO NOTHING"
            )
            .bind(&batch_id)
            .bind(&row.event_id)
            .bind(row.sequence_number as i32)
            .bind(row.monotonic_ns)
            .bind(&row.kind)
            .bind(&row.severity)
            .bind(&row.message)
            .bind(sqlx::types::Json(extra_json))
            .execute(&mut *tx)
            .await
            .map_err(|e| ProxyError::StorageFailed(format!("insert event: {e}")))?;
        }

        tx.commit().await
            .map_err(|e| ProxyError::StorageFailed(format!("commit tx: {e}")))?;

        debug!(batch_id = batch_id.as_str(), events = event_count, "batch stored in postgres");
        Ok(())
    }

    async fn list_batches(&self, limit: usize) -> Result<Vec<BatchMeta>, ProxyError> {
        let rows = sqlx::query(
            "SELECT batch_id, received_at, device_id, app_version, os_name,
                    event_count, flush_reason, flush_trigger_workflow_id,
                    sdk_version, compressed_bytes
             FROM batches ORDER BY received_at DESC LIMIT $1"
        )
        .bind(limit as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| ProxyError::StorageFailed(format!("list_batches: {e}")))?;

        Ok(rows.iter().map(|r| {
            let received_at: chrono::DateTime<chrono::Utc> = r.get("received_at");
            BatchMeta {
                batch_id: r.get("batch_id"),
                received_at: received_at.to_rfc3339(),
                device_id: r.get("device_id"),
                app_version: r.get("app_version"),
                os_name: r.get("os_name"),
                event_count: r.get::<i32, _>("event_count") as u32,
                flush_reason: r.get("flush_reason"),
                flush_trigger_workflow_id: r.get("flush_trigger_workflow_id"),
                sdk_version: r.get("sdk_version"),
                compressed_bytes: r.get::<i64, _>("compressed_bytes") as u64,
            }
        }).collect())
    }

    async fn get_batch_events(&self, batch_id: &str) -> Result<Vec<BatchEventRow>, ProxyError> {
        // Verify the batch exists first.
        let exists = sqlx::query("SELECT 1 FROM batches WHERE batch_id = $1")
            .bind(batch_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| ProxyError::StorageFailed(format!("check batch: {e}")))?;
        if exists.is_none() {
            return Err(ProxyError::BundleNotFound);
        }

        let rows = sqlx::query(
            "SELECT event_id, sequence_number, monotonic_ns, kind, severity, message, extra
             FROM events WHERE batch_id = $1 ORDER BY sequence_number ASC"
        )
        .bind(batch_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| ProxyError::StorageFailed(format!("get_batch_events: {e}")))?;

        Ok(rows.iter().map(|r| {
            let extra: serde_json::Value = r.get("extra");
            BatchEventRow {
                event_id: r.get("event_id"),
                sequence_number: r.get::<i32, _>("sequence_number") as i64,
                monotonic_ns: r.get("monotonic_ns"),
                kind: r.get("kind"),
                severity: r.get("severity"),
                message: r.get("message"),
                extra,
            }
        }).collect())
    }

    async fn stats(&self) -> Result<ProxyStats, ProxyError> {
        let row = sqlx::query(
            "SELECT COUNT(*)::BIGINT                                AS total_batches,
                    COALESCE(SUM(event_count), 0)::BIGINT           AS total_events,
                    COALESCE(SUM(compressed_bytes), 0)::BIGINT      AS total_compressed_bytes,
                    COUNT(DISTINCT NULLIF(device_id, ''))::BIGINT   AS unique_device_count
             FROM batches"
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| ProxyError::StorageFailed(format!("stats: {e}")))?;

        Ok(ProxyStats {
            total_batches: row.get("total_batches"),
            total_events: row.get::<i64, _>("total_events"),
            total_compressed_bytes: row.get::<i64, _>("total_compressed_bytes"),
            unique_device_count: row.get("unique_device_count"),
        })
    }

    async fn get_workflow_bundle(&self, app_id: &str) -> Result<Option<(WorkflowBundle, String)>, ProxyError> {
        let row = sqlx::query("SELECT bundle_pb, etag FROM workflow_bundles WHERE app_id = $1")
            .bind(app_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| ProxyError::StorageFailed(format!("get_workflow_bundle: {e}")))?;

        match row {
            None => Ok(None),
            Some(r) => {
                let bundle_pb: Vec<u8> = r.get("bundle_pb");
                let etag: String = r.get("etag");
                let bundle = WorkflowBundle::decode(bundle_pb.as_slice())
                    .map_err(|e| ProxyError::StorageFailed(format!("decode bundle {app_id}: {e}")))?;
                Ok(Some((bundle, etag)))
            }
        }
    }

    async fn put_workflow_bundle(&self, app_id: &str, _bundle: &WorkflowBundle, raw_bytes: &[u8]) -> Result<String, ProxyError> {
        let etag = format!("{:x}", Sha256::digest(raw_bytes));
        sqlx::query(
            "INSERT INTO workflow_bundles (app_id, bundle_pb, etag, updated_at)
             VALUES ($1, $2, $3, NOW())
             ON CONFLICT (app_id) DO UPDATE
               SET bundle_pb = EXCLUDED.bundle_pb,
                   etag       = EXCLUDED.etag,
                   updated_at = NOW()"
        )
        .bind(app_id)
        .bind(raw_bytes)
        .bind(&etag)
        .execute(&self.pool)
        .await
        .map_err(|e| ProxyError::StorageFailed(format!("put_workflow_bundle: {e}")))?;

        debug!(app_id, etag = etag.as_str(), "workflow bundle upserted in postgres");
        Ok(etag)
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

/// Convert a proto `TelemetryEvent` to a `BatchEventRow` for the dashboard API.
pub fn proto_event_to_row(ev: &TelemetryEvent) -> BatchEventRow {
    use focal_core::proto::telemetry::{telemetry_event::Payload, LogSeverity};

    let severity_label = match &ev.payload {
        Some(Payload::Log(l)) => {
            let sev = LogSeverity::try_from(l.severity).unwrap_or(LogSeverity::Unspecified);
            format!("{sev:?}").to_lowercase()
        }
        _ => "info".to_owned(),
    };

    let (kind, message, extra) = match &ev.payload {
        Some(Payload::Log(l)) => (
            "log".to_owned(),
            l.message.clone(),
            serde_json::to_value(&l.attributes).unwrap_or_default(),
        ),
        Some(Payload::NetworkRequest(n)) => (
            "network".to_owned(),
            format!("{} {} → {}", format_method(n.method), n.url, n.status_code),
            serde_json::json!({
                "method": format_method(n.method),
                "url": n.url,
                "status_code": n.status_code,
                "duration_ms": n.duration_ms,
                "request_bytes": n.request_body_bytes,
                "response_bytes": n.response_body_bytes,
                "error_message": n.error_message,
            }),
        ),
        Some(Payload::UserInteraction(u)) => (
            "interaction".to_owned(),
            format!("interaction on {}", u.element_id),
            serde_json::json!({ "element_id": u.element_id, "screen": u.screen_name }),
        ),
        _ => ("unknown".to_owned(), String::new(), serde_json::Value::Null),
    };

    BatchEventRow {
        event_id: ev.event_id.clone(),
        sequence_number: ev.sequence_number as i64,
        monotonic_ns: ev.monotonic_ns as i64,
        kind,
        severity: severity_label,
        message,
        extra,
    }
}

pub fn format_method(method_i32: i32) -> &'static str {
    use focal_core::proto::telemetry::HttpMethod;
    match HttpMethod::try_from(method_i32).unwrap_or(HttpMethod::Unspecified) {
        HttpMethod::Get     => "GET",
        HttpMethod::Post    => "POST",
        HttpMethod::Put     => "PUT",
        HttpMethod::Patch   => "PATCH",
        HttpMethod::Delete  => "DELETE",
        HttpMethod::Head    => "HEAD",
        HttpMethod::Options => "OPTIONS",
        _                   => "UNKNOWN",
    }
}

/// Restrict `app_id` to filename-safe characters, capped at 64 chars.
pub fn sanitize_app_id(app_id: &str) -> String {
    app_id.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '_' })
        .take(64)
        .collect()
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use focal_core::proto::{
        telemetry::{telemetry_event::Payload, LogEvent, LogSeverity, TelemetryEvent},
        workflow::Workflow,
    };
    use std::collections::HashMap;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("focal_proxy_test_{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn path(&self) -> &std::path::Path { &self.0 }
    }
    impl Drop for TempDir {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    fn temp_storage() -> (LocalDiskStorage, TempDir) {
        let dir = TempDir::new();
        let storage = LocalDiskStorage::new(dir.path().to_path_buf()).unwrap();
        (storage, dir)
    }

    fn sample_batch() -> TelemetryBatch {
        TelemetryBatch {
            batch_id: uuid::Uuid::new_v4().to_string(),
            events: vec![TelemetryEvent {
                event_id: "evt-1".to_owned(),
                payload: Some(Payload::Log(LogEvent {
                    severity: LogSeverity::Info as i32,
                    message: "test".to_owned(),
                    attributes: HashMap::new(),
                    ..Default::default()
                })),
                ..Default::default()
            }],
            flush_reason: "test".to_owned(),
            sdk_version: "0.1.0".to_owned(),
            ..Default::default()
        }
    }

    fn sample_bundle() -> WorkflowBundle {
        WorkflowBundle {
            bundle_id: uuid::Uuid::new_v4().to_string(),
            version: 1,
            workflows: vec![Workflow { workflow_id: "wf-1".to_owned(), ..Default::default() }],
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn store_batch_creates_file() {
        let (storage, _dir) = temp_storage();
        let batch = sample_batch();
        let raw = b"fake_gzip_bytes";
        storage.store_batch(&batch, raw).await.unwrap();
        let date = chrono::Utc::now().format("%Y-%m-%d").to_string();
        let expected = storage.batches_dir().join(date).join(format!("{}.pb.gz", batch.batch_id));
        assert!(expected.exists());
        assert_eq!(std::fs::read(&expected).unwrap(), raw);
    }

    #[tokio::test]
    async fn get_bundle_returns_none_when_absent() {
        let (storage, _dir) = temp_storage();
        assert!(storage.get_workflow_bundle("missing-app").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn put_then_get_bundle_roundtrip() {
        let (storage, _dir) = temp_storage();
        let bundle = sample_bundle();
        let mut raw = Vec::new();
        bundle.encode(&mut raw).unwrap();
        let etag = storage.put_workflow_bundle("my-app", &bundle, &raw).await.unwrap();
        assert!(!etag.is_empty());
        let (retrieved, retrieved_etag) = storage.get_workflow_bundle("my-app").await.unwrap().unwrap();
        assert_eq!(retrieved.bundle_id, bundle.bundle_id);
        assert_eq!(retrieved_etag, etag);
    }

    #[tokio::test]
    async fn put_bundle_overwrites_previous() {
        let (storage, _dir) = temp_storage();
        let mut b1 = sample_bundle(); b1.version = 1;
        let mut raw1 = Vec::new(); b1.encode(&mut raw1).unwrap();
        storage.put_workflow_bundle("app", &b1, &raw1).await.unwrap();

        let mut b2 = sample_bundle(); b2.version = 2;
        let mut raw2 = Vec::new(); b2.encode(&mut raw2).unwrap();
        let etag2 = storage.put_workflow_bundle("app", &b2, &raw2).await.unwrap();

        let (retrieved, etag) = storage.get_workflow_bundle("app").await.unwrap().unwrap();
        assert_eq!(retrieved.version, 2);
        assert_eq!(etag, etag2);
    }

    #[test]
    fn sanitize_app_id_strips_invalid_chars() {
        assert_eq!(sanitize_app_id("my-app_v1.0"), "my-app_v1.0");
        assert_eq!(sanitize_app_id("com.example/app"), "com.example_app");
        assert_eq!(sanitize_app_id("../../../etc/passwd"), ".._.._.._etc_passwd");
    }
}
