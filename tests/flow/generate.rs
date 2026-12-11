//! Main path against the fake Flow (Chrome + Xvfb): settings applied and verified in what was
//! sent, references uploaded and included, composer reset, single-send fallback, downloads.

use crate::common::*;
use crate::{
    error_kind, flow_profile, flow_session, nanobanana, reference_files, sends_during, TOOL,
};
use serde_json::json;
use serial_test::serial;
use std::fs;

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn settings_are_applied_and_every_image_is_downloaded() {
    let (home, mut client) = flow_session("mode=ok");
    let output = tempfile::tempdir().unwrap();
    let (outcome, sent) = sends_during(|| {
        nanobanana(
            &mut client,
            json!({
                "prompt": "um farol na neblina ao amanhecer",
                "aspect_ratio": "9:16",
                "resolution": "1k",
                "reasoning": "medium",
                "count": 3,
                "output_dir": output.path(),
                "filename": "farol",
                "timeout_seconds": 120
            }),
        )
    });
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(sent.len(), 1, "one send: {sent:?}");
    let payload = &sent[0];
    assert_eq!(payload["prompt"], "um farol na neblina ao amanhecer");
    assert_eq!(payload["model"], "Nano Banana 3");
    assert_eq!(payload["ratio"], "9:16");
    assert_eq!(payload["res"], "1k");
    assert_eq!(payload["think"], "Médio");
    assert_eq!(payload["qty"], "x3");
    assert_eq!(payload["mode"], "image");
    assert_eq!(payload["chips"], 0);

    let structured = &outcome.result["structuredContent"];
    assert_eq!(structured["model"], "Nano Banana 3");
    assert_eq!(structured["aspect_ratio"], "9:16");
    assert_eq!(structured["resolution"], "1k");
    assert_eq!(structured["reasoning"], "medium");
    assert_eq!(structured["count"], 3);
    assert_eq!(structured["download"], "original");
    assert_eq!(structured["credits"], "A geração vai usar 0 créditos");
    assert!(structured["project_url"]
        .as_str()
        .unwrap()
        .contains("/flow?"));
    let ids = structured["media_ids"].as_array().unwrap();
    assert_eq!(ids.len(), 3, "{structured}");
    assert!(ids
        .iter()
        .all(|id| !id.as_str().unwrap().starts_with("old-")));
    let titles = structured["titles"].as_array().unwrap();
    assert!(
        titles.iter().all(|title| title
            .as_str()
            .is_some_and(|title| title.starts_with("Gerada_"))),
        "{titles:?}"
    );
    let images = structured["images"].as_array().unwrap();
    assert_eq!(images.len(), 3);
    for image in images {
        assert_eq!(image["mime"], "image/png");
        assert_eq!(image["width"], 1024, "the original download: {image}");
        let path = image["path"].as_str().unwrap();
        assert_eq!(&fs::read(path).unwrap()[..8], &PNG_MAGIC);
        assert!(image["copy_path"].as_str().unwrap().contains("farol"));
    }
    assert_eq!(files_in(&home.path().join("out")).len(), 3);
    assert_eq!(files_in(output.path()).len(), 3);
    assert_eq!(outcome.image_blocks().len(), 3);
    assert!(outcome.text().contains("projeto: "), "{}", outcome.text());

    let line = call_lines(home.path()).pop().unwrap();
    assert_eq!(line["tool"], TOOL);
    assert_eq!(line["outcome"], "ok");
    assert_eq!(line["call_id"], structured["call_id"]);
    assert_eq!(line["strategies"]["send"], "css");
    // Every original came through the tile menu, not the shown-image fallback.
    assert!(line["strategies"].get("download").is_none(), "{line}");
    for step in [
        "validate", "lock", "settings", "send", "wait", "download", "save",
    ] {
        assert!(line["steps"][step].is_u64(), "step {step}: {line}");
    }
    // The work directory with the downloads is gone.
    let leftovers = fs::read_dir(home.path().join("flow-work"))
        .map(|entries| entries.count())
        .unwrap_or(0);
    assert_eq!(leftovers, 0);
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

/// Two references: rights dialog accepted once, "Incluir no comando" when the first click only
/// opens the detail, both chips sent, uploads never returned as generated images.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn references_are_uploaded_and_included_in_the_prompt() {
    let (_refs, paths) = reference_files(2);
    let (home, mut client) = flow_session("mode=detail");
    let (outcome, sent) = sends_during(|| {
        nanobanana(
            &mut client,
            json!({
                "prompt": "o personagem da imagem 1 no cenário da imagem 2",
                "model": "nano-banana-2.1",
                "reference_images": paths,
                "timeout_seconds": 150
            }),
        )
    });
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["chips"], 2, "{sent:?}");
    assert_eq!(sent[0]["model"], "Nano Banana 2.1");
    assert_eq!(sent[0]["qty"], "x1");
    let structured = &outcome.result["structuredContent"];
    assert_eq!(structured["media_ids"].as_array().unwrap().len(), 1);
    assert!(structured["resolution"].is_null(), "NB 2.1 has no 1k/2k");
    assert_eq!(structured["reasoning"], "high");
    let line = call_lines(home.path()).pop().unwrap();
    assert_eq!(line["strategies"]["consent_agree"], "css", "{line}");
    assert!(line["steps"]["attach"].is_u64(), "{line}");
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

