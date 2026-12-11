//! The warm NanoBanana browser (ADR 0012): after a successful call Chrome and the project tab stay
//! open, and a state file tells every `serve` process which browser that is. Whoever holds the
//! profile lock may reuse it, close it when it idles (`spawn_idle_closer`) or when the process
//! leaves (`close_on_exit`). Nothing in the file is trusted: a PID is signalled or connected to
//! only after `is_browser` finds the profile's own browser behind it. The session side (start,
//! reuse, release) is in `mod.rs`.

use super::{
    process::{
        lock_profile, sweep_profile, terminate_child_group, terminate_foreign_group,
        EXIT_LEADER_GRACE, LEADER_CLOSE_GRACE,
    },
    CdpTarget,
};
use crate::config::Paths;
use nix::unistd::{getpgid, Pid};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Child,
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    task::JoinHandle,
    time::{sleep, Instant},
};
use tracing::{info, warn};

const STATE_FILE: &str = "flow-browser.json";
/// The closer wakes up every half of the idle time, within these bounds.
const CLOSER_PERIOD: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(30));

/// The browser this process launched and left open. Holding the `Child` keeps the drop of the
/// session from closing it and lets `reap_launched` collect the zombie once it is gone.
static LAUNCHED: Mutex<Option<Child>> = Mutex::new(None);

/// `<AZAM_IMAGES_HOME>/flow-browser.json`, beside the profile (which holds the cookies).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct WarmState {
    pub pid: u32,
    /// The browser leads its own group (`process_group(0)`): equal to `pid`.
    pub pgid: u32,
    pub port: u16,
    pub started_ms: u64,
    pub last_used_ms: u64,
    /// The `serve` that launched it: for diagnosis, no decision reads it.
    pub owner_pid: u32,
    /// Where the cursor ended the last call, so the next one does not teleport it.
    #[serde(default)]
    pub cursor_x: Option<f64>,
    #[serde(default)]
    pub cursor_y: Option<f64>,
}

impl WarmState {
    pub(super) fn launched(pid: u32, port: u16) -> Self {
        let now = now_ms();
        Self {
            pid,
            pgid: pid,
            port,
            started_ms: now,
            last_used_ms: now,
            owner_pid: std::process::id(),
            cursor_x: None,
            cursor_y: None,
        }
    }

    fn idle_ms(&self, now: u64) -> u64 {
        now.saturating_sub(self.last_used_ms)
    }

    fn expired(&self, now: u64, idle: Duration) -> bool {
        u128::from(self.idle_ms(now)) >= idle.as_millis()
    }
}

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

fn state_path(paths: &Paths) -> PathBuf {
    paths.home.join(STATE_FILE)
}

/// A missing or unreadable file means no warm browser.
pub(super) fn read_state(paths: &Paths) -> Option<WarmState> {
    serde_json::from_str(&fs::read_to_string(state_path(paths)).ok()?).ok()
}

/// Private (0600) and atomic: written beside the final name, then renamed over it.
pub(super) fn write_state(paths: &Paths, state: &WarmState) -> Result<(), String> {
    let path = state_path(paths);
    let temp = path.with_extension("json.tmp");
    let body = serde_json::to_vec(state).map_err(|error| error.to_string())?;
    let _ = fs::remove_file(&temp);
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .and_then(|mut file| file.write_all(&body))
        .and_then(|()| fs::rename(&temp, &path))
        .map_err(|error| {
            let _ = fs::remove_file(&temp);
            format!("Could not write {}: {error}", path.display())
        })
}

pub(super) fn erase_state(paths: &Paths) {
    match fs::remove_file(state_path(paths)) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => warn!(%error, "could not erase the warm browser state"),
    }
}

/// `--user-data-dir=<profile>` as a whole argument of `cmdline` (NUL-separated, or with spaces
/// after Chrome rewrote it), never as the start of a longer path.
fn names_user_data_dir(cmdline: &[u8], profile: &Path) -> bool {
    let mut flag = b"--user-data-dir=".to_vec();
    flag.extend_from_slice(profile.as_os_str().as_encoded_bytes());
    cmdline.windows(flag.len()).enumerate().any(|(at, window)| {
        window == flag
            && (at == 0 || matches!(cmdline[at - 1], 0 | b' '))
            && matches!(cmdline.get(at + flag.len()), None | Some(0 | b' '))
    })
}

