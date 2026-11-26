# AGENTS.md

Instruções para agentes de código neste repositório. Respostas e docs em pt-BR; identificadores, comentários de
código e mensagens de log em inglês (como o código existente). Manual completo: [docs/README.md](docs/README.md).

## O projeto

Servidor MCP stdio em Rust (crate único, sem `lib.rs`) que gera imagens pelo ChatGPT web num Chrome dedicado em Xvfb
`:94`. Consumidor: nycode (`~/.nycode/agent/mcp.json`, skill `~/.nycode/agent/skills/azam-images/`). Arquitetura em
[docs/architecture.md](docs/architecture.md), decisões em [docs/decisions/](docs/decisions/), produto em
[docs/product/prd.md](docs/product/prd.md).

- `src/main.rs` subcomandos; `src/mcp.rs` tools e schemas; `src/config.rs` variáveis `AZAM_IMAGES_*`;
  `src/map.rs`, `src/status.rs`.
- `src/browser/` Chrome, CDP, árvore ARIA, Xvfb. `src/chatgpt/` fluxo de geração, seletores, envio, download, opções.
  `src/telemetry/` logs, `calls.jsonl`, artefatos, OTLP, `report`.
- `tests/contract/` contrato MCP; `tests/fixtures/fake-chatgpt.html` imita o chatgpt.com (modos por query);
  `tests/live.rs` geração real.

## Comandos

- Gate (uma vez, antes do commit): `scripts/gate.sh` ou um estágio: `static`, `test`, `coverage`, `security`.
  Detalhes em [docs/testing.md](docs/testing.md).
- Durante a edição, só checagens rápidas: `cargo fmt`, `cargo check`, `cargo clippy`, um teste específico
  (`cargo test --locked <nome>`). Builds pesados:
  `systemd-run --user --scope --slice=build.slice --quiet --collect -- cargo …`.
- Testes com Chrome (`#[ignore]`) precisam do Xvfb: `DISPLAY=:94 cargo test --locked -- --ignored --skip live_
  --test-threads=1 <filtro>`.
- Instalar o binário local: `scripts/install.sh` (substitui o binário usado pelo nycode; só quando a tarefa pedir).

## Proibido sem decisão explícita do dono

- Rodar testes `live_`, chamar `generate_image` de verdade ou qualquer coisa que envie prompt ao chatgpt.com. Cada
  geração real usa a conta logada e viola os termos da OpenAI ([ADR 0009](docs/decisions/0009-risco-tos-aceito-uso-sob-demanda.md)). Registre cada uma no
  ledger do registro da tarefa.
- Rodar `azam-images-bridge login` (abre o Chrome do perfil real no desktop do usuário).
- Ler, copiar ou apagar `~/.local/share/azam-images-bridge/chrome-profile/` (cookies da conta).
- Editar `~/.nycode/agent/mcp.json` ou a skill `azam-images` sem backup e registro de rollback.

## Regras

- Leia o código antes de editar; para perguntas estruturais use
  `codegraph explore "<pergunta>" -p /home/marcio/source/azam-images-bridge`.
- Bug fix: TDD com vermelho observado antes da correção e verde depois, ambos registrados em `docs/`.
- Mudança no chatgpt.com: evidência do `azam-images-bridge map` (não envia nada), atualizar
  [docs/chatgpt-element-map.md](docs/chatgpt-element-map.md), `src/chatgpt/selectors.rs` e o fixture, teste
  vermelho → verde. Todo elemento novo tem ≥ 2 estratégias (css, aria, teclado).
- Nunca reenviar um prompt depois de qualquer sinal de envio ([ADR 0007](docs/decisions/0007-envio-confiavel-nunca-reenvia.md)).
- Erros ao cliente mantêm o prefixo estável do texto e o `error_kind`; mudar isso é mudança de contrato: registre o
  antigo e o novo em `docs/` e atualize testes, README e a skill do nycode.
- Toda entrada de tool é não confiável: validar antes do lock e do Chrome; paths só sob `$HOME` ou `/tmp`.
- Limites: arquivo de código ≤ 800 linhas, ≤ 7 arquivos de código por diretório (`src/mcp.rs` está em 800: dividir
  antes de crescer), cobertura ≥ 80% de linhas por arquivo.
- Testes `live_*` só em `tests/live.rs`: o gate pula `live_` por nome.
- Docs ficam em `docs/`: registro datado por tarefa (objetivo, aceite, decisões, evidência), ADR novo para decisão de
  arquitetura (nunca reescrever um ADR aceito: superseder). Evidência sem segredos nem IDs de conversa.
- Commits Conventional Commits; PR com squash para a `main`, que é protegida por ruleset com os checks do CI.
