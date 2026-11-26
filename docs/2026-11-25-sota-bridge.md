Tier: T3 (sinais: contrato MCP público ampliado, automação de conta ChatGPT logada com risco ToS aceito, formato persistente novo de logs/artefatos, mudança de harness nycode, cancelamento/concorrência)

Suposições (veto)
- A1 (~90%, base: mcp.json global) harness = skill global `~/.nycode/agent/skills/azam-images/SKILL.md` + descrição nova no `mcp.json` + `instructions` do servidor; nada no AGENTS do bedrock-server.
- A2 (~90%, base: spec MCP 2026-07-28 depreca logging, SEP-2577) observabilidade local + OTLP; sem `notifications/message`.
- A3 (~90%, base: uso local single-user) logs gravam sha256, tamanho e 80 primeiros chars do prompt (inteiro só em `RUST_LOG=debug`); artefatos de erro contêm o DOM com a conversa: 0600, retenção 50, documentado no README.
- A4 (~90%, base: Backdraw/MCP-ChatBridge) `reference_images` 1–4 arquivos PNG/JPEG/WebP ≤20 MB, só sob `$HOME` ou `/tmp`; `output_dir` absoluto só sob `$HOME` ou `/tmp` (defesa contra prompt injection).
- A5 (~90%, base: regra 7 arquivos/pasta e 800 linhas) layout final: `src/` = main, config, mcp, map + dirs; `src/browser/` = mod, cdp, process, xvfb, ax; `src/chatgpt/` = mod, flow, compose, selectors, download, attach, options; `src/telemetry/` = mod, calls, otel, artifacts, report; `tests/` = live, probe_cli, report_cli + `common/`, `fixtures/`, `contract/` (main + módulos). `BrowserSession::cdp()` e `url` viram `pub(crate)`.
- A6 (~90%) retenção: logs JSON diários 14 dias; últimos 50 diretórios de artefato.
- A7 (~90%) mudanças aditivas: `prompt`/`timeout_seconds` e o texto de sucesso iguais; `structuredContent` só no sucesso via `#[tool(output_schema)]` (não `Json<T>`).
- A8 (~90%, base: crates já no lock usam ring) feature `otel` **default**; `reqwest` com `rustls-tls-no-provider` + `rustls::crypto::ring::default_provider().install_default()` no `main`; teto de binário: +3 MB sobre o v0.1.0 (medido na tarefa 3).
- A9 (~90%, base: pedido "via playwright ou automação"; CDP `Accessibility.queryAXTree` dá o mesmo `getByRole` do Playwright sem Node nem segundo driver) fallback de elementos = cadeia nativa CDP: CSS/`data-testid`/`aria-label` → árvore ARIA (role + nome en/pt) → atalho de teclado → erro com artefato. Playwright não entra como dependência.
- A10 (~90%) IDs de aceite no repo (docs, comentários de teste) usam prefixo `SOTA-AC#` para não colidir com AC1–AC10 do v0.1.0.

Estimativa: ~2.500 linhas Rust + ~1.000 de testes; ≤10 gerações live (ledger no /docs); 0 gerações para mapear elementos.

Objetivo: evoluir `~/source/azam-images-bridge` para bridge MCP SOTA: corrigir a falha dominante (4 de 6 chamadas em 2026-11-25: "o ChatGPT não aceitou a mensagem: o composer ainda contém o texto", ~12 s, prompts longos), mapear todos os elementos do ChatGPT com fallback para o MCP funcionar mesmo com mudanças de UI, Chrome sempre invisível (Xvfb dedicado), observabilidade completa, opções novas, esforço de raciocínio Alta, e harness (skill, tools, instruções).

Decisões do usuário (2026-11-25)
- D1 Opções: `reference_images`, `aspect_ratio` + `transparent_background`, `conversation_url` + `output_dir`/`filename`, tool `bridge_status`.
- D2 Invisível: Xvfb dedicado sempre; `serve`, `map` e `bridge_status` nunca usam o DISPLAY do desktop; headless rejeitado.
- D3 Observabilidade: JSONL local + artefatos + OTLP opcional (liga só com `OTEL_EXPORTER_OTLP_ENDPOINT` ou `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`; `OTEL_SDK_DISABLED=true` desliga).
- D4 Até 10 gerações reais nos testes.
- D5 (autorização permanente do overlay) commit, push, PR e merge no repo privado após gate verde.
- D6 (screenshot "Esforço de raciocínio → Alta") toda geração põe o esforço em Alta antes de enviar; sem o controle, segue e registra `reasoning_effort=unavailable`. Workers deste plano rodam com effort `high`.
- D7 Mapear os elementos do ChatGPT e ter fallback de cada um (detalhado em A9).

Evidência
- Logs: sessões nycode 2026-11-25 (01a21304, 01a21346, 01a21402): 1 ok, 4 erro composer, 1 "MCP request aborted"; stderr do servidor não é persistido em lugar nenhum.
- Código: `src/browser/compose.rs` `submit` confirma envio só por composer vazio em 8 s, sem Enter de fallback nem checagem de Send desabilitado; `cdp.rs:42-48` descarta eventos CDP; rmcp 3.11 `service.rs:1650-1730` só cancela o token no `notifications/cancelled` (o future da tool não é dropado); `launch_browser` é comum a serve/login/probe.
- Pesquisa (Perplexity + Keenable, 2026-11-25): Backdraw (referências, aspect_ratio, transparente, conversation_url), Pixel Bridge (edit_image, status), kuchris chatgpt-desktop-image-mcp (Enter de fallback, `image_status`), MCP-ChatBridge (`DOM.setFileInputFiles`, política de imagens por host); spec MCP 2025-11-25/2026-07-28 (outputSchema, structuredContent, tasks); OTel semconv MCP em Development (`mcp.method.name`, `gen_ai.tool.name`, `network.transport=pipe`, traceparent em `_meta`); rmcp 3.11.0 é a versão atual; headless é mais detectado pelo Cloudflare que Xvfb.
- Revisão fresh-context (Plan, high): C1 cancelamento, C2 donos de arquivo, H1–H5, M1–M8 incorporados abaixo.

Glossário
- Elemento: alvo lógico do fluxo (`composer`, `send`, `stop`, `plus`, `create_image_item`, `create_image_pill`, `file_input`, `upload_preview`, `reasoning_control`, `reasoning_high_option`, `chat_mode`, `login_prompt`, `gallery_image`, `user_turn`, `new_chat`).
- Estratégia: forma de achar um elemento (css, ax, teclado); a primeira que acha vence e é registrada.
- `step` (lista fechada): validate, lock, xvfb, chrome_start, page_load, login_check, new_chat, chat_mode, reasoning, create_image, attach, type, send, wait, download, save, close.
- `error.kind` (lista fechada): validation, busy, xvfb_unavailable, chrome_start, login_required, element_not_found, attach_failed, send_disabled, send_ignored, composer_stuck, timeout, no_image, download_invalid, cancelled, internal.

Não-objetivos: API paga, Gemini, fila assíncrona/tasks MCP, lote, apagar chats, Playwright como dependência, canário agendado.

