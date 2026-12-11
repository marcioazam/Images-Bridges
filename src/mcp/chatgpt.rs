//! GPT tools: `generate_image` (ChatGPT web, Create image) and `bridge_status`.

use super::{
    image_line, image_result, set_status, tool_error, ActiveCall, Bridge, Heartbeat, ImageOutput,
    UI_CHECK_TIMEOUT,
};
use crate::{
    browser::{lock_profile, BrowserSession},
    chatgpt::{allowed_roots, validate_options, Generated, ImageOptions, RawOptions},
    config, map,
    status::{self, StatusArgs, StatusOutput},
    telemetry::{
        calls::new_call_id,
        error::{ErrorKind, FlowError},
        trace::{root_span, CallGuard, StepRecorder},
    },
};
use rmcp::{
    handler::server::{common::schema_for_output, wrapper::Parameters},
    model::{CallToolResult, ContentBlock},
    schemars,
    service::RequestContext,
    tool, tool_router, RoleServer,
};
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::time::Instant;
use tracing::Instrument;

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

impl GenerateOutput {
    fn new(generated: &Generated, call_id: &str, duration_ms: u64) -> Self {
        Self {
            call_id: call_id.to_owned(),
            chat_url: generated.chat_url.clone(),
            reasoning_effort: generated.reasoning_effort.to_owned(),
            duration_ms,
            images: generated.images.iter().map(ImageOutput::of).collect(),
        }
    }
}

/// One line per image and the chat URL.
fn summary_text(generated: &Generated) -> String {
    let mut lines: Vec<String> = generated.images.iter().map(image_line).collect();
    lines.push(format!("chat: {}", generated.chat_url));
    lines.join("\n")
}

/// Text first, then one `image` block per file within `MAX_IMAGE_BYTES`, plus the
/// `structuredContent` of `GenerateOutput`.
fn success_result(generated: &Generated, call_id: &str, duration_ms: u64) -> CallToolResult {
    image_result(
        summary_text(generated),
        &generated.images,
        GenerateOutput::new(generated, call_id, duration_ms),
    )
}

impl Bridge {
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
        let deadline = Instant::now() + timeout;
        set_status(status, "esperando o perfil do Chrome…");
        let _lock = steps
            .run("lock", lock_profile(&self.paths, deadline))
            .await?;
        let mut session = BrowserSession::new(&self.config, &self.paths).with_steps(steps.clone());
        let artifacts = self.state_dir.as_deref().map(|dir| (call_id, dir));
        session
            .generate(
                prompt,
                options,
                deadline,
                timeout,
                |text| set_status(status, text),
                artifacts,
            )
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
        let _heartbeat = Heartbeat::for_call(ctx, &status);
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
}

#[tool_router(router = chatgpt_router, vis = "pub(super)")]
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
                success_result(&generated, &call_id, super::elapsed_ms(started))
            }
            Err(error) => {
                guard.finish(Some(error.kind), 0);
                span.record("outcome", error.kind.as_str());
                span.record("error.type", error.kind.as_str());
                super::generate_error(&error, &call_id)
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
            "generate_image",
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MAX_IMAGE_BYTES;
    use crate::mcp::{
        schema_check::{assert_matches_schema, output_schema_of},
        tests::image,
    };
    use std::path::PathBuf;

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
}