/// Agent on, an old draft and Video mode are all undone before the prompt goes in.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn agent_draft_and_video_mode_are_reset_before_typing() {
    let (home, mut client) = flow_session("mode=agent,dirty,video");
    let (outcome, sent) = sends_during(|| {
        nanobanana(
            &mut client,
            json!({"prompt": "uma xícara de café", "model": "nano-banana-2-lite"}),
        )
    });
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["prompt"], "uma xícara de café", "draft cleared");
    assert_eq!(sent[0]["agent"], "false");
    assert_eq!(sent[0]["mode"], "image");
    assert_eq!(sent[0]["model"], "Nano Banana 2 Lite");
    let structured = &outcome.result["structuredContent"];
    assert!(structured["resolution"].is_null() && structured["reasoning"].is_null());
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

/// ADR 0007: a click the page ignores gets exactly one Enter, never a second send.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn an_ignored_click_gets_one_enter_and_one_send() {
    let (home, mut client) = flow_session("mode=ignoreclick");
    let (outcome, sent) = sends_during(|| nanobanana(&mut client, json!({"prompt": "um barco"})));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(sent.len(), 1, "{sent:?}");
    let line = call_lines(home.path()).pop().unwrap();
    assert_eq!(line["strategies"]["send"], "key", "{line}");
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_deaf_page_is_send_ignored_with_nothing_sent() {
    let (home, mut client) = flow_session("mode=deaf");
    let (outcome, sent) = sends_during(|| nanobanana(&mut client, json!({"prompt": "um barco"})));
    assert_eq!(error_kind(&outcome), "send_ignored");
    assert!(sent.is_empty(), "{sent:?}");
    assert!(files_in(&home.path().join("out")).is_empty());
    let artifacts = outcome.result["structuredContent"]["artifacts_dir"]
        .as_str()
        .expect("a failure with a page leaves artifacts");
    assert!(std::path::Path::new(artifacts).is_dir());
}

/// The 2K and 4K upscales come from the tile menu; the profile lock is free between calls.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn upscaled_downloads_come_from_the_tile_menu() {
    let (home, mut client) = flow_session("mode=latetiles");
    for (download, side) in [("2k", 2048), ("4k", 4096)] {
        let outcome = nanobanana(
            &mut client,
            json!({"prompt": "um mapa antigo", "download": download}),
        );
        assert!(!outcome.is_error(), "{download}: {:?}", outcome.result);
        let structured = &outcome.result["structuredContent"];
        assert_eq!(structured["download"], download);
        assert_eq!(structured["images"][0]["width"], side, "{structured}");
        let ids = structured["media_ids"].as_array().unwrap();
        assert!(
            ids.iter()
                .all(|id| !id.as_str().unwrap().starts_with("old-")),
            "late old tiles are part of the baseline: {ids:?}"
        );
    }
    assert_eq!(files_in(&home.path().join("out")).len(), 2);
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

/// A long generation reports its progress (percent and seconds) at least every 10 s.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_slow_generation_emits_progress() {
    let (_home, mut client) = flow_session("mode=slow");
    let outcome = nanobanana(&mut client, json!({"prompt": "uma montanha"}));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert!(!outcome.progress.is_empty(), "no progress notifications");
    let messages: Vec<&str> = outcome
        .progress
        .iter()
        .filter_map(|notice| notice["message"].as_str())
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.starts_with("gerando…")),
        "{messages:?}"
    );
}
