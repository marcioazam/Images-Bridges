# Operação

## Instalação

```bash
scripts/install.sh
```

Compila em release com `--locked` (`CARGO_TARGET_DIR` padrão `~/.cache/azam-images-bridge/target`), instala o binário
em `~/.local/share/azam-images-bridge/bin/` (0700) e habilita a unit `azam-images-bridge-xvfb.service` (Xvfb `:94`,
endurecida com `NoNewPrivileges`, `ProtectSystem=strict`, `ProtectHome`).

## Login

```bash
azam-images-bridge login
```

Rode no desktop, com o `DISPLAY` do usuário: abre o Chrome com o perfil dedicado. Entre no ChatGPT e feche a janela
("sessão gravada no perfil dedicado"). O servidor usa o Xvfb `:94`, nunca o desktop. Repita quando aparecer
`login_required`.

NanoBanana (Google Flow):

```bash
AZAM_IMAGES_FLOW_URL=https://flow.google.com/project/<id> azam-images-bridge login --nanobanana
```

Abre o Chrome do perfil `flow-profile/` no projeto (sem a variável, em `https://flow.google.com/`). Entre na conta
Google, confira que o projeto abre e feche a janela. O erro `login necessário: rode \`azam-images-bridge login
--nanobanana\`` pede este passo.

## Registro no nycode

