//! The ChatGPT "Create image" flow: login check → new chat → Chat mode → `+` → Create image →
//! prompt → send → wait → download. Pure decisions (end of generation, refusal text) are
//! separated from the CDP steps so they can be unit-tested.

use super::{
    compose::Typed,
    download::SavedImage,
    options::{self, ImageOptions},
    selectors::{self, Element, Strategy},
    Generated, LOGIN_REQUIRED,
};
use crate::browser::BrowserSession;
use crate::telemetry::{
    artifacts,
    error::{ErrorKind, FlowError},
};
use serde::Deserialize;
use std::{path::Path, time::Duration};
use tokio::time::{sleep, timeout_at, Instant};
use tracing::{info, warn};

const LOGIN_WAIT: Duration = Duration::from_secs(15);
const LOGIN_POLL: Duration = Duration::from_millis(500);
/// Consecutive polls with a visible "Log in" control before giving up early.
const LOGIN_PROMPT_POLLS: u32 = 4;
const COMPOSER_WAIT: Duration = Duration::from_secs(15);
const HYDRATION_SETTLE: Duration = Duration::from_millis(800);
const STEP_WAIT: Duration = Duration::from_secs(5);
const MODE_SETTLE: Duration = Duration::from_millis(500);
const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// Without a Stop button or image seen this long after sending, the generation is taken as
/// started anyway (a very fast answer, or a page without Stop).
const START_GRACE: Duration = Duration::from_secs(10);
/// Polls in a row without Stop that mark the end of the generation.
const STABLE_POLLS: u32 = 2;
const MAX_POLL_ERRORS: u32 = 5;
const REFUSAL_MAX_CHARS: usize = 500;
const CREATE_IMAGE_ATTEMPTS: u32 = 2;
/// An existing conversation counts as hydrated after two equal readings this far apart.
const CONVERSATION_GAP: Duration = Duration::from_millis(500);
const CONVERSATION_SETTLE_MAX: Duration = Duration::from_secs(30);
/// `+` and "Create image" wait this long in an existing conversation (the page hydrates late).
const CONVERSATION_STEP_WAIT: Duration = Duration::from_secs(15);

/// What an existing conversation shows (turns and gallery images); see `conversation_signature_script`.
#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Signature {
    turns: u64,
    images: u64,
    /// "Loading images…" or an image placeholder is still on the page.
    loading: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct PollState {
    pub(super) url: String,
    pub(super) generating: bool,
    pub(super) image_count: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Continue,
    /// Generation ended and at least one image is in the gallery.
    Done,
    /// Generation ended without an image (refusal or usage limit).
    NoImage,
}

/// Decides when the generation is over: Stop gone for `STABLE_POLLS` polls in a row, counted
/// only after the generation is known to have started.
#[derive(Debug, Default)]
pub(super) struct EndTracker {
    started: bool,
    idle_polls: u32,
}

impl EndTracker {
    pub(super) fn observe(&mut self, state: &PollState, since_send: Duration) -> Outcome {
        if state.generating {
            self.started = true;
            self.idle_polls = 0;
            return Outcome::Continue;
        }
        if !self.started {
            self.started = state.image_count > 0 || since_send >= START_GRACE;
        }
        if !self.started {
            return Outcome::Continue;
        }
        self.idle_polls += 1;
        if self.idle_polls < STABLE_POLLS {
            Outcome::Continue
        } else if state.image_count > 0 {
            Outcome::Done
        } else {
            Outcome::NoImage
        }
    }
}

/// Last `REFUSAL_MAX_CHARS` characters of the page text, whitespace collapsed.
pub(super) fn refusal_message(raw: &str) -> String {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = text.chars().count();
    let tail: String = text
        .chars()
        .skip(count.saturating_sub(REFUSAL_MAX_CHARS))
        .collect();
    if tail.is_empty() {
        "o ChatGPT respondeu sem imagem".to_owned()
    } else {
        format!("o ChatGPT respondeu sem imagem: {tail}")
    }
}

pub(super) fn timeout_message(timeout: Duration) -> String {
    format!("timeout: a geração passou de {} s", timeout.as_secs())
}

