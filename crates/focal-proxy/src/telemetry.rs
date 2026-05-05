use tracing_subscriber::{fmt, EnvFilter};

/// Initialise the global tracing subscriber.
///
/// Reads `RUST_LOG` for the filter expression; when unset defaults to
/// `focal_proxy=info,tower_http=debug` so HTTP access logs are visible but
/// other crates stay quiet.
///
/// Output is newline-delimited JSON so it is compatible with log aggregators
/// (Datadog, Loki, CloudWatch, etc.).
pub fn init_tracing() {
    fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("focal_proxy=info,tower_http=debug")),
        )
        .json()
        .with_target(true)
        .with_thread_ids(false)
        .with_current_span(false)
        .init();
}
