//! `nanobanana_status` with `check_ui` against the fake Flow (Chrome + Xvfb): the read-only
//! map, the busy profile, the provider isolation from the ChatGPT lock and the agent composer of
//! the 2026-12-16 redesign (docs/2026-12-16-nanobanana-flow-redesenhado.md).

use crate::common::*;
use crate::{
    error_kind, flow_profile, flow_session, inputs_during, nanobanana, nanobanana_status, of_kind,
    sends_during, CALL_WAIT, TOOL,
};
use serde_json::{json, Value};
use serial_test::serial;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    thread,
    time::{Duration, Instant},
};

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn check_ui_maps_elements_and_current_options_without_sending() {
    let (home, mut client) = flow_session("mode=ok");
    let (outcome, sent) =
        sends_during(|| nanobanana_status(&mut client, json!({"check_ui": true})));
    assert!(!outcome.is_error(), "{:?}", outcome.result);
    assert!(sent.is_empty(), "check_ui sends nothing: {sent:?}");
    let structured = &outcome.result["structuredContent"];
    let ui = structured["ui"].as_object().expect("ui map");
    for element in [
        "composer",
        "send",
        "settings",
        "add_menu",
        "agent_toggle",
        "model_picker",
        "aspect_picker",
    ] {
        assert_eq!(ui[element], "css", "{element}: {ui:?}");
    }
    let options = &structured["options"];
    let models: Vec<&str> = options["models"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|model| model.as_str())
        .collect();
    assert_eq!(models.len(), 4, "{models:?}");
    for model in ["Nano Banana 3", "Nano Banana 2.1", "Nano Banana 2 Lite"] {
        assert!(models.contains(&model), "{model} in {models:?}");
    }
    assert!(models
        .iter()
        .any(|model| model.starts_with("Nano Banana Pro")));
    assert_eq!(options["aspect_ratios"].as_array().unwrap().len(), 14);
    assert_eq!(options["model"], "Nano Banana 3");
    assert_eq!(options["aspect_ratio"], "16:9");
    assert_eq!(options["credits"], "A geração vai usar 0 créditos");
    let labels: Vec<&str> = options["groups"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|group| group["label"].as_str())
        .collect();
    assert!(labels.contains(&"Quantidade de resultados"), "{labels:?}");
    assert_eq!(structured["configured"], true);
    // Without the agent composer the status is as before: no agent probe.
    assert_eq!(ui["agent_settings"], "missing", "{ui:?}");
    assert!(structured["agent"].is_null(), "{structured}");
    assert!(call_lines(home.path()).is_empty(), "check_ui is not a call");
    let again = nanobanana_status(&mut client, json!({}));
    assert_eq!(again.result["structuredContent"]["lock"], "free");
    assert_eq!(again.result["structuredContent"]["profile_exists"], true);
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn check_ui_on_a_signed_out_project_is_login_required() {
    let (_home, mut client) = flow_session("mode=logged_out");
    let outcome = nanobanana_status(&mut client, json!({"check_ui": true}));
    assert!(outcome.is_error());
    assert!(
        outcome
            .text()
            .contains("(login_required): login necessário"),
        "{}",
        outcome.text()
    );
}

/// A running generation holds only the Flow lock: `check_ui` is busy, ChatGPT stays free.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_running_generation_makes_check_ui_busy_and_leaves_chatgpt_free() {
    let (home, mut client) = flow_session("mode=ok&delay=90000");
    let id = client.begin(
        "tools/call",
        json!({"name": TOOL, "arguments": {"prompt": "um gato", "timeout_seconds": 300}}),
    );
    let end = Instant::now() + Duration::from_secs(60);
    while processes_with(&flow_profile(&home)).is_empty() {
        assert!(Instant::now() < end, "Chrome never started");
        thread::sleep(Duration::from_millis(100));
    }
    let busy = nanobanana_status(&mut client, json!({"check_ui": true}));
    assert!(busy.is_error());
    assert!(busy.text().contains("(busy): ocupado"), "{}", busy.text());
    let flow = nanobanana_status(&mut client, json!({}));
    assert_eq!(flow.result["structuredContent"]["lock"], "busy");
    let chatgpt = client.request(
        "tools/call",
        json!({"name": "bridge_status", "arguments": {}}),
        CALL_WAIT,
    );
    assert_eq!(chatgpt.result["structuredContent"]["lock"], "free");
    client.cancel(id);
    wait_for_outcome(home.path(), "cancelled", Duration::from_secs(10));
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

/// The control of `agent.controls` named `name`.
fn control<'a>(agent: &'a Value, name: &str) -> &'a Value {
    agent["controls"]
        .as_array()
        .expect("controls")
        .iter()
        .find(|control| control["name"] == name)
        .unwrap_or_else(|| panic!("control {name} in {agent}"))
}

