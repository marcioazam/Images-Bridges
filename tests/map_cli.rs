//! `map` and the `probe` alias against the fake ChatGPT page (needs Chrome + Xvfb), plus the
//! ARIA fallback end to end (`mode=nocss`).

mod common;

use common::*;
use serde_json::Value;
use serial_test::serial;
use std::{fs, os::unix::fs::PermissionsExt, process::Command, time::Duration};

fn probe(query: &str, click_plus: bool) -> (tempfile::TempDir, std::path::PathBuf, bool) {
    let home = tempfile::tempdir().unwrap();
    let dump = home.path().join("dump");
    let mut command = Command::new(env!("CARGO_BIN_EXE_azam-images-bridge"));
    command
        .args(["probe", "--dump"])
        .arg(&dump)
        .env("AZAM_IMAGES_HOME", home.path().join("home"))
        .env(
            "AZAM_IMAGES_URL",
            fixture_url(start_fixture_server(), query),
        );
    if click_plus {
        command.arg("--click-plus");
    }
    let ok = command.status().expect("run probe").success();
    (home, dump, ok)
}

fn json(path: &std::path::Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn probe_dumps_state_candidates_and_menu() {
    let (home, dump, ok) = probe("mode=ok", true);
    assert!(ok, "probe must succeed on the fixture");
    assert_eq!(
        fs::metadata(&dump).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(json(&dump.join("state.json"))["logged_in"], true);
    assert!(fs::read_to_string(dump.join("page.html"))
        .unwrap()
        .contains("Ask ChatGPT"));
    let candidates = json(&dump.join("candidates.json"));
    assert!(candidates
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["ariaLabel"] == "Add files and more"));
    let menu = json(&dump.join("menu.json"));
    assert!(menu.as_array().unwrap().iter().any(|item| item["text"]
        .as_str()
        .unwrap_or("")
        .starts_with("Create image")));
    assert_no_process_with(&format!("{}/home/chrome-profile", home.path().display()));
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn probe_reports_logged_out_state_without_menu() {
    let (home, dump, ok) = probe("mode=logged_out", false);
    assert!(ok);
    assert_eq!(json(&dump.join("state.json"))["logged_in"], false);
    assert!(!dump.join("menu.json").exists());
    assert_no_process_with(&format!("{}/home/chrome-profile", home.path().display()));
}

#[test]
fn probe_without_dump_dir_is_a_usage_error() {
    let status = Command::new(env!("CARGO_BIN_EXE_azam-images-bridge"))
        .arg("probe")
        .status()
        .expect("run probe");
    assert_eq!(status.code(), Some(2));
}

/// Runs `map <args>` on the fixture variant `query`; returns the temp home and stdout JSON.
fn map(query: &str, args: &[&std::ffi::OsStr]) -> (tempfile::TempDir, Value) {
    let home = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_azam-images-bridge"))
        .arg("map")
        .args(args)
        .env("AZAM_IMAGES_HOME", home.path().join("home"))
        .env(
            "AZAM_IMAGES_URL",
            fixture_url(start_fixture_server(), query),
        )
        .output()
        .expect("run map");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = serde_json::from_slice(&output.stdout).expect("map prints JSON");
    (home, report)
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn map_reports_every_element_with_its_strategy() {
    let (home, report) = map("mode=ok", &[]);
    assert!(report["url"]
        .as_str()
        .unwrap()
        .starts_with("http://127.0.0.1"));
    assert!(report["ts"].is_string());
    let elements = report["elements"].as_object().unwrap();
    assert_eq!(elements.len(), 15);
    for name in ["composer", "send", "plus", "reasoning_control", "chat_mode"] {
        assert_eq!(elements[name]["found"], true, "{name}: {report}");
        assert_eq!(elements[name]["strategy"], "css", "{name}");
        assert_eq!(elements[name]["visible"], true, "{name}");
    }
    assert_eq!(elements["file_input"]["found"], true);
    assert_eq!(elements["file_input"]["visible"], false);
    assert_eq!(elements["user_turn"]["found"], false);
    assert_eq!(elements["new_chat"]["strategy"], "key");
    assert_eq!(elements["login_prompt"]["found"], false);
    assert_no_process_with(&format!("{}/home/chrome-profile", home.path().display()));
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn map_falls_back_to_the_accessibility_tree_without_css() {
    let (_home, report) = map("mode=nocss", &[]);
    let elements = &report["elements"];
    for name in ["send", "plus"] {
        assert_eq!(elements[name]["found"], true, "{name}: {report}");
        assert_eq!(elements[name]["strategy"], "aria", "{name}");
    }
    assert_eq!(elements["composer"]["strategy"], "css");
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn map_create_image_and_attach_never_send_a_prompt() {
    let home = tempfile::tempdir().unwrap();
    let png = home.path().join("ref.png");
    fs::write(&png, [&PNG_MAGIC[..], b"fixture"].concat()).unwrap();
    let dump = home.path().join("dump");
    let (_home, report) = map(
        "mode=ok",
        &[
            "--create-image".as_ref(),
            "--attach".as_ref(),
            png.as_os_str(),
            "--dump".as_ref(),
            dump.as_os_str(),
        ],
    );
    assert_eq!(report["elements"]["create_image_pill"]["found"], true);
    let html = fs::read_to_string(dump.join("page.html")).unwrap();
    // The log div holds the attach note, not "Working on it": the PNG landed, nothing was sent.
    assert!(
        html.contains(r#"id="log">attached:ref.png</div>"#),
        "{html}"
    );
    assert!(json(&dump.join("elements.json"))["elements"].is_object());
    let shot = fs::read(dump.join("screenshot.png")).unwrap();
    assert_eq!(&shot[..8], &PNG_MAGIC);
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn generation_without_css_selectors_finds_plus_and_send_by_aria() {
    let home = tempfile::tempdir().unwrap();
    let url = fixture_url(start_fixture_server(), "mode=nocss");
    let (mut client, _) = McpClient::start(Some(home.path()), Some(&url));
    let outcome = client.generate("um gato azul", Some(90), Duration::from_secs(120));
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(outcome.image_blocks().len(), 1);
    let line = wait_for_outcome(home.path(), "ok", Duration::from_secs(10));
    assert_eq!(line["strategies"]["plus"], "aria", "{line}");
    assert_eq!(line["strategies"]["send"], "aria", "{line}");
    assert_eq!(line["strategies"]["composer"], "css", "{line}");
}
