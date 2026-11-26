//! Shared helpers: fixture HTTP server, MCP stdio client, process sweep.
#![allow(dead_code)] // each test crate uses a subset

use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    sync::mpsc::{channel, Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

/// Sends the fixture page accepted: it fetches `/__sent` once per accepted send.
pub static FIXTURE_SENDS: AtomicUsize = AtomicUsize::new(0);

const FIXTURE: &str = include_str!("../fixtures/fake-chatgpt.html");

/// Serves the fixture for any GET on 127.0.0.1:<ephemeral>; returns the port. The thread lives
/// until the test process ends.
pub fn start_fixture_server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture server");
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || {
                let mut stream = stream;
                let mut seen = Vec::new();
                let mut chunk = [0u8; 1024];
                while !seen.windows(4).any(|window| window == b"\r\n\r\n") {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => return,
                        Ok(count) => seen.extend_from_slice(&chunk[..count]),
                    }
                }
                if seen.starts_with(b"GET /__sent") {
                    FIXTURE_SENDS.fetch_add(1, Ordering::SeqCst);
                    let _ = stream.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    return;
                }
                let body = FIXTURE.as_bytes();
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body);
            });
        }
    });
    port
}

pub fn fixture_url(port: u16, query: &str) -> String {
    format!("http://127.0.0.1:{port}/?{query}")
}

/// Outcome of one `tools/call`.
pub struct CallOutcome {
    pub result: Value,
    pub progress: Vec<Value>,
}

impl CallOutcome {
    pub fn is_error(&self) -> bool {
        self.result["isError"] == json!(true)
    }

    /// Text of the first `text` block.
    pub fn text(&self) -> String {
        self.result["content"]
            .as_array()
            .and_then(|blocks| blocks.iter().find(|block| block["type"] == "text"))
            .and_then(|block| block["text"].as_str())
            .unwrap_or_default()
            .to_owned()
    }

    pub fn image_blocks(&self) -> Vec<&Value> {
        self.result["content"]
            .as_array()
            .map(|blocks| {
                blocks
                    .iter()
                    .filter(|block| block["type"] == "image")
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// JSON-RPC (one message per line) client over a spawned `serve` process.
pub struct McpClient {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

impl McpClient {
    /// `home`/`url` of `None` leave the server on its real defaults (live test only).
    pub fn spawn(home: Option<&Path>, url: Option<&str>) -> Self {
        Self::spawn_with(home, url, &[])
    }

    /// Like `spawn`, with extra env applied last (they override the isolation defaults).
    pub fn spawn_with(home: Option<&Path>, url: Option<&str>, envs: &[(&str, &str)]) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_azam-images-bridge"));
        command
            .arg("serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        match home {
            // State (calls.jsonl, logs, artifacts) stays inside the temp home.
            Some(home) => command
                .env("AZAM_IMAGES_HOME", home)
                .env("XDG_STATE_HOME", home.join("state")),
            None => command.env_remove("AZAM_IMAGES_HOME"),
        };
        match url {
            Some(url) => command.env("AZAM_IMAGES_URL", url),
            None => command.env_remove("AZAM_IMAGES_URL"),
        };
        // Fixture tests never reach a collector or the desktop display, whatever the host env.
        for key in [
            "OTEL_EXPORTER_OTLP_ENDPOINT",
            "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
            "OTEL_SDK_DISABLED",
            "AZAM_IMAGES_XVFB_WAIT",
        ] {
            command.env_remove(key);
        }
        command.env("AZAM_IMAGES_DISPLAY", ":94");
        for (key, value) in envs {
            command.env(key, value);
        }
        let mut child = command.spawn().expect("spawn azam-images-bridge serve");
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, lines) = channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    return;
                }
            }
        });
        Self {
            child,
            stdin: Some(stdin),
            lines,
            next_id: 1,
        }
    }

    /// Spawn + `initialize` + `notifications/initialized`; returns the client and the result.
    pub fn start(home: Option<&Path>, url: Option<&str>) -> (Self, Value) {
        Self::start_with(home, url, &[])
    }

    pub fn start_with(
        home: Option<&Path>,
        url: Option<&str>,
        envs: &[(&str, &str)],
    ) -> (Self, Value) {
        let mut client = Self::spawn_with(home, url, envs);
        let init = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "contract-test", "version": "0"}
            }),
            Duration::from_secs(20),
        );
        client.notify("notifications/initialized");
        (client, init.result)
    }

    fn send(&mut self, message: &Value) {
        let stdin = self.stdin.as_mut().expect("server stdin open");
        writeln!(stdin, "{message}").expect("write to server stdin");
        stdin.flush().expect("flush server stdin");
    }

    pub fn notify(&mut self, method: &str) {
        self.send(&json!({"jsonrpc": "2.0", "method": method}));
    }

    /// Sends a request without waiting; returns its id.
    pub fn begin(&mut self, method: &str, params: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    /// Sends a request and reads until its response, collecting progress notifications. The
    /// `result` of a JSON-RPC error response is the whole `error` object under key `error`.
    pub fn request(&mut self, method: &str, params: Value, wait: Duration) -> CallOutcome {
        let id = self.begin(method, params);
        self.finish(id, method, wait)
    }

    /// Reads until the response to request `id`.
    pub fn finish(&mut self, id: u64, method: &str, wait: Duration) -> CallOutcome {
        let end = Instant::now() + wait;
        let mut progress = Vec::new();
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let line = match self.lines.recv_timeout(left) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => panic!("no response to {method} within {wait:?}"),
                Err(RecvTimeoutError::Disconnected) => {
                    panic!("server closed stdout during {method}")
                }
            };
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if message["method"] == "notifications/progress" {
                progress.push(message["params"].clone());
            } else if message["id"] == json!(id) {
                let result = if message.get("error").is_some() {
                    json!({"error": message["error"], "isError": true})
                } else {
                    message["result"].clone()
                };
                return CallOutcome { result, progress };
            }
        }
    }

    /// Starts `generate_image` without waiting (for cancel tests); returns the request id.
    pub fn begin_generate(&mut self, prompt: &str, timeout_seconds: u64) -> u64 {
        self.begin(
            "tools/call",
            json!({
                "name": "generate_image",
                "arguments": {"prompt": prompt, "timeout_seconds": timeout_seconds},
                "_meta": {"progressToken": "tok-cancel"}
            }),
        )
    }

    /// `notifications/cancelled` for an in-flight request.
    pub fn cancel(&mut self, request_id: u64) {
        self.send(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": {"requestId": request_id, "reason": "test"}
        }));
    }

    /// Sends SIGTERM to the server process.
    pub fn terminate(&self) {
        let status = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status()
            .expect("run kill");
        assert!(status.success(), "kill -TERM failed");
    }

    /// Waits for the server to exit on its own; `None` on timeout.
    pub fn wait_exit(&mut self, wait: Duration) -> Option<std::process::ExitStatus> {
        let end = Instant::now() + wait;
        while Instant::now() < end {
            if let Ok(Some(status)) = self.child.try_wait() {
                return Some(status);
            }
            thread::sleep(Duration::from_millis(50));
        }
        None
    }

    pub fn tools_list(&mut self) -> Value {
        self.request("tools/list", json!({}), Duration::from_secs(20))
            .result
    }

    /// `generate_image` with a progress token; `wait` bounds the whole call.
    pub fn generate(
        &mut self,
        prompt: &str,
        timeout_seconds: Option<u64>,
        wait: Duration,
    ) -> CallOutcome {
        let mut arguments = json!({"prompt": prompt});
        if let Some(seconds) = timeout_seconds {
            arguments["timeout_seconds"] = json!(seconds);
        }
        self.request(
            "tools/call",
            json!({
                "name": "generate_image",
                "arguments": arguments,
                "_meta": {"progressToken": "tok-1"}
            }),
            wait,
        )
    }
}

