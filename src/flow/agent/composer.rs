//! The agent prompt box as the place a chosen command shows and as evidence (docs/2026-12-17-nanobanana-flow-agente-imagem.md,
//! stage 2b). One detection serves the generation and the `check_ui` probe: the command took when the `/` listbox is gone
//! and `/image` shows as a chip, as the editor's leading text, or as a new element of the prompt box (outside the
//! editor and any listbox or overlay, absent from a signature snapshot taken just before the click) whose own text,
//! aria-label or `mat-icon` ligature says `/image`, "image" or "imagem". The scripts only read: nothing is written into
//! Flow's DOM. On a failure before the send the box's state goes into the message and its HTML into composer.html.

use super::command::COMMAND;
use crate::browser::BrowserSession;
use crate::flow::selectors::{agent::HTML_MAX, Find, Target, COMPOSER_CSS};
use crate::telemetry::{artifacts, error::FlowError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use tracing::warn;

/// The call artifact with the prompt box read before any Escape or clear.
pub(super) const COMPOSER_HTML: &str = "composer.html";
/// Elements of the box outside the editor listed in a failure message and in each probe read.
const OUTSIDE_MAX: usize = 10;

/// `editor`, `box` (the agent's prompt box, else the base one), `list` (the `/` listbox), `outside` (visible elements of
/// the box outside the editor and outside any listbox or overlay inside it), their signatures and the word test.
fn prelude() -> String {
    format!(
        r"const editor = firstVisible({composer});
const box = editor ? (editor.closest('flow-creative-agent-prompt-box') || editor.closest('flow-base-prompt-box') || editor.closest('flow-prompt-box') || editor.parentElement) : null;
const list = [...document.querySelectorAll('.direct-command-options[role=listbox]')].find(visible) || null;
const command = (o) => norm((o.querySelector('.direct-command-option-command') || {{}}).textContent);
const clean = (t) => norm(t).replace(/\bhttps?:\/\/\S+/gi, '').trim();
const own = (e) => clean([...e.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent).join(' '));
const aria = (e) => clean(e.getAttribute('aria-label'));
const ligature = (e) => e.matches('mat-icon') ? own(e) : norm(e.querySelector(':scope > mat-icon')?.textContent);
const layered = (e) => {{ const o = e.closest('[role=listbox], [role=menu], [role=dialog], .cdk-overlay-pane'); return !!o && o !== box && box.contains(o); }};
const outside = box ? [...box.querySelectorAll('*')].filter((e) => !editor.contains(e) && !layered(e) && visible(e)) : [];
const sig = (e) => [e.tagName.toLowerCase(), (e.getAttribute('class') || '').slice(0, 40), own(e).slice(0, 40), aria(e).slice(0, 40)].join('|');
const word = /(^|[^\p{{L}}\p{{N}}_])(image|imagem)(?=$|[^\p{{L}}\p{{N}}_])/iu;
const imagey = (e) => [own(e), aria(e), ligature(e)].some((t) => word.test(t));
const chips = box ? [...box.querySelectorAll('*')].filter((e) => e !== editor && visible(e) && !e.closest('[role=listbox]') && norm(e.textContent) === {command}) : [];",
        composer = Value::from(COMPOSER_CSS),
        command = Value::from(COMMAND)
    )
}

/// `fresh`: the elements of `outside` beyond the snapshot `before` (a multiset of signatures; none without one).
fn fresh(before: Option<&[String]>) -> String {
    match before {
        None => "const fresh = [];".to_owned(),
        Some(before) => format!(
            "const left = new Map();\nfor (const s of {}) left.set(s, (left.get(s) || 0) + 1);\nconst fresh = outside.filter((e) => {{ const s = sig(e), n = left.get(s) || 0; if (n) left.set(s, n - 1); return !n; }});",
            Value::from(before)
        ),
    }
}

/// The signatures of `outside`, taken just before the click on `/image`.
pub(super) fn snapshot_script() -> String {
    format!("{}\nreturn outside.map(sig);", prelude())
}

const DETECT: &str = "open: !!list, commands: list ? [...list.querySelectorAll('[role=option]')].filter(visible).map(command) : [], chip: chips.length > 0, lead: !!editor && (norm(editor.innerText) + ' ').startsWith(COMMAND + ' '), new_item: fresh.some(imagey)";

fn detect_fields() -> String {
    DETECT.replace("COMMAND", &Value::from(COMMAND).to_string())
}

/// The listbox and its commands, and where `/image` shows (`Commands`); `before` = the snapshot.
pub(super) fn detect_script(before: Option<&[String]>) -> String {
    format!(
        "{}\n{}\nreturn {{ {} }};",
        prelude(),
        fresh(before),
        detect_fields()
    )
}

/// `detect_script` plus everything a probe read or a failure message needs (`State`); null without a prompt box.
pub(super) fn state_script(before: Option<&[String]>) -> String {
    format!(
        r#"{prelude}
{fresh}
if (!box) return null;
const item = (e) => ({{ tag: e.tagName.toLowerCase(), class: (e.getAttribute('class') || '').slice(0, 40), text: own(e).slice(0, 40), aria_label: aria(e).slice(0, 40) }});
const send = {send};
const redact = (html) => html.replace(/\bhttps?:\/\/[^\s"'<>]+/gi, '');
return {{ {detect},
  editor_text: editor ? clean(editor.innerText).slice(0, 80) : '',
  editor_html: editor ? redact(editor.innerHTML).slice(0, 2048) : '',
  leading: [...box.querySelectorAll('.leading-items')].map((e) => clean(e.textContent)).filter(Boolean).join(' | ').slice(0, 80),
  placeholder: clean(box.querySelector('.prosemirror-placeholder')?.textContent).slice(0, 120),
  outside: outside.filter((e) => own(e) || aria(e)).slice(0, {OUTSIDE_MAX}).map(item),
  send_disabled: send ? !!(send.disabled || send.getAttribute('aria-disabled') === 'true') : null,
  images: [...box.querySelectorAll('*')].filter((e) => /image|imagem/i.test(own(e) + ' ' + aria(e))).slice(0, 20).map((e) => ({{ ...item(e), visible: visible(e) }})),
  html: redact(box.outerHTML).slice(0, {HTML_MAX}) }};"#,
        prelude = prelude(),
        fresh = fresh(before),
        send = Target::Send.find().css,
        detect = detect_fields()
    )
}

/// The remove control of a command chip or pill that is still there: a button inside it whose label, text or icon
/// says remove/close (never any other button of the box).
pub(super) fn remove_find(before: &[String]) -> Find<'static> {
    Find {
        name: "image_command_remove",
        css: format!(
            r"(() => {{ {}
{}
const removes = (b) => /remov|apagar|excluir|limpar|fechar|close|cancel|clear|delete/i.test([aria(b), own(b), ligature(b), norm(b.querySelector('mat-icon')?.textContent)].join(' '));
for (const owner of [...fresh.filter(imagey), ...chips]) {{ const b = [...owner.querySelectorAll('button, [role=button]')].find((b) => visible(b) && removes(b)); if (b) return b; }}
return null; }})()",
            prelude(),
            fresh(Some(before))
        ),
        role: "button",
        names: &[],
        contains: false,
    }
}

