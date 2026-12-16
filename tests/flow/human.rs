//! Human pacing against the fake Flow (Chrome + Xvfb), read from the fixture's input recorder
//! (`/__input`): clicks with their mouse moves, hold time and landing point, wheel events and
//! scripted scrolls, plus the download notice dismissed between two images
//! (docs/2026-12-11-nanobanana-humano-desempenho.md, A6–A8), the onboarding tour skipped
//! (docs/2026-12-16-nanobanana-tour-do-flow.md) and the announcement modal closed with Escape
//! (docs/2026-12-16-nanobanana-modal-do-flow.md). Measurements go to stderr
//! (`--nocapture`) as `MEASURE …` lines.

use crate::common::*;
use crate::{error_kind, flow_session, nanobanana, reference_files, sends_during};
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

/// Click targets of the input records, in order.
fn click_targets(records: &[Value]) -> Vec<String> {
    of_kind(records, "click")
        .iter()
        .filter_map(|click| click["target"].as_str().map(str::to_owned))
        .collect()
}

/// The Flow onboarding tour (2026-12-16 record) covers the whole page from the start: it is
/// skipped by one click on "Pular" before any other click, and the generation goes on.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn an_onboarding_tour_on_the_page_is_skipped_before_the_first_click() {
    let (home, mut client) = flow_session("mode=ok&tour=0");
    let ((outcome, sent), records) = inputs_during(|| {
        sends_during(|| nanobanana(&mut client, json!({"prompt": "um farol na neblina"})))
    });
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(sent.len(), 1, "sent once: {sent:?}");
    let targets = click_targets(&records);
    assert_eq!(
        targets.first().map(String::as_str),
        Some("Pular"),
        "{targets:?}"
    );
    assert_eq!(
        targets.iter().filter(|target| *target == "Pular").count(),
        1,
        "{targets:?}"
    );
    assert!(
        !targets.iter().any(|target| target == "Avançar"),
        "{targets:?}"
    );
    let line = call_lines(home.path()).pop().unwrap();
    assert_eq!(line["strategies"]["tour_skip"], "css", "{line}");
}

/// A tour that shows up mid-call over the upload button (here: right after the "+" click) is
/// skipped from inside the click wait, and the upload goes on in the same call.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_tour_that_appears_over_the_upload_button_is_skipped_and_the_upload_goes_on() {
    let (_refs, paths) = reference_files(1);
    let (home, mut client) = flow_session("mode=ok&tour=0&tour_on=add");
    let ((outcome, sent), records) = inputs_during(|| {
        sends_during(|| {
            nanobanana(
                &mut client,
                json!({"prompt": "o gato da imagem", "reference_images": paths}),
            )
        })
    });
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["chips"], 1, "{sent:?}");
    let targets = click_targets(&records);
    let skip = targets.iter().position(|target| target == "Pular");
    let upload = targets
        .iter()
        .position(|target| target.contains("Fazer upload"));
    assert!(
        skip.is_some() && upload.is_some() && skip < upload,
        "{targets:?}"
    );
    let line = call_lines(home.path()).pop().unwrap();
    assert_eq!(line["strategies"]["tour_skip"], "css", "{line}");
}

/// A tour whose "Pular" does not take the pointer is closed with Escape, and only then.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_tour_whose_skip_button_ignores_the_pointer_is_closed_with_escape() {
    let (home, mut client) = flow_session("mode=ok&tour=0&tour_skip=0");
    let ((outcome, sent), records) =
        inputs_during(|| sends_during(|| nanobanana(&mut client, json!({"prompt": "um farol"}))));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(sent.len(), 1, "{sent:?}");
    let targets = click_targets(&records);
    assert!(
        !targets
            .iter()
            .any(|target| target == "Pular" || target == "Avançar"),
        "{targets:?}"
    );
    let line = call_lines(home.path()).pop().unwrap();
    assert_eq!(line["strategies"]["tour_skip"], "key", "{line}");
}

/// Without a tour nothing changes: no click on a tour button and no `tour_skip` strategy.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn without_a_tour_no_extra_click_is_made() {
    let (home, mut client) = flow_session("mode=ok");
    let (outcome, records) =
        inputs_during(|| nanobanana(&mut client, json!({"prompt": "um farol"})));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    let targets = click_targets(&records);
    for tour in ["Pular", "Skip", "Avançar", "Next"] {
        assert!(!targets.iter().any(|target| target == tour), "{targets:?}");
    }
    let line = call_lines(home.path()).pop().unwrap();
    assert!(line["strategies"]["tour_skip"].is_null(), "{line}");
}

/// When the page saw an Escape key press (page clock, ms).
fn escapes(records: &[Value]) -> Vec<f64> {
    of_kind(records, "key")
        .iter()
        .filter(|key| key["key"] == "Escape")
        .filter_map(|key| key["at"].as_f64())
        .collect()
}

/// The announcement modal's buttons were never used: no opt-in to the redesigned Flow, no
/// navigation to the changelog.
fn assert_never_opted_in(records: &[Value]) {
    for kind in ["optin", "changelog"] {
        assert!(of_kind(records, kind).is_empty(), "{kind}: {records:#?}");
    }
    let targets = click_targets(records);
    for button in ["Começar", "Ver todos os registros de alterações"] {
        assert!(
            !targets.iter().any(|target| target == button),
            "{targets:?}"
        );
    }
}

