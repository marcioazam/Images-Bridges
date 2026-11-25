//! `map`: locates the 15 registry elements on the live page and prints how each was found
//! (AC20); `probe --dump <dir>` (alias, old flags): read-only DOM capture used to pick
//! selectors. Neither types nor sends anything.

use crate::{
    browser::{ensure_private_dir, lock_profile, BrowserSession},
    chatgpt::selectors::{Element, Strategy},
    config::{Config, Paths},
    telemetry::error::FlowError,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::{sleep, Instant};

const SETTLE: Duration = Duration::from_secs(5);
const LOCK_WAIT: Duration = Duration::from_secs(10);
const COMPOSER_WAIT: Duration = Duration::from_secs(15);
const HYDRATION_SETTLE: Duration = Duration::from_millis(800);
const STEP_WAIT: Duration = Duration::from_secs(5);
const MENU_SETTLE: Duration = Duration::from_millis(500);
const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

#[derive(Debug, Default, PartialEq, Eq)]
pub struct MapOptions {
    pub dump: Option<PathBuf>,
    /// Opens the `+` menu and picks Create image before mapping.
    pub create_image: bool,
    /// Attaches this PNG to the file input (no prompt is typed or sent).
    pub attach: Option<PathBuf>,
    pub open: Option<String>,
}

const CANDIDATES_SCRIPT: &str = r#"(() => {
  const sel = 'button[aria-label], button[data-testid], [role=menuitem], [contenteditable], button[data-testid*=send]';
  const visible = (e) => { const r = e.getBoundingClientRect(); const s = getComputedStyle(e); return r.width > 0 && r.height > 0 && s.visibility !== 'hidden'; };
  return [...new Set(document.querySelectorAll(sel))].slice(0, 400).map((e) => ({
    tag: e.tagName.toLowerCase(), id: e.id || null,
    ariaLabel: e.getAttribute('aria-label'), testid: e.getAttribute('data-testid'),
    role: e.getAttribute('role'), contenteditable: e.getAttribute('contenteditable'),
    text: (e.innerText || '').replace(/\s+/g, ' ').trim().slice(0, 80), visible: visible(e),
  }));
})()"#;

const PLUS_BUTTON_SCRIPT: &str = r#"(() => {
  const visible = (e) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && !e.disabled; };
  const label = (e) => `${e.getAttribute('aria-label') || ''} ${e.getAttribute('data-testid') || ''}`;
  const b = [...document.querySelectorAll('button')].find((e) => visible(e) &&
    /composer-plus|add files|attach|anexar|adicionar|^\s*\+\s*$/i.test(label(e) + ' ' + (e.innerText || '')));
  if (!b) return null;
  const r = b.getBoundingClientRect();
  return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
})()"#;

const MENU_SCRIPT: &str = r#"(() => {
  const visible = (e) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0; };
  // chatgpt.com menu items are role-less <button>s in a fixed popover (spike 2026-11-25).
  return [...document.querySelectorAll('[role=menuitem],[role=menuitemradio],[role=option],button')].filter(visible).map((e) => ({
    tag: e.tagName.toLowerCase(), text: (e.innerText || '').replace(/\s+/g, ' ').trim(),
    attributes: Object.fromEntries([...e.attributes].map((a) => [a.name, a.value.slice(0, 200)])),
  }));
})()"#;

fn write_json(dir: &Path, name: &str, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    fs::write(dir.join(name), text).map_err(|error| format!("Could not write {name}: {error}"))
}

pub async fn run_probe(
    config: &Config,
    paths: &Paths,
    dir: &Path,
    click_plus: bool,
) -> Result<(), String> {
    ensure_private_dir(dir)?;
    let _lock = lock_profile(paths, Instant::now() + LOCK_WAIT).await?;
    let mut session = BrowserSession::new(config, paths);
    let result = capture(&mut session, dir, click_plus).await;
    session.close();
    result
}

/// `page.html`, `state.json` and `candidates.json` of the live page.
async fn dump_page(session: &BrowserSession, dir: &Path) -> Result<(), String> {
    let html = session
        .evaluate("document.documentElement.outerHTML")
        .await?;
    fs::write(dir.join("page.html"), html.as_str().unwrap_or_default())
        .map_err(|error| format!("Could not write page.html: {error}"))?;
    let state = session.page_state().await?;
    write_json(
        dir,
        "state.json",
        &json!({"url": state.url, "title": state.title, "logged_in": state.logged_in}),
    )?;
    write_json(
        dir,
        "candidates.json",
        &session.evaluate(CANDIDATES_SCRIPT).await?,
    )
}

async fn capture(session: &mut BrowserSession, dir: &Path, click_plus: bool) -> Result<(), String> {
    session.start().await?;
    sleep(SETTLE).await;
    dump_page(session, dir).await?;
    if click_plus {
        let point = session.evaluate(PLUS_BUTTON_SCRIPT).await?;
        let (Some(x), Some(y)) = (point["x"].as_f64(), point["y"].as_f64()) else {
            return Err("probe: botão de anexos/+ não encontrado".to_owned());
        };
        session.client()?.click_at(x, y).await?;
        sleep(Duration::from_secs(1)).await;
        write_json(dir, "menu.json", &session.evaluate(MENU_SCRIPT).await?)?;
    }
    Ok(())
}

