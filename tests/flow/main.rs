//! MCP contract of the NanoBanana provider (`generate_image_nanobanana`, `nanobanana_status`)
//! and of the prompt templates, against `tests/fixtures/fake-flow.html`. Tests without Chrome
//! run by default; the rest need Chrome + Xvfb (`DISPLAY`) and are `#[ignore]`.

#[path = "../common/mod.rs"]
mod common;

mod agent;
mod basic;
mod failures;
mod generate;
mod human;
mod status;
mod warm;

use common::*;
use serde_json::{json, Value};
use std::{sync::atomic::Ordering, time::Duration};
use tempfile::TempDir;

pub const CALL_WAIT: Duration = Duration::from_secs(150);
pub const TOOL: &str = "generate_image_nanobanana";
/// A ChatGPT URL nothing listens on: these tests never reach the ChatGPT side.
pub const NO_CHATGPT: &str = "http://127.0.0.1:9/";

/// A temp home and a server whose Flow project is the fixture variant `query`.
pub fn flow_session(query: &str) -> (TempDir, McpClient) {
    let home = tempfile::tempdir().unwrap();
    let url = flow_url(start_fixture_server(), query);
    let (client, _) = McpClient::start_with(
        Some(home.path()),
        Some(NO_CHATGPT),
        &[("AZAM_IMAGES_FLOW_URL", &url)],
    );
    (home, client)
}

pub fn flow_profile(home: &TempDir) -> String {
    format!("{}/flow-profile", home.path().display())
}

pub fn nanobanana(client: &mut McpClient, arguments: Value) -> CallOutcome {
    client.request(
        "tools/call",
        json!({"name": TOOL, "arguments": arguments, "_meta": {"progressToken": "tok-nb"}}),
        CALL_WAIT,
    )
}

pub fn nanobanana_status(client: &mut McpClient, arguments: Value) -> CallOutcome {
    client.request(
        "tools/call",
        json!({"name": "nanobanana_status", "arguments": arguments}),
        CALL_WAIT,
    )
}

/// Sends the fixture saw while `run` ran (the Chrome tests are serial), with their payloads.
pub fn sends_during<T>(run: impl FnOnce() -> T) -> (T, Vec<Value>) {
    let count = FIXTURE_SENDS.load(Ordering::SeqCst);
    let first = SENT_PAYLOADS.lock().unwrap().len();
    let value = run();
    // The fixture's fetch is keepalive and asynchronous: give it a moment to land.
    std::thread::sleep(Duration::from_millis(300));
    let payloads: Vec<Value> = SENT_PAYLOADS.lock().unwrap()[first..]
        .iter()
        .map(|payload| serde_json::from_str(payload).expect("fixture payload is JSON"))
        .collect();
    assert_eq!(
        FIXTURE_SENDS.load(Ordering::SeqCst) - count,
        payloads.len(),
        "every send carries a payload"
    );
    (value, payloads)
}

/// What the fixture's input recorder (`/__input`) posted while `run` ran (the Chrome tests are
/// serial).
pub fn inputs_during<T>(run: impl FnOnce() -> T) -> (T, Vec<Value>) {
    let first = INPUT_EVENTS.lock().unwrap().len();
    let value = run();
    // The recorder's fetches are keepalive and asynchronous: give them a moment to land.
    std::thread::sleep(Duration::from_millis(500));
    let records = INPUT_EVENTS.lock().unwrap()[first..]
        .iter()
        .map(|record| serde_json::from_str(record).expect("input record is JSON"))
        .collect();
    (value, records)
}

pub fn of_kind<'a>(records: &'a [Value], kind: &str) -> Vec<&'a Value> {
    records
        .iter()
        .filter(|record| record["kind"] == kind)
        .collect()
}

/// `error_kind` of a failed call.
pub fn error_kind(outcome: &CallOutcome) -> String {
    assert!(
        outcome.is_error(),
        "expected an error: {:?}",
        outcome.result
    );
    outcome.result["structuredContent"]["error_kind"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// Small PNGs under a temp dir (inside /tmp, an allowed root) to use as references.
pub fn reference_files(count: usize) -> (TempDir, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    let paths = (1..=count)
        .map(|index| {
            let path = dir.path().join(format!("ref {index}.png"));
            std::fs::write(&path, png_bytes(64)).unwrap();
            path.display().to_string()
        })
        .collect();
    (dir, paths)
}
