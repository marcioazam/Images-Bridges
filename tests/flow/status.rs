//! `nanobanana_status` with `check_ui` against the fake Flow (Chrome + Xvfb): the read-only
//! map, the busy profile, the provider isolation from the ChatGPT lock and the agent composer of
//! the 2026-12-16 redesign (docs/2026-12-16-nanobanana-flow-redesenhado.md).

use crate::common::*;
use crate::{
    flow_profile, flow_session, inputs_during, nanobanana_status, of_kind, sends_during, CALL_WAIT,
    TOOL,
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

/// The agent composer (`agent=1`, real dialog markup of 2026-12-17): `settings` is missing, yet check_ui maps the
/// page, reads the agent settings dialog (confirm toggles, defaults rows, Mode), chooses nothing and closes it.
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
    let agent = &structured["agent"];
    assert_eq!(agent["mode"], "Padrão", "{agent}");
    assert_eq!(agent["label"], "Agent settings, Standard");
    assert_eq!(agent["dialog"], true);
    assert_eq!(agent["title"], "Configurações do agente");
    assert_eq!(
        agent["headings"],
        json!(["Confirmar antes de gerar", "Padrões", "Mode"])
    );
    assert_eq!(control(agent, "Sempre")["role"], "radio");
    assert_eq!(control(agent, "Sempre")["checked"], "true");
    assert_eq!(control(agent, "Nunca")["checked"], "false");
    assert_eq!(control(agent, "Nunca")["tag"], "button");
    assert!(
        agent["menus"].as_array().expect("menus").is_empty(),
        "the real dialog has no menu opener: {agent}"
    );
    assert_eq!(agent["closed"], true, "the dialog closed with Escape");
    assert!(
        agent["commands"].is_null(),
        "no typing without probe_commands"
    );
    let html = artifact(agent, "agent_settings.html");
    assert!(html.contains("Confirmar antes de gerar") && html.contains("Deep thinking"));
    // Read only: no forbidden click (confirm toggles, Mode) and no choice.
    assert!(of_kind(&records, "forbidden").is_empty(), "{records:?}");
    assert!(of_kind(&records, "choice").is_empty(), "{records:?}");
    assert!(call_lines(home.path()).is_empty(), "check_ui is not a call");
    drop(client);
    assert_no_process_with(&flow_profile(&home));
}

/// The group of `agent.image_defaults.groups` for `dimension`.
fn group<'a>(defaults: &'a Value, dimension: &str) -> &'a Value {
    defaults["groups"]
        .as_array()
        .expect("groups")
        .iter()
        .find(|group| group["dimension"] == dimension)
        .unwrap_or_else(|| panic!("group {dimension} in {defaults}"))
}

