//! Official download through the tile menu ("Mais opções" → "Fazer o download" → original
//! or 2K/4K upscale) with CDP download events; the original falls back to the bytes the
//! page shows when the menu is gone.

use super::{
    next_event,
    options::Download,
    selectors::{
        covered, script, size_item, Approach, Find, Step, Target, CENTER, REACH, SETTLE_POLL,
    },
};
use crate::browser::{
    ax, ensure_private_dir,
    human::{Wheel, WheelState},
    BrowserSession,
};
use crate::chatgpt::selectors::{fetch_image_script, Strategy};
use crate::telemetry::error::{ErrorKind, FlowError};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, path::Path, time::Duration};
use tokio::time::{sleep, Instant};
use tracing::warn;

const MENU_WAIT: Duration = Duration::from_secs(8);
/// A late "download complete" notice covers the top-right tiles' menu button for ~5.5 s.
const TILE_WAIT: Duration = Duration::from_secs(15);
/// The tile's buttons may exist only while it is hovered: how long they get to show up once
/// the cursor is on the tile.
const HOVER_WAIT: Duration = Duration::from_secs(1);
/// Finding and clicking the notice's "Dispensar", and waiting for the notice to go (A8).
const TOAST_CLICK_WAIT: Duration = Duration::from_secs(2);
const TOAST_GONE_WAIT: Duration = Duration::from_secs(2);
/// Upscales are made on demand (4K took ~9 s on 2026-12-11).
const BEGIN_WAIT: Duration = Duration::from_secs(150);
const FINISH_WAIT: Duration = Duration::from_secs(120);
const MAX_DOWNLOAD_BYTES: u64 = 48 * 1024 * 1024;
const MORE_OPTIONS: [&str; 2] = ["Mais opções", "More options"];

/// One downloaded file: its bytes and the name Flow suggested (title + id prefix).
#[derive(Debug)]
pub(super) struct Fetched {
    pub bytes: Vec<u8>,
    pub suggested: Option<String>,
}

/// How far inside the download submenu the cursor enters it (px): clear of its edge, so the turn
/// toward a size stays inside the panel.
const SUBMENU_INSET_PX: f64 = 8.0;

/// Where the cursor enters the open download submenu (S9): beside the "Fazer o download" row, at
/// that row's height, `SUBMENU_INSET_PX` inside the panel; `settled` is false while it animates.
#[derive(Debug, Deserialize)]
struct SubmenuEntry {
    settled: bool,
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
}

/// S9 (real Flow, 2026-12-11): Angular Material closes a submenu as soon as the pointer enters
/// another row of its parent menu. A path from the "Fazer o download" row down to a lower size
/// crosses one (10 of 20 such paths closed the submenu on the real page); entering along the row
/// first did not (0 of 20). `size` finds a size item, `row` the row that opened the submenu.
fn submenu_entry_script(size: &str, row: &str) -> String {
    format!(
        r#"let item = null, row = null;
try {{ item = {size}; row = {row}; }} catch (error) {{ return null; }}
if (!item || !row) return null;
const menu = item.closest('[role=menu]') || item.parentElement;
let opacity = 1, moving = false;
for (let node = menu; node; node = node.parentElement) {{
  opacity *= Number(getComputedStyle(node).opacity);
  moving ||= node.getAnimations().some((a) => a.playState === 'running' && a.timeline === document.timeline && Number.isFinite(a.effect?.getComputedTiming().endTime));
}}
if (opacity < 0.99 || moving) return {{ settled: false }};
const p = menu.getBoundingClientRect(), r = row.getBoundingClientRect();
const inset = Math.min({SUBMENU_INSET_PX}, p.width / 4, p.height / 4);
const x = p.left >= r.right - 1 ? p.left + inset : p.right - inset;
const y = Math.min(Math.max(r.top + r.height / 2, p.top + inset), p.bottom - inset);
return {{ settled: true, x, y }};"#
    )
}

#[derive(Debug, Deserialize)]
struct Tile {
    x: f64,
    y: f64,
    src: String,
    /// The landing point is inside what the page shows; if not, `wheel` says how to scroll.
    placed: bool,
    wheel: Option<Wheel>,
}

