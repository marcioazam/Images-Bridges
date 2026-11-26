//! SOTA-AC1/AC2: the composer keeps the `Create image` pill, the click lands on a settled Send,
//! the send is confirmed by any signal and never repeated once one appeared.
//! Needs Chrome + Xvfb (`DISPLAY`), so `#[ignore]`.

use crate::common::*;
use serial_test::serial;
use std::{sync::atomic::Ordering, time::Duration};
use tempfile::TempDir;

const CALL_WAIT: Duration = Duration::from_secs(120);

fn session(query: &str) -> (TempDir, McpClient) {
    let home = tempfile::tempdir().unwrap();
    let url = fixture_url(start_fixture_server(), query);
    FIXTURE_SENDS.store(0, Ordering::SeqCst);
    let (client, _) = McpClient::start(Some(home.path()), Some(&url));
    (home, client)
}

/// ~1.800 chars over many lines, like the pack that failed live.
fn long_prompt() -> String {
    (0..60)
        .map(|i| format!("linha {i:02}: um gato azul sentado numa janela\n"))
        .collect::<String>()
}

fn assert_image_and_one_send(outcome: &CallOutcome) {
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(outcome.image_blocks().len(), 1);
    assert_eq!(FIXTURE_SENDS.load(Ordering::SeqCst), 1, "exactly one send");
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn pill_inside_the_composer_survives_typing() {
    let (home, mut client) = session("mode=pill");
    let outcome = client.generate("um gato azul", Some(90), CALL_WAIT);
    assert_image_and_one_send(&outcome);
    drop(client);
    drop(home);
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn long_prompt_with_pill_and_a_moving_send_generates_an_image() {
    let (home, mut client) = session("mode=growsend,pill");
    let prompt = long_prompt();
    assert!(prompt.len() >= 1_800 && prompt.len() <= 4_000);
    let outcome = client.generate(&prompt, Some(90), CALL_WAIT);
    assert_image_and_one_send(&outcome);
    drop(client);
    drop(home);
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn ignored_click_falls_back_to_enter() {
    let (home, mut client) = session("mode=ignoreclick");
    let outcome = client.generate("um gato azul", Some(90), CALL_WAIT);
    assert_image_and_one_send(&outcome);
    drop(client);
    drop(home);
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn late_composer_clear_is_confirmed_by_url_and_stop_without_resending() {
    let (home, mut client) = session("mode=slowclear");
    let outcome = client.generate("um gato azul", Some(90), CALL_WAIT);
    assert_image_and_one_send(&outcome);
    drop(client);
    drop(home);
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn send_that_never_enables_is_classified_send_disabled() {
    let (home, mut client) = session("mode=senddisabled");
    let outcome = client.generate("um gato azul", Some(90), CALL_WAIT);
    assert!(outcome.is_error());
    assert!(
        outcome.text().contains("não aceitou a mensagem"),
        "{}",
        outcome.text()
    );
    let lines = call_lines(home.path());
    assert_eq!(lines.len(), 1, "{lines:#?}");
    assert_eq!(lines[0]["error_kind"], "send_disabled", "{}", lines[0]);
    assert_eq!(FIXTURE_SENDS.load(Ordering::SeqCst), 0);
}

/// Live failure: ChatGPT restored the previous 1.8k-char prompt as a draft (no pill); the flow
/// must clear it before choosing Create image and type after the pill.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn restored_draft_is_cleared_before_the_pill_and_the_pill_survives() {
    let (home, mut client) = session("mode=draft,pill");
    let outcome = client.generate("um gato azul", Some(90), CALL_WAIT);
    assert_image_and_one_send(&outcome);
    drop(client);
    drop(home);
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn restored_draft_with_pill_and_a_moving_send_generates_an_image() {
    let (home, mut client) = session("mode=pill,growsend,draft");
    let outcome = client.generate(&long_prompt(), Some(90), CALL_WAIT);
    assert_image_and_one_send(&outcome);
    drop(client);
    drop(home);
}
