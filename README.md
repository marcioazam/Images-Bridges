# azam-images-bridge

Servidor MCP (stdio) em Rust que dirige um Chrome dedicado, em Xvfb, no chatgpt.com para gerar imagens (modo Chat → `+` → "Create image"). Consumidor previsto: nycode. Derivado da martha-voz/GPTVoice (MIT, ver `NOTICE`).

Estado: funcional (geração real verificada em 2026-11-25). Subcomandos: `serve` (MCP stdio), `login` (sessão humana no perfil dedicado) e `probe --dump <dir> [--click-plus]` (oculto; captura DOM para reajustar seletores quando o chatgpt.com mudar). Plano, seletores e evidência: `docs/2026-11-25-azam-images-bridge.md`.

## Tool `generate_image`

- Entrada: `prompt` (obrigatório, 1–4000 caracteres), `timeout_seconds` (opcional, 30–480, padrão 300; inclui a espera na fila do perfil), `reference_images`, `aspect_ratio`, `transparent_background`, `conversation_url`, `output_dir` e `filename` (opcionais; limites no schema e nas `instructions` do servidor). Em `filename`, uma extensão de imagem (`.png`, `.jpg`, `.jpeg`, `.webp`) é ignorada: `gato.png` gera `gato.png`, não `gato.png.png`.
- Sucesso: texto com `<path> (<mime>, <bytes> bytes)` por imagem e `chat: <url>`, mais um bloco `image` por arquivo ≤ 8 MB, e `structuredContent` (`outputSchema`): `{call_id, chat_url, reasoning_effort: "high"|"unavailable", duration_ms, images: [{path, copy_path|null, mime, bytes, width, height}]}`. Arquivos em `out/<UTC-ms>-<pid>-<n>.<png|webp|jpg>`, modo 0600.
- Erros (`isError: true`): `login necessário: rode \`azam-images-bridge login\``, `o ChatGPT respondeu sem imagem: …`, `timeout: a geração passou de N s`, `ocupado: outra geração está usando o perfil`, ``seletor `X` não encontrado`` e entrada inválida.
- Erro estruturado: além do texto, `structuredContent` = `{call_id, error_kind, artifacts_dir|null}` (não segue o `outputSchema`, que descreve o sucesso).
- Progresso: notificação a cada 10 s quando o cliente manda `progressToken` (o nycode manda e rearma o timeout).

## Tool `bridge_status` e subcomando `report`

- `bridge_status { check_ui?: bool }` (só leitura): versão, display do Xvfb ativo?, perfil existe, lock livre/ocupado, login conhecido (`ok`/`login_required`/`unknown`, do último `calls.jsonl`), última chamada e contagem de 24 h; mesma saída em `structuredContent`. Sem `check_ui` não abre Chrome nem cria arquivos. Com `check_ui: true` abre o Chrome no Xvfb com o perfil, carrega a home e devolve por elemento a estratégia vencedora (`css`, `aria`, `key`) ou `missing`, sem clicar, digitar nem enviar; com o perfil em uso falha com `ocupado`.
- `azam-images-bridge report [--since <N>(m|h|d)] [--json]` (padrão 24h): lê `calls.jsonl` (linhas inválidas são contadas e puladas) e imprime total, ok/erro/cancelado, erros por `error_kind`, p50/p95 (nearest-rank) global e por passo, estratégia vencedora por elemento e contagem de `reasoning_effort`.

## Registro no nycode

Em `~/.nycode/agent/mcp.json`:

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

Skill do nycode: `~/.nycode/agent/skills/azam-images/SKILL.md` (quando usar, opções, diagnóstico, limites).

Rollback desta versão (SOTA, 2026-11-25): copiar `~/.local/share/azam-images-bridge/bin/azam-images-bridge.v0.1.0` sobre o binário (tag `v0.1.0`), restaurar `~/.nycode/agent/mcp.json.bak-2026-11-25-sota` e remover `~/.nycode/agent/skills/azam-images/`. Rollback total: remover essa entrada; `systemctl --user disable --now azam-images-bridge-xvfb.service` e apagar a unit em `~/.config/systemd/user/`; apagar `~/.local/share/azam-images-bridge/` (perfil logado e imagens).

## Aviso de risco (ToS)

Automatizar o ChatGPT web e extrair o resultado programaticamente é proibido pelos termos da OpenAI e pode levar à suspensão da conta. O dono do projeto aceitou esse risco; use sob demanda, sem loops.

## Instalação

```bash
scripts/install.sh
```

Compila em release (`CARGO_TARGET_DIR` padrão `~/.cache/azam-images-bridge/target`), instala o binário em `~/.local/share/azam-images-bridge/bin/` e habilita a unit `azam-images-bridge-xvfb.service` (Xvfb `:94`).

## Login

```bash
azam-images-bridge login
```

Rode no desktop, com o `DISPLAY` do usuário: abre o Chrome com o perfil dedicado; entre no ChatGPT e feche a janela ("sessão gravada no perfil dedicado"). O servidor usará `DISPLAY=:94`.

## Variáveis de ambiente

- `AZAM_IMAGES_HOME`: raiz de dados (absoluta; padrão `~/.local/share/azam-images-bridge`) com `chrome-profile/`, `profile.lock` e `out/` (dirs 0700).
- `AZAM_IMAGES_URL`: padrão `https://chatgpt.com/`; só aceita chatgpt.com (https) ou `http://127.0.0.1:<porta>/...` (fixture de teste).
- `AZAM_IMAGES_CHROME`: padrão `/usr/bin/google-chrome`.
- `AZAM_IMAGES_DISPLAY`: display do Xvfb dedicado (padrão `:94`; sempre usado por `serve`, `map` e `check_ui`; o `DISPLAY` herdado é ignorado). `AZAM_IMAGES_XVFB_WAIT`: espera pelo Xvfb, 1–60 s (padrão 10); sem display → erro `xvfb_unavailable`.
- `OTEL_EXPORTER_OTLP_ENDPOINT` / `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` (opcional): exporta os traces por OTLP/HTTP; sem eles nada sai da máquina. `OTEL_SDK_DISABLED=true` desliga.

## Observabilidade

Em `$XDG_STATE_HOME/azam-images-bridge/` (padrão `~/.local/state/…`): `logs/` (JSON por passo com `trace_id`, `call_id`, `duration_ms`, `outcome`), `calls.jsonl` (uma linha por chamada: passos, estratégias de localização, `reasoning_effort`, outcome/`error_kind`) e `artifacts/<call_id>/` em todo erro (screenshot, DOM, `elements.json`, console; 0700/0600, últimos 50). O erro devolvido cita `call_id` e a pasta. `azam-images-bridge map [--dump]` mapeia a UI sem enviar nada (contrato em `docs/chatgpt-element-map.md`).

## Limites

Prompt de 1 a 4000 caracteres; `timeout_seconds` de 30 a 480 (padrão 300); imagem acima de 8 MB volta só como path. Um Chrome por chamada, serializado pelo lock do perfil.
