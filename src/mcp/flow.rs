//! NanoBanana tools: `generate_image_nanobanana` (Google Flow) and `nanobanana_status`.

use super::{
    image_line, image_result, set_status, tool_error, ActiveCall, Bridge, Heartbeat, ImageOutput,
    UI_CHECK_TIMEOUT,
};
use crate::{
    browser::{lock_profile, warm_browser_status, BrowserSession, WarmBrowser},
    chatgpt::allowed_roots,
    config,
    flow::{self, FlowGenerated, RawFlowOptions, SlashProbe},
    status::{self, StatusOutput},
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
use serde_json::Value;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::time::Instant;
use tracing::Instrument;

const TOOL: &str = "generate_image_nanobanana";

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NanoBananaArgs {
    #[schemars(
        description = "Descrição da cena em frases (sujeito, ação, cenário, estilo, luz, câmera, texto literal entre aspas); até 4000 caracteres"
    )]
    pub prompt: String,
    #[schemars(
        description = "Modelo: nano-banana-3 (padrão, melhor qualidade, 1k/2k e raciocínio), nano-banana-2.1 (raciocínio), nano-banana-2-lite (rápido) ou nano-banana-pro",
        extend("enum" = ["nano-banana-3", "nano-banana-2.1", "nano-banana-2-lite", "nano-banana-pro"])
    )]
    pub model: Option<String>,
    #[schemars(
        description = "Proporção (padrão 1:1)",
        extend("enum" = ["1:1", "16:9", "9:16", "4:3", "3:4", "3:2", "2:3", "5:4", "4:5", "21:9", "4:1", "1:4", "8:1", "1:8"])
    )]
    pub aspect_ratio: Option<String>,
    #[schemars(
        description = "Resolução gerada, só no nano-banana-3 (padrão 2k)",
        extend("enum" = ["1k", "2k"])
    )]
    pub resolution: Option<String>,
    #[schemars(
        description = "Nível de raciocínio, só no nano-banana-3 e no 2.1 (padrão high)",
        extend("enum" = ["low", "medium", "high"])
    )]
    pub reasoning: Option<String>,
    #[schemars(
        description = "Quantas variações gerar de uma vez, 1–4 (padrão 1)",
        range(min = 1, max = 4)
    )]
    pub count: Option<u64>,
    #[schemars(
        description = "Arquivo baixado: original (padrão) ou upscale 2k/4k feito pelo Flow (~10 s a mais por imagem)",
        extend("enum" = ["original", "2k", "4k"])
    )]
    pub download: Option<String>,
    #[schemars(
        description = "De 1 a 4 imagens de referência (caminhos absolutos em $HOME ou /tmp; PNG, JPEG ou WebP, até 20 MB cada): personagem, produto, estilo ou a imagem a editar"
    )]
    pub reference_images: Option<Vec<String>>,
    #[schemars(
        description = "Pasta absoluta (em $HOME ou /tmp; criada se faltar) que também recebe uma cópia das imagens"
    )]
    pub output_dir: Option<String>,
    #[schemars(
        description = "Nome da cópia em output_dir, sem `/` nem `..` (até 100 caracteres); com várias imagens ganha -1, -2…"
    )]
    pub filename: Option<String>,
    #[schemars(
        description = "Prazo total em segundos, incluindo a fila do perfil (30–480, padrão 300)"
    )]
    pub timeout_seconds: Option<u64>,
}

impl NanoBananaArgs {
    fn raw_options(&self) -> RawFlowOptions {
        RawFlowOptions {
            model: self.model.clone(),
            aspect_ratio: self.aspect_ratio.clone(),
            resolution: self.resolution.clone(),
            reasoning: self.reasoning.clone(),
            count: self.count,
            download: self.download.clone(),
            reference_images: self.reference_images.clone(),
            output_dir: self.output_dir.clone(),
            filename: self.filename.clone(),
        }
    }
}

