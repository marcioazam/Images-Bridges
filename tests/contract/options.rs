//! SOTA-AC9–AC13/AC18: reasoning effort, reference images, aspect/transparency suffix, an
//! existing conversation and `output_dir`/`filename`, against the fixture. The fixture reports
//! what the page saw at send time (typed text, effort button, previews) to `/__sent?d=<json>`.
//! Validation tests run without Chrome; the rest need Chrome + Xvfb (`DISPLAY`), so `#[ignore]`.

use crate::common::*;
use serde_json::{json, Value};
use serial_test::serial;
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::Path,
    sync::Mutex,
    thread,
    time::Duration,
};
use tempfile::TempDir;

const CALL_WAIT: Duration = Duration::from_secs(120);
const FIXTURE: &str = include_str!("../fixtures/fake-chatgpt.html");
const PNG_BYTES: [u8; 12] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];

/// One entry per accepted send, as the fixture page reported it.
static SENT: Mutex<Vec<Value>> = Mutex::new(Vec::new());

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' && at + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&text[at + 1..at + 3], 16) {
                out.push(byte);
                at += 3;
                continue;
            }
        }
        out.push(bytes[at]);
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn serve_fixture() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture server");
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || {
                let mut stream = stream;
                let mut seen = Vec::new();
                let mut chunk = [0u8; 4096];
                while !seen.windows(4).any(|window| window == b"\r\n\r\n") {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => return,
                        Ok(count) => seen.extend_from_slice(&chunk[..count]),
                    }
                }
                let head = String::from_utf8_lossy(&seen).into_owned();
                let line = head.lines().next().unwrap_or_default();
                if let Some(rest) = line.strip_prefix("GET /__sent?d=") {
                    let encoded = rest.split(' ').next().unwrap_or_default();
                    if let Ok(entry) = serde_json::from_str(&percent_decode(encoded)) {
                        SENT.lock().unwrap().push(entry);
                    }
                    let _ = stream.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    return;
                }
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    FIXTURE.len()
                );
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.write_all(FIXTURE.as_bytes());
            });
        }
    });
    port
}

fn session(query: &str) -> (TempDir, McpClient) {
    let home = tempfile::tempdir().unwrap();
    let url = fixture_url(serve_fixture(), query);
    SENT.lock().unwrap().clear();
    let (client, _) = McpClient::start(Some(home.path()), Some(&url));
    (home, client)
}

fn generate(client: &mut McpClient, extra: Value) -> CallOutcome {
    let mut arguments = json!({"prompt": "um gato azul", "timeout_seconds": 90});
    for (key, value) in extra.as_object().unwrap() {
        arguments[key] = value.clone();
    }
    client.request(
        "tools/call",
        json!({"name": "generate_image", "arguments": arguments, "_meta": {"progressToken": "t"}}),
        CALL_WAIT,
    )
}

fn only_sent() -> Value {
    let sent = SENT.lock().unwrap();
    assert_eq!(sent.len(), 1, "exactly one send: {sent:#?}");
    sent[0].clone()
}

fn last_call(home: &Path) -> Value {
    call_lines(home).pop().expect("a calls.jsonl line")
}

fn write_png(dir: &Path, name: &str) -> String {
    let path = dir.join(name);
    fs::write(&path, PNG_BYTES).unwrap();
    path.display().to_string()
}

/// Whitespace-collapsed, without the pill label the composer text may start with.
fn flat(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    flat.strip_prefix("Create image ")
        .unwrap_or(&flat)
        .to_owned()
}

// ---- without Chrome ------------------------------------------------------------------

