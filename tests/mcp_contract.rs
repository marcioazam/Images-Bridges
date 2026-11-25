//! MCP contract of `azam-images-bridge serve` over stdio. Tests without Chrome run by default;
//! the rest need Chrome + Xvfb (`DISPLAY`) and are `#[ignore]`.

mod common;

use common::*;
use serde_json::json;
use serial_test::serial;
use std::{fs, os::unix::fs::PermissionsExt, thread, time::Duration};
use tempfile::TempDir;

const NEEDS_CHROME: &str = "requer Chrome + Xvfb (DISPLAY)";
const CALL_WAIT: Duration = Duration::from_secs(120);

/// A temp home and a server wired to the fixture variant `query`.
fn session(query: &str) -> (TempDir, McpClient) {
    let home = tempfile::tempdir().unwrap();
    let url = fixture_url(start_fixture_server(), query);
    let (client, _) = McpClient::start(Some(home.path()), Some(&url));
    (home, client)
}

fn profile_of(home: &TempDir) -> String {
    format!("{}/chrome-profile", home.path().display())
}

// ---- without Chrome ------------------------------------------------------------------

#[test]
fn initialize_reports_the_server_name() {
    let home = tempfile::tempdir().unwrap();
    let (_client, init) = McpClient::start(Some(home.path()), Some("http://127.0.0.1:9/"));
    assert_eq!(init["serverInfo"]["name"], "azam-images-bridge");
    assert!(init["capabilities"]["tools"].is_object());
}

#[test]
fn tools_list_exposes_generate_image_with_its_schema() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start(Some(home.path()), Some("http://127.0.0.1:9/"));
    let list = client.tools_list();
    let tool = list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "generate_image")
        .expect("generate_image listed");
    let schema = &tool["inputSchema"];
    assert!(schema["properties"]["prompt"].is_object());
    assert!(schema["properties"]["timeout_seconds"].is_object());
    let required: Vec<&str> = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|name| name.as_str())
        .collect();
    assert_eq!(required, ["prompt"], "only prompt is required");
}

/// AC7: invalid input is rejected before any Chrome launch.
#[test]
fn invalid_requests_are_rejected_without_launching_chrome() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start(Some(home.path()), Some("http://127.0.0.1:9/"));
    let cases = [
        ("empty prompt", String::new(), None),
        ("blank prompt", "   ".to_owned(), None),
        ("4001 chars", "a".repeat(4001), None),
        ("timeout 29", "gato".to_owned(), Some(29)),
        ("timeout 481", "gato".to_owned(), Some(481)),
    ];
    for (label, prompt, timeout) in cases {
        let outcome = client.generate(&prompt, timeout, Duration::from_secs(10));
        assert!(
            outcome.is_error(),
            "{label} must be a tool error: {:?}",
            outcome.result
        );
        assert!(!outcome.text().is_empty(), "{label} needs a message");
        assert!(outcome.image_blocks().is_empty(), "{label}");
    }
    let needle = home.path().display().to_string();
    assert!(
        processes_with(&needle).is_empty(),
        "no chrome may carry {needle}"
    );
    assert!(
        !home.path().join("chrome-profile").exists(),
        "validation must precede profile creation"
    );
}

// ---- with Chrome (fixture) -----------------------------------------------------------

/// AC1 + AC8.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn ok_saves_png_and_returns_path_chat_and_image_block() {
    let _ = NEEDS_CHROME;
    let (home, mut client) = session("mode=ok");
    let outcome = client.generate("um gato azul", Some(120), CALL_WAIT);
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    let files = files_in(&home.path().join("out"));
    assert_eq!(files.len(), 1, "{files:?}");
    let bytes = fs::read(&files[0]).unwrap();
    assert_eq!(&bytes[..8], &PNG_MAGIC);
    assert_eq!(
        fs::metadata(&files[0]).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let text = outcome.text();
    assert!(text.contains(&files[0].display().to_string()), "{text}");
    assert!(text.contains("chat:"), "{text}");
    let images = outcome.image_blocks();
    assert_eq!(images.len(), 1);
    assert_eq!(images[0]["mimeType"], "image/png");
    drop(client);
    assert_no_process_with(&profile_of(&home));
}

/// AC2 + AC8: logged out → login message, nothing typed, no file.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn logged_out_reports_login_required() {
    let (home, mut client) = session("mode=logged_out");
    let outcome = client.generate("um gato", Some(60), CALL_WAIT);
    assert!(outcome.is_error());
    assert!(
        outcome.text().contains("login necessário"),
        "{}",
        outcome.text()
    );
    assert!(files_in(&home.path().join("out")).is_empty());
    drop(client);
    assert_no_process_with(&profile_of(&home));
}

/// AC3: end without gallery → assistant text in the error, no file.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn refusal_returns_the_assistant_text() {
    let (home, mut client) = session("mode=refuse");
    let outcome = client.generate("algo proibido", Some(90), CALL_WAIT);
    assert!(outcome.is_error());
    let text = outcome.text();
    assert!(text.contains("respondeu sem imagem"), "{text}");
    assert!(text.contains("I can't help"), "{text}");
    assert!(files_in(&home.path().join("out")).is_empty());
    drop(client);
    assert_no_process_with(&profile_of(&home));
}

