//! Browser side of the "Padrões de imagem" sub-panel of the agent settings dialog
//! (docs/2026-12-17-nanobanana-flow-agente-imagem.md), read only by `check_ui` since stage 2c: the row that opens it,
//! its title, controls, radio groups and the menus its openers open (each closed with Escape) and the way back
//! (Escape, else its back control). Nothing in it is ever chosen.

use super::defaults::{self, Entry, Group, Kind};
use crate::browser::BrowserSession;
use crate::flow::selectors::{
    agent::{dialog_prelude, CLICK_WAIT, CONTROLS, GONE_WAIT, HTML_MAX, OPEN_WAIT},
    Find,
};
use crate::telemetry::error::{ErrorKind, FlowError};
use serde::Deserialize;
use serde_json::{json, Value};
use tracing::warn;

/// Menu openers read in the sub-panel (the brief's bound).
const MAX_OPENERS: usize = 6;

/// The dialog (`dialog_prelude`) as the sub-panel shows it, or as its main view when the row is still there.
fn panel_script(before: usize) -> String {
    format!(
        r"{prelude}
if (!dialog) return null;
const row = [...dialog.querySelectorAll('button.image-defaults-row')].find(visible) || null;
const head = [...dialog.querySelectorAll('h1, h2, h3, h4, [role=heading]')].find(visible);
const controls = [...dialog.querySelectorAll({controls})].filter(visible).slice(0, 60).map((e) => ({{ tag: e.tagName.toLowerCase(), role: e.getAttribute('role'), name: named(e), checked: e.getAttribute('aria-checked') ?? (['checkbox', 'radio'].includes(e.type) ? String(e.checked) : null), pressed: e.getAttribute('aria-pressed'), selected: e.getAttribute('aria-selected'), expanded: e.getAttribute('aria-expanded'), disabled: !!(e.disabled || e.getAttribute('aria-disabled') === 'true') }}));
const groups = [...dialog.querySelectorAll('[role=radiogroup]')].filter(visible).map((g) => ({{ label: short(g.getAttribute('aria-label') || '', 80) || null, entries: radios(g).slice(0, 40).map((e) => ({{ text: short(label(e), 80), checked: (e.getAttribute('aria-checked') ?? String(!!e.querySelector('input:checked'))) === 'true', disabled: !!(e.disabled || e.getAttribute('aria-disabled') === 'true') }})) }}));
return {{ row: !!row, caption: row ? short(text(row.querySelector('.defaults-row-caption')), 120) || null : null, title: head ? short(head.textContent, 80) || null : null, controls, groups, openers: openers(dialog).length, html: dialog.outerHTML.slice(0, {HTML_MAX}) }};",
        prelude = radios_prelude(before),
        controls = Value::from(CONTROLS)
    )
}

/// `dialog_prelude` plus `radios(group)`: its `[role=radio]`, else the labels of its radio inputs.
fn radios_prelude(before: usize) -> String {
    format!(
        "{}\nconst radios = (g) => {{ const own = [...g.querySelectorAll('[role=radio]')].filter(visible); return own.length ? own : [...g.querySelectorAll('input[type=radio]')].map((i) => i.closest('label') || i).filter(visible); }};",
        dialog_prelude(before)
    )
}

/// A css-only finder (no accessibility fallback: a wrong match there could be a confirm toggle).
fn css_find(name: &'static str, role: &'static str, body: String) -> Find<'static> {
    Find {
        name,
        css: format!("(() => {{ {body} }})()"),
        role,
        names: &[],
        contains: false,
    }
}

fn row_find(before: usize) -> Find<'static> {
    css_find(
        "image_defaults",
        "button",
        format!(
            "{}\nreturn dialog ? [...dialog.querySelectorAll('button.image-defaults-row')].find(visible) || null : null;",
            dialog_prelude(before)
        ),
    )
}

/// The panel's back control: "Voltar"/"Back" or an `arrow_back` icon (navigation, not a choice).
fn back_find(before: usize) -> Find<'static> {
    css_find(
        "image_defaults_back",
        "button",
        format!(
            "{}\nreturn dialog ? [...dialog.querySelectorAll('button, [role=button]')].find((b) => visible(b) && (/^(voltar|back)$/i.test(b.getAttribute('aria-label') || text(b)) || icon(b) === 'arrow_back')) || null : null;",
            dialog_prelude(before)
        ),
    )
}

#[derive(Debug, Deserialize)]
struct RawGroup {
    label: Option<String>,
    entries: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Panel {
    /// The "Padrões de imagem" row is on screen: the dialog shows its main view, not the sub-panel.
    pub row: bool,
    pub caption: Option<String>,
    title: Option<String>,
    controls: Vec<Value>,
    groups: Vec<RawGroup>,
    openers: usize,
    html: String,
}

/// In the sub-panel (the dialog is open and its row is gone).
fn navigated(panel: &Option<Panel>) -> bool {
    panel.as_ref().is_some_and(|panel| !panel.row)
}

fn entry_of(value: &Value) -> Entry {
    Entry {
        text: value["text"].as_str().unwrap_or_default().to_owned(),
        checked: value["checked"] == "true",
        disabled: false,
    }
}

/// `check_ui`'s read of the sub-panel: the `agent.image_defaults` output, the `options` it maps to and its HTML.
pub(in crate::flow) struct ImageDefaults {
    pub output: Value,
    pub options: Value,
    pub html: String,
}

impl BrowserSession {
    pub(super) async fn image_panel(&self, before: usize) -> Result<Option<Panel>, String> {
        self.flow_eval(&panel_script(before)).await
    }

