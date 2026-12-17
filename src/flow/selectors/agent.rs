//! The agent composer of the redesigned Flow (seen 2026-12-16): its settings button and the read-only
//! probe of the dialog that button opens and of the `/` command popup (`nanobanana_status` with
//! `check_ui`, docs/2026-12-16-nanobanana-flow-redesenhado.md). Only the button, the dialog's menu
//! openers and the "Padrões de imagem" row (`flow::agent::panel`) are clicked; no mode, switch, radio,
//! option or entry is, and Escape closes everything. The generation side lives in `flow::agent`.

use super::{Find, Target, COMPOSER_CSS};
use crate::browser::BrowserSession;
use crate::flow::agent::{ImageProbe, SlashProbe};
use crate::telemetry::{
    artifacts,
    error::{ErrorKind, FlowError},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{path::Path, time::Duration};
use tokio::time::{sleep, Instant};
use tracing::warn;

pub(super) const AGENT_SETTINGS: &str = "agent_settings";
/// Prefixes of the button's accessible name ("Agent settings, Standard").
pub(super) const SETTINGS_NAMES: [&str; 2] = ["Agent settings", "Configurações do agente"];
pub(in crate::flow) const CLICK_WAIT: Duration = Duration::from_secs(10);
/// Waiting for the dialog, a menu or the popup to show, and for each to go after Escape.
pub(in crate::flow) const OPEN_WAIT: Duration = Duration::from_secs(4);
pub(in crate::flow) const GONE_WAIT: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(100);
const MAX_MENUS: usize = 4;
const CLEAR_WAIT: Duration = Duration::from_secs(4);

/// Css side of `agent_settings`.
pub(super) fn settings_css() -> String {
    r#"firstVisible('button.agent-settings-button') || [...document.querySelectorAll('button[aria-haspopup="dialog"]')].find((b) => visible(b) && /^(Agent settings|Configurações do agente)/.test(b.getAttribute('aria-label') || '')) || null"#.to_owned()
}

/// `button` and `dialog`: what the button opened (its `aria-controls`, else a `role=dialog` newer
/// than the `before` ones, else, while it is expanded, an overlay pane that is not a menu), and
/// the helpers that name controls and find the menu openers.
pub(in crate::flow) fn dialog_prelude(before: usize) -> String {
    format!(
        r"const button = {button};
const outside = (e) => visible(e) && !(button && e.contains(button));
const ownedId = button && button.getAttribute('aria-controls');
const owned = ownedId ? document.getElementById(ownedId) : null;
const dialogs = [...document.querySelectorAll('[role=dialog]')].filter(outside);
const panes = button && button.getAttribute('aria-expanded') === 'true' ? [...document.querySelectorAll('.cdk-overlay-pane')].filter((p) => outside(p) && !p.querySelector('[role=menu]')) : [];
const dialog = (owned && visible(owned) ? owned : null) || (dialogs.length > {before} ? dialogs[dialogs.length - 1] : null) || panes[panes.length - 1] || null;
const short = (t, n) => norm(t).replace(/\bhttps?:\/\/\S+/gi, '').trim().slice(0, n);
const named = (e) => {{ const by = (e.getAttribute('aria-labelledby') || '').split(/\s+/).map((id) => id && document.getElementById(id)).find(Boolean); return short(e.getAttribute('aria-label') || (by ? by.textContent : '') || text(e), 80); }};
const openers = (d) => [...d.querySelectorAll('[aria-haspopup]')].filter((e) => visible(e) && e.getAttribute('aria-haspopup') !== 'false' && !e.disabled && e.getAttribute('aria-disabled') !== 'true' && !/^(radio|switch|checkbox|option|tab|menuitem\w*)$/.test(e.getAttribute('role') || ''));",
        button = settings_css()
    )
}

pub(in crate::flow) const HTML_MAX: usize = 200 * 1024;
pub(in crate::flow) const CONTROLS: &str = "button, input, select, textarea, a[href], [role=button], [role=radio], [role=switch], [role=checkbox], [role=tab], [role=option], [role=combobox], [role=slider], [role=menuitem], [role=menuitemradio], [role=menuitemcheckbox]";

pub(in crate::flow) fn button_script() -> String {
    format!(
        "{}\nreturn button ? {{ mode: short(text(button.querySelector('.agent-settings-label') || button), 80) || null, label: button.getAttribute('aria-label'), dialogs: dialogs.length }} : null;",
        dialog_prelude(0)
    )
}

/// The dialog's title, headings and every visible control with its state, plus its outerHTML.
pub(in crate::flow) fn dialog_script(before: usize) -> String {
    format!(
        r"{prelude}
if (!dialog) return null;
const by = (dialog.getAttribute('aria-labelledby') || '').split(/\s+/).map((id) => id && document.getElementById(id)).find(Boolean);
const head = dialog.querySelector('h1, h2, h3, [role=heading]');
const title = short(by ? by.textContent : (dialog.getAttribute('aria-label') || (head ? head.textContent : '')), 80) || null;
const headings = [...dialog.querySelectorAll('h1, h2, h3, h4, h5, h6, [role=heading]')].filter(visible).slice(0, 20).map((h) => short(h.textContent, 80));
const controls = [...dialog.querySelectorAll({controls})].filter(visible).slice(0, 60).map((e) => ({{ tag: e.tagName.toLowerCase(), role: e.getAttribute('role'), name: named(e), checked: e.getAttribute('aria-checked') ?? (['checkbox', 'radio'].includes(e.type) ? String(e.checked) : null), pressed: e.getAttribute('aria-pressed'), selected: e.getAttribute('aria-selected'), expanded: e.getAttribute('aria-expanded'), haspopup: e.getAttribute('aria-haspopup'), disabled: !!(e.disabled || e.getAttribute('aria-disabled') === 'true') }}));
return {{ title, headings, controls, openers: openers(dialog).length, html: dialog.outerHTML.slice(0, {HTML_MAX}) }};",
        prelude = dialog_prelude(before),
        controls = Value::from(CONTROLS)
    )
}

/// The `index`-th menu opener of the dialog.
pub(in crate::flow) fn opener_css(index: usize, before: usize) -> String {
    format!(
        "(() => {{ {}\nreturn dialog ? openers(dialog)[{index}] || null : null; }})()",
        dialog_prelude(before)
    )
}

/// The entries of the menu the `index`-th opener opened (outside the dialog), like
/// `menu_entries`, with their checked state.
pub(in crate::flow) fn menu_script(index: usize, before: usize) -> String {
    format!(
        r"{}
const opener = dialog ? openers(dialog)[{index}] || null : null;
const items = [...document.querySelectorAll('[role=menuitem], [role=menuitemradio], [role=menuitemcheckbox], [role=option]')].filter((e) => visible(e) && !(dialog && dialog.contains(e)));
const box = items.length ? (items[0].closest('[role=menu], [role=listbox], .cdk-overlay-pane') || items[0].parentElement) : null;
return {{ dialog: !!dialog, opener: opener ? named(opener) : null, expanded: opener ? opener.getAttribute('aria-expanded') : null, entries: items.slice(0, 40).map((e) => ({{ text: short(label(e), 80), checked: e.getAttribute('aria-checked') ?? e.getAttribute('aria-selected') }})), html: box ? box.outerHTML.slice(0, {HTML_MAX}) : '' }};",
        dialog_prelude(before)
    )
}

const POPUPS: &str = "[role=listbox], [role=menu], .cdk-overlay-pane";

fn popup_count_script() -> String {
    format!(
        "return [...document.querySelectorAll({})].filter(visible).length;",
        Value::from(POPUPS)
    )
}

/// The `/` popup: the editor's `aria-controls`/`aria-owns`, else the last of more than `before`
/// visible listboxes, menus and overlay panes; up to 40 entries.
fn popup_script(before: usize) -> String {
    format!(
        r"const short = (t, n) => norm(t).replace(/\bhttps?:\/\/\S+/gi, '').trim().slice(0, n);
const editor = firstVisible({composer});
const ownedId = editor && (editor.getAttribute('aria-controls') || editor.getAttribute('aria-owns'));
const owned = ownedId ? document.getElementById(ownedId) : null;
const all = [...document.querySelectorAll({popups})].filter(visible);
const popup = (owned && visible(owned) ? owned : null) || (all.length > {before} ? all[all.length - 1] : null);
if (!popup) return null;
const list = popup.matches('[role=listbox], [role=menu]') ? popup : (popup.querySelector('[role=listbox], [role=menu]') || popup);
let items = [...list.querySelectorAll('[role=option], [role=menuitem], [role=menuitemradio], [role=menuitemcheckbox]')].filter(visible);
if (!items.length) items = [...list.querySelectorAll('li, button')].filter(visible);
const second = (e) => {{ const s = e.querySelector('[class*=description], [class*=secondary], [class*=subtitle], small'); return s ? norm(s.textContent) : ''; }};
return {{ kind: list.getAttribute('role') || list.tagName.toLowerCase(), html: popup.outerHTML.slice(0, {HTML_MAX}), entries: items.slice(0, 40).map((e) => {{ const s = second(e); const whole = text(e); return {{ text: short(s && whole.endsWith(s) ? whole.slice(0, -s.length) : whole, 120), label: e.getAttribute('aria-label'), role: e.getAttribute('role') || e.tagName.toLowerCase(), secondary: s ? short(s, 120) : null }}; }}) }};",
        composer = Value::from(COMPOSER_CSS),
        popups = Value::from(POPUPS)
    )
}

#[derive(Debug, Deserialize)]
pub(in crate::flow) struct Button {
    pub mode: Option<String>,
    label: Option<String>,
    pub dialogs: usize,
}

#[derive(Debug, Deserialize)]
struct Dialog {
    title: Option<String>,
    headings: Vec<String>,
    controls: Vec<Value>,
    openers: usize,
    html: String,
}

#[derive(Debug, Deserialize)]
pub(in crate::flow) struct Menu {
    dialog: bool,
    pub opener: Option<String>,
    expanded: Option<String>,
    pub entries: Vec<Value>,
    pub html: String,
}

impl Menu {
    pub(in crate::flow) fn open(&self) -> bool {
        !self.entries.is_empty() || self.expanded.as_deref() == Some("true")
    }
}

#[derive(Debug, Deserialize)]
struct Popup {
    kind: String,
    html: String,
    entries: Vec<Value>,
}

impl BrowserSession {
    /// Evaluates `body` until `done` holds or `wait` passes; returns the last reading.
    pub(in crate::flow) async fn poll_until<T: for<'de> Deserialize<'de>>(
        &self,
        body: &str,
        wait: Duration,
        done: impl Fn(&T) -> bool,
    ) -> Result<T, String> {
        let started = Instant::now();
        loop {
            let value: T = self.flow_eval(body).await?;
            if done(&value) || started.elapsed() >= wait {
                return Ok(value);
            }
            sleep(POLL).await;
        }
    }

    /// Read-only probe of the agent composer: the dialog of its settings button (title,
    /// controls, up to `MAX_MENUS` menus, the "Padrões de imagem" sub-panel), then with
    /// `probe` the `/` popup (and the chosen `/image`, cleaned up). `closed` = the dialog went with
    /// Escape (else the caller closes the browser). The HTML read goes to a per-check artifacts
    /// directory under `state_dir`. Also returns `options` mapped from the sub-panel (null when
    /// it cannot be mapped).
    pub(in crate::flow) async fn probe_agent(
        &self,
        probe: SlashProbe,
        state_dir: Option<&Path>,
    ) -> Result<(Value, Value), FlowError> {
        let Some(button) = self.flow_eval::<Option<Button>>(&button_script()).await? else {
            return Ok((Value::Null, Value::Null));
        };
        let before = button.dialogs;
        self.flow_click(&Target::AgentSettings.find(), CLICK_WAIT)
            .await?;
        let dialog: Option<Dialog> = self
            .poll_until(&dialog_script(before), OPEN_WAIT, Option::is_some)
            .await?;
        let mut html = Vec::new();
        let mut menus = Vec::new();
        if let Some(dialog) = &dialog {
            html.push(dialog.html.clone());
            for index in 0..dialog.openers.min(MAX_MENUS) {
                let (menu, still_open) = self.agent_menu(index, before).await?;
                html.push(menu.html);
                menus.push(json!({"opener": menu.opener, "entries": menu.entries}));
                if !still_open {
                    warn!("the agent settings dialog went with a menu's Escape");
                    break;
                }
            }
        }
        let defaults = match dialog {
            Some(_) => self.probe_image_defaults(before).await?,
            None => None,
        };
        let closed = self.close_agent_dialog(before).await?;
        let (popup, image) = match (probe, closed) {
            (SlashProbe::Off, _) => (None, None),
            (_, false) => {
                warn!("the agent settings dialog is still open: no `/` probe");
                (None, None)
            }
            (_, true) => {
                self.probe_commands(probe == SlashProbe::ImageCommand)
                    .await?
            }
        };
        let artifacts_dir = state_dir.and_then(|dir| {
            let commands_html = popup
                .as_ref()
                .and_then(|p| p.as_ref())
                .map(|p| p.html.as_str());
            let image_html = image.as_ref().map_or("", |i| i.html.as_str());
            let settings_html = image.as_ref().map_or("", |i| i.settings_html.as_str());
            artifacts::save_check(
                dir,
                &[
                    ("agent_settings.html", &html.join("\n")),
                    (
                        "image_defaults.html",
                        defaults.as_ref().map_or("", |d| d.html.as_str()),
                    ),
                    ("commands.html", commands_html.unwrap_or_default()),
                    ("image_command.html", image_html),
                    ("direct_settings.html", settings_html),
                ],
            )
        });
        let found = popup.as_ref().map(|p| p.as_ref());
        let options = defaults.as_ref().map_or(Value::Null, |d| d.options.clone());
        let agent = json!({
            "mode": button.mode, "label": button.label, "dialog": dialog.is_some(),
            "title": dialog.as_ref().and_then(|d| d.title.clone()),
            "headings": dialog.as_ref().map_or(&[][..], |d| &d.headings),
            "controls": dialog.as_ref().map_or(&[][..], |d| &d.controls),
            "menus": menus, "closed": closed,
            "image_defaults": defaults.map(|d| d.output),
            "commands": found.map(|p| p.map_or(&[][..], |p| &p.entries)),
            "commands_popup": found.flatten().map(|p| &p.kind),
            "image_command": image.map(|i| i.output),
            "artifacts_dir": artifacts_dir,
        });
        Ok((agent, options))
    }

    /// Opens the `index`-th menu of the dialog, reads it and closes it with Escape (only when
    /// something opened). Also returns whether the dialog is still open.
    pub(in crate::flow) async fn agent_menu(
        &self,
        index: usize,
        before: usize,
    ) -> Result<(Menu, bool), FlowError> {
        let script = menu_script(index, before);
        let opener: Menu = self.flow_eval(&script).await?;
        let name = opener.opener.unwrap_or_default();
        let names = [name.as_str()];
        let find = Find {
            name: "agent_menu",
            css: opener_css(index, before),
            role: "button",
            names: &names,
            contains: false,
        };
        self.flow_click(&find, CLICK_WAIT).await?;
        let menu: Menu = self.poll_until(&script, OPEN_WAIT, Menu::open).await?;
        if !menu.open() {
            return Ok((menu, true));
        }
        self.press_escape().await?;
        let after: Menu = self
            .poll_until(&script, GONE_WAIT, |menu: &Menu| !menu.open())
            .await?;
        Ok((menu, after.dialog))
    }

    /// Escape, then up to `GONE_WAIT` for the dialog to go (`aria-expanded="false"` or no
    /// dialog). `false` when it stays: it is never clicked closed.
    pub(in crate::flow) async fn close_agent_dialog(
        &self,
        before: usize,
    ) -> Result<bool, FlowError> {
        let script = dialog_script(before);
        if self.flow_eval::<Option<Value>>(&script).await?.is_none() {
            return Ok(true);
        }
        self.press_escape().await?;
        let left: Option<Value> = self.poll_until(&script, GONE_WAIT, Option::is_none).await?;
        if left.is_some() {
            warn!("the agent settings dialog stayed open after Escape; it is never clicked");
        }
        Ok(left.is_none())
    }

    /// Types one `/` in the agent editor and reads the popup it opens, then Escape and an empty
    /// editor again (the clear path; with attachments, one Backspace so they stay). `None` when
    /// there is no editor; `Some(None)` when no popup showed. Never Enter; an entry only with
    /// `image`: one click on `/image` from that same popup, read and cleaned up by the probe.
    async fn probe_commands(
        &self,
        image: bool,
    ) -> Result<(Option<Option<Popup>>, Option<ImageProbe>), FlowError> {
        let composer = Target::Composer.find();
        if self.flow_find(&composer, true).await?.is_none() {
            warn!("no agent editor on the page: no `/` probe");
            return Ok((None, None));
        }
        let chips = self.grid_state().await?.chips;
        let before: usize = self.flow_eval(&popup_count_script()).await?;
        self.type_slash().await?;
        let script = popup_script(before);
        let popup: Option<Popup> = self.poll_until(&script, OPEN_WAIT, Option::is_some).await?;
        let probe = if image {
            Some(self.probe_image_command().await?)
        } else {
            None
        };
        if probe.as_ref().is_some_and(|probe| probe.clicked) {
            return Ok((Some(popup), probe));
        }
        if popup.is_some() {
            self.press_escape().await?;
            self.poll_until(&script, GONE_WAIT, |popup: &Option<Popup>| popup.is_none())
                .await?;
        }
        if chips == 0 {
            self.clear_composer().await?;
        } else {
            self.erase_slash().await?;
        }
        Ok((Some(popup), probe))
    }

    /// A click into the agent editor, then one `/` key (it opens the command popup).
    pub(in crate::flow) async fn type_slash(&self) -> Result<(), FlowError> {
        self.flow_click(&Target::Composer.find(), CLICK_WAIT)
            .await?;
        let cdp = self.cdp()?;
        for kind in ["keyDown", "keyUp"] {
            cdp.call(
                "Input.dispatchKeyEvent",
                json!({"type": kind, "key": "/", "code": "Slash", "text": if kind == "keyDown" { "/" } else { "" }, "windowsVirtualKeyCode": 191}),
            )
            .await?;
        }
        Ok(())
    }

    /// One Backspace for the typed `/`, then the editor must read empty.
    async fn erase_slash(&self) -> Result<(), FlowError> {
        self.key("Backspace", "Backspace", 8, 0).await?;
        let started = Instant::now();
        while !self.grid_state().await?.composer_text.is_empty() {
            if started.elapsed() >= CLEAR_WAIT {
                return Err(FlowError::new(
                    ErrorKind::ComposerStuck,
                    "o composer do Flow não esvaziou depois da sonda de comandos",
                ));
            }
            sleep(POLL).await;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_settings_button_has_css_and_aria_strategies() {
        let find = Target::AgentSettings.find();
        assert_eq!(find.name, AGENT_SETTINGS);
        assert_eq!(
            (find.role, find.names, find.contains),
            ("button", &SETTINGS_NAMES[..], true)
        );
        for part in [
            "firstVisible('button.agent-settings-button')",
            r#"button[aria-haspopup="dialog"]"#,
            "/^(Agent settings|Configurações do agente)/",
        ] {
            assert!(find.css.contains(part), "{part} in {}", find.css);
        }
    }

    #[test]
    fn the_probe_scripts_read_and_never_click() {
        let scripts = [
            button_script(),
            dialog_script(1),
            opener_css(2, 1),
            menu_script(2, 1),
            popup_count_script(),
            popup_script(3),
        ];
        for script in &scripts {
            for forbidden in [".click(", "dispatchEvent", "scrollIntoView", ".focus("] {
                assert!(!script.contains(forbidden), "{forbidden} in {script}");
            }
        }
        let dialog = dialog_script(1);
        for part in [
            "dialogs.length > 1",
            "aria-controls",
            "getAttribute('aria-expanded') === 'true'",
            "!p.querySelector('[role=menu]')",
            "pressed: e.getAttribute('aria-pressed')",
            "selected: e.getAttribute('aria-selected')",
            ".slice(0, 204800)",
        ] {
            assert!(dialog.contains(part), "{part} in {dialog}");
        }
        assert!(opener_css(2, 1).contains("openers(dialog)[2]"));
        assert!(menu_script(2, 1).contains("!(dialog && dialog.contains(e))"));
        let popup = popup_script(3);
        assert!(popup.contains("all.length > 3") && popup.contains("items.slice(0, 40)"));
        assert!(popup.contains("aria-owns"));
    }

    #[test]
    fn a_menu_is_open_with_entries_or_an_expanded_opener() {
        let menu = |entries: Vec<Value>, expanded: Option<&str>| Menu {
            dialog: true,
            opener: None,
            expanded: expanded.map(str::to_owned),
            entries,
            html: String::new(),
        };
        assert!(menu(vec![json!({"text": "a"})], None).open());
        assert!(menu(vec![], Some("true")).open());
        assert!(!menu(vec![], Some("false")).open() && !menu(vec![], None).open());
    }
}
