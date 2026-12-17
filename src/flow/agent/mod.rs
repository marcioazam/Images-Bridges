//! Generation in the agent composer of the redesigned Flow (docs/2026-12-17-nanobanana-flow-agente-imagem.md):
//! agent mode is the agent settings button on screen with the legacy settings trigger missing or hidden. The
//! image defaults are set in "Padrões de imagem" (`panel`, `defaults`) and checked on the row's caption, the
//! prompt goes literally behind the direct `/image` command (`command`, shown where `composer` detects it), and after
//! the send a confirmation the agent asks for is never given (`conversation`). "Confirmar antes de gerar" and "Mode"
//! are only read. `probe` is the opt-in `check_ui` read of the chosen `/image`.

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
        agent::{button_script, Button, CLICK_WAIT},
        Target,
    },
    settings::SettingsState,
};
use crate::browser::BrowserSession;
use crate::telemetry::error::{ErrorKind, FlowError};
use panel::{Applied, Panel};
use tracing::warn;

/// What the agent dialog showed and what the defaults set; kept for the report after the send.
#[derive(Debug)]
pub(in crate::flow) struct Setup {
    mode: Option<String>,
    confirm: Option<String>,
    applied: Applied,
    caption: String,
}

impl Setup {
    /// The legacy result's settings: the model label and ratio the caption showed, no credits line.
    pub fn settings(&self, options: &FlowOptions) -> SettingsState {
        SettingsState {
            open: false,
            trigger: self.caption.clone(),
            model: Some(options.model.label().to_owned()),
            aspect: Some(options.aspect_ratio.to_owned()),
            groups: vec![],
            credits: None,
        }
    }
}

/// Where the agent-mode setup stopped; every one comes before the send.
#[derive(Debug, Clone, Copy)]
enum Stop {
    NoDialog,
    NoRow,
    NoPanel,
    PanelStayed,
    DialogStayed,
}

impl Stop {
    fn error(self) -> FlowError {
        let (kind, message) = match self {
            Self::NoDialog => (ErrorKind::ElementNotFound, "elemento `agent_settings_dialog` não encontrado no Flow (o botão do agente não abriu o diálogo); nada foi enviado"),
            Self::NoRow => (ErrorKind::ElementNotFound, "elemento `image_defaults` não encontrado no Flow (o diálogo do agente não tem Padrões de imagem); nada foi enviado"),
            Self::NoPanel => (ErrorKind::ElementNotFound, "elemento `image_defaults_panel` não encontrado no Flow (a linha Padrões de imagem não abriu o painel); nada foi enviado"),
            Self::PanelStayed => (ErrorKind::Internal, "o painel Padrões de imagem não fechou (nem com Escape, nem com voltar); nada foi enviado"),
            Self::DialogStayed => (ErrorKind::Internal, "o diálogo de configurações do agente não fechou com Escape; nada foi enviado"),
        };
        FlowError::new(kind, message)
    }
}

