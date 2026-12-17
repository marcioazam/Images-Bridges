//! The agent conversation after a send (never seen on the real page: read generically from
//! `flow-agent-conversation` or `[role=log]`): whether it asks for a confirmation (a visible "Gerar",
//! "Generate", "Confirmar", "Confirm" or "Continuar" button inside it, never clicked), its last messages and the
//! transcript saved as `agent_transcript.txt` in the call's artifacts dir (URLs removed, 0600, ≤200 KB).

use super::Setup;
use crate::browser::BrowserSession;
use crate::flow::options::Reasoning;
use crate::telemetry::artifacts;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::timeout;
use tracing::warn;

pub(in crate::flow) const CONFIRM_ASKED: &str =
    "o agente do Flow pediu confirmação antes de gerar; o bridge não confirma";
const TRANSCRIPT: &str = "agent_transcript.txt";
const MESSAGES: usize = 10;
const MESSAGE_CHARS: usize = 500;
const TRANSCRIPT_CHARS: usize = 200 * 1024;
/// Reading after the call: its own budget, outside the generation deadline (like the artifacts).
const READ_BUDGET: Duration = Duration::from_secs(5);

/// `with_text`: also the transcript and the messages (the poll after the send reads only `confirm`).
fn conversation_script(with_text: bool) -> String {
    format!(
        r"const box = [...document.querySelectorAll('flow-agent-conversation, [role=log]')].filter(visible).pop() || null;
if (!box) return {{ confirm: false, text: '', messages: [] }};
const confirm = [...box.querySelectorAll('button, [role=button]')].some((b) => visible(b) && /^(gerar|generate|confirmar|confirm|continuar)$/i.test(text(b)));
if (!{with_text}) return {{ confirm, text: '', messages: [] }};
const clean = (t) => (t || '').replace(/\bhttps?:\/\/\S+/gi, '');
const sel = '[data-message-author-role], .agent-message';
const items = [...box.querySelectorAll(sel)].filter((e) => visible(e) && !e.parentElement.closest(sel));
const role = (e) => {{ const r = (e.getAttribute('data-message-author-role') || e.className || '').toString().toLowerCase(); return /user/.test(r) ? 'user' : /agent|assistant|model|response/.test(r) ? 'agent' : null; }};
return {{ confirm, text: clean(box.innerText).split('\n').map(norm).filter(Boolean).join('\n').slice(0, {TRANSCRIPT_CHARS}), messages: items.slice(-{MESSAGES}).map((e) => ({{ role: role(e), text: norm(clean(text(e))).slice(0, {MESSAGE_CHARS}) }})) }};"
    )
}

#[derive(Debug, Default, Deserialize)]
struct Conversation {
    confirm: bool,
    text: String,
    messages: Vec<Value>,
}

/// The agent side of a generate result: what the defaults set (null = not offered) and the `agent` output.
#[derive(Debug)]
pub struct AgentReport {
    pub resolution: Option<&'static str>,
    pub reasoning: Option<Reasoning>,
    pub transcript: Option<PathBuf>,
    pub output: Value,
}

impl AgentReport {
    /// The artifacts dir holding the transcript.
    pub fn artifacts_dir(&self) -> Option<PathBuf> {
        self.transcript
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    }
}

impl BrowserSession {
    /// The conversation shows a confirmation request (read only).
    pub(in crate::flow) async fn agent_asks_confirmation(&self) -> Result<bool, String> {
        let read: Conversation = self.flow_eval(&conversation_script(false)).await?;
        Ok(read.confirm)
    }

    /// After a call that reached the send: the transcript (when the call has an artifacts dir and the
    /// conversation shows text) and the `agent` output. Never fails the call.
    pub(in crate::flow) async fn agent_report(
        &self,
        setup: Setup,
        artifacts: Option<(&str, &Path)>,
    ) -> AgentReport {
        let read = timeout(
            READ_BUDGET,
            self.flow_eval::<Conversation>(&conversation_script(true)),
        )
        .await;
        let conversation = match read {
            Ok(Ok(conversation)) => conversation,
            Ok(Err(error)) => {
                warn!(%error, "could not read the agent conversation");
                Conversation::default()
            }
            Err(_) => {
                warn!("reading the agent conversation exceeded its budget");
                Conversation::default()
            }
        };
        let transcript = artifacts.and_then(|(call_id, state_dir)| {
            artifacts::save_call_text(state_dir, call_id, TRANSCRIPT, &conversation.text)
        });
        AgentReport {
            resolution: setup.applied.resolution,
            reasoning: setup.applied.reasoning,
            output: json!({
                "mode": setup.mode, "confirm": setup.confirm, "command": super::command::COMMAND,
                "transcript": transcript.as_ref().map(|path| path.display().to_string()),
                "messages": conversation.messages,
            }),
            transcript,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_conversation_is_read_and_never_clicked() {
        let full = conversation_script(true);
        let light = conversation_script(false);
        for script in [&full, &light] {
            for forbidden in [".click(", "dispatchEvent", ".focus("] {
                assert!(!script.contains(forbidden), "{forbidden}");
            }
            assert!(script.contains("/^(gerar|generate|confirmar|confirm|continuar)$/i"));
        }
        assert!(light.contains("if (!false) return"));
        assert!(full.contains("items.slice(-10)") && full.contains(".slice(0, 500)"));
        assert!(full.contains(".slice(0, 204800)"));
        assert!(full.contains(r"replace(/\bhttps?:\/\/\S+/gi, '')"));
    }

    #[test]
    fn the_report_points_at_the_transcript_dir() {
        let report = |transcript: Option<&str>| AgentReport {
            resolution: None,
            reasoning: None,
            transcript: transcript.map(PathBuf::from),
            output: Value::Null,
        };
        assert_eq!(
            report(Some("/s/artifacts/id/agent_transcript.txt")).artifacts_dir(),
            Some(PathBuf::from("/s/artifacts/id"))
        );
        assert_eq!(report(None).artifacts_dir(), None);
        assert!(CONFIRM_ASKED.starts_with("o agente do Flow pediu confirmação"));
    }
}
