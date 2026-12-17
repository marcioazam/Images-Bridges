//! Stages 2 and 2c of the agent composer (docs/2026-12-17-nanobanana-flow-agente-imagem.md): a generation in agent
//! mode chooses the direct `/image` command, sets its options through the trigger the command shows (never
//! "Padrões de imagem"), types the prompt literally and never confirms for the agent; everything that does not match
//! fails before the send. Chrome + Xvfb, `agent=1` of the fixture (the real chip, `cmd=chip`, by default).

use crate::common::*;
use crate::{
    error_kind, flow_profile, flow_session, inputs_during, nanobanana, of_kind, reference_files,
    sends_during,
};
use serde_json::{json, Value};
use serial_test::serial;
use std::{fs, os::unix::fs::PermissionsExt, path::Path};

mod command;
mod direct;
mod grid;

const PROMPT: &str = "um farol na neblina,   ao amanhecer: \"luz âmbar\"";

/// Mode bits of `path`.
fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// Targets of the fixture's `choice` records (selections in the settings popover, the sub-panel and the `/` popup).
fn choices(records: &[Value]) -> Vec<String> {
    of_kind(records, "choice")
        .iter()
        .map(|record| record["target"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn agent_mode_generates_through_the_image_command_with_the_prompt_literal() {
    let (home, mut client) = flow_session("mode=ok&agent=1");
    let (_refs, references) = reference_files(1);
    let ((outcome, sent), records) = inputs_during(|| {
        sends_during(|| {
            nanobanana(
                &mut client,
                json!({
                    "prompt": PROMPT,
                    "model": "nano-banana-2.1",
                    "aspect_ratio": "9:16",
                    "count": 3,
                    "reference_images": references,
                    "timeout_seconds": 150
                }),
            )
        })
    });
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(sent.len(), 1, "one send: {sent:?}");
    let payload = &sent[0];
    assert_eq!(payload["command"], "/image", "{payload}");
    // Literal up to whitespace: a contenteditable turns repeated spaces into NBSP.
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(
        words(payload["prompt"].as_str().unwrap()),
        words(PROMPT),
        "the prompt goes literally"
    );
    assert_eq!(payload["model"], "Nano Banana 2.1");
    assert_eq!(payload["ratio"], "9:16");
    assert_eq!(payload["qty"], "x3");
    assert_eq!(payload["chips"], 1, "the reference chip");

    let structured = &outcome.result["structuredContent"];
    assert_eq!(structured["model"], "Nano Banana 2.1", "{structured}");
    assert_eq!(structured["aspect_ratio"], "9:16");
    assert_eq!(structured["count"], 3);
    // The real defaults (check_ui, 2026-12-17T03:12Z) have "Nível de raciocínio": the default high is set; 2.1 has
    // no 1k/2k, so no resolution is asked and it is reported null.
    assert_eq!(structured["reasoning"], "high", "{structured}");
    assert!(structured["resolution"].is_null(), "{structured}");
    assert_eq!(structured["media_ids"].as_array().unwrap().len(), 3);
    assert_eq!(structured["images"].as_array().unwrap().len(), 3);
    let agent = &structured["agent"];
    assert_eq!(agent["mode"], "Padrão", "{agent}");
    // Stage 2c: the agent dialog is no longer opened by a generation, so its confirm toggle is not read.
    assert!(agent["confirm"].is_null(), "{agent}");
    assert_eq!(agent["command"], "/image");
    let transcript = Path::new(agent["transcript"].as_str().expect("transcript"));
    assert!(transcript.ends_with("agent_transcript.txt"), "{agent}");
    assert_eq!(mode(transcript), 0o600);
    assert!(fs::read_to_string(transcript)
        .unwrap()
        .contains("um farol na neblina, ao amanhecer"));
    let messages = agent["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert_eq!(messages[0]["role"], "user");
    assert!(messages[0]["text"]
        .as_str()
        .unwrap()
        .starts_with("/image um farol"));
    assert_eq!(messages[1]["role"], "agent");
    assert!(messages[1]["text"]
        .as_str()
        .unwrap()
        .starts_with("Gerando 3 saídas"));

    assert!(of_kind(&records, "forbidden").is_empty(), "{records:?}");
    let picked = choices(&records);
    for wanted in ["🍌 Nano Banana 2.1", "9:16 Stories", "x3"] {
        assert!(
            picked.iter().any(|target| target == wanted),
            "{wanted} in {picked:?}"
        );
    }
    assert!(
        picked.iter().any(|target| target.contains("/image")),
        "the command was clicked: {picked:?}"
    );
    assert!(
        of_kind(&records, "key")
            .iter()
            .all(|key| key["key"] == "Escape"),
        "never Enter"
    );
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn an_explicit_resolution_is_set_in_the_direct_settings() {
    // Stage 2c: the options go through the `/image` trigger, whose popover the fixture starts at 1k (the first real
    // `/image` image came at about 1k), so the explicit value that must be clicked there is 2k.
    let (home, mut client) = flow_session("mode=ok&agent=1");
    let ((outcome, sent), records) = inputs_during(|| {
        sends_during(|| {
            nanobanana(
                &mut client,
                json!({"prompt": "um gato", "resolution": "2k"}),
            )
        })
    });
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["res"], "2k", "{sent:?}");
    assert_eq!(outcome.result["structuredContent"]["resolution"], "2k");
    assert!(choices(&records).iter().any(|target| target == "2k"));
    assert!(of_kind(&records, "forbidden").is_empty(), "{records:?}");
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn an_agent_that_asks_to_confirm_is_no_image_and_never_confirmed() {
    let (home, mut client) = flow_session("mode=ok&agent=1&agent_confirm=1");
    let ((outcome, sent), records) = inputs_during(|| {
        sends_during(|| nanobanana(&mut client, json!({"prompt": "um gato no telhado"})))
    });
    assert_eq!(error_kind(&outcome), "no_image");
    let text = outcome.text();
    assert!(
        text.starts_with(
            "o agente do Flow pediu confirmação antes de gerar; o bridge não confirma"
        ),
        "{text}"
    );
    assert_eq!(sent.len(), 1, "sent once, never again: {sent:?}");
    assert!(
        of_kind(&records, "forbidden").is_empty(),
        "never confirmed: {records:?}"
    );
    let dir = outcome.result["structuredContent"]["artifacts_dir"]
        .as_str()
        .expect("artifacts");
    let transcript = Path::new(dir).join("agent_transcript.txt");
    assert_eq!(mode(&transcript), 0o600);
    let saved = fs::read_to_string(&transcript).unwrap();
    assert!(
        saved.contains("Posso continuar") && saved.contains("um gato no telhado"),
        "{saved}"
    );
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_missing_image_command_fails_before_send() {
    let (home, mut client) = flow_session("mode=ok&agent=1&agent_cmds=noimage");
    let ((outcome, sent), records) =
        inputs_during(|| sends_during(|| nanobanana(&mut client, json!({"prompt": "um gato"}))));
    assert_eq!(error_kind(&outcome), "element_not_found");
    let text = outcome.text();
    assert!(
        text.starts_with("elemento `image_command` não encontrado no Flow"),
        "{text}"
    );
    assert!(sent.is_empty(), "nothing sent: {sent:?}");
    assert!(
        !choices(&records)
            .iter()
            .any(|target| target.starts_with('/')),
        "no other command chosen: {records:?}"
    );
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

/// The legacy composer (`mode=ok`, no `agent=1`) keeps the settings path: no command, no agent object.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn the_legacy_composer_keeps_the_settings_path() {
    let (home, mut client) = flow_session("mode=ok");
    let (outcome, sent) = sends_during(|| nanobanana(&mut client, json!({"prompt": "um gato"})));
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(sent.len(), 1);
    assert!(sent[0]["command"].is_null(), "{sent:?}");
    assert_eq!(sent[0]["res"], "2k");
    let structured = &outcome.result["structuredContent"];
    assert_eq!(structured["resolution"], "2k");
    assert_eq!(structured["reasoning"], "high");
    assert!(structured["agent"].is_null(), "{structured}");
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}
