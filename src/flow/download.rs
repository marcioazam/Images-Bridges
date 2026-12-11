//! Official download through the tile menu ("Mais opções" → "Fazer o download" → original
//! or 2K/4K upscale) with CDP download events; the original falls back to the bytes the
//! page shows when the menu is gone.

use super::{
    next_event,
    options::Download,
    selectors::{covered, size_item, Find, Target, SETTLE_POLL},
};
use crate::browser::{ax, ensure_private_dir, BrowserSession};
use crate::chatgpt::selectors::{fetch_image_script, Strategy};
use crate::telemetry::error::{ErrorKind, FlowError};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, path::Path, time::Duration};
use tokio::time::{sleep, Instant};
use tracing::warn;

const MENU_WAIT: Duration = Duration::from_secs(8);
/// The "download complete" toast covers the top-right tiles' menu button for ~5.5 s.
const TILE_WAIT: Duration = Duration::from_secs(15);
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

#[derive(Debug, Deserialize)]
struct Tile {
    x: f64,
    y: f64,
    src: String,
}

fn tile_script(id: &str) -> String {
    format!(
        r#"const img = document.querySelector(`img[data-media-id=${{CSS.escape({id})}}]`);
if (!img) return null;
img.scrollIntoView({{ block: 'center' }});
const r = img.getBoundingClientRect();
return {{ x: r.left + r.width / 2, y: r.top + r.height / 2, src: img.currentSrc || img.src || '' }};"#,
        id = Value::from(id)
    )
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
        }
        Ok(fetched)
    }

    async fn tile(&self, id: &str) -> Result<Tile, FlowError> {
        self.flow_eval::<Option<Tile>>(&tile_script(id))
            .await?
            .ok_or_else(|| {
                FlowError::new(
                    ErrorKind::ElementNotFound,
                    format!("elemento `tile` não encontrado no Flow (imagem {id})"),
                )
            })
    }

    /// The tile's "Mais opções": css inside the tile once a click would reach it, else the
    /// accessibility match nearest to it (no hit test there).
    async fn open_tile_menu(&self, id: &str, tile: &Tile) -> Result<(), FlowError> {
        let cdp = self.cdp()?;
        let find = menu_button(id);
        let started = Instant::now();
        let point = loop {
            match self.flow_find(&find, false).await? {
                Some((strategy, hit)) if hit.hittable => {
                    self.note_flow_strategy(find.name, strategy);
                    break (hit.x, hit.y);
                }
                Some(_) if started.elapsed() < TILE_WAIT => sleep(SETTLE_POLL).await,
                Some(_) => return Err(covered(find.name)),
                None => {
                    let distance = |(x, y): (f64, f64)| (x - tile.x).powi(2) + (y - tile.y).powi(2);
                    let nearest = ax::find(&cdp, find.role, find.names, false)
                        .await?
                        .into_iter()
                        .map(|found| found.point)
                        .min_by(|a, b| distance(*a).total_cmp(&distance(*b)));
                    let Some(point) = nearest else {
                        return Err(FlowError::new(
                            ErrorKind::ElementNotFound,
                            "elemento `tile_menu` não encontrado no Flow (estratégias tentadas: css, aria)",
                        ));
                    };
                    self.note_flow_strategy(find.name, Strategy::Aria);
                    break point;
                }
            }
        };
        cdp.click_at(point.0, point.1).await?;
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
        // The tile buttons show on hover.
        cdp.call(
            "Input.dispatchMouseEvent",
            json!({"type": "mouseMoved", "x": tile.x, "y": tile.y, "button": "none"}),
        )
        .await?;
        sleep(Duration::from_millis(400)).await;
        let mut events = cdp.subscribe();
        self.open_tile_menu(id, &tile).await?;
        self.flow_click(&Target::DownloadItem.find(), MENU_WAIT)
            .await?;
        let (names, original) = size_names(download);
        self.flow_click(&size_item(names, original), MENU_WAIT)
            .await?;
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
        let tile = self.tile(id).await.map_err(|error| error.message)?;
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
        assert!(tile_script("m-1").contains(r#"CSS.escape("m-1")"#));
    }
}