/// A5: the PID is alive, leads its own group and has this profile as its `--user-data-dir`. Any
/// other process, a recycled PID included, is not ours to connect to or to signal.
pub(super) fn is_browser(state: &WarmState, profile: &Path) -> bool {
    let Some(pid) = i32::try_from(state.pid).ok().filter(|pid| *pid > 1) else {
        return false;
    };
    state.pgid == state.pid
        && fs::read(format!("/proc/{pid}/cmdline"))
            .is_ok_and(|cmdline| names_user_data_dir(&cmdline, profile))
        && getpgid(Some(Pid::from_raw(pid))) == Ok(Pid::from_raw(pid))
}

/// `warm_browser` of `nanobanana_status`, read without the lock: only a validated browser counts
/// as open.
#[derive(Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct WarmBrowser {
    /// The state names a live browser of the Flow profile.
    pub open: bool,
    /// Seconds since a call last used it; null when closed.
    pub idle_seconds: Option<u64>,
    pub pid: Option<u32>,
    /// `AZAM_IMAGES_FLOW_IDLE_SECONDS` of this server; 0 means the warm session is off.
    pub idle_limit_seconds: u64,
}

pub fn warm_browser_status(paths: &Paths, idle: Duration) -> WarmBrowser {
    status_at(paths, idle, now_ms())
}

fn status_at(paths: &Paths, idle: Duration, now: u64) -> WarmBrowser {
    let open = read_state(paths).filter(|state| is_browser(state, &paths.chrome_profile));
    WarmBrowser {
        open: open.is_some(),
        idle_seconds: open.as_ref().map(|state| state.idle_ms(now) / 1000),
        pid: open.map(|state| state.pid),
        idle_limit_seconds: idle.as_secs(),
    }
}

fn launched_slot() -> MutexGuard<'static, Option<Child>> {
    LAUNCHED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps the browser this process launched; a handle left by an earlier launch is collected.
pub(super) fn keep_launched(child: Child) {
    if let Some(mut old) = launched_slot().replace(child) {
        let _ = old.try_wait();
    }
}

fn take_launched(pid: u32) -> Option<Child> {
    let mut slot = launched_slot();
    if slot.as_ref().is_some_and(|child| child.id() == pid) {
        slot.take()
    } else {
        None
    }
}

/// Collects the zombie of a browser this process launched once it is gone.
fn reap_launched() {
    let mut slot = launched_slot();
    if slot
        .as_mut()
        .is_some_and(|child| matches!(child.try_wait(), Ok(Some(_))))
    {
        *slot = None;
    }
}

/// Closes what `state` names and leaves the profile clean: the browser's group (only when
/// `is_browser` vouches for the PID), whatever else runs on the profile, and the state. The
/// caller holds the profile lock. Blocking: up to `leader_grace` plus a few seconds.
pub(super) fn close_warm(paths: &Paths, state: &WarmState, leader_grace: Duration) {
    if is_browser(state, &paths.chrome_profile) {
        match take_launched(state.pid) {
            Some(mut child) => terminate_child_group(&mut child, leader_grace),
            None => terminate_foreign_group(state.pid, leader_grace),
        }
    } else {
        warn!(
            pid = state.pid,
            "the warm browser state names no browser of this profile; nothing was signalled"
        );
    }
    let swept = sweep_profile(&paths.chrome_profile);
    if swept > 0 {
        warn!(swept, "killed browser processes left on the profile");
    }
    erase_state(paths);
}

/// `login --nanobanana` (the caller holds the lock): the warm browser, if any, closes first.
pub(super) fn close_for_login(paths: &Paths) {
    match read_state(paths) {
        Some(state) => close_warm(paths, &state, LEADER_CLOSE_GRACE),
        None => erase_state(paths),
    }
}

fn closer_period(idle: Duration) -> Duration {
    (idle / 2).clamp(CLOSER_PERIOD.0, CLOSER_PERIOD.1)
}

/// One round of the closer (A2): an expired browser closes unless a call holds the profile.
async fn close_expired(paths: &Paths, idle: Duration) {
    reap_launched();
    if !read_state(paths).is_some_and(|state| state.expired(now_ms(), idle)) {
        return;
    }
    // Try-lock, no waiting: a call in progress is never interrupted.
    let Ok(lock) = lock_profile(paths, Instant::now()).await else {
        return;
    };
    // Under the lock the state is final: a call may have used the browser since the first read.
    let now = now_ms();
    let Some(state) = read_state(paths).filter(|state| state.expired(now, idle)) else {
        return;
    };
    let paths = paths.clone();
    // The lock goes into the blocking task: it stays held until the browser is really gone.
    let _ = tokio::task::spawn_blocking(move || {
        let _lock = lock;
        info!(
            pid = state.pid,
            idle_seconds = state.idle_ms(now) / 1000,
            "closing the idle warm browser"
        );
        close_warm(&paths, &state, LEADER_CLOSE_GRACE);
    })
    .await;
}