impl BrowserSession {
    /// Runs the whole flow in a fresh Chrome and always closes it. `deadline` bounds every
    /// step (the caller's lock wait is already counted); `timeout` only feeds the error text.
    /// The caller holds the profile lock. `progress` receives a short status text per step.
    /// `artifacts` = (call id, state dir): on a failure with a live page, the artifacts are
    /// captured (own 5 s budget) after the flow stopped and before Chrome closes.
    pub async fn generate(
        &mut self,
        prompt: &str,
        options: &ImageOptions,
        deadline: Instant,
        timeout: Duration,
        progress: impl Fn(&str),
        artifacts: Option<(&str, &Path)>,
    ) -> Result<Generated, FlowError> {
        let mut result =
            match timeout_at(deadline, self.generate_inner(prompt, options, &progress)).await {
                Ok(result) => result,
                Err(_) => Err(FlowError::new(ErrorKind::Timeout, timeout_message(timeout))),
            };
        if let (Err(error), Some((call_id, state_dir))) = (&mut result, artifacts) {
            if error.kind.has_page() {
                error.artifact = artifacts::capture(self, call_id, state_dir).await;
            }
        }
        let steps = self.steps.clone();
        let _ = steps.time("close", || {
            self.close();
            Ok::<_, FlowError>(())
        });
        result
    }

    async fn generate_inner(
        &mut self,
        prompt: &str,
        options: &ImageOptions,
        progress: &impl Fn(&str),
    ) -> Result<Generated, FlowError> {
        let steps = self.steps.clone();
        progress("abrindo o Chrome…");
        self.start().await?;
        progress("abrindo o ChatGPT…");
        steps.run("login_check", self.require_login()).await?;
        // Sent text = the user's prompt + the English suffix of the options (not counted
        // toward the 4000 chars).
        let text = format!("{prompt}{}", options::prompt_suffix(options));
        let step_wait = if options.conversation_path.is_some() {
            CONVERSATION_STEP_WAIT
        } else {
            STEP_WAIT
        };
        let baseline = match &options.conversation_path {
            Some(path) => {
                progress("abrindo a conversa…");
                steps.run("new_chat", self.open_conversation(path)).await?
            }
            None => {
                steps.run("new_chat", self.fresh_chat()).await?;
                Vec::new()
            }
        };
        steps.run("chat_mode", self.ensure_chat_mode()).await?;
        progress("escolhendo Create image…");
        steps
            .run("create_image", self.choose_create_image(step_wait))
            .await?;
        progress("ajustando o esforço de raciocínio…");
        let effort = steps.run("reasoning", self.ensure_reasoning()).await?;
        steps.set_reasoning(effort.as_str());
        if !options.references.is_empty() {
            progress("anexando as imagens de referência…");
            let pill = self.composer_state().await?.pill;
            steps
                .run("attach", self.attach_references(&options.references))
                .await?;
            if pill && !self.composer_state().await?.pill {
                warn!("the attachment removed the Create image pill; choosing it again");
                steps
                    .run("create_image", self.choose_create_image(step_wait))
                    .await?;
            }
        }
        progress("enviando o prompt…");
        if steps.run("type", self.type_prompt(&text)).await? == Typed::Dirty {
            // Clearing text with the pill in place is impossible (Ctrl+A takes the pill):
            // clear, choose Create image again and type once more.
            steps.run("new_chat", self.clear_draft()).await?;
            steps
                .run("create_image", self.choose_create_image(step_wait))
                .await?;
            if steps.run("type", self.type_prompt(&text)).await? == Typed::Dirty {
                return Err(FlowError::new(
                    ErrorKind::Internal,
                    "o texto no composer do ChatGPT não confere com o prompt digitado",
                ));
            }
        }
        self.send_prompt().await?;
        let chat_url = steps
            .run("wait", self.wait_generation(progress, &baseline))
            .await?;
        progress("baixando as imagens…");
        let output = (options.output_dir.as_deref(), options.filename.as_deref());
        let images: Vec<SavedImage> = self.download_images(&baseline, output).await?;
        info!(count = images.len(), "images saved");
        Ok(Generated {
            chat_url,
            images,
            reasoning_effort: effort.as_str(),
        })
    }

    /// Not logged in (or a challenge page) → `LOGIN_REQUIRED`, before typing anything.
    async fn require_login(&self) -> Result<(), FlowError> {
        let deadline = Instant::now() + LOGIN_WAIT;
        let mut prompts = 0;
        loop {
            let state = self.page_state().await?;
            if state.logged_in {
                return Ok(());
            }
            prompts = if state.login_prompt { prompts + 1 } else { 0 };
            if prompts >= LOGIN_PROMPT_POLLS || Instant::now() >= deadline {
                return Err(FlowError::new(ErrorKind::LoginRequired, LOGIN_REQUIRED));
            }
            sleep(LOGIN_POLL).await;
        }
    }

    /// New chat, then an empty composer (a restored draft is cleared before the pill exists).
    async fn fresh_chat(&mut self) -> Result<(), FlowError> {
        self.ensure_new_chat().await?;
        Ok(self.clear_draft().await?)
    }

