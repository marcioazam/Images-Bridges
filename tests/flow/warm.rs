//! The warm NanoBanana browser (ADR 0012) against the fake Flow: reuse between calls and between
//! `serve` processes, the idle closer, closing on failure, cancel and exit, and the
//! `warm_browser` status. The Chrome tests are `#[ignore]`; the ones that stand in a process for
//! Chrome (a shell leading its own group with the profile in its command line) run by default.
//! Measurements go to stderr (`--nocapture`) as `MEASURE …` lines.

use crate::common::*;
use crate::{error_kind, flow_profile, nanobanana, nanobanana_status, CALL_WAIT, NO_CHATGPT, TOOL};
use serde_json::{json, Value};
use serial_test::serial;
use std::{
    fs,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tempfile::TempDir;

/// A `serve` on `home` whose Flow project is the fixture variant `query` on `port`, with the
/// warm browser idling `idle` seconds.
fn client_on(home: &Path, port: u16, query: &str, idle: &str) -> McpClient {
    let url = flow_url(port, query);
    let envs = [
        ("AZAM_IMAGES_FLOW_URL", url.as_str()),
        ("AZAM_IMAGES_FLOW_IDLE_SECONDS", idle),
    ];
    McpClient::start_with(Some(home), Some(NO_CHATGPT), &envs).0
}

fn warm_session(query: &str, idle: &str) -> (TempDir, McpClient) {
    let home = tempfile::tempdir().unwrap();
    let client = client_on(home.path(), start_fixture_server(), query, idle);
    (home, client)
}

fn state_file(home: &TempDir) -> PathBuf {
    home.path().join("flow-browser.json")
}

fn read_state(home: &TempDir) -> Value {
    let text = fs::read_to_string(state_file(home)).expect("the state file exists");
    serde_json::from_str(&text).expect("the state file is JSON")
}

/// `warm_browser` of `nanobanana_status`.
fn warm_browser(client: &mut McpClient) -> Value {
    let outcome = nanobanana_status(client, json!({}));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    let warm = outcome.result["structuredContent"]["warm_browser"].clone();
    assert!(warm.is_object(), "warm_browser in the status: {warm}");
    warm
}

fn generate(client: &mut McpClient) -> CallOutcome {
    let outcome = nanobanana(client, json!({"prompt": "um gato"}));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    outcome
}

fn last_call(home: &TempDir) -> Value {
    call_lines(home.path()).pop().expect("a calls.jsonl line")
}

fn browser_is_open(home: &TempDir) -> bool {
    !processes_with(&flow_profile(home)).is_empty()
}

/// Polls `done` every 100 ms; panics after `limit`. Returns how long it took.
fn wait_until(limit: Duration, what: &str, mut done: impl FnMut() -> bool) -> Duration {
    let started = Instant::now();
    while !done() {
        assert!(
            started.elapsed() < limit,
            "gave up waiting for {what} after {limit:?}"
        );
        thread::sleep(Duration::from_millis(100));
    }
    started.elapsed()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

/// A stand-in for Chrome: a shell that leads its own process group and, when `marked`, carries
/// `--user-data-dir=<profile>` in its command line.
fn stand_in(profile: &str, marked: bool) -> Child {
    let mut command = Command::new("sh");
    command.args(["-c", "sleep 60; true", "sh"]);
    if marked {
        command.arg(format!("--user-data-dir={profile}"));
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("spawn the stand-in browser")
}

/// Writes a state file for `pid` that was last used `age` ago.
fn plant_state(home: &TempDir, pid: u32, pgid: u32, age: Duration) {
    let now = now_ms();
    let state = json!({
        "pid": pid, "pgid": pgid, "port": 1, "started_ms": now - 60_000,
        "last_used_ms": now - age.as_millis() as u64, "owner_pid": 1,
        "cursor_x": 10.5, "cursor_y": 20.0
    });
    fs::write(state_file(home), state.to_string()).unwrap();
}

fn kill(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// A1, A9 (second item), A10: the second generation of one client reuses the Chrome and the
/// tab: step `reuse` instead of `chrome_start` and `page_load`, the same pid, a baseline read
/// once, and a private state file with the cursor.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_second_generation_reuses_the_browser_and_the_tab() {
    let (home, mut client) = warm_session("mode=ok", "60");
    generate(&mut client);
    let cold = last_call(&home);
    let warm = warm_browser(&mut client);
    assert_eq!(warm["open"], true, "{warm}");
    assert_eq!(warm["idle_limit_seconds"], 60);
    let pid = warm["pid"].as_u64().expect("the pid of the warm browser");
    assert!(warm["idle_seconds"].as_u64().unwrap() < 30, "{warm}");
    assert!(
        browser_is_open(&home),
        "a successful call leaves Chrome open"
    );

    let first = read_state(&home);
    for key in [
        "pid",
        "pgid",
        "port",
        "started_ms",
        "last_used_ms",
        "owner_pid",
    ] {
        assert!(first[key].is_u64(), "{key}: {first}");
    }
    assert_eq!(first["pid"], pid);
    assert_eq!(first["pgid"], first["pid"], "the browser leads its group");
    assert!(
        first["cursor_x"].is_f64() && first["cursor_y"].is_f64(),
        "the cursor rests where the last click left it: {first}"
    );
    let mode = fs::metadata(state_file(&home))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600, "the state file is private");

    generate(&mut client);
    let hot = last_call(&home);
    assert!(cold["steps"]["reuse"].is_null(), "{cold}");
    for step in ["chrome_start", "page_load"] {
        assert!(cold["steps"][step].is_u64(), "cold {step}: {cold}");
        assert!(hot["steps"][step].is_null(), "warm {step}: {hot}");
    }
    assert!(hot["steps"]["reuse"].is_u64(), "{hot}");
    assert_eq!(warm_browser(&mut client)["pid"], pid, "the same Chrome");
    // A9: a tab loaded long ago reads its grid once, without the 700 ms settle gap.
    let baseline = hot["steps"]["baseline"].as_u64().unwrap();
    assert!(baseline < 700, "warm baseline {baseline} ms: {hot}");
    let second = read_state(&home);
    assert!(second["last_used_ms"].as_u64() > first["last_used_ms"].as_u64());
    assert_eq!(second["started_ms"], first["started_ms"]);

    for (label, line) in [("cold", &cold), ("warm", &hot)] {
        eprintln!(
            "MEASURE {label} generation: {} ms, steps {}",
            line["duration_ms"], line["steps"]
        );
    }
    drop(client);
    assert_no_process_with(&flow_profile(&home));
    assert!(!state_file(&home).exists(), "the exit erased the state");
}

/// A2: past the idle time the browser closes by itself while the client lives, and the next
/// call starts cold.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn the_browser_closes_after_the_idle_time_with_the_client_alive() {
    let (home, mut client) = warm_session("mode=ok", "2");
    generate(&mut client);
    assert!(browser_is_open(&home), "warm right after the call");
    assert!(state_file(&home).exists());
    let took = wait_until(Duration::from_secs(20), "the idle close", || {
        !browser_is_open(&home)
    });
    eprintln!("MEASURE idle close (2 s limit): Chrome gone {took:?} after the call");
    // The closer kills the group, sweeps the profile and only then erases the state: the state
    // may outlive the processes by a moment (slow runners), but the closer must still erase it.
    wait_until(
        Duration::from_secs(5),
        "the closer to erase the state",
        || !state_file(&home).exists(),
    );
    let warm = warm_browser(&mut client);
    assert_eq!(warm["open"], false, "{warm}");
    generate(&mut client);
    assert!(last_call(&home)["steps"]["chrome_start"].is_u64());
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

/// A3: a failed generation leaves neither Chrome nor state.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_failed_generation_leaves_no_browser_and_no_state() {
    let (home, mut client) = warm_session("mode=fail", "60");
    let outcome = nanobanana(&mut client, json!({"prompt": "um gato"}));
    assert_eq!(error_kind(&outcome), "no_image");
    assert_no_process_with(&flow_profile(&home));
    assert!(!state_file(&home).exists());
    assert_eq!(warm_browser(&mut client)["open"], false);
}

/// A3 over a reused browser: the failure closes the Chrome another process opened and erases
/// its state; the next call starts from zero.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_failure_closes_the_browser_it_reused() {
    let home = tempfile::tempdir().unwrap();
    let port = start_fixture_server();
    let mut good = client_on(home.path(), port, "mode=ok", "60");
    let mut bad = client_on(home.path(), port, "mode=fail", "60");
    generate(&mut good);
    let pid = warm_browser(&mut good)["pid"].clone();
    // The projects differ in the query: the reused tab navigates to the failing page.
    let outcome = nanobanana(&mut bad, json!({"prompt": "um gato"}));
    assert_eq!(error_kind(&outcome), "no_image");
    assert!(
        last_call(&home)["steps"]["reuse"].is_u64(),
        "the failing call reused the browser"
    );
    assert_no_process_with(&flow_profile(&home));
    assert!(!state_file(&home).exists());
    generate(&mut good);
    assert!(last_call(&home)["steps"]["chrome_start"].is_u64());
    assert_ne!(warm_browser(&mut good)["pid"], pid, "a new Chrome");
    drop(good);
    drop(bad);
    assert_no_process_with(&flow_profile(&home));
}