    /// Clicks the row once (navigation) and waits for the sub-panel; `None` when it did not open.
    pub(super) async fn open_image_defaults(
        &self,
        before: usize,
    ) -> Result<Option<Panel>, FlowError> {
        self.flow_click(&row_find(before), CLICK_WAIT).await?;
        let panel = self
            .poll_until(&panel_script(before), OPEN_WAIT, navigated)
            .await?;
        Ok(panel.filter(|panel| !panel.row))
    }

    /// The panel's radio groups and the menus of up to `MAX_OPENERS` openers (opened, read, Escape), each
    /// classified; also the HTML read. Selects nothing.
    async fn image_groups(
        &self,
        before: usize,
    ) -> Result<(Panel, Vec<Group>, Vec<String>), FlowError> {
        let panel = self.image_panel(before).await?.ok_or_else(|| {
            FlowError::new(
                ErrorKind::Internal,
                "o diálogo de configurações do agente fechou durante Padrões de imagem",
            )
        })?;
        let mut groups: Vec<Group> = panel
            .groups
            .iter()
            .enumerate()
            .map(|(index, group)| Group {
                label: group.label.clone(),
                kind: Kind::Radiogroup,
                index,
                dimension: defaults::classify(&group.entries),
                entries: group.entries.clone(),
            })
            .collect();
        let mut html = vec![panel.html.clone()];
        for index in 0..panel.openers.min(MAX_OPENERS) {
            let (menu, still_open) = self.agent_menu(index, before).await?;
            let entries: Vec<Entry> = menu.entries.iter().map(entry_of).collect();
            html.push(menu.html);
            groups.push(Group {
                label: menu.opener,
                kind: Kind::Menu,
                index,
                dimension: defaults::classify(&entries),
                entries,
            });
            if !still_open {
                warn!("the agent settings dialog went with a menu's Escape");
                break;
            }
        }
        Ok((panel, groups, html))
    }

    /// Escape back to the dialog's main view (or out of the dialog); the panel's back control when
    /// Escape leaves it on screen. `true` when the sub-panel is gone.
    pub(super) async fn leave_image_defaults(&self, before: usize) -> Result<bool, FlowError> {
        if !navigated(&self.image_panel(before).await?) {
            return Ok(true);
        }
        self.press_escape().await?;
        let script = panel_script(before);
        let gone = |panel: &Option<Panel>| !navigated(panel);
        if gone(&self.poll_until(&script, GONE_WAIT, gone).await?) {
            return Ok(true);
        }
        let back = back_find(before);
        if self.flow_find(&back, false).await?.is_none() {
            warn!("Escape did not leave Padrões de imagem and it has no back control");
            return Ok(false);
        }
        warn!("Escape did not leave Padrões de imagem; using its back control");
        self.flow_click(&back, CLICK_WAIT).await?;
        Ok(gone(&self.poll_until(&script, GONE_WAIT, gone).await?))
    }

    /// `check_ui`: with the dialog open on its main view, reads the sub-panel (one row click, the openers'
    /// menus), maps it to `options` and leaves it. `None` when the dialog has no "Padrões de imagem" row.
    pub(in crate::flow) async fn probe_image_defaults(
        &self,
        before: usize,
    ) -> Result<Option<ImageDefaults>, FlowError> {
        let Some(main) = self.image_panel(before).await?.filter(|panel| panel.row) else {
            return Ok(None);
        };
        let caption = main.caption.clone();
        if self.open_image_defaults(before).await?.is_none() {
            warn!("the Padrões de imagem row did not open its panel");
            let output = json!({"title": null, "caption": caption, "controls": [], "groups": [], "left": true});
            return Ok(Some(ImageDefaults {
                output,
                options: Value::Null,
                html: String::new(),
            }));
        }
        let (panel, groups, html) = self.image_groups(before).await?;
        let left = self.leave_image_defaults(before).await?;
        let options = defaults::options_of(&groups, caption.as_deref()).unwrap_or(Value::Null);
        let output = json!({
            "title": panel.title, "caption": caption, "controls": panel.controls,
            "groups": groups, "left": left,
        });
        Ok(Some(ImageDefaults {
            output,
            options,
            html: html.join("\n"),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scripts_read_and_never_click() {
        let scripts = [panel_script(1), row_find(1).css, back_find(1).css];
        for script in &scripts {
            for forbidden in [".click(", "dispatchEvent", "scrollIntoView", ".focus("] {
                assert!(!script.contains(forbidden), "{forbidden} in {script}");
            }
        }
        assert!(panel_script(1).contains("button.image-defaults-row"));
        assert!(panel_script(1).contains(".slice(0, 204800)"));
        for find in [row_find(1), back_find(1)] {
            assert!(find.names.is_empty(), "css only: {}", find.name);
        }
    }

    #[test]
    fn the_sub_panel_is_told_apart_and_menu_entries_parse() {
        let panel = |row| Panel {
            row,
            caption: None,
            title: None,
            controls: vec![],
            groups: vec![],
            openers: 0,
            html: String::new(),
        };
        assert!(navigated(&Some(panel(false))));
        assert!(!navigated(&Some(panel(true))));
        assert!(!navigated(&None));
        let entry = entry_of(&json!({"text": "Nano Banana 3", "checked": "true"}));
        assert!(entry.checked && !entry.disabled);
        assert!(!entry_of(&json!({"text": "a", "checked": null})).checked);
    }
}
