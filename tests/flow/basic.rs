//! Without Chrome: tool and prompt listings, prompt rendering, validation before any launch and
//! the provider left unconfigured.

use crate::common::*;
use crate::{error_kind, nanobanana, nanobanana_status, NO_CHATGPT, TOOL};
use serde_json::{json, Value};
use std::time::Duration;

fn tool<'a>(list: &'a Value, name: &str) -> &'a Value {
    list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == name)
        .unwrap_or_else(|| panic!("{name} listed"))
}

fn enum_of(schema: &Value, field: &str) -> Vec<String> {
    schema["properties"][field]["enum"]
        .as_array()
        .unwrap_or_else(|| panic!("{field} has an enum: {schema}"))
        .iter()
        .map(|value| value.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn tools_list_describes_the_nanobanana_tools() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, init) = McpClient::start(Some(home.path()), Some(NO_CHATGPT));
    assert!(init["capabilities"]["prompts"].is_object(), "{init}");
    assert!(
        init["instructions"]
            .as_str()
            .unwrap()
            .contains("generate_image_nanobanana"),
        "{init}"
    );
    let list = client.tools_list();
    let generate = tool(&list, TOOL);
    let input = &generate["inputSchema"];
    assert_eq!(
        enum_of(input, "model"),
        [
            "nano-banana-3",
            "nano-banana-2.1",
            "nano-banana-2-lite",
            "nano-banana-pro"
        ]
    );
    assert_eq!(enum_of(input, "aspect_ratio").len(), 14);
    assert_eq!(enum_of(input, "resolution"), ["1k", "2k"]);
    assert_eq!(enum_of(input, "reasoning"), ["low", "medium", "high"]);
    assert_eq!(enum_of(input, "download"), ["original", "2k", "4k"]);
    assert_eq!(input["properties"]["count"]["minimum"], 1);
    assert_eq!(input["properties"]["count"]["maximum"], 4);
    assert_eq!(input["required"], json!(["prompt"]));
    for field in [
        "call_id",
        "project_url",
        "model",
        "aspect_ratio",
        "count",
        "download",
        "media_ids",
        "duration_ms",
        "images",
    ] {
        assert!(
            generate["outputSchema"]["properties"][field].is_object(),
            "{field}"
        );
    }
    let status = tool(&list, "nanobanana_status");
    assert_eq!(status["annotations"]["readOnlyHint"], true);
    assert!(status["inputSchema"]["properties"]["check_ui"].is_object());
    for field in [
        "configured",
        "project_url",
        "options",
        "lock",
        "ui",
        "warm_browser",
    ] {
        assert!(
            status["outputSchema"]["properties"][field].is_object(),
            "{field}"
        );
    }
}