Entrada `azam-images-bridge` em `~/.nycode/agent/mcp.json` (exemplo no [README](../README.md#instalação)), com
`exposure: "deferred"`.

Peças do harness:

| Peça | Caminho | Papel |
|---|---|---|
| Skill | `~/.nycode/agent/skills/azam-images/SKILL.md` | quando usar, escolha do provedor, opções, limites e cotas, diagnóstico |
| Referência de prompt | `~/.nycode/agent/skills/azam-images/references/prompting.md` | templates por uso e self-check, lida sob demanda |
| Agente | `~/.nycode/agent/agents/image-prompt-engineer.md` | escreve e revisa o prompt e os argumentos; nunca gera |
| Template | `~/.nycode/agent/prompts/nanobanana.md` | `/nanobanana <ideia>`: uma geração guiada pela skill |

- `timeout: 600` cobre o teto de 480 s da tool. O progresso a cada 10 s rearma o timeout do nycode.
- O NanoBanana precisa de `"AZAM_IMAGES_FLOW_URL": "https://flow.google.com/project/<id>"` no `env` da entrada. Sem
  ela, as tools do Flow respondem `validation` e o GPT segue normal.
- Os prompts MCP aparecem no nycode como `/mcp__azam-images-bridge__nanobanana_image` (e `__nanobanana_edit`,
  `__chatgpt_image`).

## Atualização

1. Guarde o binário atual: `cp ~/.local/share/azam-images-bridge/bin/azam-images-bridge{,.prev}`.
2. `git pull` na `main` e `scripts/install.sh`.
3. Confira: `bridge_status` com `check_ui: true` (nenhum elemento `missing`) e `azam-images-bridge report`.

## Rollback

- **Versão anterior:** copie o binário guardado (`.prev`, ou `azam-images-bridge.v0.1.0` para a tag `v0.1.0`) sobre
  `bin/azam-images-bridge`. Se a versão mudou a entrada do nycode, restaure o backup do `mcp.json`
  (`~/.nycode/agent/mcp.json.bak-2026-12-11-nanobanana` para a versão com o NanoBanana,
  `~/.nycode/agent/mcp.json.bak-2026-11-25-sota` para a versão SOTA) e remova ou restaure
  `~/.nycode/agent/skills/azam-images/`, `agents/image-prompt-engineer.md` e `prompts/nanobanana.md`.
- **Total:** remova a entrada do `mcp.json`; `systemctl --user disable --now azam-images-bridge-xvfb.service` e apague
  a unit em `~/.config/systemd/user/`; apague `~/.local/share/azam-images-bridge/` (perfil logado e imagens) e
  `~/.local/state/azam-images-bridge/` (logs e artefatos).
- **Só a sessão quente do NanoBanana** ([ADR-0012](decisions/0012-sessao-quente-do-flow.md)): ponha
  `"AZAM_IMAGES_FLOW_IDLE_SECONDS": "0"` no `env` da entrada do nycode e reconecte o servidor (`/mcp reconnect
  azam-images-bridge` ou uma sessão nova). Cada chamada volta a abrir e fechar o Chrome, sem build.

## Sessão quente do NanoBanana

Depois de uma geração com sucesso, o Chrome do perfil `flow-profile/` e a aba do projeto ficam abertos no Xvfb, por
`AZAM_IMAGES_FLOW_IDLE_SECONDS` (padrão 300). A próxima chamada, de qualquer sessão do nycode, reusa a aba e pula a
partida, a carga e o diálogo de direitos dos uploads.

- **Ver:** `nanobanana_status` traz `warm_browser` (`open`, `idle_seconds`, `pid`, `idle_limit_seconds`). O estado
  fica em `~/.local/share/azam-images-bridge/flow-browser.json`, e `pgrep -af flow-profile` mostra o processo.
- **Fecha sozinho:**
  - depois do tempo sem uso;
  - quando a sessão do nycode termina (EOF ou SIGTERM do `serve`), se nenhuma chamada o estiver usando;
  - em toda chamada que falha;
  - antes de `login --nanobanana`.
- **Fechar na mão**, sem perder nada: encerre a sessão do nycode, ou espere o tempo, ou rode `login --nanobanana`.
  Matar o processo também é seguro: a próxima chamada descarta o estado de um PID morto e parte a frio.
- **Memória:** ~0,5 GB enquanto aberto. Numa máquina com OOM frequente, reduza o tempo ou use `0`.
- **Porta CDP:** fica aberta em `127.0.0.1` enquanto a sessão está quente (ADR-0012, riscos).

## Diagnóstico

1. `bridge_status` / `nanobanana_status` (sem efeitos): Xvfb ativo, perfil, lock, login conhecido, última chamada do
   provedor (o NanoBanana também diz se `AZAM_IMAGES_FLOW_URL` está configurada e se há navegador quente, em
   `warm_browser`).
2. Com `check_ui: true`: abre a home do ChatGPT ou o projeto do Flow e diz a estratégia de cada elemento, sem clicar
   em enviar; no Flow também lê modelos, proporções, grupos e créditos do painel.
3. `azam-images-bridge report --since 24h` (ou `--json`): ok/erro, erros por tipo, p50/p95 por passo, estratégias.
4. O erro devolvido cita `call_id` e, quando há, a pasta `artifacts/<call_id>/` com `screenshot.png`, DOM do `<main>`
   (`dom.html`), `overlays.html` (os diálogos visíveis fora do `<main>`, como o modal de anúncio do Flow; até 200 KB,
   só quando há algum), `elements.json` e console.

### Por `error_kind`

| `error_kind` | Causa provável | Ação |
| --- | --- | --- |
| `validation` | opção fora dos limites ou path fora de `$HOME`/`/tmp` | corrigir a chamada; nada foi aberto |
| `busy` | outra geração segura o lock até o prazo | esperar; não repetir em loop |
| `xvfb_unavailable` | o socket de `:94` não respondeu | `systemctl --user status azam-images-bridge-xvfb.service`; `restart` |
| `chrome_start` | Chrome ausente, perfil travado por outro Chrome | conferir `AZAM_IMAGES_CHROME`; `pgrep -af chrome-profile` |
| `login_required` | sessão expirada, Cloudflare ou captcha | `azam-images-bridge login` no desktop |
| `element_not_found` | o chatgpt.com mudou um elemento | ver [Quando o chatgpt.com muda](#quando-o-chatgptcom-muda) |
| `attach_failed` | previews das referências não ficaram prontos em 60 s | ver o screenshot; conferir os arquivos |
| `send_disabled` | Send não habilitou em 5 s | screenshot: limite de uso, aviso, texto vazio |
| `send_ignored` | Send visível e habilitado, clique e Enter ignorados | `map`; possível mudança no Send |
| `composer_stuck` | texto ficou no composer e o Send sumiu | screenshot e `elements.json` |
| `timeout` | a geração passou do `timeout_seconds` | aumentar o prazo (até 480) ou tentar mais tarde |
| `no_image` | o ChatGPT respondeu com texto (recusa, limite de uso) | ler a resposta no `chat_url`; ajustar o prompt |
| `download_invalid` | os bytes baixados não são PNG/JPEG/WebP | artefatos; reportar |
| `cancelled` | o cliente cancelou ou o processo recebeu SIGTERM | nada; o lock foi solto |
| `internal` | estado inesperado (pílula sumiu, conversa não abriu; no Flow, `o Flow não aceitou <opção>`: o painel não ficou com o valor pedido) | artefatos; no Flow, `nanobanana_status` com `check_ui`; abrir issue com `call_id` |

No NanoBanana os mesmos tipos valem, com estas diferenças: `login_required` pede `login --nanobanana`; `no_image`
traz o texto de falha do bloco ou do snackbar do Flow (filtro de segurança, cota diária; falha bloqueada não conta na
cota); `element_not_found` com ``elemento `tile_menu` `` num `download` 2k/4k quer dizer que o menu do bloco mudou
(o original ainda baixa pela imagem mostrada); `validation` com `AZAM_IMAGES_FLOW_URL` quer dizer que a entrada do
`mcp.json` não tem o projeto.

## Quando o chatgpt.com muda

1. `azam-images-bridge map --dump /tmp/azam-map --create-image` (não envia nada; usa o perfil e o Xvfb). Com o perfil
   em uso, espere a geração atual terminar.
2. Compare a saída com [chatgpt-element-map.md](chatgpt-element-map.md): qual elemento caiu para `aria`/`key` ou
   ficou `missing`.
3. Atualize o fixture `tests/fixtures/fake-chatgpt.html` para imitar a estrutura nova e escreva o teste que falha.
4. Ajuste `src/chatgpt/selectors.rs` (o seletor novo primeiro, os antigos como fallback), veja o verde e atualize o
   mapa de elementos.
5. Gate, PR e `scripts/install.sh`. Uma geração real de confirmação só com decisão do dono
   ([ADR-0009](decisions/0009-risco-tos-aceito-uso-sob-demanda.md)).

Para o Flow, o procedimento é o de [flow-element-map.md](flow-element-map.md#quando-o-flow-muda).

## Dados e privacidade

O perfil guarda os cookies da conta (`chrome-profile/` do ChatGPT, `flow-profile/` do Google); `out/` guarda as
imagens; os artefatos guardam o DOM da conversa ou do projeto. Tudo é privado
do usuário (0700/0600), com retenção de 50 pastas de artefatos e 14 arquivos de log diário. `calls.jsonl` cresce sem
rotação: apague linhas antigas quando quiser (o `report` ignora linhas inválidas). Antes de anexar evidência a uma
issue ou a `docs/evidence/`, remova prompt, IDs de conversa e qualquer token.
