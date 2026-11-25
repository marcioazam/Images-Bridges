//! `probe --dump <dir>`: read-only DOM capture used to pick selectors (task 5).

use crate::{
    browser::{lock_profile, BrowserSession},
    config::{Config, Paths},
};
use serde_json::{json, Value};
use std::{fs, path::Path, time::Duration};
use tokio::time::{sleep, Instant};

const SETTLE: Duration = Duration::from_secs(5);
const LOCK_WAIT: Duration = Duration::from_secs(10);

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

pub async fn run(
    config: &Config,
    paths: &Paths,
    dir: &Path,
    click_plus: bool,
) -> Result<(), String> {
    crate::browser::ensure_private_dir(dir)?;
    let _lock = lock_profile(paths, Instant::now() + LOCK_WAIT).await?;
    let mut session = BrowserSession::new(config, paths);
    let result = capture(&mut session, dir, click_plus).await;
    session.close();
    result
}

async fn capture(session: &mut BrowserSession, dir: &Path, click_plus: bool) -> Result<(), String> {
    session.start().await?;
    sleep(SETTLE).await;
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
    )?;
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
