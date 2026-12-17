//! Stage 2d (docs/2026-12-17-nanobanana-flow-agente-imagem.md): a fresh tile counts only at the head of the grid and
//! never when it is an upload. `stale_upload=1` is derived from the real failure of 2026-12-17T06:54Z: an old upload
//! (`ref-1-0123abcd.png`, no `redo`, no download-size menu) entered the virtual window below the baseline tiles right
//! after the send and was returned as the generation. `deliver=echo` (invented) serves the call's own reference as
//! the only new tile at the head. Same rules in the agent composer and in the legacy one.

use crate::common::*;
use crate::{
    error_kind, flow_profile, flow_session, nanobanana, nanobanana_status, reference_files,
    sends_during,
};
use serde_json::json;
use serial_test::serial;

/// Media id of the fixture's old upload (`stale_upload=1`).
const STALE: &str = "stale-upload-0123abcd";

/// The failed call's request (count 1, 3:4, 2k, one reference) returns the generated tile and never the old upload.
fn returns_the_generation_not_the_old_upload(query: &str) {
    let (home, mut client) = flow_session(query);
    let (_refs, references) = reference_files(1);
    let (outcome, sent) = sends_during(|| {
        nanobanana(
            &mut client,
            json!({"prompt": "uma águia gigante", "aspect_ratio": "3:4", "count": 1,
                   "resolution": "2k", "reference_images": references}),
        )
    });
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(sent.len(), 1, "{sent:?}");
    let structured = &outcome.result["structuredContent"];
    let ids = structured["media_ids"].as_array().expect("media_ids");
    assert_eq!(ids.len(), 1, "{structured}");
    let id = ids[0].as_str().unwrap();
    assert!(
        id != STALE && id.ends_with("-r3x4"),
        "the generated tile, never the old upload: {structured}"
    );
    let images = structured["images"].as_array().unwrap();
    assert_eq!(images.len(), 1, "{structured}");
    assert_eq!(
        (&images[0]["width"], &images[0]["height"]),
        (&json!(1024), &json!(1365))
    );
    assert!(structured.get("warnings").is_none(), "{structured}");
    let line = call_lines(home.path()).pop().expect("a calls.jsonl line");
    assert_eq!(
        (&line["outcome"], &line["images"]),
        (&json!("ok"), &json!(1)),
        "{line}"
    );
    assert!(line.get("warnings").is_none(), "{line}");
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn an_old_upload_below_the_baseline_is_never_the_agent_generation() {
    returns_the_generation_not_the_old_upload("mode=ok&agent=1&stale_upload=1");
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn an_old_upload_below_the_baseline_is_never_the_legacy_generation() {
    returns_the_generation_not_the_old_upload("mode=ok&stale_upload=1");
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_download_identical_to_the_calls_reference_fails_internal() {
    let (home, mut client) = flow_session("mode=ok&agent=1&deliver=echo");
    let (_refs, references) = reference_files(1);
    let (outcome, sent) = sends_during(|| {
        nanobanana(
            &mut client,
            json!({"prompt": "um gato", "count": 1, "reference_images": references}),
        )
    });
    assert_eq!(error_kind(&outcome), "internal");
    let text = outcome.text();
    assert!(
        text.starts_with(
            "o Flow devolveu a própria referência como imagem gerada; nada foi baixado como resultado"
        ),
        "{text}"
    );
    assert_eq!(sent.len(), 1, "sent once: {sent:?}");
    assert!(
        files_in(&home.path().join("out")).is_empty(),
        "nothing saved"
    );
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

/// `check_ui` reads the grid (no scroll, no click): per rendered image tile only its position, whether its title is a
/// staged upload name and its `redo`, never an id, a title or a URL.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn check_ui_reports_the_grid_tiles_without_ids_or_titles() {
    let (home, mut client) = flow_session("mode=ok&agent=1&old_upload=1");
    let (outcome, sent) =
        sends_during(|| nanobanana_status(&mut client, json!({"check_ui": true})));
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert!(sent.is_empty(), "{sent:?}");
    let structured = &outcome.result["structuredContent"];
    let grid = &structured["grid"];
    assert_eq!(
        (&grid["top"], &grid["pending"]),
        (&json!(true), &json!(0)),
        "{grid}"
    );
    assert_eq!(
        grid["tiles"],
        json!([
            {"index": 0, "staged_upload": true, "redo": false},
            {"index": 1, "staged_upload": false, "redo": true},
            {"index": 2, "staged_upload": false, "redo": true}
        ]),
        "{grid}"
    );
    let serialized = format!("{} {}", outcome.text(), grid);
    for secret in [
        "old-upload-89abcdef",
        "ref-1-89abcdef",
        "old-1",
        "old-2",
        "Imagem antiga",
        "/flow-img/",
    ] {
        assert!(
            !serialized.contains(secret),
            "{secret} leaked: {serialized}"
        );
    }
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}
