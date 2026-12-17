//! Google Flow selectors and scripts (docs/flow-element-map.md, live map of 2026-12-11).
//! Every element has a css-side finder and an accessibility-tree fallback (role + name); the
//! send button also has Enter. Labels cover the pt-BR UI and its English twin.

use crate::browser::{ax, human::Wheel, human::WheelState, BrowserSession};
use crate::chatgpt::selectors::Strategy;
use crate::telemetry::error::{ErrorKind, FlowError};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;
use tokio::time::{sleep, Instant};
use tracing::warn;

pub(super) mod agent;
mod cover;
mod modal;

const POLL: Duration = Duration::from_millis(250);
/// Re-check of an element that is there but covered (a menu still animating open).
pub(super) const SETTLE_POLL: Duration = Duration::from_millis(50);
/// The accessibility tree is only walked once css had this long (or half the wait).
const ARIA_GRACE: Duration = Duration::from_millis(1200);
/// Glides one click makes before it stops chasing a target that keeps moving.
const MAX_GLIDES: u32 = 6;
/// Polls that found the element but could not press it before the click aims at its exact
/// center again (the random landing may sit on a covered corner).
const RELAND_WAITS: u32 = 10;
/// Polls with the element off screen and no scroller to turn before scrolling by script.
const UNPLACED_WAITS: u32 = 8;
/// Landing offset of the exact center.
pub(super) const CENTER: (f64, f64) = (0.0, 0.0);
pub(super) const COMPOSER_CSS: &str = r#"div.ProseMirror[contenteditable="true"][role="textbox"], [contenteditable="true"][role="textbox"]"#;

/// Helpers in scope of every finder and state script.
const PRELUDE: &str = r#"const visible = (e) => { if (!e || !e.isConnected) return false; const s = getComputedStyle(e); const r = e.getBoundingClientRect(); return s.display !== 'none' && s.visibility !== 'hidden' && r.width > 0 && r.height > 0; };
const norm = (t) => (t || '').replace(/\s+/g, ' ').trim();
const text = (e) => { if (!e) return ''; const c = e.cloneNode(true); c.querySelectorAll('mat-icon, .material-icons, .material-symbols-outlined, .google-symbols').forEach((i) => i.remove()); return norm(c.textContent); };
const label = (e) => norm(text(e).replace(/^\p{Extended_Pictographic}\s*/u, ''));
const firstVisible = (selector) => [...document.querySelectorAll(selector)].find(visible) || null;
const overlay = (selector) => [...document.querySelectorAll(`.cdk-overlay-pane ${selector}, [role=menu] ${selector}`)].filter(visible);
const icon = (e) => norm(e && e.querySelector('mat-icon')?.textContent);"#;

/// Wraps `body` (a function body using the prelude) into an expression.
pub(super) fn script(body: &str) -> String {
    format!("(() => {{\n{PRELUDE}\n{body}\n}})()")
}

/// What `locate` looks for: a css-side finder (a JS expression returning the element or
/// null) and the accessibility fallback.
#[derive(Debug, Clone)]
pub(super) struct Find<'a> {
    pub name: &'static str,
    pub css: String,
    pub role: &'static str,
    pub names: &'a [&'a str],
    /// The accessible name only has to contain one of `names`.
    pub contains: bool,
}

/// Fixed elements of the project page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Composer,
    Send,
    Settings,
    ModelPicker,
    AspectPicker,
    AddMenu,
    Upload,
    Agent,
    Clear,
    Consent,
    Include,
    DownloadItem,
    ToastDismiss,
    TourSkip,
    AgentSettings,
}

fn selector(css: &str) -> String {
    format!("firstVisible({})", Value::from(css))
}

impl Target {
    #[cfg(test)]
    pub const ALL: [Self; 15] = [
        Self::Composer,
        Self::Send,
        Self::Settings,
        Self::ModelPicker,
        Self::AspectPicker,
        Self::AddMenu,
        Self::Upload,
        Self::Agent,
        Self::Clear,
        Self::Consent,
        Self::Include,
        Self::DownloadItem,
        Self::ToastDismiss,
        Self::TourSkip,
        Self::AgentSettings,
    ];

