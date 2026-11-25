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
| `file_input` | `input[type="file"]`, `input[type="file"][accept*="image"]` (pode estar oculto) | button contém: upload, attach, anexar, enviar arquivo (não serve para anexar) | — | **não confirmado — confirmar na tarefa 8** |
| `upload_preview` | `[data-testid*="attachment"]`, `[data-testid*="file-thumbnail"]` | img contém: attachment, uploaded, anexo, imagem enviada | — | **não confirmado — confirmar na tarefa 8** |
| `reasoning_control` | `button[aria-label*="reasoning" i]`, `…*="raciocínio" i`, `[data-testid*="reasoning"]` | button contém: reasoning, esforço de raciocínio, raciocínio, thinking | — | **não confirmado — confirmar na tarefa 8** |
| `reasoning_high_option` | JS: item (`menuitemradio`/`menuitem`/`option`/`button`) cuja 1ª linha é `High`/`Alta` | menuitemradio, option, menuitem: High, Alta | — | **não confirmado — confirmar na tarefa 8** |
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
