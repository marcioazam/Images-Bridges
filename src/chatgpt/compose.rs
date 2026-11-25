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

/// What the page shows after the send was attempted.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Signals {
    pub composer_empty: bool,
    pub url_has_c: bool,
    pub stop_visible: bool,
    pub user_turn_grew: bool,
    pub send_disabled: bool,
    pub send_visible: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Confirmed;

pub(super) fn classify_submit(_signals: &Signals) -> Result<Confirmed, ErrorKind> {
    todo!("red commit")
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next {
    Confirmed,
    Wait,
    PressEnter,
    Fail(ErrorKind),
}

pub(super) fn next_action(_elapsed: Duration, _signals: &Signals, _enter_sent: bool) -> Next {
    todo!("red commit")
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
    use super::{classify_submit, composer_holds, next_action, Confirmed, Next, Signals};
    use crate::telemetry::error::ErrorKind;
    use std::time::Duration;

    fn secs(n: f64) -> Duration {
        Duration::from_secs_f64(n)
    }

    #[test]
    fn classify_submit_confirms_on_any_single_signal() {
        let cases = [
            Signals {
                composer_empty: true,
                ..Signals::default()
            },
            Signals {
                url_has_c: true,
                ..Signals::default()
            },
            Signals {
                stop_visible: true,
                ..Signals::default()
            },
            Signals {
                user_turn_grew: true,
                ..Signals::default()
            },
            // a late-clearing composer: URL and Stop already say it was sent
            Signals {
                url_has_c: true,
                stop_visible: true,
                send_visible: false,
                ..Signals::default()
            },
        ];
        for signals in cases {
            assert_eq!(classify_submit(&signals), Ok(Confirmed), "{signals:?}");
        }
    }

    #[test]
    fn classify_submit_names_the_failure_when_nothing_confirms() {
        let disabled = Signals {
            send_disabled: true,
            send_visible: true,
            ..Signals::default()
        };
        assert_eq!(classify_submit(&disabled), Err(ErrorKind::SendDisabled));
        let ignored = Signals {
            send_visible: true,
            ..Signals::default()
        };
        assert_eq!(classify_submit(&ignored), Err(ErrorKind::SendIgnored));
        let stuck = Signals::default();
        assert_eq!(classify_submit(&stuck), Err(ErrorKind::ComposerStuck));
    }

    #[test]
    fn enter_is_pressed_once_after_two_and_a_half_seconds_without_signals() {
        let none = Signals {
            send_visible: true,
            ..Signals::default()
        };
        assert_eq!(next_action(secs(1.0), &none, false), Next::Wait);
        assert_eq!(next_action(secs(2.5), &none, false), Next::PressEnter);
        assert_eq!(next_action(secs(3.0), &none, true), Next::Wait);
        assert_eq!(
            next_action(secs(20.0), &none, true),
            Next::Fail(ErrorKind::SendIgnored)
        );
    }

    #[test]
    fn never_resends_once_a_signal_appeared() {
        let late_clear = Signals {
            url_has_c: true,
            stop_visible: true,
            ..Signals::default()
        };
        for elapsed in [0.5, 2.5, 5.0, 19.0, 25.0] {
            assert_eq!(
                next_action(secs(elapsed), &late_clear, false),
                Next::Confirmed
            );
            assert_eq!(
                next_action(secs(elapsed), &late_clear, true),
                Next::Confirmed
            );
        }
    }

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