Critérios de aceitação
AC1: WHEN um prompt longo (≥1.500 chars, multilinha) é enviado THE SYSTEM SHALL confirmar o envio por composer vazio, URL `/c/`, Stop visível ou turno do usuário novo, com Enter como fallback do clique, e gerar a imagem.
AC2: IF o envio não é confirmado THEN THE SYSTEM SHALL retornar erro com `error.kind` send_disabled, send_ignored ou composer_stuck e o `call_id` do artefato, sem reenviar se algum sinal de envio apareceu.
AC3: WHEN `serve`, `map` ou `bridge_status` lança o Chrome THE SYSTEM SHALL usar só o display dedicado (`AZAM_IMAGES_DISPLAY`, padrão `:94`), ignorando o DISPLAY herdado, e subir a unit do Xvfb quando o display for `:94` e o socket não aceitar conexão.
AC4: IF o display dedicado não aceita conexão em `AZAM_IMAGES_XVFB_WAIT` (padrão 10 s) THEN THE SYSTEM SHALL falhar com `xvfb_unavailable` sem lançar Chrome.
AC5: WHEN qualquer chamada termina THE SYSTEM SHALL gravar em `$XDG_STATE_HOME/azam-images-bridge/logs/` uma linha JSON por `step` com `trace_id`, `call_id` (UUIDv7), `duration_ms`, `outcome`, `error.kind`, e em `calls.jsonl` uma linha com `steps:{nome:ms}`, outcome, estratégias usadas e `reasoning_effort`.
AC6: IF uma chamada falha com página viva THEN THE SYSTEM SHALL salvar, antes de fechar o Chrome e com até 5 s extras, em `artifacts/<call_id>/` screenshot PNG, DOM de `main`, estado de cada elemento do mapa e erros de console/JS, e terminar a mensagem de erro com `(call_id …, artefatos: <dir>)`.
AC7: WHEN uma variável OTLP de D3 está definida THE SYSTEM SHALL exportar spans `tools/call generate_image` com `mcp.method.name`, `gen_ai.operation.name=execute_tool`, `gen_ai.tool.name`, `network.transport=pipe`, `error.type` e o `traceparent` de `_meta` como pai; sem elas, nenhuma conexão de telemetria.
AC8: WHEN `azam-images-bridge report [--since <N>(m|h|d)]` roda THE SYSTEM SHALL imprimir total, taxa de sucesso, p50/p95 por `step` (nearest-rank) e contagem por `error.kind` e por estratégia de fallback usada.
AC9: WHEN `reference_images` tem 1–4 arquivos válidos THE SYSTEM SHALL anexá-los pelo `file_input` e esperar os previews sem spinner antes de digitar.
AC10: IF um arquivo de referência não existe, está fora de `$HOME`/`/tmp`, passa de 20 MB ou não tem magic PNG/JPEG/WebP THEN THE SYSTEM SHALL rejeitar antes de lançar o Chrome.
AC11: WHEN `aspect_ratio` ou `transparent_background` vem THE SYSTEM SHALL acrescentar a instrução ao prompt enviado e devolver largura e altura reais da imagem.
AC12: WHEN `conversation_url` (só `https://chatgpt.com/c/<id>`) vem THE SYSTEM SHALL continuar nessa conversa e baixar só imagens cujo `src`/id não existia antes do envio.
AC13: WHEN `output_dir` e/ou `filename` vêm THE SYSTEM SHALL salvar ali com `create_new` (colisão → `-1`, `-2`; N imagens → `<nome>-<n>`), rejeitar nome vazio, com `/`, `..`, NUL ou `.` inicial, e manter cópia em `out/`.
AC14: WHEN `bridge_status` é chamado THE SYSTEM SHALL devolver sem gerar imagem: Xvfb ok, lock livre (`try_lock`), versão, último `login_ok` e resumo das últimas 20 chamadas; com `check_ui: true` e lock livre, roda o mapa de elementos e devolve a estratégia que achou cada um.
AC15: WHEN o cliente cancela a chamada ou o `serve` recebe SIGTERM/SIGINT THE SYSTEM SHALL encerrar o Chrome, liberar o lock e registrar `outcome=cancelled`.
AC16: WHEN o sucesso é devolvido THE SYSTEM SHALL incluir `structuredContent` conforme `outputSchema` (images[path, mime, bytes, width, height], chat_url, call_id, reasoning_effort) mantendo o texto e os blocos image atuais.
AC17: WHEN a skill `azam-images` existe THE SYSTEM SHALL ter frontmatter válido e citar cada parâmetro, `bridge_status`, `report`, `map`, artefatos, limite de uso e o aviso ToS.
AC18: WHEN uma geração vai enviar o prompt THE SYSTEM SHALL pôr "Esforço de raciocínio" em Alta/High e registrar `reasoning_effort=high`; IF o controle não existe THEN THE SYSTEM SHALL enviar mesmo assim com `reasoning_effort=unavailable` e aviso.
AC19: WHEN o seletor CSS primário de um elemento do mapa não acha nada THE SYSTEM SHALL tentar a árvore ARIA (role + nome en/pt) e depois o atalho de teclado definido para ele, registrar a estratégia usada e só falhar com `element_not_found` quando todas falham.
AC20: WHEN `azam-images-bridge map [--dump <dir>] [--create-image] [--attach <png>] [--open <url>]` roda no perfil logado THE SYSTEM SHALL imprimir JSON com cada elemento, estratégia que achou, seletor/nome e visibilidade, sem enviar prompt.

Riscos: suspensão da conta (aceito; ledger ≤10 gerações); DOM do chatgpt.com muda (mapa + fallback ARIA/teclado + artefatos + `map`); envio duplicado ao reenviar (regra de AC2: nunca reenviar após sinal de envio); OTLP: dois providers rustls causam pânico (A8, teste https); binário maior (teto +3 MB); filho MCP sem `XDG_RUNTIME_DIR`/D-Bus impede `systemctl --user` (erro explícito; unit já `enable --now`); esforço Alta alonga geração (live com `timeout_seconds` 480); artefatos com dados da conta (0600, retenção 50).
Rollback: binário anterior guardado em `~/.local/share/azam-images-bridge/bin/azam-images-bridge.v0.1.0` (copiar de volta) e tag `v0.1.0`; `git revert` do merge; restaurar `mcp.json.bak-2026-11-25-sota`; remover `~/.nycode/agent/skills/azam-images/`; `~/.local/state/azam-images-bridge/` pode ser apagado sem efeito.

Donos por arquivo (sequência serializa sobreposições)
- `src/chatgpt/flow.rs`: 2 → 4 → 5 → 7 → 11; `src/mcp.rs`: 4 → 5 → 11 → 12; `src/chatgpt/compose.rs`: 2 → 7 → 9 → 11; `src/chatgpt/selectors.rs`: 2 → 7 → 11; `src/config.rs`: 6 → 11; `src/main.rs`: 2 → 3 → 5 → 7 → 12; `tests/common/mod.rs`: 2 → 5 → 13; `tests/fixtures/fake-chatgpt.html`: 7 → 9 → 13; `tests/contract/*`: 2 → 5 → 9 → 13.

## Fase 0 — Base (saída: branch, layout novo, binário antigo guardado)

1. Registro /docs, branch, tag e backup
- agente: main thread.
- ação: `docs/2026-11-25-sota-bridge.md` (plano, Progresso, Surpresas, Decisões, Resultados, ledger live 0/10, tabela de donos); tag `v0.1.0` no `main`; branch `feat/sota-bridge`; copiar o binário instalado para `bin/azam-images-bridge.v0.1.0`; medir tamanho do binário v0.1.0.
- after: —
- AC: AC17
- check: `git -C ~/source/azam-images-bridge branch --show-current` = `feat/sota-bridge` e `ls -l ~/.local/share/azam-images-bridge/bin/`.
- feito: registro, tag, branch e backup existem.

2. Reorganizar módulos e testes por domínio
- agente: swarm-worker (Sonnet, high); refactor sem mudança de comportamento.
- arquivos: mover `src/browser/{flow,compose,selectors,download}.rs` → `src/chatgpt/`; `src/chatgpt/mod.rs`; `src/browser/mod.rs` (`cdp()`, `url` `pub(crate)`); `src/main.rs`, `src/probe.rs` (imports); `tests/mcp_contract.rs` → `tests/contract/{main.rs,basic.rs}`; `tests/common/mod.rs`.
- after: 1
- AC: AC5
- check: `cargo test --locked` (testes sem Chrome) verde e `DISPLAY=:94 cargo test --locked -- --ignored --skip live_` com o mesmo número de casos de antes; structure.py na cópia sem `target/` = `findings: []`.
- feito: mesmos testes verdes, layout de A5 parcial.

## Fase 1 — Observabilidade e robustez (saída: todo erro deixa trace e artefato)

3. Telemetria base: logs, calls.jsonl e OTLP
- agente: swarm-worker (Sonnet, high); antes, `research-scout` (high) para versões estáveis compatíveis de tracing-appender, opentelemetry/opentelemetry_sdk/opentelemetry-otlp (http-proto, reqwest rustls sem provider), tracing-opentelemetry, uuid v7.
- arquivos: `src/telemetry/{mod.rs,calls.rs,otel.rs}`, `src/main.rs`, `Cargo.toml`, `Cargo.lock`.
- ação: subscriber = stderr texto + JSON diário (A6) + camada OTel por D3 (feature `otel` default, provider ring por A8, batch com runtime tokio, flush com timeout de 5 s no fim do `serve`); writer de `calls.jsonl`; hook de pânico grava linha-resumo; funções puras de retenção.
- after: 2
- AC: AC5, AC7
- check: `cargo check --all-features`; unit tests de linha-resumo, retenção e gatilho OTLP por env; tamanho do release ≤ v0.1.0 + 3 MB.
- feito: telemetria inicializa; nenhum socket sem env.

4. Instrumentar fluxo, eventos CDP e artefatos
- agente: swarm-worker (Sonnet, high).
- arquivos: `src/browser/cdp.rs` (barramento de eventos: mensagens sem `id` vão a um broadcast; `Log.enable`/`Runtime.enable`), `src/telemetry/artifacts.rs`, `src/chatgpt/flow.rs`, `src/mcp.rs`.
- ação: span raiz por chamada (atributos de AC7, `call_id`, traceparent de `_meta`); span por `step` da lista fechada; `error.kind` tipado (enum) no lugar de `String` nos retornos do fluxo; em erro com página viva capturar AC6 antes do `close()` com orçamento de 5 s fora do deadline; dirs 0700, arquivos 0600, retenção 50.
- after: 3
- AC: AC5, AC6, AC7
- check: `cargo check`; unit tests de classificação `error.kind` e de nome/permissão do diretório de artefato.
- feito: cada etapa emite span e cada falha com página gera artefato.

