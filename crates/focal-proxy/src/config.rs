use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct ProxyConfig {
    pub listen_addr: String,
    pub storage_dir: PathBuf,
    pub max_batch_bytes: usize,
    pub require_checksum: bool,
    /// PostgreSQL connection string.  When set the proxy uses `PgStorage`;
    /// when absent it falls back to `LocalDiskStorage`.
    pub database_url: Option<String>,
}

impl ProxyConfig {
    pub fn from_env() -> Self {
        Self {
            listen_addr: std::env::var("FOCAL_LISTEN_ADDR")
                .unwrap_or_else(|_| "0.0.0.0:8080".to_owned()),

            storage_dir: std::env::var("FOCAL_STORAGE_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("/var/lib/focal-proxy")),

            max_batch_bytes: std::env::var("FOCAL_MAX_BATCH_BYTES")
                .ok()
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(50 * 1024 * 1024),

            require_checksum: std::env::var("FOCAL_REQUIRE_CHECKSUM")
                .map(|s| {
                    let lower = s.to_lowercase();
                    lower != "false" && lower != "0" && lower != "no"
                })
                .unwrap_or(true),

            database_url: std::env::var("DATABASE_URL").ok(),
        }
    }
}
