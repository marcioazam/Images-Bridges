# azam-images-bridge

Servidor [MCP](https://modelcontextprotocol.io) (stdio) em Rust que gera imagens por dois provedores, cada um num
Chrome dedicado e invisível (Xvfb), e devolve os arquivos ao agente:

- **GPT**: ChatGPT web ("Create image"), tool `generate_image`.
- **NanoBanana**: Google Flow (Gemini Image: Nano Banana 3, 2.1, 2 Lite e Pro), tool `generate_image_nanobanana`.

Feito para o [nycode](https://github.com/marcioazam/nycode); funciona com qualquer cliente MCP stdio.

> [!WARNING]
> Automatizar o ChatGPT web ou o Google Flow e extrair o resultado programaticamente pode violar os termos de uso
> dos serviços e suspender a conta. O dono do projeto aceitou esse risco ([ADR 0009](docs/decisions/0009-risco-tos-aceito-uso-sob-demanda.md), [ADR 0011](docs/decisions/0011-provedor-nanobanana-google-flow.md)). Use sob demanda, uma
> chamada por pedido, nunca em loop ou lote.

Estado: funcional, uso pessoal (Linux). Geração real verificada em 2026-11-25 no ChatGPT (prompt longo, 16:9
transparente, imagem de referência, continuação de conversa) e em 2026-12-11 no Flow
([registro](docs/2026-12-11-nanobanana-flow.md)).

## Como funciona

```text
cliente MCP ──stdio──▶ azam-images-bridge ──CDP──▶ Chrome (chrome-profile/, Xvfb :94) ──▶ chatgpt.com
                              │            └─CDP──▶ Chrome (flow-profile/, Xvfb :94)   ──▶ flow.google.com/project/<id>
                              └──▶ out/<arquivo> + structuredContent
```

No GPT, cada chamada abre o Chrome com o perfil logado, entra no modo "Create image", sobe o esforço de raciocínio
para Alta, anexa referências, digita, envia (confirmado por sinal, nunca reenviado), espera a imagem, salva e fecha o
Chrome. No NanoBanana, abre o projeto do Flow, desliga o agente, escolhe modelo, proporção, resolução, raciocínio e
quantidade no painel (e confere), sobe as referências, envia uma vez, espera os blocos novos e baixa o original ou o
upscale 2K/4K pelo menu de cada imagem. Cada provedor tem o seu perfil e o seu lock. Os elementos da UI têm fallback
css → árvore ARIA → teclado, para sobreviver a mudanças das páginas. Detalhes:
[docs/architecture.md](docs/architecture.md).

## Requisitos

Linux com systemd de usuário, Google Chrome em `/usr/bin/google-chrome`, Xvfb e Rust (versão fixada em
`rust-toolchain.toml`). Uma conta do ChatGPT com geração de imagens e/ou uma conta Google com acesso ao Flow e um
projeto criado nele.

## Instalação

```bash
scripts/install.sh            # build release, binário em ~/.local/share/azam-images-bridge/bin/, unit Xvfb :94
azam-images-bridge login      # no desktop: entre no ChatGPT e feche a janela
AZAM_IMAGES_FLOW_URL=https://flow.google.com/project/<id> azam-images-bridge login --nanobanana   # conta Google
```

Registro no nycode (`~/.nycode/agent/mcp.json`):

```json
"azam-images-bridge": {
  "command": "~/.local/share/azam-images-bridge/bin/azam-images-bridge",
  "args": ["serve"],
  "env": {"DISPLAY": ":94", "AZAM_IMAGES_FLOW_URL": "https://flow.google.com/project/<id>"},
  "timeout": 600,
  "exposure": "deferred",
  "description": "…uma chamada por pedido, sem loops"
}
```

Atualização, rollback e diagnóstico: [docs/operations.md](docs/operations.md).

## Tools MCP

### `generate_image`

| Parâmetro | Regra |
| --- | --- |
| `prompt` | obrigatório, 1–4000 caracteres |
| `timeout_seconds` | 30–480, padrão 300 (inclui a fila do perfil) |
| `reference_images` | 1–4 arquivos PNG/JPEG/WebP sob `$HOME` ou `/tmp` |
| `aspect_ratio`, `transparent_background` | viram instruções no fim do prompt |
| `conversation_url` | `https://chatgpt.com/c/<id>`: continua uma conversa |
| `output_dir`, `filename` | cópia extra (0644) sem sobrescrever; `gato.png` gera `gato.png` |

Sucesso: texto `<path> (<mime>, <bytes> bytes)` por imagem e `chat: <url>`, um bloco `image` por arquivo ≤ 8 MB e
`structuredContent` (`outputSchema`):
`{call_id, chat_url, reasoning_effort, duration_ms, images: [{path, copy_path, mime, bytes, width, height}]}`.
Arquivos em `out/<UTC-ms>-<pid>-<n>.<png|webp|jpg>`, modo 0600.

Erro (`isError: true`): texto com prefixo estável (`login necessário…`, `o ChatGPT respondeu sem imagem…`,
`timeout…`, `ocupado…`, ``seletor `X` não encontrado``, entrada inválida) e `structuredContent`
`{call_id, error_kind, artifacts_dir}`. Progresso a cada 10 s quando o cliente manda `progressToken`.

### `bridge_status`

Só leitura: versão, Xvfb ativo, perfil, lock, login conhecido, última chamada e contagem de 24 h. Com
`check_ui: true` abre a home do ChatGPT e informa a estratégia que achou cada elemento, sem clicar nem enviar.

### `generate_image_nanobanana`

| Parâmetro | Regra |
| --- | --- |
| `prompt` | obrigatório, 1–4000 caracteres; descrição narrativa da cena funciona melhor |
| `model` | `nano-banana-3` (padrão), `nano-banana-2.1`, `nano-banana-2-lite`, `nano-banana-pro` |
| `aspect_ratio` | `1:1` (padrão), `16:9`, `9:16`, `4:3`, `3:4`, `3:2`, `2:3`, `5:4`, `4:5`, `21:9`, `4:1`, `1:4`, `8:1`, `1:8` |
| `resolution` | `1k` ou `2k` (padrão), só no `nano-banana-3` |
| `reasoning` | `low`, `medium` ou `high` (padrão), só no `nano-banana-3` e no `nano-banana-2.1` |
| `count` | 1–4 variações numa chamada (padrão 1) |
| `download` | `original` (padrão), `2k` ou `4k` (upscale do Flow, ~10 s por imagem; 4K exige plano Ultra) |
| `reference_images` | 1–4 arquivos PNG/JPEG/WebP sob `$HOME` ou `/tmp` (personagem, produto, estilo, imagem a editar) |
| `output_dir`, `filename`, `timeout_seconds` | como no `generate_image` |

Opção que o modelo não tem é erro `validation` antes de abrir o Chrome. Sucesso: texto por imagem e
`projeto: <url>`, blocos `image` e `structuredContent`
`{call_id, project_url, model, aspect_ratio, resolution, reasoning, count, download, credits, media_ids, titles,
duration_ms, images, agent}`. Erros com os mesmos `error_kind` do GPT (`login necessário: rode \`azam-images-bridge login
--nanobanana\``, `o Flow não gerou a imagem: …`, `o Flow não aceitou o comando: …`). Mapa da UI:
[docs/flow-element-map.md](docs/flow-element-map.md).

No compositor do agente do Flow (redesenho de 2026-12-16; botão `agent_settings` na tela e gatilho antigo escondido)
a geração usa o comando direto `/image` ([registro](docs/2026-12-17-nanobanana-flow-agente-imagem.md)): escolhe
`/image` por clique, ajusta modelo, proporção, resolução, raciocínio e quantidade no gatilho de configurações que o
chip do `/image` mostra (o popover antigo, com as mesmas conferências; desde a etapa 2c "Padrões de imagem" não é mais
escrito), confere que o chip continua, digita o prompt literal e envia. Gatilho que não aparece ao lado do chip falha
antes do envio (``elemento `settings` não encontrado no Flow (…)``, com `composer.html`). "Confirmar antes de gerar"
e "Mode" não são tocados. Se o agente pedir confirmação, o bridge não confirma: `no_image` com o prefixo `o agente do
Flow pediu confirmação antes de gerar; o bridge não confirma`. `agent` traz `mode` (rótulo do botão, lido sem
clique), `confirm` (`null` desde a etapa 2c), `command` (`/image`), `transcript` (`agent_transcript.txt` na pasta de
artefatos da chamada, 0600) e `messages` (as últimas ≤ 10); no compositor antigo é `null`. Em qualquer compositor,
quando o Flow entrega outra quantidade ou uma imagem fora da proporção pedida (±3%), o resultado e a linha do
`calls.jsonl` ganham `warnings` (frases em pt-BR, por exemplo `o Flow entregou 1 de 2 imagens pedidas`); as imagens
são mantidas.

### `nanobanana_status`

Só leitura: os campos do `bridge_status` para o perfil do Flow, mais `configured`, `project_url`, `options` e
`agent`. Com `check_ui: true` abre o projeto e devolve a estratégia de cada elemento e as opções da UI ao vivo
(modelos, proporções, grupos, créditos), sem selecionar nem enviar. No compositor do agente do Flow (redesenho de
2026-12-16) o painel antigo some e `agent` traz o modo, o diálogo de configurações do agente lido sem escolher nada
(controles, menus), o sub-painel "Padrões de imagem" em `agent.image_defaults` (aberto pela linha, lido com os menus e
fechado com Escape) e a pasta de artefatos; `options` sai desse sub-painel (com `counts`, `resolutions`,
`reasoning_levels`) ou `null` quando não dá para mapear. `probe_commands: true` (só com `check_ui`) digita apenas um
`/` no editor, lê os comandos sugeridos em `agent.commands` e apaga o `/`, sem Enter nem envio
([registro](docs/2026-12-16-nanobanana-flow-redesenhado.md)). `probe_image_command: true` (só com `check_ui` e
`probe_commands`) clica uma vez no `/image` desse popup, lê o compositor em ~0,3, 1,5 e 4 s e limpa: sai em
`agent.image_command` (`clicked`, `states`, `took`, `settings`, `cleared`, `trigger_hidden_after`) e
`image_command.html`, sem Enter, sem outro comando e sem envio. Com o chip no lugar, `settings` = `{caption, opened,
options, closed}`: a legenda do gatilho, um clique de navegação que abre o popover, a leitura do `check_ui` antigo
(`options`: modelos, proporções, grupos; nada escolhido, HTML em `direct_settings.html`) e o fechamento conferido;
popover que não fecha fecha o navegador quente. `trigger_hidden_after` diz se o gatilho sumiu com o chip ([registro](docs/2026-12-17-nanobanana-flow-agente-imagem.md#etapa-2b-ver-e-conferir-como-o-flow-mostra-o-image-escolhido-2026-12-17)).

Com `check_ui`, `grid` traz a grade como a geração a vê, lida sem rolar e sem clicar
([etapa 2d](docs/2026-12-17-nanobanana-flow-agente-imagem.md#etapa-2d-um-bloco-novo-só-conta-no-topo-da-grade-e-nunca-quando-é-upload-2026-12-17)):
- `top`: nenhuma grade está rolada;
- `pending`: os blocos pendentes;
- `tiles`: por bloco pronto, `index` (posição no DOM), `staged_upload` (título com nome de referência do bridge) e
  `redo` (`true`, `false` ou `null` sem hotbar).

Nunca traz id, título ou URL. Se a leitura falhar, `grid` vira `{error}` e o resto do `check_ui` segue.

## Prompts MCP

| Prompt | Argumentos | Faz |
| --- | --- | --- |
| `nanobanana_image` | `idea`, `style`, `aspect_ratio`, `text`, `references` | monta um prompt narrativo no padrão do Google e chama `generate_image_nanobanana` uma vez |
| `nanobanana_edit` | `image_path`, `change`, `keep` | edição: descreve só a mudança, preserva o resto, envia a imagem como referência |
| `chatgpt_image` | `idea`, `aspect_ratio`, `transparent` | prompt claro e uma chamada de `generate_image` |

No nycode: `/mcp__azam-images-bridge__nanobanana_image` (idem para os outros).

## Subcomandos

| Comando | Faz |
| --- | --- |
| `serve` | servidor MCP stdio |
| `login [--nanobanana]` | abre o Chrome do perfil no desktop para login humano (`--nanobanana`: perfil do Flow, no projeto) |
| `map [--dump <dir>] [--create-image] [--attach <png>] [--open <url>]` | mapeia a UI sem enviar nada ([contrato](docs/chatgpt-element-map.md)) |
| `report [--since <N>(m\|h\|d)] [--json]` | resumo de `calls.jsonl`: ok/erro, p50/p95, erros por tipo |

## Configuração

| Variável | Padrão | Uso |
| --- | --- | --- |
| `AZAM_IMAGES_HOME` | `~/.local/share/azam-images-bridge` | `chrome-profile/`, `profile.lock`, `flow-profile/`, `flow-profile.lock`, `out/` (0700) |
| `AZAM_IMAGES_URL` | `https://chatgpt.com/` | só chatgpt.com (https) ou `http://127.0.0.1:<porta>` (fixture) |
| `AZAM_IMAGES_FLOW_URL` | — | projeto do Flow para o NanoBanana: só `https://flow.google.com/project/<id>` ou `http://127.0.0.1:<porta>` (fixture); sem ela as tools do Flow respondem `validation`, valor inválido impede o `serve` |
| `AZAM_IMAGES_CHROME` | `/usr/bin/google-chrome` | binário do Chrome |
| `AZAM_IMAGES_DISPLAY` | `:94` | Xvfb dedicado; o `DISPLAY` herdado é ignorado por `serve`, `map` e `check_ui` |
| `AZAM_IMAGES_XVFB_WAIT` | `10` | espera pelo Xvfb, 1–60 s |
| `AZAM_IMAGES_FLOW_IDLE_SECONDS` | `300` | sessão quente do NanoBanana ([ADR 0012](docs/decisions/0012-sessao-quente-do-flow.md)): o Chrome e a aba do projeto ficam abertos entre chamadas e fecham depois de tantos segundos sem uso; 0 a 3600, e `0` fecha ao fim de toda chamada |
| `AZAM_IMAGES_HUMAN_SEED` | — | só para testes: semente das trajetórias e pausas do cursor no Flow (número, ou texto que vira um), para repetir uma rodada |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | — | exporta traces por OTLP/HTTP; sem ela nada sai da máquina (`OTEL_SDK_DISABLED=true` desliga) |

Observabilidade em `$XDG_STATE_HOME/azam-images-bridge/`: `logs/` (JSON por passo), `calls.jsonl` (uma linha por
chamada) e `artifacts/<call_id>/` em todo erro (screenshot, DOM, elementos, console; últimos 50).

## Desenvolvimento

```bash
scripts/gate.sh               # static, test, coverage (Chrome em Xvfb) e security
```

Leia [CONTRIBUTING.md](CONTRIBUTING.md) e, se for um agente, [AGENTS.md](AGENTS.md). Testes: [docs/testing.md](docs/testing.md).

## Documentação

[Índice](docs/README.md) · [PRD](docs/product/prd.md) · [Arquitetura](docs/architecture.md) ·
[Decisões (ADRs)](docs/decisions/) · [Operação](docs/operations.md) · [Testes](docs/testing.md) ·
[Changelog](CHANGELOG.md) · [Segurança](SECURITY.md) · [Suporte](SUPPORT.md) ·
[Código de conduta](CODE_OF_CONDUCT.md)

## Licença

[MIT](LICENSE). Contém código derivado do [GPTVoice](https://github.com/mutedvector/gptvoice-discord) (MIT), via
martha-voz; origem em [NOTICE](NOTICE).
