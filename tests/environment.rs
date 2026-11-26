//! SOTA-AC3/AC4/AC5 end to end over stdio: the dedicated display, `xvfb_unavailable` without
//! launching Chrome, and the daily JSON step log.

mod common;

use common::*;
use serde_json::{json, Value};
use serial_test::serial;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    time::{Duration, Instant},
};

const CALL_WAIT: Duration = Duration::from_secs(120);
/// No X server listens here: the socket `/tmp/.X11-unix/X77` does not exist.
const DEAD_DISPLAY: &str = ":77";

#[test]
#[serial]
fn a_dead_dedicated_display_fails_fast_with_xvfb_unavailable_and_no_chrome() {
    assert!(
        !std::path::Path::new("/tmp/.X11-unix/X77").exists(),
        "test precondition"
    );
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start_with(
        Some(home.path()),
        Some("http://127.0.0.1:9/"),
        &[
            ("AZAM_IMAGES_DISPLAY", DEAD_DISPLAY),
            ("AZAM_IMAGES_XVFB_WAIT", "1"),
        ],
    );
    let started = Instant::now();
    let outcome = client.generate("um gato azul", Some(60), CALL_WAIT);
    assert!(outcome.is_error());
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "waited ≈ XVFB_WAIT, not the call timeout"
    );
    assert!(outcome.text().contains("call_id"), "{}", outcome.text());
    assert_eq!(
        outcome.result["structuredContent"]["error_kind"],
        "xvfb_unavailable"
    );
    let lines = call_lines(home.path());
    assert_eq!(lines.len(), 1, "{lines:#?}");
    assert_eq!(lines[0]["outcome"], "error");
    assert_eq!(lines[0]["error_kind"], "xvfb_unavailable");
    assert!(lines[0]["steps"]["xvfb"].as_u64().is_some(), "{}", lines[0]);
    assert!(
        lines[0]["steps"].get("chrome_start").is_none(),
        "Chrome never started"
    );
    assert_no_process_with(&home.path().display().to_string());
}

#[test]
#[serial]
fn bridge_status_check_ui_also_refuses_a_dead_display() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start_with(
        Some(home.path()),
        Some("http://127.0.0.1:9/"),
        &[
            ("AZAM_IMAGES_DISPLAY", DEAD_DISPLAY),
            ("AZAM_IMAGES_XVFB_WAIT", "1"),
        ],
    );
    let outcome = client.request(
        "tools/call",
        json!({"name": "bridge_status", "arguments": {"check_ui": true}}),
        CALL_WAIT,
    );
    assert!(outcome.is_error());
    assert!(
        outcome.text().contains("xvfb_unavailable"),
        "{}",
        outcome.text()
    );
    assert_no_process_with(&home.path().display().to_string());
}

/// The inherited desktop `DISPLAY` is ignored: it points at a dead display and the
/// generation still works because Chrome goes to `AZAM_IMAGES_DISPLAY`.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn the_inherited_display_is_ignored() {
    let home = tempfile::tempdir().unwrap();
    let url = fixture_url(start_fixture_server(), "");
    let (mut client, _) = McpClient::start_with(
        Some(home.path()),
        Some(&url),
        &[
            ("DISPLAY", DEAD_DISPLAY),
            ("WAYLAND_DISPLAY", "wayland-nope"),
        ],
    );
    let outcome = client.generate("um gato azul", Some(90), CALL_WAIT);
    assert!(!outcome.is_error(), "{}", outcome.text());
}

