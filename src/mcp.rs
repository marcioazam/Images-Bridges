//! MCP stdio server with two tools, `generate_image` and `bridge_status`. stdout belongs to the
//! protocol: logs go to stderr (see `init_logging` in `main.rs`).

use crate::{
    browser::{lock_profile, BrowserSession},
    chatgpt::{allowed_roots, validate_options, Generated, ImageOptions, RawOptions},
    config::{self, Config, Paths, MAX_IMAGE_BYTES},
    map,
    status::{self, StatusArgs, StatusOutput},
    telemetry::{
        artifacts::with_call_suffix,
        calls::{new_call_id, state_dir},
        error::{ErrorKind, FlowError},
        trace::{root_span, CallGuard, StepRecorder},
    },
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rmcp::{
    handler::server::{common::schema_for_output, wrapper::Parameters},
    model::{
        CallToolResult, ContentBlock, Implementation, ProgressNotificationParam, ProgressToken,
        ServerCapabilities, ServerConfig,
    },
    schemars,
    service::RequestContext,
    tool, tool_handler, tool_router,
    transport::stdio,
    Peer, RoleServer, ServerHandler, ServiceExt,
};
use serde::{Deserialize, Serialize};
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
use tracing::Instrument;

/// Progress notifications go out at least this often while a call runs (AC6).
const PROGRESS_EVERY: Duration = Duration::from_secs(10);
/// How long a signalled `serve` waits for the active call to close Chrome and write its line.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);
const OVERSIZE_WARNING: &str = "imagem maior que 8 MB: só o path";
/// `bridge_status` with `check_ui` gives the page this long (Chrome start included).
const UI_CHECK_TIMEOUT: Duration = Duration::from_secs(90);
const INSTRUCTIONS: &str = "Gera imagens pelo ChatGPT web (Create image) num Chrome dedicado e invisível (Xvfb), conta logada.
- generate_image: UMA chamada por imagem pedida; nunca em loop nem em lote (ToS do ChatGPT, risco de suspender a conta). Leva ~30–120 s (até ~8 min com esforço Alta); timeout_seconds 30–480 (padrão 300) inclui a fila do perfil; `ocupado` = outra geração em curso.
- Opções: prompt até 4000 caracteres; reference_images 1–4 (PNG/JPEG/WebP até 20 MB, caminhos absolutos em $HOME ou /tmp); aspect_ratio 1:1, 2:3, 3:2, 3:4, 4:3, 9:16, 16:9 ou 21:9; transparent_background; conversation_url https://chatgpt.com/c/<id> (continua a conversa e baixa só as imagens novas); output_dir (absoluto, em $HOME ou /tmp) e filename (até 100 caracteres, sem / nem .., extensão de imagem ignorada) guardam também uma cópia.
- Arquivos: originais em ~/.local/share/azam-images-bridge/out/ (AZAM_IMAGES_HOME), cópias em output_dir; logs, calls.jsonl e artefatos de erro em ~/.local/state/azam-images-bridge/ (XDG_STATE_HOME). O erro traz call_id e a pasta de artefatos.
- Antes de diagnosticar uma falha chame bridge_status (check_ui: true mapeia a UI sem gerar nada). Histórico e taxas: `azam-images-bridge report --since 24h [--json]`.";

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct GenerateImageArgs {
    #[schemars(description = "O que desenhar; até 4000 caracteres")]
    pub prompt: String,
    #[schemars(
        description = "Prazo total em segundos, incluindo a fila do perfil (30–480, padrão 300)"
    )]
    pub timeout_seconds: Option<u64>,
    #[schemars(
        description = "De 1 a 4 imagens de referência (caminhos absolutos em $HOME ou /tmp; PNG, JPEG ou WebP, até 20 MB cada)"
    )]
    pub reference_images: Option<Vec<String>>,
    #[schemars(description = "Proporção: 1:1, 2:3, 3:2, 3:4, 4:3, 9:16, 16:9 ou 21:9")]
    pub aspect_ratio: Option<String>,
    #[schemars(description = "Pede fundo transparente (PNG com alfa)")]
    pub transparent_background: Option<bool>,
    #[schemars(
        description = "Continua uma conversa existente: https://chatgpt.com/c/<id>; baixa só as imagens novas"
    )]
    pub conversation_url: Option<String>,
    #[schemars(
        description = "Pasta absoluta (em $HOME ou /tmp; criada se faltar) que também recebe uma cópia das imagens"
    )]
    pub output_dir: Option<String>,
    #[schemars(
        description = "Nome da cópia em output_dir, sem `/` nem `..` (até 100 caracteres); uma extensão de imagem (.png/.jpg/.jpeg/.webp) é ignorada: a do arquivo vem do tipo da imagem"
    )]
    pub filename: Option<String>,
}

