//! Logging and tracing setup: stderr text, daily JSON file, optional OTLP.
//! stdout is never touched (it carries the MCP protocol in `serve`).

pub mod artifacts;
// `state_dir_from` etc. are used by the report subcommand (later task).
#[allow(dead_code)]
pub mod calls;
pub mod error;
#[cfg(feature = "otel")]
mod otel;
pub mod trace;

use std::{os::unix::fs::DirBuilderExt, path::Path, time::Duration};
use tracing_appender::{non_blocking::WorkerGuard, rolling};
use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

const LOG_FILES_KEPT: usize = 14;
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// Keeps the file writer alive and flushes the exporter on `shutdown`.
pub struct TelemetryGuard {
    _file: Option<WorkerGuard>,
    #[cfg(feature = "otel")]
    provider: Option<opentelemetry_sdk::trace::SdkTracerProvider>,
}

/// OTLP is on only with a non-empty OTLP endpoint and `OTEL_SDK_DISABLED` != "true" (D3).
#[cfg_attr(not(feature = "otel"), allow(dead_code))]
pub fn otlp_enabled(env: impl Fn(&str) -> Option<String>) -> bool {
    let set = |key: &str| env(key).is_some_and(|value| !value.trim().is_empty());
    let disabled = env("OTEL_SDK_DISABLED").is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
    !disabled && (set("OTEL_EXPORTER_OTLP_ENDPOINT") || set("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT"))
}

fn filter() -> EnvFilter {
    EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("azam_images_bridge=info,warn"))
}

pub(crate) fn private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
}

/// Daily JSON log writer; `max_log_files` prunes old files. None when the dir is unusable.
fn file_writer(
    dir: &Path,
) -> Result<(tracing_appender::non_blocking::NonBlocking, WorkerGuard), String> {
    private_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let appender = rolling::RollingFileAppender::builder()
        .rotation(rolling::Rotation::DAILY)
        .filename_prefix("bridge")
        .filename_suffix("jsonl")
        .max_log_files(LOG_FILES_KEPT)
        .build(dir)
        .map_err(|error| error.to_string())?;
    Ok(tracing_appender::non_blocking(appender))
}

/// Must be called inside the tokio runtime. Never fails: a broken file or OTLP
/// setup degrades to stderr-only logging with a warning.
pub fn init() -> TelemetryGuard {
    let stderr = fmt::layer().with_writer(std::io::stderr).with_ansi(false);
    let (file_layer, file_guard, file_error) =
        match calls::state_dir().and_then(|dir| file_writer(&dir.join("logs"))) {
            Ok((writer, guard)) => (
                Some(fmt::layer().json().with_writer(writer).with_ansi(false)),
                Some(guard),
                None,
            ),
            Err(error) => (None, None, Some(error)),
        };
    let registry = tracing_subscriber::registry()
        .with(filter())
        .with(stderr)
        .with(file_layer);

    #[cfg(feature = "otel")]
    let (provider, otel_error) = if otlp_enabled(|key| std::env::var(key).ok()) {
        match otel::layer() {
            Ok((provider, layer)) => {
                registry.with(layer).init();
                (Some(provider), None)
            }
            Err(error) => {
                registry.init();
                (None, Some(error))
            }
        }
    } else {
        registry.init();
        (None, None)
    };
    #[cfg(not(feature = "otel"))]
    registry.init();

    if let Some(error) = file_error {
        tracing::warn!("file logging disabled: {error}");
    }
    #[cfg(feature = "otel")]
    if let Some(error) = otel_error {
        tracing::warn!("otlp export disabled: {error}");
    }
    install_panic_hook();
    TelemetryGuard {
        _file: file_guard,
        #[cfg(feature = "otel")]
        provider,
    }
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(panic = %info, "panic");
        previous(info);
    }));
}

impl TelemetryGuard {
    /// Flushes and stops the OTLP exporter, waiting at most 5 s.
    pub async fn shutdown(self) {
        #[cfg(feature = "otel")]
        if let Some(provider) = self.provider {
            let work = tokio::task::spawn_blocking(move || {
                let _ = provider.force_flush();
                let _ = provider.shutdown();
            });
            if tokio::time::timeout(SHUTDOWN_TIMEOUT, work).await.is_err() {
                tracing::warn!("otlp flush timed out");
            }
        }
        #[cfg(not(feature = "otel"))]
        let _ = SHUTDOWN_TIMEOUT;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled(pairs: &[(&str, &str)]) -> bool {
        otlp_enabled(|key| {
            pairs
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| (*v).to_owned())
        })
    }

    #[test]
    fn otlp_env_matrix() {
        assert!(!enabled(&[]));
        assert!(!enabled(&[("OTEL_EXPORTER_OTLP_ENDPOINT", "")]));
        assert!(!enabled(&[("OTEL_EXPORTER_OTLP_ENDPOINT", "  ")]));
        assert!(enabled(&[("OTEL_EXPORTER_OTLP_ENDPOINT", "http://x:4318")]));
        assert!(enabled(&[(
            "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
            "http://x/v1/traces"
        )]));
        assert!(!enabled(&[
            ("OTEL_EXPORTER_OTLP_ENDPOINT", "http://x"),
            ("OTEL_SDK_DISABLED", "true")
        ]));
        assert!(enabled(&[
            ("OTEL_EXPORTER_OTLP_ENDPOINT", "http://x"),
            ("OTEL_SDK_DISABLED", "false")
        ]));
    }
}
