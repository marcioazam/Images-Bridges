pub(crate) mod ax;
mod cdp;
pub(crate) mod human;
mod process;
mod warm;
mod xvfb;

pub(crate) use cdp::CdpEvent;
pub use process::{ensure_private_dir, lock_profile, run_login};
pub use warm::{close_on_exit, spawn_idle_closer, warm_browser_status, WarmBrowser};
pub use xvfb::{display_accepts, DEFAULT_SOCKET_DIR};

use crate::chatgpt::selectors;
use crate::config::{Config, Paths};
use crate::telemetry::{
    error::{ErrorKind, FlowError},
    trace::StepRecorder,
};
use cdp::CdpClient;
use human::Human;
use process::{
    get_json, launch_browser, reserve_port, sweep_profile, terminate_process_group, wait_for_json,
    LaunchOptions, LEADER_CLOSE_GRACE,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    process::Child,
    sync::{atomic::AtomicU32, Mutex, PoisonError},
    time::Duration,
};
use tokio::time::{sleep, Instant};
use tracing::{info, warn};
use xvfb::{ensure_display, systemctl_starter, DisplayTarget};

const START_TIMEOUT: Duration = Duration::from_secs(30);
const PAGE_READY_SETTLE: Duration = Duration::from_millis(100);
/// A reused tab loaded this long ago has finished loading its grid.
const SETTLED_AFTER: Duration = Duration::from_secs(5);

#[derive(Debug, Deserialize)]
struct CdpTarget {
    #[serde(rename = "type")]
    target_type: String,
    #[serde(rename = "webSocketDebuggerUrl")]
    websocket_url: Option<String>,
    url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PageState {
    pub url: String,
    pub title: String,
    pub logged_in: bool,
    /// A visible "Log in"/"Sign in" control (as opposed to a page that is still loading).
    #[serde(default)]
    pub login_prompt: bool,
}

pub struct BrowserSession {
    pub(crate) url: String,
    executable: PathBuf,
    pub(crate) paths: Paths,
    display: String,
    xvfb_wait: Duration,
    child: Option<Child>,
    cdp: Option<CdpClient>,
    /// Per-step durations of the call this session serves (shared with the call guard).
    pub(crate) steps: StepRecorder,
    /// Cursor and random source of the human pacing (`human.rs`).
    human: Mutex<Human>,
    /// NanoBanana only (`warm.rs`, ADR 0012): how long the browser stays open after a call;
    /// `None` for every other session, which closes it with the call.
    flow_idle: Option<Duration>,
    /// The warm browser this call launched or reused, as the state file records it.
    warm: Option<warm::WarmState>,
    /// When the reused tab was loaded, to know if its grid has settled.
    page_loaded: Option<Instant>,
    /// Escapes this call pressed at Flow announcement modals (`flow/selectors/modal.rs`).
    pub(crate) modal_escapes: AtomicU32,
}

impl BrowserSession {
    pub fn new(config: &Config, paths: &Paths) -> Self {
        Self {
            url: config.chatgpt_url.clone(),
            executable: config.browser_executable.clone(),
            paths: paths.clone(),
            display: config.display.clone(),
            xvfb_wait: config.xvfb_wait,
            child: None,
            cdp: None,
            steps: StepRecorder::default(),
            human: Mutex::new(Human::new()),
            flow_idle: None,
            warm: None,
            page_loaded: None,
            modal_escapes: AtomicU32::new(0),
        }
    }

    pub fn with_steps(mut self, steps: StepRecorder) -> Self {
        self.steps = steps;
        self
    }

    /// Loads `url` instead of the ChatGPT one (the NanoBanana provider opens Google Flow).
    pub fn with_url(mut self, url: &str) -> Self {
        url.clone_into(&mut self.url);
        self
    }

    /// Marks the session as the NanoBanana one: its browser stays open for `idle` after a
    /// successful call (ADR 0012), and zero closes it with every call.
    pub fn with_flow_idle(mut self, idle: Duration) -> Self {
        self.flow_idle = Some(idle);
        self
    }

