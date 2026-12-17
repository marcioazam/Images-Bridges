//! Browser side of the "Padrões de imagem" sub-panel of the agent settings dialog, whose markup was never seen
//! on the real page (docs/2026-12-17-nanobanana-flow-agente-imagem.md): the row that opens it, its title,
//! controls, radio groups and the menus its openers open (each closed with Escape), the choice of one entry per
//! dimension (clicked only when it differs, verified after) and the way back (Escape, else its back control).
//! A group is only ever clicked when `defaults::classify` maps it to a dimension: never a confirm toggle or Mode.

use super::defaults::{self, Dim, Entry, Group, Kind};
use crate::browser::BrowserSession;
use crate::flow::{
    options::FlowOptions,
    selectors::{
        agent::{
            dialog_prelude, menu_script, opener_css, Menu, CLICK_WAIT, CONTROLS, GONE_WAIT,
            HTML_MAX, OPEN_WAIT,
        },
        Find,
    },
};
use crate::telemetry::error::{ErrorKind, FlowError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use tracing::{info, warn};

/// Menu openers read in the sub-panel (the brief's bound).
const MAX_OPENERS: usize = 6;
const VERIFY_WAIT: Duration = Duration::from_secs(4);
const CONFIRM_TEXTS: [&str; 4] = ["Sempre", "Nunca", "Always", "Never"];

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

/// The entry `text` of the `index`-th visible radio group of the panel.
fn radio_find(before: usize, dim: Dim, index: usize, text: &str) -> Find<'static> {
    css_find(
        dim.item(),
        "radio",
        format!(
            "{}\nconst g = dialog ? [...dialog.querySelectorAll('[role=radiogroup]')].filter(visible)[{index}] : null;\nreturn g ? radios(g).find((e) => short(label(e), 80) === {text}) || null : null;",
            radios_prelude(before),
            text = Value::from(text)
        ),
    )
}

/// The entry `text` of the open menu (outside the dialog), as `menu_script` names it.
fn item_find(before: usize, dim: Dim, text: &str) -> Find<'static> {
    css_find(
        dim.item(),
        "menuitemradio",
        format!(
            "{}\nreturn [...document.querySelectorAll('[role=menuitem], [role=menuitemradio], [role=menuitemcheckbox], [role=option]')].find((e) => visible(e) && !(dialog && dialog.contains(e)) && short(label(e), 80) === {text}) || null;",
            dialog_prelude(before),
            text = Value::from(text)
        ),
    )
}

fn opener_find(before: usize, dim: Dim, index: usize) -> Find<'static> {
    Find {
        name: dim.name(),
        css: opener_css(index, before),
        role: "button",
        names: &[],
        contains: false,
    }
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

impl Panel {
    /// The checked entry of the confirm toggles ("Sempre"/"Nunca"), read and never clicked.
    pub fn confirm(&self) -> Option<String> {
        self.groups
            .iter()
            .filter(|group| {
                group
                    .entries
                    .iter()
                    .any(|entry| CONFIRM_TEXTS.contains(&entry.text.as_str()))
            })
            .flat_map(|group| &group.entries)
            .find(|entry| entry.checked)
            .map(|entry| entry.text.clone())
    }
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

/// What the generation set: `None` = the sub-panel has no such control (or the model none).
#[derive(Debug, Default)]
pub(super) struct Applied {
    pub resolution: Option<&'static str>,
    pub reasoning: Option<crate::flow::options::Reasoning>,
}

/// `elemento `<dim>` não encontrado no Flow`: the sub-panel lacks a dimension the caller asked for.
fn lacking(dim: Dim, groups: &[Group]) -> FlowError {
    let offered: Vec<&str> = Dim::ORDER
        .into_iter()
        .filter(|one| groups.iter().any(|group| group.dimension == Some(*one)))
        .map(Dim::word)
        .collect();
    FlowError::new(
        ErrorKind::ElementNotFound,
        format!(
            "elemento `{}` não encontrado no Flow (Padrões de imagem não tem {}; oferece: {})",
            dim.name(),
            dim.word(),
            offered.join(", ")
        ),
    )
}

fn missing_entry(dim: Dim, wanted: &str, group: &Group) -> FlowError {
    let entries: Vec<&str> = group
        .entries
        .iter()
        .map(|entry| entry.text.as_str())
        .collect();
    FlowError::new(
        ErrorKind::ElementNotFound,
        format!(
            "elemento `{}` não encontrado no Flow ({wanted:?} não está em Padrões de imagem; oferece: {})",
            dim.item(),
            entries.join(", ")
        ),
    )
}

fn not_accepted(dim: Dim, text: &str) -> FlowError {
    FlowError::new(
        ErrorKind::Internal,
        format!(
            "o Flow não aceitou {} {text:?} em Padrões de imagem",
            dim.word()
        ),
    )
}

impl BrowserSession {
    pub(super) async fn image_panel(&self, before: usize) -> Result<Option<Panel>, String> {
        self.flow_eval(&panel_script(before)).await
    }