/// The row's caption does not show what was set.
fn caption_mismatch(caption: &str, options: &FlowOptions) -> FlowError {
    FlowError::new(
        ErrorKind::Internal,
        format!(
            "o Flow não aceitou os padrões de imagem: a legenda mostra {caption:?}, pedido {}, {}, {} saídas; nada foi enviado",
            options.model.label(),
            options.aspect_ratio,
            options.count
        ),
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

    /// Opens the agent settings dialog, reads the confirm toggles, sets "Padrões de imagem", leaves it,
    /// closes the dialog and checks the row's caption shows the requested model, ratio and count. Every
    /// failure comes before the send.
    pub(in crate::flow) async fn apply_image_defaults(
        &self,
        options: &FlowOptions,
    ) -> Result<Setup, FlowError> {
        let button: Button = self
            .flow_eval::<Option<Button>>(&button_script())
            .await?
            .ok_or_else(|| Stop::NoDialog.error())?;
        let before = button.dialogs;
        let main = self.open_agent_dialog(before).await?;
        let applied = self.set_in_panel(before, options).await;
        let left = self.leave_image_defaults(before).await;
        let applied = applied?;
        if !left? {
            return Err(Stop::PanelStayed.error());
        }
        let caption = match self.image_panel(before).await? {
            Some(panel) if panel.row => panel.caption,
            // Escape closed the whole dialog: open it again to read the caption.
            _ => self.open_agent_dialog(before).await?.caption,
        }
        .unwrap_or_default();
        if !self.close_agent_dialog(before).await? {
            return Err(Stop::DialogStayed.error());
        }
        if !defaults::caption_holds(&caption, options) {
            return Err(caption_mismatch(&caption, options));
        }
        Ok(Setup {
            mode: button.mode,
            confirm: main.confirm(),
            applied,
            caption,
        })
    }

    /// Clicks the agent settings button and waits for its dialog's main view (the "Padrões de imagem" row).
    async fn open_agent_dialog(&self, before: usize) -> Result<Panel, FlowError> {
        self.flow_click(&Target::AgentSettings.find(), CLICK_WAIT)
            .await?;
        match self.main_view(before).await? {
            Some(panel) if panel.row => Ok(panel),
            Some(_) => Err(Stop::NoRow.error()),
            None => Err(Stop::NoDialog.error()),
        }
    }

    async fn set_in_panel(
        &self,
        before: usize,
        options: &FlowOptions,
    ) -> Result<Applied, FlowError> {
        if self.open_image_defaults(before).await?.is_none() {
            warn!("the Padrões de imagem row did not open its panel");
            return Err(Stop::NoPanel.error());
        }
        self.set_image_defaults(before, options).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::options::{validate, RawFlowOptions};

    #[test]
    fn every_stop_is_before_the_send_with_a_stable_prefix() {
        let stops = [
            (
                Stop::NoDialog,
                ErrorKind::ElementNotFound,
                "elemento `agent_settings_dialog` não encontrado no Flow",
            ),
            (
                Stop::NoRow,
                ErrorKind::ElementNotFound,
                "elemento `image_defaults` não encontrado no Flow",
            ),
            (
                Stop::NoPanel,
                ErrorKind::ElementNotFound,
                "elemento `image_defaults_panel` não encontrado no Flow",
            ),
            (
                Stop::PanelStayed,
                ErrorKind::Internal,
                "o painel Padrões de imagem não fechou",
            ),
            (
                Stop::DialogStayed,
                ErrorKind::Internal,
                "o diálogo de configurações do agente não fechou",
            ),
        ];
        for (stop, kind, prefix) in stops {
            let error = stop.error();
            assert_eq!(error.kind, kind, "{stop:?}");
            assert!(error.message.starts_with(prefix), "{}", error.message);
            assert!(
                error.message.ends_with("nada foi enviado"),
                "{}",
                error.message
            );
        }
    }

    #[test]
    fn the_caption_mismatch_names_what_was_asked_and_the_setup_reports_it() {
        let options = validate(
            &RawFlowOptions {
                aspect_ratio: Some("9:16".into()),
                count: Some(3),
                ..RawFlowOptions::default()
            },
            &[],
        )
        .unwrap();
        let error = caption_mismatch("🍌 Nano Banana 3, 16:9, 2 saídas", &options);
        assert_eq!(error.kind, ErrorKind::Internal);
        assert_eq!(
            error.message,
            "o Flow não aceitou os padrões de imagem: a legenda mostra \"🍌 Nano Banana 3, 16:9, 2 saídas\", pedido Nano Banana 3, 9:16, 3 saídas; nada foi enviado"
        );
        let setup = Setup {
            mode: Some("Padrão".into()),
            confirm: Some("Sempre".into()),
            applied: Applied::default(),
            caption: "cap".into(),
        };
        let settings = setup.settings(&options);
        assert_eq!(settings.trigger, "cap");
        assert_eq!(settings.model.as_deref(), Some("Nano Banana 3"));
        assert_eq!(settings.aspect.as_deref(), Some("9:16"));
        assert!(settings.credits.is_none() && !settings.open);
    }
}