5. Cancelamento e SIGTERM limpos
- agente: swarm-worker (Sonnet, high).
- arquivos: `src/mcp.rs` (extrair `CancellationToken` via `FromContextPart`; `tokio::select!` entre `run` e `ct.cancelled()`; guard síncrono grava `cancelled`), `src/main.rs` (SIGTERM/SIGINT no `serve` fecham sessão ativa e liberam lock), `src/browser/mod.rs`, `tests/common/mod.rs` (helper `notifications/cancelled`), `tests/contract/cancel.rs`.
- after: 4
- AC: AC15
- check: `DISPLAY=:94 cargo test --test contract -- --ignored cancel` verde: após cancel, nenhum Chrome no perfil temporário, lock livre, linha `cancelled` em `calls.jsonl`; mesmo para SIGTERM.
- feito: cancelamento e sinal não deixam Chrome órfão.

6. Xvfb dedicado obrigatório
- agente: swarm-worker (Sonnet, high).
- arquivos: `src/browser/xvfb.rs`, `src/browser/process.rs`, `src/config.rs`, `infra/azam-images-bridge-xvfb.service`, `scripts/install.sh`.
- ação: `AZAM_IMAGES_DISPLAY` (padrão `:94`), `AZAM_IMAGES_XVFB_WAIT` (padrão 10 s), diretório de socket e comando de start injetáveis para teste; `connect()` no socket UNIX; auto-start (`systemctl --user start …`) só para `:94`, com erro que cita `XDG_RUNTIME_DIR`/D-Bus quando faltam; `serve`, `map` e `bridge_status` usam o display dedicado, `login` o do desktop.
- after: 2
- AC: AC3, AC4
- check: unit tests: socket inexistente + start falso → `xvfb_unavailable` em <1 s com wait curto; DISPLAY herdado `:0` → `Command::get_envs()` com `:94`; `bash -n scripts/install.sh`.
- feito: nenhum caminho do `serve` lança Chrome fora do display dedicado.

7. Mapa de elementos com fallback ARIA e teclado
- agente: swarm-worker (Sonnet, high).
- arquivos: `src/chatgpt/selectors.rs` (registro: elemento → [css…], [role, nomes en/pt], atalho de teclado opcional), `src/browser/ax.rs` (`Accessibility.queryAXTree`/`getPartialAXTree` → `DOM.getBoxModel` → ponto de clique), `src/chatgpt/{flow.rs,compose.rs}` (todas as buscas passam pelo registro e registram estratégia), `src/probe.rs` → `src/map.rs` com subcomando `map` (AC20; `probe` vira alias), `src/main.rs`, `tests/probe_cli.rs`, `tests/fixtures/fake-chatgpt.html` (modo `noaria`/`nocss` para provar cada estratégia), `docs/chatgpt-element-map.md`.
- after: 5, 6
- AC: AC19, AC20
- check: unit tests da ordem de estratégias; `DISPLAY=:94 cargo test --test probe_cli -- --ignored` com fixture onde o CSS primário some e o elemento é achado por ARIA.
- feito: os 15 elementos do glossário estão no registro com ≥2 estratégias cada (send: css, aria, Enter).

## Fase 2 — Diagnóstico e correção (saída: bug coberto por teste vermelho→verde)

8. Mapear UI real e reproduzir o erro do composer
- agente: main thread (decide a causa).
- ação: `scripts/install.sh` da branch; `azam-images-bridge map --dump /tmp/azam-map --create-image` no perfil real (0 gerações) e `map --open <chat existente>`; registrar estratégias vencedoras e lacunas em `docs/chatgpt-element-map.md`; depois 2 gerações live com os prompts longos reais (eagle 15:18, deer 20:30, `timeout_seconds` 480); ler artefatos e registrar a causa observada (Surpresas) e o ledger (2/10).
- after: 7
- AC: AC1, AC2, AC20
- check: JSON do `map` salvo em `docs/evidence/sota/`; artefato com screenshot e estado do Send por falha, ou nota "não reproduziu" com os 2 sucessos.
- feito: mapa real versionado; causa com evidência ou hipótese marcada.

9. Corrigir envio do composer (TDD)
- agente: swarm-worker (Sonnet, high); skill `tdd`.
- arquivos: `src/chatgpt/compose.rs` (função pura `classify_submit(signals) -> Confirmed | Err(kind)`), `tests/fixtures/fake-chatgpt.html` (modos `senddisabled`, `ignoreclick` — Enter funciona, clique não —, `slowclear` — envia mas esvazia após 12 s), `tests/contract/send.rs`.
- ação: commit vermelho (testes unit de `classify_submit` + 3 casos de fixture, diferentes do `stuck` existente) antes do commit verde; fix: esperar Send habilitado (≤5 s), clique confiável, Enter de fallback só se nenhum sinal de envio apareceu, confirmação por qualquer sinal de AC1 por até 20 s, nunca reenviar após sinal (AC2). Se a tarefa 8 não reproduziu, o fix segue pelos sinais sem gastar mais geração.
- after: 8
- AC: AC1, AC2
- check: `cargo test --locked classify_submit` e `DISPLAY=:94 cargo test --test contract -- --ignored send` vermelhos no commit vermelho e verdes no verde (saídas no /docs).
- feito: vermelho e verde registrados; AC1 "gera imagem" fica para o live da tarefa 15.

## Fase 3 — Opções e tools (saída: contrato novo verde no fixture)

10. Opções do generate_image e esforço Alta
- agente: swarm-worker (Sonnet, high).
- arquivos: `src/chatgpt/{attach.rs,options.rs,flow.rs,compose.rs,selectors.rs,download.rs}`, `src/config.rs`, `src/mcp.rs`.
- ação: passo `reasoning` depois de `create_image` e antes de `type`, com a receita confirmada na tarefa 8: clique confiável em `button[aria-label="Select ChatGPT model"]` (fallback ARIA: menu "Select ChatGPT model"), item "Power" focado, ArrowRight até `span[role=slider]` ter `aria-valuenow == aria-valuemax`, Escape, confirmar o texto do botão High/Alta; se já está em High, só confirma (0 cliques); ausente → `unavailable` (AC18). Ordem do fluxo após a tarefa 9: `new_chat` (limpa rascunho com Ctrl+A+Backspace) → `create_image` (pílula `[data-system-hint-type="picture_v2"]`) → `reasoning` → `attach` → `type` (Ctrl+End + insertText) → `send`. O anexo entra depois da pílula e não pode usar Ctrl+A; params `reference_images`, `aspect_ratio` (`1:1,2:3,3:2,3:4,4:3,9:16,16:9,21:9`), `transparent_background`, `conversation_url`, `output_dir`, `filename` validados antes do Chrome (A4, AC10, AC13); anexo por `DOM.setFileInputFiles` no `file_input` do mapa e espera dos previews; sufixo de prompt em inglês para proporção/transparência; conversa existente compara `src`/ids antes e depois após hidratação estável; `create_new` com sufixos; dimensões lidas do cabeçalho PNG/JPEG/WebP.
- after: 9
- AC: AC9, AC10, AC11, AC12, AC13, AC18
- check: `cargo check`; unit tests de validação, sufixo, nomes sem colisão, dimensões e decisão `reasoning_effort`.
- feito: todos os params passam no fixture.

11. structuredContent, bridge_status e report
- agente: swarm-worker (Sonnet, high).
- arquivos: `src/mcp.rs` (`#[tool(output_schema)]`, tool `bridge_status` com `check_ui`), `src/telemetry/{calls.rs,report.rs}`, `src/main.rs` (subcomando `report --since`), `instructions` do servidor reescritas com as opções.
- after: 10
- AC: AC8, AC14, AC16
- check: unit tests de nearest-rank, gramática `--since`, agregação por estratégia e do JSON estruturado contra o schema.
- feito: `tools/list` mostra 2 tools com schemas.

12. Testes de fixture e contrato
- agente: test-author (Sonnet, high).
- arquivos: `tests/fixtures/fake-chatgpt.html` (upload com spinner, conversa existente, controle de esforço presente/ausente, transparente), `tests/contract/{options.rs,status.rs,otel.rs,artifacts.rs}`, `tests/report_cli.rs`, `tests/common/mod.rs` (`XDG_STATE_HOME` e `AZAM_IMAGES_DISPLAY` em tempdir/`:94`).
- ação: casos AC2, AC4–AC16, AC18–AC20 sem conta real; OTLP contra receptor HTTP fake em 127.0.0.1 com `opentelemetry-proto` como dev-dependency (decodifica span e atributos); negativo: receptor configurado só via variável não-OTLP → 0 conexões.
- after: 11
- AC: AC2, AC4, AC5, AC6, AC7, AC8, AC9, AC10, AC12, AC13, AC14, AC15, AC16, AC18, AC19, AC20
- check: `DISPLAY=:94 cargo test --locked -- --include-ignored --skip live_ --test-threads=1` verde; `wc -l` de cada arquivo ≤800.
- feito: suíte de fixture verde antes do gate.

## Fase 4 — Harness (saída: skill e mcp.json)