/// Where `/image` shows after the click: the listbox, its commands, a chip, the leading text or a new element.
#[derive(Debug, Deserialize)]
pub(super) struct Commands {
    pub open: bool,
    pub commands: Vec<String>,
    pub chip: bool,
    pub lead: bool,
    pub new_item: bool,
}

impl Commands {
    /// The command took: the listbox is gone and `/image` shows somewhere.
    pub fn took(&self) -> bool {
        !self.open && self.shows()
    }

    /// `/image` shows as a chip, the leading text or a new element.
    pub fn shows(&self) -> bool {
        self.chip || self.lead || self.new_item
    }
}

/// One element of the box (each string at most 40 characters).
#[derive(Debug, Deserialize, Serialize)]
pub(super) struct Item {
    tag: String,
    class: String,
    text: String,
    aria_label: String,
}

impl Item {
    /// `tag.class "text" [aria-label]`, empty parts left out.
    fn brief(&self) -> String {
        let mut out = self.tag.clone();
        for class in self.class.split_whitespace() {
            out.push('.');
            out.push_str(class);
        }
        if !self.text.is_empty() {
            out.push_str(&format!(" {:?}", self.text));
        }
        if !self.aria_label.is_empty() {
            out.push_str(&format!(" [{}]", self.aria_label));
        }
        out
    }
}