/// Where the image of `id` is (nothing is scrolled: the wheel does that).
fn tile_script(id: &str, (fx, fy): (f64, f64)) -> String {
    format!(
        r#"const img = document.querySelector(`img[data-media-id=${{CSS.escape({id})}}]`);
if (!img) return null;
{REACH}
const {{ x, y, placed, wheel }} = reach(img, {fx}, {fy});
return {{ x, y, placed, wheel, src: img.currentSrc || img.src || '' }};"#,
        id = Value::from(id)
    )
}

/// The registered fallback when the wheel cannot bring the tile into view.
fn tile_into_view(id: &str) -> String {
    script(&format!(
        r#"const img = document.querySelector(`img[data-media-id=${{CSS.escape({id})}}]`);
if (img) img.scrollIntoView({{ block: 'center' }});
return !!img;"#,
        id = Value::from(id)
    ))
}

fn menu_button(id: &str) -> Find<'static> {
    Find {
        name: "tile_menu",
        css: format!(
            "(() => {{ const img = document.querySelector(`img[data-media-id=${{CSS.escape({id})}}]`); const tile = img && (img.closest('flow-image-tile') || img.parentElement); return tile ? ([...tile.querySelectorAll('button')].find((b) => /^(mais opções|more options)$/i.test(b.getAttribute('aria-label') || '') || icon(b) === 'more_vert') || null) : null; }})()",
            id = Value::from(id)
        ),
        role: "button",
        names: &MORE_OPTIONS,
        contains: false,
    }
}

/// Full-size URL of a shown image: Google's image service (Flow's `/asb/` proxy and
/// googleusercontent) takes a `=s0` size suffix (`=s512-rw` → `=s0`, checked live 2026-12-11).
fn original_url(src: &str) -> String {
    let Some(rest) = src.strip_prefix("https://") else {
        return src.to_owned();
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let sized = host.ends_with(".googleusercontent.com")
        || (host == "flow.google.com" && path.starts_with("asb/"));
    if !sized {
        return src.to_owned();
    }
    let path_start = src.len() - path.len();
    match path.rfind('=').filter(|at| !path[*at..].contains('/')) {
        Some(at) => format!("{}=s0", &src[..path_start + at]),
        None => format!("{src}=s0"),
    }
}

fn size_names(download: Download) -> (&'static [&'static str], bool) {
    match download {
        Download::Original => (&["original"], true),
        Download::Upscale2k => (&["2K"], false),
        Download::Upscale4k => (&["4K"], false),
    }
}

fn invalid(message: String) -> FlowError {
    FlowError::new(ErrorKind::DownloadInvalid, message)
}

fn tile_not_found(id: &str) -> FlowError {
    FlowError::new(
        ErrorKind::ElementNotFound,
        format!("elemento `tile` não encontrado no Flow (imagem {id})"),
    )
}

impl BrowserSession {
    /// Downloads the media `ids` in order into `dir` (private, emptied as files are read).
    pub(super) async fn flow_download(
        &self,
        ids: &[String],
        download: Download,
        dir: &Path,
    ) -> Result<Vec<Fetched>, FlowError> {
        ensure_private_dir(dir)?;
        let behavior = json!({
            "behavior": "allowAndName", "downloadPath": dir.to_string_lossy(), "eventsEnabled": true
        });
        self.cdp()?
            .call("Browser.setDownloadBehavior", behavior)
            .await?;
        let mut fetched = Vec::with_capacity(ids.len());
        for (index, id) in ids.iter().enumerate() {
            let one = match self.download_by_menu(id, download, dir).await {
                Ok(one) => one,
                Err(error)
                    if download == Download::Original
                        && error.kind == ErrorKind::ElementNotFound =>
                {
                    warn!(%error, "tile menu missing; fetching the image the page shows");
                    self.steps.set_strategy("download", "page_fetch");
                    self.fetch_shown(id).await.map_err(|error| {
                        invalid(format!("falha ao baixar a imagem {}: {error}", index + 1))
                    })?
                }
                Err(error) => return Err(error),
            };
            fetched.push(one);
            // The "download complete" notice covers the next tiles' buttons: close it instead of
            // waiting it out.
            if index + 1 < ids.len() {
                self.dismiss_toast(true).await?;
            }
        }
        Ok(fetched)
    }