13. Skill azam-images e registro no nycode
- agente: main thread (harness, regra harness-economy).
- arquivos: `~/.nycode/agent/skills/azam-images/SKILL.md` (quando usar, prompt bom, cada opção, iterar com `conversation_url`, referência para consistência, `bridge_status`/`report`/`map`/artefatos, limites, ToS, sob demanda sem loop), `~/.nycode/agent/mcp.json` (descrição nova; backup `mcp.json.bak-2026-11-25-sota`), `README.md` do repo (tools, envs novas, observabilidade, rollback).
- after: 11
- AC: AC17
- check: `python3 ~/.nycode/agent/bin/checks/check-instructions.py`; `jq . ~/.nycode/agent/mcp.json`; `grep -c` de cada parâmetro, `bridge_status`, `report`, `map`, `ToS` na skill (todos ≥1); custo (1 descrição de skill) no /docs.
- feito: skill visível, JSON válido.

## Fase 5 — Gate, live e entrega (saída: PLAN_REVIEW complete e merge)

14. Gate final único
- agente: gate-runner (Sonnet, high).
- comandos em `~/source/azam-images-bridge`: `scripts/install.sh`; `cargo fmt --check`; `cargo clippy --all-targets --all-features --locked -- -D warnings`; `cargo test --locked`; `DISPLAY=:94 cargo llvm-cov --locked --all-features --json --summary-only -- --include-ignored --skip live_ --test-threads=1` + script que falha se algum arquivo tiver <80% de linhas; `shellcheck scripts/install.sh`; `systemd-analyze --user verify infra/*.service`; structure.py na cópia sem `target/`; `cargo audit` (sem rede → NOT RUN com motivo); tamanho do release ≤ v0.1.0 + 3 MB.
- live (ledger: até 8 restantes; toda tentativa que envia conta; rerun só da reserva; esgotou → parcial): `cargo test --locked live_ -- --ignored --test-threads=1` com `timeout_seconds` 480 e `#[serial]`: prompt longo; referência (devolve `chat_url`); continuação nesse `chat_url`; proporção 16:9 + transparente (4 gerações); `map` no perfil real (0); E2E `nycode -p --no-session` ×3: prompt longo eagle, `output_dir` /tmp/azam-e2e, `bridge_status check_ui:true` (2 gerações); `report --since 3h` lista as chamadas com `reasoning_effort`; `pgrep -af azam-images-bridge/chrome-profile` vazio; nenhum Chrome do perfil azam no display do desktop (`xdotool` em `:0`, senão NOT RUN).
- after: 12, 13
- AC: AC1, AC2, AC3, AC4, AC5, AC6, AC7, AC8, AC9, AC10, AC11, AC12, AC13, AC14, AC15, AC16, AC17, AC18, AC19, AC20
- check: todos exit 0; saídas em `docs/evidence/sota/`; ledger ≤10.
- feito: evidência no /docs; falhas corrigidas, só checks falhos rerodados, gate final na head.

15. Revisão do plano executado
- agente: plan-reviewer (Sonnet, high); lacunas voltam aos workers (máx. 2 rodadas).
- after: 14
- AC: AC17
- check: `PLAN_REVIEW: complete`.
- feito: veredito complete após a última edição.

16. Entrega e captura no IA-Brain
- agente: git-delivery (commit, push, PR, merge squash no repo privado sob D5) e main thread para `capture.py` (causa do erro do composer, fallback ARIA via CDP, Xvfb obrigatório, cancelamento rmcp não dropa o future).
- after: 15
- AC: AC17
- check: `gh pr view --json state` = MERGED; `git status` limpo; binário instalado da head mergeada; nota capturada ou "nada novo".
- feito: main sincronizado e entregue.
## Progresso
- [x] 1. Registro /docs, branch, tag e backup
- [x] 2. Reorganizar módulos e testes por domínio
- [x] 3. Telemetria base: logs, calls.jsonl e OTLP
- [x] 4. Instrumentar fluxo, eventos CDP e artefatos
- [x] 5. Cancelamento e SIGTERM limpos
- [x] 6. Xvfb dedicado obrigatório
- [x] 7. Mapa de elementos com fallback ARIA e teclado
- [x] 8. Mapear UI real e reproduzir o erro do composer
- [x] 9. Corrigir envio do composer (TDD)
- [x] 10. Opções do generate_image e esforço Alta
- [x] 11. structuredContent, bridge_status e report
- [x] 12. Testes de fixture e contrato
- [x] 13. Skill azam-images e registro no nycode
- [x] 14. Gate final único
- [x] 15. Revisão do plano executado
- [x] 16. Entrega e captura no IA-Brain

## Ledger live (D4: máx. 10 gerações)
| # | tarefa | prompt/caso | resultado |
|---|---|---|---|
| 1 | 8 | prompt deer 1.827 chars (sessão 18-41-07), timeout 480 | erro reproduzido: `composer_stuck` em 11,9 s, call_id `01a214d7-9237-7261-b7db-2c7af588623c` |
| — | 8 | 2ª geração de repro não usada: causa observada com evidência | — |
| — | 9 | validação do 1º fix (952ede8): falhou ANTES do envio (`não consegui limpar um rascunho antigo`, call_id `01a214e3…`): não conta | — |
| 2 | 9 | validação do 2º fix (8f58e9f), mesmo prompt deer 1.827 chars | OK em 92,3 s: 1 PNG 1.379.602 bytes, send 834 ms, call_id `01a214ec-593c-76df-873d-ae03f27f1a00`, chat `/c/6b076788-…` |

| — | 14 | `live_long_prompt…`: a própria asserção de tamanho (<1.500 chars) falhou antes de enviar | não conta |
| — | 14 | `live_reference_then_continuation`: `attach_failed` em 60 s antes de digitar (preview não reconhecido; anexo entrou), call_id `01a2153d…` | não conta |
| 3 | 14 | `live_wide_transparent_image` 16:9 + transparente | OK em 48,2 s, `reasoning_effort=high`, call_id `01a2153e-ab34-74f5-abf8-4d5cd221feba` |

| 4 | 14 | `live_long_prompt…` (≥1.700 chars) em dcad8e8 | OK em 89,5 s, high, send 718 ms, call_id `01a2155d-6f40-76b2-9543-cf3b62b5f57c` |
| 5 | 14 | `live_reference…` 1ª parte: referência anexada | OK em 58,8 s, high, attach 1.169 ms, call_id `01a2155e-cd6a-70b8-bd22-a57c98e7e13f` |
| — | 14 | `live_reference…` continuação: `plus` não encontrado em 5 s (conversa ainda carregando imagens), call_id `01a2155f…` | não conta (sem envio) |

| 6 | 14 | `live_reference…` 1ª parte em 10db4d1 | OK em 30,0 s, high, call_id `01a21570-1135-7195-b1dd-d523936104fa` |
| 7 | 14 | `live_reference…` continuação no `chat_url` | OK em 33,6 s, high, new_chat 3.188 ms, call_id `01a21570-86ac-7410-aaa3-e58ad4bcba4e` |

| 8 | 14 | E2E `nycode -p` prompt longo eagle | OK em 49,1 s, high, call_id `01a21571-8d03-771d-8a2a-df97e9929c2c` |
| 9 | 14 | E2E `nycode -p` `output_dir` /tmp/azam-e2e, filename apple | OK em 27,5 s, high, copy 0644 1.175.399 B, call_id `01a21572-95bc-7585-a21d-03eb7595e789` |

Usadas: 9/10. Restantes: 1.

## Surpresas
- 2026-11-25 (tarefa 8): o erro do composer não depende só do tamanho: a 1ª falha (raposa) tinha 207 chars; falhas com 207, 1.400, 1.827 e 515 chars; sucesso com 87.
- 2026-11-25 (tarefa 8, probe sem envio): o controle de esforço é `button[aria-label="Select ChatGPT model"]` (texto = nível atual: Medium/High); abre `role=menu` "Select ChatGPT model" com o item "Power" focado (`keyshortcuts` ArrowLeft/ArrowRight) e um `span[role=slider]` (`aria-valuemin` 0, `aria-valuemax` 2, `aria-valuenow`); ArrowRight até `valuenow==valuemax` → rótulo "High"; Escape fecha e o botão mostra "High". Existe também no modo Create image. Evidência: /tmp/azam-map/reasoning2 (screenshots) e `docs/evidence/sota/reasoning-probe.txt`.
- 2026-11-25 (tarefa 8, `map --create-image` no perfil real): composer, plus, create_image_pill, file_input (`input[type=file]`, oculto), chat_mode por css; new_chat só por aria ("New chat"); send com composer vazio só pela tecla (botão Send existe mas desabilitado); create_image_item não aparece porque a pílula já estava ativa; sem gallery/stop/user_turn numa home vazia.
- 2026-11-25 (tarefa 3): o worker rodou `login` para verificar logs, o que abriu o Chrome do perfil real no desktop até o timeout de 900 s; foi encerrado pelo PID. Briefs seguintes proíbem `login`.

