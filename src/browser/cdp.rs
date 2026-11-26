use futures_util::{stream::SplitSink, SinkExt, StreamExt};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::{
    sync::{broadcast, oneshot, Mutex as AsyncMutex},
    time::timeout,
};
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};

const CALL_TIMEOUT: Duration = Duration::from_secs(15);
const EVENT_CAPACITY: usize = 256;
/// Console/exception/log entries kept for the error artifacts.
const CONSOLE_KEEP: usize = 100;
const CONSOLE_LINE_CHARS: usize = 500;

/// A CDP message without `id`: an event.
#[derive(Debug, Clone)]
pub struct CdpEvent {
    pub method: String,
    pub params: Value,
}

fn clip(text: &str) -> String {
    text.chars().take(CONSOLE_LINE_CHARS).collect()
}

/// Short text for the events worth keeping: console errors/warnings, uncaught exceptions
/// and error/warning log entries.
fn console_line(event: &CdpEvent) -> Option<String> {
    let params = &event.params;
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    match event.method.as_str() {
        "Runtime.consoleAPICalled" => {
            let kind = params.get("type")?.as_str()?;
            if !matches!(kind, "error" | "warning") {
                return None;
            }
            let args: Vec<String> = params
                .get("args")?
                .as_array()?
                .iter()
                .map(|arg| match arg.get("value") {
                    Some(Value::String(value)) => value.clone(),
                    Some(value) => value.to_string(),
                    None => text(&arg["description"]),
                })
                .collect();
            Some(clip(&format!("console.{kind}: {}", args.join(" "))))
        }
        "Runtime.exceptionThrown" => {
            let details = params.get("exceptionDetails")?;
            let description = text(&details["exception"]["description"]);
            Some(clip(&format!(
                "exception: {} {description}",
                text(&details["text"])
            )))
        }
        "Log.entryAdded" => {
            let entry = params.get("entry")?;
            let level = entry.get("level")?.as_str()?;
            if !matches!(level, "error" | "warning") {
                return None;
            }
            Some(clip(&format!(
                "log.{level} [{}]: {} {}",
                text(&entry["source"]),
                text(&entry["text"]),
                text(&entry["url"])
            )))
        }
        _ => None,
    }
}

type BrowserWebSocket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;
type BrowserWriter = SplitSink<BrowserWebSocket, Message>;
type PendingCdpRequests = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

#[derive(Clone)]
pub struct CdpClient {
    writer: Arc<AsyncMutex<BrowserWriter>>,
    pending: PendingCdpRequests,
    next_id: Arc<AtomicU64>,
    events: broadcast::Sender<CdpEvent>,
    console: Arc<Mutex<VecDeque<String>>>,
}

impl CdpClient {
    pub async fn connect(websocket_url: &str) -> Result<Self, String> {
        let (socket, _) = connect_async(websocket_url)
            .await
            .map_err(|error| format!("Could not connect to browser CDP: {error}"))?;
        let (writer, mut reader) = socket.split();
        let client = Self {
            writer: Arc::new(AsyncMutex::new(writer)),
            pending: Arc::new(Mutex::new(HashMap::new())),
            next_id: Arc::new(AtomicU64::new(1)),
            events: broadcast::channel(EVENT_CAPACITY).0,
            console: Arc::new(Mutex::new(VecDeque::new())),
        };
        let pending = Arc::clone(&client.pending);
        let events = client.events.clone();
        let console = Arc::clone(&client.console);
        tokio::spawn(async move {
            while let Some(message) = reader.next().await {
                let Ok(Message::Text(text)) = message else {
                    continue;
                };
                let Ok(value) = serde_json::from_str::<Value>(text.as_ref()) else {
                    continue;
                };
                let Some(id) = value.get("id").and_then(Value::as_u64) else {
                    let Some(method) = value.get("method").and_then(Value::as_str) else {
                        continue;
                    };
                    let event = CdpEvent {
                        method: method.to_owned(),
                        params: value.get("params").cloned().unwrap_or(Value::Null),
                    };
                    if let Some(line) = console_line(&event) {
                        if let Ok(mut kept) = console.lock() {
                            if kept.len() == CONSOLE_KEEP {
                                kept.pop_front();
                            }
                            kept.push_back(line);
                        }
                    }
                    // No subscriber is fine: the send error only means nobody listens.
                    let _ = events.send(event);
                    continue;
                };
                let result = if let Some(error) = value.get("error") {
                    Err(error.to_string())
                } else {
                    Ok(value.get("result").cloned().unwrap_or(Value::Null))
                };
                if let Ok(mut pending) = pending.lock() {
                    if let Some(sender) = pending.remove(&id) {
                        let _ = sender.send(result);
                    }
                }
            }
            if let Ok(mut pending) = pending.lock() {
                for (_, sender) in pending.drain() {
                    let _ = sender.send(Err("Browser CDP connection closed".to_owned()));
                }
            }
        });
        Ok(client)
    }

