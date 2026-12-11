use super::{
    locate::Located,
    selectors::{self, Element, Strategy},
};
use crate::browser::BrowserSession;
use crate::telemetry::error::{ErrorKind, FlowError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::time::{sleep, Instant};
use tracing::warn;

const CLEAR_ATTEMPTS: u32 = 3;
const CTRL: u32 = 2;
/// How long the Send button gets to become enabled before the click.
const SEND_ENABLE_WAIT: Duration = Duration::from_secs(5);
/// The composer grows while typing and moves Send; the click waits for two equal readings.
const SEND_STABLE_GAP: Duration = Duration::from_millis(150);
const SEND_STABLE_WAIT: Duration = Duration::from_secs(3);
/// Without any sign of a send this long after the click, Enter is pressed (once).
const ENTER_AFTER: Duration = Duration::from_millis(2500);
/// Total time, from the click, to see the message accepted.
const SEND_CONFIRM_TOTAL: Duration = Duration::from_secs(20);
const SEND_POLL: Duration = Duration::from_millis(250);
const TYPE_CONFIRM_TIMEOUT: Duration = Duration::from_secs(3);
const EDGE_CHARS: usize = 80;
/// ArrowRight presses the effort slider gets (it has 3 levels on the real UI).
const MAX_SLIDER_PRESSES: u32 = 4;
const CONTROL_WAIT: Duration = Duration::from_secs(5);
const MENU_WAIT: Duration = Duration::from_secs(3);
const LABEL_WAIT: Duration = Duration::from_secs(2);
const REASONING_POLL: Duration = Duration::from_millis(150);

#[derive(Debug, Deserialize)]
pub(super) struct ComposerState {
    present: bool,
    pub(super) text: String,
    /// The composer holds a non-editable node (the `Create image` pill).
    #[serde(default)]
    pub(super) pill: bool,
}

/// Raw page reading behind the send confirmation (see `submit_signals_script`).
#[derive(Debug, Deserialize)]
struct SubmitReading {
    url: String,
    composer_text: String,
    stop_visible: bool,
    user_turns: u64,
    send_visible: bool,
    send_disabled: bool,
}

impl SubmitReading {
    fn signals(&self, before: &SubmitReading) -> Signals {
        Signals {
            composer_empty: self.composer_text.trim().is_empty(),
            url_has_c: self.url.contains("/c/") && self.url != before.url,
            stop_visible: self.stop_visible,
            user_turn_grew: self.user_turns > before.user_turns,
            send_disabled: self.send_disabled,
            send_visible: self.send_visible,
        }
    }
}

fn normalized(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// ProseMirror may reshape whitespace, so the check compares normalized edges and length; it
/// rejects an earlier draft left in front of the text and a doubled paste.
pub(crate) fn composer_holds(actual: &str, expected: &str) -> bool {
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

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Typed {
    Done,
    /// The composer held other text before or after typing.
    Dirty,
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

/// Any of the first four signals proves the message left the composer (the composer itself
/// may clear late); otherwise the Send/composer state names the failure.
pub(super) fn classify_submit(signals: &Signals) -> Result<Confirmed, ErrorKind> {
    if signals.composer_empty || signals.url_has_c || signals.stop_visible || signals.user_turn_grew
    {
        Ok(Confirmed)
    } else if signals.send_disabled {
        Err(ErrorKind::SendDisabled)
    } else if signals.send_visible {
        Err(ErrorKind::SendIgnored)
    } else {
        Err(ErrorKind::ComposerStuck)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next {
    Confirmed,
    Wait,
    PressEnter,
    Fail(ErrorKind),
}

/// Decision of one confirmation tick, `elapsed` counted from the click. Enter only while no
/// sign of a send exists and never twice: once any signal showed, the answer is `Confirmed`,
/// so a message is never sent again (SOTA-AC2).
pub(super) fn next_action(elapsed: Duration, signals: &Signals, enter_sent: bool) -> Next {
    let Err(kind) = classify_submit(signals) else {
        return Next::Confirmed;
    };
    if elapsed >= SEND_CONFIRM_TOTAL {
        Next::Fail(kind)
    } else if !enter_sent && elapsed >= ENTER_AFTER && !signals.send_disabled {
        Next::PressEnter
    } else {
        Next::Wait
    }
}

fn send_error(kind: ErrorKind) -> FlowError {
    let detail = match kind {
        ErrorKind::SendDisabled => "o botão Enviar nunca habilitou",
        ErrorKind::SendIgnored => {
            "o botão Enviar estava habilitado, mas ignorou o clique e o Enter"
        }
        _ => "o composer ainda contém o texto",
    };
    FlowError::new(kind, format!("o ChatGPT não aceitou a mensagem: {detail}"))
}

fn same_point(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5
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

    async fn press_key(
        &self,
        key: &str,
        code: &str,
        vk: u32,
        modifiers: u32,
    ) -> Result<(), String> {
        let cdp = self.cdp()?;
        for kind in ["keyDown", "keyUp"] {
            cdp.call(
                "Input.dispatchKeyEvent",
                json!({"type": kind, "key": key, "code": code, "windowsVirtualKeyCode": vk, "modifiers": modifiers}),
            )
            .await?;
        }
        Ok(())
    }

    /// Focuses the composer and puts the caret at the end of its content (Ctrl+End) without
    /// touching a pill; when its css selectors miss, clicks the one found through the
    /// accessibility tree.
    pub(super) async fn focus_composer(&self) -> Result<(), String> {
        let cdp = self.cdp()?;
        if cdp.evaluate(&selectors::focus_composer_script()).await? != Value::Bool(true) {
            match self.try_locate(Element::Composer, false).await? {
                Some(Located {
                    point: Some((x, y)),
                    ..
                }) => cdp.click_at(x, y).await?,
                _ => {
                    return Err(
                        "elemento `composer` não encontrado: não consegui focar o composer"
                            .to_owned(),
                    )
                }
            }
        }
        self.press_key("End", "End", 35, CTRL).await
    }

    /// ChatGPT restores unsent drafts: Ctrl+A + Backspace (which also removes a pill, so this
    /// runs before Create image) until the composer is empty.
    pub(super) async fn clear_draft(&self) -> Result<(), String> {
        for _ in 0..CLEAR_ATTEMPTS {
            if self.composer_state().await?.text.trim().is_empty() {
                return Ok(());
            }
            self.focus_composer().await?;
            self.press_key("a", "KeyA", 65, CTRL).await?;
            self.press_key("Backspace", "Backspace", 8, 0).await?;
            sleep(Duration::from_millis(200)).await;
        }
        if self.composer_state().await?.text.trim().is_empty() {
            return Ok(());
        }
        Err("não consegui limpar um rascunho antigo do composer do ChatGPT".to_owned())
    }

    /// Types `text` after the pill and checks the composer holds exactly it (the spike once saw
    /// it doubled). Text already in the composer (a draft that came back, a doubled paste)
    /// cannot be cleared here (Ctrl+A would take the pill): the caller redoes the whole
    /// sequence. A pill present before typing must still be there after: without it the
    /// message would go out in text mode.
    pub(super) async fn type_prompt(&self, text: &str) -> Result<Typed, FlowError> {
        let before = self.composer_state().await?;
        if !before.text.trim().is_empty() {
            return Ok(Typed::Dirty);
        }
        self.focus_composer().await?;
        self.cdp()?
            .call("Input.insertText", json!({"text": text}))
            .await?;
        let landed = Instant::now() + TYPE_CONFIRM_TIMEOUT;
        loop {
            let state = self.composer_state().await?;
            if state.present && before.pill && !state.pill {
                return Err(FlowError::new(
                    ErrorKind::Internal,
                    "a pílula Create image foi removida do composer; a mensagem não foi enviada sem o modo imagem",
                ));
            }
            if state.present && composer_holds(&state.text, text) {
                return Ok(Typed::Done);
            }
            if Instant::now() >= landed {
                return Ok(Typed::Dirty);
            }
            sleep(Duration::from_millis(200)).await;
        }
    }

    /// Sends the typed prompt (trusted click on a settled Send, Enter as fallback) and waits
    /// for a sign that it was accepted. Step: send.
    pub async fn send_prompt(&self) -> Result<(), FlowError> {
        let steps = self.steps.clone();
        steps.run("send", self.click_send_and_confirm()).await
    }

    async fn submit_reading(&self) -> Result<SubmitReading, String> {
        serde_json::from_value(
            self.cdp()?
                .evaluate(&selectors::submit_signals_script())
                .await?,
        )
        .map_err(|error| format!("Could not read the send state: {error}"))
    }

    async fn send_point(&self) -> Result<Option<(f64, f64)>, String> {
        Ok(self
            .try_locate(Element::Send, false)
            .await?
            .and_then(|located| located.point))
    }

    /// Waits (≤5 s) for an enabled Send. `Ok(None)`: no click point exists, but the keyboard
    /// fallback already fired (Enter).
    async fn wait_send_enabled(&self) -> Result<Option<(f64, f64)>, FlowError> {
        let started = Instant::now();
        loop {
            if let Some(point) = self.send_point().await? {
                return Ok(Some(point));
            }
            if started.elapsed() >= SEND_ENABLE_WAIT {
                break;
            }
            sleep(Duration::from_millis(200)).await;
        }
        let reading = self.submit_reading().await?;
        if reading.send_visible && reading.send_disabled {
            return Err(send_error(ErrorKind::SendDisabled));
        }
        let located = self
            .locate_within(Element::Send, Duration::from_secs(3))
            .await?;
        match located.point {
            Some(point) => Ok(Some(point)),
            None => {
                self.activate(&located).await?;
                Ok(None)
            }
        }
    }

    /// Two equal readings of the Send point 150 ms apart (≤3 s), and the topmost element there
    /// must be inside the Send button; `None` when no such point shows up.
    async fn settled_send_point(&self, first: (f64, f64)) -> Result<Option<(f64, f64)>, String> {
        let deadline = Instant::now() + SEND_STABLE_WAIT;
        let mut previous = first;
        loop {
            sleep(SEND_STABLE_GAP).await;
            if let Some(current) = self.send_point().await? {
                if same_point(current, previous)
                    && self
                        .cdp()?
                        .evaluate(&selectors::send_hit_script(current.0, current.1))
                        .await?
                        == Value::Bool(true)
                {
                    return Ok(Some(current));
                }
                previous = current;
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
        }
    }

    async fn press_enter(&self) -> Result<(), String> {
        self.focus_composer().await?;
        let cdp = self.cdp()?;
        for kind in ["keyDown", "keyUp"] {
            let mut params = json!({
                "type": kind, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13
            });
            if kind == "keyDown" {
                params["text"] = Value::from("\r");
            }
            cdp.call("Input.dispatchKeyEvent", params).await?;
        }
        Ok(())
    }

    async fn click_send_and_confirm(&self) -> Result<(), FlowError> {
        let before = self.submit_reading().await?;
        let mut enter_sent = false;
        match self.wait_send_enabled().await? {
            Some(first) => {
                if let Some((x, y)) = self.settled_send_point(first).await? {
                    self.cdp()?.click_at(x, y).await?;
                }
            }
            None => enter_sent = true,
        }
        let clicked = Instant::now();
        loop {
            let signals = self.submit_reading().await?.signals(&before);
            match next_action(clicked.elapsed(), &signals, enter_sent) {
                Next::Confirmed => return Ok(()),
                Next::Fail(kind) => return Err(send_error(kind)),
                Next::PressEnter => {
                    self.press_enter().await?;
                    enter_sent = true;
                }
                Next::Wait => {}
            }
            sleep(SEND_POLL).await;
        }
    }
}

/// `reasoning_effort` of a call (SOTA-AC18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reasoning {
    High,
    /// No control, or it did not reach High: the prompt goes out anyway.
    Unavailable,
}

impl Reasoning {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Unavailable => "unavailable",
        }
    }
}

/// What the reasoning button shows: the data attribute (preferred) and its text.
#[derive(Debug, Deserialize)]
struct ReasoningLabel {
    effort: Option<String>,
    text: Option<String>,
}

impl ReasoningLabel {
    /// High by the attribute or by the text.
    fn is_high(&self) -> bool {
        [&self.effort, &self.text]
            .into_iter()
            .flatten()
            .any(|level| is_high_label(level))
    }
}

/// The button text that means the effort is already at its top level.
pub(super) fn is_high_label(label: &str) -> bool {
    let label = label.trim();
    label.eq_ignore_ascii_case("high") || label.eq_ignore_ascii_case("alta")
}

#[derive(Debug, Clone, Copy, Deserialize)]
struct Slider {
    now: f64,
    max: f64,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum SliderStep {
    /// `aria-valuenow == aria-valuemax`: High.
    AtMax,
    PressRight,
    GiveUp,
}

pub(super) fn slider_step(now: f64, max: f64, presses: u32) -> SliderStep {
    if now >= max {
        SliderStep::AtMax
    } else if presses >= MAX_SLIDER_PRESSES {
        SliderStep::GiveUp
    } else {
        SliderStep::PressRight
    }
}

impl BrowserSession {
    /// Step `reasoning`: puts "Esforço de raciocínio" on High (recipe confirmed on the real UI):
    /// click the model button, the menu opens with "Power" focused, ArrowRight until the
    /// slider's `aria-valuenow == aria-valuemax`, Escape, confirm the button text. Already
    /// High → no click. Never fails the call: a missing or stuck control is `unavailable`.
    pub(super) async fn ensure_reasoning(&self) -> Result<Reasoning, FlowError> {
        match self.set_reasoning_high().await {
            Ok(effort) => Ok(effort),
            Err(error) => {
                warn!(%error, "reasoning effort not set; sending anyway");
                let _ = self.press_key("Escape", "Escape", 27, 0).await;
                Ok(Reasoning::Unavailable)
            }
        }
    }

    async fn reasoning_is_high(&self) -> Result<bool, String> {
        let label = self.evaluate(&selectors::reasoning_label_script()).await?;
        if label.is_null() {
            return Ok(false);
        }
        let label: ReasoningLabel =
            serde_json::from_value(label).map_err(|error| error.to_string())?;
        Ok(label.is_high())
    }

    async fn reasoning_slider(&self) -> Result<Option<Slider>, String> {
        let value = self.evaluate(&selectors::reasoning_slider_script()).await?;
        if value.is_null() {
            return Ok(None);
        }
        serde_json::from_value(value)
            .map(Some)
            .map_err(|error| error.to_string())
    }

    async fn set_reasoning_high(&self) -> Result<Reasoning, String> {
        // The control may mount after the page loads: wait for it.
        let control_deadline = Instant::now() + CONTROL_WAIT;
        let control = loop {
            if let Some(control) = self.try_locate(Element::ReasoningControl, false).await? {
                break control;
            }
            if Instant::now() >= control_deadline {
                warn!("reasoning control not found; reasoning_effort=unavailable");
                return Ok(Reasoning::Unavailable);
            }
            sleep(REASONING_POLL).await;
        };
        if self.reasoning_is_high().await? {
            return Ok(Reasoning::High);
        }
        let (x, y) = control
            .point
            .ok_or("o controle de esforço não tem ponto de clique")?;
        self.cdp()?.click_at(x, y).await?;
        let menu_deadline = Instant::now() + MENU_WAIT;
        let mut slider = loop {
            if let Some(slider) = self.reasoning_slider().await? {
                break slider;
            }
            if Instant::now() >= menu_deadline {
                let _ = self.press_key("Escape", "Escape", 27, 0).await;
                warn!("reasoning menu has no slider; reasoning_effort=unavailable");
                return Ok(Reasoning::Unavailable);
            }
            sleep(REASONING_POLL).await;
        };
        self.note_strategy(Element::ReasoningHighOption, Strategy::Css);
        let mut presses = 0;
        while slider_step(slider.now, slider.max, presses) == SliderStep::PressRight {
            self.press_key("ArrowRight", "ArrowRight", 39, 0).await?;
            presses += 1;
            sleep(REASONING_POLL).await;
            slider = self.reasoning_slider().await?.unwrap_or(slider);
        }
        self.press_key("Escape", "Escape", 27, 0).await?;
        let label_deadline = Instant::now() + LABEL_WAIT;
        loop {
            if self.reasoning_is_high().await? {
                return Ok(Reasoning::High);
            }
            if Instant::now() >= label_deadline {
                warn!("the reasoning button did not show High; reasoning_effort=unavailable");
                return Ok(Reasoning::Unavailable);
            }
            sleep(REASONING_POLL).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        classify_submit, composer_holds, is_high_label, next_action, slider_step, Confirmed, Next,
        Reasoning, Signals, SliderStep,
    };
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

    #[test]
    fn effort_labels_that_count_as_high() {
        for label in ["High", "high", "HIGH", "Alta", " alta\n"] {
            assert!(is_high_label(label), "{label:?}");
        }
        for label in ["Medium", "Low", "Higher", "Alta+", "", "Médio"] {
            assert!(!is_high_label(label), "{label:?}");
        }
    }

    #[test]
    fn slider_goes_right_until_the_max_and_gives_up_after_four_presses() {
        assert_eq!(slider_step(2.0, 2.0, 0), SliderStep::AtMax);
        assert_eq!(slider_step(1.0, 2.0, 0), SliderStep::PressRight);
        assert_eq!(slider_step(0.0, 4.0, 3), SliderStep::PressRight);
        assert_eq!(slider_step(0.0, 4.0, 4), SliderStep::GiveUp);
        assert_eq!(slider_step(4.0, 4.0, 4), SliderStep::AtMax);
    }

    #[test]
    fn the_reasoning_label_is_high_by_attribute_or_text() {
        let label = |effort: Option<&str>, text: &str| super::ReasoningLabel {
            effort: effort.map(str::to_owned),
            text: Some(text.to_owned()),
        };
        assert!(label(Some("high"), "").is_high());
        assert!(label(None, "Alta").is_high());
        assert!(!label(Some("medium"), "Medium").is_high());
        assert!(!label(None, "").is_high());
    }

    #[test]
    fn reasoning_effort_values_are_the_logged_strings() {
        assert_eq!(Reasoning::High.as_str(), "high");
        assert_eq!(Reasoning::Unavailable.as_str(), "unavailable");
    }
}
