# PRD — azam-images-bridge

Status: verificado no código e nos registros, exceto onde marcado **(proposto)**.
Decisões de arquitetura referenciadas: [../decisions/](../decisions/README.md).

## 1. Problema

O dono quer gerar imagens pelo ChatGPT web (modo "Create image") a partir de sessões do nycode, sem pagar API de imagem e sem abrir o navegador manualmente. A alternativa de API paga existe, mas o fluxo web já está incluído na assinatura ChatGPT da conta.

## 2. Usuário

Um único usuário: o dono do projeto, na própria máquina, consumindo pelo nycode (`~/.nycode/agent/mcp.json`, transporte stdio). Não há multiusuário, rede nem distribuição.

## 3. Objetivos

- Uma chamada MCP → uma imagem (ou mais) gerada no chatgpt.com, salva em disco com path, mime, dimensões e URL do chat.
- Chrome sempre invisível, num Xvfb dedicado (`:94`), nunca no display do desktop (ADR-0005).
- Diagnóstico local completo de cada falha (logs JSON, `calls.jsonl`, artefatos com screenshot/DOM).
- Resiliência a mudanças de UI do chatgpt.com: mapa de elementos com fallback css→aria→teclado (ADR-0006).

## 4. Não-objetivos

- Não é produto público: repo privado, `publish = false` no `Cargo.toml`.
- Sem API paga de imagem, sem Gemini ou outros provedores.
- Sem geração em lote, loops automatizados ou fila assíncrona (uso sob demanda; ADR-0009).
- Sem edição de imagem, sem apagar chats, sem Playwright como dependência (ADR-0003), sem canário agendado.

## 5. Requisitos funcionais

### Tools MCP (verificado em `src/mcp.rs`, contrato no `README.md`)

- `generate_image`: `prompt` (1–4000 chars, obrigatório), `timeout_seconds` (30–480, padrão 300, inclui a fila do lock), `reference_images` (1–4 PNG/JPEG/WebP ≤ 20 MB sob `$HOME`/`/tmp`), `aspect_ratio`, `transparent_background`, `conversation_url` (`https://chatgpt.com/c/<id>`), `output_dir`, `filename`. Sucesso: texto + bloco `image` por arquivo ≤ 8 MB + `structuredContent` (`outputSchema`). Erro: `isError` + `structuredContent` `{call_id, error_kind, artifacts_dir|null}`. Progresso a cada 10 s com `progressToken`.
- `bridge_status` (`check_ui` opcional): versão, Xvfb, perfil, lock, login conhecido, últimas chamadas; com `check_ui: true` abre o Chrome no Xvfb e devolve a estratégia vencedora por elemento sem digitar nem enviar.

### Subcomandos (verificado em `src/main.rs:13-17`)

- `serve` — servidor MCP stdio.
- `login` — sessão humana no desktop para gravar a sessão no perfil dedicado.
- `map [--dump] [--create-image] [--attach] [--open]` — mapeia elementos sem enviar nada.
- `report [--since <N>(m|h|d)] [--json]` — estatísticas do `calls.jsonl` (padrão 24h).
- `probe --dump <dir> [--click-plus]` — oculto, alias legado do `map` (captura DOM para reajustar seletores).

## 6. Requisitos não funcionais

- **Limites**: prompt 1–4000 chars; timeout 30–480 s; imagem > 8 MB volta só como path; referências ≤ 20 MB.
- **Serialização**: uma geração por vez no perfil (flock `profile.lock`; ADR-0004); a espera conta no timeout e esgota com `busy`.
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
- **Mudança de UI do chatgpt.com**: quebra seletores. Mitigação: registro de elementos com fallback (ADR-0006), erro explícito `element_not_found`, procedimento de re-mapeamento em [../operations.md](../operations.md).
- **Sessão expirada**: cookie rotacionado ou invalidado → `login_required` sem digitar nada; re-login manual.
- **Cloudflare/captcha** no Chrome do Xvfb: aparece como não-logado.

## 9. Dependências

- Chrome em `/usr/bin/google-chrome` (env `AZAM_IMAGES_CHROME`), Xvfb `:94` (unit systemd de usuário), systemd --user com `XDG_RUNTIME_DIR`/D-Bus.
- Conta ChatGPT logada no perfil dedicado.
- nycode como cliente MCP (envia `progressToken` e rearma timeout a cada notificação — verificado no código do nycode, citado no registro de 2026-11-25).
- Crates: `rmcp` 3.11, `tokio`, `tokio-tungstenite`, opentelemetry 0.33 (feature `otel` default) — ver `Cargo.toml`.

## 10. Fora de escopo

Qualquer uso além do dono; publicação em crates.io (`publish = false`); integração com Martha/Hermes (decisão D2 de 2026-11-25: consumidor só nycode).

## 11. Questões abertas

- **(proposto, follow-up do registro SOTA)** Passar `reasoning_effort`/`width`/`height` também no texto de sucesso (hoje só no `structuredContent`). Bloqueio: `src/mcp.rs` está em 798 linhas e o limite é 800 — exige dividir o módulo antes.
- **(proposto, nota do registro de 2026-11-25)** Extrair crate compartilhado com a martha-voz (`cdp.rs`, `process.rs`, composer duplicados) depois que `feat/martha-voz` for entregue.
- Estratégias `aria`/`key` de vários elementos ainda marcadas "não confirmado" em [../chatgpt-element-map.md](../chatgpt-element-map.md).
