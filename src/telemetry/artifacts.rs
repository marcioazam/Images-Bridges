//! Error artifacts (AC6): screenshot, DOM of `main`, body-level dialogs, element state and
//! console errors saved
//! under `$STATE/artifacts/<call_id>/` before Chrome closes. They hold the conversation DOM:
//! dirs 0700, files 0600, only the last `KEEP` directories survive (A3, A6).

use super::private_dir;
use crate::{
    browser::BrowserSession,
    chatgpt::selectors::{COMPOSER_SELECTORS, SEND_SELECTORS, STOP_SELECTORS},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use tokio::time::timeout;
use tracing::warn;

pub const KEEP: usize = 50;
/// Own budget, outside the generation deadline.
const BUDGET: Duration = Duration::from_secs(5);
const DOM_MAX_BYTES: usize = 2 * 1024 * 1024;
const OVERLAYS_MAX_BYTES: usize = 200 * 1024;
/// Roles and attributes of a modal dialog (the Flow announcement modal,
/// docs/2026-12-16-nanobanana-modal-do-flow.md).
pub const DIALOGS: &str = r#"[role=dialog], [role=alertdialog], [aria-modal="true"], dialog[open]"#;

/// ` (call_id <id>, artefatos: <dir>)` or ` (call_id <id>)` appended to a client error.
pub fn with_call_suffix(message: &str, call_id: &str, artifact: Option<&Path>) -> String {
    match artifact {
        Some(dir) => format!(
            "{message} (call_id {call_id}, artefatos: {})",
            dir.display()
        ),
        None => format!("{message} (call_id {call_id})"),
    }
}

fn truncate_utf8(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Names to delete so only the newest `keep` remain. Names are UUIDv7 call ids, so ties in
/// the modification time fall back to the name (time-ordered).
pub fn directories_to_prune(mut entries: Vec<(String, SystemTime)>, keep: usize) -> Vec<String> {
    entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    entries
        .into_iter()
        .skip(keep)
        .map(|(name, _)| name)
        .collect()
}

fn prune(root: &Path, keep: usize) {
    let Ok(read) = fs::read_dir(root) else { return };
    let entries: Vec<(String, SystemTime)> = read
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((entry.file_name().to_string_lossy().into_owned(), modified))
        })
        .collect();
    for name in directories_to_prune(entries, keep) {
        if let Err(error) = fs::remove_dir_all(root.join(&name)) {
            warn!(%error, name, "could not prune an old artifact directory");
        }
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?
        .write_all(bytes)
}

fn js_list(selectors: &[&str]) -> String {
    Value::from(selectors.to_vec()).to_string()
}

/// Composer / Send / Stop state, independent of the flow's own `visible` (a disabled Send
/// must still be reported).
fn elements_script() -> String {
    format!(
        r#"(() => {{
const q = (sels) => sels.flatMap((s) => {{ try {{ return [...document.querySelectorAll(s)]; }} catch (e) {{ return []; }} }});
const vis = (el) => {{ const st = getComputedStyle(el); const r = el.getBoundingClientRect(); return st.display !== 'none' && st.visibility !== 'hidden' && r.width > 0 && r.height > 0; }};
const composer = q({composers}).find(vis) || null;
const text = composer ? String(composer.value ?? composer.innerText ?? '') : '';
const sends = q({sends});
const send = sends.find(vis) || sends[0] || null;
return {{
  url: location.href,
  composer: {{ exists: Boolean(composer), text_len: text.length }},
  send: {{ exists: Boolean(send), visible: Boolean(send && vis(send)), disabled: Boolean(send && send.disabled), aria_disabled: send ? send.getAttribute('aria-disabled') : null }},
  stop: {{ visible: q({stops}).some(vis) }}
}};
}})()"#,
        composers = js_list(COMPOSER_SELECTORS),
        sends = js_list(SEND_SELECTORS),
        stops = js_list(STOP_SELECTORS),
    )
}

/// Visible dialogs (`DIALOGS`) outside `<main>`, outermost only: the body-level overlays
/// `dom.html` misses.
fn overlays_script() -> String {
    format!(
        r#"(() => {{
const sel = {dialogs};
const main = document.querySelector('main');
const vis = (el) => {{ const st = getComputedStyle(el); const r = el.getBoundingClientRect(); return st.display !== 'none' && st.visibility !== 'hidden' && r.width > 0 && r.height > 0; }};
return [...document.querySelectorAll(sel)].filter((el) => vis(el) && !(main && main.contains(el)) && !el.parentElement?.closest(sel)).map((el) => el.outerHTML).join('\n');
}})()"#,
        dialogs = Value::from(DIALOGS)
    )
}