    /// Closes the "download complete" notice: a human click on its "Dispensar", then up to
    /// `TOAST_GONE_WAIT` for it to go. `true` when there was a notice. Best effort: one that
    /// cannot be closed only logs (the next click waits it out).
    pub(super) async fn dismiss_toast(&self, with_aria: bool) -> Result<bool, FlowError> {
        let find = Target::ToastDismiss.find();
        let Some((strategy, _)) = self.flow_find(&find, with_aria).await? else {
            return Ok(false);
        };
        self.note_flow_strategy(find.name, strategy);
        match self.flow_click(&find, TOAST_CLICK_WAIT).await {
            Ok(_) => {}
            Err(error) if error.kind == ErrorKind::ElementNotFound => {
                warn!(%error, "the download notice could not be dismissed");
                return Ok(false);
            }
            Err(error) => return Err(error),
        }
        let started = Instant::now();
        while self.flow_find(&find, with_aria).await?.is_some() {
            if started.elapsed() >= TOAST_GONE_WAIT {
                warn!("the download notice is still there after being dismissed");
                break;
            }
            sleep(SETTLE_POLL).await;
        }
        Ok(true)
    }

    async fn read_tile(&self, id: &str, landing: (f64, f64)) -> Result<Option<Tile>, FlowError> {
        Ok(self
            .flow_eval::<Option<Tile>>(&tile_script(id, landing))
            .await?)
    }

    /// The tile of `id`, brought into view by the wheel (by script once the wheel gives up).
    async fn tile(&self, id: &str) -> Result<Tile, FlowError> {
        let landing = self.draw_landing();
        let mut wheel = WheelState::default();
        let mut scripted = false;
        loop {
            let tile = self
                .read_tile(id, landing)
                .await?
                .ok_or_else(|| tile_not_found(id))?;
            if tile.placed {
                return Ok(tile);
            }
            match wheel.turn(tile.wheel, (tile.x, tile.y)) {
                Some(turn) => self.wheel_step(&turn).await?,
                None if !scripted => {
                    scripted = true;
                    self.scroll_fallback("tile", &tile_into_view(id)).await?;
                }
                None => return Ok(tile),
            }
        }
    }

    /// The tile's "Mais opções", reached by one glide from wherever the cursor is: its buttons
    /// only take the pointer while the tile is hovered, so the glide itself is the hover (no
    /// fixed wait, A9) and the click waits until the buttons are there. Css inside the tile; when
    /// the tile has no such button (or none on screen) until it is hovered, the cursor goes to
    /// the tile first; the accessibility match nearest to the tile is the last strategy.
    async fn open_tile_menu(&self, id: &str, tile: &Tile) -> Result<(), FlowError> {
        let find = menu_button(id);
        self.react().await;
        let mut deadline = Instant::now() + TILE_WAIT;
        let mut approach = Approach::hovering(self.draw_landing());
        let mut hovered = false;
        let mut hover_until = Instant::now();
        loop {
            let found = self.flow_find_at(&find, false, approach.landing).await?;
            if !hovered && !found.as_ref().is_some_and(|(_, hit)| hit.placed) {
                hovered = true;
                let started = Instant::now();
                self.glide_to(tile.x, tile.y).await?;
                deadline += started.elapsed();
                hover_until = Instant::now() + HOVER_WAIT;
                continue;
            }
            let Some((strategy, hit)) = found else {
                if Instant::now() >= hover_until {
                    return self.click_nearest_menu(&find, tile).await;
                }
                sleep(SETTLE_POLL).await;
                continue;
            };
            self.note_flow_strategy(find.name, strategy);
            let moving = Instant::now();
            match self.approach_step(&find, &hit, &mut approach).await? {
                Step::Pressed => return Ok(()),
                Step::Moved => deadline += moving.elapsed(),
                Step::Waiting => {
                    if Instant::now() >= deadline {
                        return Err(covered(find.name));
                    }
                    // A late "download complete" notice may be over the button.
                    if !self.dismiss_toast(false).await? {
                        sleep(SETTLE_POLL).await;
                    }
                }
            }
        }
    }

