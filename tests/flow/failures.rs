//! Failures and fallbacks against the fake Flow (Chrome + Xvfb): login, failed generations,
//! partial results, missing menu, css drift and cancel.

use crate::common::*;
use crate::{error_kind, flow_profile, flow_session, nanobanana, sends_during, TOOL};
use serde_json::json;
use serial_test::serial;
use std::{
    thread,
    time::{Duration, Instant},
};

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_signed_out_project_reports_login_required() {
    let (home, mut client) = flow_session("mode=logged_out");
    let (outcome, sent) = sends_during(|| nanobanana(&mut client, json!({"prompt": "um gato"})));
    assert_eq!(error_kind(&outcome), "login_required");
    assert!(
        outcome.text().contains("login --nanobanana"),
        "{}",
        outcome.text()
    );
    assert!(sent.is_empty());
    assert!(files_in(&home.path().join("out")).is_empty());
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_failed_tile_is_no_image_with_flows_text() {
    let (home, mut client) = flow_session("mode=fail");
    let (outcome, sent) = sends_during(|| nanobanana(&mut client, json!({"prompt": "um gato"})));
    assert_eq!(error_kind(&outcome), "no_image");
    assert!(
        outcome.text().contains("Falha na geração"),
        "{}",
        outcome.text()
    );
    assert_eq!(sent.len(), 1, "sent once, never resent: {sent:?}");
    assert!(files_in(&home.path().join("out")).is_empty());
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_failure_snackbar_is_no_image() {
    let (_home, mut client) = flow_session("mode=snackfail");
    let (outcome, sent) = sends_during(|| nanobanana(&mut client, json!({"prompt": "um gato"})));
    assert_eq!(error_kind(&outcome), "no_image");
    assert!(
        outcome.text().contains("Não foi possível gerar"),
        "{}",
        outcome.text()
    );
    assert_eq!(sent.len(), 1);
}

/// The status comes from the tile's status area: a "10%" in the prompt is no progress and
/// "violet" is no failure (2026-12-15 record).
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_failed_tile_is_read_from_its_status_not_from_the_prompt() {
    let (_home, mut client) = flow_session("mode=fail");
    let prompt = "um gato violet a 10% de azul";
    let (outcome, sent) = sends_during(|| {
        nanobanana(
            &mut client,
            json!({"prompt": prompt, "timeout_seconds": 30}),
        )
    });
    assert_eq!(error_kind(&outcome), "no_image", "{}", outcome.text());
    assert!(
        outcome.text().contains("Falha na geração"),
        "{}",
        outcome.text()
    );
    assert!(!outcome.text().contains("violet"), "{}", outcome.text());
    assert_eq!(sent.len(), 1);
}

/// "Na fila" after a brief N%: the wait goes on until the images arrive (2026-12-15 record).
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_queued_tile_keeps_the_wait_going_until_the_images_arrive() {
    let (home, mut client) = flow_session("mode=queued");
    let (outcome, sent) = sends_during(|| nanobanana(&mut client, json!({"prompt": "um gato"})));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(sent.len(), 1);
    assert_eq!(outcome.result["structuredContent"]["count"], 1);
    let line = call_lines(home.path()).pop().unwrap();
    let wait = line["steps"]["wait"].as_u64().unwrap();
    assert!(wait >= 7000, "waited only {wait} ms: {line}");
}

/// The words of the prompt (`.subtitle`) never make a queued tile a failure.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_queued_tile_is_not_failed_by_words_in_its_prompt() {
    let (_home, mut client) = flow_session("mode=queued");
    let outcome = nanobanana(
        &mut client,
        json!({"prompt": "um gato violet, error e policy"}),
    );
    assert!(!outcome.is_error(), "{}", outcome.text());
}

/// A queue longer than the call ends with the call's timeout, never "terminou sem imagem".
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_queue_longer_than_the_call_ends_with_its_timeout() {
    let (_home, mut client) = flow_session("mode=queued&queue=120000");
    let (outcome, sent) = sends_during(|| {
        nanobanana(
            &mut client,
            json!({"prompt": "um gato", "timeout_seconds": 30}),
        )
    });
    assert_eq!(error_kind(&outcome), "timeout", "{}", outcome.text());
    assert_eq!(sent.len(), 1);
}

/// One of two variations fails: the image that came back is returned.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_partial_batch_returns_the_images_that_arrived() {
    let (home, mut client) = flow_session("mode=partial");
    let outcome = nanobanana(&mut client, json!({"prompt": "dois gatos", "count": 2}));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    let structured = &outcome.result["structuredContent"];
    assert_eq!(structured["count"], 2);
    assert_eq!(structured["media_ids"].as_array().unwrap().len(), 1);
    assert_eq!(files_in(&home.path().join("out")).len(), 1);
}

/// Without the tile menu the original comes from the image the page shows; an upscale cannot.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn without_the_tile_menu_only_the_original_downloads() {
    let (home, mut client) = flow_session("mode=nomenu");
    let outcome = nanobanana(&mut client, json!({"prompt": "um gato"}));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(
        outcome.result["structuredContent"]["images"][0]["width"],
        512
    );
    let line = call_lines(home.path()).pop().unwrap();
    assert_eq!(line["strategies"]["download"], "page_fetch", "{line}");
    let upscale = nanobanana(&mut client, json!({"prompt": "um gato", "download": "4k"}));
    assert_eq!(error_kind(&upscale), "element_not_found");
    assert!(upscale.text().contains("tile_menu"), "{}", upscale.text());
}

/// Css drift: send, settings and the model picker are found through the accessibility tree.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn css_drift_falls_back_to_the_accessibility_tree() {
    let (home, mut client) = flow_session("mode=nocss");
    let (outcome, sent) = sends_during(|| {
        nanobanana(
            &mut client,
            json!({"prompt": "um gato", "model": "nano-banana-pro", "aspect_ratio": "4:3"}),
        )
    });
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["model"], "Nano Banana Pro");
    assert_eq!(sent[0]["ratio"], "4:3");
    assert_eq!(
        outcome.result["structuredContent"]["model"],
        "Nano Banana Pro"
    );
    let line = call_lines(home.path()).pop().unwrap();
    for element in ["send", "settings", "model_picker"] {
        assert_eq!(line["strategies"][element], "aria", "{element}: {line}");
    }
}

/// A client cancel closes Chrome, frees the Flow lock and logs `cancelled`.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_cancel_closes_chrome_and_frees_the_lock() {
    let (home, mut client) = flow_session("mode=ok&delay=90000");
    let id = client.begin(
        "tools/call",
        json!({"name": TOOL, "arguments": {"prompt": "um gato", "timeout_seconds": 300}, "_meta": {"progressToken": "tok-c"}}),
    );
    let end = Instant::now() + Duration::from_secs(60);
    while processes_with(&flow_profile(&home)).is_empty() {
        assert!(Instant::now() < end, "Chrome never started");
        thread::sleep(Duration::from_millis(100));
    }
    thread::sleep(Duration::from_secs(4));
    client.cancel(id);
    let line = wait_for_outcome(home.path(), "cancelled", Duration::from_secs(10));
    assert_eq!(line["error_kind"], "cancelled");
    assert_eq!(line["tool"], TOOL);
    assert_no_process_with(&flow_profile(&home));
    let status = crate::nanobanana_status(&mut client, json!({}));
    assert_eq!(status.result["structuredContent"]["lock"], "free");
}
