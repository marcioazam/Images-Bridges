//! Per-call tracing: root span (AC7), per-step spans and durations (AC5) and the
//! `calls.jsonl` summary guard.

use super::{
    calls::{append_call, prompt_digest, CallSummary},
    error::{ErrorKind, FlowError},
    private_dir,
};
use std::{
    collections::BTreeMap,
    future::Future,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Instant,
};
use tracing::{info, info_span, warn, Instrument, Span};

/// Milliseconds per `step`, accumulated (a step may run more than once).
#[derive(Clone, Default, Debug)]
pub struct StepRecorder(
    Arc<Mutex<BTreeMap<String, u64>>>,
    /// Element → strategy (`css`, `aria`, `key`) that found it in this call.
    Arc<Mutex<BTreeMap<String, String>>>,
    /// `reasoning_effort` of the call (`high` | `unavailable`), set by the `reasoning` step.
    Arc<Mutex<Option<String>>>,
);

/// Records the elapsed time on drop, so a step cut short by a deadline or a cancel is timed.
struct StepTimer<'a> {
    recorder: &'a StepRecorder,
    step: &'static str,
    started: Instant,
}

impl Drop for StepTimer<'_> {
    fn drop(&mut self) {
        self.recorder.add(self.step, elapsed_ms(self.started));
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

impl StepRecorder {
    pub fn add(&self, step: &str, ms: u64) {
        if let Ok(mut steps) = self.0.lock() {
            *steps.entry(step.to_owned()).or_default() += ms;
        }
    }

    pub fn snapshot(&self) -> BTreeMap<String, u64> {
        self.0.lock().map(|steps| steps.clone()).unwrap_or_default()
    }

    /// Stores the strategy that found `element`; true when it differs from the last one.
    pub fn set_strategy(&self, element: &str, strategy: &str) -> bool {
        self.1.lock().is_ok_and(|mut map| {
            map.insert(element.to_owned(), strategy.to_owned())
                .as_deref()
                != Some(strategy)
        })
    }

    pub fn set_reasoning(&self, effort: &str) {
        if let Ok(mut slot) = self.2.lock() {
            *slot = Some(effort.to_owned());
        }
    }

    pub fn reasoning(&self) -> Option<String> {
        self.2.lock().ok().and_then(|slot| slot.clone())
    }

    pub fn strategies(&self) -> BTreeMap<String, String> {
        self.1.lock().map(|map| map.clone()).unwrap_or_default()
    }

    /// Runs `work` inside `info_span!("step", step)` and logs one JSON line when it ends.
    pub async fn run<T, E, F>(&self, step: &'static str, work: F) -> Result<T, FlowError>
    where
        E: Into<FlowError>,
        F: Future<Output = Result<T, E>>,
    {
        let started = Instant::now();
        let timer = StepTimer {
            recorder: self,
            step,
            started,
        };
        let result = work
            .instrument(info_span!("step", step))
            .await
            .map_err(Into::into);
        drop(timer);
        log_step(step, started, &result);
        result
    }

    /// Synchronous variant for steps without awaits; logs the same JSON line as `run`.
    pub fn time<T, E: Into<FlowError>>(
        &self,
        step: &'static str,
        work: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, FlowError> {
        let started = Instant::now();
        let timer = StepTimer {
            recorder: self,
            step,
            started,
        };
        let result = {
            let _span = info_span!("step", step).entered();
            work().map_err(Into::into)
        };
        drop(timer);
        log_step(step, started, &result);
        result
    }
}

/// One JSON line per step (AC5): outcome and, on failure, `error.kind`.
fn log_step<T>(step: &'static str, started: Instant, result: &Result<T, FlowError>) {
    let duration_ms = elapsed_ms(started);
    match result {
        Ok(_) => info!(step, duration_ms, outcome = "ok", "step"),
        Err(error) => info!(
            step,
            duration_ms,
            outcome = "error",
            error.kind = error.kind.as_str(),
            "step"
        ),
    }
}

/// W3C parent from the MCP `_meta` (only with the `otel` feature).
#[cfg(feature = "otel")]
pub fn remote_context(
    traceparent: Option<&str>,
    tracestate: Option<&str>,
) -> Option<opentelemetry::Context> {
    use opentelemetry::{propagation::TextMapPropagator, trace::TraceContextExt};
    let mut carrier = std::collections::HashMap::new();
    carrier.insert("traceparent".to_owned(), traceparent?.to_owned());
    if let Some(state) = tracestate {
        carrier.insert("tracestate".to_owned(), state.to_owned());
    }
    let cx = opentelemetry_sdk::propagation::TraceContextPropagator::new().extract(&carrier);
    cx.span().span_context().is_valid().then_some(cx)
}

/// Root span of one `tools/call` (semconv MCP attributes); `error.type` and `outcome` are
/// filled in at the end of the call. Also returns the call's `trace_id`: the OTel one when
/// valid, else a local 32-hex id; either way it is recorded on the span so every step line
/// (which inherits the span fields) carries it.
pub fn root_span(
    tool: &str,
    request_id: &str,
    call_id: &str,
    traceparent: Option<&str>,
    tracestate: Option<&str>,
) -> (Span, String) {
    let span = info_span!(
        "tools/call generate_image",
        mcp.method.name = "tools/call",
        gen_ai.operation.name = "execute_tool",
        gen_ai.tool.name = tool,
        network.transport = "pipe",
        jsonrpc.request.id = request_id,
        call_id,
        trace_id = tracing::field::Empty,
        outcome = tracing::field::Empty,
        "error.type" = tracing::field::Empty,
    );
    #[cfg(feature = "otel")]
    {
        use tracing_opentelemetry::OpenTelemetrySpanExt;
        if let Some(cx) = remote_context(traceparent, tracestate) {
            let _ = span.set_parent(cx);
        }
    }
    #[cfg(not(feature = "otel"))]
    let _ = (traceparent, tracestate);
    let id = trace_id_of(&span).unwrap_or_else(|| uuid::Uuid::now_v7().simple().to_string());
    span.record("trace_id", id.as_str());
    (span, id)
}

/// Trace id of the span when an OTel layer is installed.
pub fn trace_id_of(span: &Span) -> Option<String> {
    #[cfg(feature = "otel")]
    {
        use opentelemetry::trace::TraceContextExt;
        use tracing_opentelemetry::OpenTelemetrySpanExt;
        let cx = span.context();
        let span_context = cx.span().span_context().clone();
        span_context
            .is_valid()
            .then(|| span_context.trace_id().to_string())
    }
    #[cfg(not(feature = "otel"))]
    {
        let _ = span;
        None
    }
}

/// Writes the `calls.jsonl` line of one call. If dropped before `finish` (the call future
/// was dropped), the line says `cancelled`.
pub struct CallGuard {
    state_dir: Option<PathBuf>,
    call_id: String,
    trace_id: Option<String>,
    /// `tool` of the `calls.jsonl` line (default `generate_image`).
    tool: &'static str,
    prompt: (String, usize, String),
    started: Instant,
    steps: StepRecorder,
    warnings: Vec<String>,
    done: bool,
}

impl CallGuard {
    pub fn new(call_id: &str, span: &Span, prompt: &str, state_dir: Option<PathBuf>) -> Self {
        Self {
            state_dir,
            call_id: call_id.to_owned(),
            trace_id: trace_id_of(span),
            tool: "generate_image",
            prompt: prompt_digest(prompt),
            started: Instant::now(),
            steps: StepRecorder::default(),
            warnings: Vec::new(),
            done: false,
        }
    }

    /// Overrides the trace id (the local one when no OTel layer is installed).
    pub fn with_trace_id(mut self, trace_id: String) -> Self {
        self.trace_id = Some(trace_id);
        self
    }

    pub fn with_tool(mut self, tool: &'static str) -> Self {
        self.tool = tool;
        self
    }

    pub fn steps(&self) -> StepRecorder {
        self.steps.clone()
    }

    /// The `warnings` of the `calls.jsonl` line (set before `finish`).
    pub fn warn(&mut self, warnings: &[String]) {
        self.warnings = warnings.to_vec();
    }

    /// `error` is `None` on success.
    pub fn finish(&mut self, error: Option<ErrorKind>, images: usize) {
        if self.done {
            return;
        }
        self.done = true;
        let outcome = match error {
            None => "ok",
            Some(ErrorKind::Cancelled) => "cancelled",
            Some(_) => "error",
        };
        let Some(dir) = self.state_dir.as_ref() else {
            return;
        };
        let (sha, len, head) = self.prompt.clone();
        let summary = CallSummary {
            ts: jiff::Timestamp::now().to_string(),
            call_id: self.call_id.clone(),
            trace_id: self.trace_id.clone(),
            tool: self.tool.to_owned(),
            outcome: outcome.to_owned(),
            error_kind: error.map(|kind| kind.as_str().to_owned()),
            duration_ms: elapsed_ms(self.started),
            steps: self.steps.snapshot(),
            strategies: self.steps.strategies(),
            reasoning_effort: self.steps.reasoning(),
            prompt_sha256: sha,
            prompt_len: len,
            prompt_head: head,
            images: u32::try_from(images).unwrap_or(u32::MAX),
            warnings: std::mem::take(&mut self.warnings),
        };
        if let Err(error) = private_dir(dir)
            .map_err(|e| e.to_string())
            .and_then(|()| append_call(dir, &summary))
        {
            warn!(%error, "could not write calls.jsonl");
        }
    }
}

impl Drop for CallGuard {
    fn drop(&mut self) {
        self.finish(Some(ErrorKind::Cancelled), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn steps_accumulate_and_time_a_dropped_step() {
        let steps = StepRecorder::default();
        let ok = steps.run("send", async { Ok::<u8, String>(1) }).await;
        assert_eq!(ok.unwrap(), 1);
        let err = steps
            .run("send", async { Err::<u8, String>("ocupado: x".to_owned()) })
            .await;
        assert_eq!(err.unwrap_err().kind, ErrorKind::Busy);
        {
            let slow = steps.run("wait", async {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                Ok::<(), String>(())
            });
            let _ = tokio::time::timeout(std::time::Duration::from_millis(30), slow).await;
        }
        let snapshot = steps.snapshot();
        assert!(snapshot.contains_key("send"));
        assert!(snapshot["wait"] >= 25, "{snapshot:?}");
    }

    #[test]
    fn strategies_report_changes_and_reach_calls_jsonl() {
        let steps = StepRecorder::default();
        assert!(steps.set_strategy("send", "css"));
        assert!(!steps.set_strategy("send", "css"));
        assert!(steps.set_strategy("send", "aria"));
        let dir = tempfile::tempdir().unwrap();
        let mut guard = CallGuard::new("id", &Span::none(), "x", Some(dir.path().into()));
        guard.steps().set_strategy("plus", "aria");
        guard.finish(None, 1);
        let text = std::fs::read_to_string(dir.path().join("calls.jsonl")).unwrap();
        let line: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(line["strategies"]["plus"], "aria");
    }

    #[test]
    fn guard_writes_cancelled_when_dropped_unfinished() {
        let dir = tempfile::tempdir().unwrap();
        let guard = CallGuard::new("id-1", &Span::none(), "um gato", Some(dir.path().into()));
        drop(guard);
        let mut done = CallGuard::new("id-2", &Span::none(), "x", Some(dir.path().into()));
        done.finish(None, 2);
        drop(done);
        let text = std::fs::read_to_string(dir.path().join("calls.jsonl")).unwrap();
        let lines: Vec<serde_json::Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 2, "finish + drop must not double-write");
        assert_eq!(lines[0]["outcome"], "cancelled");
        assert_eq!(lines[0]["error_kind"], "cancelled");
        assert_eq!(lines[1]["outcome"], "ok");
        assert_eq!(lines[1]["images"], 2);
    }

    #[test]
    fn guard_records_error_kind() {
        let dir = tempfile::tempdir().unwrap();
        let mut guard = CallGuard::new("id", &Span::none(), "x", Some(dir.path().into()));
        guard.finish(Some(ErrorKind::ComposerStuck), 0);
        let text = std::fs::read_to_string(dir.path().join("calls.jsonl")).unwrap();
        let line: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(line["outcome"], "error");
        assert_eq!(line["error_kind"], "composer_stuck");
        assert_eq!(line["tool"], "generate_image");
    }

    #[test]
    fn guard_writes_the_tool_it_was_given() {
        let dir = tempfile::tempdir().unwrap();
        CallGuard::new("id", &Span::none(), "x", Some(dir.path().into()))
            .with_tool("generate_image_nanobanana")
            .finish(None, 1);
        let text = std::fs::read_to_string(dir.path().join("calls.jsonl")).unwrap();
        let line: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(line["tool"], "generate_image_nanobanana");
    }

    #[cfg(feature = "otel")]
    #[test]
    fn traceparent_becomes_the_remote_parent() {
        use opentelemetry::trace::TraceContextExt;
        let cx = remote_context(
            Some("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"),
            None,
        )
        .unwrap();
        assert_eq!(
            cx.span().span_context().trace_id().to_string(),
            "4bf92f3577b34da6a3ce929d0e0e4736"
        );
        assert!(remote_context(Some("garbage"), None).is_none());
        assert!(remote_context(None, None).is_none());
    }
}