## Decisões
- 2026-11-26 (tarefa 16): o gitleaks do `git-deliver` barrou o publish com 1 achado `generic-api-key` em `docs/evidence/sota/live-continue-dom.html` (commit 3181284). Inspeção com `--redact`: é o atributo `data-content-search-turn-key`, um UUID de turno da conversa (formato 8-4-4-4-12), não credencial; o DOM não tem JWT, `accessToken`, cookie de sessão, e-mail nem `<script>`. Falso positivo: o valor foi zerado no arquivo e o fingerprint do commit histórico entrou em `.gitleaksignore` com o motivo. Scan da branch e da árvore: exit 0.
- 2026-11-25 (tarefa 15, achado F1 do plan-reviewer): o backup `mcp.json.bak-2026-11-25-sota` citado na tarefa 13 não tinha sido criado. Reconstruído depois do fato a partir do `mcp.json` atual com a descrição original da v0.1.0 ("Gera imagens pelo ChatGPT web (Create image) num Chrome dedicado; salva PNG/WebP/JPEG e devolve path + imagem", lida na lista de servidores MCP da sessão); `diff` mostra só a linha `description`. Limite: se a tarefa 13 tivesse mudado outro campo da entrada, o backup não o reverteria; nada indica isso (a tarefa só trocou a descrição). F2 (grafia "artifacts") corrigido no texto da tarefa 13.
- 2026-11-25 (tarefa 14): o gate de cobertura achou `xvfb.rs` <80% porque `--skip live_` também pulava `a_stale_socket_file_is_not_a_live_display` (o nome contém `live_`): esse teste nunca rodou nas suítes de fixture com o filtro. Renomeado para `…_not_a_listening_display`; nenhum outro teste fora de `tests/live.rs` contém `live_`. Também cobertos `run_starter` e `missing_session_env` (a383d93).
- 2026-11-25 (tarefa 12, main thread): o teste `a_sync_step_…` (efe0322) exigia `outcome=ok` para `validate` com prompt vazio; isso contraria AC5 (outcome e `error.kind` por passo). Contrato novo: passo síncrono falho grava `outcome=error` e `error.kind` (vermelho observado: `left: "ok" right: "error"`; verde após `StepRecorder::time` devolver `Result<T, FlowError>` e compartilhar `log_step` com `run`). `tests/otel.rs` ganhou `#![cfg(feature = "otel")]`: sem a feature não há exportador, então os testes não se aplicam (antes 4 falhavam com `--no-default-features`).
- 2026-11-25 (tarefa 13): skill `~/.nycode/agent/skills/azam-images/SKILL.md` (custo: 1 descrição de skill ≈ 230 bytes sempre carregados; corpo só sob demanda), descrição nova no `mcp.json` (backup `mcp.json.bak-2026-11-25-sota`), README (b6e529e). `check-instructions.py`: 7 problemas preexistentes (agent-contract.md linha 43, update-config.md, manifesto de fontes), nenhum da skill nova; `jq` ok; termos do AC17 todos ≥1 na skill (grafia em inglês: "artifacts").
- 2026-11-25 (atualização do plano a pedido do usuário): tarefa 9 teve 2 rodadas (952ede8 preservava a pílula por Range, mas o ProseMirror real não apagava o rascunho restaurado; 8f58e9f limpa com Ctrl+A+Backspace antes de `create_image` e digita com Ctrl+End). Tarefa 10 herda a ordem do fluxo e a receita de esforço confirmadas na tarefa 8. Regra do ledger: só conta tentativa que chegou ao passo `send`.
- 2026-11-25 (tarefa 8): causa do erro do composer, observada no artefato `01a214d7…` (`docs/evidence/sota/live1-*`): (1) `composer_state_script` lê `innerText` do composer, que inclui o texto da pílula `Create image` (`span contenteditable=false`); `clear_composer` vê "rascunho", `focus_composer_script` faz `selectAllChildren` e Backspace/`insertText` apagam a pílula (screenshot sem pílula) — o modo imagem se perde em toda chamada; (2) o clique confiável no Send usa um ponto medido enquanto o composer cresce para várias linhas (Send em y≈357 vazio, y≈446 com o texto): o clique cai no texto, nada é enviado e o estado final é Send visível/habilitado com o texto intacto. Explica o padrão: 87 chars (1 linha) ok; 207/515/1.400/1.827 chars (várias linhas) falham. Hipóteses send_disabled e slowclear descartadas pelo estado `send.disabled=false`, `stop.visible=false`, URL sem `/c/`. A 2ª geração de repro não foi gasta.
- 2026-11-25 (tarefa 8): console mostrou React #418 (hidratação) e Statsig; sem relação comprovada com o envio.
- 2026-11-25 (tarefa 2): `browser/mod.rs` usa `chatgpt::selectors::PAGE_STATE_SCRIPT` (uso circular entre módulos do mesmo crate, válido em Rust); aceito para não mudar lógica no refactor.
- 2026-11-25 (tarefa 9): contrato novo do envio. O texto do composer exclui nós `[contenteditable="false"]` (a pílula não é rascunho); foco = cursor colapsado no fim; limpar rascunho seleciona só o conteúdo editável após a pílula; pílula presente antes e ausente depois de digitar → erro `internal` ("a pílula Create image foi removida…"). Envio: Send habilitado ≤5 s (senão `send_disabled`), 2 leituras iguais do ponto a cada 150 ms (≤3 s) + `elementFromPoint(...).closest('button')` no Send, clique; confirmação por composer vazio, URL `/c/` nova, Stop ou turno do usuário novo (`classify_submit`/`next_action`); sem sinal 2,5 s após o clique → Enter UMA vez; 20 s no total; depois de qualquer sinal nunca reenvia. Falha: `send_disabled`, `send_ignored` (Send visível e habilitado, clique+Enter ignorados) ou `composer_stuck` (texto lá, Send fora de vista). Old/new: o fixture `mode=stuck` (Send visível, nunca aceita) antes dava `composer_stuck` após 8 s; agora dá `send_ignored` após 20 s (`tests/contract/artifacts.rs` atualizado); o prefixo "o ChatGPT não aceitou a mensagem" fica. Limite conhecido: `send_visible` vem dos seletores css do Send; um Send achado só pela árvore ARIA e ignorado vira `composer_stuck`.
- 2026-11-25 (tarefa 9, follow-up após o live): o clear por Range "depois da pílula" não apaga no ProseMirror real (o ChatGPT restaurou o prompt de 1.827 chars como rascunho; erro "não consegui limpar um rascunho antigo" antes do envio, nada enviado). Receita confirmada por probe CDP sem envio (`/tmp/azam-map/composer2`): pílula real = `span[data-inline-selection-pill][data-system-hint-type="picture_v2"]` (contenteditable=false) dentro do `<p>` do composer, com o label e um espaço; limpar = foco + Ctrl+A (modifiers 2, `a`/`KeyA`/65) + Backspace → `<p data-empty-paragraph>` (também apaga a pílula); digitar mantendo a pílula = foco + Ctrl+End (`End`/35, modifiers 2) + `Input.insertText`. Contrato novo (substitui o clear por Range e o `selectAllChildren`): o rascunho é limpo no step `new_chat` ANTES de `create_image`; `type` só foca + Ctrl+End e digita; se o composer já tem texto editável (rascunho que voltou, texto dobrado) ou o texto não confere, o fluxo refaz uma vez: Ctrl+A+Backspace (step `new_chat`), `create_image`, `type`; segunda falha → erro `internal`. Pílula sumida após digitar continua erro `internal`.
- 2026-11-25 (tarefa 10): decisões. (1) Layout de `src/chatgpt/`: um só `options.rs` (validação, sufixo de prompt, alvo da conversa e o passo `attach`) em vez de `attach.rs`+`options.rs`; `locate.rs` fica (depende do registro de elementos, não é genérico) e a pasta tem 7 arquivos; o passo `reasoning` mora em `compose.rs`, a conversa em `flow.rs`, dimensões e cópia em `download.rs`. (2) `conversation_url` é validada como `https://chatgpt.com/c/<id>`, mas a navegação usa origem+query de `AZAM_IMAGES_URL` com o caminho `/c/<id>` (idêntico em produção; permite o fixture). Conversa que não abre em `/c/<id>` ou não estabiliza em 15 s → `internal`. (3) `filename` é só o radical: a extensão vem do mime (`gato.png` vira `gato.png.png`; nada é removido). (4) Cópia em `output_dir` com 0644 (o usuário pediu o arquivo lá); `out/` segue 0600; diretório criado com 0700 só se faltar e um existente mantém o modo. (5) Esforço: erro de CDP no meio do passo vira `unavailable` com `warn!` (não derruba a geração). (6) `Generated.reasoning_effort` e `SavedImage.{dimensions,output_path}` existem para o structuredContent da tarefa 11; o texto de sucesso só ganha ` [cópia: <path>]` quando há `output_dir`. (7) Fora dos arquivos da tarefa: `src/telemetry/trace.rs` (`StepRecorder::set_reasoning`, lido pelo `CallGuard` para `reasoning_effort` do `calls.jsonl`) e `src/chatgpt/mod.rs` (`mod options` + reexports).

