//! The dedicated Xvfb display: Chrome for `serve`/`probe` never touches the desktop (D2, AC3, AC4).

use std::{
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use tokio::time::{sleep, Instant};

pub const DEFAULT_SOCKET_DIR: &str = "/tmp/.X11-unix";
/// Only this display has a systemd unit the bridge may start.
const MANAGED_DISPLAY: &str = ":94";
const UNIT: &str = "azam-images-bridge-xvfb.service";
const POLL: Duration = Duration::from_millis(100);

/// Which X server the browser opens on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisplayTarget {
    /// The dedicated (invisible) display, whatever `DISPLAY` the process inherited.
    Dedicated(String),
    /// The inherited desktop `DISPLAY` (interactive `login`).
    Desktop,
}

fn socket_path(display: &str, socket_dir: &Path) -> Result<PathBuf, String> {
    display
        .strip_prefix(':')
        .filter(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
        .map(|number| socket_dir.join(format!("X{number}")))
        .ok_or_else(|| format!("xvfb_unavailable: display inválido: {display}"))
}

/// True when `display` accepts connections right now (read-only: never starts the unit).
pub fn display_accepts(display: &str, socket_dir: &Path) -> bool {
    socket_path(display, socket_dir).is_ok_and(|socket| UnixStream::connect(socket).is_ok())
}

/// `systemctl --user start` of the Xvfb unit; the error carries its stderr.
pub fn systemctl_starter() -> Result<(), String> {
    run_starter("systemctl", &["--user", "start", UNIT])
}

fn run_starter(program: &str, args: &[&str]) -> Result<(), String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("{program}: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

/// Succeeds when `display` accepts connections; for `:94` it starts the unit once when it does not.
pub async fn ensure_display<F>(
    display: &str,
    wait: Duration,
    socket_dir: &Path,
    starter: F,
) -> Result<(), String>
where
    F: FnOnce() -> Result<(), String> + Send + 'static,
{
    let socket = socket_path(display, socket_dir)?;
    if UnixStream::connect(&socket).is_ok() {
        return Ok(());
    }
    let mut start_error = None;
    if display == MANAGED_DISPLAY {
        let started = tokio::task::spawn_blocking(starter)
            .await
            .map_err(|error| format!("xvfb_unavailable: starter falhou: {error}"))?;
        start_error = started.err();
        let deadline = Instant::now() + wait;
        while Instant::now() < deadline {
            if UnixStream::connect(&socket).is_ok() {
                return Ok(());
            }
            sleep(POLL).await;
        }
        if UnixStream::connect(&socket).is_ok() {
            return Ok(());
        }
    }
    let mut message = format!("xvfb_unavailable: Xvfb {display} indisponível");
    if display == MANAGED_DISPLAY {
        message.push_str(&format!(
            "; inicie com `systemctl --user start {UNIT}` (ou rode scripts/install.sh)"
        ));
        if let Some(error) = start_error {
            message.push_str(&format!(" (systemctl: {error})"));
            let missing = missing_session_env(|name| std::env::var_os(name));
            if !missing.is_empty() {
                message.push_str(&format!(
                    "; o ambiente não tem {}, necessário ao systemctl --user",
                    missing.join(" nem ")
                ));
            }
        }
    } else {
        message.push_str("; inicie esse Xvfb manualmente (só :94 é gerenciado pelo bridge)");
    }
    Err(message)
}

/// Session variables `systemctl --user` needs that `lookup` reports unset or empty.
fn missing_session_env(lookup: impl Fn(&str) -> Option<std::ffi::OsString>) -> Vec<&'static str> {
    ["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"]
        .into_iter()
        .filter(|name| lookup(name).is_none_or(|value| value.is_empty()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_reports_success_stderr_and_a_missing_program() {
        assert_eq!(run_starter("true", &[]), Ok(()));
        assert_eq!(
            run_starter("sh", &["-c", "echo ' unit not found ' >&2; exit 1"]),
            Err("unit not found".to_owned())
        );
        let error = run_starter("/nonexistent/azam-starter", &[]).expect_err("missing");
        assert!(error.starts_with("/nonexistent/azam-starter: "), "{error}");
    }

    #[test]
    fn missing_session_env_lists_unset_and_empty_variables() {
        assert_eq!(
            missing_session_env(|name| (name == "XDG_RUNTIME_DIR").then(|| "/run/user/1".into())),
            vec!["DBUS_SESSION_BUS_ADDRESS"]
        );
        assert_eq!(
            missing_session_env(|_| Some("".into())),
            vec!["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"]
        );
        assert!(missing_session_env(|_| Some("x".into())).is_empty());
    }
    use std::{
        os::unix::net::UnixListener,
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
    };

    #[test]
    fn display_accepts_is_read_only_and_validates_the_name() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(!display_accepts(":94", dir.path()));
        assert!(!display_accepts("94", dir.path()));
        let _listener = UnixListener::bind(dir.path().join("X94")).expect("bind");
        assert!(display_accepts(":94", dir.path()));
    }

    #[tokio::test]
    async fn missing_socket_and_idle_starter_fail_fast_with_the_stable_prefix() {
        let dir = tempfile::tempdir().expect("tempdir");
        let started = std::time::Instant::now();
        let error = ensure_display(":94", Duration::from_millis(300), dir.path(), || Ok(()))
            .await
            .expect_err("must fail");
        assert!(error.starts_with("xvfb_unavailable:"), "{error}");
        assert!(error.contains("Xvfb :94 indisponível"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn starter_that_brings_the_socket_up_succeeds() {
        let dir = tempfile::tempdir().expect("tempdir");
        let socket = dir.path().join("X94");
        let keep = Arc::new(std::sync::Mutex::new(None));
        let held = keep.clone();
        let result = ensure_display(":94", Duration::from_secs(2), dir.path(), move || {
            *held.lock().unwrap() = Some(UnixListener::bind(&socket).map_err(|e| e.to_string())?);
            Ok(())
        })
        .await;
        assert!(result.is_ok(), "{result:?}");
    }

    #[tokio::test]
    async fn other_displays_never_run_the_starter() {
        let dir = tempfile::tempdir().expect("tempdir");
        let called = Arc::new(AtomicBool::new(false));
        let flag = called.clone();
        let error = ensure_display(":95", Duration::from_millis(200), dir.path(), move || {
            flag.store(true, Ordering::SeqCst);
            Ok(())
        })
        .await
        .expect_err("must fail");
        assert!(error.starts_with("xvfb_unavailable:"), "{error}");
        assert!(!called.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn listening_socket_skips_the_starter() {
        let dir = tempfile::tempdir().expect("tempdir");
        let _listener = UnixListener::bind(dir.path().join("X94")).expect("bind");
        let called = Arc::new(AtomicBool::new(false));
        let flag = called.clone();
        ensure_display(":94", Duration::from_millis(200), dir.path(), move || {
            flag.store(true, Ordering::SeqCst);
            Ok(())
        })
        .await
        .expect("already up");
        assert!(!called.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn a_stale_socket_file_is_not_a_listening_display() {
        let dir = tempfile::tempdir().expect("tempdir");
        // A plain file, not a bound-then-dropped listener: a sibling test's fork can hold the
        // listener fd until exec, keeping it connectable (observed 1/20 full-suite runs).
        std::fs::write(dir.path().join("X94"), b"").expect("stale file");
        let result = ensure_display(":94", Duration::from_millis(200), dir.path(), || {
            Err("boom".to_owned())
        })
        .await;
        assert!(result.expect_err("dead").contains("systemctl: boom"));
    }

    #[tokio::test]
    async fn malformed_display_is_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        for bad in ["94", ":", ":9x", ":94.0"] {
            let result =
                ensure_display(bad, Duration::from_millis(50), dir.path(), || Ok(())).await;
            assert!(result.is_err(), "{bad}");
        }
    }
}
