//! The direct `/image` command of the agent composer (seen 2026-12-17: `div[role=listbox].direct-command-options`
//! with `button[role=option].direct-command-option` entries) and the prompt typed after it. `/` is typed, the
//! entry whose `.direct-command-option-command` is exactly `/image` is clicked (never Enter, never another
//! command), and both are verified before the send (`composer` detects where the command shows); any mismatch
//! fails with nothing sent, the prompt box's state in the message and composer.html saved before any cleanup.

use super::composer::{detect_script, snapshot_script, Commands};
use crate::browser::BrowserSession;
use crate::flow::selectors::{
    agent::{CLICK_WAIT, OPEN_WAIT},
    Find, Target,
};
use crate::telemetry::error::{ErrorKind, FlowError};
use serde_json::{json, Value};
use std::{path::Path, time::Duration};
use tokio::time::{sleep, Instant};

pub(super) const COMMAND: &str = "/image";
const TYPE_WAIT: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(200);
const LISTBOX: &str = "const list = [...document.querySelectorAll('.direct-command-options[role=listbox]')].find(visible) || null;\nconst command = (o) => norm((o.querySelector('.direct-command-option-command') || {}).textContent);";

fn option_find() -> Find<'static> {
    Find {
        name: "image_command",
        css: format!(
            "(() => {{ {LISTBOX}\nreturn list ? [...list.querySelectorAll('[role=option]')].find((o) => visible(o) && command(o) === {}) || null : null; }})()",
            Value::from(COMMAND)
        ),
        role: "option",
        names: &[],
        contains: false,
    }
}

pub(super) fn not_found(detail: &str) -> FlowError {
    FlowError::new(
        ErrorKind::ElementNotFound,
        format!("elemento `image_command` não encontrado no Flow ({detail}); nada foi enviado"),
    )
}

/// The editor text minus a leading `/image` (leading text or a chip inside it; a chip's text runs
/// into the prompt's in `innerText`, so no separator is required).
fn without_command(text: &str) -> &str {
    text.strip_prefix(COMMAND).map_or(text, str::trim_start)
}

fn normalized(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl BrowserSession {
    /// `/`, a bounded wait for the listbox, a click on `/image`, then the command shown with the listbox gone; returns
    /// the prompt box's snapshot from just before the click (the chip's later checks need it). On a failure the
    /// evidence is read first (`with_evidence`), then the popup is closed and the editor cleared (best effort).
    pub(super) async fn choose_image_command(
        &self,
        artifacts: Option<(&str, &Path)>,
    ) -> Result<Vec<String>, FlowError> {
        let error = match self.choose_inner().await {
            Ok(before) => return Ok(before),
            Err(error) => error,
        };
        let error = self.with_evidence(error, artifacts).await;
        let _ = self.press_escape().await;
        let _ = self.clear_composer().await;
        Err(error)
    }

    async fn choose_inner(&self) -> Result<Vec<String>, FlowError> {
        self.type_slash().await?;
        let listed = self
            .poll_until(&detect_script(None), OPEN_WAIT, |c: &Commands| c.open)
            .await?;
        if !listed.open {
            return Err(not_found("o `/` não abriu a lista de comandos"));
        }
        if !listed.commands.iter().any(|command| command == COMMAND) {
            return Err(not_found(&format!(
                "a lista de comandos não tem {COMMAND}; oferece: {}",
                listed.commands.join(", ")
            )));
        }
        let before = self.click_image_command().await?;
        let after = self
            .poll_until(&detect_script(Some(&before)), OPEN_WAIT, Commands::took)
            .await?;
        if !after.took() {
            return Err(not_found("o comando /image não ficou no compositor"));
        }
        Ok(before)
    }

    /// The prompt box's signatures just before the click, then one click on the `/image` option of the open
    /// listbox (the generation's finder; the probe uses it too).
    pub(super) async fn click_image_command(&self) -> Result<Vec<String>, FlowError> {
        let before: Vec<String> = self.flow_eval(&snapshot_script()).await?;
        self.flow_click(&option_find(), CLICK_WAIT).await?;
        Ok(before)
    }

    /// The prompt typed literally after the command (caret at the end); the editor must hold the whole
    /// prompt (whitespace normalized, after `/image`) and the reference chips must equal `references`. A
    /// failure carries the prompt box's evidence (`with_evidence`).
    pub(in crate::flow) async fn type_agent_prompt(
        &self,
        prompt: &str,
        references: usize,
        artifacts: Option<(&str, &Path)>,
    ) -> Result<(), FlowError> {
        match self.type_inner(prompt, references).await {
            Err(error) => Err(self.with_evidence(error, artifacts).await),
            typed => typed,
        }
    }

    async fn type_inner(&self, prompt: &str, references: usize) -> Result<(), FlowError> {
        self.flow_click(&Target::Composer.find(), CLICK_WAIT)
            .await?;
        self.key("End", "End", 35, 2).await?;
        self.cdp()?
            .call("Input.insertText", json!({"text": prompt}))
            .await?;
        let wanted = normalized(prompt);
        let started = Instant::now();
        loop {
            let state = self.grid_state().await?;
            let text = &state.composer_text;
            let typed = normalized(text) == wanted || normalized(without_command(text)) == wanted;
            if typed && state.chips == references {
                return Ok(());
            }
            if started.elapsed() >= TYPE_WAIT {
                return Err(if typed {
                    FlowError::new(
                        ErrorKind::AttachFailed,
                        format!(
                            "as referências no composer do Flow não conferem: {} de {references}; nada foi enviado",
                            state.chips
                        ),
                    )
                } else {
                    FlowError::new(
                        ErrorKind::ComposerStuck,
                        "o texto no composer do Flow não confere com o prompt digitado; nada foi enviado",
                    )
                });
            }
            sleep(POLL).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_is_matched_exactly_and_never_by_enter() {
        let option = option_find();
        assert_eq!((option.name, option.role), ("image_command", "option"));
        assert!(option.names.is_empty(), "css only");
        assert!(option.css.contains(r#"command(o) === "/image""#));
        let script = detect_script(None);
        assert!(script.contains(".direct-command-options[role=listbox]"));
        assert!(script.contains("!e.closest('[role=listbox]')"));
        for forbidden in [".click(", "dispatchEvent", "Enter"] {
            assert!(!script.contains(forbidden) && !option.css.contains(forbidden));
        }
    }

    #[test]
    fn the_prompt_is_compared_after_the_command_with_whitespace_normalized() {
        assert_eq!(without_command("/image um gato"), "um gato");
        assert_eq!(without_command("um gato"), "um gato");
        assert_eq!(without_command("/imageum gato"), "um gato");
        assert_eq!(without_command("/image"), "");
        assert_eq!(normalized(" um\u{a0} gato\n "), "um gato");
        let error = not_found("x");
        assert_eq!(error.kind, ErrorKind::ElementNotFound);
        assert_eq!(
            error.message,
            "elemento `image_command` não encontrado no Flow (x); nada foi enviado"
        );
    }
}
