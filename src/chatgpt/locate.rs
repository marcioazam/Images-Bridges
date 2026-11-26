//! `locate`: finds a registry element by css, then the accessibility tree, then a keyboard
//! shortcut (AC19), records which strategy won and returns a click point or a key to press.

use super::selectors::{self, Css, Element, KeyFallback, Strategy};
use crate::browser::{ax, BrowserSession};
use crate::telemetry::error::{ErrorKind, FlowError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::time::{sleep, Instant};
use tracing::{info, warn};

const POLL: Duration = Duration::from_millis(200);
/// The shortcut only stands in once css/aria have had this long (or half the wait) to show
/// the element: Enter before the Send button hydrates would be a premature send.
const KEY_GRACE: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone)]
pub(crate) struct Located {
    pub strategy: Strategy,
    /// Viewport center for a trusted click; `None` for a keyboard fallback.
    pub point: Option<(f64, f64)>,
    pub pressed: Option<String>,
    pub visible: bool,
    /// The selector, `role "name"` or shortcut that matched.
    pub detail: String,
    pub key: Option<KeyFallback>,
}

#[derive(Deserialize)]
struct CssHit {
    index: usize,
    x: f64,
    y: f64,
    pressed: Option<String>,
    visible: bool,
}

fn key_allowed(elapsed: Duration, wait: Duration) -> bool {
    elapsed >= KEY_GRACE.min(wait / 2)
}

fn not_found(element: Element, tried: &[Strategy]) -> FlowError {
    let tried: Vec<&str> = tried.iter().map(|strategy| strategy.as_str()).collect();
    FlowError::new(
        ErrorKind::ElementNotFound,
        format!(
            "elemento `{}` não encontrado (estratégias tentadas: {})",
            element.name(),
            tried.join(", ")
        ),
    )
}

impl BrowserSession {
    /// Records the strategy of `element`; logs on the first use and on every change, as a
    /// warning when it is not css (the primary selector no longer matches).
    pub(super) fn note_strategy(&self, element: Element, strategy: Strategy) {
        if self.steps.set_strategy(element.name(), strategy.as_str()) {
            let element = element.name();
            if strategy == Strategy::Css {
                info!(element, strategy = strategy.as_str(), "element located");
            } else {
                warn!(
                    element,
                    strategy = strategy.as_str(),
                    "css selector missed; located by fallback"
                );
            }
        }
    }

    async fn find_css(&self, element: Element) -> Result<Option<Located>, String> {
        let spec = selectors::element_spec(element);
        let value = self.evaluate(&selectors::locate_css_script(&spec)).await?;
        if value.is_null() {
            return Ok(None);
        }
        let hit: CssHit = serde_json::from_value(value)
            .map_err(|error| format!("Could not read a click point: {error}"))?;
        let detail = match spec.css.get(hit.index) {
            Some(Css::Sel(selector)) => (*selector).to_owned(),
            _ => format!("script #{}", hit.index),
        };
        Ok(Some(Located {
            strategy: Strategy::Css,
            point: Some((hit.x, hit.y)),
            pressed: hit.pressed,
            visible: hit.visible,
            detail,
            key: None,
        }))
    }

    async fn find_aria(&self, element: Element) -> Result<Option<Located>, String> {
        let cdp = self.cdp()?;
        for aria in selectors::element_spec(element).aria {
            let matches = ax::find(&cdp, aria.role, aria.names, aria.contains).await?;
            if let Some(found) = matches.into_iter().next() {
                return Ok(Some(Located {
                    strategy: Strategy::Aria,
                    point: Some(found.point),
                    pressed: found.pressed,
                    visible: true,
                    detail: format!("{} \"{}\"", found.role, found.name),
                    key: None,
                }));
            }
        }
        Ok(None)
    }

    async fn find_key(&self, element: Element) -> Result<Option<Located>, String> {
        let Some(key) = selectors::element_spec(element).key else {
            return Ok(None);
        };
        if let Some(needed) = key.needs {
            if self.find_css(needed).await?.is_none() && self.find_aria(needed).await?.is_none() {
                return Ok(None);
            }
        }
        Ok(Some(Located {
            strategy: Strategy::Key,
            point: None,
            pressed: None,
            visible: false,
            detail: key.label.to_owned(),
            key: Some(key),
        }))
    }

    pub(super) async fn find_by(
        &self,
        element: Element,
        strategy: Strategy,
    ) -> Result<Option<Located>, String> {
        match strategy {
            Strategy::Css => self.find_css(element).await,
            Strategy::Aria => self.find_aria(element).await,
            Strategy::Key => self.find_key(element).await,
        }
    }