    /// Last strategy for the tile's menu: the accessibility match nearest to the tile (it has no
    /// hit test).
    async fn click_nearest_menu(&self, find: &Find<'_>, tile: &Tile) -> Result<(), FlowError> {
        let distance = |(x, y): (f64, f64)| (x - tile.x).powi(2) + (y - tile.y).powi(2);
        let nearest = ax::find(&self.cdp()?, find.role, find.names, false)
            .await?
            .into_iter()
            .map(|found| found.point)
            .min_by(|a, b| distance(*a).total_cmp(&distance(*b)));
        let Some((x, y)) = nearest else {
            return Err(FlowError::new(
                ErrorKind::ElementNotFound,
                "elemento `tile_menu` não encontrado no Flow (estratégias tentadas: css, aria)",
            ));
        };
        self.note_flow_strategy(find.name, Strategy::Aria);
        self.click_point(x, y).await?;
        Ok(())
    }

    /// S9: once the download submenu stops moving, the cursor goes straight along the row it
    /// clicked into the submenu, and the size click turns from there. Without a settled submenu in
    /// `MENU_WAIT` it does nothing: the size click that follows reports what is missing.
    async fn enter_submenu(&self, size: &Find<'_>) -> Result<(), FlowError> {
        let body = submenu_entry_script(&size.css, &Target::DownloadItem.find().css);
        let started = Instant::now();
        while started.elapsed() < MENU_WAIT {
            match self.flow_eval::<Option<SubmenuEntry>>(&body).await? {
                Some(entry) if entry.settled => {
                    return Ok(self.glide_along(entry.x, entry.y, 0.0).await?);
                }
                _ => sleep(SETTLE_POLL).await,
            }
        }
        Ok(())
    }

    async fn download_by_menu(
        &self,
        id: &str,
        download: Download,
        dir: &Path,
    ) -> Result<Fetched, FlowError> {
        let cdp = self.cdp()?;
        self.press_escape().await?;
        let tile = self.tile(id).await?;
        let mut events = cdp.subscribe();
        self.open_tile_menu(id, &tile).await?;
        self.flow_click(&Target::DownloadItem.find(), MENU_WAIT)
            .await?;
        let (names, original) = size_names(download);
        let size = size_item(names, original);
        self.enter_submenu(&size).await?;
        self.flow_click(&size, MENU_WAIT).await?;
        let begun = next_event(&mut events, "Browser.downloadWillBegin", BEGIN_WAIT, |_| {
            true
        })
        .await
        .ok_or_else(|| {
            invalid(format!(
                "falha ao baixar a imagem {id}: o download não começou"
            ))
        })?;
        let guid = begun["guid"].as_str().unwrap_or_default().to_owned();
        let done = next_event(
            &mut events,
            "Browser.downloadProgress",
            FINISH_WAIT,
            |params| {
                params["guid"] == guid.as_str()
                    && matches!(params["state"].as_str(), Some("completed" | "canceled"))
            },
        )
        .await;
        if done.as_ref().and_then(|params| params["state"].as_str()) != Some("completed") {
            return Err(invalid(format!(
                "falha ao baixar a imagem {id}: o download não terminou"
            )));
        }
        let path = dir.join(&guid);
        let read = || -> Result<Vec<u8>, String> {
            if guid.is_empty() || guid.contains(['/', '.']) {
                return Err("guid de download inválido".to_owned());
            }
            let size = fs::metadata(&path)
                .map_err(|error| error.to_string())?
                .len();
            if size > MAX_DOWNLOAD_BYTES {
                return Err(format!("arquivo maior que {MAX_DOWNLOAD_BYTES} bytes"));
            }
            fs::read(&path).map_err(|error| error.to_string())
        };
        let bytes = read();
        let _ = fs::remove_file(&path);
        Ok(Fetched {
            bytes: bytes
                .map_err(|error| invalid(format!("falha ao baixar a imagem {id}: {error}")))?,
            suggested: begun["suggestedFilename"].as_str().map(str::to_owned),
        })
    }

