//! Generation in the agent composer of the redesigned Flow (docs/2026-12-17-nanobanana-flow-agente-imagem.md):
//! agent mode is the agent settings button on screen with the legacy settings trigger missing or hidden. The prompt
//! goes literally behind the direct `/image` command (`command`, shown where `composer` detects it), whose options are
//! set through the legacy settings trigger it shows (stage 2c: model, ratio, count, resolution and reasoning come from
//! there, not from "Padrões de imagem"), and after the send a confirmation the agent asks for is never given
//! (`conversation`). "Mode" is read from the button's label without a click; "Padrões de imagem" (`panel`,
//! `defaults`) and "Confirmar antes de gerar" are only read by `check_ui`. `probe` is its opt-in read of the chosen
//! `/image` and of the settings it shows.

mod command;
mod composer;
mod conversation;
mod defaults;
mod panel;
mod probe;

pub use conversation::AgentReport;
pub(in crate::flow) use conversation::CONFIRM_ASKED;
pub(in crate::flow) use probe::ImageProbe;
pub use probe::SlashProbe;

use super::{
    options::FlowOptions,
    selectors::{
        agent::{button_script, Button, OPEN_WAIT},
        Target,
    },
    settings::SettingsState,
};
use crate::browser::BrowserSession;
use crate::telemetry::{
    error::{ErrorKind, FlowError},
    trace::StepRecorder,
};
use composer::{detect_script, Commands};
use std::{path::Path, time::Duration};
use tokio::time::{sleep, Instant};

const POLL: Duration = Duration::from_millis(200);

/// The agent button's mode label, read without a click; kept for the report after the send.
#[derive(Debug)]
pub(in crate::flow) struct Setup {
    mode: Option<String>,
}

/// The legacy trigger did not show beside the `/image` chip.
fn no_trigger() -> FlowError {
    FlowError::new(
        ErrorKind::ElementNotFound,
        "elemento `settings` não encontrado no Flow (o gatilho de configurações não apareceu ao lado do /image); nada foi enviado",
    )
}

impl BrowserSession {
    /// The agent settings button is on screen and the legacy settings trigger is not (css, no clicks).
    pub(in crate::flow) async fn agent_mode(&self) -> Result<bool, FlowError> {
        let legacy = self.flow_find(&Target::Settings.find(), false).await?;
        if legacy.is_some() {
            return Ok(false);
        }
        Ok(self
            .flow_find(&Target::AgentSettings.find(), false)
            .await?
            .is_some())
    }

    /// Stage 2c, before the baseline: the mode label (no click), the `/image` command (`command` step), then the
    /// options through the trigger the chip shows and the chip checked again (`settings` step). Every failure comes
    /// before the send; past the command it carries the prompt box's evidence.
    pub(in crate::flow) async fn direct_settings(
        &self,
        steps: &StepRecorder,
        options: &FlowOptions,
        artifacts: Option<(&str, &Path)>,
    ) -> Result<(SettingsState, Setup), FlowError> {
        let button = self.flow_eval::<Option<Button>>(&button_script()).await?;
        let setup = Setup {
            mode: button.and_then(|button| button.mode),
        };
        let before = steps
            .run("command", self.choose_image_command(artifacts))
            .await?;
        let set = async {
            if !self.direct_trigger().await? {
                return Err(self.with_evidence(no_trigger(), artifacts).await);
            }
            let settings = self.apply_settings(options, true).await?;
            let after: Commands = self.flow_eval(&detect_script(Some(&before))).await?;
            if !after.took() {
                let gone = command::not_found(
                    "o comando /image saiu do compositor ao ajustar as configurações",
                );
                return Err(self.with_evidence(gone, artifacts).await);
            }
            Ok(settings)
        };
        Ok((steps.run("settings", set).await?, setup))
    }

    /// The legacy settings trigger on screen, waited for up to `OPEN_WAIT` (it shows beside the chip).
    pub(super) async fn direct_trigger(&self) -> Result<bool, FlowError> {
        let started = Instant::now();
        loop {
            if self
                .flow_find(&Target::Settings.find(), false)
                .await?
                .is_some()
            {
                return Ok(true);
            }
            if started.elapsed() >= OPEN_WAIT {
                return Ok(false);
            }
            sleep(POLL).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_trigger_is_before_the_send_with_a_stable_prefix() {
        let error = no_trigger();
        assert_eq!(error.kind, ErrorKind::ElementNotFound);
        assert!(error
            .message
            .starts_with("elemento `settings` não encontrado no Flow ("));
        assert!(error.message.ends_with("); nada foi enviado"));
        let setup = Setup { mode: None };
        assert!(setup.mode.is_none());
    }
}
