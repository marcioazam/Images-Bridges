//! MCP stdio server with one tool, `generate_image`. stdout belongs to the protocol: logs go to
//! stderr (see `init_logging` in `main.rs`).

use crate::{
    browser::{lock_profile, BrowserSession},
    chatgpt::{allowed_roots, validate_options, Generated, ImageOptions, RawOptions},
    config::{self, Config, Paths, MAX_IMAGE_BYTES},
    telemetry::{
        artifacts::with_call_suffix,
        calls::{new_call_id, state_dir},
        error::{ErrorKind, FlowError},
        trace::{root_span, CallGuard, StepRecorder},
    },
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rmcp::{
    handler::server::wrapper::Parameters,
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
use serde::Deserialize;
use std::{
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
const INSTRUCTIONS: &str =
    "Gera imagens pelo ChatGPT web (Create image) num Chrome dedicado e logado. \
Use generate_image com um prompt; leva ~30–120 s. O arquivo fica salvo no path devolvido.";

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
        description = "Nome da cópia em output_dir, sem extensão, sem `/` nem `..` (até 100 caracteres)"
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

/// Text first, then one `image` block per file within `MAX_IMAGE_BYTES`.
fn success_result(generated: &Generated) -> CallToolResult {
    let mut content = vec![ContentBlock::text(summary_text(generated))];
    content.extend(
        generated
            .images
            .iter()
            .filter(|image| image.bytes_len <= MAX_IMAGE_BYTES)
            .map(|image| ContentBlock::image(STANDARD.encode(&image.data), image.mime)),
    );
    CallToolResult::success(content)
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
        let (prompt, timeout, options) = steps
            .time("validate", || {
                let (prompt, timeout) =
                    config::validate_request(&args.prompt, args.timeout_seconds)?;
                let options = validate_options(&args.raw_options(), &allowed_roots())?;
                Ok::<_, String>((prompt, timeout, options))
            })
            .map_err(|message| FlowError::new(ErrorKind::Validation, message))?;
        let status = Arc::new(Mutex::new(String::new()));
        let _heartbeat = ctx
            .meta
            .get_progress_token()
            .map(|token| Heartbeat::start(ctx.peer.clone(), token, Arc::clone(&status)));
        let mut shutdown = self.shutdown.clone();
        let signalled = async move {
            if shutdown.wait_for(|stop| *stop).await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        let finished = {
            let work = self.run(&prompt, &options, timeout, &status, steps, call_id);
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
        description = "Gera imagem pelo ChatGPT web (Create image) num Chrome dedicado logado; salva o arquivo e devolve path + imagem. Leva ~30–120 s."
    )]
    async fn generate_image(
        &self,
        Parameters(args): Parameters<GenerateImageArgs>,
        ctx: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let _active = ActiveCall::enter(&self.active);
        let call_id = new_call_id();
        let span = root_span(
            "generate_image",
            &ctx.id.to_string(),
            &call_id,
            ctx.meta.get_traceparent(),
            ctx.meta.get_tracestate(),
        );
        // Declared after `_active` so the summary line is written before the call counts as done.
        let mut guard = CallGuard::new(&call_id, &span, &args.prompt, self.state_dir.clone());
        let steps = guard.steps();
        let result = self
            .call(&ctx, &args, &call_id, &steps)
            .instrument(span.clone())
            .await;
        match result {
            Ok(generated) => {
                guard.finish(None, generated.images.len());
                span.record("outcome", "ok");
                success_result(&generated)
            }
            Err(error) => {
                guard.finish(Some(error.kind), 0);
                span.record("outcome", error.kind.as_str());
                span.record("error.type", error.kind.as_str());
                tool_error(with_call_suffix(
                    &error.message,
                    &call_id,
                    error.artifact.as_deref(),
                ))
            }
        }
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
        let result = success_result(&generated);
        assert_ne!(result.is_error, Some(true));
        assert_eq!(result.content.len(), 2, "text + one image");
        assert!(result.content[0].as_text().is_some());
        assert!(matches!(result.content[1], ContentBlock::Image(_)));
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
