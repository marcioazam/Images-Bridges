# AGENTS.md

Instruções para agentes de código neste repositório. Respostas e docs em pt-BR; identificadores, comentários de
código e mensagens de log em inglês (como o código existente). Manual completo: [docs/README.md](docs/README.md).

## O projeto

Servidor MCP stdio em Rust (crate único, sem `lib.rs`) que gera imagens por dois provedores, cada um num Chrome dedicado
em Xvfb `:94`: GPT (ChatGPT web) e NanoBanana (Google Flow, [ADR 0011](docs/decisions/0011-provedor-nanobanana-google-flow.md)).
Consumidor: nycode (`~/.nycode/agent/mcp.json`, skill `~/.nycode/agent/skills/azam-images/`). Arquitetura em
[docs/architecture.md](docs/architecture.md), decisões em [docs/decisions/](docs/decisions/), produto em
[docs/product/prd.md](docs/product/prd.md).

- `src/main.rs` subcomandos; `src/mcp/` servidor (`mod.rs`), tools e schemas (`chatgpt.rs`, `flow.rs`) e prompts MCP
  (`prompts.rs`); `src/config.rs` variáveis `AZAM_IMAGES_*`; `src/map.rs`, `src/status.rs`.
- `src/browser/` Chrome, CDP, árvore ARIA, Xvfb. `src/chatgpt/` fluxo de geração, seletores, envio, download, opções.
  `src/flow/` o mesmo para o Flow (seletores, configurações, upload, geração, download, opções).
  `src/telemetry/` logs, `calls.jsonl`, artefatos, OTLP, `report`.
- `tests/contract/` contrato MCP; `tests/flow/` o do Flow; `tests/fixtures/fake-chatgpt.html` e
  `tests/fixtures/fake-flow.html` imitam os sites (modos por query); `tests/live.rs` geração real.

## Comandos

- Gate (uma vez, antes do commit): `scripts/gate.sh` ou um estágio: `static`, `test`, `coverage`, `security`.
  Detalhes em [docs/testing.md](docs/testing.md).
- Durante a edição, só checagens rápidas: `cargo fmt`, `cargo check`, `cargo clippy`, um teste específico
  (`cargo test --locked <nome>`). Builds pesados:
  `systemd-run --user --scope --slice=build.slice --quiet --collect -- cargo …`.
- Testes com Chrome (`#[ignore]`) precisam do Xvfb: `DISPLAY=:94 cargo test --locked -- --ignored --skip live_
  --test-threads=1 <filtro>` (só o Flow: `--test flow`).
- Instalar o binário local: `scripts/install.sh` (substitui o binário usado pelo nycode; só quando a tarefa pedir).

## Proibido sem decisão explícita do dono

- Rodar testes `live_`, chamar `generate_image` ou `generate_image_nanobanana` de verdade ou qualquer coisa que envie
  prompt ao chatgpt.com ou ao Google Flow. Cada geração real usa a conta logada e fere os termos do serviço
  ([ADR 0009](docs/decisions/0009-risco-tos-aceito-uso-sob-demanda.md), estendido pelo ADR 0011). Registre cada uma
  no ledger do registro da tarefa.
- Rodar `azam-images-bridge login [--nanobanana]` (abre o Chrome do perfil real no desktop do usuário).
- Ler, copiar ou apagar `~/.local/share/azam-images-bridge/chrome-profile/` ou `flow-profile/` (cookies das contas).
- Gravar a URL ou o ID do projeto do Flow no repositório, que é público. Eles só entram em `AZAM_IMAGES_FLOW_URL`.
- Editar `~/.nycode/agent/mcp.json` ou a skill `azam-images` sem backup e registro de rollback.

## Regras

- Leia o código antes de editar; para perguntas estruturais use
  `codegraph explore "<pergunta>" -p /home/marcio/source/azam-images-bridge`.
- Bug fix: TDD com vermelho observado antes da correção e verde depois, ambos registrados em `docs/`.
- Mudança no chatgpt.com ou no Flow:
  - Evidência sem enviar nada: `azam-images-bridge map` para o ChatGPT, `nanobanana_status` com `check_ui` para o
    Flow.
  - Atualize o mapa ([docs/chatgpt-element-map.md](docs/chatgpt-element-map.md) ou
    [docs/flow-element-map.md](docs/flow-element-map.md)), os `selectors.rs` e o fixture, com teste vermelho →
    verde.
  - Todo elemento novo tem ≥ 2 estratégias (css, aria, teclado).
  - No Flow, só se clica no que recebe o ponteiro (D9 do registro de 2026-12-11).
- Nunca reenviar um prompt depois de qualquer sinal de envio ([ADR 0007](docs/decisions/0007-envio-confiavel-nunca-reenvia.md)).
- Erros ao cliente mantêm o prefixo estável do texto e o `error_kind`; mudar isso é mudança de contrato: registre o
  antigo e o novo em `docs/` e atualize testes, README e a skill do nycode.
- Toda entrada de tool é não confiável: validar antes do lock e do Chrome; paths só sob `$HOME` ou `/tmp`.
- Limites: arquivo de código ≤ 800 linhas, ≤ 7 arquivos de código por diretório (`src/browser/`, `src/chatgpt/`,
  `src/flow/`, `src/telemetry/`, `tests/contract/` e `tests/flow/` estão em 7: um arquivo novo pede subdiretório),
  cobertura ≥ 80% de linhas por arquivo.
- Testes `live_*` só em `tests/live.rs`: o gate pula `live_` por nome.
- Docs ficam em `docs/`: registro datado por tarefa (objetivo, aceite, decisões, evidência), ADR novo para decisão de
  arquitetura (nunca reescrever um ADR aceito: superseder). Evidência sem segredos nem IDs de conversa.
- Commits Conventional Commits; PR com squash para a `main`, que é protegida por ruleset com os checks do CI.
