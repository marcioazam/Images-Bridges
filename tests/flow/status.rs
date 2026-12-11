//! `nanobanana_status` with `check_ui` against the fake Flow (Chrome + Xvfb): the read-only
//! map, the busy profile and the provider isolation from the ChatGPT lock.

use crate::common::*;
use crate::{flow_profile, flow_session, nanobanana_status, sends_during, CALL_WAIT, TOOL};
use serde_json::json;
use serial_test::serial;
use std::{
    thread,
    time::{Duration, Instant},
};

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn check_ui_maps_elements_and_current_options_without_sending() {
    let (home, mut client) = flow_session("mode=ok");
    let (outcome, sent) =
        sends_during(|| nanobanana_status(&mut client, json!({"check_ui": true})));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert!(sent.is_empty(), "check_ui sends nothing: {sent:?}");
    let structured = &outcome.result["structuredContent"];
    let ui = structured["ui"].as_object().expect("ui map");
    for element in [
        "composer",
        "send",
        "settings",
        "add_menu",
        "agent_toggle",
        "model_picker",
        "aspect_picker",
    ] {
        assert_eq!(ui[element], "css", "{element}: {ui:?}");
    }
    let options = &structured["options"];
    let models: Vec<&str> = options["models"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|model| model.as_str())
        .collect();
    assert_eq!(models.len(), 4, "{models:?}");
    for model in ["Nano Banana 3", "Nano Banana 2.1", "Nano Banana 2 Lite"] {
        assert!(models.contains(&model), "{model} in {models:?}");
    }
    assert!(models
        .iter()
        .any(|model| model.starts_with("Nano Banana Pro")));
    assert_eq!(options["aspect_ratios"].as_array().unwrap().len(), 14);
    assert_eq!(options["model"], "Nano Banana 3");
    assert_eq!(options["aspect_ratio"], "16:9");
    assert_eq!(options["credits"], "A geração vai usar 0 créditos");
    let labels: Vec<&str> = options["groups"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|group| group["label"].as_str())
        .collect();
    assert!(labels.contains(&"Quantidade de resultados"), "{labels:?}");
    assert_eq!(structured["configured"], true);
    assert!(call_lines(home.path()).is_empty(), "check_ui is not a call");
    let again = nanobanana_status(&mut client, json!({}));
    assert_eq!(again.result["structuredContent"]["lock"], "free");
    assert_eq!(again.result["structuredContent"]["profile_exists"], true);
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn check_ui_on_a_signed_out_project_is_login_required() {
    let (_home, mut client) = flow_session("mode=logged_out");
    let outcome = nanobanana_status(&mut client, json!({"check_ui": true}));
    assert!(outcome.is_error());
    assert!(
        outcome
            .text()
            .contains("(login_required): login necessário"),
        "{}",
        outcome.text()
    );
}

/// A running generation holds only the Flow lock: `check_ui` is busy, ChatGPT stays free.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_running_generation_makes_check_ui_busy_and_leaves_chatgpt_free() {
    let (home, mut client) = flow_session("mode=ok&delay=90000");
    let id = client.begin(
        "tools/call",
        json!({"name": TOOL, "arguments": {"prompt": "um gato", "timeout_seconds": 300}}),
    );
    let end = Instant::now() + Duration::from_secs(60);
    while processes_with(&flow_profile(&home)).is_empty() {
        assert!(Instant::now() < end, "Chrome never started");
        thread::sleep(Duration::from_millis(100));
    }
    let busy = nanobanana_status(&mut client, json!({"check_ui": true}));
    assert!(busy.is_error());
    assert!(busy.text().contains("(busy): ocupado"), "{}", busy.text());
    let flow = nanobanana_status(&mut client, json!({}));
    assert_eq!(flow.result["structuredContent"]["lock"], "busy");
    let chatgpt = client.request(
        "tools/call",
        json!({"name": "bridge_status", "arguments": {}}),
        CALL_WAIT,
    );
    assert_eq!(chatgpt.result["structuredContent"]["lock"], "free");
    client.cancel(id);
    wait_for_outcome(home.path(), "cancelled", Duration::from_secs(10));
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}
