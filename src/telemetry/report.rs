//! `report --since <dur>`: aggregates `calls.jsonl` (AC8). Also feeds `bridge_status`
//! (last call, 24 h counts, last known login).

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

pub const DEFAULT_SINCE: &str = "24h";

/// The fields of a `calls.jsonl` line the report reads (extra fields are ignored).
#[derive(Debug, Clone, Deserialize)]
pub struct CallRecord {
    pub ts: String,
    #[serde(default)]
    pub call_id: String,
    /// Lines written before the NanoBanana tools had no `tool`: they were `generate_image`.
    #[serde(default = "default_tool")]
    pub tool: String,
    pub outcome: String,
    #[serde(default)]
    pub error_kind: Option<String>,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub steps: BTreeMap<String, u64>,
    #[serde(default)]
    pub strategies: BTreeMap<String, String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}

impl CallRecord {
    fn at(&self) -> Option<Timestamp> {
        self.ts.parse().ok()
    }
}

fn default_tool() -> String {
    "generate_image".to_owned()
}

/// `\d+(m|h|d)`, at least 1.
pub fn parse_since(text: &str) -> Result<SignedDuration, String> {
    let bad = || format!("--since inválido: {text:?} (use <N>m, <N>h ou <N>d, ex.: 24h)");
    let unit = text.chars().last().ok_or_else(bad)?;
    let digits = &text[..text.len() - unit.len_utf8()];
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(bad());
    }
    let amount: i64 = digits.parse().map_err(|_| bad())?;
    let seconds_per = match unit {
        'm' => 60,
        'h' => 3_600,
        'd' => 86_400,
        _ => return Err(bad()),
    };
    // Ten years is already beyond any retention; the cap also keeps the arithmetic in range.
    let seconds = amount
        .checked_mul(seconds_per)
        .filter(|seconds| (1..=315_360_000).contains(seconds))
        .ok_or_else(bad)?;
    Ok(SignedDuration::from_secs(seconds))
}

/// Nearest-rank percentile of an ascending slice: `None` when empty.
pub fn nearest_rank(sorted: &[u64], percent: u32) -> Option<u64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = (u64::from(percent) * sorted.len() as u64)
        .div_ceil(100)
        .max(1);
    sorted.get(rank as usize - 1).copied()
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Percentiles {
    pub count: u64,
    pub p50_ms: Option<u64>,
    pub p95_ms: Option<u64>,
}

fn percentiles(mut values: Vec<u64>) -> Percentiles {
    values.sort_unstable();
    Percentiles {
        count: values.len() as u64,
        p50_ms: nearest_rank(&values, 50),
        p95_ms: nearest_rank(&values, 95),
    }
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct StrategyCounts {
    pub css: u64,
    pub aria: u64,
    pub key: u64,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub since: String,
    pub total: u64,
    pub ok: u64,
    pub error: u64,
    pub cancelled: u64,
    /// Lines that were not valid JSON calls (skipped, not counted in `total`).
    pub invalid_lines: u64,
    pub errors_by_kind: BTreeMap<String, u64>,
    pub duration: Percentiles,
    pub steps: BTreeMap<String, Percentiles>,
    pub strategies: BTreeMap<String, StrategyCounts>,
    pub reasoning_effort: BTreeMap<String, u64>,
}

/// Parsed lines of `calls.jsonl` and how many were skipped (a missing file is empty).
pub fn read_calls(path: &Path) -> (Vec<CallRecord>, u64) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut invalid = 0;
    let mut records = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        match serde_json::from_str::<CallRecord>(line) {
            Ok(record) if record.at().is_some() => records.push(record),
            _ => invalid += 1,
        }
    }
    (records, invalid)
}

/// Records at or after `now - since`.
pub fn within(records: &[CallRecord], now: Timestamp, since: SignedDuration) -> Vec<&CallRecord> {
    let from = now.checked_sub(since).unwrap_or(Timestamp::MIN);
    records
        .iter()
        .filter(|record| record.at().is_some_and(|at| at >= from))
        .collect()
}

