//! MCP stdio server with one tool, `generate_image`. stdout belongs to the protocol: logs go to
//! stderr (see `init_logging` in `main.rs`).

use crate::{
    browser::{lock_profile, BrowserSession},
    chatgpt::Generated,
    config::{self, Config, Paths, MAX_IMAGE_BYTES},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rmcp::{
    handler::server::wrapper::Parameters,
    model::{
        CallToolResult, ContentBlock, Implementation, ProgressNotificationParam, ProgressToken,
        RequestMetaObject, ServerCapabilities, ServerConfig,
    },
    schemars, tool, tool_handler, tool_router,
    transport::stdio,
    Peer, RoleServer, ServerHandler, ServiceExt,
};
use serde::Deserialize;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    task::JoinHandle,
    time::{sleep, Instant},
};

/// Progress notifications go out at least this often while a call runs (AC6).
const PROGRESS_EVERY: Duration = Duration::from_secs(10);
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
}

pub struct Bridge {
    config: Arc<Config>,
    paths: Arc<Paths>,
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
            let line = format!(
                "{} ({}, {} bytes)",
                image.path.display(),
                image.mime,
                image.bytes_len
            );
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
    pub fn new(config: Config, paths: Paths) -> Self {
        Self {
            config: Arc::new(config),
            paths: Arc::new(paths),
        }
    }

    /// Profile lock (counted inside the deadline: a queue, then "ocupado") → Chrome → flow.
    /// The browser is dropped before the lock is released.
    async fn run(
        &self,
        prompt: &str,
        timeout: Duration,
        status: &Mutex<String>,
    ) -> Result<Generated, String> {
        let set_status = |text: &str| {
            if let Ok(mut current) = status.lock() {
                *current = text.to_owned();
            }
        };
        let deadline = Instant::now() + timeout;
        set_status("esperando o perfil do Chrome…");
        let _lock = lock_profile(&self.paths, deadline).await?;
        let mut session = BrowserSession::new(&self.config, &self.paths);
        session
            .generate(prompt, deadline, timeout, set_status)
            .await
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
        meta: RequestMetaObject,
        peer: Peer<RoleServer>,
    ) -> CallToolResult {
        // Validation precedes any Chrome launch (AC7).
        let (prompt, timeout) = match config::validate_request(&args.prompt, args.timeout_seconds) {
            Ok(request) => request,
            Err(message) => return tool_error(message),
        };
        let status = Arc::new(Mutex::new(String::new()));
        let _heartbeat = meta
            .get_progress_token()
            .map(|token| Heartbeat::start(peer, token, Arc::clone(&status)));
        match self.run(&prompt, timeout, &status).await {
            Ok(generated) => success_result(&generated),
            Err(message) => tool_error(message),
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

/// Serves MCP over stdio until the client closes the connection.
pub async fn serve(config: Config, paths: Paths) -> Result<(), String> {
    let service = Bridge::new(config, paths)
        .serve(stdio())
        .await
        .map_err(|error| format!("falha ao iniciar o servidor MCP: {error}"))?;
    service
        .waiting()
        .await
        .map_err(|error| format!("servidor MCP encerrou com erro: {error}"))?;
    Ok(())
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
        };
        let text = summary_text(&generated);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "/out/1-2-1.png (image/png, 10 bytes)");
        assert!(lines[1].starts_with("/out/1-2-2.png (image/png, 8388609 bytes)"));
        assert!(lines[1].ends_with("imagem maior que 8 MB: só o path"));
        assert_eq!(lines[2], "chat: https://chatgpt.com/c/abc");
    }

    #[test]
    fn only_small_images_become_image_blocks() {
        let generated = Generated {
            chat_url: "u".to_owned(),
            images: vec![image("a.png", 10), image("b.png", MAX_IMAGE_BYTES + 1)],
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
        let bridge = Bridge::new(
            Config::from_env().unwrap_or_else(|_| unreachable!("default config")),
            Paths::from_home(std::path::Path::new("/tmp/azam-test-unused")),
        );
        let info = bridge.get_info();
        assert_eq!(info.server_info.name, "azam-images-bridge");
        assert!(info.capabilities.tools.is_some());
        assert!(info.instructions.is_some());
    }
}