/// A3: a cancelled call closes the browser it launched and erases its state.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_cancel_erases_the_state_with_the_browser() {
    let (home, mut client) = warm_session("mode=ok&delay=90000", "60");
    let id = client.begin(
        "tools/call",
        json!({"name": TOOL, "arguments": {"prompt": "um gato", "timeout_seconds": 300}}),
    );
    wait_until(
        Duration::from_secs(60),
        "the state of the launched browser",
        || state_file(&home).exists(),
    );
    client.cancel(id);
    wait_for_outcome(home.path(), "cancelled", Duration::from_secs(15));
    assert_no_process_with(&flow_profile(&home));
    assert!(!state_file(&home).exists());
}

/// A4: stdin closing (EOF) closes the warm browser and erases the state.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn eof_closes_the_warm_browser() {
    let (home, mut client) = warm_session("mode=ok", "60");
    generate(&mut client);
    assert!(browser_is_open(&home));
    drop(client);
    assert_no_process_with(&flow_profile(&home));
    assert!(!state_file(&home).exists());
}

/// A4: SIGTERM closes the warm browser too, within the clean-exit wait.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn sigterm_closes_the_warm_browser() {
    let (home, mut client) = warm_session("mode=ok", "60");
    generate(&mut client);
    assert!(browser_is_open(&home));
    client.terminate();
    let status = client
        .wait_exit(Duration::from_secs(15))
        .expect("serve exits on SIGTERM");
    assert!(status.success(), "{status:?}");
    assert_no_process_with(&flow_profile(&home));
    assert!(!state_file(&home).exists());
}

