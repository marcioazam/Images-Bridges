use super::xvfb::DisplayTarget;
use crate::config::{Config, Paths};
use nix::{
    fcntl::{Flock, FlockArg},
    sys::signal::{kill, killpg, Signal},
    unistd::Pid,
};
use serde::Deserialize;
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{sleep, Instant},
};
use tracing::info;

const START_TIMEOUT: Duration = Duration::from_secs(30);
const TERMINATE_GRACE: Duration = Duration::from_secs(3);
/// Time for Chrome to flush cookies and stop its helpers after SIGTERM.
pub const LEADER_CLOSE_GRACE: Duration = Duration::from_secs(10);
/// The same when the process is leaving and its client waits for it (`CLEAN_EXIT_WAIT` in the
/// tests is 15 s: this plus the two `TERMINATE_GRACE` steps must fit).
pub const EXIT_LEADER_GRACE: Duration = Duration::from_secs(5);
/// Tries at an endpoint of a browser that is already running.
const ENDPOINT_ATTEMPTS: u32 = 3;

pub fn ensure_private_dir(path: &Path) -> Result<(), String> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|error| format!("Could not create {}: {error}", path.display()))?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("Could not restrict {}: {error}", path.display()))
}

pub struct ProfileLock(#[allow(dead_code)] Flock<File>);

const LOCK_POLL: Duration = Duration::from_millis(250);

/// Waits (polling every 250 ms) until `deadline` for the exclusive profile lock.
pub async fn lock_profile(paths: &Paths, deadline: Instant) -> Result<ProfileLock, String> {
    ensure_private_dir(&paths.home)?;
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(&paths.lock_file)
        .map_err(|error| format!("Could not open {}: {error}", paths.lock_file.display()))?;
    loop {
        match Flock::lock(file, FlockArg::LockExclusiveNonblock) {
            Ok(lock) => return Ok(ProfileLock(lock)),
            Err((returned, _)) => file = returned,
        }
        if Instant::now() >= deadline {
            return Err("ocupado: outra geração está usando o perfil".to_owned());
        }
        sleep(LOCK_POLL).await;
    }
}

pub async fn reserve_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|error| format!("Could not reserve browser CDP port: {error}"))?;
    listener
        .local_addr()
        .map(|address| address.port())
        .map_err(|error| format!("Could not read browser CDP port: {error}"))
}

pub struct LaunchOptions<'a> {
    pub executable: &'a Path,
    pub paths: &'a Paths,
    pub url: &'a str,
    pub cdp_port: Option<u16>,
    pub display: DisplayTarget,
}

pub fn launch_browser(options: &LaunchOptions<'_>) -> Result<Child, String> {
    if options.display == DisplayTarget::Desktop
        && std::env::var_os("DISPLAY").is_none_or(|display| display.is_empty())
    {
        return Err("DISPLAY is not set; the browser needs an X server (Xvfb)".to_owned());
    }
    ensure_private_dir(&options.paths.chrome_profile)?;
    browser_command(options).spawn().map_err(|error| {
        format!(
            "Could not launch browser {}: {error}",
            options.executable.display()
        )
    })
}

