//! The opt-in `check_ui` probe of the chosen `/image` command (`nanobanana_status` with `probe_image_command`,
//! docs/2026-12-17-nanobanana-flow-agente-imagem.md, stage 2b): with the `/` popup of `probe_commands` still open,
//! one click on `/image` (the generation's finder), the prompt box read at about 0.3, 1.5 and 4 s with the
//! generation's detection; once it took (stage 2c), the settings trigger it shows: its caption, one click to open
//! its popover, the legacy `check_ui` read (menus opened and read, nothing selected) and its HTML, then the legacy
//! close and its check; then Escape, the clear path and, when a command chip is left, its own remove control (else
//! one Backspace in the empty editor), and whether the trigger hid again. Never Enter, never text beyond that single
//! `/`, never another command, never a send.

use super::command::COMMAND;
use super::composer::{detect_script, remove_find, state_script, Commands, State};
use crate::browser::BrowserSession;
use crate::flow::selectors::{
    agent::{CLICK_WAIT, GONE_WAIT, HTML_MAX},
    Target,
};
use crate::telemetry::error::FlowError;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::time::{sleep_until, Instant};
use tracing::warn;

/// When the prompt box is read after the click.
const READS: [Duration; 3] = [
    Duration::from_millis(300),
    Duration::from_millis(1500),
    Duration::from_millis(4000),
];

/// What `check_ui` types into the agent editor: nothing, one `/` read and erased (`probe_commands`), or that same
/// `/` plus one click on `/image`, read and cleaned up (`probe_image_command`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlashProbe {
    Off,
    Commands,
    ImageCommand,
}

impl SlashProbe {
    /// From the tool's inputs (validated: the image probe only goes with the commands probe).
    pub fn of(commands: bool, image_command: bool) -> Self {
        match (commands, image_command) {
            (_, true) => Self::ImageCommand,
            (true, false) => Self::Commands,
            (false, false) => Self::Off,
        }
    }
}

/// The settings trigger's caption (its label with the icon ligature, as the page shows it); null when hidden.
const TRIGGER_CAPTION: &str = r#"const t = firstVisible('button.settings-trigger-button, button[aria-label="Gatilho de configurações"], button[aria-label="Settings trigger"]');
return t ? norm((t.querySelector('.mdc-button__label') || t).textContent) : null;"#;