/// A task per `serve` that closes an expired warm browser, whichever process launched it. A zero
/// `idle` keeps nothing warm, so there is nothing to close.
pub fn spawn_idle_closer(paths: Paths, idle: Duration) -> Option<JoinHandle<()>> {
    if idle.is_zero() {
        return None;
    }
    let period = closer_period(idle);
    Some(tokio::spawn(async move {
        loop {
            close_expired(&paths, idle).await;
            sleep(period).await;
        }
    }))
}

/// A4: the process is leaving, so a browser no call is using closes now, whatever its age. One a
/// call holds (the lock is taken) is left to that call.
pub async fn close_on_exit(paths: &Paths) {
    reap_launched();
    if !state_path(paths).exists() {
        return;
    }
    let Ok(lock) = lock_profile(paths, Instant::now()).await else {
        info!("the warm browser is in use by a call; left open");
        return;
    };
    let paths = paths.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let _lock = lock;
        match read_state(&paths) {
            Some(state) => close_warm(&paths, &state, EXIT_LEADER_GRACE),
            None => erase_state(&paths),
        }
    })
    .await;
}

/// The page of the project to attach to: the one already on the project, else the first page.
pub(super) fn pick_page(targets: &[CdpTarget], project: &str) -> Option<String> {
    let pages = || targets.iter().filter(|target| target.target_type == "page");
    pages()
        .find(|target| {
            target
                .url
                .as_deref()
                .is_some_and(|url| same_project(url, project))
        })
        .or_else(|| pages().next())
        .and_then(|target| target.websocket_url.clone())
}

