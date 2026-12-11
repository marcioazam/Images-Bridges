//! SOTA-AC14/AC16: `tools/list` with schemas, `structuredContent` of `generate_image` and
//! the read-only `bridge_status` (no Chrome without `check_ui`).

use crate::common::*;
use serde_json::{json, Value};
use serial_test::serial;
use std::{fs, time::Duration};

const CALL_WAIT: Duration = Duration::from_secs(120);

fn tool<'a>(list: &'a Value, name: &str) -> &'a Value {
    list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == name)
        .unwrap_or_else(|| panic!("{name} listed"))
}

fn status(client: &mut McpClient, arguments: Value) -> CallOutcome {
    client.request(
        "tools/call",
        json!({"name": "bridge_status", "arguments": arguments}),
        CALL_WAIT,
    )
}

/// Contract 2026-12-11: four tools (ChatGPT `generate_image`/`bridge_status` plus NanoBanana
/// `generate_image_nanobanana`/`nanobanana_status`); before it there were exactly two.
#[test]
fn tools_list_shows_every_tool_with_input_and_output_schemas() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start(Some(home.path()), Some("http://127.0.0.1:9/"));
    let list = client.tools_list();
    let names = [
        "generate_image",
        "bridge_status",
        "generate_image_nanobanana",
        "nanobanana_status",
    ];
    assert_eq!(
        list["tools"].as_array().unwrap().len(),
        names.len(),
        "{list}"
    );
    for name in names {
        let tool = tool(&list, name);
        assert_eq!(tool["inputSchema"]["type"], "object", "{name}");
        assert_eq!(tool["outputSchema"]["type"], "object", "{name}");
    }
    let generate = tool(&list, "generate_image");
    for field in [
        "call_id",
        "chat_url",
        "reasoning_effort",
        "duration_ms",
        "images",
    ] {
        assert!(
            generate["outputSchema"]["properties"][field].is_object(),
            "{field}"
        );
    }
    let required = generate["outputSchema"]["required"].as_array().unwrap();
    assert_eq!(required.len(), 5, "{required:?}");
    let status = tool(&list, "bridge_status");
    assert!(status["inputSchema"]["properties"]["check_ui"].is_object());
    assert_eq!(status["annotations"]["readOnlyHint"], true);
    assert!(status["outputSchema"]["properties"]["ui"].is_object());
}

