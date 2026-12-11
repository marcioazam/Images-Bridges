//! MCP stdio server: ChatGPT tools (`generate_image`, `bridge_status`), NanoBanana tools
//! (`generate_image_nanobanana`, `nanobanana_status`) and prompt templates. stdout belongs to
//! the protocol: logs go to stderr (see `telemetry::init`).

mod chatgpt;
mod flow;
mod prompts;

use crate::{
    browser,
    chatgpt::SavedImage,
    config::{Config, Paths, MAX_IMAGE_BYTES},
    telemetry::{
        artifacts::with_call_suffix,
        calls::state_dir,
        error::{ErrorKind, FlowError},
    },
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rmcp::{
    handler::server::router::{prompt::PromptRouter, tool::ToolRouter},
    model::{
        CallToolResult, ContentBlock, Implementation, ProgressNotificationParam, ProgressToken,
        ServerCapabilities, ServerConfig,
    },
    prompt_handler, schemars,
    service::RequestContext,
    tool_handler,
    transport::stdio,
    Peer, RoleServer, ServerHandler, ServiceExt,
};
use serde::Serialize;
use std::{
    future::Future,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::{
    signal::unix::{signal, SignalKind},
    sync::watch,
    task::JoinHandle,
    time::{sleep, Instant},
};

/// Progress notifications go out at least this often while a call runs (AC6).
const PROGRESS_EVERY: Duration = Duration::from_secs(10);
/// How long a signalled `serve` waits for the active call to close Chrome and write its line.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);
const OVERSIZE_WARNING: &str = "imagem maior que 8 MB: só o path";
/// `check_ui` gives the page this long (Chrome start included).
const UI_CHECK_TIMEOUT: Duration = Duration::from_secs(90);
const INSTRUCTIONS: &str = "Gera imagens por dois provedores, cada um num Chrome dedicado e invisível (Xvfb) com a conta logada: GPT (ChatGPT web, Create image) e NanoBanana (Google Flow).
- generate_image (GPT) e generate_image_nanobanana (NanoBanana): UMA chamada por pedido; nunca em loop nem em lote (termos dos serviços, risco à conta). GPT leva ~30–120 s (até ~8 min); NanoBanana ~20–60 s por lote de 1–4 imagens (upscale 2k/4k soma ~10 s por imagem). timeout_seconds 30–480 (padrão 300) inclui a fila do perfil; `ocupado` = outra geração do mesmo provedor em curso.
- GPT: prompt até 4000 caracteres; reference_images 1–4; aspect_ratio 1:1, 2:3, 3:2, 3:4, 4:3, 9:16, 16:9 ou 21:9; transparent_background; conversation_url https://chatgpt.com/c/<id>.
- NanoBanana: model nano-banana-3 (padrão), nano-banana-2.1, nano-banana-2-lite ou nano-banana-pro; aspect_ratio entre 14 (1:1 padrão, 16:9, 9:16, 4:3, 3:4, 3:2, 2:3, 5:4, 4:5, 21:9, 4:1, 1:4, 8:1, 1:8); resolution 1k/2k (só NB3, padrão 2k); reasoning low/medium/high (NB3 e NB2.1, padrão high); count 1–4; download original/2k/4k; reference_images 1–4. Opção que o modelo não tem = erro de validação antes de enviar.
- Ambos: reference_images e output_dir absolutos em $HOME ou /tmp; filename até 100 caracteres sem / nem ... Originais em ~/.local/share/azam-images-bridge/out/ (AZAM_IMAGES_HOME), cópias em output_dir; logs, calls.jsonl e artefatos de erro em ~/.local/state/azam-images-bridge/. O erro traz call_id e a pasta de artefatos.
- Antes de diagnosticar uma falha chame bridge_status (GPT) ou nanobanana_status (NanoBanana); check_ui: true mapeia a UI sem gerar nada. Prompts prontos: nanobanana_image, nanobanana_edit e chatgpt_image. Histórico: `azam-images-bridge report --since 24h [--json]`.";

/// One saved image in a tool's `structuredContent`.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ImageOutput {
    pub path: String,
    /// The copy under `output_dir`, when one was asked for.
    pub copy_path: Option<String>,
    pub mime: String,
    pub bytes: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl ImageOutput {
    fn of(image: &SavedImage) -> Self {
        Self {
            path: image.path.display().to_string(),
            copy_path: image
                .output_path
                .as_ref()
                .map(|copy| copy.display().to_string()),
            mime: image.mime.to_owned(),
            bytes: image.bytes_len as u64,
            width: image.dimensions.map(|(width, _)| width),
            height: image.dimensions.map(|(_, height)| height),
        }
    }
}

/// `structuredContent` of a failed call: the same ids the error text ends with.
#[derive(Debug, Serialize)]
struct ErrorOutput<'a> {
    call_id: &'a str,
    error_kind: &'a str,
    artifacts_dir: Option<String>,
}

pub struct Bridge {
    config: Arc<Config>,
    paths: Arc<Paths>,
    state_dir: Option<PathBuf>,
    /// Turns true when `serve` got SIGTERM/SIGINT: the active call cancels itself.
    shutdown: watch::Receiver<bool>,
    active: Arc<AtomicUsize>,
    tool_router: ToolRouter<Self>,
    prompt_router: PromptRouter<Self>,
}

/// Counts calls still cleaning up, so a signalled `serve` can wait for them.
struct ActiveCall(Arc<AtomicUsize>);

impl ActiveCall {
    fn enter(counter: &Arc<AtomicUsize>) -> Self {
        counter.fetch_add(1, Ordering::SeqCst);
        Self(Arc::clone(counter))
    }
}

impl Drop for ActiveCall {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Sends a progress notification every `PROGRESS_EVERY` with the latest status text; stops
/// when dropped (call finished or cancelled).
struct Heartbeat(JoinHandle<()>);

impl Heartbeat {
    fn start(peer: Peer<RoleServer>, token: ProgressToken, status: Arc<Mutex<String>>) -> Self {
        let started = Instant::now();
        Self(tokio::spawn(async move {
            loop {
                sleep(PROGRESS_EVERY).await;
                let message = status.lock().map(|text| text.clone()).unwrap_or_default();
                let elapsed = started.elapsed().as_secs_f64();
                let notice = ProgressNotificationParam::new(token.clone(), elapsed.floor())
                    .with_message(message);
                if peer.notify_progress(notice).await.is_err() {
                    return;
                }
            }
        }))
    }

    /// Only when the client sent a progress token.
    fn for_call(ctx: &RequestContext<RoleServer>, status: &Arc<Mutex<String>>) -> Option<Self> {
        ctx.meta
            .get_progress_token()
            .map(|token| Self::start(ctx.peer.clone(), token, Arc::clone(status)))
    }
}

impl Drop for Heartbeat {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Status text shared with the heartbeat.
fn set_status(status: &Mutex<String>, text: &str) {
    if let Ok(mut current) = status.lock() {
        text.clone_into(&mut current);
    }
}

fn tool_error(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

/// `isError` + the text the client always got, plus `{call_id, error_kind, artifacts_dir}`.
/// The structured error does not follow `outputSchema` (that describes successes); clients
/// skip output validation when `isError` is true.
fn generate_error(error: &FlowError, call_id: &str) -> CallToolResult {
    let mut result = tool_error(with_call_suffix(
        &error.message,
        call_id,
        error.artifact.as_deref(),
    ));
    result.structured_content = serde_json::to_value(ErrorOutput {
        call_id,
        error_kind: error.kind.as_str(),
        artifacts_dir: error
            .artifact
            .as_deref()
            .map(|dir| dir.display().to_string()),
    })
    .ok();
    result
}

/// `<path> (<mime>, <bytes> bytes)` plus the copy and the oversize warning.
fn image_line(image: &SavedImage) -> String {
    let mut line = format!(
        "{} ({}, {} bytes)",
        image.path.display(),
        image.mime,
        image.bytes_len
    );
    if let Some(copy) = &image.output_path {
        line.push_str(&format!(" [cópia: {}]", copy.display()));
    }
    if image.bytes_len > MAX_IMAGE_BYTES {
        format!("{line} — {OVERSIZE_WARNING}")
    } else {
        line
    }
}

/// `text` first, then one `image` block per file within `MAX_IMAGE_BYTES`.
fn image_result(text: String, images: &[SavedImage], structured: impl Serialize) -> CallToolResult {
    let mut content = vec![ContentBlock::text(text)];
    content.extend(
        images
            .iter()
            .filter(|image| image.bytes_len <= MAX_IMAGE_BYTES)
            .map(|image| ContentBlock::image(STANDARD.encode(&image.data), image.mime)),
    );
    let mut result = CallToolResult::success(content);
    result.structured_content = serde_json::to_value(structured).ok();
    result
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

impl Bridge {
    pub fn new(config: Config, paths: Paths, shutdown: watch::Receiver<bool>) -> Self {
        Self {
            config: Arc::new(config),
            paths: Arc::new(paths),
            state_dir: state_dir().ok(),
            shutdown,
            active: Arc::new(AtomicUsize::new(0)),
            tool_router: Self::chatgpt_router() + Self::flow_router(),
            prompt_router: Self::prompt_router(),
        }
    }

    /// Races `work` against the client's cancel and the shutdown signal. The losing future is
    /// dropped before this returns: its `BrowserSession` and `ProfileLock` drops kill the
    /// Chrome process group and free the lock.
    async fn cancellable<T>(
        &self,
        ctx: &RequestContext<RoleServer>,
        work: impl Future<Output = Result<T, FlowError>>,
    ) -> Result<T, FlowError> {
        let mut shutdown = self.shutdown.clone();
        let signalled = async move {
            if shutdown.wait_for(|stop| *stop).await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        let finished = {
            tokio::pin!(work);
            tokio::select! {
                result = &mut work => Some(result),
                () = ctx.ct.cancelled() => None,
                () = signalled => None,
            }
        };
        finished.unwrap_or_else(|| {
            Err(FlowError::new(
                ErrorKind::Cancelled,
                "cancelado: a chamada foi interrompida",
            ))
        })
    }
}

#[tool_handler(router = self.tool_router)]
#[prompt_handler(router = self.prompt_router)]
impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_prompts()
                .build(),
        )
        .with_server_info(Implementation::new(
            "azam-images-bridge",
            env!("CARGO_PKG_VERSION"),
        ))
        .with_instructions(INSTRUCTIONS)
    }
}

/// Why `serve` returned.
#[derive(Debug, PartialEq, Eq)]
pub enum ServeEnd {
    /// The client closed stdio.
    Closed,
    /// SIGTERM/SIGINT: the active call was cancelled and cleaned up. The caller must exit
    /// the process: tokio's stdin read would otherwise block the runtime shutdown.
    Signalled,
}

/// Serves MCP over stdio until the client closes the connection or SIGTERM/SIGINT arrives
/// (then the active call is cancelled and given `SHUTDOWN_GRACE` to clean up). Either way, the
/// warm NanoBanana browser is closed on the way out unless a call in another process uses it
/// (ADR 0012).
pub async fn serve(config: Config, paths: Paths) -> Result<ServeEnd, String> {
    let (stop, shutdown) = watch::channel(false);
    let (flow_paths, flow_idle) = (paths.flow(), config.flow_idle);
    let bridge = Bridge::new(config, paths, shutdown);
    let active = Arc::clone(&bridge.active);
    let mut terminate = signal(SignalKind::terminate())
        .map_err(|error| format!("não consegui ouvir SIGTERM: {error}"))?;
    let mut interrupt = signal(SignalKind::interrupt())
        .map_err(|error| format!("não consegui ouvir SIGINT: {error}"))?;
    let service = bridge
        .serve(stdio())
        .await
        .map_err(|error| format!("falha ao iniciar o servidor MCP: {error}"))?;
    let closer = browser::spawn_idle_closer(flow_paths.clone(), flow_idle);
    // Kept pinned (not consumed by the select) so the service stays alive during cleanup.
    let waiting = service.waiting();
    tokio::pin!(waiting);
    let end = tokio::select! {
        result = &mut waiting => result
            .map(|_| ServeEnd::Closed)
            .map_err(|error| format!("servidor MCP encerrou com erro: {error}")),
        _ = terminate.recv() => Ok(drain(&stop, &active).await),
        _ = interrupt.recv() => Ok(drain(&stop, &active).await),
    };
    if let Some(closer) = closer {
        closer.abort();
    }
    browser::close_on_exit(&flow_paths).await;
    end
}

async fn drain(stop: &watch::Sender<bool>, active: &AtomicUsize) -> ServeEnd {
    let _ = stop.send(true);
    let end = Instant::now() + SHUTDOWN_GRACE;
    while active.load(Ordering::SeqCst) > 0 && Instant::now() < end {
        sleep(Duration::from_millis(50)).await;
    }
    ServeEnd::Signalled
}

#[cfg(test)]
pub(super) mod schema_check {
    //! Output-schema checker shared by the tool tests (no jsonschema crate in the lock).

    use rmcp::{handler::server::common::schema_for_output, schemars};
    use serde_json::Value;

    /// Required keys present, no key the schema does not list, and each declared primitive
    /// type matches.
    pub fn assert_matches_schema(value: &Value, schema: &Value, at: &str) {
        let types = |schema: &Value| -> Vec<String> {
            match &schema["type"] {
                Value::String(one) => vec![one.clone()],
                Value::Array(many) => many
                    .iter()
                    .filter_map(|t| t.as_str().map(str::to_owned))
                    .collect(),
                _ => Vec::new(),
            }
        };
        let kind = match value {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "integer",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        };
        let declared = types(schema);
        assert!(
            declared.is_empty() || declared.iter().any(|t| t == kind),
            "{at}: {kind} vs {declared:?}"
        );
        if let (Some(object), Some(properties)) =
            (value.as_object(), schema["properties"].as_object())
        {
            for required in schema["required"].as_array().into_iter().flatten() {
                assert!(
                    object.contains_key(required.as_str().unwrap()),
                    "{at}: missing {required}"
                );
            }
            for (key, inner) in object {
                let sub = properties
                    .get(key)
                    .unwrap_or_else(|| panic!("{at}: unexpected {key}"));
                assert_matches_schema(inner, sub, &format!("{at}.{key}"));
            }
        }
        if let (Some(items), Some(item_schema)) = (value.as_array(), schema.get("items")) {
            for (index, item) in items.iter().enumerate() {
                assert_matches_schema(item, item_schema, &format!("{at}[{index}]"));
            }
        }
    }

    /// Replaces `$ref`s to `$defs` so the checker above can walk them.
    fn inline_refs(schema: &Value, defs: &Value) -> Value {
        match schema {
            Value::Object(map) => {
                if let Some(target) = map.get("$ref").and_then(|r| r.as_str()) {
                    let name = target.rsplit('/').next().unwrap();
                    return inline_refs(&defs[name], defs);
                }
                map.iter()
                    .map(|(k, v)| (k.clone(), inline_refs(v, defs)))
                    .collect()
            }
            Value::Array(items) => items.iter().map(|v| inline_refs(v, defs)).collect(),
            other => other.clone(),
        }
    }

    pub fn output_schema_of<T: schemars::JsonSchema + std::any::Any>() -> Value {
        let schema = Value::Object((*schema_for_output::<T>()).clone());
        inline_refs(&schema, &schema["$defs"].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    pub(super) fn image(name: &str, bytes_len: usize) -> SavedImage {
        SavedImage {
            path: PathBuf::from(format!("/out/{name}")),
            mime: "image/png",
            bytes_len,
            data: vec![0x89; bytes_len.min(16)],
            dimensions: Some((32, 32)),
            output_path: None,
        }
    }

    #[test]
    fn image_lines_mark_copies_and_oversize() {
        let mut copied = image("1-2-1.png", 10);
        copied.output_path = Some(PathBuf::from("/tmp/dest/gato.png"));
        assert_eq!(
            image_line(&copied),
            "/out/1-2-1.png (image/png, 10 bytes) [cópia: /tmp/dest/gato.png]"
        );
        let big = image_line(&image("b.png", MAX_IMAGE_BYTES + 1));
        assert!(big.ends_with(OVERSIZE_WARNING), "{big}");
        let output = ImageOutput::of(&copied);
        assert_eq!(output.copy_path.as_deref(), Some("/tmp/dest/gato.png"));
        assert_eq!(
            (output.width, output.height, output.bytes),
            (Some(32), Some(32), 10)
        );
    }

    #[test]
    fn only_small_images_become_image_blocks() {
        let images = vec![image("a.png", 10), image("b.png", MAX_IMAGE_BYTES + 1)];
        let result = image_result("x".into(), &images, serde_json::json!({"ok": true}));
        assert_ne!(result.is_error, Some(true));
        assert_eq!(result.content.len(), 2, "text + one image");
        assert!(result.content[0].as_text().is_some());
        assert!(matches!(result.content[1], ContentBlock::Image(_)));
        assert_eq!(result.structured_content.unwrap()["ok"], true);
    }

    #[test]
    fn failures_keep_the_text_and_add_ids_in_structured_content() {
        let mut error = FlowError::new(ErrorKind::SendIgnored, "o ChatGPT não aceitou a mensagem");
        error.artifact = Some(PathBuf::from("/s/artifacts/c1"));
        let result = generate_error(&error, "c1");
        assert_eq!(result.is_error, Some(true));
        assert_eq!(
            result.content[0].as_text().unwrap().text,
            "o ChatGPT não aceitou a mensagem (call_id c1, artefatos: /s/artifacts/c1)"
        );
        let structured = result.structured_content.unwrap();
        assert_eq!(structured["call_id"], "c1");
        assert_eq!(structured["error_kind"], "send_ignored");
        assert_eq!(structured["artifacts_dir"], "/s/artifacts/c1");
        let bare = generate_error(&FlowError::new(ErrorKind::Validation, "x"), "c2");
        assert!(bare.structured_content.unwrap()["artifacts_dir"].is_null());
    }

    #[test]
    fn errors_are_tool_errors_and_status_is_shared() {
        let result = tool_error("boom");
        assert_eq!(result.is_error, Some(true));
        assert_eq!(result.content[0].as_text().unwrap().text, "boom");
        let status = Mutex::new(String::new());
        set_status(&status, "gerando…");
        assert_eq!(*status.lock().unwrap(), "gerando…");
    }

    #[test]
    fn info_names_the_server_and_enables_tools_and_prompts() {
        let (_stop, shutdown) = watch::channel(false);
        let bridge = Bridge::new(
            Config::from_env().unwrap_or_else(|_| unreachable!("default config")),
            Paths::from_home(std::path::Path::new("/tmp/azam-test-unused")),
            shutdown,
        );
        let info = bridge.get_info();
        assert_eq!(info.server_info.name, "azam-images-bridge");
        assert!(info.capabilities.tools.is_some());
        assert!(info.capabilities.prompts.is_some());
        assert!(info.instructions.is_some());
        let tools: Vec<String> = bridge
            .tool_router
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string())
            .collect();
        for name in [
            "generate_image",
            "bridge_status",
            "generate_image_nanobanana",
            "nanobanana_status",
        ] {
            assert!(tools.iter().any(|tool| tool == name), "{name} in {tools:?}");
        }
        assert_eq!(bridge.prompt_router.list_all().len(), 3);
    }
}