/// AC10/AC13: every bad option is rejected before the lock and Chrome.
#[test]
fn invalid_options_are_rejected_before_the_lock_and_chrome() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start(Some(home.path()), Some("http://127.0.0.1:9/"));
    let work = tempfile::tempdir().unwrap();
    let text = work.path().join("a.txt");
    fs::write(&text, b"not an image at all").unwrap();
    let good = write_png(work.path(), "ok.png");
    let cases = [
        (
            "missing file",
            json!({"reference_images": ["/tmp/azam-no-such-file.png"]}),
        ),
        (
            "not an image",
            json!({"reference_images": [text.display().to_string()]}),
        ),
        ("relative path", json!({"reference_images": ["ok.png"]})),
        (
            "outside roots",
            json!({"reference_images": ["/etc/hostname"]}),
        ),
        (
            "traversal",
            json!({"reference_images": [format!("{}/../../../etc/hostname", work.path().display())]}),
        ),
        (
            "five files",
            json!({"reference_images": [&good, &good, &good, &good, &good]}),
        ),
        ("empty list", json!({"reference_images": []})),
        ("aspect", json!({"aspect_ratio": "5:4"})),
        (
            "conversation host",
            json!({"conversation_url": "https://evil.com/c/abc"}),
        ),
        (
            "conversation path",
            json!({"conversation_url": "https://chatgpt.com/c/a/b"}),
        ),
        ("output_dir outside", json!({"output_dir": "/etc/azam"})),
        ("output_dir relative", json!({"output_dir": "saida"})),
        ("output_dir ..", json!({"output_dir": "/tmp/../etc"})),
        ("filename slash", json!({"filename": "a/b"})),
        ("filename dots", json!({"filename": "../x"})),
        ("filename hidden", json!({"filename": ".x"})),
        ("filename empty", json!({"filename": ""})),
    ];
    for (label, extra) in cases {
        let outcome = generate(&mut client, extra);
        assert!(outcome.is_error(), "{label}: {:?}", outcome.result);
        assert!(!outcome.text().is_empty(), "{label}");
        let line = last_call(home.path());
        assert_eq!(line["error_kind"], "validation", "{label}: {line}");
        assert!(line["steps"]["chrome_start"].is_null(), "{label}: {line}");
        assert!(line["steps"]["lock"].is_null(), "{label}: {line}");
    }
    assert!(!home.path().join("chrome-profile").exists());
    assert!(!Path::new("/etc/azam").exists());
}

/// Old calls (`prompt`, `timeout_seconds`) keep their schema; the new fields are optional.
#[test]
fn the_new_parameters_are_optional_in_the_schema() {
    let home = tempfile::tempdir().unwrap();
    let (mut client, _) = McpClient::start(Some(home.path()), Some("http://127.0.0.1:9/"));
    let list = client.tools_list();
    let tool = list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "generate_image")
        .unwrap();
    let schema = &tool["inputSchema"];
    for name in [
        "reference_images",
        "aspect_ratio",
        "transparent_background",
        "conversation_url",
        "output_dir",
        "filename",
    ] {
        assert!(schema["properties"][name].is_object(), "{name}");
    }
    assert_eq!(schema["required"], json!(["prompt"]));
}

// ---- with Chrome (fixture) -----------------------------------------------------------

/// AC18: the effort goes from Medium to High before the send and is logged.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn reasoning_goes_to_high_before_the_send() {
    let (home, mut client) = session("mode=ok");
    let outcome = generate(&mut client, json!({}));
    assert!(!outcome.is_error(), "{}", outcome.text());
    let sent = only_sent();
    assert_eq!(sent["effort"], "High");
    assert_eq!(sent["reasoningClicks"], 1);
    assert_eq!(sent["pill"], true, "the Create image pill is still there");
    assert_eq!(flat(sent["text"].as_str().unwrap()), "um gato azul");
    let line = last_call(home.path());
    assert_eq!(line["reasoning_effort"], "high", "{line}");
    assert_eq!(line["strategies"]["reasoning_control"], "css", "{line}");
    assert!(line["steps"]["reasoning"].is_u64(), "{line}");
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn an_effort_already_high_is_confirmed_without_clicks() {
    let (home, mut client) = session("mode=higheffort");
    let outcome = generate(&mut client, json!({}));
    assert!(!outcome.is_error(), "{}", outcome.text());
    let sent = only_sent();
    assert_eq!(sent["effort"], "High");
    assert_eq!(sent["reasoningClicks"], 0);
    assert_eq!(last_call(home.path())["reasoning_effort"], "high");
}

/// The control mounts ~1.5 s after the load: the step waits for it instead of giving up.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_late_effort_control_is_waited_for() {
    let (home, mut client) = session("mode=latereasoning");
    let outcome = generate(&mut client, json!({}));
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(only_sent()["effort"], "High");
    assert_eq!(last_call(home.path())["reasoning_effort"], "high");
}

/// AC18: no control → the prompt goes out anyway with `unavailable`.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn without_the_effort_control_the_image_still_generates() {
    let (home, mut client) = session("mode=noreasoning");
    let outcome = generate(&mut client, json!({}));
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(outcome.image_blocks().len(), 1);
    assert_eq!(only_sent()["effort"], "none");
    assert_eq!(last_call(home.path())["reasoning_effort"], "unavailable");
}

/// AC9: one PNG attaches, its preview settles (no spinner) and only then the prompt is typed.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn one_reference_attaches_and_generates() {
    let (home, mut client) = session("mode=ok");
    let reference = write_png(home.path(), "ref.png");
    let outcome = generate(&mut client, json!({"reference_images": [reference]}));
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(outcome.image_blocks().len(), 1);
    let sent = only_sent();
    assert_eq!(sent["files"], json!(["ref.png"]));
    assert_eq!(sent["previews"], 1);
    assert_eq!(sent["spinners"], 0, "the send waited for the upload");
    let line = last_call(home.path());
    assert!(line["steps"]["attach"].as_u64().unwrap() >= 900, "{line}");
}