    async fn fetch_shown(&self, id: &str) -> Result<Fetched, String> {
        let tile = self
            .read_tile(id, CENTER)
            .await
            .map_err(|error| error.message)?
            .ok_or_else(|| tile_not_found(id).message)?;
        let encoded = self
            .evaluate(&fetch_image_script(&original_url(&tile.src)))
            .await?;
        let Value::String(encoded) = encoded else {
            return Err("resposta vazia".to_owned());
        };
        let bytes = STANDARD
            .decode(encoded)
            .map_err(|error| format!("base64 inválido ({error})"))?;
        Ok(Fetched {
            bytes,
            suggested: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_images_ask_for_the_full_size() {
        assert_eq!(
            original_url("https://flow.google.com/asb/ANqv-x_1=s512-rw"),
            "https://flow.google.com/asb/ANqv-x_1=s0"
        );
        assert_eq!(
            original_url("https://lh3.googleusercontent.com/abc=w400-h400"),
            "https://lh3.googleusercontent.com/abc=s0"
        );
        assert_eq!(
            original_url("https://lh3.googleusercontent.com/abc"),
            "https://lh3.googleusercontent.com/abc=s0"
        );
        assert_eq!(
            original_url("https://lh3.googleusercontent.com/a=b/c"),
            "https://lh3.googleusercontent.com/a=b/c=s0"
        );
        assert_eq!(
            original_url("https://lh3.googleusercontent.com/a/b=s512"),
            "https://lh3.googleusercontent.com/a/b=s0"
        );
        for kept in [
            "data:image/png;base64,iVBOR=",
            "http://127.0.0.1:1/flow-img/x=1",
            "https://evil.com/googleusercontent.com=w1",
            "https://googleusercontent.com.evil.com/x=w1",
            "https://flow.google.com/project/x=1",
            "https://flow.google.com.evil.com/asb/x=s1",
            "https://flow.google.com",
        ] {
            assert_eq!(original_url(kept), kept);
        }
    }

    #[test]
    fn sizes_map_to_menu_items() {
        assert_eq!(size_names(Download::Original), (&["original"][..], true));
        assert_eq!(size_names(Download::Upscale2k), (&["2K"][..], false));
        assert_eq!(size_names(Download::Upscale4k), (&["4K"][..], false));
        let button = menu_button("a\"b");
        assert!(
            button.css.contains(r#"CSS.escape("a\"b")"#),
            "{}",
            button.css
        );
        assert!(tile_script("m-1", CENTER).contains(r#"CSS.escape("m-1")"#));
    }

    #[test]
    fn the_submenu_is_entered_beside_the_row_that_opened_it() {
        let body = submenu_entry_script("findSize()", "findRow()");
        assert!(
            body.contains("item = findSize(); row = findRow();"),
            "{body}"
        );
        assert!(
            body.contains("Math.min(8, p.width / 4, p.height / 4)"),
            "{body}"
        );
        assert!(body.contains("return { settled: false }"), "{body}");
        for forbidden in ["scrollIntoView", "scrollTop", ".click("] {
            assert!(!body.contains(forbidden), "{forbidden}");
        }
    }

    #[test]
    fn the_tile_is_located_without_scrolling() {
        // A7: the wheel brings the tile in; the script fallback is separate and registered.
        let script = tile_script("m-1", (0.1, -0.1));
        assert!(script.contains("reach(img, 0.1, -0.1)"), "{script}");
        for forbidden in ["scrollIntoView", "scrollTop", "scrollTo(", "scrollBy("] {
            assert!(!script.contains(forbidden), "{forbidden}");
        }
        let fallback = tile_into_view("m-1");
        assert!(fallback.contains("scrollIntoView") && fallback.contains(r#"CSS.escape("m-1")"#));
        let missing = tile_not_found("m-1");
        assert_eq!(missing.kind, ErrorKind::ElementNotFound);
        assert!(missing.message.contains("`tile`") && missing.message.contains("m-1"));
    }
}
