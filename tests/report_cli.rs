//! `azam-images-bridge report` against a synthetic `calls.jsonl` (XDG_STATE_HOME isolated;
//! no Chrome).

use serde_json::{json, Value};
use std::{fs, process::Command};

fn line(offset_hours: i64, outcome: &str, kind: Option<&str>, ms: u64) -> String {
    let ts = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(offset_hours);
    json!({
        "ts": ts.to_string(), "call_id": "c", "outcome": outcome, "error_kind": kind,
        "duration_ms": ms, "steps": {"send": ms / 10}, "strategies": {"send": "aria"},
        "reasoning_effort": "high",
    })
    .to_string()
}

fn state_with(lines: &[String]) -> tempfile::TempDir {
    let state = tempfile::tempdir().unwrap();
    let dir = state.path().join("azam-images-bridge");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("calls.jsonl"), lines.join("\n")).unwrap();
    state
}

fn report(state: &tempfile::TempDir, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_azam-images-bridge"))
        .arg("report")
        .args(args)
        .env("XDG_STATE_HOME", state.path())
        .env("AZAM_IMAGES_HOME", state.path().join("never-created"))
        .output()
        .expect("run report")
}

#[test]
fn json_report_aggregates_the_window_and_skips_bad_lines() {
    let state = state_with(&[
        line(1, "ok", None, 100),
        line(2, "error", Some("send_ignored"), 300),
        "garbage".to_owned(),
        line(48, "ok", None, 999),
    ]);
    let output = report(&state, &["--json"]);
    assert!(output.status.success(), "{output:?}");
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["total"], 2);
    assert_eq!(
        (json["ok"].as_u64(), json["error"].as_u64()),
        (Some(1), Some(1))
    );
    assert_eq!(json["invalid_lines"], 1);
    assert_eq!(json["errors_by_kind"]["send_ignored"], 1);
    assert_eq!(json["duration"]["p50_ms"], 100);
    assert_eq!(json["duration"]["p95_ms"], 300);
    assert_eq!(json["strategies"]["send"]["aria"], 2);
    assert_eq!(json["reasoning_effort"]["high"], 2);
    let wide: Value =
        serde_json::from_slice(&report(&state, &["--since", "7d", "--json"]).stdout).unwrap();
    assert_eq!(wide["total"], 3);
    assert!(
        !state.path().join("never-created").exists(),
        "report touches no profile"
    );
}

#[test]
fn text_report_is_readable_pt_br_and_empty_state_works() {
    let state = state_with(&[line(1, "ok", None, 100)]);
    let text = String::from_utf8(report(&state, &["--since", "90m"]).stdout).unwrap();
    assert!(text.contains("Total: 1"), "{text}");
    assert!(text.contains("taxa de sucesso: 100%"), "{text}");
    let empty = tempfile::tempdir().unwrap();
    let output = report(&empty, &[]);
    assert!(output.status.success());
    assert!(String::from_utf8(output.stdout)
        .unwrap()
        .contains("Total: 0"));
}

#[test]
fn invalid_since_is_a_usage_error() {
    let state = state_with(&[]);
    for bad in ["24", "0h", "1w", "h"] {
        let output = report(&state, &["--since", bad]);
        assert_eq!(output.status.code(), Some(2), "{bad}");
        assert!(output.stdout.is_empty());
    }
}
