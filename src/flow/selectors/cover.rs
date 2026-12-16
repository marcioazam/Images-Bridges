//! What covers a click target on the Flow page: the onboarding tour (seen 2026-12-16; its markup
//! was never captured, so it is found by text and roles) and its dismissal, and the description
//! of what sits on a point that stays covered (docs/2026-12-16-nanobanana-tour-do-flow.md).

use super::{Find, Target, SETTLE_POLL};
use crate::browser::BrowserSession;
use crate::chatgpt::selectors::Strategy;
use crate::telemetry::error::{ErrorKind, FlowError};
use std::time::Duration;
use tokio::time::{sleep, Instant};
use tracing::{info, warn};

pub(super) const TOUR_SKIP: &str = "tour_skip";
/// Exact names of the tour's skip button (pt-BR and English UIs).
pub(super) const SKIP_NAMES: [&str; 2] = ["Pular", "Skip"];
/// Finding and clicking the skip button, and waiting for the tour to go (like the toast's).
const TOUR_CLICK_WAIT: Duration = Duration::from_secs(2);
const TOUR_GONE_WAIT: Duration = Duration::from_secs(2);
/// Polls a click target waits covered between two looks for a tour.
const CHECK_WAITS: u32 = 10;
/// Tour dismissals one click may try before its wait ends in `covered`.
const MAX_TRIES: u32 = 2;

/// A visible step counter ("1 / 5") and the tour's next button, for the finder and the signs.
pub(super) const TOUR_HELPERS: &str = r"const steps = (e) => /^\s*\d+\s*\/\s*\d+\s*$/.test(e.textContent || '') && visible(e);
const next = (e) => visible(e) && /^(Avançar|Next)$/.test(text(e));";

/// Css side of `tour_skip`: a visible button whose text is exactly Pular or Skip, inside a
/// container (up to 6 levels up) that also shows a step counter or holds an Avançar/Next button.
pub(super) fn skip_css() -> String {
    format!(
        r"(() => {{ {TOUR_HELPERS}
const tour = (b) => {{ for (let n = b.parentElement, d = 0; n && n !== document.body && d < 6; n = n.parentElement, d += 1) {{ if ([...n.querySelectorAll('*')].some(steps) || [...n.querySelectorAll('button, [role=button]')].some((e) => e !== b && next(e))) return true; }} return false; }};
return [...document.querySelectorAll('button, [role=button]')].find((b) => visible(b) && /^(Pular|Skip)$/.test(text(b)) && tour(b)) || null; }})()"
    )
}

/// Whether the page shows a sign of the tour (its counter or Avançar/Next): an exact
/// "Pular"/"Skip" found in the accessibility tree is only clicked with one.
fn signs_script() -> String {
    format!(
        "{TOUR_HELPERS}\nreturn [...document.querySelectorAll('body *')].some(steps) || [...document.querySelectorAll('button, [role=button]')].some(next);"
    )
}

/// A short description of the element at (`x`, `y`): tag, role and up to 3 classes (no text,
/// URL or id).
fn at_point_script(x: f64, y: f64) -> String {
    format!(
        r"const at = document.elementFromPoint({x}, {y});
if (!at) return 'nothing';
const role = at.getAttribute('role');
return at.tagName.toLowerCase() + (role ? `[role=${{role}}]` : '') + [...at.classList].slice(0, 3).map((c) => '.' + c).join('');"
    )
}

/// When one click looks for a tour: every `CHECK_WAITS` covered polls, at most `MAX_TRIES`
/// dismissals, never while clicking the skip button itself.
#[derive(Debug, Default)]
pub(super) struct TourWatch {
    checked: u32,
    tries: u32,
}

impl TourWatch {
    pub(super) fn due(&mut self, name: &str, waits: u32) -> bool {
        if name == TOUR_SKIP || self.tries >= MAX_TRIES || waits < self.checked + CHECK_WAITS {
            return false;
        }
        self.checked = waits;
        true
    }

    pub(super) fn tried(&mut self) {
        self.tries += 1;
    }
}

