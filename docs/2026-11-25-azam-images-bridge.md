# azam-images-bridge — registro de trabalho

Estado: **em andamento**. Início 2026-11-25. Plano aprovado: `~/.nycode/agent/plans/2026-11-25-01a212e9.md` (materializado abaixo).

## Progresso

- [x] 1. Scaffold do repo e registro /docs
- [x] 2. Portar CDP, processo e config
- [x] 3. Unit Xvfb :94 e script de instalação
- [x] 4. Login humano no perfil dedicado
- [x] 5. Spike: capturar DOM do Create image
- [x] 6. Fluxo ChatGPT de geração de imagem
- [x] 7. Servidor MCP generate_image
- [x] 8. Testes unit, fixture fake e contrato MCP
- [x] 9. Registrar no mcp.json do nycode
- [x] 10. Gate final único
- [x] 11. Revisão do plano executado
- [x] 12. Commit local e captura no IA-Brain

## Seletores

Spike em 2026-11-25 (America/Sao_Paulo), Chrome 158 em Xvfb `:94`, perfil dedicado logado, UI em inglês. Script descartável `/tmp/azam-spike.py` (Python + CDP); dumps em `/tmp/azam-spike{3..6}/` (não versionados: contêm dados da conta).

| Etapa | Seletor / sinal observado |
|---|---|
| Login | `probe` → `logged_in: true`, `url https://chatgpt.com/` |
| Modo Chat | `button[aria-pressed]` com texto `Chat` (`aria-pressed="true"` já ativo); `Work` ao lado |
| Botão `+` | `button[aria-label="Add files and more"]`; **só abre com clique confiável** (`Input.dispatchMouseEvent` nas coordenadas); `el.click()` e eventos sintéticos não abrem o menu Radix |
| Item Create image | menu em popover `position: fixed` (`offsetParent` = null → filtrar por `getBoundingClientRect`); itens são `<button>` **sem role**; 1ª linha do `innerText` = `Create image` (2ª = `Visualize anything`); fallback `Criar imagem`; clique confiável |
| Modo imagem ativo | pílula "Create image" dentro do composer; abaixo aparece galeria Trending/Templates com `<img>` de `persistent.oaistatic.com` (**não** são resultado) |
| Composer | `[contenteditable="true"][role="textbox"]` (`aria-label="Ask ChatGPT"`); texto via `Input.insertText` |
| Enviar | `button[aria-label="Send"]` (sem `data-testid`); clique confiável |
| Gerando | URL muda para `/c/<uuid>`; `button[aria-label="Stop"]` visível |
| Resultado | `[data-testid="generated-image-gallery"] [data-testid="generated-image-preview"] img`, `alt="Generated image N"`, `src=blob:https://chatgpt.com/...`; a imagem aparece **antes** do fim (prévia progressiva, poll6 com Stop ainda visível) |
| Fim | `Stop` some (poll8, ~35 s após enviar); esperar 2 polls estáveis sem Stop antes de baixar |
| Download | `fetch(img.src)` dentro da página → `200`, `image/png`, 3 094 223 bytes, magic `89 50 4E 47`, 1216×1293 |
| Turnos | **não** há `data-message-author-role` nem `data-turn` nesta UI; recusa/limite = fim sem galeria → erro com o fim do `innerText` de `main` (≤500 chars) |

Observação: a mensagem enviada apareceu duplicada ("um gato azul em aquarelaum gato azul em aquarela") no spike; o fluxo Rust deve conferir o composer com `composer_holds` antes de enviar e limpar se o texto dobrar.

Cliente nycode (fonte `~/source/nycode`, lida em 2026-11-25): toda chamada de tool MCP manda `_meta.progressToken` (`packages/mcp/src/client.ts:405-409`, via `packages/coding-agent/src/extensions/mcp/tools.ts:150-157`), e cada notificação de progresso rearma o timeout (`client.ts:541`); blocos `image` vão ao modelo (`packages/mcp/src/protocol/content.ts:83-84`, preservados por `output-limit.ts:45`). AC6 e AC10 (bloco image) ficam confirmados no código do cliente.

## Evidência

### Gate final (gate 2 + gate 3, 2026-11-25) — verde

Árvore final: hashes em `docs/evidence/gate3/tree.sha256` (repo sem commits até a tarefa 12).