#[test]
fn prompts_are_listed_and_rendered_into_one_tool_call() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start(Some(home.path()), Some(NO_CHATGPT));
    let wait = Duration::from_secs(20);
    let list = client.request("prompts/list", json!({}), wait).result;
    let prompts = list["prompts"].as_array().unwrap();
    let names: Vec<&str> = prompts.iter().filter_map(|p| p["name"].as_str()).collect();
    assert_eq!(
        names.len(),
        3,
        "nanobanana_image, nanobanana_edit, chatgpt_image: {names:?}"
    );
    for name in ["nanobanana_image", "nanobanana_edit", "chatgpt_image"] {
        assert!(names.contains(&name), "{name} in {names:?}");
    }
    let image = prompts
        .iter()
        .find(|p| p["name"] == "nanobanana_image")
        .unwrap();
    let idea = image["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|argument| argument["name"] == "idea")
        .expect("idea argument");
    assert_eq!(idea["required"], true);

    let got = client
        .request(
            "prompts/get",
            json!({"name": "nanobanana_image", "arguments": {"idea": "um farol na neblina", "aspect_ratio": "16:9"}}),
            wait,
        )
        .result;
    let message = &got["messages"][0];
    assert_eq!(message["role"], "user");
    let text = message["content"]["text"].as_str().unwrap();
    assert!(text.contains("um farol na neblina"), "{text}");
    assert!(text.contains("generate_image_nanobanana UMA vez"), "{text}");
    assert!(text.contains(r#"aspect_ratio "16:9""#), "{text}");

    let edit = client
        .request(
            "prompts/get",
            json!({"name": "nanobanana_edit", "arguments": {"image_path": "/tmp/a.png", "change": "céu roxo"}}),
            wait,
        )
        .result;
    let text = edit["messages"][0]["content"]["text"].as_str().unwrap();
    assert!(
        text.contains(r#"reference_images ["/tmp/a.png"]"#),
        "{text}"
    );

    let missing = client.request(
        "prompts/get",
        json!({"name": "nanobanana_image", "arguments": {}}),
        wait,
    );
    assert!(missing.is_error(), "{:?}", missing.result);
    let unknown = client.request("prompts/get", json!({"name": "nope"}), wait);
    assert!(unknown.is_error(), "{:?}", unknown.result);
}

/// Every invalid argument fails as `validation` before the profile, the lock or Chrome exist.
#[test]
fn invalid_requests_fail_before_chrome() {
    let home = tempfile::tempdir().unwrap();
    let url = "http://127.0.0.1:9/flow";
    let (mut client, _) = McpClient::start_with(
        Some(home.path()),
        Some(NO_CHATGPT),
        &[("AZAM_IMAGES_FLOW_URL", url)],
    );
    let cases = [
        ("empty prompt", json!({"prompt": ""})),
        ("4001 chars", json!({"prompt": "a".repeat(4001)})),
        ("timeout 29", json!({"prompt": "x", "timeout_seconds": 29})),
        ("unknown model", json!({"prompt": "x", "model": "imagen-4"})),
        ("bad ratio", json!({"prompt": "x", "aspect_ratio": "7:5"})),
        (
            "pro has no resolution",
            json!({"prompt": "x", "model": "nano-banana-pro", "resolution": "1k"}),
        ),
        (
            "lite has no reasoning",
            json!({"prompt": "x", "model": "nano-banana-2-lite", "reasoning": "low"}),
        ),
        ("count 0", json!({"prompt": "x", "count": 0})),
        ("count 5", json!({"prompt": "x", "count": 5})),
        ("8k download", json!({"prompt": "x", "download": "8k"})),
        (
            "relative reference",
            json!({"prompt": "x", "reference_images": ["gato.png"]}),
        ),
        (
            "five references",
            json!({"prompt": "x", "reference_images": ["/tmp/a.png", "/tmp/b.png", "/tmp/c.png", "/tmp/d.png", "/tmp/e.png"]}),
        ),
        (
            "filename escape",
            json!({"prompt": "x", "filename": "../x"}),
        ),
        (
            "output outside",
            json!({"prompt": "x", "output_dir": "/etc"}),
        ),
    ];
    for (label, arguments) in cases {
        let outcome = nanobanana(&mut client, arguments);
        assert_eq!(
            error_kind(&outcome),
            "validation",
            "{label}: {:?}",
            outcome.result
        );
        assert!(!outcome.text().is_empty(), "{label} needs a message");
    }
    assert!(!home.path().join("flow-profile").exists());
    assert!(!home.path().join("flow-profile.lock").exists());
    let needle = home.path().display().to_string();
    assert!(processes_with(&needle).is_empty(), "no Chrome for {needle}");
    let lines = call_lines(home.path());
    assert!(
        lines.iter().all(|line| line["tool"] == TOOL),
        "every call is logged under its tool: {lines:#?}"
    );
}

#[test]
fn without_a_project_url_nothing_runs() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start(Some(home.path()), Some(NO_CHATGPT));
    let outcome = nanobanana(&mut client, json!({"prompt": "um gato"}));
    assert_eq!(error_kind(&outcome), "validation");
    assert!(
        outcome.text().contains("AZAM_IMAGES_FLOW_URL"),
        "{}",
        outcome.text()
    );
    let status = nanobanana_status(&mut client, json!({}));
    assert!(!status.is_error(), "{:?}", status.result);
    let structured = &status.result["structuredContent"];
    assert_eq!(structured["configured"], false);
    assert!(structured["project_url"].is_null());
    assert!(structured["options"].is_null());
    assert_eq!(structured["profile_exists"], false);
    let check = nanobanana_status(&mut client, json!({"check_ui": true}));
    assert!(check.is_error());
    assert!(
        check.text().contains("AZAM_IMAGES_FLOW_URL"),
        "{}",
        check.text()
    );
    assert!(!home.path().join("flow-profile").exists());
}

#[test]
fn status_without_check_ui_reads_only_the_flow_calls() {
    let home = tempfile::tempdir().unwrap();
    let state = state_dir_of(home.path());
    std::fs::create_dir_all(&state).unwrap();
    let now = jiff::Timestamp::now().to_string();
    std::fs::write(
        state.join("calls.jsonl"),
        format!(
            "{}\n{}\n",
            json!({"ts": now, "call_id": "gpt", "outcome": "ok"}),
            json!({"ts": now, "call_id": "nb", "tool": TOOL, "outcome": "error", "error_kind": "no_image"}),
        ),
    )
    .unwrap();
    let url = "https://flow.google.com/project/00000000-0000-4000-8000-000000000000";
    let (mut client, _) = McpClient::start_with(
        Some(home.path()),
        Some(NO_CHATGPT),
        &[("AZAM_IMAGES_FLOW_URL", url)],
    );
    let structured = nanobanana_status(&mut client, json!({})).result["structuredContent"].clone();
    assert_eq!(structured["configured"], true);
    assert_eq!(structured["project_url"], url);
    assert_eq!(structured["last_call"]["call_id"], "nb");
    assert_eq!(structured["calls_24h"]["total"], 1, "{structured}");
    assert_eq!(structured["lock"], "free");
    assert!(structured["ui"].is_null());
    assert!(!home.path().join("flow-profile").exists());
    let needle = home.path().display().to_string();
    assert!(processes_with(&needle).is_empty());
}

/// A project URL outside flow.google.com/project/<id> (or the loopback fixture) stops `serve`.
#[test]
fn a_foreign_project_url_stops_the_server() {
    let home = tempfile::tempdir().unwrap();
    let mut client = McpClient::spawn_with(
        Some(home.path()),
        Some(NO_CHATGPT),
        &[(
            "AZAM_IMAGES_FLOW_URL",
            "https://flow.google.com.evil.com/project/x",
        )],
    );
    let status = client
        .wait_exit(Duration::from_secs(15))
        .expect("serve exits on a bad AZAM_IMAGES_FLOW_URL");
    assert!(!status.success());
}
