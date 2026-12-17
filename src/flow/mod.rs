//! NanoBanana image generation through Google Flow (flow.google.com) on top of
//! `browser::BrowserSession`: options, selectors, settings popover (or, in the agent composer,
//! the image defaults and the `/image` command), references, the send and wait flow, and the
//! tile-menu download. Map of the page: docs/flow-element-map.md.

mod agent;
mod download;
mod generate;
mod grid;
mod options;
mod selectors;
mod settings;
mod upload;

use crate::browser::CdpEvent;
use serde_json::Value;
use std::time::Duration;
use tokio::{sync::broadcast, time::timeout_at, time::Instant};

#[cfg(test)]
pub use agent::AgentReport;
pub use agent::SlashProbe;
pub use generate::FlowGenerated;
pub use options::{validate as validate_options, FlowOptions, RawFlowOptions};
#[cfg(test)]
pub use options::{Model, ASPECT_RATIOS};

pub const LOGIN_REQUIRED: &str = "login necessário: rode `azam-images-bridge login --nanobanana`";
pub const NOT_CONFIGURED: &str =
    "NanoBanana não configurado: defina AZAM_IMAGES_FLOW_URL com a URL do projeto do Flow (https://flow.google.com/project/<id>)";

/// Next `method` event whose params pass `accept`, within `wait`; `None` on timeout or when
/// the stream closed. Lagging receivers skip the dropped events and keep reading.
pub(crate) async fn next_event(
    events: &mut broadcast::Receiver<CdpEvent>,
    method: &str,
    wait: Duration,
    accept: impl Fn(&Value) -> bool,
) -> Option<Value> {
    let deadline = Instant::now() + wait;
    loop {
        match timeout_at(deadline, events.recv()).await {
            Ok(Ok(event)) if event.method == method && accept(&event.params) => {
                return Some(event.params)
            }
            Ok(Ok(_) | Err(broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(broadcast::error::RecvError::Closed)) | Err(_) => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(method: &str, params: Value) -> CdpEvent {
        CdpEvent {
            method: method.to_owned(),
            params,
        }
    }

    #[tokio::test]
    async fn next_event_filters_by_method_and_params_and_times_out() {
        let (sender, mut receiver) = broadcast::channel(8);
        sender.send(event("Other", json!({}))).unwrap();
        sender.send(event("Wanted", json!({"guid": "a"}))).unwrap();
        sender.send(event("Wanted", json!({"guid": "b"}))).unwrap();
        let found = next_event(&mut receiver, "Wanted", Duration::from_secs(1), |params| {
            params["guid"] == "b"
        })
        .await;
        assert_eq!(found, Some(json!({"guid": "b"})));
        let none = next_event(&mut receiver, "Wanted", Duration::from_millis(50), |_| true).await;
        assert_eq!(none, None);
        drop(sender);
        let closed = next_event(&mut receiver, "Wanted", Duration::from_secs(5), |_| true).await;
        assert_eq!(closed, None);
    }

    #[tokio::test]
    async fn next_event_survives_a_lagged_receiver() {
        let (sender, mut receiver) = broadcast::channel(1);
        sender.send(event("Old", json!(1))).unwrap();
        sender.send(event("Wanted", json!(2))).unwrap();
        let found = next_event(&mut receiver, "Wanted", Duration::from_secs(1), |_| true).await;
        assert_eq!(found, Some(json!(2)));
    }
}