fn valid_call_id(call_id: &str) -> bool {
    !call_id.is_empty()
        && call_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

async fn capture_files(session: &BrowserSession, dir: &Path) {
    let Ok(cdp) = session.client() else { return };
    let save = |name: &str, bytes: Vec<u8>| {
        if let Err(error) = write_private(&dir.join(name), &bytes) {
            warn!(%error, name, "could not write an artifact");
        }
    };
    let console = json!(cdp.console_entries());
    save("console.json", console.to_string().into_bytes());
    match cdp.evaluate(&elements_script()).await {
        Ok(state) => save("elements.json", state.to_string().into_bytes()),
        Err(error) => warn!(%error, "elements artifact failed"),
    }
    match cdp
        .call("Page.captureScreenshot", json!({"format": "png"}))
        .await
    {
        Ok(result) => match result["data"].as_str().map(|data| STANDARD.decode(data)) {
            Some(Ok(png)) => save("screenshot.png", png),
            _ => warn!("screenshot had no decodable data"),
        },
        Err(error) => warn!(%error, "screenshot artifact failed"),
    }
    let dom =
        "(document.querySelector('main') || document.body || document.documentElement).outerHTML";
    match cdp.evaluate(dom).await {
        Ok(Value::String(html)) => save(
            "dom.html",
            truncate_utf8(&html, DOM_MAX_BYTES).as_bytes().to_vec(),
        ),
        Ok(_) => {}
        Err(error) => warn!(%error, "dom artifact failed"),
    }
    match cdp.evaluate(&overlays_script()).await {
        Ok(Value::String(html)) if !html.is_empty() => save(
            "overlays.html",
            truncate_utf8(&html, OVERLAYS_MAX_BYTES).as_bytes().to_vec(),
        ),
        Ok(_) => {}
        Err(error) => warn!(%error, "overlays artifact failed"),
    }
}

/// Saves the artifacts of a failed call whose page is still alive; `None` when nothing could
/// be saved. Call it before closing Chrome. Never fails the call.
pub async fn capture(session: &BrowserSession, call_id: &str, state_dir: &Path) -> Option<PathBuf> {
    if !valid_call_id(call_id) || session.client().is_err() {
        return None;
    }
    let root = state_dir.join("artifacts");
    let dir = root.join(call_id);
    if let Err(error) = private_dir(&root).and_then(|()| private_dir(&dir)) {
        warn!(%error, "could not create the artifact directory");
        return None;
    }
    if timeout(BUDGET, capture_files(session, &dir)).await.is_err() {
        warn!("artifact capture exceeded its 5 s budget");
    }
    let saved = fs::read_dir(&dir).is_ok_and(|mut entries| entries.next().is_some());
    prune(&root, KEEP);
    if saved {
        Some(dir)
    } else {
        let _ = fs::remove_dir(&dir);
        None
    }
}

/// Saves the HTML a read-only UI check read (`nanobanana_status` with `check_ui`) under
/// `$STATE/artifacts/check-<uuid>/`, like `dom.html`: dir 0700, files 0600, at most
/// `OVERLAYS_MAX_BYTES` (200 KB) in total, retention `KEEP`. Empty files are skipped; `None`
/// when nothing was saved. Never fails the check.
pub fn save_check(state_dir: &Path, files: &[(&str, &str)]) -> Option<PathBuf> {
    let root = state_dir.join("artifacts");
    let dir = root.join(format!("check-{}", uuid::Uuid::now_v7().simple()));
    if files.iter().all(|(_, text)| text.is_empty()) {
        return None;
    }
    if let Err(error) = private_dir(&root).and_then(|()| private_dir(&dir)) {
        warn!(%error, "could not create the check artifact directory");
        return None;
    }
    let mut left = OVERLAYS_MAX_BYTES;
    for (name, text) in files.iter().filter(|(_, text)| !text.is_empty()) {
        let kept = truncate_utf8(text, left);
        left -= kept.len();
        if let Err(error) = write_private(&dir.join(name), kept.as_bytes()) {
            warn!(%error, name, "could not write a check artifact");
        }
    }
    prune(&root, KEEP);
    Some(dir)
}

/// Saves one text file of a call (the agent transcript) under `$STATE/artifacts/<call_id>/`, next to
/// what `capture` saves: dir 0700, file 0600, at most `OVERLAYS_MAX_BYTES` (200 KB), retention
/// `KEEP`. `None` (nothing written) for empty text or a bad call id. Never fails the call.
pub fn save_call_text(state_dir: &Path, call_id: &str, name: &str, text: &str) -> Option<PathBuf> {
    if !valid_call_id(call_id) || text.is_empty() {
        return None;
    }
    let root = state_dir.join("artifacts");
    let dir = root.join(call_id);
    if let Err(error) = private_dir(&root).and_then(|()| private_dir(&dir)) {
        warn!(%error, "could not create the artifact directory");
        return None;
    }
    let path = dir.join(name);
    let saved = write_private(&path, truncate_utf8(text, OVERLAYS_MAX_BYTES).as_bytes());
    prune(&root, KEEP);
    match saved {
        Ok(()) => Some(path),
        Err(error) => {
            warn!(%error, name, "could not write a call artifact");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn call_text_is_private_bounded_and_skips_empty_or_bad_ids() {
        let state = tempfile::tempdir().unwrap();
        assert!(save_call_text(state.path(), "id1", "t.txt", "").is_none());
        assert!(save_call_text(state.path(), "../x", "t.txt", "a").is_none());
        let big = "é".repeat(OVERLAYS_MAX_BYTES);
        let path = save_call_text(state.path(), "id1", "t.txt", &big).unwrap();
        assert_eq!(path, state.path().join("artifacts/id1/t.txt"));
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        assert!(fs::metadata(&path).unwrap().len() <= OVERLAYS_MAX_BYTES as u64);
        assert!(fs::read_to_string(&path).is_ok(), "valid UTF-8");
    }

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn retention_keeps_the_newest_50() {
        let entries: Vec<(String, SystemTime)> =
            (0..60).map(|i| (format!("d{i:02}"), at(i))).collect();
        let pruned = directories_to_prune(entries.clone(), KEEP);
        assert_eq!(pruned.len(), 10);
        assert!(
            pruned.iter().all(|name| name.as_str() < "d10"),
            "{pruned:?}"
        );
        assert!(directories_to_prune(entries[..50].to_vec(), KEEP).is_empty());
        assert!(directories_to_prune(vec![], KEEP).is_empty());
        let same = vec![("a".to_owned(), at(1)), ("b".to_owned(), at(1))];
        assert_eq!(directories_to_prune(same, 1), ["a"]);
    }

    #[test]
    fn prune_removes_only_old_directories() {
        let root = tempfile::tempdir().unwrap();
        for i in 0..4 {
            fs::create_dir(root.path().join(format!("d{i}"))).unwrap();
            std::thread::sleep(Duration::from_millis(15));
        }
        fs::write(root.path().join("stray.txt"), b"x").unwrap();
        prune(root.path(), 2);
        let mut left: Vec<String> = fs::read_dir(root.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["d2", "d3", "stray.txt"]);
    }

    #[test]
    fn private_modes() {
        let state = tempfile::tempdir().unwrap();
        let dir = state.path().join("artifacts").join("id");
        private_dir(&dir).unwrap();
        let file = dir.join("dom.html");
        write_private(&file, b"<main/>").unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&file), 0o600);
    }

    #[test]
    fn message_suffix() {
        assert_eq!(
            with_call_suffix("falhou", "abc", Some(Path::new("/s/artifacts/abc"))),
            "falhou (call_id abc, artefatos: /s/artifacts/abc)"
        );
        assert_eq!(
            with_call_suffix("falhou", "abc", None),
            "falhou (call_id abc)"
        );
    }

    #[test]
    fn dom_truncates_on_a_char_boundary() {
        assert_eq!(truncate_utf8("abc", 10), "abc");
        assert_eq!(truncate_utf8("aéb", 2), "a");
        assert_eq!(truncate_utf8("aéb", 3), "aé");
    }

    #[test]
    fn overlays_are_the_visible_dialogs_outside_main() {
        let script = overlays_script();
        for part in [
            r#"const sel = "[role=dialog], [role=alertdialog], [aria-modal=\"true\"], dialog[open]";"#,
            "!(main && main.contains(el))",
            "!el.parentElement?.closest(sel)",
            "el.outerHTML",
        ] {
            assert!(script.contains(part), "{part} in {script}");
        }
    }

    #[test]
    fn check_artifacts_are_private_and_share_200_kb() {
        let state = tempfile::tempdir().unwrap();
        assert!(save_check(state.path(), &[("a.html", "")]).is_none());
        let big = "é".repeat(OVERLAYS_MAX_BYTES);
        let dir = save_check(
            state.path(),
            &[("agent_settings.html", "<div/>"), ("commands.html", &big)],
        )
        .unwrap();
        assert!(dir.starts_with(state.path().join("artifacts")));
        assert!(dir
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("check-"));
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join("agent_settings.html")), 0o600);
        let total = fs::metadata(dir.join("agent_settings.html")).unwrap().len()
            + fs::metadata(dir.join("commands.html")).unwrap().len();
        assert!(total <= OVERLAYS_MAX_BYTES as u64, "{total}");
        assert!(
            fs::read_to_string(dir.join("commands.html")).is_ok(),
            "valid UTF-8"
        );
    }

    #[test]
    fn call_ids_are_path_safe() {
        assert!(valid_call_id("0192-abcd_1"));
        for bad in ["", "../x", "a/b", "a b"] {
            assert!(!valid_call_id(bad), "{bad}");
        }
    }
}
