//! The NanoBanana flow: project page → login check → agent off, empty composer → references
//! → settings → prompt → send (never twice, ADR 0007) → wait for the new tiles → download. In
//! the agent composer (`agent`): `/image` → its own settings → prompt → send → no confirmation.

use super::{
    agent::{AgentReport, Setup, SlashProbe, CONFIRM_ASKED},
    grid::{new_ids, Outcome, Tracker},
    options::FlowOptions,
    selectors::{script, Target, COMPOSER_CSS},
    settings::SettingsState,
    upload::stage_references,
    LOGIN_REQUIRED,
};
use crate::browser::BrowserSession;
use crate::chatgpt::{composer_holds, copy_to_output, save_all, selectors::Strategy, SavedImage};
use crate::telemetry::{
    artifacts,
    error::{ErrorKind, FlowError},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::{sleep, timeout_at, Instant};
use tracing::{info, warn};

const LOGIN_WAIT: Duration = Duration::from_secs(25);
const LOGIN_POLL: Duration = Duration::from_millis(500);
/// Polls in a row on a sign-in page before failing early.
const SIGNIN_POLLS: u32 = 3;
const STEP_WAIT: Duration = Duration::from_secs(10);
const CLEAR_WAIT: Duration = Duration::from_secs(4);
const TYPE_WAIT: Duration = Duration::from_secs(3);
const SEND_ENABLE_WAIT: Duration = Duration::from_secs(8);
/// No sign of a send this long after the click: Enter, once.
pub(super) const ENTER_AFTER: Duration = Duration::from_millis(2500);
const SEND_CONFIRM_TOTAL: Duration = Duration::from_secs(12);
const POLL: Duration = Duration::from_secs(1);
/// No tile this long after an agent-mode send: a confirmation request in the conversation fails it.
const CONFIRM_AFTER: Duration = Duration::from_secs(3);
const MAX_POLL_ERRORS: u32 = 5;
const FAILURE_MAX_CHARS: usize = 400;
/// Safety net (stage 2d): a downloaded image byte-identical to one of this call's references.
const REFERENCE_ECHO: &str =
    "o Flow devolveu a própria referência como imagem gerada; nada foi baixado como resultado";

/// Result of one call: the project URL and the images saved under `out/` (and `output_dir`).
#[derive(Debug)]
pub struct FlowGenerated {
    pub project_url: String,
    pub images: Vec<SavedImage>,
    pub media_ids: Vec<String>,
    /// Name Flow suggested per image (its title + id prefix), when the menu download ran.
    pub titles: Vec<Option<String>>,
    pub settings: SettingsState,
    /// Agent composer only: the `agent` output (and its transcript).
    pub agent: Option<AgentReport>,
    /// pt-BR: what Flow delivered differs from the request (count, ratio); the images are kept.
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct PageState {
    composer: bool,
    signin: bool,
}

const PAGE_STATE: &str = r#"const signin = location.hostname === 'accounts.google.com' || location.pathname.startsWith('/about') || [...document.querySelectorAll('a, button')].some((e) => visible(e) && /^(sign in|fazer login|entrar|login)$/i.test(text(e)));"#;

fn page_state_script() -> String {
    script(&format!(
        "{PAGE_STATE}\nreturn {{ composer: !!firstVisible({}), signin }};",
        Value::from(COMPOSER_CSS)
    ))
}

fn clip(text: &str) -> String {
    text.chars().take(FAILURE_MAX_CHARS).collect()
}

fn timeout_message(timeout: Duration) -> String {
    format!("timeout: a geração passou de {} s", timeout.as_secs())
}

/// One of `images` is byte-identical to one of this call's staged `references` (byte copies of the originals).
fn echoes_a_reference(images: &[Vec<u8>], references: &[PathBuf]) -> Result<bool, String> {
    for path in references {
        let reference = fs::read(path)
            .map_err(|error| format!("não consegui reler {}: {error}", path.display()))?;
        if images.contains(&reference) {
            return Ok(true);
        }
    }
    Ok(false)
}

impl BrowserSession {
    /// Runs the whole flow and closes Chrome on any failure (same contract as the ChatGPT
    /// `generate`: `deadline` bounds every step, artifacts on a failure with a page). A success
    /// leaves a warm browser open for the next call (ADR 0012); without one it closes too.
    pub async fn generate_flow(
        &mut self,
        prompt: &str,
        options: &FlowOptions,
        deadline: Instant,
        timeout: Duration,
        progress: impl Fn(&str),
        artifacts: Option<(&str, &Path)>,
    ) -> Result<FlowGenerated, FlowError> {
        let mut sent_agent = None;
        let work = self.flow_inner(prompt, options, &progress, &mut sent_agent, artifacts);
        let mut result = match timeout_at(deadline, work).await {
            Ok(result) => result,
            Err(_) => Err(FlowError::new(ErrorKind::Timeout, timeout_message(timeout))),
        };
        // Agent mode past the send, ok or not: the transcript first (the page is still there).
        if let Some(setup) = sent_agent {
            let report = self.agent_report(setup, artifacts).await;
            match &mut result {
                Ok(generated) => generated.agent = Some(report),
                Err(error) => error.artifact = error.artifact.take().or(report.artifacts_dir()),
            }
        }
        if let (Err(error), Some((call_id, state_dir))) = (&mut result, artifacts) {
            if error.kind.has_page() {
                error.artifact = artifacts::capture(self, call_id, state_dir)
                    .await
                    .or(error.artifact.take());
            }
        }
        let steps = self.steps.clone();
        let _ = steps.time("close", || {
            if result.is_ok() {
                self.release_warm();
            } else {
                self.close();
            }
            Ok::<_, FlowError>(())
        });
        result
    }

    /// `nanobanana_status` with `check_ui`: opens (or reuses) the project, checks the login and
    /// maps the UI read-only (`inspect_flow`; `probe` types one `/` and erases it, or clicks `/image`
    /// and cleans up); like a generation, it leaves the browser warm on success and closes it on
    /// failure, or when the agent dialog did not close with Escape, the `/image` probe did not clear
    /// or the settings popover its chip showed stayed open.
    pub async fn check_flow_ui(
        &mut self,
        probe: SlashProbe,
        state_dir: Option<&Path>,
    ) -> Result<Value, FlowError> {
        let result = async {
            self.start_warm().await?;
            self.require_flow_login().await?;
            self.inspect_flow(probe, state_dir).await
        }
        .await;
        let left_open = result.as_ref().is_ok_and(|map| {
            let image = &map["agent"]["image_command"];
            map["agent"]["closed"] == false
                || image["cleared"] == false
                || image["settings"]["closed"] == false
        });
        if result.is_ok() && !left_open {
            self.release_warm();
        } else {
            self.close();
        }
        result
    }

    async fn flow_inner(
        &mut self,
        prompt: &str,
        options: &FlowOptions,
        progress: &impl Fn(&str),
        sent_agent: &mut Option<Setup>,
        artifacts: Option<(&str, &Path)>,
    ) -> Result<FlowGenerated, FlowError> {
        let steps = self.steps.clone();
        let work_dir = self
            .paths
            .home
            .join("flow-work")
            .join(uuid::Uuid::now_v7().simple().to_string());
        progress("abrindo o Chrome…");
        self.start_warm().await?;
        progress("abrindo o projeto do Flow…");
        steps.run("login_check", self.require_flow_login()).await?;
        steps.run("prepare", self.prepare_composer()).await?;
        let result = self
            .flow_steps(prompt, options, progress, &work_dir, artifacts, sent_agent)
            .await;
        let _ = fs::remove_dir_all(&work_dir);
        result
    }

    async fn flow_steps(
        &mut self,
        prompt: &str,
        options: &FlowOptions,
        progress: &impl Fn(&str),
        work_dir: &Path,
        artifacts: Option<(&str, &Path)>,
        sent_agent: &mut Option<Setup>,
    ) -> Result<FlowGenerated, FlowError> {
        let steps = self.steps.clone();
        let mut staged = Vec::new();
        let mut uploads = Vec::new();
        if !options.references.is_empty() {
            progress("enviando as imagens de referência…");
            crate::browser::ensure_private_dir(work_dir)?;
            staged = stage_references(&options.references, work_dir)?;
            uploads = staged
                .iter()
                .filter_map(|path| path.file_name()?.to_str().map(str::to_owned))
                .collect();
            steps
                .run("attach", self.attach_flow_references(&staged))
                .await?;
        }
        progress("ajustando modelo, proporção e quantidade…");
        let agent = self.agent_mode().await?;
        let (settings, setup) = if agent {
            let (settings, setup) = self.direct_settings(&steps, options, artifacts).await?;
            (settings, Some(setup))
        } else {
            let settings = self.apply_settings(options, false);
            (steps.run("settings", settings).await?, None)
        };
        let baseline = steps.run("baseline", self.settled_baseline()).await?;
        progress("enviando o prompt…");
        if let Some(setup) = setup {
            let typed = self.type_agent_prompt(prompt, options.references.len(), artifacts);
            steps.run("type", typed).await?;
            *sent_agent = Some(setup);
        } else {
            steps.run("type", self.type_flow_prompt(prompt)).await?;
        }
        let pending_before = self.grid_state().await?.pending;
        steps
            .run("send", self.send_flow(&baseline, pending_before))
            .await?;
        let want = usize::from(options.count);
        let ids = steps
            .run(
                "wait",
                self.wait_flow(progress, &baseline, &uploads, want, agent),
            )
            .await?;
        progress("baixando as imagens…");
        let fetched = steps
            .run(
                "download",
                self.flow_download(&ids, options.download, &work_dir.join("downloads")),
            )
            .await?;
        let titles = fetched.iter().map(|one| one.suggested.clone()).collect();
        let raw: Vec<_> = fetched.into_iter().map(|one| one.bytes).collect();
        if echoes_a_reference(&raw, &staged)? {
            return Err(FlowError::new(ErrorKind::Internal, REFERENCE_ECHO));
        }
        let utc_ms = jiff::Timestamp::now().as_millisecond();
        let images = steps.time("save", || {
            let mut saved = save_all(&self.paths.out_dir, utc_ms, std::process::id(), raw)?;
            if let Some(dir) = &options.output_dir {
                copy_to_output(dir, options.filename.as_deref(), &mut saved)?;
            }
            Ok::<_, String>(saved)
        })?;
        info!(count = images.len(), "images saved");
        let dims: Vec<_> = images.iter().map(|image| image.dimensions).collect();
        let warnings = options.delivery_warnings(&dims);
        if !warnings.is_empty() {
            warn!(?warnings, "Flow delivered something other than asked");
        }
        Ok(FlowGenerated {
            project_url: self.url.clone(),
            images,
            media_ids: ids,
            titles,
            settings,
            agent: None,
            warnings,
        })
    }

    /// The composer means a signed-in project; the about/sign-in page means login.
    async fn require_flow_login(&self) -> Result<(), FlowError> {
        let deadline = Instant::now() + LOGIN_WAIT;
        let mut signin = 0;
        loop {
            let state: PageState =
                serde_json::from_value(self.evaluate(&page_state_script()).await?)
                    .map_err(|error| format!("Could not read the Flow page: {error}"))?;
            if state.composer {
                return Ok(());
            }
            signin = if state.signin { signin + 1 } else { 0 };
            if signin >= SIGNIN_POLLS {
                return Err(FlowError::new(ErrorKind::LoginRequired, LOGIN_REQUIRED));
            }
            if Instant::now() >= deadline {
                return Err(FlowError::new(
                    ErrorKind::ElementNotFound,
                    "elemento `composer` não encontrado no Flow: o projeto não abriu (confira AZAM_IMAGES_FLOW_URL)",
                ));
            }
            sleep(LOGIN_POLL).await;
        }
    }

    /// Flow agent off (it would answer instead of generating) and an empty composer.
    async fn prepare_composer(&self) -> Result<(), FlowError> {
        // An onboarding tour (2026-12-16) takes the pointer from every click: skip it first.
        self.dismiss_tour().await?;
        // So does an announcement modal (Escape only); the tour may come right after it.
        if self.dismiss_modal(None).await? {
            self.dismiss_tour().await?;
        }
        let agent = Target::Agent.find();
        match self.flow_find(&agent, true).await? {
            Some((strategy, hit)) if hit.pressed.as_deref() == Some("true") => {
                self.note_flow_strategy(agent.name, strategy);
                self.flow_click(&agent, STEP_WAIT).await?;
                sleep(Duration::from_millis(500)).await;
                let after = self.flow_locate(&agent, STEP_WAIT).await?;
                if after.pressed.as_deref() == Some("true") {
                    return Err(FlowError::new(
                        ErrorKind::Internal,
                        "o Agente do Flow não desligou",
                    ));
                }
            }
            Some((strategy, _)) => self.note_flow_strategy(agent.name, strategy),
            None => info!("no Flow agent toggle on the page"),
        }
        self.clear_composer().await
    }

    /// "Apagar comando" clears text and chips; without it, Ctrl+A and Backspace.
    pub(super) async fn clear_composer(&self) -> Result<(), FlowError> {
        let state = self.grid_state().await?;
        if state.composer_text.is_empty() && state.chips == 0 {
            return Ok(());
        }
        let clear = Target::Clear.find();
        if let Some((strategy, _)) = self.flow_find(&clear, true).await? {
            self.note_flow_strategy(clear.name, strategy);
            self.flow_click(&clear, STEP_WAIT).await?;
        } else {
            self.note_flow_strategy(clear.name, Strategy::Key);
            self.flow_click(&Target::Composer.find(), STEP_WAIT).await?;
            self.key("a", "KeyA", 65, 2).await?;
            self.key("Backspace", "Backspace", 8, 0).await?;
        }
        let started = Instant::now();
        loop {
            let state = self.grid_state().await?;
            if state.composer_text.is_empty() && state.chips == 0 {
                return Ok(());
            }
            if started.elapsed() >= CLEAR_WAIT {
                return Err(FlowError::new(
                    ErrorKind::ComposerStuck,
                    "o composer do Flow não esvaziou antes do envio",
                ));
            }
            sleep(Duration::from_millis(250)).await;
        }
    }

    pub(super) async fn key(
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

    async fn type_flow_prompt(&self, prompt: &str) -> Result<(), FlowError> {
        self.flow_click(&Target::Composer.find(), STEP_WAIT).await?;
        self.cdp()?
            .call("Input.insertText", json!({"text": prompt}))
            .await?;
        let started = Instant::now();
        loop {
            if composer_holds(&self.grid_state().await?.composer_text, prompt) {
                return Ok(());
            }
            if started.elapsed() >= TYPE_WAIT {
                return Err(FlowError::new(
                    ErrorKind::ComposerStuck,
                    "o texto no composer do Flow não confere com o prompt digitado; nada foi enviado",
                ));
            }
            sleep(Duration::from_millis(200)).await;
        }
    }

    /// Trusted click on an enabled "Iniciar geração"; Enter once only when no sign of a
    /// send showed in `ENTER_AFTER`. Any sign (new tile, empty composer) ends it: never twice.
    async fn send_flow(&self, baseline: &[String], pending_before: usize) -> Result<(), FlowError> {
        let send = Target::Send.find();
        let started = Instant::now();
        loop {
            if !self.flow_locate(&send, STEP_WAIT).await?.disabled {
                break;
            }
            if started.elapsed() >= SEND_ENABLE_WAIT {
                return Err(FlowError::new(
                    ErrorKind::SendDisabled,
                    "o Flow não aceitou o comando: o botão Iniciar geração nunca habilitou",
                ));
            }
            sleep(Duration::from_millis(250)).await;
        }
        self.flow_click(&send, STEP_WAIT).await?;
        let clicked = Instant::now();
        let mut enter_sent = false;
        loop {
            sleep(Duration::from_millis(300)).await;
            let state = self.grid_state().await?;
            let sent = state.composer_text.is_empty()
                || state.pending > pending_before
                || state.ids.iter().any(|id| !baseline.contains(id));
            if sent {
                return Ok(());
            }
            if clicked.elapsed() >= SEND_CONFIRM_TOTAL {
                return Err(FlowError::new(
                    ErrorKind::SendIgnored,
                    "o Flow não aceitou o comando: o clique e o Enter não iniciaram a geração",
                ));
            }
            if !enter_sent && clicked.elapsed() >= ENTER_AFTER {
                warn!("no sign of a send after the click; pressing Enter once");
                self.note_flow_strategy(send.name, Strategy::Key);
                self.flow_click(&Target::Composer.find(), STEP_WAIT).await?;
                self.key("Enter", "Enter", 13, 0).await?;
                enter_sent = true;
            }
        }
    }

    async fn wait_flow(
        &self,
        progress: &impl Fn(&str),
        baseline: &[String],
        uploads: &[String],
        want: usize,
        agent: bool,
    ) -> Result<Vec<String>, FlowError> {
        let sent = Instant::now();
        let mut tracker = Tracker::default();
        let mut errors = 0;
        loop {
            sleep(POLL).await;
            let state = match self.grid_state().await {
                Ok(state) => state,
                Err(error) => {
                    errors += 1;
                    if errors >= MAX_POLL_ERRORS {
                        return Err(error.into());
                    }
                    continue;
                }
            };
            errors = 0;
            let percent = state.progress.map(|p| format!(" {p}%")).unwrap_or_default();
            progress(&format!("gerando…{percent} {}s", sent.elapsed().as_secs()));
            let fresh = new_ids(&state, baseline, uploads, want);
            match tracker.observe(fresh, &state, want, sent.elapsed()) {
                // No tile yet in agent mode: a confirmation request is never given (ADR 0007).
                Outcome::Continue
                    if agent
                        && !tracker.seen()
                        && sent.elapsed() >= CONFIRM_AFTER
                        && self.agent_asks_confirmation().await? =>
                {
                    return Err(FlowError::new(ErrorKind::NoImage, CONFIRM_ASKED));
                }
                Outcome::Continue => {}
                Outcome::Done(ids) => return Ok(ids),
                Outcome::Failed(text) => {
                    return Err(FlowError::new(
                        ErrorKind::NoImage,
                        format!("o Flow não gerou a imagem: {}", clip(&text)),
                    ))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_and_messages() {
        assert!(page_state_script().contains("accounts.google.com"));
        assert_eq!(clip(&"x".repeat(900)).len(), FAILURE_MAX_CHARS);
        assert_eq!(
            timeout_message(Duration::from_secs(30)),
            "timeout: a geração passou de 30 s"
        );
    }

    #[test]
    fn an_image_identical_to_a_reference_is_an_echo() {
        let dir = tempfile::tempdir().unwrap();
        let reference = dir.path().join("ref-1-0123abcd.png");
        fs::write(&reference, b"reference bytes").unwrap();
        let references = [reference];
        let echo = vec![b"other".to_vec(), b"reference bytes".to_vec()];
        assert_eq!(echoes_a_reference(&echo, &references), Ok(true));
        assert_eq!(
            echoes_a_reference(&[b"reference byte".to_vec()], &references),
            Ok(false)
        );
        assert_eq!(echoes_a_reference(&echo, &[]), Ok(false), "no reference");
        let missing = [dir.path().join("gone.png")];
        assert!(echoes_a_reference(&echo, &missing)
            .unwrap_err()
            .starts_with("não consegui reler"));
    }
}
