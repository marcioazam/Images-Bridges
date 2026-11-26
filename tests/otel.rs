//! SOTA-AC7: OTLP/HTTP export against a fake collector on 127.0.0.1 (no real telemetry
//! backend). `serve` exports only when an OTLP endpoint variable is set (D3); any other
//! variable pointing at the collector must produce zero connections.

#![cfg(feature = "otel")]

mod common;

use common::*;
use opentelemetry_proto::tonic::{
    collector::trace::v1::ExportTraceServiceRequest, common::v1::any_value::Value as AnyValue,
    trace::v1::Span,
};
use prost::Message;
use serde_json::json;
use serial_test::serial;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

const TRACE_ID: &str = "4bf92f3577b34da6a3ce929d0e0e4736";
const PARENT_ID: &str = "00f067aa0ba902b7";
const CALL_WAIT: Duration = Duration::from_secs(120);

/// One HTTP request seen by the collector.
struct Seen {
    path: String,
    content_type: String,
    body: Vec<u8>,
}

/// Minimal OTLP/HTTP collector: answers 200 to every POST and keeps what it was sent.
struct Collector {
    port: u16,
    connections: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<Seen>>>,
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

/// Decodes a chunked body (the exporter may stream instead of sending Content-Length).
fn dechunk(mut rest: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(at) = rest.windows(2).position(|pair| pair == b"\r\n") {
        let size =
            usize::from_str_radix(String::from_utf8_lossy(&rest[..at]).trim(), 16).unwrap_or(0);
        if size == 0 || rest.len() < at + 2 + size {
            break;
        }
        out.extend_from_slice(&rest[at + 2..at + 2 + size]);
        rest = rest.get(at + 2 + size + 2..).unwrap_or_default();
    }
    out
}

fn handle(mut stream: TcpStream, seen: &Mutex<Vec<Seen>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut data = Vec::new();
    let mut chunk = [0u8; 8192];
    let split = loop {
        if let Some(at) = data.windows(4).position(|window| window == b"\r\n\r\n") {
            break at + 4;
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(count) => data.extend_from_slice(&chunk[..count]),
        }
    };
    let head = String::from_utf8_lossy(&data[..split]).into_owned();
    let chunked = header(&head, "transfer-encoding").is_some_and(|v| v.contains("chunked"));
    let length = header(&head, "content-length").and_then(|v| v.parse::<usize>().ok());
    let complete = |body: &[u8]| match length {
        Some(length) => body.len() >= length,
        None => !chunked || body.ends_with(b"0\r\n\r\n"),
    };
    while !complete(&data[split..]) {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(count) => data.extend_from_slice(&chunk[..count]),
        }
    }
    let raw = &data[split..];
    let body = if chunked { dechunk(raw) } else { raw.to_vec() };
    let path = head
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_owned();
    seen.lock().unwrap().push(Seen {
        path,
        content_type: header(&head, "content-type").unwrap_or_default().to_owned(),
        body,
    });
    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
}

impl Collector {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind collector");
        let port = listener.local_addr().unwrap().port();
        let connections = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (count, store) = (Arc::clone(&connections), Arc::clone(&seen));
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                count.fetch_add(1, Ordering::SeqCst);
                let store = Arc::clone(&store);
                thread::spawn(move || handle(stream, &store));
            }
        });
        Self {
            port,
            connections,
            seen,
        }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Waits until at least one export arrived (shutdown flushes before `serve` exits).
    fn wait_for_export(&self) {
        for _ in 0..100 {
            if !self.seen.lock().unwrap().is_empty() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn spans(&self) -> Vec<Span> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .flat_map(|request| {
                ExportTraceServiceRequest::decode(request.body.as_slice())
                    .expect("protobuf ExportTraceServiceRequest")
                    .resource_spans
            })
            .flat_map(|resource| resource.scope_spans)
            .flat_map(|scope| scope.spans)
            .collect()
    }
}

