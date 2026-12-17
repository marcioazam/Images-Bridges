# PRD — azam-images-bridge

Status: verificado no código e nos registros, exceto onde marcado **(proposto)**.
Decisões de arquitetura referenciadas: [../decisions/](../decisions/README.md).

## 1. Problema

O dono quer gerar imagens pelo ChatGPT web (modo "Create image") a partir de sessões do nycode, sem pagar API de imagem e sem abrir o navegador manualmente. A alternativa de API paga existe, mas o fluxo web já está incluído na assinatura ChatGPT da conta.

Desde 2026-12-11 há um segundo provedor no mesmo servidor, a pedido do dono: **NanoBanana**, os modelos Gemini Image (Nano Banana 3, 2.1, 2 Lite, Pro) pelo Google Flow web, num projeto da conta Google dele ([ADR-0011](../decisions/0011-provedor-nanobanana-google-flow.md)). No Flow, as gerações custam 0 crédito e têm cota diária por modelo.

## 2. Usuário

Um único usuário: o dono do projeto, na própria máquina, consumindo pelo nycode (`~/.nycode/agent/mcp.json`, transporte stdio). Não há multiusuário, rede nem distribuição.

## 3. Objetivos

- Uma chamada MCP → uma imagem (ou mais) gerada no chatgpt.com ou no Google Flow, salva em disco com path, mime, dimensões e a URL do chat ou do projeto.
- Chrome sempre invisível, num Xvfb dedicado (`:94`), nunca no display do desktop (ADR-0005).
- Diagnóstico local completo de cada falha (logs JSON, `calls.jsonl`, artefatos com screenshot/DOM).
- Resiliência a mudanças de UI do chatgpt.com e do Flow: mapa de elementos com fallback css→aria→teclado (ADR-0006).

## 4. Não-objetivos

- Não é produto público: repo privado, `publish = false` no `Cargo.toml`.
- Sem API paga de imagem. Só provedores pela UI web com a conta do dono: ChatGPT e, desde 2026-12-11, Google Flow (ADR-0011, que supera o antigo "sem Gemini ou outros provedores").
- Sem geração em lote, loops automatizados ou fila assíncrona (uso sob demanda; ADR-0009).
- Sem ferramenta de edição com máscara (editar é gerar de novo com a imagem como referência; prompt `nanobanana_edit`), sem apagar chats, sem Playwright como dependência (ADR-0003), sem canário agendado.

## 5. Requisitos funcionais

### Tools MCP (verificado em `src/mcp/`, contrato no `README.md`)

- `generate_image`: `prompt` (1–4000 chars, obrigatório), `timeout_seconds` (30–480, padrão 300, inclui a fila do lock), `reference_images` (1–4 PNG/JPEG/WebP ≤ 20 MB sob `$HOME`/`/tmp`), `aspect_ratio`, `transparent_background`, `conversation_url` (`https://chatgpt.com/c/<id>`), `output_dir`, `filename`. Sucesso: texto + bloco `image` por arquivo ≤ 8 MB + `structuredContent` (`outputSchema`). Erro: `isError` + `structuredContent` `{call_id, error_kind, artifacts_dir|null}`. Progresso a cada 10 s com `progressToken`.
- `bridge_status` (`check_ui` opcional): versão, Xvfb, perfil, lock, login conhecido, últimas chamadas; com `check_ui: true` abre o Chrome no Xvfb e devolve a estratégia vencedora por elemento sem digitar nem enviar.
- `generate_image_nanobanana`: `prompt` (1–4000 chars, obrigatório), `model` (`nano-banana-3` padrão, `nano-banana-2.1`, `nano-banana-2-lite`, `nano-banana-pro`), `aspect_ratio` (14 valores, padrão `1:1`), `resolution` (`1k`/`2k`, só NB3, padrão `2k`), `reasoning` (`low`/`medium`/`high`, NB3 e NB2.1, padrão `high`), `count` (1–4), `download` (`original`, `2k`, `4k`), `reference_images`, `output_dir`, `filename`, `timeout_seconds`. Opção que o modelo não tem é `validation` antes do Chrome. O projeto vem só de `AZAM_IMAGES_FLOW_URL`. Sucesso e erro têm a mesma forma do `generate_image`, mais `project_url`, `media_ids`, `titles`, `credits`, `agent` e, só quando o Flow entrega outra quantidade ou proporção (±3%), `warnings` (também no `calls.jsonl`; as imagens ficam). No compositor do agente do Flow a geração vai pelo comando direto `/image` com o prompt literal, ajusta as opções no gatilho de configurações que o chip do `/image` mostra (não escreve "Padrões de imagem"; `agent.confirm` é `null`) e nunca confirma pelo agente (`no_image`, `o agente do Flow pediu confirmação antes de gerar; o bridge não confirma`).
- `nanobanana_status` (`check_ui` opcional): o mesmo do `bridge_status` para o perfil do Flow, e diz se `AZAM_IMAGES_FLOW_URL` está configurada; com `check_ui` mapeia também as opções vivas (modelos, proporções, grupos) e, no compositor do agente do Flow, lê o diálogo de configurações do agente e o sub-painel "Padrões de imagem" (`agent`, `agent.image_defaults`; `options` vem dele); `probe_commands` (só com `check_ui`) digita um `/` para ler os comandos e o apaga. `probe_image_command` (só com os dois) clica no `/image`, lê como o compositor o mostra (`agent.image_command`), lê o popover do gatilho que o chip mostra sem escolher nada (`agent.image_command.settings`, `direct_settings.html`) e limpa, sem enviar. Com `check_ui`, `grid` lê a grade sem rolar nem clicar (`top`, `pending`, `tiles` com `index`, `staged_upload` e `redo`), sem id, título ou URL.
- Prompts MCP: `nanobanana_image`, `nanobanana_edit` e `chatgpt_image` levam a uma chamada bem montada.

