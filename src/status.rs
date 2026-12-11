//! `bridge_status`: a read-only snapshot (version, Xvfb, profile, lock, login, recent calls)
//! and, with `check_ui`, the strategy that finds each ChatGPT element on the home page (AC14).

use crate::{
    browser::{display_accepts, lock_profile, DEFAULT_SOCKET_DIR},
    config::{Config, Paths},
    telemetry::report::{read_calls, within, CallRecord},
};
use jiff::{SignedDuration, Timestamp};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};
use tokio::time::Instant;

const WINDOW: SignedDuration = SignedDuration::from_hours(24);

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct StatusArgs {
    #[schemars(
        description = "true abre o Chrome no Xvfb, carrega a home e diz que estratégia (css/aria/key) acha cada elemento, ou \"missing\"; não clica, não digita, não envia. Falha com `ocupado` se uma geração usa o perfil. Padrão false."
    )]
    pub check_ui: Option<bool>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct DisplayStatus {
    pub name: String,
    /// The display accepts connections right now.
    pub active: bool,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct LastCall {
    pub call_id: String,
    pub ts: String,
    pub outcome: String,
    pub error_kind: Option<String>,
}

#[derive(Debug, Default, Serialize, schemars::JsonSchema)]
pub struct Counts {
    pub total: u64,
    pub ok: u64,
    pub error: u64,
    pub cancelled: u64,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct StatusOutput {
    pub version: String,
    pub display: DisplayStatus,
    pub profile_exists: bool,
    /// "free" | "busy": whether a generation holds the profile lock.
    pub lock: String,
    /// "ok" | "login_required" | "unknown", from the latest call that tells.
    pub login: String,
    pub last_call: Option<LastCall>,
    pub calls_24h: Counts,
    /// Element → "css" | "aria" | "key" | "missing"; null unless `check_ui` ran.
    pub ui: Option<BTreeMap<String, String>>,
}

/// Newest call that says something about the login: `ok` or `login_required`.
fn login_state(records: &[CallRecord]) -> &'static str {
    records
        .iter()
        .rev()
        .find_map(|record| {
            if record.outcome == "ok" {
                Some("ok")
            } else if record.error_kind.as_deref() == Some("login_required") {
                Some("login_required")
            } else {
                None
            }
        })
        .unwrap_or("unknown")
}

fn counts(recent: &[&CallRecord]) -> Counts {
    let mut counts = Counts {
        total: recent.len() as u64,
        ..Counts::default()
    };
    for record in recent {
        match record.outcome.as_str() {
            "ok" => counts.ok += 1,
            "cancelled" => counts.cancelled += 1,
            _ => counts.error += 1,
        }
    }
    counts
}

/// Everything except `ui`, from the calls of `tool` only; never starts Chrome or Xvfb and
/// creates nothing. `paths` names the provider's profile and lock.
pub async fn snapshot(
    config: &Config,
    paths: &Paths,
    state_dir: Option<&Path>,
    now: Timestamp,
    tool: &str,
) -> StatusOutput {
    let (mut records, _) =
        state_dir.map_or((Vec::new(), 0), |dir| read_calls(&dir.join("calls.jsonl")));
    records.retain(|record| record.tool == tool);
    // A missing lock file means nothing ever held it; otherwise probe without waiting.
    let free = !paths.lock_file.exists() || lock_profile(paths, Instant::now()).await.is_ok();
    StatusOutput {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        display: DisplayStatus {
            name: config.display.clone(),
            active: display_accepts(&config.display, Path::new(DEFAULT_SOCKET_DIR)),
        },
        profile_exists: paths.chrome_profile.is_dir(),
        lock: if free { "free" } else { "busy" }.to_owned(),
        login: login_state(&records).to_owned(),
        last_call: records.last().map(|record| LastCall {
            call_id: record.call_id.clone(),
            ts: record.ts.clone(),
            outcome: record.outcome.clone(),
            error_kind: record.error_kind.clone(),
        }),
        calls_24h: counts(&within(&records, now, WINDOW)),
        ui: None,
    }
}

/// `strategy` of each `map::locate_all` entry, or "missing".
pub fn ui_summary(elements: &serde_json::Map<String, Value>) -> BTreeMap<String, String> {
    elements
        .iter()
        .map(|(name, entry)| {
            let strategy = entry["strategy"].as_str().unwrap_or("missing");
            (name.clone(), strategy.to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn record(outcome: &str, kind: Option<&str>) -> CallRecord {
        serde_json::from_value(json!({
            "ts": "2026-11-25T10:00:00Z", "call_id": "c", "outcome": outcome, "error_kind": kind
        }))
        .unwrap()
    }

    #[test]
    fn login_comes_from_the_newest_telling_call() {
        assert_eq!(login_state(&[]), "unknown");
        assert_eq!(login_state(&[record("error", Some("timeout"))]), "unknown");
        assert_eq!(login_state(&[record("ok", None)]), "ok");
        assert_eq!(
            login_state(&[record("ok", None), record("error", Some("login_required"))]),
            "login_required"
        );
        assert_eq!(
            login_state(&[
                record("error", Some("login_required")),
                record("ok", None),
                record("error", Some("timeout")),
            ]),
            "ok"
        );
    }

    #[test]
    fn counts_split_outcomes() {
        let all = [
            record("ok", None),
            record("error", Some("x")),
            record("cancelled", Some("cancelled")),
        ];
        let refs: Vec<&CallRecord> = all.iter().collect();
        let c = counts(&refs);
        assert_eq!((c.total, c.ok, c.error, c.cancelled), (3, 1, 1, 1));
    }

    #[test]
    fn ui_summary_names_the_winning_strategy_or_missing() {
        let mut elements = serde_json::Map::new();
        elements.insert("send".into(), json!({"found": true, "strategy": "aria"}));
        elements.insert("stop".into(), json!({"found": false, "strategy": null}));
        let summary = ui_summary(&elements);
        assert_eq!(summary["send"], "aria");
        assert_eq!(summary["stop"], "missing");
    }

    #[tokio::test]
    async fn snapshot_reads_state_without_creating_anything() {
        let home = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let paths = Paths::from_home(&home.path().join("home"));
        let config = Config::from_env().unwrap();
        let now: Timestamp = "2026-11-25T12:00:00Z".parse().unwrap();
        std::fs::write(
            state.path().join("calls.jsonl"),
            r#"{"ts":"2026-11-25T10:00:00Z","call_id":"a","outcome":"ok"}
{"ts":"2026-11-25T11:00:00Z","call_id":"b","outcome":"error","error_kind":"timeout"}
{"ts":"2026-11-01T11:00:00Z","call_id":"old","outcome":"error"}
{"ts":"2026-11-25T11:30:00Z","call_id":"nb","tool":"generate_image_nanobanana","outcome":"error","error_kind":"login_required"}
"#,
        )
        .unwrap();
        let status = snapshot(&config, &paths, Some(state.path()), now, "generate_image").await;
        assert_eq!(status.version, env!("CARGO_PKG_VERSION"));
        assert!(!status.profile_exists);
        assert_eq!(status.lock, "free");
        assert_eq!(status.login, "ok");
        assert_eq!(status.last_call.as_ref().unwrap().call_id, "old");
        assert_eq!((status.calls_24h.total, status.calls_24h.ok), (2, 1));
        assert!(status.ui.is_none());
        assert!(!paths.home.exists(), "a status snapshot creates nothing");
        let flow = snapshot(
            &config,
            &paths.flow(),
            Some(state.path()),
            now,
            "generate_image_nanobanana",
        )
        .await;
        assert_eq!(
            flow.login, "login_required",
            "each provider has its own login"
        );
        assert_eq!(flow.last_call.as_ref().unwrap().call_id, "nb");
        assert_eq!(flow.calls_24h.total, 1);
    }
}
