//! Google Flow selectors and scripts (docs/flow-element-map.md, live map of 2026-12-11).
//! Every element has a css-side finder and an accessibility-tree fallback (role + name); the
//! send button also has Enter. Labels cover the pt-BR UI and its English twin.

use crate::browser::{ax, BrowserSession};
use crate::chatgpt::selectors::Strategy;
use crate::telemetry::error::{ErrorKind, FlowError};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;
use tokio::time::{sleep, Instant};
use tracing::warn;

const POLL: Duration = Duration::from_millis(250);
/// Re-check of an element that is there but covered (a menu still animating open).
pub(super) const SETTLE_POLL: Duration = Duration::from_millis(50);
/// The accessibility tree is only walked once css had this long (or half the wait).
const ARIA_GRACE: Duration = Duration::from_millis(1200);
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
}

fn selector(css: &str) -> String {
    format!("firstVisible({})", Value::from(css))
}

impl Target {
    #[cfg(test)]
    pub const ALL: [Self; 12] = [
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

/// Center of the element `finder` returns, scrolled into view, with its state attributes.
/// `hittable`: a click on the center lands on the element (or inside it), the element is fully
/// opaque and nothing on it or its ancestors is animating (finite animations on the document
/// timeline; endless spinners and scroll-driven ones do not count). An opening Material menu
/// first renders opaque and hit-testable with its exit animation still set (~1–20 ms), then
/// scales in from opacity 0 and ignores the pointer (~25–180 ms): a click in any of these
/// windows is lost (real Flow, 2026-12-11).
#[derive(Debug, Clone, Deserialize)]
pub(super) struct Hit {
    pub x: f64,
    pub y: f64,
    pub hittable: bool,
    #[serde(default)]
    pub disabled: bool,
    pub pressed: Option<String>,
}

fn point_script(finder: &str) -> String {
    script(&format!(
        r#"let element = null;
try {{ element = {finder}; }} catch (error) {{ element = null; }}
if (!element) return null;
element.scrollIntoView({{ block: 'center', inline: 'center' }});
const r = element.getBoundingClientRect();
const x = r.left + r.width / 2, y = r.top + r.height / 2;
const at = document.elementFromPoint(x, y);
let opacity = 1, moving = false;
for (let node = element; node; node = node.parentElement) {{
  opacity *= Number(getComputedStyle(node).opacity);
  moving ||= node.getAnimations().some((a) => a.playState === 'running' && a.timeline === document.timeline && Number.isFinite(a.effect?.getComputedTiming().endTime));
}}
return {{ x, y, hittable: !!at && element.contains(at) && opacity >= 0.99 && !moving, disabled: !!(element.disabled || element.getAttribute('aria-disabled') === 'true'), pressed: element.getAttribute('aria-pressed') }};"#
    ))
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

impl BrowserSession {
    /// One attempt: css, then (when `with_aria`) the accessibility tree.
    pub(super) async fn flow_find(
        &self,
        find: &Find<'_>,
        with_aria: bool,
    ) -> Result<Option<(Strategy, Hit)>, String> {
        let value = self.evaluate(&point_script(&find.css)).await?;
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
        let started = Instant::now();
        loop {
            let with_aria = started.elapsed() >= ARIA_GRACE.min(wait / 2);
            if let Some((strategy, hit)) = self.flow_find(find, with_aria).await? {
                self.note_flow_strategy(find.name, strategy);
                return Ok(hit);
            }
            if started.elapsed() >= wait {
                return Err(not_found(find.name));
            }
            sleep(POLL).await;
        }
    }

    /// Trusted click on what `find` locates within `wait`, once it is `hittable` (an opening
    /// menu settles in ~180 ms; css hits only: the accessibility fallback has no hit test).
    pub(super) async fn flow_click(
        &self,
        find: &Find<'_>,
        wait: Duration,
    ) -> Result<Hit, FlowError> {
        let started = Instant::now();
        loop {
            let hit = self
                .flow_locate(find, wait.saturating_sub(started.elapsed()))
                .await?;
            if hit.hittable {
                self.cdp()?.click_at(hit.x, hit.y).await?;
                return Ok(hit);
            }
            if started.elapsed() >= wait {
                return Err(covered(find.name));
            }
            sleep(SETTLE_POLL).await;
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
        let point = point_script("firstVisible('x')");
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
}