| Check | Resultado | Fonte |
|---|---|---|
| `cargo fmt --check` | exit 0 | `gate3/fmt.log` |
| `cargo clippy --all-targets --locked -- -D warnings` | exit 0 | `gate3/clippy.log` |
| `cargo test --locked` | 37 unit + 3 contrato + 1 CLI ok; 14 ignorados (Chrome/live) | `gate3/test.log` |
| fixture + cobertura `DISPLAY=:94 cargo llvm-cov --summary-only --show-missing-lines -- --include-ignored --skip live_ --test-threads=1` | 37 + 14 + 3 ok, 0 falhas; linhas por arquivo 80,39%–100% (menor: `browser/cdp.rs` 80,39%), total 88,00% | `gate3/coverage-fixture.log` |
| `scripts/install.sh` | exit 0 (binário da árvore final instalado) | `gate3/install.log` |
| structure (cópia sem `target/`) | 17 arquivos de código, `findings: []` | `gate3/structure.log` |
| Chrome restante no perfil | 0 (o log termina em `leftovers EXIT=1`: é o `grep -c` sem linhas, não falha) | `gate3/leftovers.log` |
| `shellcheck scripts/install.sh` | exit 0 (gate 2; `install.sh` inalterado) | `gate2.hA4kJ5/` |
| `systemd-analyze --user verify` da unit | nenhuma linha sobre ela (gate 2; unit inalterada) | `gate2.hA4kJ5/` |
| live `cargo test --test live -- --ignored` | ok, 42 s, geração real (gate 2) | `gate2.hA4kJ5/` |
| E2E nycode ×3 seguidos (`nycode -p` → `tool_search` → `generate_image`) | 3 PNGs novos (36–42 s), paths existem, magic PNG (gate 2) | `gate2.hA4kJ5/` |
| sessão após 4 gerações | `logged_in: true` (prova do fix de encerramento) | `gate2.hA4kJ5/` |

Reuso com proveniência: entre gate 2 e gate 3 mudaram só `src/probe.rs` (script do menu), formatação de um teste em `process.rs`, `tests/*` e o fixture; nada no caminho `serve` nem em `install.sh`/unit, por isso live, E2E, shellcheck e systemd não foram rerodados.

Mudanças de teste após o gate 2 (nenhuma asserção enfraquecida):
- `tests/common/mod.rs`: o helper fecha o stdin e espera o `serve` sair (até 15 s; senão mata e **falha**), em vez de SIGKILL — o SIGKILL impedia o processo instrumentado de gravar cobertura (0% em todos os arquivos) e agora também exige saída limpa no EOF.
- `tests/probe_cli.rs` (novo): `probe` logado com menu, deslogado, e erro de uso.
- Fixture + `mcp_contract.rs`: modos `draft`, `doubled`, `stuck`, `noplus` (caminhos de erro/retentativa do composer).
- `src/probe.rs`: o dump de menu inclui `<button>` (itens reais não têm role).
- O SIGTERM (exit 143) da cobertura no gate 2 não reproduziu isolado nem na suíte completa (2 execuções verdes); causa não identificada, provável ambiente do gate-runner.

### Gate 1 (2026-11-25, gate-runner, logs `docs/evidence/gate-*.log`): vermelho

- Verdes: install, fmt, clippy `-D warnings`, `cargo test` (36 unit + 3 contrato), shellcheck, systemd verify.
- fixture: 5 falhas `o ChatGPT não aceitou a mensagem: o composer ainda contém o texto` → **defeito do fixture** (o chatgpt.com real esvazia o composer ao aceitar a mensagem, visto no spike; o fake não esvaziava). Corrigido em `tests/fixtures/fake-chatgpt.html`; nenhuma asserção mudou.
- coverage: não medida (mesmas falhas).
- structure: 4 achados só em `target/` (saída de build do cargo, `.gitignore`); o próximo gate roda o `structure.py` numa cópia sem `target/`.
- live + 3 e2e: `login necessário` — **correto**: diagnóstico (`/tmp/azam-login-check.py`) mostrou o perfil real deslogado (botões "Log in" visíveis, "Create image. Log in to use").

### Bug: perfil deslogado após encerrar o Chrome (TDD)