    pub fn find(self) -> Find<'static> {
        let (name, css, role, names, contains): (_, String, _, &'static [&'static str], _) =
            match self {
                Self::Composer => (
                    "composer",
                    selector(COMPOSER_CSS),
                    "textbox",
                    &["O que você quer criar?", "What do you want to create?"],
                    false,
                ),
                Self::Send => (
                    "send",
                    selector(r#"button.generate-icon-button[type="submit"], button[aria-label="Iniciar geração"], button[aria-label="Start generating"]"#),
                    "button",
                    &["Iniciar geração", "Start generating", "Generate"],
                    false,
                ),
                Self::Settings => (
                    "settings",
                    selector(r#"button.settings-trigger-button, button[aria-label="Gatilho de configurações"], button[aria-label="Settings trigger"]"#),
                    "button",
                    &["Gatilho de configurações", "Settings trigger"],
                    false,
                ),
                Self::ModelPicker => (
                    "model_picker",
                    selector(r#"button[aria-label="Selecionar família de modelos"], button[aria-label="Select model family"]"#),
                    "button",
                    &["Selecionar família de modelos", "Select model family"],
                    false,
                ),
                Self::AspectPicker => (
                    "aspect_picker",
                    selector(r#"button.aspect-ratio-menu-trigger, button[aria-label^="Proporção:"], button[aria-label^="Aspect ratio:"]"#),
                    "button",
                    &["Proporção:", "Aspect ratio:"],
                    true,
                ),
                Self::AddMenu => (
                    "add_menu",
                    selector(r#"button.add-menu-trigger, button[aria-label="Adicionar elementos à caixa de comando"]"#),
                    "button",
                    &["Adicionar elementos à caixa de comando", "Add elements to the prompt box"],
                    false,
                ),
                Self::Upload => (
                    "upload",
                    "firstVisible('button.sidebar-upload-btn') || [...document.querySelectorAll('.cdk-overlay-pane button, button')].find((b) => visible(b) && icon(b) === 'upload') || null".to_owned(),
                    "button",
                    &["Fazer upload", "Enviar arquivo", "Upload"],
                    true,
                ),
                Self::Agent => (
                    "agent_toggle",
                    selector(r#"button.switch[aria-label="Agente do Flow"], button[aria-label="Agente do Flow"], button[aria-label="Flow agent"]"#),
                    "button",
                    &["Agente do Flow", "Flow agent"],
                    false,
                ),
                Self::Clear => (
                    "clear_prompt",
                    selector(r#"button[aria-label="Apagar comando"], button[aria-label="Clear prompt"]"#),
                    "button",
                    &["Apagar comando", "Clear prompt"],
                    false,
                ),
                Self::Consent => (
                    "consent_agree",
                    "firstVisible('mat-dialog-container button[cdkfocusinitial]') || [...document.querySelectorAll('mat-dialog-container button, [role=dialog] button')].find((b) => visible(b) && /^(concordo|i agree|agree)$/i.test(text(b))) || null".to_owned(),
                    "button",
                    &["Concordo", "I agree"],
                    false,
                ),
                Self::Include => (
                    "include_in_prompt",
                    "[...document.querySelectorAll('button.detail-add-to-prompt-btn')].find((b) => visible(b) && !b.disabled) || null".to_owned(),
                    "button",
                    &["Incluir no comando", "Include in prompt", "Add to prompt"],
                    true,
                ),
                Self::DownloadItem => (
                    "download_item",
                    "overlay('[role=menuitem]').find((e) => icon(e) === 'download' || /download/i.test(text(e))) || null".to_owned(),
                    "menuitem",
                    &["download"],
                    true,
                ),
                // The "download complete" notice (a Material snack bar) and its dismiss button.
                Self::ToastDismiss => (
                    "toast_dismiss",
                    "[...document.querySelectorAll('mat-snack-bar-container button, .mat-mdc-snack-bar-container button')].find((b) => visible(b) && /^(dispensar|dismiss)$/i.test(text(b))) || null".to_owned(),
                    "button",
                    &["Dispensar", "Dismiss"],
                    false,
                ),
                // The onboarding tour's skip button (cover.rs).
                Self::TourSkip => (cover::TOUR_SKIP, cover::skip_css(), "button", &cover::SKIP_NAMES, false),
                // The agent composer's settings button (agent.rs).
                Self::AgentSettings => (agent::AGENT_SETTINGS, agent::settings_css(), "button", &agent::SETTINGS_NAMES, true),
            };
        Find {
            name,
            css,
            role,
            names,
            contains,
        }
    }
}

/// A `button[role=radio]` of the settings popover whose text (icons removed) is one of `labels`.
pub(super) fn radio<'a>(name: &'static str, labels: &'a [&'a str]) -> Find<'a> {
    Find {
        name,
        css: format!(
            "[...document.querySelectorAll('flow-toggles button[role=radio], button[role=radio]')].find((e) => visible(e) && {}.includes(text(e))) || null",
            Value::from(labels)
        ),
        role: "radio",
        names: labels,
        contains: true,
    }
}

/// The model picker entry whose first line (🍌 removed) is `model`.
pub(super) fn model_item<'a>(names: &'a [&'a str]) -> Find<'a> {
    let wanted = Value::from(names[0].to_lowercase());
    Find {
        name: "model_item",
        css: format!(
            "overlay('[role=menuitem]').find((e) => {{ const l = label(e).toLowerCase(); return l === {wanted} || l.startsWith({wanted} + ' '); }}) || null"
        ),
        role: "menuitem",
        names,
        contains: true,
    }
}

/// The aspect-ratio menu entry starting with `ratio` ("16:9 Widescreen").
pub(super) fn aspect_item<'a>(names: &'a [&'a str]) -> Find<'a> {
    Find {
        name: "aspect_item",
        css: format!(
            "overlay('[role=menuitemradio]').find((e) => text(e).split(' ')[0] === {}) || null",
            Value::from(names[0])
        ),
        role: "menuitemradio",
        names,
        contains: true,
    }
}

/// The picker entry of an uploaded file (its name is unique per call).
pub(super) fn asset_item<'a>(names: &'a [&'a str]) -> Find<'a> {
    Find {
        name: "asset_item",
        css: format!(
            "[...document.querySelectorAll('button.asset-item, [role=option]')].find((e) => visible(e) && (e.innerText || '').includes({})) || null",
            Value::from(names[0])
        ),
        role: "option",
        names,
        contains: true,
    }
}

/// Item of the "Fazer o download" submenu: the original or an upscale (`1K`/`2K`/`4K`).
pub(super) fn size_item<'a>(names: &'a [&'a str], original: bool) -> Find<'a> {
    let test = if original {
        "/original/i.test(text(e))".to_owned()
    } else {
        format!(
            "text(e).toUpperCase().startsWith({})",
            Value::from(names[0])
        )
    };
    Find {
        name: "download_size",
        css: format!("overlay('[role=menuitem]').find((e) => {test}) || null"),
        role: "menuitem",
        names,
        contains: true,
    }
}

/// `reach(element, fx, fy)`: the landing point (`fx`, `fy` are fractions of the element's size
/// from its center) and whether the page shows it there. The visible box is the window cut by
/// the element's vertically scrollable ancestors, up to a fixed one; `wheel` is the innermost of
/// those the point lies above or below, with the way to turn the wheel. Nothing here scrolls.
pub(super) const REACH: &str = r#"const reach = (element, fx, fy) => {
  const r = element.getBoundingClientRect();
  const x = r.left + r.width * (0.5 + fx), y = r.top + r.height * (0.5 + fy);
  let box = { left: 0, top: 0, right: innerWidth, bottom: innerHeight }, wheel = null;
  for (let node = element; node && node !== document.documentElement; node = node.parentElement) {
    const style = getComputedStyle(node);
    if (node !== element && ['auto', 'scroll'].includes(style.overflowY) && node.scrollHeight > node.clientHeight) {
      const b = node.getBoundingClientRect();
      box = { left: Math.max(box.left, b.left), top: Math.max(box.top, b.top), right: Math.min(box.right, b.right), bottom: Math.min(box.bottom, b.bottom) };
      if (!wheel && (y < b.top || y > b.bottom)) wheel = { left: Math.max(0, b.left), top: Math.max(0, b.top), right: Math.min(innerWidth, b.right), bottom: Math.min(innerHeight, b.bottom), down: y > b.bottom };
    }
    if (style.position === 'fixed') break;
  }
  const placed = r.width > 0 && r.height > 0 && x >= box.left && x <= box.right && y >= box.top && y <= box.bottom;
  return { x, y, placed, wheel: placed ? null : wheel };
};"#;

/// Landing point of the element `finder` returns, with its state attributes; nothing is
/// scrolled (the wheel does that, `human.rs`). `placed`: the point is inside what the page
/// shows. `hittable`: a click on the point lands on the element (or inside it), the element is
/// fully opaque and nothing on it or its ancestors is animating (finite animations on the
/// document timeline; endless spinners and scroll-driven ones do not count). An opening
/// Material menu first renders opaque and hit-testable with its exit animation still set
/// (~1–20 ms), then scales in from opacity 0 and ignores the pointer (~25–180 ms): a click in
/// any of these windows is lost (real Flow, 2026-12-11).
#[derive(Debug, Clone, Deserialize)]
pub(super) struct Hit {
    pub x: f64,
    pub y: f64,
    pub hittable: bool,
    #[serde(default)]
    pub disabled: bool,
    pub pressed: Option<String>,
    #[serde(default = "yes")]
    pub placed: bool,
    /// Where to turn the wheel to bring an element that is not `placed` into view.
    #[serde(default)]
    pub wheel: Option<Wheel>,
}

fn yes() -> bool {
    true
}

fn point_script(finder: &str, (fx, fy): (f64, f64)) -> String {
    script(&format!(
        r#"let element = null;
try {{ element = {finder}; }} catch (error) {{ element = null; }}
if (!element) return null;
{REACH}
const {{ x, y, placed, wheel }} = reach(element, {fx}, {fy});
const at = document.elementFromPoint(x, y);
let opacity = 1, moving = false;
for (let node = element; node; node = node.parentElement) {{
  opacity *= Number(getComputedStyle(node).opacity);
  moving ||= node.getAnimations().some((a) => a.playState === 'running' && a.timeline === document.timeline && Number.isFinite(a.effect?.getComputedTiming().endTime));
}}
return {{ x, y, placed, wheel, hittable: !!at && element.contains(at) && opacity >= 0.99 && !moving, disabled: !!(element.disabled || element.getAttribute('aria-disabled') === 'true'), pressed: element.getAttribute('aria-pressed') }};"#
    ))
}

/// The registered fallback when the wheel cannot bring the element of `finder` into view.
fn scroll_into_view(finder: &str) -> String {
    script(&format!(
        r#"let element = null;
try {{ element = {finder}; }} catch (error) {{ element = null; }}
if (element) element.scrollIntoView({{ block: 'center', inline: 'center' }});
return !!element;"#
    ))
}

/// Clicks a person decides on after looking at the screen get a reaction pause first (the
/// follow-ups inside one popover, and clicks into the composer, do not).
fn deliberate(name: &str) -> bool {
    matches!(
        name,
        "settings"
            | "model_item"
            | "aspect_item"
            | "download_item"
            | "download_size"
            | "send"
            | "tile_menu"
    )
}

fn not_found(name: &str) -> FlowError {
    FlowError::new(
        ErrorKind::ElementNotFound,
        format!("elemento `{name}` não encontrado no Flow (estratégias tentadas: css, aria)"),
    )
}

/// The element is there but never took a click within the wait (covered or animating).
pub(super) fn covered(name: &str) -> FlowError {
    FlowError::new(
        ErrorKind::ElementNotFound,
        format!("elemento `{name}` coberto ou em animação no Flow: o clique não chegaria nele"),
    )
}

/// How one click is going: where it aims and what it has done so far.
#[derive(Debug)]
pub(super) struct Approach {
    /// Landing offset from the element's center, in fractions of its size.
    pub landing: (f64, f64),
    /// The element only takes the pointer while hovered (a tile's buttons): the cursor goes to
    /// it even before it does, and comes back when it leaves.
    hover: bool,
    glides: u32,
    /// Polls that found the element but could not press it.
    waits: u32,
    wheel: WheelState,
    scripted: bool,
}

impl Approach {
    pub(super) fn new(landing: (f64, f64)) -> Self {
        Self {
            landing,
            hover: false,
            glides: 0,
            waits: 0,
            wheel: WheelState::default(),
            scripted: false,
        }
    }

    pub(super) fn hovering(landing: (f64, f64)) -> Self {
        Self {
            hover: true,
            ..Self::new(landing)
        }
    }
}

/// What one look at an element led to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Pressed and released.
    Pressed,
    /// The cursor or the page moved; the time that took does not count against the wait.
    Moved,
    /// Nothing to press yet.
    Waiting,
}

impl BrowserSession {
    /// One attempt aiming at the center: css, then (when `with_aria`) the accessibility tree.
    pub(super) async fn flow_find(
        &self,
        find: &Find<'_>,
        with_aria: bool,
    ) -> Result<Option<(Strategy, Hit)>, String> {
        self.flow_find_at(find, with_aria, CENTER).await
    }

    /// `flow_find` with the click aimed at `landing` (an offset from the center).
    pub(super) async fn flow_find_at(
        &self,
        find: &Find<'_>,
        with_aria: bool,
        landing: (f64, f64),
    ) -> Result<Option<(Strategy, Hit)>, String> {
        let value = self.evaluate(&point_script(&find.css, landing)).await?;
        if !value.is_null() {
            let hit = serde_json::from_value(value)
                .map_err(|error| format!("Could not read a click point: {error}"))?;
            return Ok(Some((Strategy::Css, hit)));
        }
        if !with_aria {
            return Ok(None);
        }
        let found = ax::find(&self.cdp()?, find.role, find.names, find.contains).await?;
        Ok(found.into_iter().next().map(|found| {
            let hit = Hit {
                x: found.point.0,
                y: found.point.1,
                hittable: true,
                disabled: false,
                pressed: found.pressed,
                placed: true,
                wheel: None,
            };
            (Strategy::Aria, hit)
        }))
    }

    /// Records the strategy that found `name`; a fallback logs a warning (css drifted).
    pub(super) fn note_flow_strategy(&self, name: &str, strategy: Strategy) {
        if self.steps.set_strategy(name, strategy.as_str()) && strategy != Strategy::Css {
            warn!(
                element = name,
                strategy = strategy.as_str(),
                "css selector missed; located by fallback"
            );
        }
    }

    /// Polls `flow_find` for up to `wait`; the error names the element.
    pub(super) async fn flow_locate(
        &self,
        find: &Find<'_>,
        wait: Duration,
    ) -> Result<Hit, FlowError> {
        self.flow_locate_at(find, wait, CENTER).await
    }

    /// `flow_locate` with the click aimed at `landing`.
    pub(super) async fn flow_locate_at(
        &self,
        find: &Find<'_>,
        wait: Duration,
        landing: (f64, f64),
    ) -> Result<Hit, FlowError> {
        let started = Instant::now();
        loop {
            let with_aria = started.elapsed() >= ARIA_GRACE.min(wait / 2);
            if let Some((strategy, hit)) = self.flow_find_at(find, with_aria, landing).await? {
                self.note_flow_strategy(find.name, strategy);
                return Ok(hit);
            }
            if started.elapsed() >= wait {
                return Err(not_found(find.name));
            }
            sleep(POLL).await;
        }
    }

    /// The wheel could not bring `what` into view: scroll it by script, as before the human
    /// pacing. Registered so it shows: a warning and the call's `scroll` strategy.
    pub(super) async fn scroll_fallback(&self, what: &str, expression: &str) -> Result<(), String> {
        warn!(
            what,
            "the wheel did not bring the target into view; scrolling by script"
        );
        self.steps.set_strategy("scroll", "programmatic");
        self.evaluate(expression).await.map(|_| ())
    }

    /// One step toward pressing the element `find` located as `hit`: bring it into view with the
    /// wheel, wait until it takes the pointer (D9), glide to the landing point and pause there,
    /// and press once the point test still holds at the landing (else it relocates).
    pub(super) async fn approach_step(
        &self,
        find: &Find<'_>,
        hit: &Hit,
        approach: &mut Approach,
    ) -> Result<Step, FlowError> {
        if !hit.placed {
            if let Some(wheel) = approach.wheel.turn(hit.wheel, (hit.x, hit.y)) {
                self.wheel_step(&wheel).await?;
                return Ok(Step::Moved);
            }
            approach.waits += 1;
            // The wheel gave up, or there is no scroller to turn: by script, once.
            if !approach.scripted && (hit.wheel.is_some() || approach.waits >= UNPLACED_WAITS) {
                approach.scripted = true;
                self.scroll_fallback(find.name, &scroll_into_view(&find.css))
                    .await?;
            }
            return Ok(Step::Waiting);
        }
        if !hit.hittable {
            if approach.hover && approach.glides < MAX_GLIDES && !self.cursor_near(hit.x, hit.y) {
                approach.glides += 1;
                self.glide_to(hit.x, hit.y).await?;
                return Ok(Step::Moved);
            }
            approach.waits += 1;
            if approach.waits == RELAND_WAITS {
                approach.landing = CENTER;
            }
            return Ok(Step::Waiting);
        }
        if !self.cursor_near(hit.x, hit.y) {
            if approach.glides >= MAX_GLIDES {
                return Ok(Step::Waiting);
            }
            approach.glides += 1;
            self.glide_to(hit.x, hit.y).await?;
            self.rest().await;
            return Ok(Step::Moved);
        }
        // Arrived while it was still settling (a hover): the rest is counted from the arrival.
        let rest = self.rest_left();
        if !rest.is_zero() {
            sleep(rest).await;
            return Ok(Step::Moved);
        }
        self.press_release().await?;
        Ok(Step::Pressed)
    }

    /// Human click on what `find` locates within `wait`: a reaction pause (deliberate clicks), the
    /// cursor gliding to a landing point inside the element, a short pause, the point test again
    /// at the landing, then press, hold and release. The `wait` counts only the time spent
    /// waiting for the element, not the cursor's trip. Css hits only get the point test: the
    /// accessibility fallback has none.
    pub(super) async fn flow_click(
        &self,
        find: &Find<'_>,
        wait: Duration,
    ) -> Result<Hit, FlowError> {
        if deliberate(find.name) {
            self.react().await;
        }
        let mut deadline = Instant::now() + wait;
        let mut approach = Approach::new(self.draw_landing());
        let mut tour = cover::TourWatch::default();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let hit = self.flow_locate_at(find, left, approach.landing).await?;
            let moving = Instant::now();
            match self.approach_step(find, &hit, &mut approach).await? {
                Step::Pressed => return Ok(hit),
                Step::Moved => deadline += moving.elapsed(),
                Step::Waiting => {
                    if Instant::now() >= deadline {
                        self.warn_covered(find.name, hit.x, hit.y).await;
                        return Err(covered(find.name));
                    }
                    // An onboarding tour or an announcement modal takes the pointer from the whole
                    // page: close it, keep waiting.
                    if tour.due(find.name, approach.waits) {
                        let started = Instant::now();
                        if self.uncover(&mut tour, (hit.x, hit.y)).await? {
                            deadline += started.elapsed();
                            continue;
                        }
                    }
                    sleep(SETTLE_POLL).await;
                }
            }
        }
    }

    /// Runs a prelude script and parses its JSON result.
    pub(super) async fn flow_eval<T: for<'de> Deserialize<'de>>(
        &self,
        body: &str,
    ) -> Result<T, String> {
        let value = self.evaluate(&script(body)).await?;
        serde_json::from_value(value)
            .map_err(|error| format!("Could not read the Flow page: {error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_target_has_css_and_aria_strategies() {
        let mut names = std::collections::BTreeSet::new();
        for target in Target::ALL {
            let find = target.find();
            assert!(!find.css.is_empty() && !find.names.is_empty(), "{target:?}");
            assert!(!find.role.is_empty(), "{target:?}");
            assert!(names.insert(find.name), "duplicate name {}", find.name);
        }
    }

    #[test]
    fn dynamic_finders_embed_their_values_as_json() {
        let radio = radio("count", &["x2"]);
        assert!(radio.css.contains(r#"["x2"]"#), "{}", radio.css);
        assert_eq!(radio.role, "radio");
        let model = model_item(&["Nano Banana 2.1"]);
        assert!(model.css.contains(r#""nano banana 2.1""#), "{}", model.css);
        let aspect = aspect_item(&["16:9"]);
        assert!(aspect.css.contains(r#"=== "16:9""#), "{}", aspect.css);
        let asset = asset_item(&["ref-1-'x.png"]);
        assert!(asset.css.contains(r#""ref-1-'x.png""#), "{}", asset.css);
        assert!(size_item(&["original"], true).css.contains("/original/i"));
        assert!(size_item(&["4K"], false)
            .css
            .contains(r#"startsWith("4K")"#));
    }

    #[test]
    fn scripts_carry_the_prelude_and_the_finder() {
        let point = point_script("firstVisible('x')", CENTER);
        assert!(point.starts_with("(() => {"));
        assert!(point.contains("const visible"));
        assert!(point.contains("element = firstVisible('x')"));
        // The click point is hit-tested, must be opaque and must not be animating: a covered,
        // fading or still-opening element is not clicked through.
        assert!(
            point.contains("hittable: !!at && element.contains(at) && opacity >= 0.99 && !moving")
        );
        assert!(point.contains(
            "a.timeline === document.timeline && Number.isFinite(a.effect?.getComputedTiming().endTime)"
        ));
        assert!(script("return 1;").ends_with("return 1;\n})()"));
        let error = not_found("send");
        assert_eq!(error.kind, ErrorKind::ElementNotFound);
        assert!(error.message.contains("`send`"));
        let error = covered("tile_menu");
        assert_eq!(error.kind, ErrorKind::ElementNotFound);
        assert!(error.message.starts_with("elemento `tile_menu` coberto"));
    }

    #[test]
    fn finding_a_click_point_never_scrolls() {
        // A7: the wheel scrolls (human.rs); locating only reads. The script fallback is its own
        // script, run by `scroll_fallback` once the wheel gave up.
        for script in [
            point_script("firstVisible('x')", (0.1, -0.2)),
            REACH.to_owned(),
        ] {
            for forbidden in ["scrollIntoView", "scrollTop", "scrollTo(", "scrollBy("] {
                assert!(!script.contains(forbidden), "{forbidden} in {script}");
            }
        }
        assert!(scroll_into_view("firstVisible('x')").contains("scrollIntoView"));
    }

    #[test]
    fn the_landing_point_is_aimed_inside_the_element() {
        let aimed = point_script("firstVisible('x')", (0.1, -0.2));
        assert!(aimed.contains("reach(element, 0.1, -0.2)"), "{aimed}");
        assert!(point_script("firstVisible('x')", CENTER).contains("reach(element, 0, 0)"));
        // The point is a fraction of the element's size from its center, and counts as placed only
        // inside the window cut by the scrollers it sits in; a fixed ancestor ends the walk.
        assert!(REACH.contains("0.5 + fx") && REACH.contains("0.5 + fy"));
        assert!(REACH.contains("style.position === 'fixed'"));
        assert!(REACH.contains("['auto', 'scroll'].includes(style.overflowY)"));
    }

    #[test]
    fn a_hit_reads_where_the_wheel_has_to_turn() {
        let plain: Hit = serde_json::from_value(
            serde_json::json!({"x": 1, "y": 2, "hittable": true, "pressed": null}),
        )
        .unwrap();
        assert!(plain.placed && plain.wheel.is_none() && !plain.disabled);
        let away: Hit = serde_json::from_value(serde_json::json!({
            "x": 1, "y": -80, "hittable": false, "placed": false, "pressed": null,
            "wheel": {"left": 0, "top": 100, "right": 600, "bottom": 500, "down": false}
        }))
        .unwrap();
        assert!(!away.placed);
        let wheel = away.wheel.unwrap();
        assert!(!wheel.down && wheel.bottom == 500.0);
    }

    #[test]
    fn only_deliberate_clicks_wait_for_a_reaction() {
        for name in [
            "settings",
            "model_item",
            "aspect_item",
            "download_item",
            "download_size",
            "send",
            "tile_menu",
        ] {
            assert!(deliberate(name), "{name}");
        }
        for name in [
            "composer",
            "count",
            "model_picker",
            "toast_dismiss",
            "consent_agree",
        ] {
            assert!(!deliberate(name), "{name}");
        }
    }

    #[test]
    fn the_download_notice_has_css_and_aria_strategies() {
        let find = Target::ToastDismiss.find();
        assert_eq!(find.name, "toast_dismiss");
        assert_eq!(find.role, "button");
        assert_eq!(find.names, ["Dispensar", "Dismiss"]);
        assert!(!find.contains);
        assert!(
            find.css.contains("mat-snack-bar-container button"),
            "{}",
            find.css
        );
    }

    #[test]
    fn an_approach_starts_fresh() {
        let approach = Approach::new((0.1, 0.2));
        assert_eq!(approach.landing, (0.1, 0.2));
        assert_eq!((approach.glides, approach.waits), (0, 0));
        assert!(!approach.scripted && !approach.hover);
        let hovering = Approach::hovering((0.0, 0.0));
        assert!(hovering.hover && hovering.glides == 0);
    }
}