/// Starts the browser, maps the page and prints the JSON report; Chrome always closes.
pub async fn run_map(config: &Config, paths: &Paths, options: &MapOptions) -> Result<(), String> {
    if let Some(png) = &options.attach {
        check_png(png)?;
    }
    if let Some(dir) = &options.dump {
        ensure_private_dir(dir)?;
    }
    let mut config = config.clone();
    if let Some(url) = &options.open {
        config.chatgpt_url.clone_from(url);
    }
    let _lock = lock_profile(paths, Instant::now() + LOCK_WAIT).await?;
    let mut session = BrowserSession::new(&config, paths);
    let report = map_page(&mut session, options).await;
    session.close();
    let text = serde_json::to_string_pretty(&report?).map_err(|error| error.to_string())?;
    println!("{text}");
    Ok(())
}

fn check_png(path: &Path) -> Result<(), String> {
    let mut head = [0u8; 8];
    std::io::Read::read_exact(
        &mut fs::File::open(path)
            .map_err(|error| format!("map: não consegui abrir {}: {error}", path.display()))?,
        &mut head,
    )
    .map_err(|_| format!("map: {} não é um PNG", path.display()))?;
    if head == PNG_MAGIC {
        Ok(())
    } else {
        Err(format!("map: {} não é um PNG", path.display()))
    }
}

/// One entry of the report: how the element was found (`css`, `aria` or `key`) and what matched.
fn element_entry(found: Option<(Strategy, &str, bool)>) -> Value {
    match found {
        Some((strategy, detail, visible)) => json!({
            "found": true, "strategy": strategy.as_str(), "detail": detail, "visible": visible
        }),
        None => json!({"found": false, "strategy": null, "detail": null, "visible": false}),
    }
}

/// Starts Chrome on the configured page and waits for the composer; a logged-out page has
/// none, so the map reports that instead of failing.
pub async fn load_home(session: &mut BrowserSession) -> Result<(), FlowError> {
    session.start().await?;
    let _ = session
        .wait_for_composer(Instant::now() + COMPOSER_WAIT)
        .await;
    sleep(HYDRATION_SETTLE).await;
    Ok(())
}

/// Locates every registry element on the current page without clicking or typing:
/// name → `element_entry`.
pub async fn locate_all(
    session: &BrowserSession,
) -> Result<serde_json::Map<String, Value>, String> {
    let mut elements = serde_json::Map::new();
    for element in Element::ALL {
        let located = session.try_locate(element, true).await?;
        let entry = element_entry(
            located
                .as_ref()
                .map(|found| (found.strategy, found.detail.as_str(), found.visible)),
        );
        elements.insert(element.name().to_owned(), entry);
    }
    Ok(elements)
}

async fn map_page(session: &mut BrowserSession, options: &MapOptions) -> Result<Value, String> {
    load_home(session).await?;
    if options.create_image {
        session.click_element(Element::Plus, STEP_WAIT).await?;
        session
            .click_element(Element::CreateImageItem, STEP_WAIT)
            .await?;
        sleep(MENU_SETTLE).await;
    }
    if let Some(png) = &options.attach {
        attach(session, png).await?;
    }
    let elements = locate_all(session).await?;
    let state = session.page_state().await?;
    let report = json!({
        "url": state.url,
        "ts": jiff::Timestamp::now().to_string(),
        "elements": elements,
    });
    if let Some(dir) = &options.dump {
        dump_page(session, dir).await?;
        write_json(dir, "elements.json", &report)?;
        let shot = session
            .client()?
            .call("Page.captureScreenshot", json!({"format": "png"}))
            .await?;
        let png = STANDARD
            .decode(shot["data"].as_str().unwrap_or_default())
            .map_err(|error| format!("screenshot inválido: {error}"))?;
        fs::write(dir.join("screenshot.png"), png)
            .map_err(|error| format!("Could not write screenshot.png: {error}"))?;
    }
    Ok(report)
}

/// `DOM.setFileInputFiles` on the file input found by css (no accessibility node can take files).
async fn attach(session: &BrowserSession, png: &Path) -> Result<(), String> {
    let located = session.try_locate(Element::FileInput, false).await?;
    if located.is_none_or(|found| found.strategy != Strategy::Css) {
        return Err("map: elemento `file_input` não encontrado por css; nada anexado".to_owned());
    }
    let absolute = fs::canonicalize(png)
        .map_err(|error| format!("map: não consegui resolver {}: {error}", png.display()))?;
    let cdp = session.client()?;
    let input = cdp
        .call(
            "Runtime.evaluate",
            json!({"expression": "document.querySelector('input[type=\"file\"]')"}),
        )
        .await?;
    let object_id = input["result"]["objectId"]
        .as_str()
        .ok_or("map: o input de arquivo sumiu antes de anexar")?;
    cdp.call(
        "DOM.setFileInputFiles",
        json!({"files": [absolute], "objectId": object_id}),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_carry_strategy_detail_and_visibility() {
        let found = element_entry(Some((Strategy::Aria, "button \"Send\"", true)));
        assert_eq!(found["found"], true);
        assert_eq!(found["strategy"], "aria");
        assert_eq!(found["visible"], true);
        let missing = element_entry(None);
        assert_eq!(missing["found"], false);
        assert!(missing["strategy"].is_null());
    }

    #[test]
    fn only_png_files_are_attachable() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("a.png");
        fs::write(&png, [&PNG_MAGIC[..], b"rest"].concat()).unwrap();
        assert!(check_png(&png).is_ok());
        let text = dir.path().join("a.txt");
        fs::write(&text, "not a png at all").unwrap();
        assert!(check_png(&text).is_err());
        fs::write(&text, "x").unwrap();
        assert!(check_png(&text).is_err());
        assert!(check_png(&dir.path().join("missing.png")).is_err());
    }
}