    /// Continues an existing conversation (SOTA-AC12): navigates to it, waits until it is
    /// hydrated (turns and images equal in two readings 500 ms apart, no image placeholder left, 30 s cap), clears the composer
    /// draft like `new_chat` does and returns every image `src` already in it; only images
    /// outside that set are downloaded.
    async fn open_conversation(&mut self, path: &str) -> Result<Vec<String>, FlowError> {
        let target = options::conversation_target(&self.url, path);
        self.navigate(&target).await?;
        let landed = self.evaluate("location.pathname").await?;
        if landed.as_str() != Some(path) {
            return Err(FlowError::new(
                ErrorKind::Internal,
                format!("a conversa {path} não abriu (a página foi para {landed})"),
            ));
        }
        self.wait_for_composer(Instant::now() + COMPOSER_WAIT)
            .await?;
        let end = Instant::now() + CONVERSATION_SETTLE_MAX;
        let mut previous = self.conversation_signature().await?;
        loop {
            sleep(CONVERSATION_GAP).await;
            let current = self.conversation_signature().await?;
            if current == previous && !current.loading {
                break;
            }
            if Instant::now() >= end {
                warn!("the conversation did not settle in 30 s; going on");
                break;
            }
            previous = current;
        }
        self.clear_draft().await?;
        let sources = self.evaluate(selectors::GALLERY_SOURCES_SCRIPT).await?;
        Ok(serde_json::from_value(sources)
            .map_err(|error| format!("Could not read the existing images: {error}"))?)
    }

    async fn conversation_signature(&self) -> Result<Signature, String> {
        let value = self
            .evaluate(&selectors::conversation_signature_script())
            .await?;
        serde_json::from_value(value)
            .map_err(|error| format!("Could not read the conversation: {error}"))
    }

    /// `start` already opened the home URL; reload it only if the page landed on an old chat.
    async fn ensure_new_chat(&mut self) -> Result<(), FlowError> {
        let path = self.evaluate("location.pathname").await?;
        if path.as_str().is_some_and(|path| path.starts_with("/c/")) {
            let home = self.url.clone();
            self.navigate(&home).await?;
        }
        self.wait_for_composer(Instant::now() + COMPOSER_WAIT)
            .await?;
        sleep(HYDRATION_SETTLE).await;
        Ok(())
    }

    /// Switches to Chat mode when its toggle exists and is not pressed.
    async fn ensure_chat_mode(&self) -> Result<(), String> {
        let Some(toggle) = self.try_locate(Element::ChatMode, true).await? else {
            info!("no Chat/Work toggle on the page; keeping the current mode");
            return Ok(());
        };
        if let (Some((x, y)), Some("false")) = (toggle.point, toggle.pressed.as_deref()) {
            self.cdp()?.click_at(x, y).await?;
            sleep(MODE_SETTLE).await;
        }
        Ok(())
    }

    /// `+` → "Create image" (trusted clicks), then the pill must show in the composer.
    async fn choose_create_image(&self, wait: Duration) -> Result<(), FlowError> {
        for attempt in 1..=CREATE_IMAGE_ATTEMPTS {
            self.click_element(Element::Plus, wait).await?;
            match self.click_element(Element::CreateImageItem, wait).await {
                Ok(_) => break,
                Err(error) if attempt == CREATE_IMAGE_ATTEMPTS => return Err(error),
                Err(error) => warn!(%error, "the + menu did not open; clicking + again"),
            }
        }
        let deadline = Instant::now() + STEP_WAIT;
        loop {
            if self
                .try_locate(Element::CreateImagePill, false)
                .await?
                .is_some()
            {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(FlowError::new(
                    ErrorKind::ElementNotFound,
                    "elemento `create_image_pill` não encontrado: o modo imagem não ativou",
                ));
            }
            sleep(Duration::from_millis(250)).await;
        }
    }

    /// Polls once per second until the generation ends; returns the chat URL. The overall
    /// deadline is enforced by the caller (`generate`).
    async fn wait_generation(
        &self,
        progress: &impl Fn(&str),
        baseline: &[String],
    ) -> Result<String, FlowError> {
        let cdp = self.cdp()?;
        let sent = Instant::now();
        let mut tracker = EndTracker::default();
        let mut errors = 0;
        loop {
            sleep(POLL_INTERVAL).await;
            progress(&format!("gerando… {}s", sent.elapsed().as_secs()));
            let value = match cdp.evaluate(&selectors::poll_script(baseline)).await {
                Ok(value) => value,
                Err(error) => {
                    errors += 1;
                    if errors >= MAX_POLL_ERRORS {
                        return Err(error.into());
                    }
                    continue;
                }
            };
            errors = 0;
            let mut state: PollState = serde_json::from_value(value)
                .map_err(|error| format!("Could not read the generation state: {error}"))?;
            self.poll_fallbacks(&mut state).await;
            match tracker.observe(&state, sent.elapsed()) {
                Outcome::Continue => {}
                Outcome::Done => return Ok(state.url),
                Outcome::NoImage => {
                    let text = self.evaluate(selectors::MAIN_TEXT_SCRIPT).await?;
                    return Err(FlowError::new(
                        ErrorKind::NoImage,
                        refusal_message(text.as_str().unwrap_or_default()),
                    ));
                }
            }
        }
    }
}