- 2026-11-25 (tarefa 11): decisões. (1) Ajuste de UX da tarefa 10 (old/new): `filename` com extensão de imagem conhecida (`.png`, `.jpg`, `.jpeg`, `.webp`, sem distinguir caixa) perde essa extensão uma vez antes de anexar a do mime; antes `gato.png` virava `gato.png.png`, agora `gato.png`; `.png` sozinho, `  .png` e `gato.gif` seguem as regras antigas (rejeita, rejeita, vira `gato.gif.png`). Substitui a decisão (3) da tarefa 10. (2) Erro de `generate_image` leva `structuredContent` `{call_id, error_kind, artifacts_dir|null}` além do texto de sempre (rmcp 3.11 tem `structured_error`, mas ele trocaria o texto; montado à mão); não segue o `outputSchema`, que descreve só o sucesso (clientes pulam a validação com `isError`). Erro de `bridge_status` fica só texto. (3) `output_schema = schema_for_output::<T>()` do rmcp (descreve a forma serializada; `Option` sem `skip` é obrigatório e vira `["T","null"]`: `copy_path`, `width`, `height` são sempre presentes, `null` quando faltam). `jsonschema` não está no lock: o teste valida campos obrigatórios, chaves desconhecidas e tipos contra o schema gerado com um verificador de ~30 linhas. (4) `bridge_status`: arquivos novos `src/status.rs` (tipos e snapshot) e `src/telemetry/report.rs` (leitor de `calls.jsonl`, `--since`, agregação; telemetry = 7 arquivos); `src/map.rs` ganhou `load_home` e `locate_all`, usados por `map` e por `check_ui` (sem duplicar). Sem `check_ui` nada é criado: o lock só é testado se `profile.lock` já existe. `check_ui` pega o lock sem esperar (`ocupado` se em uso), tem teto de 90 s, obedece cancelamento/SIGTERM como `generate_image` e não grava linha em `calls.jsonl`. Login conhecido = última linha com `outcome=ok` (`ok`) ou `error_kind=login_required` (`login_required`), senão `unknown`. (5) `report`: nearest-rank `ceil(p·n/100)`; `--since` aceita `\d+(m|h|d)` ≥ 1 e ≤ 10 anos; inválido = uso (exit 2); não carrega config nem cria o home; strategies fora de css/aria/key não são contadas; sem `reasoning_effort` conta como `unknown`. (6) Fora dos arquivos da tarefa: `src/browser/{mod,xvfb}.rs` (`display_accepts`, read-only), `src/telemetry/mod.rs` (`pub mod report`), `src/chatgpt/options.rs` (ajuste de UX), `tests/contract/{main,options,status}.rs` (tools/list agora tem 2 tools: o teste de options acha `generate_image` por nome) e `tests/report_cli.rs`. `src/mcp.rs` ficou em 798 linhas: qualquer acréscimo exige dividir.
- 2026-11-25 (tarefa 14, gate live, call `01a2153d…`): (1) `attach` dava `attach_failed` com o anexo no composer: a UI real não tem `data-testid`, `blob:` nem "Remove file"; o anexo é `div.composer-attachment-surface` (o `span` interno repete a classe) em `[data-composer-attachments]` com botão `Remove <nome>`. Contrato novo (old/new): contagem de `div.composer-attachment-surface` na área == N, sem `[aria-busy=true]`/`[role=progressbar]`/`.animate-spin` DENTRO da área, 2 leituras de 500 ms (fallback antigo só sem a área). O input é `Attach photos`, nunca o de `capture`; `map --attach` usa o mesmo localizador (antes pegava o 1º input, o da câmera). (2) `reasoning` dava `unavailable` em 75 ms: o controle ainda não estava montado e não havia espera; agora espera até 5 s, seletor `button[data-composer-navigation-target="reasoning"]` (fallback no aria-label), lê `data-selected-reasoning-effort` antes do texto e confirma por atributo OU texto. (3) `long_prompt()` de `tests/live.rs` tinha <1.500 chars e a asserção falhava antes do envio: texto de design (proporções em unidades, paleta, marcas) e teste sem rede `long_prompt_is_long_enough` (≥1.700). Custo: nenhum byte sempre carregado; `reasoning` sem controle agora espera 5 s antes de `unavailable`.
- 2026-11-25 (tarefa 14, continuação, call `01a2155f…`, `docs/evidence/sota/live-continue-*`): a conversa real ainda mostrava a imagem antiga como placeholder (`[data-response-body] … Placeholder-…` + `[role=status]` "Loading images…") e o `+` só ficou disponível depois de 5 s. Contrato novo (old/new): a conversa só estabiliza com 2 leituras iguais E sem "Loading images…"/`Placeholder-` (teto 30 s, antes 15 s com erro `internal`; agora `warn` e segue), baseline de `src` tomado depois; `+` e "Create image" esperam 15 s (`CONVERSATION_STEP_WAIT`) numa conversa (5 s na conversa nova), com `waited_ms` no log de locate; o turno do usuário conta também `[data-markdown-text-tone="user-message"]` e `.rich-text-user-turn` (sinal de envio e assinatura da conversa; a assinatura conta turnos por `[data-message-author-role]` ou esses). Mudou de `internal` (15 s) para seguir com aviso após 30 s.

