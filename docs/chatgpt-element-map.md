# Mapa de elementos do ChatGPT

Fonte: `src/chatgpt/selectors.rs` (`element_spec`). Cada elemento tem estratégias tentadas na ordem **css → aria → teclado** (AC19); a primeira que acha vence, é registrada em `calls.jsonl` (`strategies.<elemento>`) e logada (`warn` quando não é css). Só falha com `element_not_found` (cita o elemento e as estratégias tentadas) quando todas falham.

- **css**: seletores (ou uma expressão JS, quando o seletor não expressa o texto da 1ª linha); a primeira entrada de cada elemento confirmado é a do v0.1.0.
- **aria**: `Accessibility.queryAXTree` (nome exato en/pt) ou `getFullAXTree` (nome que contém, sem caixa) → `DOM.getBoxModel` → centro do quad; nós ignorados, desabilitados ou sem caixa não valem. O clique é o confiável (`Input.dispatchMouseEvent`).
- **teclado**: só `send` (Enter, com o composer achado por css/aria; entra depois de 1,5 s para não enviar antes do botão hidratar) e `new_chat` (Ctrl+Shift+O).

Status: **confirmado** = observado no spike do v0.1.0 (`docs/2026-11-25-azam-images-bridge.md`, "Seletores"); **não confirmado** = estratégia plausível, a confirmar na tarefa 8 (UI real, login humano).

| Elemento | css | aria (role: nomes) | Teclado | Status |
|---|---|---|---|---|
| `composer` | `[contenteditable="true"][role="textbox"]`, `#prompt-textarea`, `div.ProseMirror[…]`, `textarea[data-testid='prompt-textarea']` | textbox contém: ask chatgpt, pergunte ao chatgpt, message chatgpt, mensagem | — | confirmado (css 1); aria não confirmado |
| `send` | `button[aria-label="Send"]`, `…"Send prompt"`, `[data-testid="send-button"]`, `button[aria-label^="Enviar" i]` | button: Send, Send prompt, Enviar, Enviar prompt | Enter | confirmado (css 1); demais não confirmados |
| `stop` | `button[aria-label="Stop"]`, `…"Stop streaming"`, `[data-testid="stop-button"]`, `^="Parar"` | button: Stop, Stop streaming, Parar, Parar de transmitir | — | confirmado (css 1) |
| `plus` | `button[aria-label="Add files and more"]`, `[data-testid="composer-plus-btn"]` | button: Add files and more, Adicionar arquivos e mais | — | confirmado (css 1) |
| `create_image_item` | JS: botão visível cuja 1ª linha é `Create image`/`Criar imagem` | button e menuitem contêm: create image, criar imagem | — | confirmado (css); aria não confirmado |
| `create_image_pill` | JS: folha visível no form do composer com texto `Create image`/`Criar imagem` | button contém: create image, criar imagem | — | confirmado (css); aria não confirmado |
| `file_input` | `input[type="file"][aria-label="Attach photos"]`, `input[type="file"][accept="image/*"][multiple]:not([capture])`, `input[type="file"]:not([capture])` (oculto; o fluxo escolhe `Attach photos`, depois `image/*` múltiplo, depois qualquer que aceite imagem; nunca o de `capture`, "Take a photo") | button contém: upload, attach, anexar, enviar arquivo (não serve para anexar) | — | **confirmado na UI real** (2026-11-25, `docs/evidence/sota/live-attach-dom.html`: 4 inputs — Take a photo [capture], Attach photos or videos, Attach photos, Attach files) |
| `upload_preview` | `[data-composer-attachments] div.composer-attachment-surface` (um por anexo; o `span` interno repete a classe), botão `button[aria-label="Remove <arquivo>"]` dentro; sem `blob:` e sem `data-testid`. Pronto = contagem == N e nenhum `[aria-busy="true"]`, `[role=progressbar]` ou `.animate-spin` DENTRO de `[data-composer-attachments]`, em 2 leituras de 500 ms. Fallback sem a área: testids, `img[blob:]`, botões `Remove …` no form | img contém: attachment, uploaded, anexo, imagem enviada | — | **confirmado na UI real** (2026-11-25, `docs/evidence/sota/live-attach-{dom.html,screenshot.png}`) |
| `reasoning_control` | `button[data-composer-navigation-target="reasoning"]` (atributo `data-selected-reasoning-effort` = `high`/`medium`/…, lido antes do texto), `button[aria-label="Select ChatGPT model"]` (texto = nível: Medium/High), `button[aria-label*="reasoning" i]`, `…*="raciocínio" i`; o passo espera até 5 s o controle montar | button: Select ChatGPT model (exato); contém: reasoning, esforço de raciocínio, raciocínio | — | **confirmado na UI real** (2026-11-25, também no modo Create image; atributo visto em `live-attach-dom.html`) |
| `reasoning_high_option` | `[role="menu"] span[role="slider"]` (`aria-valuemin` 0, `aria-valuemax` 2, `aria-valuenow`; High = now == max); JS legado: item cuja 1ª linha é High/Alta | slider (qualquer nome), menuitemradio: High, Alta | — | confirmado na UI real (css); aria não confirmado |
| `chat_mode` | JS: `button[aria-pressed]` com texto `chat` | button: Chat (lê `pressed`) | — | confirmado (css) |
| `login_prompt` | JS: `a`/`button` visível com texto Log in / Sign in / Entrar | button e link: Log in, Entrar | — | parcial (o login check usa `PAGE_STATE_SCRIPT`); não confirmado como elemento |
| `gallery_image` | `[data-testid="generated-image-gallery"] img`, `[data-testid="generated-image-preview"] img` | img contém: generated image, imagem gerada (o `src` vem de `DOM.describeNode`) | — | confirmado (css 1) |
| `user_turn` | `[data-message-author-role="user"]`, `[data-testid="user-message"]`, `article[data-turn="user"]` | article contém: you said, você disse | — | **não confirmado** (o spike não achou atributo de turno; confirmar na tarefa 8) |
| `new_chat` | `a[data-testid="create-new-chat-button"]`, `[data-testid="new-chat-button"]` | link e button: New chat, Novo chat | Ctrl+Shift+O | **não confirmado — confirmar na tarefa 8** (o fluxo ainda abre a URL inicial em vez de clicar) |

