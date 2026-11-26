# azam-images-bridge

Servidor [MCP](https://modelcontextprotocol.io) (stdio) em Rust que gera imagens pelo **ChatGPT web** ("Create
image") num Chrome dedicado e invisível (Xvfb), e devolve os arquivos ao agente. Feito para o
[nycode](https://github.com/marcioazam/nycode); funciona com qualquer cliente MCP stdio.

> [!WARNING]
> Automatizar o ChatGPT web e extrair o resultado programaticamente viola os termos de uso da OpenAI e pode
> suspender a conta. O dono do projeto aceitou esse risco ([ADR 0009](docs/decisions/0009-risco-tos-aceito-uso-sob-demanda.md)). Use sob demanda, uma
> chamada por imagem, nunca em loop ou lote.

Estado: funcional, uso pessoal (Linux). Geração real verificada em 2026-11-25 (prompt longo, 16:9 transparente,
imagem de referência, continuação de conversa).

## Como funciona

```text
cliente MCP ──stdio──▶ azam-images-bridge ──CDP──▶ Chrome (perfil dedicado, Xvfb :94) ──▶ chatgpt.com
                              │
                              └──▶ out/<arquivo>.png + structuredContent
```

Cada chamada abre o Chrome com o perfil logado, entra no modo "Create image", sobe o esforço de raciocínio para Alta,
anexa referências, digita, envia (confirmado por sinal, nunca reenviado), espera a imagem, salva e fecha o Chrome. Um
lock serializa as chamadas. Os elementos da UI têm fallback css → árvore ARIA → teclado, para sobreviver a mudanças do
chatgpt.com. Detalhes: [docs/architecture.md](docs/architecture.md).

## Requisitos

Linux com systemd de usuário, Google Chrome em `/usr/bin/google-chrome`, Xvfb e Rust (versão fixada em
`rust-toolchain.toml`). Uma conta do ChatGPT com geração de imagens.

## Instalação

```bash
scripts/install.sh            # build release, binário em ~/.local/share/azam-images-bridge/bin/, unit Xvfb :94
azam-images-bridge login      # no desktop: entre no ChatGPT e feche a janela
```

Registro no nycode (`~/.nycode/agent/mcp.json`):

```json
"azam-images-bridge": {
  "command": "~/.local/share/azam-images-bridge/bin/azam-images-bridge",
  "args": ["serve"],
  "env": {"DISPLAY": ":94"},
  "timeout": 600,
  "exposure": "deferred",
  "description": "…uma chamada por imagem, sem loops"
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

## Subcomandos

| Comando | Faz |
| --- | --- |
| `serve` | servidor MCP stdio |
| `login` | abre o Chrome do perfil no desktop para login humano |
| `map [--dump <dir>] [--create-image] [--attach <png>] [--open <url>]` | mapeia a UI sem enviar nada ([contrato](docs/chatgpt-element-map.md)) |
| `report [--since <N>(m\|h\|d)] [--json]` | resumo de `calls.jsonl`: ok/erro, p50/p95, erros por tipo |

## Configuração

| Variável | Padrão | Uso |
| --- | --- | --- |
| `AZAM_IMAGES_HOME` | `~/.local/share/azam-images-bridge` | `chrome-profile/`, `profile.lock`, `out/` (0700) |
| `AZAM_IMAGES_URL` | `https://chatgpt.com/` | só chatgpt.com (https) ou `http://127.0.0.1:<porta>` (fixture) |
| `AZAM_IMAGES_CHROME` | `/usr/bin/google-chrome` | binário do Chrome |
| `AZAM_IMAGES_DISPLAY` | `:94` | Xvfb dedicado; o `DISPLAY` herdado é ignorado por `serve`, `map` e `check_ui` |
| `AZAM_IMAGES_XVFB_WAIT` | `10` | espera pelo Xvfb, 1–60 s |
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