## Resultados
- Tarefa 1 (2026-11-25): tag `v0.1.0` em `722ea5e`; branch `feat/sota-bridge`; binário v0.1.0 copiado para `~/.local/share/azam-images-bridge/bin/azam-images-bridge.v0.1.0` (3.420.440 bytes, sha256 `26f883bc8ab16460e3025a21a01a92bd1ffa50b8183ef31a0592760d07813312`). Teto de binário (A8): 3.420.440 + 3 MB = 6.566.168 bytes.
- Tarefa 2 (2026-11-25): `src/chatgpt/` (mod, flow, compose, selectors, download) separado de `src/browser/` (mod, cdp, process); `tests/mcp_contract.rs` → `tests/contract/{main,basic}.rs`; `Generated`/`LOGIN_REQUIRED` foram para `chatgpt`. Testes antes/depois idênticos: padrão 37 unit + 3 contrato + 1 probe_cli passam (11+2 ignorados); `--ignored --skip live_` 11 contrato + 2 probe_cli passam. Clippy `-D warnings` e structure sem findings.
- Tarefa 3 (2026-11-25): `src/telemetry/{mod,calls,otel}.rs`; feature `otel` default; opentelemetry/sdk/otlp 0.33.1 + tracing-opentelemetry 0.34.0 (um só opentelemetry no lock), reqwest 0.13.5 `rustls-no-provider` + ring via `install_default` no `main`, aws-lc-rs fora do lock; batch com runtime tokio (feature sdk `experimental_trace_batch_span_processor_with_async_runtime`); binário release 5.259.072 bytes (teto 6.566.168).
- Tarefa 6 (2026-11-25): `src/browser/xvfb.rs` (`DisplayTarget`, `ensure_display` com starter `systemctl --user start` só para `:94`, erro `xvfb_unavailable:`); `serve`/`probe` lançam o Chrome com `DISPLAY` dedicado (`AZAM_IMAGES_DISPLAY`, padrão `:94`; `AZAM_IMAGES_XVFB_WAIT` 1–60 s, padrão 10) ignorando o DISPLAY herdado; `login` segue no desktop. cargo test, `--ignored --skip live_` (11+2), clippy e fmt verdes.
- Tarefa 4 (2026-11-25): `src/telemetry/{error,trace,artifacts}.rs` (ErrorKind/FlowError com classificação dos textos antigos; `StepRecorder` + span por `step` + guard de `calls.jsonl`; captura AC6 entre o `timeout_at` e o `close()`, 5 s próprios, retenção 50) e eventos CDP (`broadcast` 256 + coletor de 100 linhas ≤500 chars; `Runtime.enable`/`Log.enable`). Span raiz com atributos AC7 e `traceparent` de `_meta` como pai (feature `otel`). Mensagem de erro ganha ` (call_id …[, artefatos: <dir>])`. Fixture `stuck` valida screenshot/elements/dom/console, modos 0700/0600 e linha `composer_stuck`. Passos `reasoning`/`attach` ainda não existem (tarefas 9–10).
- Tarefa 5 (2026-11-25): rmcp 3.11 só cancela `RequestContext.ct`; `call()` faz `select!` entre o trabalho, `ct.cancelled()` e o `watch` de shutdown, e o future perdedor é dropado antes do retorno (Drop de `BrowserSession`/`ProfileLock` mata o grupo do Chrome e solta o flock; sem close explícito extra). `CallGuard` grava `cancelled` no Drop. `serve` trata SIGTERM/SIGINT: cancela, espera até 5 s pelas chamadas ativas e sai com código 0 via `process::exit` (a leitura pendente de stdin travaria o shutdown do runtime). Testes `tests/contract/cancel.rs` (cancel + lock livre + SIGTERM) verdes.
- Tarefa 7 (2026-11-25): registro `Element`/`element_spec` em `selectors.rs` (15 elementos, ≥2 estratégias, ordem css → aria → teclado), `src/browser/ax.rs` (`queryAXTree` exato / `getFullAXTree` por substring → `DOM.getBoxModel`) e `src/chatgpt/locate.rs` (`locate`, estratégia em `calls.jsonl.strategies` via `StepRecorder`, warn quando não é css; Enter só após 1,5 s). Fluxo (composer, send, stop, plus, item/pílula Create image, chat mode, gallery) passa pelo registro; `probe.rs` → `map.rs` com `map [--dump] [--create-image] [--attach] [--open]` (`probe` segue como alias). Fixture `mode=nocss`: geração conclui com send/plus por aria. Estratégias não confirmadas listadas em `docs/chatgpt-element-map.md` (tarefa 8).
- Tarefa 9 (2026-11-25): commit VERMELHO `78e7874`; VERDE no commit seguinte (`fix(compose)…`). Fixture ganhou modos combináveis por vírgula (`pill`, `growsend`, `ignoreclick`, `senddisabled`, `slowclear`) e o servidor do teste conta envios (`FIXTURE_SENDS`, GET `/__sent`). Vermelho (código antigo; `cargo test --bin` e `DISPLAY=:94 cargo test --test contract -- --ignored send`): 4 unit (`classify_submit_*`, `enter_is_pressed_*`, `never_resends_*`) falham no `todo!` do stub; 5/5 de fixture falham: `ignored_click_falls_back_to_enter`, `late_composer_clear_…`, `long_prompt_with_pill_and_a_moving_send_…` → "o ChatGPT não aceitou a mensagem: o composer ainda contém o texto" (clique ignorado/Enter inexistente/composer limpo só aos 12 s); `pill_inside_the_composer_survives_typing` → "o ChatGPT respondeu sem imagem… Text reply without image mode" (pílula apagada); `send_that_never_enables_…` → `error_kind` `composer_stuck` em vez de `send_disabled`. Verde: `cargo test --locked` (81 unit + 3 contrato), `DISPLAY=:94 … --ignored --skip live_ --test-threads=1` (20 contrato + 6 probe/map), `send::` repetido 3× sem falha, clippy `--all-features`/`--no-default-features` `-D warnings`, fmt, structure sem findings. "Gera imagem" real fica para o live da tarefa 15.
- Tarefa 9, follow-up (2026-11-25): vermelho `a0584a5` contra o código `952ede8` (`DISPLAY=:94 cargo test --test contract -- --ignored draft`): `restored_draft_is_cleared_before_the_pill_and_the_pill_survives`, `restored_draft_with_pill_and_a_moving_send_generates_an_image` e `basic::old_draft_is_cleared_before_typing` falham com "não consegui limpar um rascunho antigo do composer do ChatGPT" (o fixture `draft` agora ignora Backspace sobre seleção feita por script, como o ProseMirror; o fixture `pill` imita a estrutura real). Verde no commit `fix(compose): limpa o rascunho antes da pílula e digita no fim`. Seletor css principal da pílula: `[data-system-hint-type="picture_v2"]` (os anteriores ficam de fallback). Fluxo (`flow.rs`) mudou além dos arquivos listados na tarefa, por exigência da ordem pedida.
- Tarefa 10 (2026-11-25): params `reference_images`, `aspect_ratio`, `transparent_background`, `conversation_url`, `output_dir`, `filename` em `generate_image`, todos validados antes do lock/Chrome (`validation`); passos `reasoning` (receita da UI real: botão `Select ChatGPT model`, slider por ArrowRight, Escape, rótulo High/Alta; já High = 0 cliques; ausente/falha = `unavailable`) e `attach` (`DOM.setFileInputFiles` no input que aceita imagem, previews sem spinner ≤60 s, pílula recolocada uma vez se sumir); sufixos em inglês fora do limite de 4000; conversa existente com hidratação estável e baseline de `src`; cópia com `create_new` (`-1`, `-2`, `<nome>-<n>`); dimensões PNG/JPEG/WebP lidas do cabeçalho. Fluxo: `new_chat` → `chat_mode` → `create_image` → `reasoning` → `attach` → `type` → `send`. Testes: 102 unit + 5 contrato sem Chrome; fixture `tests/contract/options.rs` (9 casos com Chrome, incl. High, já-High, `noreasoning`, referência com spinner, input `decoyfirst`, pílula perdida, sufixos, conversa, colisão `-1`). Não confirmado na UI real: `upload_preview` (candidatos testid/blob/Remove file), spinner de upload, o item de menu com `input[type=file]` aceitando vários arquivos, `conversation_url` real (hidratação, `[data-message-author-role]`), `containing!("slider")` como fallback ARIA. Nenhuma geração live gasta.
- Tarefa 11 (2026-11-25): `generate_image` com `outputSchema` e `structuredContent` em todo sucesso (`call_id`, `chat_url`, `reasoning_effort`, `duration_ms`, `images[path, copy_path, mime, bytes, width, height]`), texto e blocos `image` iguais; tool `bridge_status {check_ui?}` (read-only, `outputSchema`); subcomando `report [--since] [--json]`; `instructions` do servidor reescritas (uma chamada por imagem, sem loops, timeout, opções com limites, pastas, bridge_status, report); README com as tools. Verificação: `cargo test --locked` (117 unit + 8 contrato + 1 map_cli + 3 report_cli) verde; `DISPLAY=:94 cargo test --locked -- --ignored --skip live_ --test-threads=1` 34 contrato + 6 map_cli verdes (inclui `generate_image` com width/height 32 e `reasoning_effort=high`, erro estruturado, `check_ui` na fixture com 15 elementos e lock livre depois); clippy `--all-features` e `--no-default-features` `-D warnings`, fmt e structure sem findings; nenhuma geração live.
- Tarefa 12 (2026-11-25): matriz AC→teste abaixo; testes novos `tests/otel.rs` (7: receptor OTLP/HTTP fake em 127.0.0.1, protobuf decodificado com `opentelemetry-proto`+`prost` como dev-deps, ambos já no lock nas mesmas versões do exporter 0.33.1/0.14; `tests/contract/` fica com 7 arquivos) e `tests/environment.rs` (4: display morto → `xvfb_unavailable` rápido sem Chrome, `bridge_status check_ui` idem, DISPLAY herdado ignorado, linha JSON de step). `tests/common/mod.rs`: `McpClient::{spawn_with,start_with}`; todo `serve` de teste ganha `AZAM_IMAGES_DISPLAY=:94`, `XDG_STATE_HOME` em tempdir (já existia) e perde `OTEL_EXPORTER_OTLP_*`, `OTEL_SDK_DISABLED`, `AZAM_IMAGES_XVFB_WAIT` herdados. Nenhum arquivo de `src/` mudou. Defeitos de produção achados (itens bloqueados, fora desta tarefa): (a) AC5: steps síncronos (`validate`, `save`, `close`, via `StepRecorder::time`, `src/telemetry/trace.rs:~107`) não gravam linha JSON em `logs/` (só os `run` assíncronos gravam); (b) AC5: a linha de step não tem `trace_id` sem OTLP (`trace_id_of` só existe com camada OTel). Sem geração live. **Defeitos (a) e (b) CORRIGIDOS** (2026-11-25): vermelho `efe0322` (contra 201f879: `a_sync_step_…` 0 linhas `validate` em vez de 1; `step_lines_carry_the_trace_id_…` `trace_id` null no `calls.jsonl`); verde `ad12338` (`StepRecorder::time` faz `info!(step, duration_ms, outcome="ok", "step")` como `run`; `root_span` devolve `(Span, trace_id)` com o id do OTel ou um UUIDv7 simple de 32 hex, gravado no campo `trace_id` do span raiz — linhas de step herdam via `span` do JSON — e em `calls.jsonl` por `CallGuard::with_trace_id`). Verde: `cargo test --locked`, `DISPLAY=:94 … --include-ignored --skip live_ --test-threads=1`, clippy nas duas features, fmt, ≤800 linhas, structure sem findings. `--no-default-features`: unit/contrato verdes; `tests/otel.rs` (4 de 6) falha por não ter gate de feature (exporta OTLP, inexistente sem `otel`), não verificado se já era assim em 201f879.
- Tarefa 14, correção do gate live (2026-11-25): VERMELHO `9a01134` (`test(attach,reasoning)`, fixture com a estrutura real: 4 inputs com aria-label e o de `capture` primeiro, `[data-composer-attachments]` + `.composer-attachment-surface` + `Remove <nome>` sem blob, botão de esforço com `data-composer-navigation-target`/`data-selected-reasoning-effort`, modo `latereasoning` a 1,5 s) contra o código `0ef6ca6`: `DISPLAY=:94 cargo test --test contract -- --include-ignored --skip live_` → 4 falhas (`one_reference_attaches_and_generates`, `two_references_use_the_input_that_accepts_images`, `the_pill_is_restored_when_the_attachment_removes_it`: "os anexos não ficaram prontos em 60 s (previews vistos: 0)"; `a_late_effort_control_is_waited_for`: effort `none`, `unavailable`), e `cargo test --test live long_prompt_is` falhou na asserção de 1.500. VERDE no commit `fix(attach,reasoning)` seguinte; offline, Xvfb e clippy nos checks do handback.
- Tarefa 14, continuação de conversa (2026-11-25): VERMELHO `4ce2773` (`test(conversation)`, fixture `slowconversation`: placeholder → img em 2 s, `+` oculto até 8 s, turno só com `data-markdown-text-tone`) contra o código `dcad8e8`: `a_slow_conversation_waits_for_hydration_and_plus` falha com "elemento `plus` não encontrado (estratégias tentadas: css, aria)". VERDE `3181284` (`fix(conversation)`); `a_conversation_downloads_only_the_new_image` segue verde. Checks finais no handback.

