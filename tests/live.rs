//! Real chatgpt.com and Google Flow with the real profiles; run by hand or in the final gate.
//! Every generation test sends prompts (ToS: on demand only, count each one in the /docs
//! ledger). The Flow tests need `AZAM_IMAGES_FLOW_URL` in the runner's env.

mod common;

use common::*;
use serde_json::{json, Value};
use serial_test::serial;
use std::{fs, path::PathBuf, time::Duration};

const WAIT: Duration = Duration::from_secs(540);

fn generate(client: &mut McpClient, arguments: Value) -> Value {
    let outcome = client.request(
        "tools/call",
        json!({"name": "generate_image", "arguments": arguments}),
        WAIT,
    );
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    let structured = outcome.result["structuredContent"].clone();
    assert_eq!(structured["reasoning_effort"], "high", "{structured}");
    let images = structured["images"].as_array().expect("images");
    assert!(!images.is_empty(), "{structured}");
    for image in images {
        let bytes = fs::read(image["path"].as_str().unwrap()).unwrap();
        let is_png = bytes.starts_with(&PNG_MAGIC);
        let is_jpeg = bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
        let is_webp = bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP";
        assert!(is_png || is_jpeg || is_webp, "{image}");
        assert!(image["width"].as_u64().unwrap() > 0, "{image}");
    }
    structured
}

fn long_prompt() -> String {
    let mut prompt = String::from(
        "Produce a clean ORIGINAL construction sheet for a small golden eagle as a \
         Minecraft-style creature asset: blocky, 16x16 pixel art, flat lighting.\n\n",
    );
    for (view, place) in [
        ("FRONT", "upper left"),
        ("LEFT SIDE (beak points left)", "upper right"),
        ("BACK", "lower left"),
        ("TOP, directly overhead, wings spread", "lower right"),
    ] {
        prompt.push_str(&format!(
            "- {view} view in the {place} cell: orthographic, same scale, whole silhouette \
             including talons and wing tips, every part a rectangular prism with real thickness.\n"
        ));
    }
    prompt.push_str(
        "\nPalette: dark brown body, golden nape, pale yellow beak and feet, dark eye. \
         Pale plain gray ground, no scenery, no typography, no arrows, no gradients, \
         no humans. Markings are crisp pixel clusters, never noisy gradients. Keep the four \
         views consistent so a voxel modeler can rebuild the large volumes.\n\n\
         Proportions, in model units (1 unit = 1 pixel of the 16x16 grid): body 6 wide, 5 tall \
         and 9 long; head 4x4x4 with a hooked beak 2 wide, 1 tall and 2 long; each wing 1 thick, \
         7 long and 5 wide at the root, folded close to the body in the side view; tail 4 wide, \
         1 thick and 4 long; legs 1x3x1 with talons 3 wide. Keep every dimension a whole number \
         of units and the same across the four views.\n\n\
         Palette (flat colors, at most 8 in total): body #4a2f1a, wing feathers #5c3a1e, golden \
         nape #d9a521, beak and feet #f2d36b, eye #1b1b1b, ground #c9c9c9. Brand marks: none, \
         no logos, no watermark and no signature anywhere on the sheet.",
    );
    assert!(prompt.chars().count() >= 1_500, "AC1 needs ≥1500 chars");
    prompt
}

/// No network: the prompt AC1 sends must really have ≥1500 chars (kept ≥1700 for margin).
#[test]
fn long_prompt_is_long_enough() {
    assert!(long_prompt().chars().count() >= 1_700);
}

/// AC1, AC18: a long multiline prompt is sent and generates with effort High.
#[test]
#[serial]
#[ignore = "chatgpt.com real, perfil real e Xvfb :94"]
fn live_long_prompt_generates_with_high_effort() {
    let (mut client, _) = McpClient::start(None, None);
    generate(
        &mut client,
        json!({"prompt": long_prompt(), "timeout_seconds": 480}),
    );
}