/// What the prompt box shows (`state_script`).
#[derive(Debug, Deserialize)]
pub(super) struct State {
    #[serde(flatten)]
    pub commands: Commands,
    pub editor_text: String,
    pub editor_html: String,
    pub leading: String,
    pub placeholder: String,
    pub outside: Vec<Item>,
    pub send_disabled: Option<bool>,
    pub images: Vec<Value>,
    pub html: String,
}

impl State {
    /// The compact state a failure message carries.
    pub fn summary(&self) -> String {
        let outside: Vec<String> = self.outside.iter().map(Item::brief).collect();
        format!(
            "estado: lista aberta {}; editor {:?}; leading-items {:?}; fora do editor: {}",
            if self.commands.open { "sim" } else { "não" },
            self.editor_text,
            self.leading,
            if outside.is_empty() {
                "nada".to_owned()
            } else {
                outside.join(", ")
            }
        )
    }

    /// Nothing of the command is left: an empty editor, no chip, leading text or new element, and a disabled send.
    pub fn cleared(&self) -> bool {
        self.editor_text.is_empty() && !self.commands.shows() && self.send_disabled == Some(true)
    }
}

/// `message` with `state` appended to its parenthesized detail (or in new parentheses), before "; nada foi enviado".
pub(super) fn with_state(message: &str, state: &str) -> String {
    const TAIL: &str = "; nada foi enviado";
    let (head, tail) = message
        .strip_suffix(TAIL)
        .map_or((message, ""), |head| (head, TAIL));
    match head.strip_suffix(')') {
        Some(inner) => format!("{inner}; {state}){tail}"),
        None => format!("{head} ({state}){tail}"),
    }
}

