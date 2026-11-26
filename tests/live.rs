//! Real chatgpt.com with the real profile; run by hand or in the final gate. Every test sends
//! prompts (ToS: on demand only, count each one in the /docs ledger).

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
         views consistent so a voxel modeler can rebuild the large volumes.",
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
