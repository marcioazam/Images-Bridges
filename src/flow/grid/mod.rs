//! The Flow grid: what the tiles show (`GridState`), the baseline before a send, scrolling the grid back to the
//! top, which tiles are this call's new generations (`fresh`) and when the wait ends (`tracker`).

mod fresh;
mod tracker;

pub(in crate::flow) use fresh::new_ids;
pub(in crate::flow) use tracker::{Outcome, Tracker};

use super::selectors::{script, COMPOSER_CSS};
use crate::browser::{
    human::{Wheel, WheelState},
    BrowserSession,
};
use crate::telemetry::error::FlowError;
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;
use tokio::time::{sleep, Instant};
use tracing::warn;

const SETTLE_GAP: Duration = Duration::from_millis(700);
const SETTLE_MAX: Duration = Duration::from_secs(10);

/// What the composer and the grid show; `ids` in grid order, with per id its `titles`, `index` and `redo`.
/// `pending` = tiles still generating (`N%`) or waiting in the queue ("Na fila"); a tile with neither, no image and
/// failure text is in `failures`.
#[derive(Debug, Deserialize, Clone, Default)]
pub(in crate::flow) struct GridState {
    pub ids: Vec<String>,
    pub titles: Vec<String>,
    /// Position of each id among every `flow-image-tile` (pending ones included), in DOM order.
    pub index: Vec<usize>,
    /// Whether each id's hotbar has "Reutilizar comando" (`redo`, generated tiles only); `None` without a hotbar.
    pub redo: Vec<Option<bool>>,
    /// No grid is scrolled away from the top.
    pub top: bool,
    pub pending: usize,
    pub progress: Option<u32>,
    pub failures: Vec<String>,
    pub snackbar: Option<String>,
    pub composer_text: String,
    pub chips: usize,
}

/// Tiles in grid order. A failed tile has no image and an error text; the snackbar is read too.
/// The status (`N%`, queue, failure) is read from the tile minus its prompt (`.subtitle`): the
/// words the user typed are never progress or failure. A queued tile has two signs (css and
/// text/aria): `flow-pending-tile`/`.queued`/the cancel button, or "Na fila"/"Queued"/"In queue".
/// The `redo` of a hotbar has two signs too: `.reuse-button`, or its aria-label or icon.
fn grid_state_script() -> String {
    script(&format!(
        r#"const tiles = [...document.querySelectorAll('flow-image-tile')];
const status = (tile) => {{ const c = tile.cloneNode(true); c.querySelectorAll('.subtitle').forEach((e) => e.remove()); return text(c); }};
const reuse = (tile) => {{ const bar = tile.querySelector('flow-image-hotbar, .hotbar'); return bar ? [...bar.querySelectorAll('button')].some((b) => b.matches('.reuse-button') || /^(reutilizar comando|reuse prompt)$/i.test(b.getAttribute('aria-label') || '') || icon(b) === 'redo') : null; }};
const ids = [], titles = [], index = [], redo = [], failures = [];
let pending = 0, progress = null;
for (const [at, tile] of tiles.entries()) {{
  const img = tile.querySelector('img[data-media-id]');
  if (img) {{ ids.push(img.dataset.mediaId); titles.push(norm(tile.querySelector('.footer-title')?.textContent)); index.push(at); redo.push(reuse(tile)); continue; }}
  const words = status(tile);
  const percent = words.match(/(\d{{1,3}})\s?%/);
  if (percent) {{ pending += 1; progress = Math.max(progress || 0, Number(percent[1])); continue; }}
  if (/falh|erro|não foi possível|não é possível|failed|error|couldn|unable|polític|policy|viol|insegur|unsafe/i.test(words)) {{ failures.push(words); continue; }}
  if (tile.querySelector('flow-pending-tile, .queued, .cancel-button, button[aria-label="Cancelar"], button[aria-label="Cancel"]') || /\b(na fila|queued|in queue)\b/i.test(words)) pending += 1;
}}
const top = ![...document.querySelectorAll('cdk-virtual-scroll-viewport, .tiles-container')].some((v) => visible(v) && v.scrollTop > 0);
const bar = firstVisible('mat-snack-bar-container, .mat-mdc-snack-bar-container, [role=alert], [role=status]');
const composer = firstVisible({composer});
return {{ ids, titles, index, redo, top, pending, progress, failures, snackbar: bar ? (norm(bar.innerText) || null) : null, composer_text: composer ? norm(composer.innerText) : '', chips: [...document.querySelectorAll('flow-image-ingredient-chip')].filter(visible).length }};"#,
        composer = Value::from(COMPOSER_CSS)
    ))
}