- Atual: `terminate_process_group` mandava SIGTERM ao grupo inteiro; o processo de network service (dono do cookie store) pode morrer antes do browser gravar o cookie de sessão rotacionado. O spike (`/tmp/azam-spike.py`) fazia o mesmo `killpg`. Hipótese de causa do logout entre o último spike e o gate; não provada contra o servidor (alternativa: invalidação do lado da OpenAI).
- Esperado: SIGTERM só ao líder (Chrome), até 10 s para sair; depois SIGKILL no grupo; se o líder não sair, SIGTERM + SIGKILL no grupo como antes.
- Inalterado: sweep do perfil, limpeza total do grupo (AC8).
- Vermelho (código antigo): `terminate_signals_only_the_leader_while_it_shuts_down` FAILED: `helpers must not get SIGTERM while the leader shuts down: "helper-term\nleader-term\n"`. Verde após o fix (mesmo comando). Prova real: gate com 3 e2e seguidos + live e o perfil continuar logado.

### Bug encontrado no spike: cliente HTTP do DevTools (TDD)

- Atual (observado 2026-11-25): `probe` falhava com `Browser did not expose CDP within 30 seconds: malformed HTTP response` (HTTP/1.0 → Chrome 158 responde vazio) e, após trocar para HTTP/1.1, com `...: timeout` (Chrome mantém o socket aberto; leitura até EOF nunca termina). Reprodução: `/tmp/azam-httpprobe.py` e runs `r6znp4`, `r8s755`.
- Esperado: GET HTTP/1.1 com `Connection: close` e leitura até `Content-Length` (`devtools_request`, `response_complete` em `src/browser/process.rs`).
- Inalterado: parse de status 200 e corpo (`split_http_response`).
- Vermelho: cópia em `/tmp` com o fix revertido → `devtools_request_uses_http_1_1_and_closes` FAILED (`assertion failed: request.starts_with("GET /json/list HTTP/1.1\r\n")`, run `r4ml812`). O vermelho de `response_complete` é o timeout real observado no run `r6znp4` (função não existia). Verde: no gate.


## Decisões durante a execução

- Desvio da tarefa 8: `tests/flow_fixture.rs` não foi criado. Sem `lib.rs`, o fluxo só é alcançável pelo binário; os cenários de fixture ficaram em `tests/mcp_contract.rs`, que exercita o mesmo fluxo pela interface pública (MCP stdio) e cobre AC1–AC9.
- Cobertura: o critério do contrato (≥80% por arquivo) foi medido por **linhas** (80,39%–100%). Por regiões, três arquivos ficam abaixo: `browser/mod.rs` 77,54%, `browser/process.rs` 79,38%, `probe.rs` 75,28%.
- Notas (não bloqueiam, apontadas pelo plan-reviewer): AC2 não afirma explicitamente "nada digitado" (o fluxo checa login antes do composer, `src/browser/flow.rs`); não há caso de fixture para "limite de uso" (mesmo caminho da recusa, AC3) nem imagem > 8 MB ponta a ponta (AC9 só em unit).

- D6 (usuário, 2026-11-25, "repositorio privado"): substitui "sem remoto" de D1. Na tarefa 12 o repo vira `marcioazam/azam-images-bridge` **privado** no GitHub (`gh repo create --private`) e recebe push da `main` após o gate. Nada é publicado antes do gate.

## Harness (tarefa 9)

- `~/.nycode/agent/mcp.json`: entrada `azam-images-bridge` (stdio, `serve`, `DISPLAY=:94`, `timeout: 600`, `exposure: deferred`). Backup `mcp.json.bak-2026-11-25-azam`. `jq` válido.
- Custo por sessão: 1 descrição deferred (~25 tokens no prompt); o processo `serve` só sobe Chrome ao chamar a tool. Qualidade comprada: geração de imagem sem API paga.
- Rollback: remover a chave ou restaurar o backup.

## Notas

- Extração futura: `cdp.rs`/`process.rs`/composer duplicados da martha-voz; extrair crate compartilhado depois que `feat/martha-voz` for entregue.

## Plano

Tier: T3 (sinais: violação de ToS aceita com risco de suspensão da conta, automação de navegador logado, novo contrato MCP público para o nycode, mudança de harness em ~/.nycode/agent/mcp.json)

