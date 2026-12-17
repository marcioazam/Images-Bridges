//! The opt-in `check_ui` probe of the chosen `/image` command (`nanobanana_status` with `probe_image_command`,
//! docs/2026-12-17-nanobanana-flow-agente-imagem.md, stage 2b): with the `/` popup of `probe_commands` still open,
//! one click on `/image` (the generation's finder), the prompt box read at about 0.3, 1.5 and 4 s with the
//! generation's detection, then Escape, the clear path and, when a command chip or pill is left, its own remove
//! control (else one Backspace in the empty editor). Never Enter, never text beyond that single `/`, never another
//! command, never a send.

use super::command::COMMAND;
use super::composer::{detect_script, remove_find, state_script, Commands, State};
use crate::browser::BrowserSession;
use crate::flow::selectors::{
    agent::{CLICK_WAIT, GONE_WAIT},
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

/// `agent.image_command` (`{clicked, states, took, cleared}`) and image_command.html (the box at the last read).
pub(in crate::flow) struct ImageProbe {
    pub clicked: bool,
    pub output: Value,
    pub html: String,
}

impl ImageProbe {
    /// The popup had no `/image`: nothing clicked, the `/` probe cleans up as usual.
    fn not_clicked() -> Self {
        Self {
            clicked: false,
            output: json!({"clicked": false, "states": [], "took": false, "cleared": true}),
            html: String::new(),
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
        let cleared = match self.clean_up_command(&before, chips).await {
            Ok(cleared) => cleared,
            Err(error) => {
                warn!(%error, "the /image probe could not clean up");
                false
            }
        };
        Ok(ImageProbe {
            clicked: true,
            output: json!({"clicked": true, "states": states, "took": took, "cleared": cleared}),
            html,
        })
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
        assert!(!skipped.clicked && skipped.html.is_empty());
        assert_eq!(
            skipped.output,
            json!({"clicked": false, "states": [], "took": false, "cleared": true})
        );
        assert_eq!(READS.map(|at| at.as_millis()), [300, 1500, 4000]);
        assert_eq!(
            read_json(Duration::from_millis(300), None),
            json!({"at_ms": 300, "box": false})
        );
    }
}