fn log_lines(home: &std::path::Path) -> Vec<Value> {
    let dir = state_dir_of(home).join("logs");
    assert_eq!(
        fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    files_in(&dir)
        .iter()
        .flat_map(|file| {
            fs::read_to_string(file)
                .unwrap()
                .lines()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter_map(|line| serde_json::from_str(&line).ok())
        .collect()
}

/// Async steps (`xvfb` here) write one JSON line when they end.
#[test]
#[serial]
fn an_async_step_is_one_json_log_line_with_call_id_and_duration() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start_with(
        Some(home.path()),
        Some("http://127.0.0.1:9/"),
        &[
            ("AZAM_IMAGES_DISPLAY", DEAD_DISPLAY),
            ("AZAM_IMAGES_XVFB_WAIT", "1"),
        ],
    );
    let outcome = client.generate("um gato azul", Some(60), CALL_WAIT);
    assert!(outcome.is_error());
    let summary = call_lines(home.path()).pop().expect("calls.jsonl line");
    drop(client); // flushes the non-blocking file writer
    let steps: Vec<Value> = log_lines(home.path())
        .into_iter()
        .filter(|line| line["fields"]["step"] == "xvfb")
        .collect();
    assert_eq!(steps.len(), 1, "one xvfb line");
    let line = &steps[0];
    assert_eq!(line["fields"]["outcome"], "error");
    assert_eq!(line["fields"]["error.kind"], "xvfb_unavailable");
    assert!(line["fields"]["duration_ms"].is_u64(), "{line}");
    let call_id = summary["call_id"].as_str().unwrap();
    assert!(
        line.to_string().contains(call_id),
        "call_id in the span fields: {line}"
    );
    assert_eq!(call_id.as_bytes()[14], b'7', "UUIDv7");
}

fn hex32_nonzero(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) && id.bytes().any(|b| b != b'0')
}

/// Synchronous steps log too (AC5): `validate` is exactly one line with the call fields, and
/// an empty prompt marks it as a validation error, never `ok`.
#[test]
#[serial]
fn a_sync_step_is_one_json_log_line_with_call_id_duration_and_trace_id() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start_with(
        Some(home.path()),
        Some("http://127.0.0.1:9/"),
        &[
            ("AZAM_IMAGES_DISPLAY", DEAD_DISPLAY),
            ("AZAM_IMAGES_XVFB_WAIT", "1"),
        ],
    );
    let outcome = client.generate("", Some(60), CALL_WAIT);
    assert!(outcome.is_error());
    let summary = call_lines(home.path()).pop().expect("calls.jsonl line");
    drop(client);
    let steps: Vec<Value> = log_lines(home.path())
        .into_iter()
        .filter(|line| line["fields"]["step"] == "validate")
        .collect();
    assert_eq!(steps.len(), 1, "one validate line");
    let line = &steps[0];
    assert_eq!(line["fields"]["outcome"], "error", "{line}");
    assert_eq!(line["fields"]["error.kind"], "validation", "{line}");
    assert!(line["fields"]["duration_ms"].is_u64(), "{line}");
    let call_id = summary["call_id"].as_str().unwrap();
    assert!(line.to_string().contains(call_id), "call_id: {line}");
    let trace_id = line["span"]["trace_id"].as_str().unwrap_or_default();
    assert!(hex32_nonzero(trace_id), "trace_id: {line}");
}

/// Every step line carries the call's `trace_id` even with OTLP off, equal to `calls.jsonl`.
#[test]
#[serial]
fn step_lines_carry_the_trace_id_of_calls_jsonl() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start_with(
        Some(home.path()),
        Some("http://127.0.0.1:9/"),
        &[
            ("AZAM_IMAGES_DISPLAY", DEAD_DISPLAY),
            ("AZAM_IMAGES_XVFB_WAIT", "1"),
        ],
    );
    assert!(client
        .generate("um gato azul", Some(60), CALL_WAIT)
        .is_error());
    let summary = call_lines(home.path()).pop().expect("calls.jsonl line");
    drop(client);
    let trace_id = summary["trace_id"].as_str().unwrap_or_default();
    assert!(hex32_nonzero(trace_id), "calls.jsonl trace_id: {summary}");
    let line = log_lines(home.path())
        .into_iter()
        .find(|line| line["fields"]["step"] == "xvfb")
        .expect("xvfb line");
    assert_eq!(line["span"]["trace_id"], trace_id, "{line}");
}