    /// Launches Chrome, attaches to its page and loads the configured URL; on failure the
    /// browser is closed before the error returns. Steps: xvfb, chrome_start, page_load.
    pub async fn start(&mut self) -> Result<(), FlowError> {
        let result = self.start_inner().await;
        if result.is_err() {
            self.close();
        }
        result
    }

    async fn start_inner(&mut self) -> Result<(), FlowError> {
        let steps = self.steps.clone();
        if !self.executable.is_file() {
            return Err(FlowError::new(
                ErrorKind::ChromeStart,
                format!(
                    "Browser executable not found: {}",
                    self.executable.display()
                ),
            ));
        }
        let stale = sweep_profile(&self.paths.chrome_profile);
        if stale > 0 {
            warn!(
                stale,
                "killed a browser left on the profile before launching"
            );
        }
        steps
            .run(
                "xvfb",
                ensure_display(
                    &self.display,
                    self.xvfb_wait,
                    std::path::Path::new(DEFAULT_SOCKET_DIR),
                    systemctl_starter,
                ),
            )
            .await?;
        let websocket_url = steps
            .run("chrome_start", async {
                self.launch()
                    .await
                    .map_err(|message| FlowError::new(ErrorKind::ChromeStart, message))
            })
            .await?;
        steps
            .run("page_load", self.attach_and_load(&websocket_url))
            .await
    }

    /// Spawns Chrome and waits for its CDP endpoint; returns the page's websocket URL.
    async fn launch(&mut self) -> Result<String, String> {
        let port = reserve_port().await?;
        let child = launch_browser(&LaunchOptions {
            executable: &self.executable,
            paths: &self.paths,
            url: &self.url,
            cdp_port: Some(port),
            display: DisplayTarget::Dedicated(self.display.clone()),
        })?;
        self.child = Some(child);
        self.record_launch(port);
        wait_for_json::<Value>(port, "/json/version", self.child_mut()?).await?;
        let targets: Vec<CdpTarget> = wait_for_json(port, "/json/list", self.child_mut()?).await?;
        targets
            .iter()
            .find(|target| target.target_type == "page")
            .and_then(|target| target.websocket_url.clone())
            .ok_or_else(|| "Browser CDP exposed no controllable page".to_owned())
    }

    async fn attach_and_load(&mut self, websocket_url: &str) -> Result<(), String> {
        info!("connected to the browser page");
        let cdp = CdpClient::connect(websocket_url).await?;
        cdp.call("Runtime.enable", json!({})).await?;
        cdp.call("Log.enable", json!({})).await?;
        cdp.call("Page.enable", json!({})).await?;
        self.cdp = Some(cdp);
        let url = self.url.clone();
        self.navigate(&url).await
    }

    fn warm_enabled(&self) -> bool {
        self.flow_idle.is_some_and(|idle| !idle.is_zero())
    }

    /// The tab was reused and loaded long ago: its grid has settled.
    pub(crate) fn page_settled(&self) -> bool {
        self.page_loaded
            .is_some_and(|loaded| loaded.elapsed() >= SETTLED_AFTER)
    }

    /// NanoBanana start, the profile lock held: the warm browser when the state names one (step
    /// `reuse`), else a cold launch that records itself. A browser that does not answer is
    /// closed and replaced in the same call.
    pub async fn start_warm(&mut self) -> Result<(), FlowError> {
        if self.warm_enabled() {
            if self.reuse_warm().await {
                return Ok(());
            }
        } else if self.flow_idle.is_some() {
            // Nothing is kept warm: the cold start sweeps whatever runs on the profile.
            warm::erase_state(&self.paths);
        }
        self.start().await
    }