/// AC9, AC12: a reference image is attached, then the same chat continues and only the new
/// image comes back.
#[test]
#[serial]
#[ignore = "chatgpt.com real, perfil real e Xvfb :94"]
fn live_reference_then_continuation() {
    let reference =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/evidence/sota/live-reference.png");
    let (mut client, _) = McpClient::start(None, None);
    let first = generate(
        &mut client,
        json!({
            "prompt": "Redraw this creature sheet as a single front view of the same creature, same palette, pale gray ground, no text.",
            "reference_images": [reference.to_str().unwrap()],
            "timeout_seconds": 480
        }),
    );
    let chat_url = first["chat_url"].as_str().expect("chat_url").to_owned();
    assert!(chat_url.contains("/c/"), "{chat_url}");
    let second = generate(
        &mut client,
        json!({
            "prompt": "Same creature and style, now seen from the left side.",
            "conversation_url": chat_url,
            "timeout_seconds": 480
        }),
    );
    let paths = |value: &Value| -> Vec<String> {
        value["images"]
            .as_array()
            .unwrap()
            .iter()
            .map(|image| image["path"].as_str().unwrap().to_owned())
            .collect()
    };
    assert!(paths(&second)
        .iter()
        .all(|path| !paths(&first).contains(path)));
    assert_eq!(second["images"].as_array().unwrap().len(), 1, "{second}");
}

/// AC11: 16:9 and transparent background come back wider than tall.
#[test]
#[serial]
#[ignore = "chatgpt.com real, perfil real e Xvfb :94"]
fn live_wide_transparent_image() {
    let (mut client, _) = McpClient::start(None, None);
    let result = generate(
        &mut client,
        json!({
            "prompt": "A single pixel-art golden apple icon, Minecraft style.",
            "aspect_ratio": "16:9",
            "transparent_background": true,
            "timeout_seconds": 480
        }),
    );
    let image = &result["images"][0];
    assert!(
        image["width"].as_u64() > image["height"].as_u64(),
        "{image}"
    );
}

/// The real Flow project comes from the runner's env, never from the code (public repo).
fn flow_client() -> (McpClient, String) {
    let url = std::env::var("AZAM_IMAGES_FLOW_URL")
        .expect("export AZAM_IMAGES_FLOW_URL=https://flow.google.com/project/<id>");
    let (client, _) = McpClient::start_with(None, None, &[("AZAM_IMAGES_FLOW_URL", &url)]);
    (client, url)
}

fn nanobanana(client: &mut McpClient, url: &str, arguments: Value) -> Value {
    let outcome = client.request(
        "tools/call",
        json!({"name": "generate_image_nanobanana", "arguments": arguments}),
        WAIT,
    );
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    let structured = outcome.result["structuredContent"].clone();
    assert_eq!(structured["project_url"], url, "{structured}");
    let images = structured["images"].as_array().expect("images");
    assert!(!images.is_empty(), "{structured}");
    assert_eq!(
        structured["media_ids"].as_array().unwrap().len(),
        images.len(),
        "{structured}"
    );
    // A title means the tile-menu download ran (the shown-image fallback has none).
    assert!(
        structured["titles"]
            .as_array()
            .unwrap()
            .iter()
            .all(Value::is_string),
        "{structured}"
    );
    for image in images {
        let bytes = fs::read(image["path"].as_str().unwrap()).unwrap();
        let is_png = bytes.starts_with(&PNG_MAGIC);
        let is_jpeg = bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
        let is_webp = bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP";
        assert!(is_png || is_jpeg || is_webp, "{image}");
        assert!(image["width"].as_u64().unwrap() > 0, "{image}");
    }
    structured
}

/// Read-only: the real project's elements and options, nothing typed or sent.
#[test]
#[serial]
#[ignore = "Google Flow real, perfil real e Xvfb :94"]
fn live_nanobanana_check_ui_maps_the_real_project() {
    let (mut client, _) = flow_client();
    let outcome = client.request(
        "tools/call",
        json!({"name": "nanobanana_status", "arguments": {"check_ui": true}}),
        WAIT,
    );
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    let structured = &outcome.result["structuredContent"];
    let ui = structured["ui"].as_object().expect("ui map");
    for element in ["composer", "send", "settings", "add_menu", "agent_toggle"] {
        assert_ne!(ui[element], "missing", "{element}: {ui:?}");
    }
    assert!(
        structured["options"]["models"].as_array().unwrap().len() >= 3,
        "{structured}"
    );
    assert_eq!(
        structured["options"]["aspect_ratios"]
            .as_array()
            .unwrap()
            .len(),
        14
    );
}