/// A4: a process that exits while another one has the lock leaves the browser to that call.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_process_exiting_while_another_uses_the_browser_leaves_it_open() {
    let home = tempfile::tempdir().unwrap();
    let port = start_fixture_server();
    let mut first = client_on(home.path(), port, "mode=ok", "60");
    let mut second = client_on(home.path(), port, "mode=ok&delay=12000", "60");
    generate(&mut first);
    let pid = warm_browser(&mut first)["pid"].clone();
    let id = second.begin(
        "tools/call",
        json!({"name": TOOL, "arguments": {"prompt": "um gato", "timeout_seconds": 120}}),
    );
    wait_until(
        Duration::from_secs(60),
        "the second call to hold the lock",
        || {
            let status = nanobanana_status(&mut first, json!({}));
            status.result["structuredContent"]["lock"] == "busy"
        },
    );
    drop(first);
    assert!(
        browser_is_open(&home),
        "the exiting process left the browser in use alone"
    );
    let outcome = second.finish(id, "tools/call", CALL_WAIT);
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(warm_browser(&mut second)["pid"], pid, "the same Chrome");
    drop(second);
    assert_no_process_with(&flow_profile(&home));
    assert!(!state_file(&home).exists());
}

/// A5: a second `serve` on the same home reuses the first one's Chrome without relaunching, and
/// both leave nothing behind.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn two_serve_processes_share_one_browser() {
    let home = tempfile::tempdir().unwrap();
    let port = start_fixture_server();
    let mut first = client_on(home.path(), port, "mode=ok", "60");
    let mut second = client_on(home.path(), port, "mode=ok", "60");
    generate(&mut first);
    let pid = warm_browser(&mut first)["pid"].clone();
    generate(&mut second);
    let line = last_call(&home);
    assert!(line["steps"]["reuse"].is_u64(), "{line}");
    assert!(line["steps"]["chrome_start"].is_null(), "{line}");
    assert_eq!(
        warm_browser(&mut second)["pid"],
        pid,
        "the first one's Chrome"
    );
    drop(first);
    assert_no_process_with(&flow_profile(&home));
    drop(second);
    assert_no_process_with(&flow_profile(&home));
    assert!(!state_file(&home).exists());
}