    async fn reuse_warm(&mut self) -> bool {
        let Some(state) = warm::read_state(&self.paths) else {
            return false;
        };
        if !warm::is_browser(&state, &self.paths.chrome_profile) {
            warn!(
                pid = state.pid,
                "the warm browser state names no browser of this profile; starting cold"
            );
            warm::erase_state(&self.paths);
            return false;
        }
        let steps = self.steps.clone();
        match steps.run("reuse", self.attach_warm(&state)).await {
            Ok(()) => {
                info!(pid = state.pid, "reusing the warm browser");
                self.warm = Some(state);
                true
            }
            Err(error) => {
                warn!(
                    pid = state.pid,
                    error = %error.message,
                    "the warm browser did not answer; closing it and starting cold"
                );
                self.cdp = None;
                warm::close_warm(&self.paths, &state, LEADER_CLOSE_GRACE);
                false
            }
        }
    }

    /// Connects to the project tab of the running browser, takes it back to the project if it
    /// left, closes loose menus (Escape) and puts the cursor where the last call left it.
    async fn attach_warm(&mut self, state: &warm::WarmState) -> Result<(), String> {
        let _: Value = get_json(state.port, "/json/version").await?;
        let targets: Vec<CdpTarget> = get_json(state.port, "/json/list").await?;
        let websocket_url = warm::pick_page(&targets, &self.url)
            .ok_or_else(|| "Browser CDP exposed no controllable page".to_owned())?;
        let cdp = CdpClient::connect(&websocket_url).await?;
        for domain in ["Runtime", "Log", "Page"] {
            cdp.call(&format!("{domain}.enable"), json!({})).await?;
        }
        self.cdp = Some(cdp.clone());
        let href = cdp.evaluate("location.href").await?;
        if href
            .as_str()
            .is_some_and(|href| warm::same_project(href, &self.url))
        {
            // `performance.now()` counts from the navigation: how long ago the page loaded.
            let age = cdp.evaluate("performance.now()").await?;
            let age = Duration::try_from_secs_f64(age.as_f64().unwrap_or(0.0) / 1000.0);
            self.page_loaded = Instant::now().checked_sub(age.unwrap_or_default());
        } else {
            let url = self.url.clone();
            self.navigate(&url).await?;
            self.page_loaded = Some(Instant::now());
        }
        for kind in ["keyDown", "keyUp"] {
            cdp.call(
                "Input.dispatchKeyEvent",
                json!({"type": kind, "key": "Escape", "code": "Escape", "windowsVirtualKeyCode": 27}),
            )
            .await?;
        }
        if let (Some(x), Some(y)) = (state.cursor_x, state.cursor_y) {
            if x.is_finite() && y.is_finite() {
                self.human
                    .get_mut()
                    .unwrap_or_else(PoisonError::into_inner)
                    .restore_cursor((x, y));
            }
        }
        Ok(())
    }

    /// A cold launch of a warm-enabled session records itself at once: a process that dies
    /// mid-call leaves a browser the next `serve` can find and close.
    fn record_launch(&mut self, port: u16) {
        let Some(pid) = self
            .child
            .as_ref()
            .map(Child::id)
            .filter(|_| self.warm_enabled())
        else {
            return;
        };
        let state = warm::WarmState::launched(pid, port);
        match warm::write_state(&self.paths, &state) {
            Ok(()) => self.warm = Some(state),
            Err(error) => {
                warn!(%error, "the warm browser is not recorded; it closes with this call")
            }
        }
    }

    /// A successful call leaves the warm browser open for the next one: the CDP connection goes,
    /// the time and the cursor are recorded, and the `Child` of a browser this process launched
    /// moves to the slot that keeps `close` from killing it. Anything else closes with the call.
    pub(crate) fn release_warm(&mut self) {
        let Some(mut state) = self.warm.take() else {
            return self.close();
        };
        state.last_used_ms = warm::now_ms();
        let cursor = self
            .human
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .position();
        if let Some((x, y)) = cursor {
            (state.cursor_x, state.cursor_y) = (Some(x), Some(y));
        }
        if let Err(error) = warm::write_state(&self.paths, &state) {
            warn!(%error, "could not record the warm browser; closing it");
            self.warm = Some(state);
            return self.close();
        }
        self.cdp = None;
        self.page_loaded = None;
        if let Some(child) = self.child.take() {
            warm::keep_launched(child);
        }
    }

