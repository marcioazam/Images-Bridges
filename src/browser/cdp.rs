use futures_util::{stream::SplitSink, SinkExt, StreamExt};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::{
    sync::{oneshot, Mutex as AsyncMutex},
    time::timeout,
};
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};

const CALL_TIMEOUT: Duration = Duration::from_secs(15);

type BrowserWebSocket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;
type BrowserWriter = SplitSink<BrowserWebSocket, Message>;
type PendingCdpRequests = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

#[derive(Clone)]
pub struct CdpClient {
    writer: Arc<AsyncMutex<BrowserWriter>>,
    pending: PendingCdpRequests,
    next_id: Arc<AtomicU64>,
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
        };
        let pending = Arc::clone(&client.pending);
        tokio::spawn(async move {
            while let Some(message) = reader.next().await {
                let Ok(Message::Text(text)) = message else {
                    continue;
                };
                let Ok(value) = serde_json::from_str::<Value>(text.as_ref()) else {
                    continue;
                };
                let Some(id) = value.get("id").and_then(Value::as_u64) else {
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