impl GenerateImageArgs {
    fn raw_options(&self) -> RawOptions {
        RawOptions {
            reference_images: self.reference_images.clone(),
            aspect_ratio: self.aspect_ratio.clone(),
            transparent_background: self.transparent_background,
            conversation_url: self.conversation_url.clone(),
            output_dir: self.output_dir.clone(),
            filename: self.filename.clone(),
        }
    }
}

/// `structuredContent` of a successful `generate_image` (SOTA-AC16).
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct GenerateOutput {
    pub call_id: String,
    pub chat_url: String,
    /// "high" | "unavailable"
    pub reasoning_effort: String,
    pub duration_ms: u64,
    pub images: Vec<ImageOutput>,
}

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

/// `structuredContent` of a failed call: the same ids the error text ends with.
#[derive(Debug, Serialize)]
struct ErrorOutput<'a> {
    call_id: &'a str,
    error_kind: &'a str,
    artifacts_dir: Option<String>,
}

impl GenerateOutput {
    fn new(generated: &Generated, call_id: &str, duration_ms: u64) -> Self {
        Self {
            call_id: call_id.to_owned(),
            chat_url: generated.chat_url.clone(),
            reasoning_effort: generated.reasoning_effort.to_owned(),
            duration_ms,
            images: generated
                .images
                .iter()
                .map(|image| ImageOutput {
                    path: image.path.display().to_string(),
                    copy_path: image
                        .output_path
                        .as_ref()
                        .map(|copy| copy.display().to_string()),
                    mime: image.mime.to_owned(),
                    bytes: image.bytes_len as u64,
                    width: image.dimensions.map(|(width, _)| width),
                    height: image.dimensions.map(|(_, height)| height),
                })
                .collect(),
        }
    }
}

pub struct Bridge {
    config: Arc<Config>,
    paths: Arc<Paths>,
    state_dir: Option<PathBuf>,
    /// Turns true when `serve` got SIGTERM/SIGINT: the active call cancels itself.
    shutdown: watch::Receiver<bool>,
    active: Arc<AtomicUsize>,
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
}