    fn child_mut(&mut self) -> Result<&mut Child, String> {
        self.child
            .as_mut()
            .ok_or_else(|| "Browser process handle was lost".to_owned())
    }

    pub(crate) fn cdp(&self) -> Result<CdpClient, String> {
        self.cdp
            .clone()
            .ok_or_else(|| "Browser CDP is not connected".to_owned())
    }

    pub async fn evaluate(&self, expression: &str) -> Result<Value, String> {
        self.cdp()?.evaluate(expression).await
    }

    pub fn client(&self) -> Result<CdpClient, String> {
        self.cdp()
    }

    pub async fn navigate(&mut self, target_url: &str) -> Result<(), String> {
        let cdp = self.cdp()?;
        cdp.call("Page.navigate", json!({"url": target_url}))
            .await?;
        let deadline = Instant::now() + START_TIMEOUT;
        while Instant::now() < deadline {
            if let Ok(Value::String(state)) = cdp.evaluate("document.readyState").await {
                if state == "complete" {
                    sleep(PAGE_READY_SETTLE).await;
                    return Ok(());
                }
            }
            sleep(Duration::from_millis(100)).await;
        }
        Err("The page did not finish loading in time".to_owned())
    }

    pub async fn page_state(&self) -> Result<PageState, String> {
        let value = self.evaluate(selectors::PAGE_STATE_SCRIPT).await?;
        serde_json::from_value(value)
            .map_err(|error| format!("Could not read ChatGPT page state: {error}"))
    }

    /// Closes everything this session holds and erases the warm state, whoever launched the
    /// browser (a failed or cancelled NanoBanana call, A3).
    pub fn close(&mut self) {
        self.cdp = None;
        self.page_loaded = None;
        self.human
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .forget_cursor();
        let warm = self.warm.take();
        if let Some(mut child) = self.child.take() {
            terminate_process_group(&mut child);
            let leftovers = sweep_profile(&self.paths.chrome_profile);
            if leftovers > 0 {
                warn!(leftovers, "killed browser processes left on the profile");
            }
        } else if let Some(state) = &warm {
            // A browser reused from the state file: it may belong to another process.
            warm::close_warm(&self.paths, state, LEADER_CLOSE_GRACE);
        }
        if warm.is_some() {
            warm::erase_state(&self.paths);
        }
    }
}

impl Drop for BrowserSession {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::warm::tests::{gone, paths_in, reap, stand_in, state};
    use super::*;
    use serial_test::serial;
    use std::{fs, path::Path};

    fn session(paths: &Paths, idle: Option<Duration>) -> BrowserSession {
        let config = Config::from_env().expect("the default configuration");
        let session = BrowserSession::new(&config, paths);
        match idle {
            Some(idle) => session.with_flow_idle(idle),
            None => session,
        }
    }

    const WARM: Option<Duration> = Some(Duration::from_secs(60));

    #[test]
    fn only_a_nanobanana_session_with_an_idle_time_is_warm() {
        let root = tempfile::tempdir().unwrap();
        let paths = paths_in(root.path());
        assert!(!session(&paths, None).warm_enabled(), "the GPT session");
        assert!(!session(&paths, Some(Duration::ZERO)).warm_enabled());
        assert!(session(&paths, WARM).warm_enabled());
    }

    #[test]
    fn the_grid_has_settled_five_seconds_after_the_tab_loaded() {
        let root = tempfile::tempdir().unwrap();
        let mut warm = session(&paths_in(root.path()), WARM);
        assert!(!warm.page_settled(), "a page not reused");
        warm.page_loaded = Instant::now().checked_sub(Duration::from_secs(6));
        assert!(warm.page_settled());
        warm.page_loaded = Some(Instant::now());
        assert!(!warm.page_settled(), "a page that just loaded");
    }