Objetivo: MCP stdio `azam-images-bridge` (Rust, repo novo `~/source/azam-images-bridge`) que, como a martha-voz, dirige um Chrome dedicado em Xvfb no chatgpt.com: modo Chat → `+` → "Create image" → prompt → baixa a(s) imagem(ns), salva em disco e devolve path + conteúdo de imagem. Consumidor: só nycode.

Decisões do usuário (2026-11-25)
- D1 Nome/local: repo novo `~/source/azam-images-bridge`, `git init` local, sem remoto até pedido.
- D2 Consumidor: só nycode (`~/.nycode/agent/mcp.json`); Martha fica de fora.
- D3 Navegador: perfil próprio `~/.local/share/azam-images-bridge/chrome-profile` + Xvfb `:94`; login humano via `azam-images-bridge login`. Não toca o perfil/lock da martha-voz.
- D4 Stack: Rust, crate novo, SDK MCP oficial `rmcp`; cópia enxuta de `cdp.rs`/`process.rs` da martha-voz (MIT, derivada do GPTVoice; NOTICE copiado). Extração para crate compartilhado fica para depois da entrega da martha-voz (nota no /docs, não TODO no código).
- D5 Risco ToS aceito; tool `generate_image` salva arquivo e retorna path + conteúdo `image/*`; uso sob demanda, sem loop.

Suposições (veto)
- A1 (~90%, base: docs nycode `mcp.md` "timeout default 60, progress notifications reset it") entrada no mcp.json com `timeout: 600`, `exposure: "deferred"` e progress a cada 10 s quando o cliente manda progressToken.
- A2 (~85%, base: martha-voz usa Xvfb + Chrome real; headless é detectável) Chrome lançado por chamada e encerrado ao fim (sem Chrome ocioso); custo ~5–10 s por chamada.
- A3 (~85%, base: ChatGPT serve PNG/WebP) salva os bytes originais com extensão e mime reais detectados pelo magic number; sem conversão (sem crate de imagem).
- A4 (~90%, base: proteção de contexto) imagem > 8 MB volta só como path + aviso.
- A5 (~90%, base: margem sob o timeout 600 do cliente) prompt 1–4000 chars, `timeout_seconds` 30–480 (padrão 300), 8 MB de A4: constantes nomeadas em `config.rs`; a espera pelo lock conta dentro de `timeout_seconds` (fila, não falha rápida).
- A8 (~90%, base: review) `AZAM_IMAGES_HOME` (padrão `~/.local/share/azam-images-bridge`) isola testes do perfil real; `AZAM_IMAGES_URL` aceita `http://127.0.0.1` só quando definido (fixture).
- A6 (~90%, base: screenshot pt/en) menu localizado por texto "Create image" ou "Criar imagem"; aba "Chat" clicada se existir.
- A7 (~90%) chat gerado fica no histórico da conta (não apaga); path e URL do chat voltam no resultado.

Estimativa: ~1.200 linhas Rust + testes, 1 sessão humana de login, 1 geração live no spike + 1 no gate.

Não-objetivos: edição de imagem/referência, múltiplos prompts em lote, Martha/Hermes, API oficial, push/remoto, apagar chats.

Critérios de aceitação
AC1: WHEN `generate_image` é chamado com prompt válido e perfil logado THE SYSTEM SHALL abrir chat novo em modo Chat, escolher "Create image" no menu `+`, enviar o prompt e retornar cada imagem gerada salva em `~/.local/share/azam-images-bridge/out/<UTC-ts>-<n>.<ext>` com path, URL do chat e conteúdo `image/*`.
AC2: IF o perfil não está logado THEN THE SYSTEM SHALL retornar erro de tool "login necessário: rode `azam-images-bridge login`" sem digitar nada no ChatGPT.
AC3: IF o ChatGPT responde sem imagem (recusa ou limite de uso) THEN THE SYSTEM SHALL retornar erro com o texto do assistente ou do aviso de limite e não gravar arquivo.
AC4: IF a geração passa de `timeout_seconds` THEN THE SYSTEM SHALL retornar erro de timeout.
AC5: WHEN uma segunda chamada chega com outra em curso THE SYSTEM SHALL esperar o flock do perfil dentro do seu `timeout_seconds` e, esgotado, falhar com "ocupado"; nunca dois Chromes no perfil.
AC6: WHEN uma chamada dura mais de 10 s e o cliente enviou progressToken THE SYSTEM SHALL emitir notificação de progresso a cada ≤10 s.
AC7: IF prompt vazio, > 4000 chars, ou `timeout_seconds` fora de 30–480 THEN THE SYSTEM SHALL rejeitar antes de lançar o Chrome.
AC8: WHEN qualquer chamada termina (sucesso, erro ou timeout) THE SYSTEM SHALL não deixar processo Chrome no perfil (terminate do grupo + sweep) e liberar o lock.
AC9: IF uma imagem baixada passa de 8 MB ou não tem magic PNG/WebP/JPEG THEN THE SYSTEM SHALL devolver só o path com aviso (grande) ou erro (formato inválido, sem gravar).
AC10: WHEN o nycode inicia com a entrada no mcp.json THE SYSTEM SHALL expor `mcp__azam_images_bridge__generate_image` (deferred) e uma chamada real grava a imagem em `out/` (bloco `image` ao modelo se o spike confirmar que o nycode o entrega; senão path + aviso).

