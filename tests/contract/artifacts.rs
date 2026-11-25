//! AC5/AC6: a failure with a live page leaves artifacts and a `calls.jsonl` error line.
//! Needs Chrome + Xvfb (`DISPLAY`), so `#[ignore]`.

use crate::common::*;
use serde_json::json;
use serial_test::serial;
use std::{fs, os::unix::fs::PermissionsExt, time::Duration};

const CALL_WAIT: Duration = Duration::from_secs(120);

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn composer_stuck_leaves_artifacts_and_an_error_line() {
    let home = tempfile::tempdir().unwrap();
    let url = fixture_url(start_fixture_server(), "mode=stuck");
    let (mut client, _) = McpClient::start(Some(home.path()), Some(&url));
    let outcome = client.generate("um gato azul", Some(90), CALL_WAIT);
    assert!(outcome.is_error());

    let lines = call_lines(home.path());
    assert_eq!(lines.len(), 1, "{lines:#?}");
    let line = &lines[0];
    assert_eq!(line["outcome"], "error");
    assert_eq!(line["error_kind"], "composer_stuck");
    assert!(line["steps"]["send"].as_u64().is_some(), "{line}");
    let call_id = line["call_id"].as_str().unwrap();

    let dir = state_dir_of(home.path()).join("artifacts").join(call_id);
    let text = outcome.text();
    assert!(text.contains("não aceitou a mensagem"), "{text}");
    assert!(
        text.ends_with(&format!(
            " (call_id {call_id}, artefatos: {})",
            dir.display()
        )),
        "{text}"
    );
    let png = fs::read(dir.join("screenshot.png")).expect("screenshot.png");
    assert_eq!(&png[..8], &PNG_MAGIC);
    let dom = fs::read_to_string(dir.join("dom.html")).expect("dom.html");
    assert!(!dom.is_empty());
    let elements: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.join("elements.json")).unwrap()).unwrap();
    assert_eq!(elements["composer"]["exists"], json!(true));
    assert!(elements["composer"]["text_len"].as_u64().unwrap() > 0);
    assert!(elements["send"]["exists"].is_boolean() || elements["send"]["exists"] == json!(true));
    let console: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.join("console.json")).unwrap()).unwrap();
    assert!(console.is_array());
    let mode = |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&dir.join("screenshot.png")), 0o600);
}

/// Errors without a page (validation) get a `call_id` suffix but no artifacts.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn validation_errors_have_no_artifacts() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start(Some(home.path()), Some("http://127.0.0.1:9/"));
    let outcome = client.generate("   ", None, Duration::from_secs(20));
    assert!(outcome.is_error());
    let lines = call_lines(home.path());
    assert_eq!(lines[0]["error_kind"], "validation");
    assert!(outcome.text().ends_with(&format!(
        " (call_id {})",
        lines[0]["call_id"].as_str().unwrap()
    )));
    assert!(!state_dir_of(home.path()).join("artifacts").exists());
}