/// Contents of `name` in `agent.artifacts_dir`, which is private (0700, files 0600).
fn artifact(agent: &Value, name: &str) -> String {
    let dir = Path::new(agent["artifacts_dir"].as_str().expect("artifacts_dir"));
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(dir), 0o700);
    assert_eq!(mode(&dir.join(name)), 0o600, "{name}");
    fs::read_to_string(dir.join(name)).unwrap()
}

/// The agent composer (`agent=1`): `settings` is missing, yet check_ui maps the page, reads
/// the agent settings dialog and its one menu, chooses nothing and closes both with Escape.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn check_ui_on_the_agent_composer_reads_the_agent_dialog_without_choosing() {
    let (home, mut client) = flow_session("mode=ok&agent=1");
    let ((outcome, sent), records) = inputs_during(|| {
        sends_during(|| nanobanana_status(&mut client, json!({"check_ui": true})))
    });
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert!(sent.is_empty(), "check_ui sends nothing: {sent:?}");
    let structured = &outcome.result["structuredContent"];
    let ui = structured["ui"].as_object().expect("ui map");
    assert_eq!(ui["settings"], "missing", "{ui:?}");
    assert_eq!(ui["agent_toggle"], "missing", "{ui:?}");
    assert_eq!(ui["agent_settings"], "css", "{ui:?}");
    assert_eq!(ui["composer"], "css", "{ui:?}");
    assert!(structured["options"].is_null(), "{structured}");
    let agent = &structured["agent"];
    assert_eq!(agent["mode"], "Padrão", "{agent}");
    assert_eq!(agent["label"], "Agent settings, Standard");
    assert_eq!(agent["dialog"], true);
    assert_eq!(agent["title"], "Configurações do agente");
    assert_eq!(control(agent, "Padrão")["role"], "radio");
    assert_eq!(control(agent, "Padrão")["checked"], "true");
    assert_eq!(control(agent, "Direto")["checked"], "false");
    assert_eq!(control(agent, "Reescrever o comando")["role"], "switch");
    assert_eq!(control(agent, "Reescrever o comando")["checked"], "false");
    assert_eq!(control(agent, "Modelo de imagem")["haspopup"], "menu");
    assert_eq!(control(agent, "Modelo de imagem")["tag"], "button");
    let menus = agent["menus"].as_array().expect("menus");
    assert_eq!(menus.len(), 1, "{menus:?}");
    assert_eq!(menus[0]["opener"], "Modelo de imagem");
    assert_eq!(
        menus[0]["entries"],
        json!([{"text": "Nano Banana 3", "checked": "true"}, {"text": "Nano Banana Pro", "checked": "false"}])
    );
    assert_eq!(agent["closed"], true, "the dialog closed with Escape");
    assert!(
        agent["commands"].is_null(),
        "no typing without probe_commands"
    );
    let html = artifact(agent, "agent_settings.html");
    assert!(html.contains("Configurações do agente") && html.contains("Nano Banana Pro"));
    // Read only: no item clicked (`window.__clicked` posts `agent_item`), only the two openers,
    // and one Escape each for the menu and the dialog.
    assert!(of_kind(&records, "agent_item").is_empty(), "{records:?}");
    let clicks: Vec<&Value> = of_kind(&records, "click")
        .iter()
        .map(|click| &click["target"])
        .collect();
    assert_eq!(
        clicks,
        [
            &json!("Agent settings, Standard"),
            &json!("Modelo de imagem")
        ]
    );
    assert_eq!(of_kind(&records, "key").len(), 2, "{records:?}");
    assert!(call_lines(home.path()).is_empty(), "check_ui is not a call");
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