fn attr(span: &Span, key: &str) -> Option<String> {
    span.attributes
        .iter()
        .find(|attribute| attribute.key == key)
        .and_then(|attribute| attribute.value.as_ref()?.value.as_ref())
        .map(|value| match value {
            AnyValue::StringValue(text) => text.clone(),
            AnyValue::IntValue(number) => number.to_string(),
            AnyValue::BoolValue(flag) => flag.to_string(),
            other => format!("{other:?}"),
        })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn root(spans: &[Span]) -> &Span {
    let mut roots = spans
        .iter()
        .filter(|span| span.name == "tools/call generate_image");
    let root = roots.next().expect("a tools/call generate_image span");
    assert!(roots.next().is_none(), "exactly one root span");
    root
}

/// A `generate_image` call that fails validation: no Chrome, one root span, one `validate` step.
fn invalid_call(client: &mut McpClient, meta: serde_json::Value) {
    let outcome = client.request(
        "tools/call",
        json!({"name": "generate_image", "arguments": {"prompt": ""}, "_meta": meta}),
        CALL_WAIT,
    );
    assert!(outcome.is_error(), "{}", outcome.text());
}

/// Runs one invalid call with `envs`, then ends `serve` (flush) and returns the collector.
fn run_invalid_call(envs: &[(&str, String)], meta: serde_json::Value) -> (Collector, Vec<Span>) {
    let collector = Collector::start();
    let home = tempfile::tempdir().unwrap();
    let envs: Vec<(&str, String)> = envs
        .iter()
        .map(|(key, value)| (*key, value.replace("{url}", &collector.url())))
        .collect();
    let borrowed: Vec<(&str, &str)> = envs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let (mut client, _) =
        McpClient::start_with(Some(home.path()), Some("http://127.0.0.1:9/"), &borrowed);
    invalid_call(&mut client, meta);
    drop(client); // closes stdin: serve flushes the exporter and exits
    collector.wait_for_export();
    let spans = collector.spans();
    (collector, spans)
}

#[test]
#[serial]
fn the_root_span_and_the_step_span_reach_the_collector_with_the_semconv_attributes() {
    let (collector, spans) = run_invalid_call(
        &[("OTEL_EXPORTER_OTLP_ENDPOINT", "{url}".into())],
        json!({}),
    );
    {
        let seen = collector.seen.lock().unwrap();
        assert!(!seen.is_empty(), "no export reached the collector");
        assert_eq!(seen[0].path, "/v1/traces");
        assert_eq!(seen[0].content_type, "application/x-protobuf");
    }
    let root = root(&spans);
    assert_eq!(attr(root, "mcp.method.name").as_deref(), Some("tools/call"));
    assert_eq!(
        attr(root, "gen_ai.operation.name").as_deref(),
        Some("execute_tool")
    );
    assert_eq!(
        attr(root, "gen_ai.tool.name").as_deref(),
        Some("generate_image")
    );
    assert_eq!(attr(root, "network.transport").as_deref(), Some("pipe"));
    assert_eq!(attr(root, "error.type").as_deref(), Some("validation"));
    let call_id = attr(root, "call_id").expect("call_id attribute");
    assert_eq!(call_id.len(), 36, "{call_id}");
    assert_eq!(call_id.as_bytes()[14], b'7', "UUIDv7: {call_id}");
    assert!(
        root.parent_span_id.is_empty(),
        "no traceparent: the call is the trace root"
    );

    let validate = spans
        .iter()
        .find(|span| attr(span, "step").as_deref() == Some("validate"))
        .expect("a step span for validate");
    assert_eq!(
        validate.parent_span_id, root.span_id,
        "step is a child of the root"
    );
    assert_eq!(validate.trace_id, root.trace_id);
    assert_eq!(
        resource_service(&collector).as_deref(),
        Some("azam-images-bridge")
    );
}

fn resource_service(collector: &Collector) -> Option<String> {
    let seen = collector.seen.lock().unwrap();
    let request = ExportTraceServiceRequest::decode(seen.first()?.body.as_slice()).ok()?;
    let resource = request.resource_spans.first()?.resource.as_ref()?;
    resource
        .attributes
        .iter()
        .find(|attribute| attribute.key == "service.name")
        .and_then(
            |attribute| match attribute.value.as_ref()?.value.as_ref()? {
                AnyValue::StringValue(text) => Some(text.clone()),
                _ => None,
            },
        )
}

#[test]
#[serial]
fn the_traces_endpoint_variable_is_used_as_is() {
    let (collector, spans) = run_invalid_call(
        &[(
            "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
            "{url}/custom/traces".into(),
        )],
        json!({}),
    );
    assert_eq!(collector.seen.lock().unwrap()[0].path, "/custom/traces");
    root(&spans);
}

#[test]
#[serial]
fn traceparent_in_meta_becomes_the_parent_of_the_root_span() {
    let home_state;
    let (collector, spans) = {
        let collector = Collector::start();
        let home = tempfile::tempdir().unwrap();
        let url = collector.url();
        let (mut client, _) = McpClient::start_with(
            Some(home.path()),
            Some("http://127.0.0.1:9/"),
            &[("OTEL_EXPORTER_OTLP_ENDPOINT", url.as_str())],
        );
        invalid_call(
            &mut client,
            json!({"traceparent": format!("00-{TRACE_ID}-{PARENT_ID}-01")}),
        );
        drop(client);
        collector.wait_for_export();
        home_state = call_lines(home.path());
        let spans = collector.spans();
        (collector, spans)
    };
    let _ = collector;
    let root = root(&spans);
    assert_eq!(hex(&root.trace_id), TRACE_ID);
    assert_eq!(hex(&root.parent_span_id), PARENT_ID);
    let step = spans
        .iter()
        .find(|span| attr(span, "step").as_deref() == Some("validate"))
        .unwrap();
    assert_eq!(
        hex(&step.trace_id),
        TRACE_ID,
        "steps stay in the caller's trace"
    );
    // The local summary line carries the same trace id (AC5 ↔ AC7 correlation).
    assert_eq!(home_state.len(), 1, "{home_state:?}");
    assert_eq!(home_state[0]["trace_id"], TRACE_ID);
}

#[test]
#[serial]
fn a_garbage_traceparent_is_ignored_and_the_call_still_exports() {
    let (_collector, spans) = run_invalid_call(
        &[("OTEL_EXPORTER_OTLP_ENDPOINT", "{url}".into())],
        json!({"traceparent": "not-a-traceparent"}),
    );
    let root = root(&spans);
    assert!(root.parent_span_id.is_empty());
    assert_ne!(hex(&root.trace_id), TRACE_ID);
}

#[test]
#[serial]
fn without_an_otlp_endpoint_there_is_no_connection_even_with_other_variables_pointing_at_it() {
    let (collector, _) = run_invalid_call(
        &[
            ("OTEL_TRACES_EXPORTER", "otlp".into()),
            ("OTEL_EXPORTER_OTLP_LOGS_ENDPOINT", "{url}".into()),
            ("OTEL_EXPORTER_OTLP_METRICS_ENDPOINT", "{url}".into()),
            ("OTEL_EXPORTER_JAEGER_ENDPOINT", "{url}".into()),
            ("AZAM_IMAGES_OTLP_ENDPOINT", "{url}".into()),
            ("HTTP_PROXY", "{url}".into()),
            ("http_proxy", "{url}".into()),
        ],
        json!({}),
    );
    assert_eq!(collector.connections.load(Ordering::SeqCst), 0);
}

#[test]
#[serial]
fn otel_sdk_disabled_wins_over_the_endpoint() {
    let (collector, _) = run_invalid_call(
        &[
            ("OTEL_EXPORTER_OTLP_ENDPOINT", "{url}".into()),
            ("OTEL_SDK_DISABLED", "true".into()),
        ],
        json!({}),
    );
    assert_eq!(collector.connections.load(Ordering::SeqCst), 0);
}

/// A real fixture generation exports the flow's step spans under the same root.
#[test]
#[ignore = "requer Chrome + Xvfb (DISPLAY)"]
#[serial]
fn a_generation_exports_one_span_per_flow_step_under_the_root() {
    let collector = Collector::start();
    let home = tempfile::tempdir().unwrap();
    let url = fixture_url(start_fixture_server(), "");
    let endpoint = collector.url();
    let (mut client, _) = McpClient::start_with(
        Some(home.path()),
        Some(&url),
        &[("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str())],
    );
    let outcome = client.generate("um gato azul", Some(90), CALL_WAIT);
    assert!(!outcome.is_error(), "{}", outcome.text());
    drop(client);
    collector.wait_for_export();
    let spans = collector.spans();
    let root = root(&spans);
    assert_eq!(attr(root, "error.type"), None, "success has no error.type");
    let steps: Vec<String> = spans.iter().filter_map(|span| attr(span, "step")).collect();
    for step in [
        "validate",
        "lock",
        "xvfb",
        "chrome_start",
        "type",
        "send",
        "download",
        "save",
    ] {
        assert!(steps.iter().any(|name| name == step), "{step} in {steps:?}");
    }
    for span in spans.iter().filter(|span| attr(span, "step").is_some()) {
        assert_eq!(span.parent_span_id, root.span_id);
        assert_eq!(span.trace_id, root.trace_id);
    }
}