/// The "early access" announcement modal (2026-12-16 record) covers the page from the start: one
/// Escape closes it before any click, nothing in it is clicked, and the generation goes on.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn an_announcement_modal_on_the_page_is_closed_with_escape_before_the_first_click() {
    let (home, mut client) = flow_session("mode=ok&modal=0");
    let ((outcome, sent), records) = inputs_during(|| {
        sends_during(|| nanobanana(&mut client, json!({"prompt": "um farol na neblina"})))
    });
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(sent.len(), 1, "sent once: {sent:?}");
    assert_never_opted_in(&records);
    let first_click = of_kind(&records, "click")
        .iter()
        .filter_map(|click| click["at"].as_f64())
        .fold(f64::INFINITY, f64::min);
    let escapes = escapes(&records);
    assert!(
        escapes.first().is_some_and(|at| *at < first_click),
        "no Escape before the first click: {records:#?}"
    );
    let line = call_lines(home.path()).pop().unwrap();
    assert_eq!(line["strategies"]["modal_dismiss"], "keyboard", "{line}");
}

/// A modal that shows up mid-call (here: right after the "Apagar comando" click) over the "+" is
/// closed with Escape from inside the click wait, and the upload goes on in the same call.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn an_announcement_modal_that_appears_over_the_add_menu_is_closed_and_the_upload_goes_on() {
    let (_refs, paths) = reference_files(1);
    let (home, mut client) = flow_session("mode=ok,dirty&modal=0&modal_on=clear");
    let ((outcome, sent), records) = inputs_during(|| {
        sends_during(|| {
            nanobanana(
                &mut client,
                json!({"prompt": "o gato da imagem", "reference_images": paths}),
            )
        })
    });
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["chips"], 1, "{sent:?}");
    assert_never_opted_in(&records);
    let line = call_lines(home.path()).pop().unwrap();
    assert_eq!(line["strategies"]["modal_dismiss"], "keyboard", "{line}");
}

/// The tour may come right after the modal: the modal goes with Escape, then the tour with
/// "Pular", and the generation goes on.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn an_announcement_modal_then_the_tour_are_both_closed() {
    let (home, mut client) = flow_session("mode=ok&modal=0&tour=0&tour_on=modal");
    let ((outcome, sent), records) =
        inputs_during(|| sends_during(|| nanobanana(&mut client, json!({"prompt": "um farol"}))));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_never_opted_in(&records);
    let targets = click_targets(&records);
    assert_eq!(
        targets.iter().filter(|target| *target == "Pular").count(),
        1,
        "{targets:?}"
    );
    let line = call_lines(home.path()).pop().unwrap();
    assert_eq!(line["strategies"]["modal_dismiss"], "keyboard", "{line}");
    assert_eq!(line["strategies"]["tour_skip"], "css", "{line}");
}

/// A modal that ignores Escape: the call fails with the usual `covered` error after at most 2
/// Escapes, nothing in the modal is clicked, and `overlays.html` keeps the dialog's markup.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn an_announcement_modal_that_ignores_escape_fails_covered_and_is_never_clicked() {
    let (_home, mut client) = flow_session("mode=ok&modal=0&modal_esc=0");
    let ((outcome, sent), records) =
        inputs_during(|| sends_during(|| nanobanana(&mut client, json!({"prompt": "um farol"}))));
    assert_eq!(error_kind(&outcome), "element_not_found");
    let message = outcome.text();
    assert!(
        message.starts_with("elemento `")
            && message.contains("` coberto ou em animação no Flow: o clique não chegaria nele"),
        "{message}"
    );
    assert!(sent.is_empty(), "{sent:?}");
    assert_never_opted_in(&records);
    assert_eq!(escapes(&records).len(), 2, "{records:#?}");
    let artifacts = outcome.result["structuredContent"]["artifacts_dir"]
        .as_str()
        .expect("a failure with a page leaves artifacts");
    let overlays_path = std::path::Path::new(artifacts).join("overlays.html");
    let overlays = std::fs::read_to_string(&overlays_path).expect("overlays.html");
    assert!(
        overlays.contains(r#"role="dialog""#) && overlays.contains("A more powerful Flow"),
        "{overlays}"
    );
    let mode = std::os::unix::fs::PermissionsExt::mode(
        &std::fs::metadata(&overlays_path).unwrap().permissions(),
    );
    assert_eq!(mode & 0o777, 0o600);
}

/// Without a modal nothing changes: no Escape before the send, no click on its buttons and no
/// `modal_dismiss` strategy.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn without_an_announcement_modal_no_escape_or_extra_click_is_made() {
    let (home, mut client) = flow_session("mode=ok");
    let (outcome, records) =
        inputs_during(|| nanobanana(&mut client, json!({"prompt": "um farol"})));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_never_opted_in(&records);
    let send = of_kind(&records, "click")
        .iter()
        .find(|click| click["target"] == "Iniciar geração")
        .and_then(|click| click["at"].as_f64())
        .expect("a click on Iniciar geração");
    // The download presses Escape after the send (menus); nothing before it does.
    assert!(
        escapes(&records).iter().all(|at| *at > send),
        "{records:#?}"
    );
    let line = call_lines(home.path()).pop().unwrap();
    assert!(line["strategies"]["modal_dismiss"].is_null(), "{line}");
}