/// The tab is on the project when its URL is the project's, or goes on from it (path, query,
/// fragment): `…/project/abc` is not `…/project/abcdef`.
pub(super) fn same_project(current: &str, project: &str) -> bool {
    current
        .strip_prefix(project)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '&', '#']))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use serial_test::serial;
    use std::{
        os::unix::{fs::PermissionsExt, process::CommandExt},
        process::Command,
    };

    pub(in crate::browser) fn paths_in(root: &Path) -> Paths {
        Paths::from_home(&root.join("home")).flow()
    }

    pub(in crate::browser) fn state(pid: u32) -> WarmState {
        WarmState {
            pid,
            pgid: pid,
            port: 9222,
            started_ms: 1_000,
            last_used_ms: 5_000,
            owner_pid: 7,
            cursor_x: Some(12.5),
            cursor_y: None,
        }
    }

    /// A stand-in for Chrome: a shell leading its own group (`leader`) with the profile as its
    /// `--user-data-dir`. Returned once its command line shows the profile: right after the spawn
    /// the kernel may still be in the `exec`, and `/proc/<pid>/cmdline` then reads empty (or the
    /// parent's). A test asserting at once failed about 1 run in 3 (gate of 2026-12-11, S10).
    pub(in crate::browser) fn stand_in(profile: &Path, leader: bool) -> Child {
        let mut command = Command::new("sh");
        command
            .args(["-c", "sleep 30; true", "sh"])
            .arg(format!("--user-data-dir={}", profile.display()));
        if leader {
            command.process_group(0);
        }
        let child = command.spawn().expect("spawn the stand-in");
        let pid = child.id();
        assert!(
            eventually(|| fs::read(format!("/proc/{pid}/cmdline"))
                .is_ok_and(|cmdline| names_user_data_dir(&cmdline, profile))),
            "the stand-in {pid} never showed its --user-data-dir"
        );
        child
    }

    /// Polls `done` for up to five seconds: a killed process needs a moment before the
    /// kernel lets its parent collect it.
    fn eventually(mut done: impl FnMut() -> bool) -> bool {
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while !done() {
            if std::time::Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        true
    }

    /// The process is gone or on its way out (its command line is empty).
    pub(in crate::browser) fn gone(pid: u32) -> bool {
        eventually(|| {
            fs::read(format!("/proc/{pid}/cmdline")).map_or(true, |cmdline| cmdline.is_empty())
        })
    }

    pub(in crate::browser) fn reap(mut child: Child) {
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn the_state_round_trips_privately_and_without_leftovers() {
        let root = tempfile::tempdir().unwrap();
        let paths = paths_in(root.path());
        fs::create_dir_all(&paths.home).unwrap();
        assert_eq!(read_state(&paths), None, "no file");
        write_state(&paths, &state(42)).unwrap();
        assert_eq!(read_state(&paths), Some(state(42)));
        let mode = fs::metadata(state_path(&paths))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let mut later = state(43);
        later.cursor_y = Some(7.0);
        write_state(&paths, &later).unwrap();
        assert_eq!(
            read_state(&paths),
            Some(later),
            "a second write replaces it"
        );
        let names: Vec<_> = fs::read_dir(&paths.home)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [STATE_FILE], "no temporary file is left");
        erase_state(&paths);
        erase_state(&paths);
        assert_eq!(read_state(&paths), None, "erasing twice is fine");
    }

    #[test]
    fn a_broken_or_unwritable_state_is_just_no_state() {
        let root = tempfile::tempdir().unwrap();
        let paths = paths_in(root.path());
        fs::create_dir_all(&paths.home).unwrap();
        for text in ["", "not json", "{\"pid\": 1}", "[1]"] {
            fs::write(state_path(&paths), text).unwrap();
            assert_eq!(read_state(&paths), None, "{text:?}");
        }
        let old = r#"{"pid":5,"pgid":5,"port":1,"started_ms":1,"last_used_ms":2,"owner_pid":3}"#;
        fs::write(state_path(&paths), old).unwrap();
        let read = read_state(&paths).expect("the cursor fields are optional");
        assert_eq!((read.cursor_x, read.cursor_y), (None, None));
        let lost = Paths::from_home(&root.path().join("missing/home")).flow();
        let error = write_state(&lost, &state(1)).unwrap_err();
        assert!(error.contains(STATE_FILE), "{error}");
    }

    #[test]
    fn the_idle_time_decides_expiry_and_the_closer_period() {
        let used = state(1);
        assert_eq!(used.idle_ms(7_500), 2_500);
        assert_eq!(used.idle_ms(1_000), 0, "a clock that went back is not idle");
        let idle = Duration::from_secs(2);
        assert!(!used.expired(6_999, idle));
        assert!(used.expired(7_000, idle));
        let launched = WarmState::launched(9, 1234);
        assert_eq!(
            (
                launched.pid,
                launched.pgid,
                launched.port,
                launched.owner_pid
            ),
            (9, 9, 1234, std::process::id())
        );
        assert_eq!(launched.started_ms, launched.last_used_ms);
        let seconds = |secs| closer_period(Duration::from_secs(secs)).as_secs_f64();
        assert_eq!(seconds(1), 1.0);
        assert_eq!(seconds(2), 1.0);
        assert_eq!(seconds(20), 10.0);
        assert_eq!(seconds(300), 30.0);
        assert_eq!(seconds(3600), 30.0);
    }

    #[test]
    fn the_profile_flag_must_be_a_whole_argument() {
        let profile = Path::new("/s/flow-profile");
        let named = |cmdline: &[u8]| names_user_data_dir(cmdline, profile);
        assert!(named(
            b"chrome\0--user-data-dir=/s/flow-profile\0--new-window"
        ));
        assert!(named(b"chrome --user-data-dir=/s/flow-profile --x"));
        assert!(named(b"--user-data-dir=/s/flow-profile"));
        assert!(!named(b"chrome\0--user-data-dir=/s/flow-profile-old\0"));
        assert!(!named(b"chrome\0--user-data-dir=/s/flow-profile/Default\0"));
        assert!(
            !named(b"chrome\0/s/flow-profile\0"),
            "the path alone is no flag"
        );
        assert!(!named(b"chrome\0x--user-data-dir=/s/flow-profile\0"));
        assert!(!named(b"chrome\0--user-data-dir=/s/chrome-profile\0"));
        assert!(!named(b""));
    }

    #[test]
    fn only_the_profiles_own_group_leader_is_a_browser() {
        let root = tempfile::tempdir().unwrap();
        let profile = root.path().join("flow-profile");
        let leader = stand_in(&profile, true);
        let pid = leader.id();
        assert!(is_browser(&state(pid), &profile));
        let other = root.path().join("chrome-profile");
        assert!(!is_browser(&state(pid), &other), "another profile");
        let mut group = state(pid);
        group.pgid = 1;
        assert!(
            !is_browser(&group, &profile),
            "the state names another group"
        );
        let follower = stand_in(&profile, false);
        assert!(
            !is_browser(&state(follower.id()), &profile),
            "leads no group"
        );
        for pid in [0, 1, u32::MAX] {
            assert!(!is_browser(&state(pid), &profile), "pid {pid}");
        }
        reap(leader);
        assert!(!is_browser(&state(pid), &profile), "a dead process");
        reap(follower);
    }

    #[test]
    fn the_status_counts_only_a_validated_browser() {
        let root = tempfile::tempdir().unwrap();
        let paths = paths_in(root.path());
        fs::create_dir_all(&paths.home).unwrap();
        let idle = Duration::from_secs(300);
        let closed = WarmBrowser {
            open: false,
            idle_seconds: None,
            pid: None,
            idle_limit_seconds: 300,
        };
        assert_eq!(status_at(&paths, idle, 9_000), closed, "no file");
        let leader = stand_in(&paths.chrome_profile, true);
        write_state(&paths, &state(leader.id())).unwrap();
        let open = status_at(&paths, idle, 9_500);
        assert_eq!(
            (open.open, open.idle_seconds, open.pid),
            (true, Some(4), Some(leader.id()))
        );
        assert_eq!(
            status_at(&paths, Duration::ZERO, 9_500).idle_limit_seconds,
            0
        );
        reap(leader);
        assert_eq!(status_at(&paths, idle, 9_500), closed, "a dead pid");
    }

    #[test]
    #[serial]
    fn closing_a_launched_browser_reaps_it_and_erases_the_state() {
        let root = tempfile::tempdir().unwrap();
        let paths = paths_in(root.path());
        fs::create_dir_all(&paths.home).unwrap();
        let child = stand_in(&paths.chrome_profile, true);
        let pid = child.id();
        keep_launched(child);
        write_state(&paths, &state(pid)).unwrap();
        close_warm(&paths, &state(pid), Duration::from_secs(5));
        assert!(gone(pid));
        assert!(launched_slot().is_none(), "the handle was used and reaped");
        assert_eq!(read_state(&paths), None);
    }

    #[test]
    #[serial]
    fn closing_a_foreign_browser_leaves_its_parent_the_zombie_to_collect() {
        let root = tempfile::tempdir().unwrap();
        let paths = paths_in(root.path());
        fs::create_dir_all(&paths.home).unwrap();
        let mut foreign = stand_in(&paths.chrome_profile, true);
        write_state(&paths, &state(foreign.id())).unwrap();
        close_warm(&paths, &state(foreign.id()), Duration::from_secs(5));
        assert!(gone(foreign.id()));
        assert_eq!(read_state(&paths), None);
        assert!(
            eventually(|| foreign.try_wait().unwrap().is_some()),
            "the parent reaps it"
        );
    }

    #[test]
    #[serial]
    fn a_state_that_names_a_stranger_signals_nothing() {
        let root = tempfile::tempdir().unwrap();
        let paths = paths_in(root.path());
        fs::create_dir_all(&paths.home).unwrap();
        let mut stranger = stand_in(&root.path().join("other-profile"), true);
        write_state(&paths, &state(stranger.id())).unwrap();
        close_warm(&paths, &state(stranger.id()), Duration::from_secs(5));
        assert!(stranger.try_wait().unwrap().is_none(), "still running");
        assert_eq!(read_state(&paths), None, "the state is gone all the same");
        reap(stranger);
    }

    #[test]
    #[serial]
    fn launched_handles_are_swapped_and_reaped_when_their_browser_is_gone() {
        let root = tempfile::tempdir().unwrap();
        let profile = root.path().join("flow-profile");
        let mut first = stand_in(&profile, true);
        let first_pid = first.id();
        first.kill().unwrap();
        keep_launched(first);
        assert!(
            take_launched(first_pid + 1).is_none(),
            "another pid is not ours"
        );
        assert!(
            eventually(|| {
                reap_launched();
                launched_slot().is_none()
            }),
            "a dead browser is reaped"
        );
        let second = stand_in(&profile, true);
        let pid = second.id();
        keep_launched(second);
        reap_launched();
        assert!(launched_slot().is_some(), "a running one stays");
        reap(take_launched(pid).expect("the handle of that pid"));
    }

    #[tokio::test]
    #[serial]
    async fn the_closer_closes_an_expired_browser_only_with_the_lock_free() {
        let root = tempfile::tempdir().unwrap();
        let paths = paths_in(root.path());
        fs::create_dir_all(&paths.home).unwrap();
        let mut leader = stand_in(&paths.chrome_profile, true);
        let mut old = state(leader.id());
        old.last_used_ms = now_ms() - 30_000;
        let idle = Duration::from_secs(10);

        let mut fresh = old.clone();
        fresh.last_used_ms = now_ms();
        write_state(&paths, &fresh).unwrap();
        close_expired(&paths, idle).await;
        assert!(leader.try_wait().unwrap().is_none(), "not expired yet");

        write_state(&paths, &old).unwrap();
        let held = lock_profile(&paths, Instant::now()).await.unwrap();
        close_expired(&paths, idle).await;
        assert!(
            leader.try_wait().unwrap().is_none(),
            "a call holds the lock"
        );
        assert!(read_state(&paths).is_some());
        drop(held);

        close_expired(&paths, idle).await;
        assert!(gone(leader.id()));
        assert_eq!(read_state(&paths), None);
        let _ = leader.wait();
    }

    #[tokio::test]
    #[serial]
    async fn leaving_closes_the_browser_whatever_its_age_unless_a_call_holds_it() {
        let root = tempfile::tempdir().unwrap();
        let paths = paths_in(root.path());
        close_on_exit(&paths).await;
        assert!(!paths.home.exists(), "nothing warm: nothing is created");
        fs::create_dir_all(&paths.home).unwrap();
        let mut leader = stand_in(&paths.chrome_profile, true);
        write_state(&paths, &WarmState::launched(leader.id(), 1)).unwrap();

        let held = lock_profile(&paths, Instant::now()).await.unwrap();
        close_on_exit(&paths).await;
        assert!(
            leader.try_wait().unwrap().is_none(),
            "left to the call in use"
        );
        assert!(read_state(&paths).is_some());
        drop(held);

        close_on_exit(&paths).await;
        assert!(gone(leader.id()));
        assert_eq!(read_state(&paths), None);
        let _ = leader.wait();

        fs::write(state_path(&paths), "broken").unwrap();
        close_on_exit(&paths).await;
        assert!(!state_path(&paths).exists(), "a broken file is erased");
    }

    #[tokio::test]
    async fn no_idle_time_means_no_closer() {
        let root = tempfile::tempdir().unwrap();
        assert!(spawn_idle_closer(paths_in(root.path()), Duration::ZERO).is_none());
        let closer = spawn_idle_closer(paths_in(root.path()), Duration::from_secs(2)).unwrap();
        closer.abort();
    }

    #[test]
    fn login_closes_a_warm_browser_first() {
        let root = tempfile::tempdir().unwrap();
        let paths = paths_in(root.path());
        fs::create_dir_all(&paths.home).unwrap();
        close_for_login(&paths);
        let mut leader = stand_in(&paths.chrome_profile, true);
        write_state(&paths, &state(leader.id())).unwrap();
        close_for_login(&paths);
        assert!(gone(leader.id()));
        assert_eq!(read_state(&paths), None);
        let _ = leader.wait();
    }

    #[test]
    fn the_project_tab_is_the_one_on_the_project() {
        let target = |kind: &str, url: &str, ws: &str| CdpTarget {
            target_type: kind.to_owned(),
            websocket_url: Some(ws.to_owned()),
            url: Some(url.to_owned()),
        };
        let project = "https://flow.google.com/project/p";
        let tabs = [
            target("service_worker", project, "ws://sw"),
            target("page", "chrome://newtab/", "ws://blank"),
            target(
                "page",
                "https://flow.google.com/project/p/edit",
                "ws://flow",
            ),
        ];
        assert_eq!(pick_page(&tabs, project).as_deref(), Some("ws://flow"));
        assert_eq!(
            pick_page(&tabs[..2], project).as_deref(),
            Some("ws://blank")
        );
        assert_eq!(pick_page(&tabs[..1], project), None, "no page at all");
        for same in ["", "/", "?x=1", "&x=1", "#top", "/edit"] {
            assert!(same_project(&format!("{project}{same}"), project), "{same}");
        }
        for other in ["q", "-b", "q/edit"] {
            assert!(
                !same_project(&format!("{project}{other}"), project),
                "{other}"
            );
        }
        assert!(!same_project("about:blank", project));
    }
}