### Subcomandos (verificado em `src/main.rs`)

- `serve` — servidor MCP stdio.
- `login [--nanobanana]` — sessão humana no desktop para gravar a sessão no perfil dedicado (ChatGPT ou, com `--nanobanana`, o perfil do Flow).
- `map [--dump] [--create-image] [--attach] [--open]` — mapeia elementos sem enviar nada.
- `report [--since <N>(m|h|d)] [--json]` — estatísticas do `calls.jsonl` (padrão 24h).
- `probe --dump <dir> [--click-plus]` — oculto, alias legado do `map` (captura DOM para reajustar seletores).

## 6. Requisitos não funcionais

- **Limites**: prompt 1–4000 chars; timeout 30–480 s; imagem > 8 MB volta só como path; referências ≤ 20 MB.
- **Serialização**: uma geração por vez em cada perfil (flock `profile.lock` do GPT e `flow-profile.lock` do NanoBanana; ADR-0004); os dois provedores podem gerar ao mesmo tempo; a espera conta no timeout e esgota com `busy`.
- **Privacidade dos artefatos**: `out/` 0600, artefatos de erro 0700/0600, retenção dos últimos 50 diretórios, logs diários com retenção de 14 dias; logs gravam sha256 + 80 chars do prompt (inteiro só em `RUST_LOG=debug`); artefatos contêm DOM com dados da conta — verificado no registro SOTA (A3/A6) e no README.
- **Chrome invisível**: `serve`, `map` e `bridge_status` ignoram o `DISPLAY` herdado e usam o display dedicado (ADR-0005); headless rejeitado (mais detectável pelo Cloudflare — fonte: pesquisa registrada no SOTA).
- **Observabilidade**: JSON por passo com `trace_id`, `call_id` (UUIDv7), `duration_ms`, `outcome`; OTLP só com variável de ambiente explícita (ADR-0008).
- **Cancelamento**: `notifications/cancelled` e SIGTERM/SIGINT encerram o Chrome, liberam o lock e gravam `cancelled` (verificado na tarefa 5 do SOTA).

## 7. Métricas de sucesso

Medíveis hoje com `azam-images-bridge report` (verificado em `src/telemetry/report.rs`):

- Taxa de sucesso (ok / total de chamadas no período).
- p50/p95 nearest-rank de duração, global e por passo.
- Contagem por `error_kind` (a falha dominante histórica foi `composer_stuck`, corrigida na tarefa 9 do SOTA).
- Estratégia vencedora por elemento (css/aria/key) — aumento de `aria`/`key` é sinal de mudança de UI.
- Contagem de `reasoning_effort` (`high` vs `unavailable`).

## 8. Riscos

- **ToS OpenAI**: automatizar o ChatGPT web é proibido pelos termos e pode suspender a conta. Aceito pelo dono (ADR-0009); mitigação: uso sob demanda, sem loops.
- **Termos do Google Flow**: os termos próprios do Flow não foram lidos. Os termos gerais do Google restringem meios automatizados. O risco foi estendido e aceito no ADR-0011, com a mesma mitigação.
- **Mudança de UI do chatgpt.com ou do Flow**: quebra seletores. Mitigação: registro de elementos com fallback (ADR-0006), erro explícito `element_not_found`, procedimento de re-mapeamento em [../operations.md](../operations.md) e mapas em [../chatgpt-element-map.md](../chatgpt-element-map.md) e [../flow-element-map.md](../flow-element-map.md).
- **Sessão expirada**: cookie rotacionado ou invalidado → `login_required` sem digitar nada; re-login manual.
- **Cloudflare/captcha** no Chrome do Xvfb: aparece como não-logado.

## 9. Dependências

- Chrome em `/usr/bin/google-chrome` (env `AZAM_IMAGES_CHROME`), Xvfb `:94` (unit systemd de usuário), systemd --user com `XDG_RUNTIME_DIR`/D-Bus.
- Conta ChatGPT logada no perfil dedicado; conta Google logada no perfil do Flow, com acesso ao projeto de `AZAM_IMAGES_FLOW_URL`.
- nycode como cliente MCP (envia `progressToken` e rearma timeout a cada notificação — verificado no código do nycode, citado no registro de 2026-11-25).
- Crates: `rmcp` 3.11, `tokio`, `tokio-tungstenite`, opentelemetry 0.33 (feature `otel` default) — ver `Cargo.toml`.

## 10. Fora de escopo

Qualquer uso além do dono; publicação em crates.io (`publish = false`); integração com Martha/Hermes (decisão D2 de 2026-11-25: consumidor só nycode).

## 11. Questões abertas

- **(proposto, follow-up do registro SOTA)** Passar `reasoning_effort`/`width`/`height` também no texto de sucesso (hoje só no `structuredContent`). O bloqueio antigo saiu: `src/mcp.rs` foi dividido em `src/mcp/` em 2026-12-11.
- **(proposto, nota do registro de 2026-11-25)** Extrair crate compartilhado com a martha-voz (`cdp.rs`, `process.rs`, composer duplicados) depois que `feat/martha-voz` for entregue.
- Estratégias `aria`/`key` de vários elementos ainda marcadas "não confirmado" em [../chatgpt-element-map.md](../chatgpt-element-map.md).