    /// One attempt through the strategies in order; `None` when all miss.
    pub(crate) async fn try_locate(
        &self,
        element: Element,
        with_key: bool,
    ) -> Result<Option<Located>, String> {
        for strategy in selectors::element_spec(element).order() {
            if strategy == Strategy::Key && !with_key {
                continue;
            }
            if let Some(located) = self.find_by(element, strategy).await? {
                self.note_strategy(element, strategy);
                return Ok(Some(located));
            }
        }
        Ok(None)
    }

    fn tried(element: Element, with_key: bool) -> Vec<Strategy> {
        selectors::element_spec(element)
            .order()
            .into_iter()
            .filter(|strategy| with_key || *strategy != Strategy::Key)
            .collect()
    }

    /// Repeats `try_locate` every 200 ms for up to `wait`; the error names the element and the
    /// strategies tried.
    pub(crate) async fn locate_within(
        &self,
        element: Element,
        wait: Duration,
    ) -> Result<Located, FlowError> {
        let started = Instant::now();
        loop {
            let with_key = key_allowed(started.elapsed(), wait);
            if let Some(located) = self.try_locate(element, with_key).await? {
                info!(
                    element = element.name(),
                    waited_ms = started.elapsed().as_millis() as u64,
                    "element located after waiting"
                );
                return Ok(located);
            }
            if started.elapsed() >= wait {
                return Err(not_found(element, &Self::tried(element, true)));
            }
            sleep(POLL).await;
        }
    }

    /// Trusted click (or the key fallback) on `element`, waiting up to `wait` for it.
    pub(crate) async fn click_element(
        &self,
        element: Element,
        wait: Duration,
    ) -> Result<Located, FlowError> {
        let located = self.locate_within(element, wait).await?;
        self.activate(&located).await?;
        Ok(located)
    }

    pub(super) async fn activate(&self, located: &Located) -> Result<(), String> {
        let cdp = self.cdp()?;
        if let Some((x, y)) = located.point {
            return cdp.click_at(x, y).await;
        }
        let Some(key) = located.key else {
            return Ok(());
        };
        if key.needs == Some(Element::Composer) {
            self.focus_composer().await?;
            // The focus script selects the draft; Enter must not replace it.
            self.evaluate("window.getSelection().collapseToEnd(), true")
                .await?;
        }
        for kind in ["keyDown", "keyUp"] {
            let mut params = json!({
                "type": kind, "key": key.key, "code": key.code,
                "windowsVirtualKeyCode": key.vk, "modifiers": key.modifiers
            });
            if let (Some(text), "keyDown") = (key.text, kind) {
                params["text"] = Value::from(text);
            }
            cdp.call("Input.dispatchKeyEvent", params).await?;
        }
        Ok(())
    }

    /// `src` of the gallery images found through the accessibility tree (template images
    /// excluded); the fallback when the css selector of `gallery_image` finds none.
    pub(super) async fn aria_image_sources(&self) -> Result<Vec<String>, String> {
        let cdp = self.cdp()?;
        let mut sources: Vec<String> = Vec::new();
        for aria in selectors::element_spec(Element::GalleryImage).aria {
            for found in ax::find(&cdp, aria.role, aria.names, aria.contains).await? {
                let src = ax::attribute(&cdp, found.backend_node_id, "src").await?;
                if let Some(src) = src.filter(|src| !src.is_empty()) {
                    if !selectors::is_template_image(&src) && !sources.contains(&src) {
                        sources.push(src);
                    }
                }
            }
        }
        Ok(sources)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_waits_for_css_and_aria_but_never_past_half_the_wait() {
        let wait = Duration::from_secs(8);
        assert!(!key_allowed(Duration::from_millis(200), wait));
        assert!(key_allowed(Duration::from_millis(1500), wait));
        let short = Duration::from_secs(1);
        assert!(!key_allowed(Duration::from_millis(200), short));
        assert!(key_allowed(Duration::from_millis(500), short));
    }

    #[test]
    fn not_found_names_the_element_and_the_strategies() {
        let error = not_found(
            Element::Send,
            &[Strategy::Css, Strategy::Aria, Strategy::Key],
        );
        assert_eq!(error.kind, ErrorKind::ElementNotFound);
        assert!(error.message.contains("`send`"));
        assert!(error.message.contains("css, aria, key"));
    }
}