/// `structuredContent` of a successful `generate_image_nanobanana`.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct NanoBananaOutput {
    pub call_id: String,
    pub project_url: String,
    /// Model as Flow shows it, e.g. "Nano Banana 3".
    pub model: String,
    pub aspect_ratio: String,
    /// "1k" | "2k"; null when the model has no resolution control.
    pub resolution: Option<String>,
    /// "low" | "medium" | "high"; null when the model has no reasoning control.
    pub reasoning: Option<String>,
    pub count: u8,
    /// "original" | "2k" | "4k"
    pub download: String,
    /// Flow's cost line at send time, e.g. "A geração vai usar 0 créditos".
    pub credits: Option<String>,
    /// Flow media id per image (same order as `images`).
    pub media_ids: Vec<String>,
    /// Title Flow gave each image, when the menu download ran.
    pub titles: Vec<Option<String>>,
    pub duration_ms: u64,
    pub images: Vec<ImageOutput>,
    /// Agent composer only (Flow redesign): `mode` (the agent button's label), `confirm` (always null since
    /// stage 2c: a generation no longer opens the agent dialog), `command` ("/image"), `transcript` (path of
    /// agent_transcript.txt or null) and `messages` (last ≤10, `{role: "user"|"agent"|null, text}`); null on the
    /// legacy composer.
    pub agent: Option<Value>,
    /// pt-BR, only when what Flow delivered differs from the request: fewer or more images than `count`, or an
    /// image off `aspect_ratio` by more than 3%. The images are kept.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NanoBananaStatusArgs {
    #[schemars(
        description = "true abre o Chrome no Xvfb, carrega o projeto do Flow e diz que estratégia acha cada elemento, mais os modelos, proporções e opções que a UI oferece agora; abre o painel de configurações e, no compositor do agente, o diálogo de configurações do agente para ler (campo agent), e lê a grade sem rolar nem clicar (campo grid: top, pending e, por bloco pronto, index, staged_upload e redo, sem id, título ou URL), mas não seleciona, não digita e não envia. Falha com `ocupado` se uma geração usa o perfil. Padrão false."
    )]
    pub check_ui: Option<bool>,
    #[schemars(
        description = "Só com check_ui: true. No compositor do agente, digita um `/` no editor, lê os comandos sugeridos (agent.commands), aperta Escape e apaga o `/`; nunca Enter, nunca escolhe um comando, nunca envia. Padrão false."
    )]
    pub probe_commands: Option<bool>,
    #[schemars(
        description = "Só com check_ui: true e probe_commands: true. Depois da leitura do `/`, clica uma vez no comando /image do mesmo popup, lê o compositor em ~0,3 s, 1,5 s e 4 s e, com o chip no lugar, abre o gatilho de configurações que ele mostra e lê o popover sem escolher nada (agent.image_command: clicked, states, took, settings {caption, opened, options, closed}, cleared, trigger_hidden_after; image_command.html, direct_settings.html) e limpa com Escape e o apagar de sempre (o chip que sobrar sai pelo próprio botão de remover ou um Backspace); nunca Enter, nunca outro texto além do `/`, nunca outro comando, nunca envia. Padrão false."
    )]
    pub probe_image_command: Option<bool>,
}

/// `bridge_status` fields for the Flow profile, plus the project and the live options.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct NanoBananaStatus {
    #[serde(flatten)]
    pub base: StatusOutput,
    /// AZAM_IMAGES_FLOW_URL is set.
    pub configured: bool,
    pub project_url: Option<String>,
    /// Models, ratios, groups and credits read from the UI (in the agent composer, from "Padrões
    /// de imagem", plus counts, resolutions and reasoning_levels); null unless `check_ui` ran and
    /// they could be read.
    pub options: Option<Value>,
    /// The agent composer (Flow redesign, 2026-12-16), read only: mode label, the agent settings
    /// dialog (title, headings, controls, menus, closed), `image_defaults` (its "Padrões de imagem"
    /// sub-panel: title, caption, controls, groups, left), the `/` commands with `probe_commands`,
    /// `image_command` with `probe_image_command` (`{clicked, states, took, cleared}`, else null)
    /// and `artifacts_dir`; null unless `check_ui` ran and the agent composer is on the page.
    pub agent: Option<Value>,
    /// The grid as the generation sees it (stage 2d), read only: `{top, pending, tiles: [{index, staged_upload,
    /// redo}]}` per rendered image tile, never an id, a title or a URL; `{error}` when the read failed; null unless
    /// `check_ui` ran.
    pub grid: Option<Value>,
    /// The browser kept open between calls (ADR 0012), read without the profile lock.
    pub warm_browser: WarmBrowser,
}