    /// Waits for the dialog's main view (its row on screen); the last reading, row or not.
    pub(super) async fn main_view(&self, before: usize) -> Result<Option<Panel>, FlowError> {
        let shown = |panel: &Option<Panel>| panel.as_ref().is_some_and(|panel| panel.row);
        Ok(self
            .poll_until(&panel_script(before), OPEN_WAIT, shown)
            .await?)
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

    /// In the open sub-panel: per dimension (model first; it may change the groups), the entry `options`
    /// asks for, clicked only when it is not checked. An explicit value the panel lacks fails; a default is
    /// skipped (and reported null).
    pub(super) async fn set_image_defaults(
        &self,
        before: usize,
        options: &FlowOptions,
    ) -> Result<Applied, FlowError> {
        let (_, mut groups, _) = self.image_groups(before).await?;
        let mut applied = Applied::default();
        for dim in Dim::ORDER {
            let Some(wanted) = defaults::wanted(dim, options) else {
                continue;
            };
            let Some(group) = groups.iter().find(|group| group.dimension == Some(dim)) else {
                if defaults::explicit(dim, options) {
                    return Err(lacking(dim, &groups));
                }
                info!(
                    dimension = dim.word(),
                    "Padrões de imagem has no such control: default skipped"
                );
                continue;
            };
            let entry = group
                .entries
                .iter()
                .find(|entry| !entry.disabled && defaults::matches(dim, &entry.text, options))
                .ok_or_else(|| missing_entry(dim, &wanted, group))?;
            if !entry.checked {
                let (group, text) = (group.clone(), entry.text.clone());
                self.choose_entry(before, dim, &group, &text).await?;
                if dim == Dim::Model {
                    groups = self.image_groups(before).await?.1;
                }
            }
            match dim {
                Dim::Resolution => applied.resolution = options.resolution,
                Dim::Reasoning => applied.reasoning = options.reasoning,
                _ => {}
            }
        }
        Ok(applied)
    }

    /// Clicks `text` in `group` and verifies it took: a radio must read checked; a menu, reopened, must
    /// check it when its entries carry a checked state at all (the caption check covers the rest).
    async fn choose_entry(
        &self,
        before: usize,
        dim: Dim,
        group: &Group,
        text: &str,
    ) -> Result<(), FlowError> {
        match group.kind {
            Kind::Radiogroup => {
                self.flow_click(&radio_find(before, dim, group.index, text), CLICK_WAIT)
                    .await?;
                let checked = |panel: &Option<Panel>| {
                    panel
                        .as_ref()
                        .and_then(|panel| panel.groups.get(group.index))
                        .is_some_and(|raw| raw.entries.iter().any(|e| e.checked && e.text == text))
                };
                let panel = self
                    .poll_until(&panel_script(before), VERIFY_WAIT, checked)
                    .await?;
                if !checked(&panel) {
                    return Err(not_accepted(dim, text));
                }
            }
            Kind::Menu => {
                let script = menu_script(group.index, before);
                self.flow_click(&opener_find(before, dim, group.index), CLICK_WAIT)
                    .await?;
                self.poll_until(&script, OPEN_WAIT, Menu::open).await?;
                self.flow_click(&item_find(before, dim, text), CLICK_WAIT)
                    .await?;
                let closed = |menu: &Menu| !menu.open();
                if !closed(&self.poll_until(&script, GONE_WAIT, closed).await?) {
                    self.press_escape().await?;
                    self.poll_until(&script, GONE_WAIT, closed).await?;
                }
                let (menu, _) = self.agent_menu(group.index, before).await?;
                let entries: Vec<Entry> = menu.entries.iter().map(entry_of).collect();
                if entries.iter().any(|entry| entry.checked)
                    && !entries
                        .iter()
                        .any(|entry| entry.checked && entry.text == text)
                {
                    return Err(not_accepted(dim, text));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(dim: Option<Dim>, texts: &[&str]) -> Group {
        Group {
            label: None,
            kind: Kind::Menu,
            index: 0,
            dimension: dim,
            entries: texts
                .iter()
                .map(|text| Entry {
                    text: (*text).to_owned(),
                    checked: false,
                    disabled: false,
                })
                .collect(),
        }
    }

    #[test]
    fn the_scripts_read_and_never_click() {
        let scripts = [
            panel_script(1),
            row_find(1).css,
            back_find(1).css,
            radio_find(1, Dim::Count, 2, "3").css,
            item_find(1, Dim::Model, "Nano Banana 3").css,
        ];
        for script in &scripts {
            for forbidden in [".click(", "dispatchEvent", "scrollIntoView", ".focus("] {
                assert!(!script.contains(forbidden), "{forbidden} in {script}");
            }
        }
        assert!(panel_script(1).contains("button.image-defaults-row"));
        assert!(panel_script(1).contains(".slice(0, 204800)"));
        assert!(radio_find(1, Dim::Count, 2, "3")
            .css
            .contains("filter(visible)[2]"));
        assert!(item_find(1, Dim::Model, "x")
            .css
            .contains("!(dialog && dialog.contains(e))"));
        for find in [row_find(1), back_find(1), item_find(1, Dim::Model, "x")] {
            assert!(find.names.is_empty(), "css only: {}", find.name);
        }
        assert_eq!(opener_find(1, Dim::AspectRatio, 1).name, "aspect_picker");
    }

    #[test]
    fn the_confirm_state_is_the_checked_toggle_of_its_group() {
        let raw = |texts: &[(&str, bool)]| RawGroup {
            label: None,
            entries: texts
                .iter()
                .map(|(text, checked)| Entry {
                    text: (*text).to_owned(),
                    checked: *checked,
                    disabled: false,
                })
                .collect(),
        };
        let panel = |groups| Panel {
            row: true,
            caption: None,
            title: None,
            controls: vec![],
            groups,
            openers: 0,
            html: String::new(),
        };
        let both = panel(vec![
            raw(&[("Padrão", true), ("Deep thinking", false)]),
            raw(&[("Sempre", false), ("Nunca", true)]),
        ]);
        assert_eq!(both.confirm().as_deref(), Some("Nunca"));
        assert_eq!(panel(vec![raw(&[("Padrão", true)])]).confirm(), None);
        assert!(!navigated(&Some(panel(vec![]))));
        assert!(!navigated(&None));
    }

    #[test]
    fn errors_name_the_dimension_and_what_is_offered() {
        let groups = vec![
            group(Some(Dim::Model), &["Nano Banana 3"]),
            group(Some(Dim::Count), &["1", "2"]),
            group(None, &["Sempre"]),
        ];
        let error = lacking(Dim::Resolution, &groups);
        assert_eq!(error.kind, ErrorKind::ElementNotFound);
        assert_eq!(
            error.message,
            "elemento `resolution` não encontrado no Flow (Padrões de imagem não tem resolução; oferece: modelo, quantidade)"
        );
        let error = missing_entry(Dim::AspectRatio, "21:9", &group(None, &["16:9 Widescreen"]));
        assert!(error
            .message
            .starts_with("elemento `aspect_item` não encontrado no Flow (\"21:9\""));
        assert!(error.message.ends_with("oferece: 16:9 Widescreen)"));
        let error = not_accepted(Dim::Count, "3");
        assert_eq!(error.kind, ErrorKind::Internal);
        assert_eq!(
            error.message,
            "o Flow não aceitou quantidade \"3\" em Padrões de imagem"
        );
        let entry = entry_of(&json!({"text": "Nano Banana 3", "checked": "true"}));
        assert!(entry.checked && !entry.disabled);
        assert!(!entry_of(&json!({"text": "a", "checked": null})).checked);
    }
}