/// An unsent draft in the composer is cleared before typing; the prompt still succeeds.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn old_draft_is_cleared_before_typing() {
    let (home, mut client) = session("mode=draft");
    let outcome = client.generate("um gato azul", Some(90), CALL_WAIT);
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(files_in(&home.path().join("out")).len(), 1);
    drop(client);
    assert_no_process_with(&profile_of(&home));
}

/// Text that lands doubled is cleared and typed again; the prompt still succeeds.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn doubled_text_is_retyped() {
    let (home, mut client) = session("mode=doubled");
    let outcome = client.generate("um gato azul", Some(90), CALL_WAIT);
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(files_in(&home.path().join("out")).len(), 1);
    drop(client);
    assert_no_process_with(&profile_of(&home));
}

/// A message the page never accepts is an explicit error, nothing written.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn unaccepted_message_is_an_error() {
    let (home, mut client) = session("mode=stuck");
    let outcome = client.generate("um gato azul", Some(90), CALL_WAIT);
    assert!(outcome.is_error());
    assert!(
        outcome.text().contains("não aceitou a mensagem"),
        "{}",
        outcome.text()
    );
    assert!(files_in(&home.path().join("out")).is_empty());
    drop(client);
    assert_no_process_with(&profile_of(&home));
}

/// A missing `+` button names the selector that failed.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn missing_plus_button_names_the_selector() {
    let (home, mut client) = session("mode=noplus");
    let outcome = client.generate("um gato azul", Some(90), CALL_WAIT);
    assert!(outcome.is_error());
    assert!(
        outcome.text().contains("não encontrado"),
        "{}",
        outcome.text()
    );
    assert!(files_in(&home.path().join("out")).is_empty());
    drop(client);
    assert_no_process_with(&profile_of(&home));
}

/// AC4: Stop never goes away → timeout within the deadline (+ Chrome teardown).
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn never_finishing_generation_times_out() {
    let (home, mut client) = session("mode=never");
    let started = std::time::Instant::now();
    let outcome = client.generate("um gato", Some(30), CALL_WAIT);
    assert!(outcome.is_error());
    assert!(outcome.text().contains("timeout"), "{}", outcome.text());
    assert!(
        started.elapsed() <= Duration::from_secs(45),
        "{:?}",
        started.elapsed()
    );
    assert!(files_in(&home.path().join("out")).is_empty());
    drop(client);
    assert_no_process_with(&profile_of(&home));
}

/// AC9: downloaded bytes are not an image → error, nothing written.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn non_image_bytes_are_rejected_without_writing() {
    let (home, mut client) = session("mode=notimage");
    let outcome = client.generate("um gato", Some(90), CALL_WAIT);
    assert!(outcome.is_error(), "{:?}", outcome.result);
    assert!(files_in(&home.path().join("out")).is_empty());
    drop(client);
    assert_no_process_with(&profile_of(&home));
}

/// AC6: a ~12 s generation emits at least one progress notification before the result.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn slow_generation_emits_progress() {
    let (home, mut client) = session("mode=slow");
    let outcome = client.generate("um gato", Some(120), CALL_WAIT);
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert!(
        !outcome.progress.is_empty(),
        "expected notifications/progress before the result"
    );
    assert_eq!(outcome.progress[0]["progressToken"], json!("tok-1"));
    drop(client);
    assert_no_process_with(&profile_of(&home));
}

/// AC5: two servers on one HOME never run Chrome together: a long first call holds the
/// profile lock and the second (short deadline) fails with "ocupado".
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn concurrent_calls_on_one_home_do_not_overlap() {
    let home = tempfile::tempdir().unwrap();
    let port = start_fixture_server();
    let slow_url = fixture_url(port, "mode=slow&delay=40000");
    let (mut first, _) = McpClient::start(Some(home.path()), Some(&slow_url));
    let (mut second, _) = McpClient::start(Some(home.path()), Some(&slow_url));

    let first_call = thread::spawn(move || {
        let outcome = first.generate("primeiro", Some(120), Duration::from_secs(150));
        (first, outcome)
    });
    // Let the first call take the lock and start Chrome before the second arrives.
    thread::sleep(Duration::from_secs(8));
    let busy = second.generate("segundo", Some(30), Duration::from_secs(60));
    assert!(busy.is_error());
    assert!(busy.text().contains("ocupado"), "{}", busy.text());
    // Only one Chrome on the profile while the first is still running.
    let chrome = processes_with(&profile_of(&home));
    assert!(!chrome.is_empty(), "the first call must still own a Chrome");

    let (first, outcome) = first_call.join().unwrap();
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert_eq!(
        files_in(&home.path().join("out")).len(),
        1,
        "only the first call generated"
    );
    drop((first, second));
    assert_no_process_with(&profile_of(&home));
}
