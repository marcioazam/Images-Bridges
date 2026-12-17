//! Stage 2b (docs/2026-12-17-nanobanana-flow-agente-imagem.md): one detection of the chosen `/image` serves the
//! generation (the real chip outside the editor, `cmd=chip`, is accepted; nothing or an open list fails before the
//! send with the prompt box saved before the cleanup) and the opt-in `probe_image_command` of `check_ui` (it reads,
//! cleans up and never sends). `cmd=lead|none|open` are invented forms kept as negative cases.

use crate::common::*;
use crate::{
    error_kind, flow_profile, flow_session, inputs_during, nanobanana, nanobanana_status, of_kind,
    sends_during,
};
use serde_json::{json, Value};
use serial_test::serial;
use std::{fs, os::unix::fs::PermissionsExt, path::Path};

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn the_real_chip_outside_the_editor_counts_as_the_chosen_command() {
    // Stage 2c: the invented pill gave way to the real chip (probe_image_command, 2026-12-17T04:47Z).
    let (home, mut client) = flow_session("mode=ok&agent=1&cmd=chip");
    let ((outcome, sent), records) = inputs_during(|| {
        sends_during(|| nanobanana(&mut client, json!({"prompt": "um gato no telhado"})))
    });
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["command"], "/image", "the chip went with the send");
    assert_eq!(sent[0]["prompt"], "um gato no telhado");
    assert_eq!(
        outcome.result["structuredContent"]["agent"]["command"],
        "/image"
    );
    assert!(of_kind(&records, "forbidden").is_empty(), "{records:?}");
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_command_that_does_not_show_fails_before_send_with_the_box_saved() {
    for (cmd, open) in [("none", "não"), ("open", "sim")] {
        let (home, mut client) = flow_session(&format!("mode=ok&agent=1&cmd={cmd}"));
        let ((outcome, sent), records) = inputs_during(|| {
            sends_during(|| nanobanana(&mut client, json!({"prompt": "um gato"})))
        });
        assert_eq!(error_kind(&outcome), "element_not_found", "{cmd}");
        let text = outcome.text();
        assert!(
            text.starts_with("elemento `image_command` não encontrado no Flow (o comando /image não ficou no compositor; estado: lista aberta "),
            "{cmd}: {text}"
        );
        assert!(
            text.contains(&format!("lista aberta {open}; editor ")),
            "{cmd}: {text}"
        );
        assert!(text.contains("leading-items") && text.contains("fora do editor: "));
        assert!(text.contains("); nada foi enviado"), "{cmd}: {text}");
        assert!(sent.is_empty(), "{cmd}: nothing sent: {sent:?}");
        assert!(of_kind(&records, "forbidden").is_empty(), "{records:?}");
        let dir = outcome.result["structuredContent"]["artifacts_dir"]
            .as_str()
            .expect("artifacts");
        let saved = Path::new(dir).join("composer.html");
        let mode = fs::metadata(&saved).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let html = fs::read_to_string(&saved).unwrap();
        assert!(html.starts_with("<flow-creative-agent-prompt-box"), "{cmd}");
        assert!(!html.contains("http://") && !html.contains("https://"));
        if cmd == "open" {
            // Read before the cleanup: the list and the typed `/` are still there.
            assert!(html.contains("direct-command-options"), "{html}");
            assert!(text.contains("editor \"/\""), "{text}");
        }
        drop(client);
        assert_no_process_with(&flow_profile(&home));
    }
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn probe_image_command_reads_each_form_and_always_cleans_up() {
    for (cmd, took) in [
        ("lead", true),
        ("chip", true),
        ("none", false),
        ("open", false),
    ] {
        let (home, mut client) = flow_session(&format!("mode=ok&agent=1&cmd={cmd}"));
        let ((outcome, sent), records) = inputs_during(|| {
            sends_during(|| {
                nanobanana_status(
                    &mut client,
                    json!({"check_ui": true, "probe_commands": true, "probe_image_command": true}),
                )
            })
        });
        assert!(!outcome.is_error(), "{cmd}: {}", outcome.text());
        assert!(sent.is_empty(), "{cmd}: the probe sends nothing: {sent:?}");
        let agent = &outcome.result["structuredContent"]["agent"];
        assert_eq!(agent["commands_popup"], "listbox", "{agent}");
        let probe = &agent["image_command"];
        assert_eq!(probe["clicked"], true, "{cmd}: {probe}");
        assert_eq!(probe["took"], took, "{cmd}: {probe}");
        assert_eq!(probe["cleared"], true, "{cmd}: {probe}");
        let states = probe["states"].as_array().expect("states");
        let at: Vec<&Value> = states.iter().map(|state| &state["at_ms"]).collect();
        assert_eq!(at, [&json!(300), &json!(1500), &json!(4000)]);
        let last = &states[2];
        assert_eq!(last["open"], cmd == "open", "{cmd}: {last}");
        assert!(last["send_disabled"].is_boolean(), "{last}");
        let placeholder = if cmd == "chip" {
            "Descreva a imagem"
        } else {
            "Descreva seu objetivo"
        };
        assert!(
            last["placeholder"]
                .as_str()
                .unwrap()
                .starts_with(placeholder),
            "{cmd}: {last}"
        );
        // The direct settings are read only beside the real chip (stage 2c); `lead` took without a trigger.
        match cmd {
            "chip" => assert_eq!(probe["settings"]["opened"], true, "{probe}"),
            "lead" => assert_eq!(probe["settings"]["opened"], false, "{probe}"),
            _ => assert!(probe["settings"].is_null(), "{cmd}: {probe}"),
        }
        match cmd {
            "chip" => {
                assert_eq!(last["new_item"], true, "{last}");
                assert_eq!(last["leading"], "", "the hidden mirror stays empty: {last}");
                let clicks: Vec<&Value> = of_kind(&records, "click")
                    .into_iter()
                    .map(|click| &click["target"])
                    .collect();
                assert!(
                    clicks
                        .iter()
                        .any(|target| target.as_str().unwrap_or_default().contains("Remover")),
                    "the chip went through its own remove control: {clicks:?}"
                );
            }
            "lead" => assert_eq!(last["chip"], true, "{last}"),
            _ => assert!(!last["chip"].as_bool().unwrap() && !last["new_item"].as_bool().unwrap()),
        }
        let html = artifact(agent, "image_command.html");
        assert!(html.starts_with("<flow-creative-agent-prompt-box"), "{cmd}");
        let chosen: Vec<&Value> = of_kind(&records, "choice")
            .into_iter()
            .map(|record| &record["target"])
            .collect();
        assert_eq!(chosen.len(), 1, "one click on /image: {chosen:?}");
        assert!(chosen[0].as_str().unwrap().contains("/image"), "{chosen:?}");
        assert!(of_kind(&records, "forbidden").is_empty(), "{records:?}");
        assert!(
            of_kind(&records, "key")
                .iter()
                .all(|key| key["key"] == "Escape" || key["key"] == "Backspace"),
            "never Enter: {records:?}"
        );
        drop(client);
        assert_no_process_with(&flow_profile(&home));
    }
}

/// `probe_image_command` clicks in the page, so it only goes with `check_ui` and `probe_commands`.
#[test]
fn probe_image_command_without_the_slash_probe_is_a_validation_error() {
    let (home, mut client) = flow_session("mode=ok");
    for arguments in [
        json!({"probe_image_command": true}),
        json!({"check_ui": true, "probe_image_command": true}),
        json!({"check_ui": true, "probe_commands": false, "probe_image_command": true}),
    ] {
        let outcome = nanobanana_status(&mut client, arguments.clone());
        assert!(outcome.is_error(), "{arguments}");
        assert_eq!(
            outcome.text(),
            "nanobanana_status probe_image_command (validation): probe_image_command só vale com check_ui: true e probe_commands: true",
            "{arguments}"
        );
    }
    let plain = nanobanana_status(&mut client, json!({"probe_image_command": false}));
    assert!(!plain.is_error(), "{}", plain.text());
    assert!(!Path::new(&flow_profile(&home)).exists(), "no Chrome");
}

/// The file `name` of `agent.artifacts_dir`, 0600.
fn artifact(agent: &Value, name: &str) -> String {
    let path = Path::new(agent["artifacts_dir"].as_str().expect("artifacts_dir")).join(name);
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600,
        "{name}"
    );
    fs::read_to_string(path).unwrap()
}