/// AC9: two files, and the input that accepts images wins over an earlier one that does not.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn two_references_use_the_input_that_accepts_images() {
    let (home, mut client) = session("mode=decoyfirst");
    let refs = [
        write_png(home.path(), "a.png"),
        write_png(home.path(), "b.png"),
    ];
    let outcome = generate(&mut client, json!({"reference_images": refs}));
    assert!(!outcome.is_error(), "{}", outcome.text());
    let sent = only_sent();
    assert_eq!(sent["files"], json!(["a.png", "b.png"]));
    assert_eq!(sent["previews"], 2);
    assert_eq!(sent["decoyFiles"], 0);
}

/// An attachment that removes the pill gets it back (Create image chosen again).
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn the_pill_is_restored_when_the_attachment_removes_it() {
    let (home, mut client) = session("mode=pill,pillloss");
    let reference = write_png(home.path(), "ref.png");
    let outcome = generate(&mut client, json!({"reference_images": [reference]}));
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(outcome.image_blocks().len(), 1);
    assert_eq!(only_sent()["pill"], true);
}

/// AC11: the English suffixes ride along with the prompt.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn aspect_ratio_and_transparency_are_appended_to_the_text() {
    let (_home, mut client) = session("mode=ok");
    let outcome = generate(
        &mut client,
        json!({"aspect_ratio": "16:9", "transparent_background": true}),
    );
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(
        flat(only_sent()["text"].as_str().unwrap()),
        "um gato azul Aspect ratio: 16:9 (wide). Transparent background (PNG with alpha), no backdrop."
    );
}

/// AC12: the conversation opens, hydrates, and only the new image is downloaded.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_conversation_downloads_only_the_new_image() {
    let (home, mut client) = session("mode=conversation");
    let outcome = generate(
        &mut client,
        json!({"conversation_url": "https://chatgpt.com/c/x"}),
    );
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(outcome.image_blocks().len(), 1, "{}", outcome.text());
    let files = files_in(&home.path().join("out"));
    assert_eq!(files.len(), 1, "{files:?}");
    // the pre-existing image is 16x16, the new one 32x32
    let bytes = fs::read(&files[0]).unwrap();
    assert_eq!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()), 32);
    assert_eq!(only_sent()["path"], "/c/x");
    assert!(outcome.text().contains("chat: http://127.0.0.1:"));
}

/// AC12 (live): the real conversation hydrates late (placeholder image, user turn marked only by
/// `data-markdown-text-tone`, `+` after 8 s); the old image must not be downloaded as new.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_slow_conversation_waits_for_hydration_and_plus() {
    let (home, mut client) = session("mode=slowconversation");
    let outcome = generate(
        &mut client,
        json!({"conversation_url": "https://chatgpt.com/c/x"}),
    );
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(outcome.image_blocks().len(), 1, "{}", outcome.text());
    let files = files_in(&home.path().join("out"));
    assert_eq!(files.len(), 1, "{files:?}");
    let bytes = fs::read(&files[0]).unwrap();
    assert_eq!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()), 32);
    assert_eq!(only_sent()["path"], "/c/x");
}

/// AC13: a copy in `output_dir` (created 0700) with `create_new`: a second call gets `-1`.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn output_dir_and_filename_copy_without_overwriting() {
    let (home, mut client) = session("mode=ok");
    let work = tempfile::tempdir().unwrap();
    let dir = work.path().join("saida/nova");
    let extra = json!({"output_dir": dir.display().to_string(), "filename": "gato"});
    let first = generate(&mut client, extra.clone());
    assert!(!first.is_error(), "{}", first.text());
    assert!(first
        .text()
        .contains(&format!("[cópia: {}/gato.png]", dir.display())));
    SENT.lock().unwrap().clear();
    let second = generate(&mut client, extra);
    assert!(!second.is_error(), "{}", second.text());
    assert!(second
        .text()
        .contains(&format!("[cópia: {}/gato-1.png]", dir.display())));
    for name in ["gato.png", "gato-1.png"] {
        let bytes = fs::read(dir.join(name)).unwrap();
        assert_eq!(&bytes[..8], &PNG_MAGIC);
        assert_eq!(
            fs::metadata(dir.join(name)).unwrap().permissions().mode() & 0o777,
            0o644
        );
    }
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(
        files_in(&home.path().join("out")).len(),
        2,
        "out/ keeps its copies"
    );
}