/// `check_ui` follows the rule of a generation: it leaves the browser warm on success (the next
/// generation reuses it) and closes it on failure.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn check_ui_leaves_the_browser_warm_and_closes_it_on_failure() {
    let (home, mut client) = warm_session("mode=ok", "60");
    let check = nanobanana_status(&mut client, json!({"check_ui": true}));
    assert!(!check.is_error(), "{:?}", check.result);
    let pid = warm_browser(&mut client)["pid"].clone();
    assert!(pid.is_u64(), "check_ui left the browser warm");
    generate(&mut client);
    let line = last_call(&home);
    assert!(line["steps"]["reuse"].is_u64(), "{line}");
    assert_eq!(warm_browser(&mut client)["pid"], pid);
    drop(client);

    let (home, mut client) = warm_session("mode=logged_out", "60");
    let failed = nanobanana_status(&mut client, json!({"check_ui": true}));
    assert!(failed.is_error());
    assert_no_process_with(&flow_profile(&home));
    assert!(!state_file(&home).exists());
}

/// `AZAM_IMAGES_FLOW_IDLE_SECONDS=0` is the rollback: Chrome closes at the end of every call
/// and no state file exists.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn zero_idle_closes_the_browser_after_every_call() {
    let (home, mut client) = warm_session("mode=ok", "0");
    for _ in 0..2 {
        generate(&mut client);
        assert_no_process_with(&flow_profile(&home));
        assert!(!state_file(&home).exists());
        let line = last_call(&home);
        assert!(line["steps"]["chrome_start"].is_u64(), "{line}");
        assert!(line["steps"]["reuse"].is_null(), "{line}");
    }
    let warm = warm_browser(&mut client);
    assert_eq!(
        warm,
        json!({"open": false, "idle_seconds": null, "pid": null, "idle_limit_seconds": 0})
    );
}

/// A browser the state vouches for but that answers nothing on its port (a stand-in here; a dead
/// renderer or tab in practice) is no error: the call closes it, launches a new Chrome and goes
/// on cold, with the failed `reuse` on the record.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_browser_that_does_not_answer_is_replaced_in_the_same_call() {
    let (home, mut client) = warm_session("mode=ok", "60");
    let mut dud = stand_in(&flow_profile(&home), true);
    plant_state(&home, dud.id(), dud.id(), Duration::from_secs(1));
    generate(&mut client);
    let line = last_call(&home);
    assert!(line["steps"]["reuse"].is_u64(), "{line}");
    assert!(line["steps"]["chrome_start"].is_u64(), "{line}");
    wait_until(Duration::from_secs(10), "the stand-in to be closed", || {
        dud.try_wait().unwrap().is_some()
    });
    let warm = warm_browser(&mut client);
    assert_eq!(warm["open"], true, "{warm}");
    assert_ne!(warm["pid"], dud.id(), "a new Chrome, not the stand-in");
    drop(client);
    assert_no_process_with(&flow_profile(&home));
    assert!(!state_file(&home).exists());
}

/// A2 without Chrome: any `serve` closes an expired browser (its process group) and erases the
/// state; a process that does not carry the profile is left alone.
#[test]
fn an_idle_serve_closes_an_expired_browser_and_erases_the_state() {
    let home = tempfile::tempdir().unwrap();
    let mut leader = stand_in(&flow_profile(&home), true);
    plant_state(&home, leader.id(), leader.id(), Duration::from_secs(30));
    let (client, _) = McpClient::start_with(
        Some(home.path()),
        Some(NO_CHATGPT),
        &[("AZAM_IMAGES_FLOW_IDLE_SECONDS", "2")],
    );
    wait_until(
        Duration::from_secs(30),
        "the expired browser to close",
        || leader.try_wait().unwrap().is_some() && !state_file(&home).exists(),
    );
    drop(client);
}