Riscos: suspensão da conta ChatGPT (mesma conta da voz/cérebro da Martha) — aceito pelo usuário; mudança de DOM do chatgpt.com quebra seletores (isolados em `selectors.rs`, erro explícito "seletor X não encontrado"); Cloudflare/captcha no Chrome do Xvfb (detectado como não-logado → AC2); base64 grande no contexto (A4); cobertura de arquivos de navegador depende de Chrome+Xvfb local (fixture fake).
Rollback: remover entrada do `~/.nycode/agent/mcp.json`; `systemctl --user disable --now azam-images-bridge-xvfb.service` e apagar a unit; apagar `~/.local/share/azam-images-bridge/`; repo é local e independente (nada mais muda).

## Fase 0 — Base (saída: crate compila vazio, /docs criado)

1. Scaffold do repo e registro /docs
- agente: swarm-worker (Sonnet, medium); `research-scout` antes para versão estável atual de `rmcp` e features stdio/progress.
- arquivos: `Cargo.toml`, `src/main.rs` (subcomandos `serve`, `login`), `README.md`, `LICENSE` (MIT), `NOTICE` (copiar da martha-voz + crédito GPTVoice), `.gitignore`, `docs/2026-11-25-azam-images-bridge.md` (este plano materializado: objetivo, D/A/AC, checkpoint, evidência, riscos, rollback, nota de extração futura).
- ler antes: `~/source/AI-Team.wt/martha-voz/services/martha-voz/{Cargo.toml,NOTICE,src/main.rs}`; a fonte é worktree sem commit: registrar no NOTICE e /docs a data e o sha256 de cada arquivo copiado.
- confirmar `cargo-llvm-cov`, `shellcheck`, `Xvfb` instalados e `:94` livre (`ls /tmp/.X11-unix/`); ausentes viram "NOT RUN" no gate, sem instalar.
- after: —
- AC: AC10 (base)
- check: `cargo check` (formatter/check apenas; gate só no fim)
- feito: crate compila, /docs existe.

2. Portar CDP, processo e config
- agente: swarm-worker (Sonnet, medium).
- arquivos: `src/browser/cdp.rs`, `src/browser/process.rs`, `src/config.rs`.
- ler antes: martha-voz `src/browser/{cdp.rs,process.rs}`, `src/config.rs`.
- ação: copiar CdpClient (evaluate/send), reserve_port, launch_browser, terminate_process_group, sweep_profile, wait_for_json, lock_profile, run_login e, de `compose.rs`, `composer_holds`, insertText, press/submit e generation_state. Remover tudo de mídia/voz (`BrowserMediaTransport`, `BROWSER_PERMISSIONS`, `addScriptToEvaluateOnNewDocument` do media-bridge), Discord, Hermes e persona. Paths sob `AZAM_IMAGES_HOME` (`chrome-profile/`, `profile.lock`, `out/`) com dirs 0700 e arquivos 0600; `lock_profile` vira async com polling `tokio::time::sleep` até o prazo da chamada; env `AZAM_IMAGES_URL` (padrão `https://chatgpt.com/`; `http://127.0.0.1:*` aceito só quando definido) e `AZAM_IMAGES_CHROME` (padrão `/usr/bin/google-chrome`); flag `--hide-crash-restore-bubble`; `serve` usa o `DISPLAY` do env (`:94` pela entrada do mcp.json), `login` o do desktop (documentar no README).
- incluir subcomando oculto `probe --dump <dir>`: sobe o Chrome, abre o URL e grava DOM/estado dos seletores (usado no passo 5).
- after: 1
- AC: AC5, AC8
- check: `cargo check`
- feito: módulos compilam, sem referência a martha.