/// `probe_commands: true` types one `/`, reads the suggestion popup, presses Escape and clears
/// the composer through the existing clear path; it never presses Enter, clicks an entry or sends.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn probe_commands_reads_the_slash_popup_and_leaves_the_editor_empty() {
    let (home, mut client) = flow_session("mode=ok&agent=1");
    let ((outcome, sent), records) = inputs_during(|| {
        sends_during(|| {
            nanobanana_status(
                &mut client,
                json!({"check_ui": true, "probe_commands": true}),
            )
        })
    });
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert!(sent.is_empty(), "the probe sends nothing: {sent:?}");
    let agent = &outcome.result["structuredContent"]["agent"];
    assert_eq!(agent["commands_popup"], "listbox", "{agent}");
    let commands = agent["commands"].as_array().expect("commands");
    assert_eq!(commands.len(), 3, "{commands:?}");
    assert_eq!(
        commands[0],
        json!({"text": "/imagem", "label": null, "role": "option", "secondary": "Gera uma imagem direto"})
    );
    assert_eq!(commands[2]["text"], "/editar");
    assert!(artifact(agent, "commands.html").contains("/video"));
    assert!(artifact(agent, "agent_settings.html").contains("Configurações do agente"));
    assert!(of_kind(&records, "agent_item").is_empty(), "{records:?}");
    let targets: Vec<&Value> = of_kind(&records, "click")
        .iter()
        .map(|click| &click["target"])
        .collect();
    assert!(
        targets.contains(&&json!("Apagar comando")),
        "cleared through the clear path: {targets:?}"
    );
    // The menu, the dialog and the popup: one Escape each.
    assert_eq!(of_kind(&records, "key").len(), 3, "{records:?}");
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

/// `probe_commands` types into the page, so it only goes with `check_ui: true`.
#[test]
fn probe_commands_without_check_ui_is_a_validation_error() {
    let (home, mut client) = flow_session("mode=ok");
    for arguments in [
        json!({"probe_commands": true}),
        json!({"check_ui": false, "probe_commands": true}),
    ] {
        let outcome = nanobanana_status(&mut client, arguments.clone());
        assert!(outcome.is_error(), "{arguments}");
        assert!(
            outcome
                .text()
                .starts_with("nanobanana_status probe_commands (validation): "),
            "{}",
            outcome.text()
        );
    }
    let plain = nanobanana_status(&mut client, json!({"probe_commands": false}));
    assert!(!plain.is_error(), "{}", plain.text());
    assert!(plain.result["structuredContent"]["agent"].is_null());
    assert!(!Path::new(&flow_profile(&home)).exists(), "no Chrome");
}

/// A generation on the agent composer still fails at `settings` (stage 1 changes no
/// generation), with the same kind and prefix plus a hint, and sends nothing.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn generation_on_the_agent_composer_fails_at_settings_with_a_hint() {
    let (home, mut client) = flow_session("mode=ok&agent=1");
    let (outcome, sent) = sends_during(|| nanobanana(&mut client, json!({"prompt": "um gato"})));
    assert_eq!(error_kind(&outcome), "element_not_found");
    let text = outcome.text();
    assert!(
        text.starts_with("elemento `settings` não encontrado no Flow"),
        "{text}"
    );
    assert!(
        text.contains("compositor do agente") && text.contains("nanobanana_status"),
        "{text}"
    );
    assert!(sent.is_empty(), "nothing sent: {sent:?}");
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}
