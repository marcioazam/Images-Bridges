//! The settings popover (Modo, modelo, proporção, resolução, raciocínio, quantidade): each
//! choice is clicked only when it differs and verified after, then the popover is closed.
//! `inspect` is the read-only map behind `nanobanana_status` with `check_ui`.

use super::{
    agent::SlashProbe,
    options::FlowOptions,
    selectors::{aspect_item, model_item, radio, Find, Target},
};
use crate::browser::BrowserSession;
use crate::telemetry::error::{ErrorKind, FlowError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{path::Path, time::Duration};
use tokio::time::{sleep, Instant};
use tracing::warn;

const STEP_WAIT: Duration = Duration::from_secs(10);
const VERIFY_WAIT: Duration = Duration::from_secs(4);
const POLL: Duration = Duration::from_millis(250);
const IMAGE_MODE: [&str; 2] = ["Imagem", "Image"];

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Toggle {
    pub text: String,
    pub checked: bool,
    pub disabled: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Group {
    pub label: Option<String>,
    pub options: Vec<Toggle>,
}

/// What the popover shows now; `open` = its controls are on screen.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct SettingsState {
    pub open: bool,
    pub trigger: String,
    pub model: Option<String>,
    pub aspect: Option<String>,
    pub groups: Vec<Group>,
    pub credits: Option<String>,
}

impl SettingsState {
    /// The radio with one of `labels`, in any group.
    fn toggle(&self, labels: &[&str]) -> Option<&Toggle> {
        self.groups
            .iter()
            .flat_map(|group| &group.options)
            .find(|toggle| labels.contains(&toggle.text.as_str()))
    }
}

const SETTINGS_STATE: &str = r#"const groups = [...document.querySelectorAll('flow-toggles')].filter(visible).map((g) => ({ label: g.getAttribute('aria-label'), options: [...g.querySelectorAll('button[role=radio]')].map((b) => ({ text: text(b), checked: b.getAttribute('aria-checked') === 'true', disabled: !!(b.disabled || b.getAttribute('aria-disabled') === 'true') })) }));
const model = firstVisible('button[aria-label="Selecionar família de modelos"], button[aria-label="Select model family"]') || overlay('button:not([role])').find((b) => /^\p{Extended_Pictographic}/u.test(text(b))) || null;
const aspect = firstVisible('button.aspect-ratio-menu-trigger, button[aria-label^="Proporção:"], button[aria-label^="Aspect ratio:"]');
const trigger = firstVisible('button.settings-trigger-button, button[aria-label="Gatilho de configurações"], button[aria-label="Settings trigger"]');
const cost = firstVisible('a.credit-cost-link');
const ratio = aspect ? (norm((aspect.getAttribute('aria-label') || '').split(':').slice(1).join(':')) || text(aspect).split(' ')[0] || null) : null;
return { open: groups.length > 0 || !!model, trigger: trigger ? label(trigger) : '', model: model ? label(model) : null, aspect: ratio, groups, credits: cost ? norm((cost.parentElement || cost).innerText) : null };"#;

const MENU_ITEMS: &str =
    "return overlay('[role=menuitem], [role=menuitemradio]').map((e) => label(e));";

fn not_applied(what: &str, wanted: &str, state: &SettingsState) -> FlowError {
    FlowError::new(
        ErrorKind::Internal,
        format!(
            "o Flow não aceitou {what} {wanted:?} (modelo {:?}, proporção {:?})",
            state.model, state.aspect
        ),
    )
}

impl BrowserSession {
    pub(super) async fn settings_state(&self) -> Result<SettingsState, String> {
        self.flow_eval(SETTINGS_STATE).await
    }

    /// Polls the state until `done` holds (or `VERIFY_WAIT` passes); returns the last one.
    async fn settings_until(
        &self,
        done: impl Fn(&SettingsState) -> bool,
    ) -> Result<(bool, SettingsState), String> {
        let started = Instant::now();
        loop {
            let state = self.settings_state().await?;
            if done(&state) || started.elapsed() >= VERIFY_WAIT {
                return Ok((done(&state), state));
            }
            sleep(POLL).await;
        }
    }

    pub(super) async fn open_settings(&self) -> Result<(), FlowError> {
        if self.settings_state().await?.open {
            return Ok(());
        }
        self.flow_click(&Target::Settings.find(), STEP_WAIT).await?;
        match self.settings_until(|state| state.open).await? {
            (true, _) => Ok(()),
            (false, _) => Err(FlowError::new(
                ErrorKind::ElementNotFound,
                "elemento `settings_popover` não encontrado no Flow (o gatilho não abriu as configurações)",
            )),
        }
    }

    /// The trigger toggles the popover (Escape does not close it). Best effort.
    pub(super) async fn close_settings(&self) {
        if !self.settings_state().await.is_ok_and(|state| state.open) {
            return;
        }
        if self
            .flow_click(&Target::Settings.find(), Duration::from_secs(2))
            .await
            .is_ok()
        {
            let _ = self.settings_until(|state| !state.open).await;
        }
    }

    /// Clicks the radio with `labels` unless it is already checked, then verifies it.
    async fn ensure_radio(&self, find: &Find<'_>, labels: &[&str]) -> Result<(), FlowError> {
        self.open_settings().await?;
        let state = self.settings_state().await?;
        if state.toggle(labels).is_some_and(|toggle| toggle.checked) {
            return Ok(());
        }
        self.flow_click(find, STEP_WAIT).await?;
        let checked = |state: &SettingsState| state.toggle(labels).is_some_and(|t| t.checked);
        match self.settings_until(checked).await? {
            (true, _) => Ok(()),
            (false, state) => Err(not_applied(find.name, labels[0], &state)),
        }
    }

    async fn ensure_model(&self, label: &str) -> Result<(), FlowError> {
        self.open_settings().await?;
        let is_model = |state: &SettingsState| {
            state
                .model
                .as_deref()
                .is_some_and(|model| model.eq_ignore_ascii_case(label))
        };
        if is_model(&self.settings_state().await?) {
            return Ok(());
        }
        self.flow_click(&Target::ModelPicker.find(), STEP_WAIT)
            .await?;
        self.flow_click(&model_item(&[label]), STEP_WAIT).await?;
        self.open_settings().await?;
        match self.settings_until(is_model).await? {
            (true, _) => Ok(()),
            (false, state) => Err(not_applied("o modelo", label, &state)),
        }
    }

    async fn ensure_aspect(&self, ratio: &str) -> Result<(), FlowError> {
        self.open_settings().await?;
        let is_ratio = |state: &SettingsState| state.aspect.as_deref() == Some(ratio);
        if is_ratio(&self.settings_state().await?) {
            return Ok(());
        }
        self.flow_click(&Target::AspectPicker.find(), STEP_WAIT)
            .await?;
        self.flow_click(&aspect_item(&[ratio]), STEP_WAIT).await?;
        self.open_settings().await?;
        match self.settings_until(is_ratio).await? {
            (true, _) => Ok(()),
            (false, state) => Err(not_applied("a proporção", ratio, &state)),
        }
    }

    /// Mode Imagem, model, ratio, resolution, reasoning and count, in the order the popover
    /// needs (the model decides which groups exist). Always closes the popover. `direct`: the popover of
    /// the `/image` chip, whose Modo radio is skipped when absent (the chip already fixes image mode).
    pub(super) async fn apply_settings(
        &self,
        options: &FlowOptions,
        direct: bool,
    ) -> Result<SettingsState, FlowError> {
        let applied = self.apply_inner(options, direct).await;
        self.close_settings().await;
        applied
    }

    async fn apply_inner(
        &self,
        options: &FlowOptions,
        direct: bool,
    ) -> Result<SettingsState, FlowError> {
        let no_mode = direct && {
            self.open_settings().await?;
            self.settings_state().await?.toggle(&IMAGE_MODE).is_none()
        };
        if !no_mode {
            self.ensure_radio(&radio("mode_image", &IMAGE_MODE), &IMAGE_MODE)
                .await?;
        }
        self.ensure_model(options.model.label()).await?;
        self.ensure_aspect(options.aspect_ratio).await?;
        if let Some(resolution) = options.resolution {
            self.ensure_radio(&radio("resolution", &[resolution]), &[resolution])
                .await?;
        }
        if let Some(reasoning) = options.reasoning {
            let labels = reasoning.labels();
            self.ensure_radio(&radio("reasoning", labels), labels)
                .await?;
        }
        let count = format!("x{}", options.count);
        self.ensure_radio(&radio("count", &[count.as_str()]), &[count.as_str()])
            .await?;
        Ok(self.settings_state().await?)
    }

    /// Escape closes Material menus (not the popover).
    pub(super) async fn press_escape(&self) -> Result<(), String> {
        let cdp = self.cdp()?;
        for kind in ["keyDown", "keyUp"] {
            cdp.call(
                "Input.dispatchKeyEvent",
                json!({"type": kind, "key": "Escape", "code": "Escape", "windowsVirtualKeyCode": 27}),
            )
            .await?;
        }
        Ok(())
    }

    /// Entries of the menu `opener` opens, then Escape.
    async fn menu_entries(&self, opener: Target) -> Result<Vec<String>, FlowError> {
        self.open_settings().await?;
        self.flow_click(&opener.find(), STEP_WAIT).await?;
        sleep(Duration::from_millis(600)).await;
        let entries: Vec<String> = self.flow_eval(MENU_ITEMS).await?;
        self.press_escape().await?;
        sleep(Duration::from_millis(300)).await;
        Ok(entries)
    }

    /// With the popover open: the model and ratio menus' entries (opened, read, Escape), its groups,
    /// credits and trigger. Selects nothing; leaves the popover open.
    pub(super) async fn read_settings(&self) -> Result<Value, FlowError> {
        let models = self.menu_entries(Target::ModelPicker).await?;
        let ratios = self.menu_entries(Target::AspectPicker).await?;
        let state = self.settings_state().await?;
        Ok(json!({
            "model": state.model, "models": models,
            "aspect_ratio": state.aspect, "aspect_ratios": ratios,
            "groups": state.groups, "credits": state.credits, "trigger": state.trigger,
        }))
    }

    /// Read-only map: strategy per element and the live options. Opens the popover and its
    /// two menus to read them; with the agent composer, `agent` is its probe (`probe_agent`) and,
    /// without the trigger, `options` come from its "Padrões de imagem" (null when unmappable).
    /// Selects nothing and sends nothing; types only the `/` of `probe_commands`, then erases it
    /// (with `probe_image_command`, clicks `/image` from its popup and cleans up).
    pub async fn inspect_flow(
        &self,
        probe: SlashProbe,
        state_dir: Option<&Path>,
    ) -> Result<Value, FlowError> {
        // First, before any popover covers the grid: read only, no scroll, no click.
        let grid = self.grid_report().await;
        let mut elements = Map::new();
        let mut note = async |target: Target| -> Result<bool, FlowError> {
            let find = target.find();
            let strategy = self.flow_find(&find, true).await?;
            let found = strategy.is_some();
            let strategy = strategy.map_or("missing", |(strategy, _)| strategy.as_str());
            elements.insert(find.name.to_owned(), json!(strategy));
            Ok(found)
        };
        let mut found = Vec::new();
        for target in [
            Target::Composer,
            Target::Send,
            Target::Settings,
            Target::AddMenu,
            Target::Agent,
            Target::AgentSettings,
        ] {
            if note(target).await? {
                found.push(target);
            }
        }
        let read = async {
            if !found.contains(&Target::Settings) {
                return Ok(Value::Null);
            }
            self.open_settings().await?;
            note(Target::ModelPicker).await?;
            note(Target::AspectPicker).await?;
            self.read_settings().await
        };
        let options = read.await;
        self.close_settings().await;
        let mut options = options?;
        let mut agent = Value::Null;
        if found.contains(&Target::AgentSettings) {
            let (probe, mapped) = self.probe_agent(probe, state_dir).await?;
            agent = probe;
            // Agent mode (no settings trigger): the live options come from "Padrões de imagem".
            if !found.contains(&Target::Settings) {
                if mapped.is_null() {
                    warn!("the image defaults could not be mapped to options");
                }
                options = mapped;
            }
        }
        Ok(json!({"elements": elements, "options": options, "agent": agent, "grid": grid}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(groups: Vec<Group>) -> SettingsState {
        SettingsState {
            open: true,
            trigger: "Nano Banana 3 x2".into(),
            model: Some("Nano Banana 3".into()),
            aspect: Some("16:9".into()),
            groups,
            credits: None,
        }
    }

    fn toggle(text: &str, checked: bool) -> Toggle {
        Toggle {
            text: text.into(),
            checked,
            disabled: false,
        }
    }

    #[test]
    fn toggles_are_found_by_label_in_any_group() {
        let state = state(vec![
            Group {
                label: Some("Modo".into()),
                options: vec![toggle("Imagem", true), toggle("Vídeo", false)],
            },
            Group {
                label: Some("Nível de raciocínio".into()),
                options: vec![toggle("Baixo", false), toggle("Alto", true)],
            },
        ]);
        assert!(state.toggle(&IMAGE_MODE).unwrap().checked);
        assert!(state.toggle(&["High", "Alto"]).unwrap().checked);
        assert!(!state.toggle(&["Baixo"]).unwrap().checked);
        assert!(state.toggle(&["x4"]).is_none());
    }

    #[test]
    fn the_state_parses_from_the_page_json() {
        let parsed: SettingsState = serde_json::from_value(json!({
            "open": true, "trigger": "Nano Banana 3 x2", "model": "Nano Banana 3",
            "aspect": "16:9", "credits": "A geração vai usar 0 créditos",
            "groups": [{"label": "Quantidade de resultados", "options": [
                {"text": "x1", "checked": false, "disabled": false},
                {"text": "x2", "checked": true, "disabled": false}]}]
        }))
        .unwrap();
        assert_eq!(parsed.toggle(&["x2"]), Some(&toggle("x2", true)));
        let error = not_applied("a proporção", "4:3", &parsed);
        assert_eq!(error.kind, ErrorKind::Internal);
        assert!(error.message.contains("\"4:3\""), "{}", error.message);
    }
}
