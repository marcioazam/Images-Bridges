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
- NanoBanana: sessão quente ([ADR 0012](docs/decisions/0012-sessao-quente-do-flow.md)). O Chrome e a aba do projeto
  ficam abertos entre chamadas, compartilhados por todos os processos `serve`, com o lock do perfil e o PID validado
  antes de conectar ou sinalizar. Detalhes:
  - estado em `flow-browser.json` (0600) e passo `reuse` em `calls.jsonl`;
  - fecham sozinhos depois de `AZAM_IMAGES_FLOW_IDLE_SECONDS` (padrão 300; `0` desliga), na saída do `serve`, em
    toda falha e antes de `login --nanobanana`;
  - `nanobanana_status` ganha o campo aditivo `warm_browser`.
- NanoBanana: sonda só leitura do compositor do agente do Google Flow (redesenho de 2026-12-16), etapa 1
  ([registro](docs/2026-12-16-nanobanana-flow-redesenhado.md)). `nanobanana_status` com `check_ui` não aborta mais
  quando o gatilho de configurações some (`settings: "missing"`, `options: null`), mapeia o elemento novo
  `agent_settings` e ganha o campo aditivo `agent` (modo, diálogo de configurações do agente lido sem escolher nada,
  até 4 menus, `artifacts_dir` com `agent_settings.html`). A entrada nova `probe_commands` (só com `check_ui`) digita
  um `/`, lê os comandos sugeridos (`agent.commands`, `commands.html`) e o apaga. Uma geração nesse modo segue
  falhando em `settings`, com o mesmo `error_kind` e prefixo e uma dica para rodar o `check_ui`.
- NanoBanana: geração no compositor do agente do Google Flow pelo comando direto `/image`, etapa 2
  ([registro](docs/2026-12-17-nanobanana-flow-agente-imagem.md)). Com o botão `agent_settings` na tela e o gatilho
  antigo escondido, a chamada ajusta modelo, proporção e quantidade em "Padrões de imagem" (resolução e raciocínio só
  se o painel tiver), confere a legenda, escolhe `/image` por clique, digita o prompt literal e envia uma vez.
  "Confirmar antes de gerar" e "Mode" só são lidos. Campos aditivos: `agent` no resultado de
  `generate_image_nanobanana` (`mode`, `confirm`, `command`, `transcript`, `messages`) e `agent.image_defaults` em
  `nanobanana_status`, cujo `options` passa a vir desse sub-painel (com `counts`, `resolutions`, `reasoning_levels`).
  Prefixo novo, `error_kind` `no_image`: `o agente do Flow pediu confirmação antes de gerar; o bridge não confirma`.
  A transcrição vai para `agent_transcript.txt` na pasta de artefatos da chamada. A dica de "a ponte ainda não gera
  nesse modo" saiu.
- NanoBanana: etapa 2b do compositor do agente ([registro](docs/2026-12-17-nanobanana-flow-agente-imagem.md)). Uma
  falha antes do envio no modo agente (`/image` ou prompt) salva `composer.html` e põe o estado da caixa no detalhe
  antes do Escape e do apagar (kind e prefixo iguais). O `/image` escolhido também conta como elemento novo da caixa
  com "image"/"imagem". Entrada nova `probe_image_command` do `nanobanana_status` (só com `check_ui` e
  `probe_commands`): clica no `/image`, lê o compositor três vezes e limpa; campo aditivo `agent.image_command`
  (`clicked`, `states`, `took`, `cleared`) e `image_command.html`. O fixture copia o "Padrões de imagem" real.
- NanoBanana: campo aditivo `warnings` no resultado do `generate_image_nanobanana` e na linha do `calls.jsonl` quando
  o Flow entrega outra quantidade ou uma imagem fora da proporção pedida (±3%); as imagens são mantidas. A sonda
  `probe_image_command` ganha `agent.image_command.settings` (`caption`, `opened`, `options`, `closed`: o popover do
  gatilho que o chip do `/image` mostra, lido sem escolher nada, em `direct_settings.html`) e
  `agent.image_command.trigger_hidden_after`.

### Changed

- NanoBanana: etapa 2c do compositor do agente ([registro](docs/2026-12-17-nanobanana-flow-agente-imagem.md)). A
  geração escolhe o `/image` primeiro e ajusta modelo, proporção, resolução, raciocínio e quantidade no gatilho de
  configurações que o chip mostra (o popover antigo e suas conferências), depois confere que o chip continua; não
  abre mais o diálogo do agente nem escreve "Padrões de imagem" (a primeira geração real mostrou que o `/image` segue
  o gatilho). `agent.mode` vem do rótulo do botão, lido sem clique, e `agent.confirm` passa a `null`; `resolution` e
  `reasoning` do resultado são os pedidos, como no compositor antigo. Gatilho que não aparece ao lado do chip:
  ``elemento `settings` não encontrado no Flow (…)`` antes do envio, com `composer.html`. Saem os prefixos de erro do
  "Padrões de imagem" na geração (`agent_settings_dialog`, `image_defaults`, `image_defaults_panel`, grupo ou entrada
  que o painel não tem ou não aceita, a legenda que não confere e os de painel/diálogo que não fecham); valem os do
  popover antigo.