fn browser_command(options: &LaunchOptions<'_>) -> Command {
    let mut command = Command::new(options.executable);
    command
        .arg(format!(
            "--user-data-dir={}",
            options.paths.chrome_profile.display()
        ))
        .args([
            "--new-window",
            "--no-first-run",
            "--no-default-browser-check",
            "--password-store=basic",
            "--autoplay-policy=no-user-gesture-required",
            "--disable-background-timer-throttling",
            "--disable-renderer-backgrounding",
            "--disable-backgrounding-occluded-windows",
            "--hide-crash-restore-bubble",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    if let DisplayTarget::Dedicated(display) = &options.display {
        // The inherited DISPLAY (desktop) is overridden; Wayland would bypass the X display.
        command
            .env("DISPLAY", display)
            .env_remove("WAYLAND_DISPLAY");
    }
    match options.cdp_port {
        Some(port) => {
            // The user session exports WAYLAND_DISPLAY; with it Chrome picks Wayland and opens on
            // the desktop instead of the Xvfb named by DISPLAY.
            command
                .env_remove("WAYLAND_DISPLAY")
                .arg("--ozone-platform=x11")
                .arg(format!("--remote-debugging-port={port}"))
                .arg("--remote-debugging-address=127.0.0.1")
                .arg("about:blank");
        }
        None => {
            command.arg(options.url);
        }
    }
    command
}

pub fn terminate_process_group(child: &mut Child) {
    terminate_child_group(child, LEADER_CLOSE_GRACE);
}

/// SIGTERM to the leader first, then the whole group, then SIGKILL; `leader_grace` is how long
/// the leader gets to shut down on its own.
pub fn terminate_child_group(child: &mut Child, leader_grace: Duration) {
    terminate_group(child.id(), leader_grace, || {
        matches!(child.try_wait(), Ok(Some(_)))
    });
}

/// The same for a browser this handle does not own (another process launched it, or this one
/// in an earlier call): its leader is gone once it no longer runs or only waits to be reaped.
pub fn terminate_foreign_group(pid: u32, leader_grace: Duration) {
    let Ok(running) = i32::try_from(pid) else {
        return;
    };
    terminate_group(pid, leader_grace, || !process_alive(running));
}

fn terminate_group(leader: u32, leader_grace: Duration, mut leader_gone: impl FnMut() -> bool) {
    // Never signal the caller's own group (0), init or a negative id.
    let Some(pgid) = i32::try_from(leader).ok().filter(|pgid| *pgid > 1) else {
        return;
    };
    let group = Pid::from_raw(pgid);
    // Only the browser gets SIGTERM: it shuts its helpers down after flushing the cookie store.
    let _ = kill(group, Signal::SIGTERM);
    let deadline = std::time::Instant::now() + leader_grace;
    while std::time::Instant::now() < deadline {
        if leader_gone() {
            let _ = killpg(group, Signal::SIGKILL);
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = killpg(group, Signal::SIGTERM);
    std::thread::sleep(TERMINATE_GRACE);
    let _ = killpg(group, Signal::SIGKILL);
    let kill_deadline = std::time::Instant::now() + TERMINATE_GRACE;
    while std::time::Instant::now() < kill_deadline {
        if leader_gone() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The process runs: it exists and is not a zombie waiting for its parent.
fn process_alive(pid: i32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat"))
        .is_ok_and(|stat| !stat.rsplit(") ").next().unwrap_or("").starts_with('Z'))
}

/// True when a command line names `profile` itself or a path inside it. Chrome rewrites its
/// command line with spaces instead of NULs, so both separators count.
fn names_profile(cmdline: &[u8], profile: &[u8]) -> bool {
    !profile.is_empty()
        && cmdline
            .windows(profile.len())
            .enumerate()
            .any(|(at, window)| {
                window == profile
                    && matches!(
                        cmdline.get(at + profile.len()),
                        None | Some(0 | b' ' | b'/')
                    )
            })
}

/// Kills whatever still runs on the dedicated profile (helpers outside the process group, or a
/// Chrome left by a crash) and waits briefly for it to go. Returns how many were killed.
pub fn sweep_profile(profile: &Path) -> usize {
    let profile = profile.as_os_str().as_encoded_bytes();
    let own = std::process::id();
    let mut killed = Vec::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return 0;
    };
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<i32>().ok())
        else {
            continue;
        };
        if pid as u32 == own {
            continue;
        }
        let Ok(cmdline) = fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        if names_profile(&cmdline, profile) && kill(Pid::from_raw(pid), Signal::SIGKILL).is_ok() {
            killed.push(pid);
        }
    }
    let deadline = std::time::Instant::now() + TERMINATE_GRACE;
    while std::time::Instant::now() < deadline && killed.iter().any(|pid| process_alive(*pid)) {
        std::thread::sleep(Duration::from_millis(50));
    }
    killed.len()
}

/// Minimal HTTP/1.1 GET on Chrome's loopback DevTools port (no HTTP client dependency).
async fn http_get_json(port: u16, path: &str) -> Result<Vec<u8>, String> {
    let exchange = async {
        let mut stream = TcpStream::connect(("127.0.0.1", port))
            .await
            .map_err(|error| error.to_string())?;
        let request = devtools_request(port, path);
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|error| error.to_string())?;
        // Chrome keeps the socket open after the reply, so stop once Content-Length bytes arrived.
        let mut raw = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let read = stream
                .read(&mut chunk)
                .await
                .map_err(|error| error.to_string())?;
            if read == 0 {
                break;
            }
            raw.extend_from_slice(&chunk[..read]);
            if response_complete(&raw) {
                break;
            }
        }
        Ok::<_, String>(raw)
    };
    let raw = tokio::time::timeout(Duration::from_millis(750), exchange)
        .await
        .map_err(|_| "timeout".to_owned())??;
    split_http_response(&raw)
}

/// Chrome 158's DevTools endpoint answers HTTP/1.0 with an empty reply (observed 2026-11-25).
fn devtools_request(port: u16, path: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")
}

fn response_complete(raw: &[u8]) -> bool {
    let Some(split) = raw.windows(4).position(|window| window == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&raw[..split]);
    head.lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .is_some_and(|length| raw.len() >= split + 4 + length)
}

fn split_http_response(raw: &[u8]) -> Result<Vec<u8>, String> {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response".to_owned())?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let status = head.lines().next().unwrap_or("");
    if !status
        .split_whitespace()
        .nth(1)
        .is_some_and(|code| code == "200")
    {
        return Err(format!("HTTP {status}"));
    }
    Ok(raw[split + 4..].to_vec())
}

pub async fn wait_for_json<T: for<'de> Deserialize<'de>>(
    port: u16,
    path: &str,
    child: &mut Child,
) -> Result<T, String> {
    let deadline = Instant::now() + START_TIMEOUT;
    let mut last_error = None;
    while Instant::now() < deadline {
        if let Some(status) = child
            .try_wait()
            .map_err(|error| format!("Could not inspect browser process: {error}"))?
        {
            return Err(format!(
                "The browser exited before CDP was ready ({status})"
            ));
        }
        match http_get_json(port, path).await {
            Ok(body) => {
                return serde_json::from_slice::<T>(&body)
                    .map_err(|error| format!("Could not parse browser CDP response: {error}"));
            }
            Err(error) => last_error = Some(error),
        }
        sleep(Duration::from_millis(100)).await;
    }
    Err(format!(
        "Browser did not expose CDP within {} seconds{}",
        START_TIMEOUT.as_secs(),
        last_error
            .map(|error| format!(": {error}"))
            .unwrap_or_default()
    ))
}

const EARLY_EXIT_WARNING: Duration = Duration::from_secs(3);

/// An endpoint of a browser that is already running (a few tries: the machine may be slow, and
/// a miss here costs a relaunch); `wait_for_json` is the one for a browser that is still starting.
pub(super) async fn get_json<T: for<'de> Deserialize<'de>>(
    port: u16,
    path: &str,
) -> Result<T, String> {
    let mut last_error = String::new();
    for attempt in 0..ENDPOINT_ATTEMPTS {
        if attempt > 0 {
            sleep(Duration::from_millis(200)).await;
        }
        match http_get_json(port, path).await {
            Ok(body) => {
                return serde_json::from_slice::<T>(&body)
                    .map_err(|error| format!("Could not parse browser CDP response: {error}"));
            }
            Err(error) => last_error = error,
        }
    }
    Err(format!("Browser CDP did not answer {path}: {last_error}"))
}

/// Opens `url` with the profile of `paths` on the current desktop for a manual sign-in. For the
/// Flow profile (`flow`) a warm browser is closed first: a second launch on the profile would be
/// handed to it, on the invisible display, instead of opening the window.
pub async fn run_login(
    config: &Config,
    paths: &Paths,
    url: &str,
    flow: bool,
) -> Result<(), String> {
    let _lock = lock_profile(paths, Instant::now()).await?;
    if flow {
        super::warm::close_for_login(paths);
    }
    let mut child = launch_browser(&LaunchOptions {
        executable: &config.browser_executable,
        paths,
        url,
        cdp_port: None,
        display: DisplayTarget::Desktop,
    })?;
    info!(
        url,
        "Chrome opened on the current DISPLAY; sign in, then close the window"
    );
    let started = std::time::Instant::now();
    let wait = tokio::task::spawn_blocking(move || {
        let status = child.wait();
        (child, status)
    });
    tokio::select! {
        joined = wait => {
            let (mut child, status) = joined.map_err(|error| format!("Login wait failed: {error}"))?;
            status.map_err(|error| format!("Could not wait for Chrome: {error}"))?;
            terminate_process_group(&mut child);
            if started.elapsed() < EARLY_EXIT_WARNING {
                return Err("Chrome exited immediately; another Chrome may already be using this profile".to_owned());
            }
            info!("sessão gravada no perfil dedicado");
            Ok(())
        }
        _ = tokio::signal::ctrl_c() => {
            Err("Interrupted; Chrome was left running for you to close".to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    /// Chrome's network service owns the cookie store; signalling the whole group at once lets
    /// it die before the browser flushes a rotated session cookie (profile logged out, 2026-11-25).
    #[test]
    fn terminate_signals_only_the_leader_while_it_shuts_down() {
        let root = tempfile::tempdir().expect("tempdir");
        let marks = root.path().join("marks");
        let script = format!(
            "trap 'echo helper-term >> {m}; exit 0' TERM; sleep 30 & wait",
            m = marks.display()
        );
        let leader = format!(
            "sh -c \"{script}\" & trap 'sleep 0.3; echo leader-term >> {m}; exit 0' TERM; sleep 30 & wait",
            m = marks.display()
        );
        let mut command = Command::new("sh");
        command.args(["-c", &leader]);
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn().expect("spawn group");
        std::thread::sleep(Duration::from_millis(300));
        terminate_process_group(&mut child);
        let marks = fs::read_to_string(&marks).unwrap_or_default();
        assert!(
            marks.contains("leader-term"),
            "leader must shut down: {marks:?}"
        );
        assert!(
            !marks.contains("helper-term"),
            "helpers must not get SIGTERM while the leader shuts down: {marks:?}"
        );
        assert!(matches!(child.try_wait(), Ok(Some(_))));
    }

    #[test]
    fn devtools_request_uses_http_1_1_and_closes() {
        let request = devtools_request(9222, "/json/list");
        assert!(request.starts_with("GET /json/list HTTP/1.1\r\n"));
        assert!(request.contains("\r\nConnection: close\r\n"));
        assert!(request.ends_with("\r\n\r\n"));
    }

    #[test]
    fn response_completes_at_content_length() {
        let head = b"HTTP/1.1 200 OK\r\nContent-Length:4\r\n\r\n";
        assert!(!response_complete(&head[..10]));
        assert!(!response_complete(&[&head[..], b"{}"].concat()));
        assert!(response_complete(&[&head[..], b"{}{}"].concat()));
        assert!(!response_complete(b"HTTP/1.1 200 OK\r\n\r\n{}"));
    }

    #[tokio::test]
    async fn profile_lock_waits_then_fails_at_the_deadline_and_frees_on_drop() {
        let root = tempfile::tempdir().expect("tempdir");
        let paths = Paths::from_home(&root.path().join("home"));
        let first = lock_profile(&paths, Instant::now())
            .await
            .expect("first lock");
        let started = Instant::now();
        let error = lock_profile(&paths, started + Duration::from_millis(600))
            .await
            .err()
            .expect("second lock must be refused");
        assert!(error.starts_with("ocupado"), "{error}");
        assert!(
            started.elapsed() >= Duration::from_millis(500),
            "it must wait"
        );
        drop(first);
        assert!(lock_profile(&paths, Instant::now()).await.is_ok());
        let mode = fs::metadata(&paths.home)
            .expect("stat")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[tokio::test]
    async fn profile_lock_is_taken_when_released_during_the_wait() {
        let root = tempfile::tempdir().expect("tempdir");
        let paths = Paths::from_home(&root.path().join("home"));
        let first = lock_profile(&paths, Instant::now())
            .await
            .expect("first lock");
        tokio::spawn(async move {
            sleep(Duration::from_millis(300)).await;
            drop(first);
        });
        let waiting = lock_profile(&paths, Instant::now() + Duration::from_secs(5)).await;
        assert!(waiting.is_ok());
    }

    #[test]
    fn http_response_is_split_and_status_checked() {
        let ok = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]";
        assert_eq!(split_http_response(ok).unwrap(), b"[]");
        assert!(split_http_response(b"HTTP/1.1 404 Not Found\r\n\r\nx").is_err());
        assert!(split_http_response(b"garbage").is_err());
    }

    #[test]
    fn profile_names_match_whole_paths_with_either_separator() {
        let profile = b"/s/chrome-profile";
        assert!(names_profile(
            b"chrome\0--user-data-dir=/s/chrome-profile\0x",
            profile
        ));
        assert!(names_profile(
            b"chrome --user-data-dir=/s/chrome-profile --x",
            profile
        ));
        assert!(names_profile(
            b"crashpad\0--database=/s/chrome-profile/Crash",
            profile
        ));
        assert!(names_profile(b"/s/chrome-profile", profile));
        assert!(!names_profile(
            b"chrome --user-data-dir=/s/chrome-profile-old",
            profile
        ));
        assert!(!names_profile(b"anything", b""));
    }

    #[test]
    #[serial]
    fn sweeping_kills_only_processes_on_the_profile() {
        let root = tempfile::tempdir().expect("tempdir");
        let profile = root.path().join("chrome-profile");
        let spawn = |marker: &Path| {
            Command::new("sh")
                .args(["-c", "sleep 30; true"])
                .arg(marker)
                .spawn()
                .expect("spawns")
        };
        let mut ours = spawn(&profile.join("Default"));
        let mut other = spawn(&root.path().join("chrome-profile-old"));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(sweep_profile(&profile), 1);
        assert!(
            ours.try_wait().expect("polls").is_some(),
            "the profile process is gone"
        );
        assert!(
            other.try_wait().expect("polls").is_none(),
            "other paths survive"
        );
        let _ = other.kill();
        let _ = other.wait();
    }

    #[test]
    fn the_service_browser_stays_on_the_dedicated_display_and_login_stays_visible() {
        let paths = Paths::from_home(Path::new("/home/x"));
        let options = |cdp_port, display| LaunchOptions {
            executable: Path::new("/opt/chrome"),
            paths: &paths,
            url: "https://chatgpt.com/",
            cdp_port,
            display,
        };
        let service = browser_command(&options(
            Some(9222),
            DisplayTarget::Dedicated(":94".to_owned()),
        ));
        let args: Vec<_> = service.get_args().collect();
        assert!(args.contains(&std::ffi::OsStr::new("--ozone-platform=x11")));
        assert!(args.contains(&std::ffi::OsStr::new("--hide-crash-restore-bubble")));
        let envs: Vec<_> = service.get_envs().collect();
        assert!(envs.contains(&(
            std::ffi::OsStr::new("DISPLAY"),
            Some(std::ffi::OsStr::new(":94"))
        )));
        assert!(envs.contains(&(std::ffi::OsStr::new("WAYLAND_DISPLAY"), None)));

        let login = browser_command(&options(None, DisplayTarget::Desktop));
        assert!(!login
            .get_args()
            .any(|arg| arg.to_string_lossy().starts_with("--ozone-platform")));
        assert_eq!(login.get_envs().count(), 0);
    }
}