/// The open settings popover's HTML (its overlay pane), URLs removed; empty when none shows.
fn popover_script() -> String {
    format!(
        r#"const anchor = firstVisible('flow-toggles') || firstVisible('button[aria-label="Selecionar família de modelos"], button[aria-label="Select model family"], button.aspect-ratio-menu-trigger');
const pane = anchor ? (anchor.closest('.cdk-overlay-pane, [role=dialog]') || anchor.parentElement) : null;
return pane ? pane.outerHTML.replace(/\bhttps?:\/\/[^\s"'<>]+/gi, '').slice(0, {HTML_MAX}) : '';"#
    )
}

/// `agent.image_command` (`{clicked, states, took, settings, cleared, trigger_hidden_after}`), image_command.html
/// (the box at the last read) and direct_settings.html (the popover the chip's trigger opened).
pub(in crate::flow) struct ImageProbe {
    pub clicked: bool,
    pub output: Value,
    pub html: String,
    pub settings_html: String,
}

impl ImageProbe {
    /// The popup had no `/image`: nothing clicked, the `/` probe cleans up as usual.
    fn not_clicked() -> Self {
        Self {
            clicked: false,
            output: json!({"clicked": false, "states": [], "took": false, "cleared": true}),
            html: String::new(),
            settings_html: String::new(),
        }
    }
}

/// One read: `at_ms` after the click, the detection and what the box shows (its HTML apart); null without a box.
fn read_json(at: Duration, state: Option<&State>) -> Value {
    let Some(state) = state else {
        return json!({"at_ms": at.as_millis(), "box": false});
    };
    let found = &state.commands;
    json!({
        "at_ms": at.as_millis(), "box": true, "open": found.open, "took": found.took(),
        "chip": found.chip, "lead": found.lead, "new_item": found.new_item,
        "editor_text": state.editor_text, "editor_html": state.editor_html, "leading": state.leading,
        "placeholder": state.placeholder, "outside": state.outside, "send_disabled": state.send_disabled,
        "images": state.images,
    })
}

impl BrowserSession {
    /// With the `/` popup open: one click on `/image`, three reads, the cleanup and its check.
    pub(in crate::flow) async fn probe_image_command(&self) -> Result<ImageProbe, FlowError> {
        let listed: Commands = self.flow_eval(&detect_script(None)).await?;
        if !listed.open || !listed.commands.iter().any(|command| command == COMMAND) {
            warn!("no /image in the `/` popup: nothing clicked");
            return Ok(ImageProbe::not_clicked());
        }
        let chips = self.grid_state().await?.chips;
        let before = self.click_image_command().await?;
        let clicked = Instant::now();
        let script = state_script(Some(&before));
        let mut states = Vec::new();
        let mut took = false;
        let mut last = None;
        for at in READS {
            sleep_until(clicked + at).await;
            let state: Option<State> = self.flow_eval(&script).await?;
            took |= state.as_ref().is_some_and(|state| state.commands.took());
            states.push(read_json(at, state.as_ref()));
            last = state;
        }
        let html = last.map(|state| state.html).unwrap_or_default();
        let (settings, settings_html) = if took {
            let (settings, html) = self.probe_direct_settings().await?;
            (Some(settings), html)
        } else {
            (None, String::new())
        };
        let cleared = match self.clean_up_command(&before, chips).await {
            Ok(cleared) => cleared,
            Err(error) => {
                warn!(%error, "the /image probe could not clean up");
                false
            }
        };
        let hidden = self
            .flow_find(&Target::Settings.find(), false)
            .await?
            .is_none();
        Ok(ImageProbe {
            clicked: true,
            output: json!({
                "clicked": true, "states": states, "took": took, "settings": settings,
                "cleared": cleared, "trigger_hidden_after": hidden,
            }),
            html,
            settings_html,
        })
    }

    /// With the chip on: `{caption, opened, options, closed}` of the trigger it shows (a missing trigger: nothing
    /// opened, `closed` true) and the popover's HTML. One navigation click opens it; nothing is selected.
    async fn probe_direct_settings(&self) -> Result<(Value, String), FlowError> {
        if !self.direct_trigger().await? {
            warn!("no settings trigger beside the /image chip");
            let none = json!({"caption": null, "opened": false, "options": null, "closed": true});
            return Ok((none, String::new()));
        }
        let caption: Option<String> = self.flow_eval(TRIGGER_CAPTION).await?;
        let opened = self.open_settings().await.is_ok();
        let options = if opened {
            self.read_settings().await?
        } else {
            Value::Null
        };
        let html: String = self.flow_eval(&popover_script()).await?;
        self.close_settings().await;
        let closed = !self.settings_state().await?.open;
        if !closed {
            warn!("the /image settings popover stayed open");
        }
        let settings =
            json!({"caption": caption, "opened": opened, "options": options, "closed": closed});
        Ok((settings, html))
    }

    /// Escape, the clear path (one Backspace instead when reference chips are attached), then the chip or pill
    /// still shown removed by its own control, else by one Backspace in the empty editor. `true` when the editor is
    /// empty, no command shows and the send button is disabled again.
    async fn clean_up_command(&self, before: &[String], chips: usize) -> Result<bool, FlowError> {
        self.press_escape().await?;
        if chips == 0 {
            self.clear_composer().await?;
        }
        let script = state_script(Some(before));
        let left: Option<State> = self.flow_eval(&script).await?;
        if left.as_ref().is_some_and(|state| state.commands.shows()) {
            let remove = remove_find(before);
            if self.flow_find(&remove, false).await?.is_some() {
                self.flow_click(&remove, CLICK_WAIT).await?;
            } else {
                warn!("the command left in the composer has no remove control: one Backspace");
                self.flow_click(&Target::Composer.find(), CLICK_WAIT)
                    .await?;
                self.key("Backspace", "Backspace", 8, 0).await?;
            }
        }
        let done = |state: &Option<State>| state.as_ref().is_some_and(State::cleared);
        Ok(done(&self.poll_until(&script, GONE_WAIT, done).await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probe_kind_follows_the_inputs() {
        assert_eq!(SlashProbe::of(false, false), SlashProbe::Off);
        assert_eq!(SlashProbe::of(true, false), SlashProbe::Commands);
        assert_eq!(SlashProbe::of(true, true), SlashProbe::ImageCommand);
        let skipped = ImageProbe::not_clicked();
        assert!(!skipped.clicked && skipped.html.is_empty() && skipped.settings_html.is_empty());
        assert_eq!(
            skipped.output,
            json!({"clicked": false, "states": [], "took": false, "cleared": true})
        );
        assert_eq!(READS.map(|at| at.as_millis()), [300, 1500, 4000]);
        assert_eq!(
            read_json(Duration::from_millis(300), None),
            json!({"at_ms": 300, "box": false})
        );
        let popover = popover_script();
        assert!(popover.contains(".closest('.cdk-overlay-pane, [role=dialog]')"));
        assert!(popover.contains(r#"replace(/\bhttps?:\/\/[^\s"'<>]+/gi, '')"#));
        for script in [popover.as_str(), TRIGGER_CAPTION] {
            for forbidden in [".click(", "dispatchEvent", ".focus("] {
                assert!(!script.contains(forbidden), "{forbidden}");
            }
        }
    }
}
