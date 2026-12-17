//! `calls.jsonl`: one JSON summary line per tool call (AC5).

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::OpenOptions,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

const PROMPT_HEAD_CHARS: usize = 80;

#[derive(Debug, Serialize)]
pub struct CallSummary {
    /// RFC 3339, UTC.
    pub ts: String,
    pub call_id: String,
    pub trace_id: Option<String>,
    pub tool: String,
    /// "ok" | "error" | "cancelled"
    pub outcome: String,
    pub error_kind: Option<String>,
    pub duration_ms: u64,
    pub steps: BTreeMap<String, u64>,
    pub strategies: BTreeMap<String, String>,
    pub reasoning_effort: Option<String>,
    pub prompt_sha256: String,
    pub prompt_len: usize,
    pub prompt_head: String,
    pub images: u32,
    /// pt-BR: what was delivered differs from the request (NanoBanana: count, ratio); absent when none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

pub fn new_call_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// (sha256 hex, length in chars, first 80 chars). Never stores the full prompt (A3).
pub fn prompt_digest(prompt: &str) -> (String, usize, String) {
    let hash = Sha256::digest(prompt.as_bytes());
    let hex = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    (
        hex,
        prompt.chars().count(),
        prompt.chars().take(PROMPT_HEAD_CHARS).collect(),
    )
}

/// `$XDG_STATE_HOME/azam-images-bridge`, else `~/.local/state/azam-images-bridge`.
pub fn state_dir() -> Result<PathBuf, String> {
    state_dir_from(|key| std::env::var(key).ok())
}

pub fn state_dir_from(env: impl Fn(&str) -> Option<String>) -> Result<PathBuf, String> {
    let base = match env("XDG_STATE_HOME").filter(|value| value.starts_with('/')) {
        Some(xdg) => PathBuf::from(xdg),
        None => PathBuf::from(
            env("HOME")
                .filter(|home| !home.is_empty())
                .ok_or("HOME is not set")?,
        )
        .join(".local/state"),
    };
    Ok(base.join("azam-images-bridge"))
}

/// Appends one line with a single `write` on an `O_APPEND` fd (atomic for lines
/// below PIPE_BUF-like sizes on local filesystems; readers never see torn lines
/// from concurrent bridge processes in practice). File mode 0600.
pub fn append_call(state_dir: &Path, summary: &CallSummary) -> Result<(), String> {
    let mut line = serde_json::to_vec(summary).map_err(|error| error.to_string())?;
    line.push(b'\n');
    let path = state_dir.join("calls.jsonl");
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut file| file.write_all(&line))
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn sample(id: &str) -> CallSummary {
        CallSummary {
            ts: "2026-11-25T00:00:00Z".into(),
            call_id: id.into(),
            trace_id: None,
            tool: "generate_image".into(),
            outcome: "ok".into(),
            error_kind: None,
            duration_ms: 5,
            steps: BTreeMap::from([("send".to_owned(), 3)]),
            strategies: BTreeMap::new(),
            reasoning_effort: Some("high".into()),
            prompt_sha256: "x".into(),
            prompt_len: 1,
            prompt_head: "x".into(),
            images: 1,
            warnings: vec![],
        }
    }

    #[test]
    fn digest_known_value_and_multibyte_head() {
        let (sha, len, head) = prompt_digest("abc");
        assert_eq!(
            sha,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!((len, head.as_str()), (3, "abc"));
        let long = "é".repeat(100);
        let (_, len, head) = prompt_digest(&long);
        assert_eq!(len, 100);
        assert_eq!(head.chars().count(), 80);
    }

    #[test]
    fn append_writes_valid_lines_with_0600() {
        let dir = tempfile::tempdir().unwrap();
        append_call(dir.path(), &sample(&new_call_id())).unwrap();
        append_call(dir.path(), &sample("b")).unwrap();
        let path = dir.path().join("calls.jsonl");
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        for line in lines {
            let value: serde_json::Value = serde_json::from_str(line).unwrap();
            assert_eq!(value["tool"], "generate_image");
            assert_eq!(value["steps"]["send"], 3);
        }
        assert_eq!(
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn call_id_is_uuid_v7() {
        let id = uuid::Uuid::parse_str(&new_call_id()).unwrap();
        assert_eq!(id.get_version_num(), 7);
    }

    #[test]
    fn state_dir_resolution() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |key: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| (*v).to_owned())
            }
        };
        assert_eq!(
            state_dir_from(env(&[("XDG_STATE_HOME", "/x/state"), ("HOME", "/h")])).unwrap(),
            PathBuf::from("/x/state/azam-images-bridge")
        );
        assert_eq!(
            state_dir_from(env(&[("XDG_STATE_HOME", "rel"), ("HOME", "/h")])).unwrap(),
            PathBuf::from("/h/.local/state/azam-images-bridge")
        );
        assert!(state_dir_from(env(&[])).is_err());
    }
}