/// How long `serve` gets to exit after stdin closes (it must, so coverage profiles get written).
const CLEAN_EXIT_WAIT: Duration = Duration::from_secs(15);

impl Drop for McpClient {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let end = Instant::now() + CLEAN_EXIT_WAIT;
        while Instant::now() < end {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        if !thread::panicking() {
            panic!("serve did not exit within {CLEAN_EXIT_WAIT:?} after stdin closed");
        }
    }
}

/// Command lines (NUL → space) of every process whose cmdline contains `needle`.
pub fn processes_with(needle: &str) -> Vec<String> {
    let me = std::process::id().to_string();
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return found;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.bytes().all(|byte| byte.is_ascii_digit()) || name == me {
            continue;
        }
        if let Ok(raw) = fs::read(entry.path().join("cmdline")) {
            let line = String::from_utf8_lossy(&raw).replace('\0', " ");
            if line.contains(needle) {
                found.push(format!("{name}: {line}"));
            }
        }
    }
    found
}

/// Asserts no process has `needle` (a profile or home path) on its command line, allowing a
/// short grace for the sweep after the call returned.
pub fn assert_no_process_with(needle: &str) {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        // The test's own `serve` child never carries the home in argv (it is in env only).
        let found = processes_with(needle);
        if found.is_empty() {
            return;
        }
        assert!(
            Instant::now() < end,
            "leftover processes for {needle}: {found:#?}"
        );
        thread::sleep(Duration::from_millis(250));
    }
}

/// State dir of a server started with `home` (see `McpClient::spawn`).
pub fn state_dir_of(home: &Path) -> PathBuf {
    home.join("state/azam-images-bridge")
}

/// Parsed lines of `calls.jsonl` (empty when absent).
pub fn call_lines(home: &Path) -> Vec<Value> {
    fs::read_to_string(state_dir_of(home).join("calls.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// Polls until `calls.jsonl` has a line with `outcome` (or panics after `wait`).
pub fn wait_for_outcome(home: &Path, outcome: &str, wait: Duration) -> Value {
    let end = Instant::now() + wait;
    loop {
        if let Some(line) = call_lines(home)
            .into_iter()
            .find(|l| l["outcome"] == outcome)
        {
            return line;
        }
        assert!(
            Instant::now() < end,
            "no calls.jsonl line with outcome {outcome}: {:#?}",
            call_lines(home)
        );
        thread::sleep(Duration::from_millis(100));
    }
}

/// Regular files directly under `dir` (empty when it does not exist), skipping dotfiles.
pub fn files_in(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.is_file()
                        && !path
                            .file_name()
                            .is_some_and(|name| name.to_string_lossy().starts_with('.'))
                })
                .collect()
        })
        .unwrap_or_default()
}

pub const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
