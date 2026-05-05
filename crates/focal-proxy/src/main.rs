mod config;
mod error;
mod routes;
mod storage;
mod telemetry;

use std::sync::Arc;

use routes::AppState;
use storage::{LocalDiskStorage, PgStorage};

#[tokio::main]
async fn main() {
    telemetry::init_tracing();

    let cfg = config::ProxyConfig::from_env();

    tracing::info!(
        version          = env!("CARGO_PKG_VERSION"),
        listen_addr      = cfg.listen_addr.as_str(),
        require_checksum = cfg.require_checksum,
        storage_backend  = if cfg.database_url.is_some() { "postgres" } else { "local_disk" },
        "focal-proxy starting"
    );

    let storage: Arc<dyn storage::StorageBackend> = match &cfg.database_url {
        Some(url) => {
            tracing::info!("connecting to PostgreSQL…");
            let pool = sqlx::postgres::PgPoolOptions::new()
                .max_connections(20)
                .connect(url)
                .await
                .unwrap_or_else(|e| {
                    tracing::error!(error = %e, "failed to connect to PostgreSQL");
                    std::process::exit(1);
                });

            // Run embedded migrations — path is relative to CARGO_MANIFEST_DIR.
            sqlx::migrate!("./migrations")
                .run(&pool)
                .await
                .unwrap_or_else(|e| {
                    tracing::error!(error = %e, "database migration failed");
                    std::process::exit(1);
                });

            tracing::info!("database migrations applied");
            Arc::new(PgStorage::new(pool))
        }
        None => {
            tracing::info!(
                path = cfg.storage_dir.display().to_string().as_str(),
                "using local disk storage"
            );
            let disk = LocalDiskStorage::new(cfg.storage_dir.clone()).unwrap_or_else(|e| {
                tracing::error!(
                    path  = cfg.storage_dir.display().to_string().as_str(),
                    error = %e,
                    "failed to initialise storage directory"
                );
                std::process::exit(1);
            });
            Arc::new(disk)
        }
    };

    let state = AppState {
        config: Arc::new(cfg.clone()),
        storage,
    };

    let router = routes::build_router(state);

    let listener = tokio::net::TcpListener::bind(&cfg.listen_addr)
        .await
        .unwrap_or_else(|e| {
            tracing::error!(addr = cfg.listen_addr.as_str(), error = %e, "failed to bind");
            std::process::exit(1);
        });

    tracing::info!(addr = cfg.listen_addr.as_str(), "listening");

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .unwrap_or_else(|e| {
            tracing::error!(error = %e, "server error");
            std::process::exit(1);
        });

    tracing::info!("focal-proxy shut down cleanly");
}

async fn shutdown_signal() {
    use tokio::signal;

    let ctrl_c = async {
        signal::ctrl_c().await.expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let sigterm = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let sigterm = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c  => {},
        _ = sigterm => {},
    }

    tracing::info!("shutdown signal received; draining connections");
}
