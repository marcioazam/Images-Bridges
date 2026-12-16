//! Announcement modals of the Flow page ("A more powerful Flow", early access, seen 2026-12-16;
//! its markup was never captured): found by role, closed with Escape only. Their buttons opt in to
//! a redesigned Flow or navigate away, so nothing in them is ever clicked
//! (docs/2026-12-16-nanobanana-modal-do-flow.md).

use super::{cover::TOUR_HELPERS, SETTLE_POLL};
use crate::browser::BrowserSession;
use crate::telemetry::{artifacts::DIALOGS, error::FlowError};
use serde::Deserialize;
use serde_json::Value;
use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};
use tokio::time::{sleep, Instant};
use tracing::{info, warn};

pub(super) const MODAL_DISMISS: &str = "modal_dismiss";
/// Waiting for the modal to go after Escape (like the toast's `TOAST_GONE_WAIT`).
const MODAL_GONE_WAIT: Duration = Duration::from_secs(2);
/// Escapes one call may press at announcement modals.
pub(crate) const MAX_ESCAPES: u32 = 2;
const TITLE_MAX_CHARS: usize = 80;

/// The topmost visible dialog (`DIALOGS`) holding the element at `point` (a click target's) or
/// at the viewport centre, unless it is one the bridge handles itself: the settings popover, a
/// menu, the asset picker, the usage-rights consent or the onboarding tour. Returns its title
/// (labelled-by, heading or aria-label; URLs removed) or null.
fn modal_script(point: Option<(f64, f64)>) -> String {
    let point = point.map_or(Value::Null, |(x, y)| Value::from(vec![x, y]));
    format!(
        r"{TOUR_HELPERS}
const tourish = (d) => [...d.querySelectorAll('*')].some(steps) || [...d.querySelectorAll('button, [role=button]')].some((b) => next(b) || (visible(b) && /^(Pular|Skip)$/.test(text(b))));
const own = (d) => !!d.querySelector('flow-toggles, [role=menu], [role=listbox], [role=option], button.asset-item, button.sidebar-upload-btn') || [...d.querySelectorAll('button')].some((b) => /^(concordo|i agree|agree)$/i.test(text(b)));
const point = {point};
const points = [[innerWidth / 2, innerHeight / 2]];
if (point) points.unshift(point);
const modal = [...document.querySelectorAll({dialogs})].find((d) => visible(d) && !own(d) && !tourish(d) && points.some(([x, y]) => d.contains(document.elementFromPoint(x, y))));
if (!modal) return null;
const labelled = (modal.getAttribute('aria-labelledby') || '').split(/\s+/).map((id) => id && document.getElementById(id)).find(Boolean);
const heading = labelled || modal.querySelector('h1, h2, h3, [role=heading]');
return {{ title: norm(heading ? heading.textContent : modal.getAttribute('aria-label')).replace(/\bhttps?:\/\/\S+/gi, '') }};",
        dialogs = Value::from(DIALOGS)
    )
}

#[derive(Debug, Deserialize)]
struct Modal {
    title: String,
}

/// The title as logged: at most `TITLE_MAX_CHARS` characters.
fn short_title(title: &str) -> String {
    title.chars().take(TITLE_MAX_CHARS).collect()
}

/// Counts one more Escape for this call; `false` once `MAX_ESCAPES` were pressed.
fn take_escape(escapes: &AtomicU32) -> bool {
    // One call runs its clicks one after another: a load and a store do not race.
    let taken = escapes.load(Ordering::SeqCst);
    if taken >= MAX_ESCAPES {
        return false;
    }
    escapes.store(taken + 1, Ordering::SeqCst);
    true
}

impl BrowserSession {
    async fn blocking_modal(&self, point: Option<(f64, f64)>) -> Result<Option<Modal>, FlowError> {
        Ok(self.flow_eval(&modal_script(point)).await?)
    }

    /// Closes an announcement modal over `point` (or the viewport centre) with one Escape, then
    /// waits up to `MODAL_GONE_WAIT` for it to go. `true` when Escape was pressed. Best effort:
    /// one that stays only warns, and the click that follows ends in `covered`.
    pub(in crate::flow) async fn dismiss_modal(
        &self,
        point: Option<(f64, f64)>,
    ) -> Result<bool, FlowError> {
        let Some(modal) = self.blocking_modal(point).await? else {
            return Ok(false);
        };
        if !take_escape(&self.modal_escapes) {
            return Ok(false);
        }
        let title = short_title(&modal.title);
        self.press_escape().await?;
        self.steps.set_strategy(MODAL_DISMISS, "keyboard");
        let started = Instant::now();
        while self.blocking_modal(point).await?.is_some() {
            if started.elapsed() >= MODAL_GONE_WAIT {
                warn!(title = %title, "Flow announcement modal still there after Escape; it is never clicked");
                return Ok(true);
            }
            sleep(SETTLE_POLL).await;
        }
        info!(title = %title, "Flow announcement modal closed with Escape");
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_modal_is_found_by_role_at_the_point_or_the_centre() {
        let script = modal_script(Some((10.5, 20.0)));
        for part in [
            r#"document.querySelectorAll("[role=dialog], [role=alertdialog], [aria-modal=\"true\"], dialog[open]")"#,
            "const point = [10.5,20.0];",
            "[[innerWidth / 2, innerHeight / 2]]",
            "d.contains(document.elementFromPoint(x, y))",
            "!own(d) && !tourish(d)",
            "flow-toggles, [role=menu], [role=listbox], [role=option], button.asset-item",
            "/^(concordo|i agree|agree)$/i",
            r"/^\s*\d+\s*\/\s*\d+\s*$/",
            r".replace(/\bhttps?:\/\/\S+/gi, '')",
        ] {
            assert!(script.contains(part), "{part} in {script}");
        }
        assert!(modal_script(None).contains("const point = null;"));
        for forbidden in [".click(", "dispatchEvent", ".id)", "href"] {
            assert!(!script.contains(forbidden), "{forbidden} in {script}");
        }
    }

    #[test]
    fn the_logged_title_is_at_most_80_characters() {
        assert_eq!(short_title("A more powerful Flow"), "A more powerful Flow");
        let long = "é".repeat(100);
        assert_eq!(short_title(&long).chars().count(), TITLE_MAX_CHARS);
    }

    #[test]
    fn a_call_presses_escape_at_most_twice() {
        let escapes = AtomicU32::new(0);
        assert!(take_escape(&escapes) && take_escape(&escapes));
        assert!(!take_escape(&escapes), "a third Escape");
        assert_eq!(escapes.load(Ordering::SeqCst), MAX_ESCAPES);
    }
}