3. Unit Xvfb :94 e script de instalação
- agente: swarm-worker (Sonnet, low).
- arquivos: `infra/azam-images-bridge-xvfb.service` (espelho de `martha-voz-xvfb.service`, `:94`, mesmo hardening), `scripts/install.sh` (build release, copia binário para `~/.local/share/azam-images-bridge/bin/`, instala e habilita a unit).
- after: 1
- AC: AC1
- check: `bash -n scripts/install.sh`
- feito: arquivos prontos (instalação real só no gate).

## Fase 1 — Seletores reais (saída: seletores registrados no /docs)

4. Login humano no perfil dedicado
- agente: usuário (passo humano); main thread instala via `scripts/install.sh` (só `login`/`probe` existem ainda; o gate reinstala) e pede `azam-images-bridge login` no desktop.
- after: 2, 3
- AC: AC2
- check: `azam-images-bridge login` termina com "sessão gravada" e o perfil existe.
- feito: perfil logado na conta ChatGPT escolhida.

5. Spike: capturar DOM do Create image
- agente: main thread (decide seletores) com script CDP só-leitura + 1 geração real.
- ação: com `azam-images-bridge probe --dump /tmp/azam-probe` no Xvfb :94, dumpar o DOM do toggle Chat/Work, botão `+`, item "Create image", composer ProseMirror, botão enviar, estado gerando, elemento `<img>` do resultado (src e se exige cookie), aviso de limite e sinal de fim de geração (sem botão stop); 1 geração real com prompt "um gato azul em aquarela"; registrar seletores e fallbacks (texto en/pt) no /docs.
- confirmar com `nycode -p` contra um MCP mínimo (ou pelos logs do cliente) se o nycode envia `progressToken` e repassa blocos `image` ao modelo; registrar o resultado (afeta AC6/AC10).
- after: 4
- AC: AC1, AC3
- check: seção "Seletores" do /docs preenchida com dump datado.
- feito: cada passo do fluxo tem seletor + evidência.

## Fase 2 — Fluxo e MCP (saída: tool funciona contra fixture)

6. Fluxo ChatGPT de geração de imagem
- agente: swarm-worker (Sonnet, high).
- arquivos: `src/browser/mod.rs` (sessão: start→login check→new chat→chat mode→create image→submit→wait→download→close sempre via Drop/guard), `src/browser/selectors.rs` (scripts JS), `src/browser/download.rs` (fetch in-page credenciado → base64 via `Runtime.evaluate awaitPromise`, magic/mime, limite 8 MB, gravação atômica tmp+rename em `out/`).
- ler antes: martha-voz `src/browser/{compose.rs,selectors.rs}` (composer_holds, submit, generation_state) e o /docs "Seletores".
- after: 2, 5
- AC: AC1, AC2, AC3, AC4, AC8, AC9
- check: `cargo check`
- regra de fim: geração terminada (sinal do spike) sem `<img>` → AC3 com texto do assistente; sem fim até o prazo → AC4. Nome do arquivo `<UTC-ms>-<pid>-<n>.<ext>`.
- feito: fluxo completo com erros explícitos por etapa.

7. Servidor MCP generate_image
- agente: swarm-worker (Sonnet, high).
- arquivos: `src/mcp.rs`, `src/main.rs`.
- ação: rmcp stdio; tool `generate_image {prompt: string, timeout_seconds?: int}`; validação AC7 antes do Chrome; progresso a cada 10 s com progressToken; resultado = texto (paths, URL do chat, avisos) + `image` content por arquivo ≤ 8 MB; erros como `isError: true` com mensagem; logs só em stderr (stdout é o protocolo).
- after: 6
- AC: AC5, AC6, AC7, AC9, AC10
- check: `cargo check`
- feito: `serve` responde initialize/tools/list.