fn summary_text(generated: &FlowGenerated) -> String {
    let mut lines: Vec<String> = generated.images.iter().map(image_line).collect();
    lines.push(format!("projeto: {}", generated.project_url));
    lines.join("\n")
}

fn success_result(
    generated: &FlowGenerated,
    options: &flow::FlowOptions,
    call_id: &str,
    duration_ms: u64,
) -> CallToolResult {
    let output = NanoBananaOutput {
        call_id: call_id.to_owned(),
        project_url: generated.project_url.clone(),
        model: generated
            .settings
            .model
            .clone()
            .unwrap_or_else(|| options.model.label().to_owned()),
        aspect_ratio: options.aspect_ratio.to_owned(),
        resolution: options.resolution.map(str::to_owned),
        reasoning: options.reasoning.map(|effort| effort.id().to_owned()),
        count: options.count,
        download: options.download.id().to_owned(),
        credits: generated.settings.credits.clone(),
        media_ids: generated.media_ids.clone(),
        titles: generated.titles.clone(),
        duration_ms,
        images: generated.images.iter().map(ImageOutput::of).collect(),
        agent: generated.agent.as_ref().map(|agent| agent.output.clone()),
        warnings: generated.warnings.clone(),
    };
    image_result(summary_text(generated), &generated.images, output)
}

impl Bridge {
    /// The Flow profile's lock (a queue inside the deadline, then "ocupado") → Chrome → flow.
    async fn run_flow(
        &self,
        request: (&str, &flow::FlowOptions, &str),
        timeout: Duration,
        status: &Mutex<String>,
        steps: &StepRecorder,
        call_id: &str,
    ) -> Result<FlowGenerated, FlowError> {
        let (prompt, options, url) = request;
        let deadline = Instant::now() + timeout;
        set_status(status, "esperando o perfil do Flow…");
        let paths = self.paths.flow();
        let _lock = steps.run("lock", lock_profile(&paths, deadline)).await?;
        let mut session = BrowserSession::new(&self.config, &paths)
            .with_url(url)
            .with_flow_idle(self.config.flow_idle)
            .with_steps(steps.clone());
        let artifacts = self.state_dir.as_deref().map(|dir| (call_id, dir));
        session
            .generate_flow(
                prompt,
                options,
                deadline,
                timeout,
                |text| set_status(status, text),
                artifacts,
            )
            .await
    }

    /// Everything is checked before the lock and Chrome; then the work races the cancel.
    async fn call_flow(
        &self,
        ctx: &RequestContext<RoleServer>,
        args: &NanoBananaArgs,
        call_id: &str,
        steps: &StepRecorder,
    ) -> Result<(FlowGenerated, flow::FlowOptions), FlowError> {
        let (prompt, timeout, options, url) = steps.time("validate", || {
            let validated = || {
                let (prompt, timeout) =
                    config::validate_request(&args.prompt, args.timeout_seconds)?;
                let options = flow::validate_options(&args.raw_options(), &allowed_roots())?;
                let url = self.config.flow_url.clone().ok_or(flow::NOT_CONFIGURED)?;
                Ok::<_, String>((prompt, timeout, options, url))
            };
            validated().map_err(|message| FlowError::new(ErrorKind::Validation, message))
        })?;
        let status = Arc::new(Mutex::new(String::new()));
        let _heartbeat = Heartbeat::for_call(ctx, &status);
        let work = self.run_flow((&prompt, &options, &url), timeout, &status, steps, call_id);
        let generated = self.cancellable(ctx, work).await?;
        Ok((generated, options))
    }