/// Stage 2: check_ui opens "Padrões de imagem" (a navigation click), reads its controls, its menu and its radio
/// groups, maps them to `options`, leaves with Escape and closes the dialog; it never selects anything. The fixture
/// copies the real sub-panel (check_ui, 2026-12-17T03:12Z): a separate "Configurações" dialog whose first heading is
/// its title, the Modelo radio group, the Proporção menu of 14, x1–x4, 1k/2k and Baixo/Médio/Alto.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn check_ui_reads_the_image_defaults_sub_panel_without_choosing() {
    let (_home, mut client) = flow_session("mode=ok&agent=1");
    let ((outcome, sent), records) = inputs_during(|| {
        sends_during(|| nanobanana_status(&mut client, json!({"check_ui": true})))
    });
    assert!(!outcome.is_error(), "{}", outcome.text());
    assert!(sent.is_empty(), "check_ui sends nothing: {sent:?}");
    let structured = &outcome.result["structuredContent"];
    let agent = &structured["agent"];
    let defaults = &agent["image_defaults"];
    assert_eq!(defaults["title"], "Configurações", "{defaults}");
    assert_eq!(defaults["caption"], "🍌 Nano Banana 3, 16:9, 2 saídas");
    assert_eq!(defaults["left"], true, "{defaults}");
    let names: Vec<&str> = defaults["controls"]
        .as_array()
        .expect("controls")
        .iter()
        .filter_map(|control| control["name"].as_str())
        .collect();
    for name in ["Voltar", "Proporção: 16:9", "x1", "x4", "2k", "Médio"] {
        assert!(names.contains(&name), "{name} in {names:?}");
    }
    let model = group(defaults, "model");
    assert_eq!(model["kind"], "radiogroup");
    assert_eq!(model["label"], "Modelo");
    assert_eq!(model["entries"].as_array().unwrap().len(), 4, "{model}");
    assert!(model["entries"]
        .as_array()
        .unwrap()
        .contains(&json!({"text": "Nano Banana 3", "checked": true, "disabled": false})));
    let ratio = group(defaults, "aspect_ratio");
    assert_eq!(ratio["kind"], "menu");
    assert_eq!(ratio["label"], "Proporção: 16:9");
    assert_eq!(ratio["entries"].as_array().unwrap().len(), 14, "{ratio}");
    assert!(ratio["entries"]
        .as_array()
        .unwrap()
        .contains(&json!({"text": "16:9 Widescreen", "checked": true, "disabled": false})));
    let count = group(defaults, "count");
    assert_eq!(count["kind"], "radiogroup");
    assert_eq!(
        count["entries"][1],
        json!({"text": "x2", "checked": true, "disabled": false})
    );
    assert_eq!(group(defaults, "resolution")["kind"], "radiogroup");
    assert_eq!(
        group(defaults, "reasoning")["entries"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let options = &structured["options"];
    assert_eq!(options["model"], "Nano Banana 3", "{options}");
    assert_eq!(options["models"].as_array().unwrap().len(), 4);
    assert_eq!(options["aspect_ratio"], "16:9");
    assert_eq!(options["aspect_ratios"].as_array().unwrap().len(), 14);
    assert_eq!(options["counts"], json!(["x1", "x2", "x3", "x4"]));
    assert_eq!(options["resolutions"], json!(["1k", "2k"]));
    assert_eq!(
        options["reasoning_levels"],
        json!(["Baixo", "Médio", "Alto"])
    );
    assert_eq!(options["trigger"], "🍌 Nano Banana 3, 16:9, 2 saídas");
    assert_eq!(agent["closed"], true);
    let html = artifact(agent, "image_defaults.html");
    assert!(html.contains("Padrões de imagem") && html.contains("Widescreen"));
    // The row, then the one menu; never an entry, a radio, a tab, a confirm toggle or Mode.
    assert!(of_kind(&records, "forbidden").is_empty(), "{records:?}");
    assert!(of_kind(&records, "choice").is_empty(), "{records:?}");
    let clicks: Vec<String> = of_kind(&records, "click")
        .iter()
        .map(|click| click["target"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(clicks.len(), 3, "{clicks:?}");
    assert_eq!(clicks[0], "Agent settings, Standard");
    assert!(clicks[1].contains("Padrões de imagem"), "{clicks:?}");
    assert_eq!(clicks[2], "Proporção: 16:9");
    // The menu, the "Configurações" dialog, the agent dialog: one Escape each.
    assert_eq!(of_kind(&records, "key").len(), 3, "{records:?}");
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
        json!({"text": "/imageGenerate an image directly", "label": null, "role": "option", "secondary": null})
    );
    assert_eq!(
        commands[2]["text"],
        "/animateAnimate from start & end frames"
    );
    assert!(artifact(agent, "commands.html").contains("/video"));
    assert!(artifact(agent, "agent_settings.html").contains("Configurações do agente"));
    assert!(of_kind(&records, "forbidden").is_empty(), "{records:?}");
    assert!(of_kind(&records, "choice").is_empty(), "{records:?}");
    let targets: Vec<&Value> = of_kind(&records, "click")
        .iter()
        .map(|click| &click["target"])
        .collect();
    assert!(
        targets.contains(&&json!("Apagar comando")),
        "cleared through the clear path: {targets:?}"
    );
    // The Proporção menu, the "Configurações" dialog, the agent dialog and the popup: one Escape each.
    assert_eq!(of_kind(&records, "key").len(), 4, "{records:?}");
    assert!(
        agent["image_command"].is_null(),
        "no /image without probe_image_command"
    );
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