/// The first grid scrolled away from the top (new tiles are inserted there, and the virtual
/// scroll only renders tiles near the viewport): how far, and the box to turn the wheel over.
const GRID_SCROLL: &str = r#"const grid = [...document.querySelectorAll('cdk-virtual-scroll-viewport, .tiles-container')].find((v) => visible(v) && v.scrollTop > 0);
if (!grid) return null;
const b = grid.getBoundingClientRect();
return { top: grid.scrollTop, wheel: { left: Math.max(0, b.left), top: Math.max(0, b.top), right: Math.min(innerWidth, b.right), bottom: Math.min(innerHeight, b.bottom), down: false } };"#;

#[derive(Debug, Deserialize)]
struct GridScroll {
    top: f64,
    wheel: Wheel,
}

/// Registered fallback (`scroll_fallback`) for when the wheel cannot bring the grid back to the
/// top; the Flow path never runs it otherwise.
const SCROLL_TOP: &str = "document.querySelectorAll('cdk-virtual-scroll-viewport, .tiles-container').forEach((v) => { v.scrollTop = 0; }); true";

impl BrowserSession {
    pub(in crate::flow) async fn grid_state(&self) -> Result<GridState, String> {
        serde_json::from_value(self.evaluate(&grid_state_script()).await?)
            .map_err(|error| format!("Could not read the Flow grid: {error}"))
    }

    /// `check_ui`'s read-only `grid` (`fresh::report`; no scroll, no click). A failure is `{error}` and never fails the
    /// rest of the check; its text carries no page data (a parse error can quote a value, so it is not passed on).
    pub(in crate::flow) async fn grid_report(&self) -> Value {
        let error = match self.evaluate(&grid_state_script()).await {
            Ok(raw) => match serde_json::from_value::<GridState>(raw) {
                Ok(state) => return fresh::report(&state),
                Err(_) => "a leitura da grade veio num formato inesperado".to_owned(),
            },
            Err(error) => format!(
                "o script da grade falhou: {}",
                error.chars().take(200).collect::<String>()
            ),
        };
        warn!(%error, "check_ui could not read the grid");
        serde_json::json!({ "error": error })
    }

    /// Grid at the top and two equal readings `SETTLE_GAP` apart (late tiles are old ones); a
    /// reused tab loaded long ago has no late tiles left, so one reading is enough.
    pub(in crate::flow) async fn settled_baseline(&self) -> Result<Vec<String>, FlowError> {
        self.scroll_grid_top().await?;
        let end = Instant::now() + SETTLE_MAX;
        let mut previous = self.grid_state().await?.ids;
        if self.page_settled() {
            return Ok(previous);
        }
        loop {
            sleep(SETTLE_GAP).await;
            let current = self.grid_state().await?.ids;
            if current == previous || Instant::now() >= end {
                return Ok(current);
            }
            previous = current;
        }
    }

    /// Wheel steps over the grid until it is at the top; by script (registered) when the wheel
    /// stops moving it.
    async fn scroll_grid_top(&self) -> Result<(), FlowError> {
        let mut wheel = WheelState::default();
        loop {
            let Some(grid) = self.flow_eval::<Option<GridScroll>>(GRID_SCROLL).await? else {
                return Ok(());
            };
            let Some(turn) = wheel.turn(Some(grid.wheel), (0.0, grid.top)) else {
                self.scroll_fallback("grid", SCROLL_TOP).await?;
                return Ok(());
            };
            self.wheel_step(&turn).await?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_script_reads_pending_tiles_and_the_hotbar() {
        let grid = grid_state_script();
        assert!(grid.contains("flow-image-tile"));
        assert!(grid.contains("flow-pending-tile") && grid.contains("na fila|queued|in queue"));
        assert!(grid.contains(".reuse-button") && grid.contains("reutilizar comando"));
        assert!(grid.contains("index, redo, top"));
        assert!(GRID_SCROLL.contains("scrollTop > 0") && SCROLL_TOP.contains("scrollTop = 0"));
    }

    #[test]
    fn a_grid_state_parses_with_its_tile_fields() {
        let state: GridState = serde_json::from_value(serde_json::json!({
            "ids": ["a"], "titles": ["t"], "index": [1], "redo": [null], "top": true, "pending": 1,
            "progress": 40, "failures": [], "snackbar": null, "composer_text": "", "chips": 0
        }))
        .unwrap();
        assert_eq!(
            (state.index, state.redo, state.top),
            (vec![1], vec![None], true)
        );
    }
}