8. Testes unit, fixture fake e contrato MCP
- agente: test-author (Sonnet, medium).
- arquivos: testes `#[cfg(test)]` nos módulos puros (validação, magic/mime, limites, nomes, parse de estado, lock em tempdir); `tests/fixtures/fake-chatgpt.html` (marcador `data-logged-in`, Chat/Work, `+`, "Create image", composer, ao enviar insere `<img>` PNG após atraso; variantes: sem login, recusa, limite, nunca termina) servido por servidor HTTP mínimo em `127.0.0.1:<porta>` no próprio teste; `tests/flow_fixture.rs` e `tests/mcp_contract.rs` com `AZAM_IMAGES_HOME` em tempdir, `#[ignore]` (exigem Chrome+Xvfb) e serializados (`serial_test`): initialize, tools/list, call inválido AC7, call com fixture → arquivo e bloco image, call concorrente → espera/ocupado, nenhum Chrome restante no perfil temporário; contrato MCP sem Chrome (initialize, tools/list, AC7) fica não-ignorado; `tests/live.rs` `#[ignore]` com nome `live_` (chatgpt.com real, perfil real).
- after: 7
- AC: AC1, AC2, AC3, AC4, AC5, AC6, AC7, AC8, AC9
- check: `cargo test --no-run`
- feito: testes compilam; vermelhos esperados documentados se algum caso falhar no gate.

## Fase 3 — Integração, gate e entrega (saída: PLAN_REVIEW complete)

9. Registrar no mcp.json do nycode
- agente: main thread (edição de harness, 1 entrada).
- arquivo: `~/.nycode/agent/mcp.json` → `"azam-images-bridge": {"command": "~/.local/share/azam-images-bridge/bin/azam-images-bridge", "args": ["serve"], "env": {"DISPLAY": ":94"}, "timeout": 600, "exposure": "deferred", "description": "Gera imagens pelo ChatGPT web (Create image) num Chrome dedicado; salva PNG/WebP e devolve path + imagem"}`; custo registrado no /docs (1 linha de descrição deferred).
- after: 7
- AC: AC10
- check: `jq . ~/.nycode/agent/mcp.json`
- feito: JSON válido, entrada presente.

10. Gate final único
- agente: gate-runner (Sonnet, medium).
- comandos (em `~/source/azam-images-bridge`): `scripts/install.sh` (reinstala o binário da head); `cargo fmt --check`; `cargo clippy --all-targets -- -D warnings`; `cargo test --locked`; `DISPLAY=:94 cargo test --locked -- --ignored --skip live_` (fixture); `DISPLAY=:94 cargo llvm-cov --locked --summary-only -- --include-ignored --skip live_` com ≥80% por arquivo (os arquivos de navegador são cobertos pelo fixture; o que ficar abaixo é reportado, não excluído); `shellcheck scripts/install.sh`; `systemd-analyze --user verify infra/*.service`; `python3 ~/.nycode/agent/bin/structure/structure.py --project-root . --json`; `DISPLAY=:94 cargo test --locked live_ -- --ignored` (1 geração real); E2E: `nycode -p --no-session "use tool_search para carregar mcp__azam_images_bridge__generate_image, chame com prompt 'um gato azul em aquarela' e diga o path"` e conferir o arquivo novo em `out/`; repetir a chamada E2E mais 2 vezes seguidas (sessão continua logada); `pgrep -a chrome | grep azam-images-bridge/chrome-profile` vazio depois.
- after: 8, 9
- AC: AC1, AC2, AC3, AC4, AC5, AC6, AC7, AC8, AC9, AC10
- check: todos exit 0; saída salva em `docs/evidence/`.
- feito: evidência no /docs; falhas corrigidas e só os checks falhos rerodados, depois gate final na head.

11. Revisão do plano executado
- agente: plan-reviewer (Sonnet, high); lacunas voltam aos workers (máx. 2 rodadas).
- after: 10
- AC: AC1, AC10
- check: veredito `PLAN_REVIEW: complete`.
- feito: veredito complete após a última edição.

12. Commit local e captura no IA-Brain
- agente: git-delivery (commit local na branch `main` do repo novo; sem remoto, sem push) e main thread para `capture.py` (seletores do Create image, Chrome por chamada, timeout/progress do nycode).
- after: 11
- AC: AC10
- check: `git -C ~/source/azam-images-bridge log --oneline -1` e status limpo.
- feito: commit local, nota capturada ou "nada novo" registrado.