    /// Project page mapped read-only: one lock try (busy → error), no selection; typing only the
    /// `/` of `probe_commands`, erased after (`probe_image_command`: `/image` clicked, cleaned up).
    async fn check_flow_ui(&self, url: &str, probe: SlashProbe) -> Result<Value, FlowError> {
        let paths = self.paths.flow();
        let _lock = lock_profile(&paths, Instant::now()).await?;
        let mut session = BrowserSession::new(&self.config, &paths)
            .with_url(url)
            .with_flow_idle(self.config.flow_idle);
        let check = session.check_flow_ui(probe, self.state_dir.as_deref());
        tokio::time::timeout(UI_CHECK_TIMEOUT, check)
            .await
            .unwrap_or_else(|_| {
                Err(FlowError::new(
                    ErrorKind::Timeout,
                    "timeout: a página do Flow não respondeu ao mapa da UI",
                ))
            })
    }
}

#[tool_router(router = flow_router, vis = "pub(super)")]
impl Bridge {
    #[tool(
        description = "Gera imagem com o NanoBanana (Gemini Image) pelo Google Flow num Chrome dedicado logado: escolhe modelo, proporção, resolução, raciocínio e quantidade, envia referências, baixa o original ou o upscale 2k/4k e devolve path + imagem (structuredContent: call_id, project_url, model, aspect_ratio, resolution, reasoning, count, download, credits, media_ids, titles, duration_ms, images, agent; warnings só quando o Flow entrega outra quantidade ou proporção, ±3%, sem descartar imagens). No compositor do agente do Flow usa o comando direto /image com o prompt literal, ajusta as opções no gatilho de configurações que o chip do /image mostra (não escreve \"Padrões de imagem\") e nunca confirma pelo agente (agent: mode, confirm null, command, transcript, messages). ~20–60 s; uma chamada por pedido (count gera até 4 variações), sem loops.",
        output_schema = schema_for_output::<NanoBananaOutput>()
    )]
    async fn generate_image_nanobanana(
        &self,
        Parameters(args): Parameters<NanoBananaArgs>,
        ctx: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let _active = ActiveCall::enter(&self.active);
        let call_id = new_call_id();
        let (span, trace_id) = root_span(
            TOOL,
            &ctx.id.to_string(),
            &call_id,
            ctx.meta.get_traceparent(),
            ctx.meta.get_tracestate(),
        );
        // Declared after `_active` so the summary line is written before the call counts as done.
        let started = Instant::now();
        let mut guard = CallGuard::new(&call_id, &span, &args.prompt, self.state_dir.clone())
            .with_trace_id(trace_id)
            .with_tool(TOOL);
        let steps = guard.steps();
        let result = self
            .call_flow(&ctx, &args, &call_id, &steps)
            .instrument(span.clone())
            .await;
        match result {
            Ok((generated, options)) => {
                guard.warn(&generated.warnings);
                guard.finish(None, generated.images.len());
                span.record("outcome", "ok");
                success_result(&generated, &options, &call_id, super::elapsed_ms(started))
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
        description = "Estado do NanoBanana, só leitura: projeto configurado, Xvfb, perfil do Flow, lock, login conhecido, última chamada e contagem de 24 h. check_ui: true abre o projeto no Xvfb e devolve a estratégia de cada elemento e as opções ao vivo (modelos, proporções, resolução, raciocínio, quantidade, créditos) e, no compositor do agente do Flow, o diálogo de configurações do agente e o sub-painel \"Padrões de imagem\" (agent, agent.image_defaults; options sai dele), e a grade como a geração a vê (grid: top, pending, tiles com index, staged_upload e redo; sem id, título ou URL; {error} se a leitura falhar), sem rolar, sem escolher nada, sem digitar e sem gerar. probe_commands: true (só com check_ui) digita apenas um `/` para ler os comandos sugeridos e o apaga; probe_image_command: true (só com os dois) clica no /image desse popup, lê como o compositor o mostra (agent.image_command) e limpa, sem enviar. Use antes de diagnosticar falhas.",
        annotations(read_only_hint = true),
        output_schema = schema_for_output::<NanoBananaStatus>()
    )]
    async fn nanobanana_status(
        &self,
        Parameters(args): Parameters<NanoBananaStatusArgs>,
        ctx: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let _active = ActiveCall::enter(&self.active);
        let check_ui = args.check_ui.unwrap_or(false);
        let probe_commands = args.probe_commands.unwrap_or(false);
        if probe_commands && !check_ui {
            return tool_error(
                "nanobanana_status probe_commands (validation): probe_commands só vale com check_ui: true",
            );
        }
        let probe_image_command = args.probe_image_command.unwrap_or(false);
        if probe_image_command && !(check_ui && probe_commands) {
            return tool_error(
                "nanobanana_status probe_image_command (validation): probe_image_command só vale com check_ui: true e probe_commands: true",
            );
        }
        let probe = SlashProbe::of(probe_commands, probe_image_command);
        let base = status::snapshot(
            &self.config,
            &self.paths.flow(),
            self.state_dir.as_deref(),
            jiff::Timestamp::now(),
            TOOL,
        )
        .await;
        let warm_browser = || warm_browser_status(&self.paths.flow(), self.config.flow_idle);
        let mut output = NanoBananaStatus {
            base,
            configured: self.config.flow_url.is_some(),
            project_url: self.config.flow_url.clone(),
            options: None,
            agent: None,
            grid: None,
            warm_browser: warm_browser(),
        };
        if check_ui {
            let Some(url) = self.config.flow_url.as_deref() else {
                return tool_error(format!(
                    "nanobanana_status check_ui (validation): {}",
                    flow::NOT_CONFIGURED
                ));
            };
            match self.cancellable(&ctx, self.check_flow_ui(url, probe)).await {
                Ok(map) => {
                    output.base.ui = map["elements"].as_object().map(|elements| {
                        elements
                            .iter()
                            .map(|(name, strategy)| {
                                (
                                    name.clone(),
                                    strategy.as_str().unwrap_or("missing").to_owned(),
                                )
                            })
                            .collect::<BTreeMap<_, _>>()
                    });
                    output.options =
                        Some(map["options"].clone()).filter(|options| !options.is_null());
                    output.agent = Some(map["agent"].clone()).filter(|agent| !agent.is_null());
                    output.grid = Some(map["grid"].clone()).filter(|grid| !grid.is_null());
                    // The check launched or reused the browser and left it warm: read it again.
                    output.warm_browser = warm_browser();
                }
                Err(error) => {
                    return tool_error(format!(
                        "nanobanana_status check_ui ({}): {}",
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
    use crate::flow::validate_options;
    use crate::mcp::{
        schema_check::{assert_matches_schema, output_schema_of},
        tests::image,
    };
    use crate::status::{Counts, DisplayStatus};
    use std::path::PathBuf;

    fn generated() -> FlowGenerated {
        let mut copied = image("a.jpg", 10);
        copied.output_path = Some(PathBuf::from("/tmp/dest/robo.jpg"));
        FlowGenerated {
            project_url: "https://flow.google.com/project/p".into(),
            images: vec![copied, image("b.jpg", 20)],
            media_ids: vec!["m1".into(), "m2".into()],
            titles: vec![Some("Robot_m1.jpg".into()), None],
            settings: serde_json::from_value(serde_json::json!({
                "open": false, "trigger": "", "model": "Nano Banana 3", "aspect": "1:1",
                "groups": [], "credits": "A geração vai usar 0 créditos"
            }))
            .unwrap(),
            agent: None,
            warnings: vec![],
        }
    }

    #[test]
    fn agent_mode_reports_the_direct_settings_and_the_warnings() {
        // Stage 2c: the options are set in the `/image` popover like the legacy one, so resolution and reasoning
        // are the requested ones (stage 2 reported what "Padrões de imagem" set, null when it lacked them).
        let options = validate_options(&RawFlowOptions::default(), &[]).unwrap();
        let mut generated = generated();
        generated.agent = Some(crate::flow::AgentReport {
            transcript: None,
            output: serde_json::json!({"mode": "Padrão", "confirm": null, "command": "/image", "transcript": null, "messages": []}),
        });
        generated.warnings = vec!["o Flow entregou 2 de 1 imagens pedidas".into()];
        let structured = success_result(&generated, &options, "c1", 1)
            .structured_content
            .unwrap();
        assert_eq!(structured["resolution"], "2k", "{structured}");
        assert_eq!(structured["reasoning"], "high");
        assert_eq!(structured["agent"]["command"], "/image");
        assert!(structured["agent"]["confirm"].is_null());
        assert_eq!(
            structured["warnings"][0],
            "o Flow entregou 2 de 1 imagens pedidas"
        );
        assert_matches_schema(&structured, &output_schema_of::<NanoBananaOutput>(), "$");
    }

    #[test]
    fn success_matches_the_output_schema() {
        let options = validate_options(&RawFlowOptions::default(), &[]).unwrap();
        let result = success_result(&generated(), &options, "c1", 1500);
        let structured = result.structured_content.clone().unwrap();
        assert_eq!(structured["model"], "Nano Banana 3");
        assert_eq!(structured["resolution"], "2k");
        assert_eq!(structured["reasoning"], "high");
        assert_eq!(structured["download"], "original");
        assert_eq!(structured["media_ids"][1], "m2");
        assert!(structured["titles"][1].is_null());
        assert_eq!(structured["images"][0]["copy_path"], "/tmp/dest/robo.jpg");
        assert!(structured["agent"].is_null());
        assert!(structured.get("warnings").is_none(), "absent when none");
        assert_matches_schema(&structured, &output_schema_of::<NanoBananaOutput>(), "$");
        let text = result.content[0].as_text().unwrap().text.clone();
        assert!(
            text.ends_with("projeto: https://flow.google.com/project/p"),
            "{text}"
        );
        assert_eq!(result.content.len(), 3, "text + two images");
    }

    #[test]
    fn the_status_matches_its_schema_and_flattens_the_base() {
        let status = NanoBananaStatus {
            base: StatusOutput {
                version: "1".into(),
                display: DisplayStatus {
                    name: ":94".into(),
                    active: true,
                },
                profile_exists: true,
                lock: "free".into(),
                login: "ok".into(),
                last_call: None,
                calls_24h: Counts::default(),
                ui: Some(BTreeMap::from([("send".to_owned(), "css".to_owned())])),
            },
            configured: true,
            project_url: Some("https://flow.google.com/project/p".into()),
            options: Some(serde_json::json!({"models": ["Nano Banana 3"]})),
            agent: Some(serde_json::json!({"mode": "Padrão", "closed": true, "commands": null})),
            grid: Some(serde_json::json!({"top": true, "pending": 0, "tiles": [
                {"index": 0, "staged_upload": true, "redo": false}
            ]})),
            warm_browser: WarmBrowser {
                open: true,
                idle_seconds: Some(12),
                pid: Some(4242),
                idle_limit_seconds: 300,
            },
        };
        let value = serde_json::to_value(&status).unwrap();
        assert_eq!(value["lock"], "free");
        assert_eq!(value["configured"], true);
        assert_eq!(value["warm_browser"]["pid"], 4242);
        let schema = output_schema_of::<NanoBananaStatus>();
        assert_matches_schema(&value, &schema, "$");
        let closed = NanoBananaStatus {
            warm_browser: WarmBrowser {
                open: false,
                idle_seconds: None,
                pid: None,
                idle_limit_seconds: 0,
            },
            agent: None,
            grid: None,
            ..status
        };
        let value = serde_json::to_value(&closed).unwrap();
        assert!(value["warm_browser"]["idle_seconds"].is_null());
        assert!(value["agent"].is_null() && value["grid"].is_null());
        assert_matches_schema(&value, &schema, "$");
    }

    #[test]
    fn the_input_schema_lists_the_allowed_values() {
        let schema = serde_json::to_value(schemars::schema_for!(NanoBananaArgs)).unwrap();
        let properties = &schema["properties"];
        assert_eq!(properties["model"]["enum"][0], "nano-banana-3");
        assert_eq!(
            properties["aspect_ratio"]["enum"].as_array().unwrap().len(),
            14
        );
        assert_eq!(properties["download"]["enum"][2], "4k");
        assert_eq!(schema["required"], serde_json::json!(["prompt"]));
        for ratio in crate::flow::ASPECT_RATIOS {
            assert!(properties["aspect_ratio"]["enum"]
                .as_array()
                .unwrap()
                .contains(&Value::from(ratio)));
        }
        for model in crate::flow::Model::ALL {
            assert!(properties["model"]["enum"]
                .as_array()
                .unwrap()
                .contains(&Value::from(model.id())));
        }
    }
}
