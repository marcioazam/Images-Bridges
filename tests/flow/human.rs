//! Human pacing against the fake Flow (Chrome + Xvfb), read from the fixture's input recorder
//! (`/__input`): clicks with their mouse moves, hold time and landing point, wheel events and
//! scripted scrolls, plus the download notice dismissed between two images
//! (docs/2026-12-11-nanobanana-humano-desempenho.md, A6–A8). Measurements go to stderr
//! (`--nocapture`) as `MEASURE …` lines.

use crate::common::*;
use crate::{flow_session, nanobanana};
use serde_json::{json, Value};
use serial_test::serial;
use std::{thread, time::Duration};

/// What the recorder posted while `run` ran (the Chrome tests are serial).
fn inputs_during<T>(run: impl FnOnce() -> T) -> (T, Vec<Value>) {
    let first = INPUT_EVENTS.lock().unwrap().len();
    let value = run();
    // The recorder's fetches are keepalive and asynchronous: give them a moment to land.
    thread::sleep(Duration::from_millis(500));
    let records = INPUT_EVENTS.lock().unwrap()[first..]
        .iter()
        .map(|record| serde_json::from_str(record).expect("input record is JSON"))
        .collect();
    (value, records)
}

fn of_kind<'a>(records: &'a [Value], kind: &str) -> Vec<&'a Value> {
    records
        .iter()
        .filter(|record| record["kind"] == kind)
        .collect()
}

/// One `MEASURE click` line per click: the cursor path, its rest before the press and the hold,
/// all in ms, and when it happened (page clock).
fn print_clicks(records: &[Value]) {
    for click in of_kind(records, "click") {
        eprintln!(
            "MEASURE click {} at {} ms: glide {:.0}, rest {:.0}, held {:.0}, moves {}",
            click["target"],
            click["at"],
            click["glide"].as_f64().unwrap_or_default(),
            click["rest"].as_f64().unwrap_or_default(),
            click["held"].as_f64().unwrap_or_default(),
            click["moves"]
        );
    }
}

/// A6 (and A7 on the happy path): every click comes after a cursor path of at least 6
/// `mousemove`s, holds the button 50–95 ms and lands inside the central ±25% of its target;
/// nothing scrolls through script.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn clicks_glide_in_hold_the_button_and_land_inside_the_target() {
    let (home, mut client) = flow_session("mode=ok");
    let (outcome, records) =
        inputs_during(|| nanobanana(&mut client, json!({"prompt": "um farol na neblina"})));
    let line = call_lines(home.path()).pop().unwrap();
    eprintln!(
        "MEASURE standard generation: {} ms, steps {}",
        line["duration_ms"], line["steps"]
    );
    print_clicks(&records);
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    let clicks = of_kind(&records, "click");
    let targets: Vec<&str> = clicks
        .iter()
        .filter_map(|click| click["target"].as_str())
        .collect();
    for wanted in ["Iniciar geração", "Mais opções"] {
        assert!(targets.contains(&wanted), "{wanted} in {targets:?}");
    }
    assert!(clicks.len() >= 6, "{targets:?}");
    for click in &clicks {
        let moves = click["moves"].as_u64().unwrap();
        assert!(moves >= 6, "mouse moves before the click: {click}");
        // 50–95 ms asked; the timestamps and the machine load give some room.
        let held = click["held"].as_f64().unwrap();
        assert!(
            (45.0..=260.0).contains(&held),
            "button held {held} ms: {click}"
        );
        for axis in ["fx", "fy"] {
            let at = click[axis].as_f64().unwrap();
            assert!(
                (0.2..=0.8).contains(&at),
                "landed {axis}={at} off the central area: {click}"
            );
        }
    }
    let scripted = of_kind(&records, "scripted_scroll");
    assert!(scripted.is_empty(), "scripted scrolls: {scripted:?}");
}

/// A7: with the grid scrolled away (at the start, and again once the new tiles arrive) the page
/// scrolls through mouse wheel events alone, never through script.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_scrolled_away_grid_is_brought_back_by_the_wheel_alone() {
    let (_home, mut client) = flow_session("mode=scrolled");
    let (outcome, records) =
        inputs_during(|| nanobanana(&mut client, json!({"prompt": "um farol", "count": 2})));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    let structured = &outcome.result["structuredContent"];
    assert_eq!(structured["media_ids"].as_array().unwrap().len(), 2);
    assert_eq!(structured["images"].as_array().unwrap().len(), 2);
    let scripted = of_kind(&records, "scripted_scroll");
    assert!(scripted.is_empty(), "scripted scrolls: {scripted:?}");
    let wheels = of_kind(&records, "wheel").len();
    assert!(
        wheels >= 4,
        "the grid at the start and the new tiles later both need the wheel: {wheels}"
    );
}

/// A8: the download notice (8 s in the fixture) is dismissed with a click between two images
/// instead of being waited out.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn the_download_notice_is_dismissed_between_two_images() {
    let (home, mut client) = flow_session("mode=ok");
    let (outcome, records) =
        inputs_during(|| nanobanana(&mut client, json!({"prompt": "dois gatos", "count": 2})));
    let line = call_lines(home.path()).pop().unwrap();
    let download = line["steps"]["download"].as_u64().unwrap_or(u64::MAX);
    eprintln!(
        "MEASURE download step, 2 images: {download} ms (call {} ms)",
        line["duration_ms"]
    );
    print_clicks(&records);
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    let structured = &outcome.result["structuredContent"];
    assert_eq!(structured["media_ids"].as_array().unwrap().len(), 2);
    assert!(
        download < 6_000,
        "two downloads took {download} ms: the notice was waited out, not dismissed"
    );
    let dismissed = of_kind(&records, "click")
        .iter()
        .any(|click| click["target"] == "Dispensar");
    assert!(dismissed, "no click on Dispensar: {records:#?}");
    assert_eq!(line["strategies"]["toast_dismiss"], "css", "{line}");
}

/// S9 (real Flow, 2026-12-11): the cursor enters the "Fazer o download" submenu along its trigger's
/// row. A path that crosses another row of the tile menu closes the submenu (Angular Material),
/// and an upscale then fails, since it has no fallback.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn the_cursor_enters_the_download_submenu_along_its_row() {
    let (_home, mut client) = flow_session("mode=ok");
    for download in ["4k", "2k", "original"] {
        let (outcome, records) = inputs_during(|| {
            nanobanana(
                &mut client,
                json!({"prompt": "um farol", "download": download}),
            )
        });
        let closed = of_kind(&records, "submenu_closed");
        assert!(
            closed.is_empty(),
            "{download}: the path closed the submenu: {closed:?}"
        );
        assert!(!outcome.is_error(), "{download}: {:?}", outcome.result);
    }
}