/// Without `check_ui` nothing is launched or created: no Chrome profile, no lock file.
#[test]
fn status_without_check_ui_opens_no_chrome_and_creates_nothing() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start(Some(home.path()), Some("http://127.0.0.1:9/"));
    let outcome = status(&mut client, json!({}));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    let structured = &outcome.result["structuredContent"];
    assert_eq!(structured["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(structured["profile_exists"], false);
    assert_eq!(structured["lock"], "free");
    assert_eq!(structured["login"], "unknown");
    assert!(structured["last_call"].is_null());
    assert_eq!(structured["calls_24h"]["total"], 0);
    assert!(structured["ui"].is_null());
    assert!(structured["display"]["name"].is_string());
    assert!(structured["display"]["active"].is_boolean());
    assert!(outcome.text().contains("\"version\""));
    assert!(!home.path().join("chrome-profile").exists());
    assert!(!home.path().join("profile.lock").exists());
    let needle = home.path().display().to_string();
    assert!(processes_with(&needle).is_empty(), "no Chrome was launched");
}

#[test]
fn status_reads_the_last_call_and_the_login_from_calls_jsonl() {
    let home = tempfile::tempdir().unwrap();
    let state = state_dir_of(home.path());
    fs::create_dir_all(&state).unwrap();
    let now = jiff::Timestamp::now().to_string();
    fs::write(
        state.join("calls.jsonl"),
        format!(
            "{}\n{}\nnot json\n",
            json!({"ts": now, "call_id": "a", "outcome": "ok"}),
            json!({"ts": now, "call_id": "b", "outcome": "error", "error_kind": "timeout"}),
        ),
    )
    .unwrap();
    let (mut client, _) = McpClient::start(Some(home.path()), Some("http://127.0.0.1:9/"));
    let structured = status(&mut client, json!({})).result["structuredContent"].clone();
    assert_eq!(structured["login"], "ok");
    assert_eq!(structured["last_call"]["call_id"], "b");
    assert_eq!(structured["last_call"]["error_kind"], "timeout");
    assert_eq!(
        structured["calls_24h"],
        json!({"total": 2, "ok": 1, "error": 1, "cancelled": 0})
    );
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn generate_image_returns_structured_content_with_dimensions_and_effort() {
    let home = tempfile::tempdir().unwrap();
    let url = fixture_url(start_fixture_server(), "mode=ok");
    let (mut client, _) = McpClient::start(Some(home.path()), Some(&url));
    let outcome = client.generate("um gato azul", Some(120), CALL_WAIT);
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    let structured = &outcome.result["structuredContent"];
    assert_eq!(structured["reasoning_effort"], "high");
    assert!(
        structured["chat_url"].as_str().unwrap().contains("/c/"),
        "{structured}"
    );
    assert!(structured["duration_ms"].as_u64().unwrap() > 0);
    let call_id = structured["call_id"].as_str().unwrap();
    assert_eq!(call_lines(home.path()).last().unwrap()["call_id"], call_id);
    let images = structured["images"].as_array().unwrap();
    assert_eq!(images.len(), 1);
    assert_eq!(
        (images[0]["width"].as_u64(), images[0]["height"].as_u64()),
        (Some(32), Some(32))
    );
    assert_eq!(images[0]["mime"], "image/png");
    assert!(images[0]["copy_path"].is_null());
    let path = images[0]["path"].as_str().unwrap();
    assert_eq!(
        fs::metadata(path).unwrap().len(),
        images[0]["bytes"].as_u64().unwrap()
    );
    // The classic content is intact: text, then the image block.
    assert!(outcome.text().contains(path));
    assert_eq!(outcome.image_blocks().len(), 1);
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_failed_generation_adds_ids_to_structured_content() {
    let home = tempfile::tempdir().unwrap();
    let url = fixture_url(start_fixture_server(), "mode=stuck");
    let (mut client, _) = McpClient::start(Some(home.path()), Some(&url));
    let outcome = client.generate("um gato azul", Some(60), CALL_WAIT);
    assert!(outcome.is_error());
    let structured = &outcome.result["structuredContent"];
    let call_id = structured["call_id"].as_str().unwrap();
    assert!(
        outcome.text().contains(&format!("call_id {call_id}")),
        "{}",
        outcome.text()
    );
    assert!(structured["error_kind"].is_string());
    assert!(structured["artifacts_dir"].is_string());
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn status_check_ui_maps_the_fixture_home_and_releases_the_lock() {
    let home = tempfile::tempdir().unwrap();
    let url = fixture_url(start_fixture_server(), "mode=ok");
    let (mut client, _) = McpClient::start(Some(home.path()), Some(&url));
    let outcome = status(&mut client, json!({"check_ui": true}));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    let ui = outcome.result["structuredContent"]["ui"]
        .as_object()
        .expect("ui map");
    assert_eq!(ui["composer"], "css");
    assert!(ui
        .values()
        .all(|strategy| ["css", "aria", "key", "missing"].contains(&strategy.as_str().unwrap())));
    assert_eq!(ui.len(), 15);
    // Read-only: nothing was typed or sent, no call was logged, the lock is free again.
    assert!(call_lines(home.path()).is_empty());
    let again = status(&mut client, json!({}));
    assert_eq!(again.result["structuredContent"]["lock"], "free");
    assert_eq!(again.result["structuredContent"]["profile_exists"], true);
    drop(client);
    assert_no_process_with(&format!("{}/chrome-profile", home.path().display()));
}