/// A5 without Chrome: a state naming a live process that is not the profile's browser is
/// erased, never obeyed: nothing is killed.
#[test]
fn a_state_pointing_at_a_stranger_is_erased_without_killing_it() {
    let home = tempfile::tempdir().unwrap();
    let mut stranger = stand_in(&flow_profile(&home), false);
    plant_state(&home, stranger.id(), stranger.id(), Duration::from_secs(30));
    let (client, _) = McpClient::start_with(
        Some(home.path()),
        Some(NO_CHATGPT),
        &[("AZAM_IMAGES_FLOW_IDLE_SECONDS", "2")],
    );
    wait_until(
        Duration::from_secs(30),
        "the stale state to be erased",
        || !state_file(&home).exists(),
    );
    assert!(
        stranger.try_wait().unwrap().is_none(),
        "a pid without the profile on its command line is never killed"
    );
    drop(client);
    kill(stranger);
}

/// A10 without Chrome: `warm_browser` is in the status and in its schema; `open` needs a
/// validated pid (alive, the profile on its command line, leading its group); a missing or
/// broken file is just "closed".
#[test]
fn the_status_reports_a_validated_warm_browser() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start(Some(home.path()), Some(NO_CHATGPT));
    let list = client.tools_list();
    let status = list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "nanobanana_status")
        .expect("nanobanana_status listed");
    let schema = status["outputSchema"].to_string();
    for field in ["warm_browser", "open", "idle_seconds", "idle_limit_seconds"] {
        assert!(
            schema.contains(&format!("\"{field}\"")),
            "{field} in {schema}"
        );
    }

    let closed =
        json!({"open": false, "idle_seconds": null, "pid": null, "idle_limit_seconds": 300});
    assert_eq!(warm_browser(&mut client), closed, "no file");
    assert!(!state_file(&home).exists(), "a status creates nothing");

    let leader = stand_in(&flow_profile(&home), true);
    plant_state(&home, leader.id(), leader.id(), Duration::from_secs(7));
    let open = warm_browser(&mut client);
    assert_eq!(open["open"], true, "{open}");
    assert_eq!(open["pid"], leader.id());
    assert_eq!(open["idle_limit_seconds"], 300);
    let idle = open["idle_seconds"].as_u64().unwrap();
    assert!((7..60).contains(&idle), "idle {idle} s");

    fs::write(state_file(&home), "not json").unwrap();
    assert_eq!(warm_browser(&mut client), closed, "a broken file");
    plant_state(&home, leader.id(), 1, Duration::from_secs(7));
    assert_eq!(warm_browser(&mut client), closed, "another group");
    kill(leader);
    let stranger = stand_in(&flow_profile(&home), false);
    plant_state(&home, stranger.id(), stranger.id(), Duration::from_secs(7));
    assert_eq!(
        warm_browser(&mut client),
        closed,
        "no profile on its command line"
    );
    kill(stranger);
    plant_state(&home, 4_000_000, 4_000_000, Duration::from_secs(7));
    assert_eq!(warm_browser(&mut client), closed, "no such process");
}

/// A bad `AZAM_IMAGES_FLOW_IDLE_SECONDS` stops `serve`, like the other variables.
#[test]
fn a_bad_idle_value_stops_the_server() {
    for bad in ["", "-1", "x", "1.5", "3601"] {
        let home = tempfile::tempdir().unwrap();
        let mut client = McpClient::spawn_with(
            Some(home.path()),
            Some(NO_CHATGPT),
            &[("AZAM_IMAGES_FLOW_IDLE_SECONDS", bad)],
        );
        let status = client
            .wait_exit(Duration::from_secs(15))
            .unwrap_or_else(|| panic!("serve exits on {bad:?}"));
        assert!(!status.success(), "{bad:?}");
    }
}
