use super::{
    locate::Located,
    selectors::{self, Element},
};
use crate::browser::BrowserSession;
use crate::telemetry::error::{ErrorKind, FlowError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::time::{sleep, Instant};

const CLEAR_ATTEMPTS: u32 = 3;
const SEND_CONFIRM_TIMEOUT: Duration = Duration::from_secs(8);
const TYPE_CONFIRM_TIMEOUT: Duration = Duration::from_secs(3);
const EDGE_CHARS: usize = 80;

#[derive(Debug, Deserialize)]
pub(super) struct ComposerState {
    present: bool,
    pub(super) text: String,
}

fn normalized(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// ProseMirror may reshape whitespace, so the check compares normalized edges and length; it
/// rejects an earlier draft left in front of the text and a doubled paste.
pub(super) fn composer_holds(actual: &str, expected: &str) -> bool {
    let actual = normalized(actual);
    let expected = normalized(expected);
    let (actual_len, expected_len) = (actual.chars().count(), expected.chars().count());
    if expected_len == 0
        || actual_len * 100 < expected_len * 97
        || actual_len * 100 > expected_len * 103
    {
        return false;
    }
    let head: String = expected.chars().take(EDGE_CHARS).collect();
    let tail: String = expected
        .chars()
        .skip(expected_len.saturating_sub(EDGE_CHARS))
        .collect();
    actual.starts_with(&head) && actual.ends_with(&tail)
}

impl BrowserSession {
    /// Waits for the composer (css, then the accessibility tree) up to `deadline`.
    pub async fn wait_for_composer(&self, deadline: Instant) -> Result<(), FlowError> {
        let wait = deadline.saturating_duration_since(Instant::now());
        self.locate_within(Element::Composer, wait)
            .await
            .map(|_| ())
    }

    pub(super) async fn composer_state(&self) -> Result<ComposerState, String> {
        serde_json::from_value(
            self.cdp()?
                .evaluate(&selectors::composer_state_script())
                .await?,
        )
        .map_err(|error| format!("Could not read the composer state: {error}"))
    }

    async fn press_backspace(&self) -> Result<(), String> {
        let cdp = self.cdp()?;
        for kind in ["keyDown", "keyUp"] {
            cdp.call(
                "Input.dispatchKeyEvent",
                json!({"type": kind, "key": "Backspace", "code": "Backspace", "windowsVirtualKeyCode": 8}),
            )
            .await?;
        }
        Ok(())
    }

    /// Focuses the composer in the page; when its css selectors miss, clicks the one found
    /// through the accessibility tree.
    pub(super) async fn focus_composer(&self) -> Result<(), String> {
        let cdp = self.cdp()?;
        if cdp.evaluate(&selectors::focus_composer_script()).await? == Value::Bool(true) {
            return Ok(());
        }
        match self.try_locate(Element::Composer, false).await? {
            Some(Located {
                point: Some((x, y)),
                ..
            }) => cdp.click_at(x, y).await,
            _ => {
                Err("elemento `composer` não encontrado: não consegui focar o composer".to_owned())
            }
        }
    }

    /// ChatGPT restores unsent drafts, so the composer is emptied and checked before typing.
    async fn clear_composer(&self) -> Result<(), String> {
        for _ in 0..CLEAR_ATTEMPTS {
            if self.composer_state().await?.text.trim().is_empty() {
                return Ok(());
            }
            self.focus_composer().await?;
            self.press_backspace().await?;
            sleep(Duration::from_millis(200)).await;
        }
        if self.composer_state().await?.text.trim().is_empty() {
            return Ok(());
        }
        Err("não consegui limpar um rascunho antigo do composer do ChatGPT".to_owned())
    }

    /// Types `text` and checks the composer holds exactly it (the spike once saw it doubled);
    /// on a mismatch the composer is cleared and typing retried, up to `CLEAR_ATTEMPTS`.
    async fn type_prompt(&self, text: &str) -> Result<(), String> {
        for _ in 0..CLEAR_ATTEMPTS {
            self.clear_composer().await?;
            self.focus_composer().await?;
            self.cdp()?
                .call("Input.insertText", json!({"text": text}))
                .await?;
            let landed = Instant::now() + TYPE_CONFIRM_TIMEOUT;
            loop {
                let state = self.composer_state().await?;
                if state.present && composer_holds(&state.text, text) {
                    return Ok(());
                }
                if Instant::now() >= landed {
                    break;
                }
                sleep(Duration::from_millis(200)).await;
            }
        }
        let _ = self.clear_composer().await;
        Err("o texto no composer do ChatGPT não confere com o prompt digitado".to_owned())
    }

    /// Types the prompt, sends it with a trusted click and waits for the composer to empty.
    /// Steps: type, send.
    pub async fn submit(&self, text: &str) -> Result<(), FlowError> {
        let steps = self.steps.clone();
        steps.run("type", self.type_prompt(text)).await?;
        steps.run("send", self.click_send_and_confirm()).await
    }

    async fn click_send_and_confirm(&self) -> Result<(), FlowError> {
        self.click_element(Element::Send, SEND_CONFIRM_TIMEOUT)
            .await?;
        let sent = Instant::now() + SEND_CONFIRM_TIMEOUT;
        while Instant::now() < sent {
            if self.composer_state().await?.text.trim().is_empty() {
                return Ok(());
            }
            sleep(Duration::from_millis(250)).await;
        }
        Err(FlowError::new(
            ErrorKind::ComposerStuck,
            "o ChatGPT não aceitou a mensagem: o composer ainda contém o texto",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::composer_holds;

    #[test]
    fn composer_check_accepts_reflowed_whitespace() {
        let typed = "Cabeçalho\n\n=== BLOCO ===\nlinha um\nlinha dois";
        assert!(composer_holds(
            "Cabeçalho\n=== BLOCO ===\n\nlinha um linha dois",
            typed
        ));
    }

    #[test]
    fn composer_check_rejects_drafts_doubling_and_truncation() {
        let typed = "texto de teste ".repeat(20);
        assert!(!composer_holds(&format!("rascunho antigo {typed}"), &typed));
        assert!(!composer_holds(&typed.repeat(2), &typed));
        assert!(!composer_holds(&typed[..typed.len() / 2], &typed));
        assert!(!composer_holds("", &typed));
        assert!(!composer_holds("x", ""));
    }

    #[test]
    fn composer_check_rejects_a_short_draft_around_a_long_pack() {
        let long: String = (0..300).map(|i| format!("linha {i} ")).collect();
        assert!(composer_holds(&long, &long));
        assert!(!composer_holds(&format!("oi {long}"), &long));
        assert!(!composer_holds(&format!("{long} rascunho"), &long));
    }
}