impl BrowserSession {
    /// Before any Escape or clear: the prompt box's compact state appended to `error` and its HTML saved as
    /// composer.html in the call's artifacts dir (URLs removed, 0600, ≤ 200 KB). Best effort: a failed read leaves the
    /// error as it was. Kind and prefix never change.
    pub(super) async fn with_evidence(
        &self,
        mut error: FlowError,
        artifacts: Option<(&str, &Path)>,
    ) -> FlowError {
        match self.flow_eval::<Option<State>>(&state_script(None)).await {
            Ok(Some(state)) => {
                error.message = with_state(&error.message, &state.summary());
                let saved = artifacts.and_then(|(call_id, dir)| {
                    artifacts::save_call_text(dir, call_id, COMPOSER_HTML, &state.html)
                });
                if let Some(dir) = saved.as_deref().and_then(Path::parent) {
                    error.artifact = error.artifact.take().or_else(|| Some(dir.to_path_buf()));
                }
            }
            Ok(None) => warn!("no agent prompt box to read for the evidence"),
            Err(read) => warn!(%read, "could not read the agent prompt box for the evidence"),
        }
        error
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(open: bool, chip: bool, lead: bool, new_item: bool) -> Commands {
        Commands {
            open,
            commands: vec![],
            chip,
            lead,
            new_item,
        }
    }

    #[test]
    fn the_command_took_when_the_listbox_went_and_it_shows() {
        assert!(commands(false, true, false, false).took());
        assert!(commands(false, false, true, false).took());
        assert!(commands(false, false, false, true).took(), "a new item");
        assert!(
            !commands(true, true, true, true).took(),
            "the listbox stayed"
        );
        assert!(
            !commands(false, false, false, false).took(),
            "nothing shows"
        );
    }

    #[test]
    fn the_scripts_only_read_and_compare_a_snapshot() {
        let before = vec!["span|a|b|".to_owned()];
        let scripts = [
            snapshot_script(),
            detect_script(None),
            detect_script(Some(&before)),
            state_script(Some(&before)),
            remove_find(&before).css,
        ];
        for script in &scripts {
            for forbidden in [
                ".click(",
                "dispatchEvent",
                "setAttribute",
                "Enter",
                ".focus(",
            ] {
                assert!(!script.contains(forbidden), "{forbidden} in {script}");
            }
            assert!(script.contains("editor.closest('flow-creative-agent-prompt-box') || editor.closest('flow-base-prompt-box')"));
        }
        assert!(detect_script(None).contains("const fresh = [];"));
        assert!(detect_script(Some(&before)).contains(r#"for (const s of ["span|a|b|"])"#));
        assert!(detect_script(None).contains(r#"startsWith("/image" + ' ')"#));
        let state = state_script(None);
        for part in [
            "if (!box) return null;",
            ".slice(0, 2048)",
            ".slice(0, 204800)",
            "Iniciar geração",
            ".leading-items",
            ".prosemirror-placeholder",
        ] {
            assert!(state.contains(part), "{part}");
        }
        let remove = remove_find(&before);
        assert_eq!(
            (remove.name, remove.role),
            ("image_command_remove", "button")
        );
        assert!(remove.names.is_empty(), "css only");
    }

    fn state(open: bool, editor: &str, outside: Vec<Item>) -> State {
        State {
            commands: commands(open, false, false, false),
            editor_text: editor.to_owned(),
            editor_html: String::new(),
            leading: String::new(),
            placeholder: String::new(),
            outside,
            send_disabled: Some(true),
            images: vec![],
            html: String::new(),
        }
    }

    #[test]
    fn the_summary_is_compact_and_cleared_needs_everything_gone() {
        let item = |tag: &str, class: &str, text: &str, aria: &str| Item {
            tag: tag.into(),
            class: class.into(),
            text: text.into(),
            aria_label: aria.into(),
        };
        let open = state(
            true,
            "/",
            vec![
                item("span", "leading-items pill", "Imagem", ""),
                item("button", "", "", "Iniciar geração"),
            ],
        );
        assert_eq!(
            open.summary(),
            "estado: lista aberta sim; editor \"/\"; leading-items \"\"; fora do editor: span.leading-items.pill \"Imagem\", button [Iniciar geração]"
        );
        assert!(!open.cleared(), "text left");
        let empty = state(false, "", vec![]);
        assert!(empty.summary().ends_with("fora do editor: nada"));
        assert!(empty.summary().contains("lista aberta não"));
        assert!(empty.cleared());
        let mut chip = state(false, "", vec![]);
        chip.commands.new_item = true;
        assert!(!chip.cleared(), "a pill left");
        let mut enabled = state(false, "", vec![]);
        enabled.send_disabled = Some(false);
        assert!(!enabled.cleared(), "send enabled");
    }

    #[test]
    fn the_state_goes_into_the_detail_and_keeps_the_prefix() {
        assert_eq!(
            with_state(
                "elemento `image_command` não encontrado no Flow (o comando /image não ficou no compositor); nada foi enviado",
                "estado: x"
            ),
            "elemento `image_command` não encontrado no Flow (o comando /image não ficou no compositor; estado: x); nada foi enviado"
        );
        assert_eq!(
            with_state(
                "o texto no composer do Flow não confere com o prompt digitado; nada foi enviado",
                "estado: x"
            ),
            "o texto no composer do Flow não confere com o prompt digitado (estado: x); nada foi enviado"
        );
        assert_eq!(with_state("falhou", "estado: x"), "falhou (estado: x)");
    }
}
