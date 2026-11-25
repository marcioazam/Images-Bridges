//! `probe --dump <dir> [--click-plus]` against the fake ChatGPT page (needs Chrome + Xvfb).

mod common;

use common::*;
use serde_json::Value;
use serial_test::serial;
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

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