    /// The launched browser, as a stand-in, owned by the session of a warm-enabled call.
    fn launched(root: &Path, idle: Option<Duration>) -> (Paths, BrowserSession, u32) {
        let paths = paths_in(root);
        fs::create_dir_all(&paths.home).unwrap();
        let mut session = session(&paths, idle);
        let child = stand_in(&paths.chrome_profile, true);
        let pid = child.id();
        session.child = Some(child);
        session.record_launch(4321);
        (paths, session, pid)
    }

    #[test]
    fn only_a_warm_enabled_launch_is_recorded() {
        for idle in [None, Some(Duration::ZERO)] {
            let root = tempfile::tempdir().unwrap();
            let (paths, mut session, pid) = launched(root.path(), idle);
            assert_eq!(warm::read_state(&paths), None);
            assert!(session.warm.is_none());
            session.close();
            assert!(gone(pid));
        }
        let root = tempfile::tempdir().unwrap();
        let (paths, mut session, pid) = launched(root.path(), WARM);
        let recorded = warm::read_state(&paths).expect("the launch is recorded at once");
        assert_eq!(
            (recorded.pid, recorded.pgid, recorded.port),
            (pid, pid, 4321)
        );
        assert_eq!(session.warm, Some(recorded));
        session.close();
    }

    #[test]
    fn a_failed_call_closes_the_launched_browser_and_erases_the_state() {
        let root = tempfile::tempdir().unwrap();
        let (paths, mut session, pid) = launched(root.path(), WARM);
        session.close();
        assert!(gone(pid));
        assert_eq!(warm::read_state(&paths), None);
        assert!(session.warm.is_none() && session.child.is_none());
    }

    #[test]
    #[serial]
    fn a_successful_call_leaves_the_browser_open_with_its_time_and_cursor() {
        let root = tempfile::tempdir().unwrap();
        let (paths, mut session, pid) = launched(root.path(), WARM);
        let launched_at = warm::read_state(&paths).unwrap();
        session
            .human
            .get_mut()
            .unwrap()
            .restore_cursor((11.5, 22.0));
        std::thread::sleep(Duration::from_millis(5));
        session.release_warm();
        drop(session);
        let kept = warm::read_state(&paths).expect("the state stays");
        assert_eq!((kept.pid, kept.started_ms), (pid, launched_at.started_ms));
        assert!(kept.last_used_ms > launched_at.last_used_ms);
        assert_eq!((kept.cursor_x, kept.cursor_y), (Some(11.5), Some(22.0)));
        assert!(
            warm::is_browser(&kept, &paths.chrome_profile),
            "still running"
        );
        // Its `Child` waits in the process-wide slot; closing the state takes it from there.
        warm::close_warm(&paths, &kept, Duration::from_secs(5));
        assert!(gone(pid));
        assert_eq!(warm::read_state(&paths), None);
    }

    #[test]
    fn a_reused_browser_closes_through_its_state() {
        let root = tempfile::tempdir().unwrap();
        let paths = paths_in(root.path());
        fs::create_dir_all(&paths.home).unwrap();
        let foreign = stand_in(&paths.chrome_profile, true);
        let reused = state(foreign.id());
        warm::write_state(&paths, &reused).unwrap();
        let mut reusing = session(&paths, WARM);
        reusing.warm = Some(reused);
        reusing.close();
        assert!(gone(foreign.id()));
        assert_eq!(warm::read_state(&paths), None);
        reap(foreign);
    }

    #[test]
    fn a_release_that_cannot_record_closes_the_browser() {
        let root = tempfile::tempdir().unwrap();
        let paths = paths_in(root.path());
        let mut recording = session(&paths, WARM);
        let child = stand_in(&paths.chrome_profile, true);
        let pid = child.id();
        recording.child = Some(child);
        recording.warm = Some(state(pid));
        // The home directory does not exist: the state cannot be written.
        recording.release_warm();
        assert!(gone(pid));
        assert!(recording.warm.is_none() && recording.child.is_none());
        // A session with nothing to keep warm just closes.
        session(&paths, None).release_warm();
    }
}
