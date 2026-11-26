//! AC15: client cancel and SIGTERM close Chrome, free the profile lock and log `cancelled`.
//! Needs Chrome + Xvfb (`DISPLAY`), so `#[ignore]`.

use crate::common::*;
use serial_test::serial;
use std::{
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

const CLEANUP_WAIT: Duration = Duration::from_secs(10);

fn profile_of(home: &TempDir) -> String {
    format!("{}/chrome-profile", home.path().display())
}

/// Starts a call on the never-ending fixture and waits until Chrome is up and in the flow.
fn start_hanging_call(home: &TempDir, client: &mut McpClient) -> u64 {
    let id = client.begin_generate("um gato azul", 300);
    let end = Instant::now() + Duration::from_secs(60);
    while processes_with(&profile_of(home)).is_empty() {
        assert!(Instant::now() < end, "Chrome never started");
        thread::sleep(Duration::from_millis(100));
    }
    thread::sleep(Duration::from_secs(3));
    id
}

fn session() -> (TempDir, McpClient) {
    let home = tempfile::tempdir().unwrap();
    let url = fixture_url(start_fixture_server(), "mode=never");
    let (client, _) = McpClient::start(Some(home.path()), Some(&url));
    (home, client)
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn client_cancel_closes_chrome_frees_the_lock_and_logs_cancelled() {
    let (home, mut client) = session();
    let id = start_hanging_call(&home, &mut client);
    let started = Instant::now();
    client.cancel(id);

    let line = wait_for_outcome(home.path(), "cancelled", CLEANUP_WAIT);
    assert_eq!(line["error_kind"], "cancelled");
    assert_no_process_with(&profile_of(&home));
    assert!(started.elapsed() <= CLEANUP_WAIT, "{:?}", started.elapsed());

    // The lock is free: a new call is not "ocupado" (it queues, starts Chrome, then we cancel it).
    let second = client.begin_generate("outro gato", 60);
    let end = Instant::now() + Duration::from_secs(30);
    while processes_with(&profile_of(&home)).is_empty() {
        assert!(Instant::now() < end, "second call never got the lock");
        assert!(
            call_lines(home.path())
                .iter()
                .all(|l| l["error_kind"] != "busy"),
            "{:#?}",
            call_lines(home.path())
        );
        thread::sleep(Duration::from_millis(100));
    }
    client.cancel(second);
    wait_for_cancelled_count(&home, 2);
    drop(client);
    assert_no_process_with(&profile_of(&home));
}

fn wait_for_cancelled_count(home: &TempDir, count: usize) {
    let end = Instant::now() + CLEANUP_WAIT;
    while call_lines(home.path())
        .iter()
        .filter(|l| l["outcome"] == "cancelled")
        .count()
        < count
    {
        assert!(Instant::now() < end, "{:#?}", call_lines(home.path()));
        thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn sigterm_exits_cleanly_without_an_orphan_chrome() {
    let (home, mut client) = session();
    let _id = start_hanging_call(&home, &mut client);
    client.terminate();

    let status = client
        .wait_exit(CLEANUP_WAIT)
        .expect("serve must exit after SIGTERM");
    assert!(status.success(), "{status:?}");
    let line = wait_for_outcome(home.path(), "cancelled", Duration::from_secs(1));
    assert_eq!(line["error_kind"], "cancelled");
    assert_no_process_with(&profile_of(&home));
}