impl Drop for Heartbeat {
    fn drop(&mut self) {
        self.0.abort();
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

/// One line per image (`<path> (<mime>, <bytes> bytes)`, plus a warning when it is too large
/// to inline) and the chat URL.
fn summary_text(generated: &Generated) -> String {
    let mut lines: Vec<String> = generated
        .images
        .iter()
        .map(|image| {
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
        })
        .collect();
    lines.push(format!("chat: {}", generated.chat_url));
    lines.join("\n")
}

/// Text first, then one `image` block per file within `MAX_IMAGE_BYTES`, plus the
/// `structuredContent` of `GenerateOutput`.
fn success_result(generated: &Generated, call_id: &str, duration_ms: u64) -> CallToolResult {
    let mut content = vec![ContentBlock::text(summary_text(generated))];
    content.extend(
        generated
            .images
            .iter()
            .filter(|image| image.bytes_len <= MAX_IMAGE_BYTES)
            .map(|image| ContentBlock::image(STANDARD.encode(&image.data), image.mime)),
    );
    let mut result = CallToolResult::success(content);
    result.structured_content =
        serde_json::to_value(GenerateOutput::new(generated, call_id, duration_ms)).ok();
    result
}

impl Bridge {
    pub fn new(config: Config, paths: Paths, shutdown: watch::Receiver<bool>) -> Self {
        Self {
            config: Arc::new(config),
            paths: Arc::new(paths),
            state_dir: state_dir().ok(),
            shutdown,
            active: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Profile lock (counted inside the deadline: a queue, then "ocupado") → Chrome → flow.
    /// The browser is dropped before the lock is released.
    async fn run(
        &self,
        prompt: &str,
        options: &ImageOptions,
        timeout: Duration,
        status: &Mutex<String>,
        steps: &StepRecorder,
        call_id: &str,
    ) -> Result<Generated, FlowError> {
        let set_status = |text: &str| {
            if let Ok(mut current) = status.lock() {
                *current = text.to_owned();
            }
        };
        let deadline = Instant::now() + timeout;
        set_status("esperando o perfil do Chrome…");
        let _lock = steps
            .run("lock", lock_profile(&self.paths, deadline))
            .await?;
        let mut session = BrowserSession::new(&self.config, &self.paths).with_steps(steps.clone());
        let artifacts = self.state_dir.as_deref().map(|dir| (call_id, dir));
        session
            .generate(prompt, options, deadline, timeout, set_status, artifacts)
            .await
    }

    /// Validates, then races the work against the client's cancel and the shutdown signal.
    /// The losing work future is dropped before this returns: its `BrowserSession` and
    /// `ProfileLock` drops kill the Chrome process group and free the lock.
    async fn call(
        &self,
        ctx: &RequestContext<RoleServer>,
        args: &GenerateImageArgs,
        call_id: &str,
        steps: &StepRecorder,
    ) -> Result<Generated, FlowError> {
        // Everything is checked before the lock and Chrome (SOTA-AC10).
        let (prompt, timeout, options) = steps.time("validate", || {
            let validated = || {
                let (prompt, timeout) =
                    config::validate_request(&args.prompt, args.timeout_seconds)?;
                let options = validate_options(&args.raw_options(), &allowed_roots())?;
                Ok::<_, String>((prompt, timeout, options))
            };
            validated().map_err(|message| FlowError::new(ErrorKind::Validation, message))
        })?;
        let status = Arc::new(Mutex::new(String::new()));
        let _heartbeat = ctx
            .meta
            .get_progress_token()
            .map(|token| Heartbeat::start(ctx.peer.clone(), token, Arc::clone(&status)));
        self.cancellable(
            ctx,
            self.run(&prompt, &options, timeout, &status, steps, call_id),
        )
        .await
    }

    /// Home page mapped like `map`: one lock try (busy → error), Chrome on the dedicated
    /// display, no click, no typing. Chrome and the lock are released before this returns.
    async fn check_ui(&self) -> Result<serde_json::Map<String, serde_json::Value>, FlowError> {
        let _lock = lock_profile(&self.paths, Instant::now()).await?;
        let mut session = BrowserSession::new(&self.config, &self.paths);
        let located = tokio::time::timeout(UI_CHECK_TIMEOUT, async {
            map::load_home(&mut session).await?;
            Ok::<_, FlowError>(map::locate_all(&session).await?)
        })
        .await;
        session.close();
        located.unwrap_or_else(|_| {
            Err(FlowError::new(
                ErrorKind::Timeout,
                "timeout: a página não respondeu ao mapa da UI",
            ))
        })
    }

    /// Races `work` against the client's cancel and the shutdown signal. The losing future is
    /// dropped before this returns.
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

#[tool_router]
impl Bridge {
    #[tool(
        description = "Gera imagem pelo ChatGPT web (Create image) num Chrome dedicado logado; salva o arquivo e devolve path + imagem (structuredContent: call_id, chat_url, reasoning_effort, duration_ms, images com path/copy_path/mime/bytes/width/height). Leva ~30–120 s; uma chamada por imagem, sem loops.",
        output_schema = schema_for_output::<GenerateOutput>()
    )]
    async fn generate_image(
        &self,
        Parameters(args): Parameters<GenerateImageArgs>,
        ctx: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let _active = ActiveCall::enter(&self.active);
        let call_id = new_call_id();
        let (span, trace_id) = root_span(
            "generate_image",
            &ctx.id.to_string(),
            &call_id,
            ctx.meta.get_traceparent(),
            ctx.meta.get_tracestate(),
        );
        // Declared after `_active` so the summary line is written before the call counts as done.
        let started = Instant::now();
        let mut guard = CallGuard::new(&call_id, &span, &args.prompt, self.state_dir.clone())
            .with_trace_id(trace_id);
        let steps = guard.steps();
        let result = self
            .call(&ctx, &args, &call_id, &steps)
            .instrument(span.clone())
            .await;
        match result {
            Ok(generated) => {
                guard.finish(None, generated.images.len());
                span.record("outcome", "ok");
                let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                success_result(&generated, &call_id, elapsed)
            }
            Err(error) => {
                guard.finish(Some(error.kind), 0);
                span.record("outcome", error.kind.as_str());
                span.record("error.type", error.kind.as_str());
                generate_error(&error, &call_id)
            }
        }
    }

    #[tool(
        description = "Estado do bridge, só leitura: versão, Xvfb, perfil, lock, login conhecido, última chamada e contagem de 24 h. check_ui: true abre o Chrome no Xvfb e diz que estratégia acha cada elemento do ChatGPT (sem clicar, digitar nem enviar). Use antes de diagnosticar falhas.",
        annotations(read_only_hint = true),
        output_schema = schema_for_output::<StatusOutput>()
    )]
    async fn bridge_status(
        &self,
        Parameters(args): Parameters<StatusArgs>,
        ctx: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let _active = ActiveCall::enter(&self.active);
        let mut output = status::snapshot(
            &self.config,
            &self.paths,
            self.state_dir.as_deref(),
            jiff::Timestamp::now(),
        )
        .await;
        if args.check_ui.unwrap_or(false) {
            match self.cancellable(&ctx, self.check_ui()).await {
                Ok(elements) => output.ui = Some(status::ui_summary(&elements)),
                Err(error) => {
                    return tool_error(format!(
                        "bridge_status check_ui ({}): {}",
                        error.kind.as_str(),
                        error.message
                    ));
                }
            }
        }
        let text = serde_json::to_string_pretty(&output).unwrap_or_default();
        let mut result = CallToolResult::success(vec![ContentBlock::text(text)]);
        result.structured_content = serde_json::to_value(&output).ok();
        result
    }
}

#[tool_handler]
impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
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
/// (then the active call is cancelled and given `SHUTDOWN_GRACE` to clean up).
pub async fn serve(config: Config, paths: Paths) -> Result<ServeEnd, String> {
    let (stop, shutdown) = watch::channel(false);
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
    // Kept pinned (not consumed by the select) so the service stays alive during cleanup.
    let waiting = service.waiting();
    tokio::pin!(waiting);
    tokio::select! {
        result = &mut waiting => {
            result.map_err(|error| format!("servidor MCP encerrou com erro: {error}"))?;
            Ok(ServeEnd::Closed)
        }
        _ = terminate.recv() => Ok(drain(&stop, &active).await),
        _ = interrupt.recv() => Ok(drain(&stop, &active).await),
    }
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
mod tests {
    use super::*;
    use crate::chatgpt::SavedImage;
    use std::path::PathBuf;

    fn image(name: &str, bytes_len: usize) -> SavedImage {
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
    fn summary_lists_each_image_and_the_chat() {
        let generated = Generated {
            chat_url: "https://chatgpt.com/c/abc".to_owned(),
            images: vec![
                image("1-2-1.png", 10),
                image("1-2-2.png", MAX_IMAGE_BYTES + 1),
            ],
            reasoning_effort: "high",
        };
        let text = summary_text(&generated);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "/out/1-2-1.png (image/png, 10 bytes)");
        assert!(lines[1].starts_with("/out/1-2-2.png (image/png, 8388609 bytes)"));
        assert!(lines[1].ends_with("imagem maior que 8 MB: só o path"));
        assert_eq!(lines[2], "chat: https://chatgpt.com/c/abc");
    }

    #[test]
    fn summary_marks_the_copy_in_output_dir() {
        let mut copied = image("1-2-1.png", 10);
        copied.output_path = Some(PathBuf::from("/tmp/dest/gato.png"));
        let generated = Generated {
            chat_url: "u".to_owned(),
            images: vec![copied],
            reasoning_effort: "unavailable",
        };
        assert_eq!(
            summary_text(&generated).lines().next().unwrap(),
            "/out/1-2-1.png (image/png, 10 bytes) [cópia: /tmp/dest/gato.png]"
        );
    }

    #[test]
    fn only_small_images_become_image_blocks() {
        let generated = Generated {
            chat_url: "u".to_owned(),
            images: vec![image("a.png", 10), image("b.png", MAX_IMAGE_BYTES + 1)],
            reasoning_effort: "high",
        };
        let result = success_result(&generated, "call-1", 1234);
        assert_ne!(result.is_error, Some(true));
        assert_eq!(result.content.len(), 2, "text + one image");
        assert!(result.content[0].as_text().is_some());
        assert!(matches!(result.content[1], ContentBlock::Image(_)));
    }

    /// Checks `value` against the generated output schema: required keys present, no key the
    /// schema does not list, and each declared primitive type matches (no jsonschema crate in
    /// the lock).
    fn assert_matches_schema(value: &serde_json::Value, schema: &serde_json::Value, at: &str) {
        let types = |schema: &serde_json::Value| -> Vec<String> {
            match &schema["type"] {
                serde_json::Value::String(one) => vec![one.clone()],
                serde_json::Value::Array(many) => many
                    .iter()
                    .filter_map(|t| t.as_str().map(str::to_owned))
                    .collect(),
                _ => Vec::new(),
            }
        };
        let kind = match value {
            serde_json::Value::Null => "null",
            serde_json::Value::Bool(_) => "boolean",
            serde_json::Value::Number(_) => "integer",
            serde_json::Value::String(_) => "string",
            serde_json::Value::Array(_) => "array",
            serde_json::Value::Object(_) => "object",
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
    fn inline_refs(schema: &serde_json::Value, defs: &serde_json::Value) -> serde_json::Value {
        match schema {
            serde_json::Value::Object(map) => {
                if let Some(target) = map.get("$ref").and_then(|r| r.as_str()) {
                    let name = target.rsplit('/').next().unwrap();
                    return inline_refs(&defs[name], defs);
                }
                map.iter()
                    .map(|(k, v)| (k.clone(), inline_refs(v, defs)))
                    .collect()
            }
            serde_json::Value::Array(items) => items.iter().map(|v| inline_refs(v, defs)).collect(),
            other => other.clone(),
        }
    }

    fn output_schema_of<T: schemars::JsonSchema + std::any::Any>() -> serde_json::Value {
        let schema = serde_json::Value::Object((*schema_for_output::<T>()).clone());
        inline_refs(&schema, &schema["$defs"].clone())
    }

    #[test]
    fn success_carries_structured_content_that_matches_the_output_schema() {
        let mut copied = image("a.png", 10);
        copied.output_path = Some(PathBuf::from("/tmp/dest/gato.png"));
        let mut unknown_size = image("b.png", MAX_IMAGE_BYTES + 1);
        unknown_size.dimensions = None;
        let generated = Generated {
            chat_url: "https://chatgpt.com/c/abc".to_owned(),
            images: vec![copied, unknown_size],
            reasoning_effort: "high",
        };
        let result = success_result(&generated, "call-1", 1234);
        let structured = result
            .structured_content
            .clone()
            .expect("structuredContent");
        assert_eq!(structured["call_id"], "call-1");
        assert_eq!(structured["chat_url"], "https://chatgpt.com/c/abc");
        assert_eq!(structured["reasoning_effort"], "high");
        assert_eq!(structured["duration_ms"], 1234);
        assert_eq!(structured["images"][0]["path"], "/out/a.png");
        assert_eq!(structured["images"][0]["copy_path"], "/tmp/dest/gato.png");
        assert_eq!(structured["images"][0]["mime"], "image/png");
        assert_eq!(structured["images"][0]["bytes"], 10);
        assert_eq!(structured["images"][0]["width"], 32);
        assert_eq!(structured["images"][0]["height"], 32);
        assert!(structured["images"][1]["copy_path"].is_null());
        assert!(structured["images"][1]["width"].is_null());
        let schema = output_schema_of::<GenerateOutput>();
        assert_eq!(schema["type"], "object");
        assert_matches_schema(&structured, &schema, "$");
        // The text and image blocks stay as before (AC8).
        assert!(result.content[0].as_text().is_some());
        assert!(matches!(result.content[1], ContentBlock::Image(_)));
    }

    #[test]
    fn the_checker_rejects_a_missing_or_extra_field() {
        let schema = output_schema_of::<GenerateOutput>();
        let bad = std::panic::catch_unwind(|| {
            assert_matches_schema(
                &serde_json::json!({"call_id": "x"}),
                &output_schema_of::<GenerateOutput>(),
                "$",
            );
        });
        assert!(bad.is_err(), "required fields are enforced");
        let extra = std::panic::catch_unwind(|| {
            let mut ok = serde_json::json!({"call_id":"x","chat_url":"u","reasoning_effort":"high","duration_ms":1,"images":[],"zzz":1});
            ok["zzz"] = serde_json::json!(1);
            assert_matches_schema(&ok, &output_schema_of::<GenerateOutput>(), "$");
        });
        assert!(extra.is_err(), "unknown fields are rejected");
        assert!(schema["required"].as_array().unwrap().len() >= 5);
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
    fn the_status_output_matches_its_schema() {
        let schema = output_schema_of::<StatusOutput>();
        let status = serde_json::to_value(StatusOutput {
            version: "1".into(),
            display: status::DisplayStatus {
                name: ":94".into(),
                active: true,
            },
            profile_exists: true,
            lock: "free".into(),
            login: "ok".into(),
            last_call: Some(status::LastCall {
                call_id: "c".into(),
                ts: "t".into(),
                outcome: "ok".into(),
                error_kind: None,
            }),
            calls_24h: status::Counts::default(),
            ui: Some(std::collections::BTreeMap::from([(
                "send".to_owned(),
                "css".to_owned(),
            )])),
        })
        .unwrap();
        assert_matches_schema(&status, &schema, "$");
    }

    #[test]
    fn errors_are_tool_errors() {
        let result = tool_error("boom");
        assert_eq!(result.is_error, Some(true));
        assert_eq!(result.content[0].as_text().unwrap().text, "boom");
    }

    #[test]
    fn info_names_the_server_and_enables_tools() {
        let (_stop, shutdown) = watch::channel(false);
        let bridge = Bridge::new(
            Config::from_env().unwrap_or_else(|_| unreachable!("default config")),
            Paths::from_home(std::path::Path::new("/tmp/azam-test-unused")),
            shutdown,
        );
        let info = bridge.get_info();
        assert_eq!(info.server_info.name, "azam-images-bridge");
        assert!(info.capabilities.tools.is_some());
        assert!(info.instructions.is_some());
    }
}
