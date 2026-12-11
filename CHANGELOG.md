# Changelog

Todas as mudanças relevantes deste projeto ficam aqui. O formato segue
[Keep a Changelog 1.1.0](https://keepachangelog.com/pt-BR/1.1.0/) e o projeto usa
[Versionamento Semântico 2.0.0](https://semver.org/lang/pt-BR/). A interface pública é o contrato MCP (tools, schemas,
textos de erro com prefixo estável), os subcomandos e as variáveis `AZAM_IMAGES_*`.

## [Unreleased]

### Added

- Harness do repositório: `AGENTS.md`, arquivos de comunidade (`CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`,
  `SECURITY.md`, `SUPPORT.md`), PRD, ADRs, arquitetura, testes e operação em `docs/`.
- Gate único `scripts/gate.sh` e CI no GitHub Actions (`static`, `test`, `coverage`, `security`), `deny.toml`,
  `rust-toolchain.toml`, Dependabot, templates de issue e PR, ruleset da `main`.
- Opções de `generate_image`: `reference_images`, `aspect_ratio`, `transparent_background`, `conversation_url`,
  `output_dir`, `filename`; `outputSchema` e `structuredContent` no sucesso e `{call_id, error_kind, artifacts_dir}`
  no erro (#1).
- Tool `bridge_status` (`check_ui`) e subcomandos `map` e `report` (#1).
- Chrome sempre no Xvfb dedicado `:94` (unit systemd de usuário), registro de elementos com fallback
  css → ARIA → teclado, esforço de raciocínio Alta (#1).
- Observabilidade: logs JSON por passo, `calls.jsonl`, artefatos de erro (retenção 50) e exportação OTLP opcional (#1).
- Provedor **NanoBanana** (Google Flow, [ADR 0011](docs/decisions/0011-provedor-nanobanana-google-flow.md)): tools
  `generate_image_nanobanana` (modelo, proporção, resolução, raciocínio, 1–4 variações, referências, download
  original/2K/4K) e `nanobanana_status` (`check_ui` com as opções da UI ao vivo); perfil e lock próprios
  (`flow-profile/`, `flow-profile.lock`); `login --nanobanana`; variável `AZAM_IMAGES_FLOW_URL`; mapa
  [docs/flow-element-map.md](docs/flow-element-map.md).
- Prompts MCP `nanobanana_image`, `nanobanana_edit` e `chatgpt_image`.
- Campo `tool` em cada linha de `calls.jsonl` (linhas antigas sem o campo contam como `generate_image`).

### Changed

- Envio confirmado por sinal (composer vazio, URL `/c/`, Stop ou turno novo), com Enter uma vez como fallback e
  nunca reenvio; erros `send_disabled`, `send_ignored` e `composer_stuck` (#1).
- README reescrito; `LICENSE` e `NOTICE` com o copyright do dono e a origem correta do código derivado.
- `tools/list` passa de 2 para 4 tools e o servidor anuncia a capacidade `prompts`; as `instructions` cobrem os dois
  provedores.
- A mensagem de `timeout` da carga da página passa de "ChatGPT page did not finish loading in time" para "The page did
  not finish loading in time" (mesmo `error_kind`).
- `bridge_status` conta só as chamadas de `generate_image`; `src/mcp.rs` virou o módulo `src/mcp/`.
- Gate, estágio `static`: barra `fn` com `live_` no nome fora de `tests/live.rs`, porque o `--skip live_` do
  `coverage` pulava esses testes em silêncio.

### Fixed

- Prompts longos (várias linhas) não eram enviados: o clique no Send caía no texto e a pílula `Create image` era
  apagada (#1).

### Security

- `serde_json` 1.0.154 → 1.0.157 (`Cargo.lock`), contra RUSTSEC-2026-0649, RUSTSEC-2026-0650 e RUSTSEC-2026-0659.
  O estágio `security` do gate falhava por eles.

## [0.1.0] - 2026-11-25

### Added

- Servidor MCP stdio com a tool `generate_image` (`prompt`, `timeout_seconds`), subcomandos `serve`, `login` e
  `probe`, perfil Chrome dedicado com lock e imagens salvas em `out/`.

[Unreleased]: https://github.com/marcioazam/azam-images-bridge/compare/722ea5e...HEAD
[0.1.0]: https://github.com/marcioazam/azam-images-bridge/commit/722ea5e