O fluxo usa `locate` para composer, send, stop (fallback aria no poll), plus, create_image_item/pill, chat_mode e gallery_image; os demais só aparecem no `map` até as tarefas 8–10.

## Rodar `map`

```
azam-images-bridge map [--dump <dir>] [--create-image] [--attach <png>] [--open <url>]
```

Abre o Chrome no display dedicado (AC3) com o perfil logado (pega o lock; não rode com um `serve` ativo), espera o composer e imprime em stdout:

```json
{ "url": "…", "ts": "…", "elements": { "send": { "found": true, "strategy": "css", "detail": "button[aria-label=\"Send\"]", "visible": true }, … } }
```

`strategy` é `css`, `aria` ou `key` (atalho assumido: `visible: false`, não verificado); elemento sem nenhuma estratégia → `found: false`. Nunca digita nem envia.

- `--dump <dir>`: grava também `page.html`, `state.json`, `candidates.json`, `elements.json` e `screenshot.png` (dir 0700).
- `--create-image`: abre o menu `+` e escolhe Create image antes de mapear (clique confiável).
- `--attach <png>`: anexa o PNG (magic conferido) por `DOM.setFileInputFiles` no `file_input` achado por css; sem enviar prompt.
- `--open <url>`: abre `http(s)://…` em vez de `AZAM_IMAGES_URL`.

`probe --dump <dir> [--click-plus]` continua aceito com os flags e a saída antigos.

Testes com a fixture (`DISPLAY=:94 cargo test --test map_cli -- --ignored`): `mode=nocss` tira `aria-label` de Send e `+` (ficam só com `aria-labelledby`), e uma geração conclui com `strategies.send == "aria"` e `strategies.plus == "aria"`.

## Pílula `Create image` (tarefa 9)

A pílula é um `span contenteditable=false` DENTRO do composer. Nunca entra no texto do composer (`composer_state_script` a oculta ao ler `innerText`), o foco deixa o cursor colapsado no fim e limpar rascunho seleciona só o conteúdo editável depois dela; se ela some ao digitar, o envio aborta com `internal`. O Send se move enquanto o composer cresce: o clique espera o ponto estável e confirma com `elementFromPoint`.

### Estrutura real e receitas (probe CDP sem envio, `/tmp/azam-map/composer2`, 2026-11-25)

- Pílula: `span[data-inline-selection-pill][data-system-hint-type="picture_v2"]` (contenteditable=false) dentro do `<p>` do composer, label "Create image"; depois de inserida o `<p>` tem a pílula + um espaço. Seletor css principal de `create_image_pill`: `[data-system-hint-type="picture_v2"]`.
- Limpar rascunho: foco + Ctrl+A (`modifiers=2`, key `a`, code `KeyA`, vk 65) + Backspace → `<p data-empty-paragraph>`; funciona com qualquer rascunho, mas apaga a pílula, então roda antes de Create image. Seleção por Range de script NÃO apaga no ProseMirror.
- Digitar mantendo a pílula: foco + Ctrl+End (`End`, vk 35, `modifiers=2`) + `Input.insertText`.

## Esforço de raciocínio e anexos (tarefa 10)

Ordem do fluxo: `new_chat` (limpa rascunho) → `chat_mode` → `create_image` (pílula) → `reasoning` → `attach` → `type` → `send`.

- `reasoning` (receita confirmada na UI real): lê o texto de `button[aria-label="Select ChatGPT model"]`; se já é `High`/`Alta` não abre o menu (0 cliques). Senão clique confiável no botão → `role=menu` com o item "Power" focado → lê `span[role=slider]` (`aria-valuenow`/`aria-valuemax`); ArrowRight (keyDown/keyUp, vk 39, até 4 vezes) até igualar → Escape → confirma o texto do botão `/^(High|Alta)$/i` (≤2 s). Resultado `reasoning_effort` = `high` ou `unavailable` (controle ausente, menu sem slider ou rótulo que não chegou a High: `warn!` e segue). Nunca usa Ctrl+A (a pílula sobrevive).
- `attach`: `Runtime.evaluate` acha o `input[type=file]` (o que aceita `image/*`, senão o primeiro), `DOM.setFileInputFiles` com os caminhos canônicos, espera ≥N previews sem spinner (2 leituras seguidas, 400 ms, ≤60 s; falha → `attach_failed`). Se a pílula existia e sumiu, `create_image` roda de novo uma vez. Várias imagens num input sem `multiple` não foram testadas na UI real.
- Conversa existente: navega para `<origem do AZAM_IMAGES_URL>/c/<id>`, espera duas leituras iguais (500 ms) de `{turnos, imagens}`, limpa o rascunho com Ctrl+A+Backspace antes de `create_image` e guarda o conjunto de `src` da galeria; `poll` e download ignoram esses `src`. **Não confirmado na UI real.**
