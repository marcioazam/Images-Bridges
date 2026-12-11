pub(crate) mod ax;
mod cdp;
mod process;
mod xvfb;

pub(crate) use cdp::CdpEvent;
pub use process::{ensure_private_dir, lock_profile, run_login};
pub use xvfb::{display_accepts, DEFAULT_SOCKET_DIR};

use crate::chatgpt::selectors;
use crate::config::{Config, Paths};
use crate::telemetry::{
    error::{ErrorKind, FlowError},
    trace::StepRecorder,
};
use cdp::CdpClient;
use process::{
    launch_browser, reserve_port, sweep_profile, terminate_process_group, wait_for_json,
    LaunchOptions,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{path::PathBuf, process::Child, time::Duration};
use tokio::time::{sleep, Instant};
use tracing::{info, warn};
use xvfb::{ensure_display, systemctl_starter, DisplayTarget};

const START_TIMEOUT: Duration = Duration::from_secs(30);
const PAGE_READY_SETTLE: Duration = Duration::from_millis(100);

#[derive(Debug, Deserialize)]
struct CdpTarget {
    #[serde(rename = "type")]
    target_type: String,
    #[serde(rename = "webSocketDebuggerUrl")]
    websocket_url: Option<String>,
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

    pub fn close(&mut self) {
        self.cdp = None;
        if let Some(mut child) = self.child.take() {
            terminate_process_group(&mut child);
            let leftovers = sweep_profile(&self.paths.chrome_profile);
            if leftovers > 0 {
                warn!(leftovers, "killed browser processes left on the profile");
            }
        }
    }
}

impl Drop for BrowserSession {
    fn drop(&mut self) {
        self.close();
    }
}