/// Defaults (Nano Banana 3, 1:1, 2k native, high reasoning): one square image of 2048 px.
#[test]
#[serial]
#[ignore = "Google Flow real, perfil real e Xvfb :94"]
fn live_nanobanana_defaults_give_one_native_2k_square() {
    let (mut client, url) = flow_client();
    let result = nanobanana(
        &mut client,
        &url,
        json!({
            "prompt": "A photorealistic close-up of a ripe yellow banana on a light oak table, soft window light from the left, shallow depth of field.",
            "timeout_seconds": 300
        }),
    );
    assert_eq!(result["model"], "Nano Banana 3", "{result}");
    assert_eq!(result["resolution"], "2k");
    assert_eq!(result["reasoning"], "high");
    let image = &result["images"][0];
    assert_eq!(image["width"], image["height"], "{image}");
    assert!(image["width"].as_u64().unwrap() >= 2048, "{image}");
}

/// A reference with Nano Banana 2.1, 16:9 and two variations: both come back wider than tall
/// and the upload never counts as a result.
#[test]
#[serial]
#[ignore = "Google Flow real, perfil real e Xvfb :94"]
fn live_nanobanana_reference_wide_pair() {
    let reference =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/evidence/sota/live-reference.png");
    let (mut client, url) = flow_client();
    let result = nanobanana(
        &mut client,
        &url,
        json!({
            "prompt": "Using the creature from image 1, show it standing on a grassy hill at sunset, same blocky pixel-art style and palette, wide landscape framing.",
            "model": "nano-banana-2.1",
            "aspect_ratio": "16:9",
            "count": 2,
            "reference_images": [reference.to_str().unwrap()],
            "timeout_seconds": 360
        }),
    );
    assert_eq!(result["model"], "Nano Banana 2.1", "{result}");
    let images = result["images"].as_array().unwrap();
    assert_eq!(images.len(), 2, "{result}");
    for image in images {
        assert!(
            image["width"].as_u64() > image["height"].as_u64(),
            "{image}"
        );
    }
}

/// The `calls.jsonl` line of `call_id` in the real state directory.
fn call_line(call_id: &str) -> Value {
    let state = std::env::var("XDG_STATE_HOME").map_or_else(
        |_| PathBuf::from(std::env::var("HOME").unwrap()).join(".local/state"),
        PathBuf::from,
    );
    fs::read_to_string(state.join("azam-images-bridge/calls.jsonl"))
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|line| line["call_id"] == call_id)
        .unwrap_or_else(|| panic!("no calls.jsonl line for {call_id}"))
}

fn warm_pid(client: &mut McpClient) -> Option<u64> {
    let outcome = client.request(
        "tools/call",
        json!({"name": "nanobanana_status", "arguments": {}}),
        WAIT,
    );
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    outcome.result["structuredContent"]["warm_browser"]["pid"].as_u64()
}

/// ADR 0012 live: the second generation of one client reuses the warm Chrome and the project tab
/// (step `reuse`, no `chrome_start`/`page_load`, same PID). Two generations.
#[test]
#[serial]
#[ignore = "Google Flow real, perfil real e Xvfb :94"]
fn live_nanobanana_second_call_reuses_the_warm_tab() {
    let (mut client, url) = flow_client();
    let prompt = "A photorealistic close-up of a ripe yellow banana on a light oak table, soft window light from the left, shallow depth of field.";
    let first = nanobanana(
        &mut client,
        &url,
        json!({"prompt": prompt, "timeout_seconds": 300}),
    );
    let pid = warm_pid(&mut client).expect("a warm browser after a successful call");
    let second = nanobanana(
        &mut client,
        &url,
        json!({"prompt": prompt, "timeout_seconds": 300}),
    );
    assert_eq!(warm_pid(&mut client), Some(pid), "the same Chrome");
    let (cold, warm) = (
        call_line(first["call_id"].as_str().unwrap()),
        call_line(second["call_id"].as_str().unwrap()),
    );
    eprintln!(
        "MEASURE live cold: {} ms, steps {}",
        cold["duration_ms"], cold["steps"]
    );
    eprintln!(
        "MEASURE live warm: {} ms, steps {}",
        warm["duration_ms"], warm["steps"]
    );
    assert!(cold["steps"].get("chrome_start").is_some(), "{cold}");
    assert!(warm["steps"].get("reuse").is_some(), "{warm}");
    for step in ["chrome_start", "page_load"] {
        assert!(warm["steps"].get(step).is_none(), "{step}: {warm}");
    }
}