- NanoBanana (Google Flow): interação humana ([registro](docs/2026-12-11-nanobanana-humano-desempenho.md)). O cursor
  desliza em trajetória (≥ 6 `mouseMoved`) até um ponto sorteado dentro do elemento, pausa, segura o botão 50–95 ms e
  solta, com pausa de reação antes dos cliques deliberados. A rolagem é só por `mouseWheel` (fallback por script
  registrado). O aviso "download concluído" é dispensado por clique em "Dispensar" (`toast_dismiss`) e a espera fixa de
  400 ms do hover do bloco saiu. No submenu de download, o cursor entra reto pela linha de "Fazer o download" antes de
  ir ao tamanho: uma curva por cima de outra linha fechava o submenu. `AZAM_IMAGES_HUMAN_SEED` fixa o sorteio nos
  testes. O GPT não muda.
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
- NanoBanana: o tour de boas-vindas do Google Flow (2026-12-16) tomava o ponteiro da página inteira e toda chamada
  falhava com `element_not_found` ("elemento `upload` coberto…"). O fluxo agora pula o tour com um clique em "Pular"
  antes do primeiro clique e, se ele aparecer no meio, de dentro da espera do clique (até 2 vezes por clique); Escape
  quando o "Pular" não recebe o clique. Estratégia em `strategies.tour_skip`; erros sem mudança
  ([registro](docs/2026-12-16-nanobanana-tour-do-flow.md)).
- NanoBanana: um modal de anúncio do Google Flow ("A more powerful Flow", acesso antecipado, 2026-12-16) tomava o
  ponteiro e toda chamada falhava com `element_not_found` ("elemento `add_menu` coberto…"). O fluxo agora fecha
  modais (`role=dialog`/`aria-modal`) com Escape, antes do primeiro clique e de dentro da espera do clique (até 2 vezes
  por chamada), e nunca clica neles ("Começar" ativaria o Flow redesenhado). Estratégia em
  `strategies.modal_dismiss`; os artefatos de erro ganham `overlays.html` com os diálogos fora do `<main>`; erros sem
  mudança ([registro](docs/2026-12-16-nanobanana-modal-do-flow.md)).
- NanoBanana (etapa 2d, [registro](docs/2026-12-17-nanobanana-flow-agente-imagem.md)): uma chamada real devolveu
  `ok` com um upload antigo em vez da imagem gerada. A grade virtual mudou de janela depois do envio e o upload entrou
  no DOM abaixo dos blocos da linha de base. Um bloco novo agora só conta como geração quando cumpre três regras:
  - está fora da linha de base;
  - não é upload: nem nome de referência do bridge de qualquer chamada (`ref-<n>-<8 hex>.<ext>`), nem hotbar sem
    "Reutilizar comando";
  - está no topo da grade, antes do primeiro bloco da linha de base ainda renderizado.

  Vale nos dois compositores. Rede de segurança: uma imagem baixada idêntica, byte a byte, a uma referência da
  chamada falha `internal` ("o Flow devolveu a própria referência como imagem gerada; nada foi baixado como
  resultado"). O código da grade saiu de `src/flow/generate.rs` para `src/flow/grid/`.

  `nanobanana_status` com `check_ui` ganhou o campo `grid`, a grade lida sem rolar nem clicar: `top`, `pending` e,
  por bloco pronto, `index`, `staged_upload` e `redo`. Nunca traz id, título ou URL, e uma falha vira `{error}` sem
  derrubar o resto. Mede no DOM real, antes de gastar uma geração, o `redo` dos blocos do `/image` e o script novo.

### Security

- `serde_json` 1.0.154 → 1.0.157 (`Cargo.lock`), contra RUSTSEC-2026-0649, RUSTSEC-2026-0650 e RUSTSEC-2026-0659.
  O estágio `security` do gate falhava por eles.

## [0.1.0] - 2026-11-25

### Added

- Servidor MCP stdio com a tool `generate_image` (`prompt`, `timeout_seconds`), subcomandos `serve`, `login` e
  `probe`, perfil Chrome dedicado com lock e imagens salvas em `out/`.

[Unreleased]: https://github.com/marcioazam/azam-images-bridge/compare/722ea5e...HEAD
[0.1.0]: https://github.com/marcioazam/azam-images-bridge/commit/722ea5e
