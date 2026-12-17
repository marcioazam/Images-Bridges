//! Stage 2c (docs/2026-12-17-nanobanana-flow-agente-imagem.md): the direct `/image` command takes its options from
//! its own settings trigger (the legacy popover shown beside the real chip, `cmd=chip`), never from the agent's
//! "Padrões de imagem". A generation sets them there after the chip took and before typing; a trigger that stays
//! hidden fails before the send; what Flow delivered is compared with the request (`warnings`); the opt-in probe
//! reads that popover without choosing anything.

use super::{choices, mode};
use crate::common::*;
use crate::{
    error_kind, flow_profile, flow_session, inputs_during, nanobanana, nanobanana_status, of_kind,
    sends_during,
};
use serde_json::{json, Value};
use serial_test::serial;
use std::{fs, path::Path};

const TRIGGER: &str = "Gatilho de configurações";
const AGENT_BUTTON: &str = "Agent settings, Standard";

/// Targets of the click records, in order.
fn clicks(records: &[Value]) -> Vec<String> {
    of_kind(records, "click")
        .iter()
        .map(|record| record["target"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// Index of the first record of `kind` whose target satisfies `test`.
fn position(records: &[Value], kind: &str, test: impl Fn(&str) -> bool) -> Option<usize> {
    records
        .iter()
        .position(|r| r["kind"] == kind && test(r["target"].as_str().unwrap_or_default()))
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn the_chip_sets_the_direct_settings_before_typing_and_never_the_agent_dialog() {
    let (home, mut client) = flow_session("mode=ok&agent=1&cmd=chip");
    let ((outcome, sent), records) = inputs_during(|| {
        sends_during(|| {
            nanobanana(
                &mut client,
                json!({"prompt": "um farol na neblina", "aspect_ratio": "3:4", "count": 2,
                       "resolution": "2k", "reasoning": "high"}),
            )
        })
    });
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(sent.len(), 1, "{sent:?}");
    let payload = &sent[0];
    assert_eq!(payload["command"], "/image", "{payload}");
    assert_eq!(payload["prompt"], "um farol na neblina");
    // The fixture's direct trigger started at 21:9, x1, 1k (the real first read): all three were set there.
    assert_eq!(
        (&payload["model"], &payload["ratio"], &payload["qty"]),
        (&json!("Nano Banana 3"), &json!("3:4"), &json!("x2"))
    );
    assert_eq!(
        (&payload["res"], &payload["think"]),
        (&json!("2k"), &json!("Alto"))
    );
    let structured = &outcome.result["structuredContent"];
    assert_eq!(structured["count"], 2, "{structured}");
    let images = structured["images"].as_array().unwrap();
    assert_eq!(images.len(), 2, "{structured}");
    for image in images {
        assert_eq!(
            (&image["width"], &image["height"]),
            (&json!(1024), &json!(1365))
        );
    }
    assert!(structured.get("warnings").is_none(), "{structured}");
    let agent = &structured["agent"];
    assert_eq!(
        agent["mode"], "Padrão",
        "read from the button's label: {agent}"
    );
    assert!(
        agent["confirm"].is_null(),
        "the agent dialog is never opened: {agent}"
    );
    assert_eq!(agent["command"], "/image");

    let picked = choices(&records);
    for wanted in ["3:4 Retrato", "x2", "2k"] {
        assert!(picked.iter().any(|t| t == wanted), "{wanted} in {picked:?}");
    }
    assert!(
        !clicks(&records).iter().any(|t| t == AGENT_BUTTON),
        "Padrões de imagem is never written: {records:?}"
    );
    assert!(of_kind(&records, "forbidden").is_empty(), "{records:?}");
    let command = position(&records, "choice", |t| t.contains("/image")).expect("/image");
    let first = position(&records, "click", |t| t == TRIGGER).expect("the trigger");
    let typed = position(&records, "click", |t| t == "Descreva a imagem").expect("typing");
    let last = records
        .iter()
        .rposition(|r| r["kind"] == "click" && r["target"] == TRIGGER)
        .unwrap();
    assert!(
        command < first && last < typed,
        "/image, then the settings, then the prompt: {records:?}"
    );
    let line = call_lines(home.path()).pop().expect("a calls.jsonl line");
    assert!(line.get("warnings").is_none(), "{line}");
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_trigger_that_stays_hidden_fails_settings_before_send_with_the_box_saved() {
    let (home, mut client) = flow_session("mode=ok&agent=1&cmd=chip&direct_trigger=hidden");
    let ((outcome, sent), records) =
        inputs_during(|| sends_during(|| nanobanana(&mut client, json!({"prompt": "um gato"}))));
    assert_eq!(error_kind(&outcome), "element_not_found");
    let text = outcome.text();
    assert!(
        text.starts_with("elemento `settings` não encontrado no Flow ("),
        "{text}"
    );
    assert!(
        text.contains("estado: lista aberta não") && text.contains("); nada foi enviado"),
        "{text}"
    );
    assert!(sent.is_empty(), "nothing sent: {sent:?}");
    assert!(!clicks(&records).iter().any(|t| t == AGENT_BUTTON));
    let dir = outcome.result["structuredContent"]["artifacts_dir"]
        .as_str()
        .expect("artifacts");
    let saved = Path::new(dir).join("composer.html");
    assert_eq!(mode(&saved), 0o600);
    let html = fs::read_to_string(&saved).unwrap();
    assert!(
        html.contains("flow-direct-command-chip"),
        "the chip, before any cleanup"
    );
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_direct_popover_without_the_mode_radio_still_generates() {
    let (home, mut client) = flow_session("mode=ok&agent=1&cmd=chip&direct_mode=none");
    let (outcome, sent) =
        sends_during(|| nanobanana(&mut client, json!({"prompt": "um gato", "count": 1})));
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["command"], "/image");
    assert_eq!(sent[0]["ratio"], "1:1");
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_delivery_that_differs_from_the_request_warns_and_keeps_the_images() {
    let (home, mut client) = flow_session("mode=ok&agent=1&cmd=chip&deliver=wrong");
    let outcome = nanobanana(
        &mut client,
        json!({"prompt": "um gato", "aspect_ratio": "3:4", "count": 2}),
    );
    assert!(!outcome.is_error(), "{}", outcome.text());
    let structured = &outcome.result["structuredContent"];
    assert_eq!(structured["images"].as_array().unwrap().len(), 1, "kept");
    let warnings = json!([
        "o Flow entregou 1 de 2 imagens pedidas",
        "a imagem 1 tem 1024×439, fora da proporção pedida 3:4 (±3%)"
    ]);
    assert_eq!(structured["warnings"], warnings, "{structured}");
    let line = call_lines(home.path()).pop().expect("a calls.jsonl line");
    assert_eq!(line["outcome"], "ok");
    assert_eq!(line["warnings"], warnings, "{line}");
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn probe_image_command_reads_the_direct_settings_and_selects_nothing() {
    let (home, mut client) = flow_session("mode=ok&agent=1&cmd=chip");
    let ((outcome, sent), records) = inputs_during(|| {
        sends_during(|| {
            nanobanana_status(
                &mut client,
                json!({"check_ui": true, "probe_commands": true, "probe_image_command": true}),
            )
        })
    });
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert!(sent.is_empty(), "{sent:?}");
    let agent = &outcome.result["structuredContent"]["agent"];
    let probe = &agent["image_command"];
    assert_eq!(
        (&probe["took"], &probe["cleared"]),
        (&json!(true), &json!(true)),
        "{probe}"
    );
    let settings = &probe["settings"];
    assert_eq!(
        settings["caption"], "🍌 Nano Banana 3 crop_landscape x1",
        "{settings}"
    );
    assert_eq!(
        (&settings["opened"], &settings["closed"]),
        (&json!(true), &json!(true))
    );
    let options = &settings["options"];
    assert_eq!(options["model"], "Nano Banana 3", "{options}");
    assert_eq!(options["models"].as_array().unwrap().len(), 4);
    assert_eq!(options["aspect_ratio"], "21:9");
    assert_eq!(options["aspect_ratios"].as_array().unwrap().len(), 14);
    let groups = options["groups"].as_array().unwrap();
    let count = groups
        .iter()
        .find(|g| g["label"] == "Quantidade de resultados")
        .expect("the count group");
    assert!(count["options"]
        .as_array()
        .unwrap()
        .contains(&json!({"text": "x1", "checked": true, "disabled": false})));
    assert_eq!(probe["trigger_hidden_after"], true, "{probe}");
    let picked = choices(&records);
    assert_eq!(picked.len(), 1, "only /image: {picked:?}");
    assert!(picked[0].contains("/image"));
    assert!(of_kind(&records, "forbidden").is_empty(), "{records:?}");
    let path = Path::new(agent["artifacts_dir"].as_str().unwrap()).join("direct_settings.html");
    assert_eq!(mode(&path), 0o600);
    let html = fs::read_to_string(path).unwrap();
    assert!(html.contains("Quantidade de resultados"), "{html}");
    assert!(!html.contains("http://") && !html.contains("https://"));
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}