    /// Live event stream (events are dropped for lagging receivers, never block the reader).
    #[allow(dead_code)] // consumed by the send/attach waiters of later tasks
    pub fn subscribe(&self) -> broadcast::Receiver<CdpEvent> {
        self.events.subscribe()
    }

    /// The last console errors/warnings, exceptions and log entries (oldest first).
    pub fn console_entries(&self) -> Vec<String> {
        self.console
            .lock()
            .map(|kept| kept.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        self.pending
            .lock()
            .map_err(|_| "Browser CDP pending-request lock was poisoned".to_owned())?
            .insert(id, sender);
        let payload = json!({"id": id, "method": method, "params": params}).to_string();
        if let Err(error) = self
            .writer
            .lock()
            .await
            .send(Message::Text(payload.into()))
            .await
        {
            if let Ok(mut pending) = self.pending.lock() {
                pending.remove(&id);
            }
            return Err(format!("Could not send browser CDP command: {error}"));
        }
        match timeout(CALL_TIMEOUT, receiver).await {
            Ok(response) => {
                response.map_err(|_| "Browser CDP response channel closed".to_owned())?
            }
            Err(_) => {
                if let Ok(mut pending) = self.pending.lock() {
                    pending.remove(&id);
                }
                Err(format!("Browser CDP command {method} timed out"))
            }
        }
    }

    pub async fn evaluate(&self, expression: &str) -> Result<Value, String> {
        let result = self
            .call(
                "Runtime.evaluate",
                json!({
                    "expression": expression,
                    "awaitPromise": true,
                    "returnByValue": true,
                    "userGesture": true
                }),
            )
            .await?;
        if let Some(exception) = result.get("exceptionDetails") {
            return Err(format!("Browser page evaluation failed: {exception}"));
        }
        Ok(result
            .get("result")
            .and_then(|remote| remote.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    pub async fn click_at(&self, x: f64, y: f64) -> Result<(), String> {
        self.call(
            "Input.dispatchMouseEvent",
            json!({"type": "mouseMoved", "x": x, "y": y, "button": "none", "pointerType": "mouse"}),
        )
        .await?;
        for kind in ["mousePressed", "mouseReleased"] {
            self.call(
                "Input.dispatchMouseEvent",
                json!({"type": kind, "x": x, "y": y, "button": "left", "clickCount": 1, "pointerType": "mouse"}),
            )
            .await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(method: &str, params: Value) -> CdpEvent {
        CdpEvent {
            method: method.to_owned(),
            params,
        }
    }

    #[test]
    fn keeps_only_errors_and_warnings() {
        let log = event(
            "Runtime.consoleAPICalled",
            json!({"type": "log", "args": [{"value": "hi"}]}),
        );
        assert_eq!(console_line(&log), None);
        let error = event(
            "Runtime.consoleAPICalled",
            json!({"type": "error", "args": [{"value": "boom"}, {"value": 3}]}),
        );
        assert_eq!(console_line(&error).unwrap(), "console.error: boom 3");
        let info = event(
            "Log.entryAdded",
            json!({"entry": {"level": "info", "text": "x"}}),
        );
        assert_eq!(console_line(&info), None);
        let warn = event(
            "Log.entryAdded",
            json!({"entry": {"level": "warning", "source": "network", "text": "slow", "url": "u"}}),
        );
        assert_eq!(
            console_line(&warn).unwrap(),
            "log.warning [network]: slow u"
        );
        let thrown = event(
            "Runtime.exceptionThrown",
            json!({"exceptionDetails": {"text": "Uncaught", "exception": {"description": "TypeError"}}}),
        );
        assert_eq!(
            console_line(&thrown).unwrap(),
            "exception: Uncaught TypeError"
        );
        assert_eq!(console_line(&event("Page.loadEventFired", json!({}))), None);
    }

    #[test]
    fn lines_are_clipped_to_500_chars() {
        let long = event(
            "Runtime.consoleAPICalled",
            json!({"type": "error", "args": [{"value": "x".repeat(900)}]}),
        );
        assert_eq!(console_line(&long).unwrap().chars().count(), 500);
    }
}