impl BrowserSession {
    /// The poll script only knows the css selectors; when it sees neither Stop nor images, the
    /// accessibility tree gets a look (best effort: a CDP error keeps the css reading).
    async fn poll_fallbacks(&self, state: &mut PollState) {
        if !state.generating {
            if let Ok(Some(_)) = self.find_by(Element::Stop, Strategy::Aria).await {
                self.note_strategy(Element::Stop, Strategy::Aria);
                state.generating = true;
            }
        }
        if !state.generating && state.image_count == 0 {
            if let Ok(sources) = self.aria_image_sources().await {
                state.image_count = sources.len();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(generating: bool, image_count: usize) -> PollState {
        PollState {
            url: "https://chatgpt.com/c/1".to_owned(),
            generating,
            image_count,
        }
    }

    const SOON: Duration = Duration::from_secs(2);
    const LATE: Duration = Duration::from_secs(11);

    #[test]
    fn poll_state_parses_from_json() {
        let parsed: PollState = serde_json::from_value(
            serde_json::json!({"url": "https://chatgpt.com/c/x", "generating": true, "image_count": 2}),
        )
        .unwrap();
        assert!(parsed.generating);
        assert_eq!(parsed.image_count, 2);
        assert!(
            serde_json::from_value::<PollState>(serde_json::json!({"url": "x"})).is_err(),
            "missing fields must fail"
        );
    }

    #[test]
    fn ends_after_two_idle_polls_with_an_image() {
        let mut tracker = EndTracker::default();
        assert_eq!(tracker.observe(&state(true, 0), SOON), Outcome::Continue);
        assert_eq!(tracker.observe(&state(true, 1), SOON), Outcome::Continue);
        assert_eq!(tracker.observe(&state(false, 1), SOON), Outcome::Continue);
        assert_eq!(tracker.observe(&state(false, 1), SOON), Outcome::Done);
    }

    #[test]
    fn a_stop_flash_resets_the_stable_count() {
        let mut tracker = EndTracker::default();
        tracker.observe(&state(true, 1), SOON);
        assert_eq!(tracker.observe(&state(false, 1), SOON), Outcome::Continue);
        assert_eq!(tracker.observe(&state(true, 1), SOON), Outcome::Continue);
        assert_eq!(tracker.observe(&state(false, 1), SOON), Outcome::Continue);
        assert_eq!(tracker.observe(&state(false, 1), SOON), Outcome::Done);
    }

    #[test]
    fn no_image_after_the_end_is_reported() {
        let mut tracker = EndTracker::default();
        tracker.observe(&state(true, 0), SOON);
        assert_eq!(tracker.observe(&state(false, 0), SOON), Outcome::Continue);
        assert_eq!(tracker.observe(&state(false, 0), SOON), Outcome::NoImage);
    }

    #[test]
    fn idle_before_the_start_is_not_the_end_until_the_grace_passes() {
        let mut tracker = EndTracker::default();
        for _ in 0..5 {
            assert_eq!(tracker.observe(&state(false, 0), SOON), Outcome::Continue);
        }
        assert_eq!(tracker.observe(&state(false, 0), LATE), Outcome::Continue);
        assert_eq!(tracker.observe(&state(false, 0), LATE), Outcome::NoImage);
    }

    #[test]
    fn an_image_marks_the_start_for_a_fast_page() {
        let mut tracker = EndTracker::default();
        assert_eq!(tracker.observe(&state(false, 1), SOON), Outcome::Continue);
        assert_eq!(tracker.observe(&state(false, 1), SOON), Outcome::Done);
    }

    #[test]
    fn refusal_keeps_the_last_500_chars_with_collapsed_whitespace() {
        assert_eq!(
            refusal_message("  Desculpe,\n\n  não   posso\tisso. "),
            "o ChatGPT respondeu sem imagem: Desculpe, não posso isso."
        );
        assert_eq!(refusal_message(" \n "), "o ChatGPT respondeu sem imagem");
        let long = format!("INICIO {}FIM", "é ".repeat(400));
        let message = refusal_message(&long);
        let tail = message
            .strip_prefix("o ChatGPT respondeu sem imagem: ")
            .unwrap();
        assert_eq!(tail.chars().count(), REFUSAL_MAX_CHARS);
        assert!(tail.ends_with("é FIM"));
        assert!(!tail.contains("INICIO"));
    }

    #[test]
    fn timeout_message_names_the_seconds() {
        assert_eq!(
            timeout_message(Duration::from_secs(300)),
            "timeout: a geração passou de 300 s"
        );
    }
}