### Matriz AC → teste (tarefa 12)
| AC | Testes (arquivo::nome) |
|---|---|
| AC1 | `tests/contract/send.rs::long_prompt_with_pill_and_a_moving_send_generates_an_image`, `::ignored_click_falls_back_to_enter`, `::late_composer_clear_is_confirmed_by_url_and_stop_without_resending`; unit `compose.rs::classify_submit_confirms_on_any_single_signal`; envio real: live (tarefa 14) |
| AC2 | `contract/send.rs::send_that_never_enables_is_classified_send_disabled`, `contract/artifacts.rs::ignored_send_leaves_artifacts_and_an_error_line` (`send_ignored` + call_id), unit `compose.rs::classify_submit_names_the_failure_when_nothing_confirms`, `::never_resends_once_a_signal_appeared` |
| AC3 | `tests/environment.rs::the_inherited_display_is_ignored`; unit `browser/process.rs::the_service_browser_stays_on_the_dedicated_display_and_login_stays_visible`, `browser/xvfb.rs::{starter_that_brings_the_socket_up_succeeds,other_displays_never_run_the_starter,listening_socket_skips_the_starter}`, `config.rs::display_and_xvfb_wait_validation`; Xvfb real em `:94` pela unit systemd: live (tarefa 14) |
| AC4 | `environment.rs::a_dead_dedicated_display_fails_fast_with_xvfb_unavailable_and_no_chrome`, `::bridge_status_check_ui_also_refuses_a_dead_display`; unit `xvfb.rs::missing_socket_and_idle_starter_fail_fast_with_the_stable_prefix` |
| AC5 | `environment.rs::an_async_step_is_one_json_log_line_with_call_id_and_duration` (+ `a_sync_step_…`, `step_lines_carry_the_trace_id_…`), `contract/artifacts.rs`, `contract/cancel.rs` (linhas de `calls.jsonl`), unit `telemetry/{calls,trace}.rs` |
| AC6 | `contract/artifacts.rs::ignored_send_leaves_artifacts_and_an_error_line` (screenshot, DOM, elementos, console, 0700/0600, sufixo `(call_id …, artefatos: …)`), `::validation_errors_have_no_artifacts`; unit `telemetry/artifacts.rs::{retention_keeps_the_newest_50,prune_removes_only_old_directories,private_modes}` |
| AC7 | `tests/otel.rs::{the_root_span_and_the_step_span_reach_the_collector_with_the_semconv_attributes,the_traces_endpoint_variable_is_used_as_is,traceparent_in_meta_becomes_the_parent_of_the_root_span,a_garbage_traceparent_is_ignored_and_the_call_still_exports,without_an_otlp_endpoint_there_is_no_connection_even_with_other_variables_pointing_at_it,otel_sdk_disabled_wins_over_the_endpoint,a_generation_exports_one_span_per_flow_step_under_the_root}`; unit `telemetry/mod.rs::otlp_env_matrix`, `trace.rs::traceparent_becomes_the_remote_parent`; backend OTLP real: não há (só coletor fake) |
| AC8 | `tests/report_cli.rs::{json_report_aggregates_the_window_and_skips_bad_lines,text_report_is_readable_pt_br_and_empty_state_works,invalid_since_is_a_usage_error}`; unit `telemetry/report.rs` |
| AC9 | `contract/options.rs::{one_reference_attaches_and_generates,two_references_use_the_input_that_accepts_images,the_pill_is_restored_when_the_attachment_removes_it}` (fixture com spinner); unit `options.rs::previews_are_ready_when_enough_and_not_busy`; UI real: live (tarefa 14) |
| AC10 | `contract/options.rs::invalid_options_are_rejected_before_the_lock_and_chrome`; unit `options.rs::{reference_images_*,dot_dot_cannot_climb_out_of_a_root}` |
| AC11 | `contract/options.rs::aspect_ratio_and_transparency_are_appended_to_the_text`, `contract/status.rs::generate_image_returns_structured_content_with_dimensions_and_effort`; unit `options.rs::{aspect_ratio_accepts_only_the_listed_values,prompt_suffix_*}`, `download.rs::dimensions_*` |
| AC12 | `contract/options.rs::a_conversation_downloads_only_the_new_image`; unit `options.rs::{conversation_url_is_only_a_chatgpt_conversation,conversation_target_*}`; conversa real: live (tarefa 14) |
| AC13 | `contract/options.rs::output_dir_and_filename_copy_without_overwriting`, `::invalid_options_are_rejected_*`; `contract/basic.rs::ok_saves_png_and_returns_path_chat_and_image_block` (0600 em `out/`); unit `download.rs::{output_names_never_collide_*,several_images_*,existing_output_dir_*}`, `options.rs::{filename_rules,a_known_image_extension_*,output_dir_must_*}` |
| AC14 | `contract/status.rs::{status_without_check_ui_opens_no_chrome_and_creates_nothing,status_reads_the_last_call_and_the_login_from_calls_jsonl,status_check_ui_maps_the_fixture_home_and_releases_the_lock}`; unit `status.rs`; `environment.rs::bridge_status_check_ui_also_refuses_a_dead_display` |
| AC15 | `contract/cancel.rs::{client_cancel_closes_chrome_frees_the_lock_and_logs_cancelled,sigterm_exits_cleanly_without_an_orphan_chrome}`; unit `trace.rs::guard_writes_cancelled_when_dropped_unfinished` |
| AC16 | `contract/status.rs::{tools_list_shows_two_tools_with_input_and_output_schemas,generate_image_returns_structured_content_with_dimensions_and_effort,a_failed_generation_adds_ids_to_structured_content}`; unit `mcp.rs::{success_carries_structured_content_*,the_checker_rejects_*,the_status_output_matches_its_schema}` |
| AC17 | live (tarefa 14) / tarefa 13 (skill: grep + `check-instructions.py`); sem teste Rust |
| AC18 | `contract/options.rs::{reasoning_goes_to_high_before_the_send,an_effort_already_high_is_confirmed_without_clicks,without_the_effort_control_the_image_still_generates}`; unit `compose.rs::{effort_labels_*,slider_goes_right_until_the_max_*,reasoning_effort_values_*}`; UI real: live (tarefa 14) |
| AC19 | `tests/map_cli.rs::{map_falls_back_to_the_accessibility_tree_without_css,generation_without_css_selectors_finds_plus_and_send_by_aria}`; unit `selectors.rs::{registry_covers_the_fifteen_elements_*,strategies_run_css_then_aria_then_key}`, `locate.rs::{key_waits_for_css_and_aria_*,not_found_names_the_element_*}`, `ax.rs` |
| AC20 | `tests/map_cli.rs::{map_reports_every_element_with_its_strategy,map_create_image_and_attach_never_send_a_prompt,probe_*}`; perfil logado real: live (tarefa 14) |

Só-live (parte real): AC1 (envio/geração real), AC3 (unit Xvfb real), AC9/AC12/AC18/AC20 (UI real), AC17 (skill, tarefa 13), AC7 contra backend real.

### Gate final (tarefa 14), head 10db4d1 (+ ledger 1f3b898)

- Offline (exit 0): fmt; clippy `-D warnings` all-features e no-default-features; `cargo test` no-default-features; llvm-cov total 91,91%, mínimo 81,65%, 23 arquivos, nenhum <80%; shellcheck; `systemd-analyze --user verify`; `cargo audit` (1 aviso permitido RUSTSEC-2026-0543 chrono); structure.py 0 findings; maior arquivo `src/mcp.rs` 800; binário 5.663.696 B (teto 6.566.168). Logs: `evidence/sota/gate-final-run.log`, `gate-offline.txt`.
- Live: prompt longo, 16:9 transparente, referência, continuação no `chat_url` — todos OK com `reasoning_effort=high` (ledger 2–7).
- `map` no perfil real com `--create-image --attach`: exit 0, `upload_preview` e `reasoning_control` por css (`evidence/sota/gate-map.txt`).
- E2E `nycode -p --no-session`: eagle OK; `output_dir`/`filename` gerou `/tmp/azam-e2e/apple.png` 0644; `bridge_status check_ui:true` saudável, logado, lock livre, sem clicar (`gate-e2e-{1,2,3}.txt`).
- `report --since 3h` exit 0 com estratégia por elemento e `reasoning_effort` (`gate-report.txt`).
- `pgrep` do perfil vazio; `xdotool` em `:0`: nenhuma janela Chrome do perfil azam.
- Achado não bloqueante: o cliente nycode só mostra o texto do resultado; `reasoning_effort`, width e height estão apenas no `structuredContent`, e o agente os tirou de `calls.jsonl`/`file`. Follow-up: incluí-los no texto (exige dividir `src/mcp.rs`, que está em 800 linhas).


### Entrega (tarefa 16)

- IA-Brain: `Projects/azam/azam-images-bridge.md` recebeu 5 seções (captura `azam-sota-bridge-2026-11-26`, 4.994 B).
- Entrega: PR squash de `feat/sota-bridge` para `main` via git-delivery; sem CI remoto no repo (sem `.github/workflows`), gate local na head 10db4d1 (só docs depois).