impl BrowserSession {
    /// The strategy that sees the tour's skip button: css, else an exact accessible name while
    /// the page shows a sign of the tour.
    async fn tour_skip(&self, find: &Find<'_>) -> Result<Option<Strategy>, FlowError> {
        match self.flow_find(find, true).await? {
            Some((Strategy::Css, _)) => Ok(Some(Strategy::Css)),
            Some((strategy, _)) if self.flow_eval::<bool>(&signs_script()).await? => {
                Ok(Some(strategy))
            }
            _ => Ok(None),
        }
    }

    /// Closes the onboarding tour: a human click on its skip button (D9), Escape when that
    /// button never takes the click, then up to `TOUR_GONE_WAIT` for it to go. `true` when there
    /// was a tour. Best effort: one that stays only logs (the click that follows reports it).
    pub(in crate::flow) async fn dismiss_tour(&self) -> Result<bool, FlowError> {
        let find = Target::TourSkip.find();
        let Some(strategy) = self.tour_skip(&find).await? else {
            return Ok(false);
        };
        self.note_flow_strategy(find.name, strategy);
        let strategy = match self.flow_click(&find, TOUR_CLICK_WAIT).await {
            Ok(_) => strategy,
            Err(error) if error.kind == ErrorKind::ElementNotFound => {
                warn!(%error, "the tour's skip button did not take the click; pressing Escape");
                self.press_escape().await?;
                self.note_flow_strategy(find.name, Strategy::Key);
                Strategy::Key
            }
            Err(error) => return Err(error),
        };
        let started = Instant::now();
        while self.tour_skip(&find).await?.is_some() {
            if started.elapsed() >= TOUR_GONE_WAIT {
                warn!("the Flow onboarding tour is still there after being dismissed");
                return Ok(true);
            }
            sleep(SETTLE_POLL).await;
        }
        info!(
            strategy = strategy.as_str(),
            "Flow onboarding tour dismissed"
        );
        Ok(true)
    }

    /// What takes the pointer from the whole page while a click waits covered at `point`: the
    /// onboarding tour, else an announcement modal (`modal.rs`). `true` when one was dismissed.
    pub(super) async fn uncover(
        &self,
        watch: &mut TourWatch,
        point: (f64, f64),
    ) -> Result<bool, FlowError> {
        if Box::pin(self.dismiss_tour()).await? {
            watch.tried();
            return Ok(true);
        }
        self.dismiss_modal(Some(point)).await
    }

    /// Logs what sits on the point of `name` that never took the click.
    pub(super) async fn warn_covered(&self, name: &str, x: f64, y: f64) {
        let at = self
            .flow_eval::<String>(&at_point_script(x, y))
            .await
            .unwrap_or_else(|error| error);
        warn!(element = name, at = %at, "click target still covered at the end of the wait");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tour_skip_has_css_and_exact_aria_strategies() {
        let find = Target::TourSkip.find();
        assert_eq!(find.name, TOUR_SKIP);
        assert_eq!(
            (find.role, find.names, find.contains),
            ("button", &SKIP_NAMES[..], false)
        );
        let css = skip_css();
        assert_eq!(find.css, css);
        for part in [
            "/^(Pular|Skip)$/.test(text(b))",
            r"/^\s*\d+\s*\/\s*\d+\s*$/",
            "/^(Avançar|Next)$/.test(text(e))",
            "d < 6",
        ] {
            assert!(css.contains(part), "{part} in {css}");
        }
        assert!(
            signs_script().contains("return [...document.querySelectorAll('body *')].some(steps)")
        );
    }

    #[test]
    fn the_point_description_carries_no_text() {
        let script = at_point_script(10.5, 20.0);
        assert!(script.contains("elementFromPoint(10.5, 20)"), "{script}");
        for forbidden in ["textContent", "innerText", "href", ".id"] {
            assert!(!script.contains(forbidden), "{forbidden} in {script}");
        }
    }

    #[test]
    fn a_click_looks_for_a_tour_every_ten_waits_and_tries_twice() {
        let mut watch = TourWatch::default();
        assert!(!watch.due("upload", 0) && !watch.due("upload", 9));
        assert!(watch.due("upload", 10));
        assert!(!watch.due("upload", 15), "not before 10 more waits");
        assert!(watch.due("upload", 20));
        watch.tried();
        assert!(watch.due("upload", 30));
        watch.tried();
        assert!(!watch.due("upload", 40), "at most 2 dismissals");
        assert!(
            !TourWatch::default().due(TOUR_SKIP, 50),
            "never for the skip button"
        );
    }
}