pub fn build(records: &[&CallRecord], invalid_lines: u64, since_text: &str) -> Report {
    let mut report = Report {
        since: since_text.to_owned(),
        total: records.len() as u64,
        ok: 0,
        error: 0,
        cancelled: 0,
        invalid_lines,
        errors_by_kind: BTreeMap::new(),
        duration: Percentiles::default(),
        steps: BTreeMap::new(),
        strategies: BTreeMap::new(),
        reasoning_effort: BTreeMap::new(),
    };
    let mut step_values: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    for record in records {
        match record.outcome.as_str() {
            "ok" => report.ok += 1,
            "cancelled" => report.cancelled += 1,
            _ => report.error += 1,
        }
        if let Some(kind) = &record.error_kind {
            *report.errors_by_kind.entry(kind.clone()).or_default() += 1;
        }
        for (step, ms) in &record.steps {
            step_values.entry(step.clone()).or_default().push(*ms);
        }
        for (element, strategy) in &record.strategies {
            let counts = report.strategies.entry(element.clone()).or_default();
            match strategy.as_str() {
                "css" => counts.css += 1,
                "aria" => counts.aria += 1,
                "key" => counts.key += 1,
                _ => {}
            }
        }
        let effort = record.reasoning_effort.as_deref().unwrap_or("unknown");
        *report
            .reasoning_effort
            .entry(effort.to_owned())
            .or_default() += 1;
    }
    report.duration = percentiles(records.iter().map(|record| record.duration_ms).collect());
    report.steps = step_values
        .into_iter()
        .map(|(step, values)| (step, percentiles(values)))
        .collect();
    report
}

fn ms(value: Option<u64>) -> String {
    value.map_or_else(|| "-".to_owned(), |ms| format!("{ms} ms"))
}

/// Human-readable pt-BR rendering.
pub fn render_text(report: &Report) -> String {
    let mut out = vec![format!("Relatório das chamadas (últimas {})", report.since)];
    let rate = if report.total == 0 {
        "-".to_owned()
    } else {
        format!("{:.0}%", report.ok as f64 * 100.0 / report.total as f64)
    };
    out.push(format!(
        "Total: {} | ok: {} | erro: {} | cancelado: {} | taxa de sucesso: {rate}",
        report.total, report.ok, report.error, report.cancelled
    ));
    if report.invalid_lines > 0 {
        out.push(format!(
            "Linhas inválidas puladas: {}",
            report.invalid_lines
        ));
    }
    out.push(format!(
        "Duração: p50 {} | p95 {}",
        ms(report.duration.p50_ms),
        ms(report.duration.p95_ms)
    ));
    if !report.errors_by_kind.is_empty() {
        out.push("Erros por tipo:".to_owned());
        out.extend(
            report
                .errors_by_kind
                .iter()
                .map(|(kind, count)| format!("  {kind}: {count}")),
        );
    }
    if !report.steps.is_empty() {
        out.push("Passos (p50 / p95):".to_owned());
        out.extend(report.steps.iter().map(|(step, p)| {
            format!(
                "  {step}: {} / {} (n={})",
                ms(p.p50_ms),
                ms(p.p95_ms),
                p.count
            )
        }));
    }
    if !report.strategies.is_empty() {
        out.push("Estratégia vencedora por elemento (css / aria / tecla):".to_owned());
        out.extend(
            report
                .strategies
                .iter()
                .map(|(element, c)| format!("  {element}: {} / {} / {}", c.css, c.aria, c.key)),
        );
    }
    if !report.reasoning_effort.is_empty() {
        out.push("Esforço de raciocínio:".to_owned());
        out.extend(
            report
                .reasoning_effort
                .iter()
                .map(|(effort, count)| format!("  {effort}: {count}")),
        );
    }
    out.join("\n")
}

/// `report [--since <dur>] [--json]`: prints to stdout.
pub fn run_report(since: &str, json: bool) -> Result<(), String> {
    let window = parse_since(since)?;
    let dir = super::calls::state_dir()?;
    let (records, invalid) = read_calls(&dir.join("calls.jsonl"));
    let selected = within(&records, Timestamp::now(), window);
    let report = build(&selected, invalid, since);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?
        );
    } else {
        println!("{}", render_text(&report));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(ts: &str, outcome: &str, kind: Option<&str>, ms: u64) -> CallRecord {
        CallRecord {
            ts: ts.to_owned(),
            call_id: "c".to_owned(),
            tool: default_tool(),
            outcome: outcome.to_owned(),
            error_kind: kind.map(str::to_owned),
            duration_ms: ms,
            steps: BTreeMap::new(),
            strategies: BTreeMap::new(),
            reasoning_effort: None,
        }
    }

    #[test]
    fn nearest_rank_edges() {
        assert_eq!(nearest_rank(&[], 50), None);
        assert_eq!(nearest_rank(&[7], 50), Some(7));
        assert_eq!(nearest_rank(&[7], 95), Some(7));
        assert_eq!(nearest_rank(&[1, 2], 50), Some(1));
        assert_eq!(nearest_rank(&[1, 2], 95), Some(2));
        let hundred: Vec<u64> = (1..=100).collect();
        assert_eq!(nearest_rank(&hundred, 50), Some(50));
        assert_eq!(nearest_rank(&hundred, 95), Some(95));
        assert_eq!(nearest_rank(&hundred, 100), Some(100));
        assert_eq!(nearest_rank(&hundred, 0), Some(1));
    }

    #[test]
    fn since_grammar() {
        assert_eq!(parse_since("30m"), Ok(SignedDuration::from_secs(1_800)));
        assert_eq!(parse_since("24h"), Ok(SignedDuration::from_secs(86_400)));
        assert_eq!(parse_since("7d"), Ok(SignedDuration::from_secs(604_800)));
        for bad in [
            "",
            "h",
            "24",
            "0m",
            "-1h",
            "1.5h",
            "24H",
            "24 h",
            " 24h",
            "24h ",
            "1w",
            "+3h",
            "٣h",
            "99999999999999999999d",
            "9999999999d",
        ] {
            assert!(parse_since(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn aggregates_outcomes_kinds_steps_strategies_and_effort() {
        let mut a = record("2026-11-25T10:00:00Z", "ok", None, 100);
        a.steps = BTreeMap::from([("send".to_owned(), 10), ("wait".to_owned(), 80)]);
        a.strategies = BTreeMap::from([
            ("send".to_owned(), "css".to_owned()),
            ("plus".to_owned(), "aria".to_owned()),
        ]);
        a.reasoning_effort = Some("high".to_owned());
        let mut b = record("2026-11-25T10:05:00Z", "error", Some("send_ignored"), 300);
        b.steps = BTreeMap::from([("send".to_owned(), 30)]);
        b.strategies = BTreeMap::from([
            ("send".to_owned(), "aria".to_owned()),
            ("plus".to_owned(), "aria".to_owned()),
            ("composer".to_owned(), "key".to_owned()),
            ("odd".to_owned(), "other".to_owned()),
        ]);
        let c = record("2026-11-25T10:06:00Z", "cancelled", Some("cancelled"), 50);
        let report = build(&[&a, &b, &c], 2, "24h");
        assert_eq!(
            (report.total, report.ok, report.error, report.cancelled),
            (3, 1, 1, 1)
        );
        assert_eq!(report.invalid_lines, 2);
        assert_eq!(report.errors_by_kind["send_ignored"], 1);
        assert_eq!(report.errors_by_kind["cancelled"], 1);
        assert_eq!(report.duration.p50_ms, Some(100));
        assert_eq!(report.duration.p95_ms, Some(300));
        assert_eq!(report.steps["send"].p50_ms, Some(10));
        assert_eq!(report.steps["send"].p95_ms, Some(30));
        assert_eq!(report.steps["wait"].count, 1);
        assert_eq!(
            report.strategies["send"],
            StrategyCounts {
                css: 1,
                aria: 1,
                key: 0
            }
        );
        assert_eq!(
            report.strategies["plus"],
            StrategyCounts {
                css: 0,
                aria: 2,
                key: 0
            }
        );
        assert_eq!(report.strategies["composer"].key, 1);
        assert_eq!(report.strategies["odd"], StrategyCounts::default());
        assert_eq!(report.reasoning_effort["high"], 1);
        assert_eq!(report.reasoning_effort["unknown"], 2);
        let text = render_text(&report);
        assert!(text.contains("taxa de sucesso: 33%"), "{text}");
        assert!(text.contains("Linhas inválidas puladas: 2"), "{text}");
        assert!(text.contains("send_ignored: 1"), "{text}");
    }

    #[test]
    fn empty_report_renders_and_serializes() {
        let report = build(&[], 0, "24h");
        assert!(render_text(&report).contains("taxa de sucesso: -"));
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["total"], 0);
        assert!(json["duration"]["p50_ms"].is_null());
    }

    #[test]
    fn invalid_lines_are_counted_and_skipped_and_the_window_filters() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("calls.jsonl");
        let lines = [
            r#"{"ts":"2026-11-25T10:00:00Z","call_id":"a","outcome":"ok","duration_ms":5}"#,
            "not json",
            r#"{"ts":"nope","outcome":"ok"}"#,
            r#"{"outcome":"ok"}"#,
            "",
            r#"{"ts":"2026-11-20T10:00:00Z","call_id":"old","outcome":"error","error_kind":"timeout"}"#,
        ];
        std::fs::write(&path, lines.join("\n")).unwrap();
        let (records, invalid) = read_calls(&path);
        assert_eq!((records.len(), invalid), (2, 3));
        let now: Timestamp = "2026-11-25T12:00:00Z".parse().unwrap();
        let recent = within(&records, now, parse_since("24h").unwrap());
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].call_id, "a");
        assert_eq!(within(&records, now, parse_since("7d").unwrap()).len(), 2);
        let (none, skipped) = read_calls(&dir.path().join("missing.jsonl"));
        assert_eq!((none.len(), skipped), (0, 0));
    }
}
