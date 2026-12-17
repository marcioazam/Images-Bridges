# Mapa de elementos do Google Flow (NanoBanana)

Fonte: `src/flow/selectors.rs` (`Target`, `radio`, `model_item`, `aspect_item`, `asset_item`, `size_item`) e
`src/flow/download.rs` (`tile_menu`, `toast_dismiss`), `src/flow/selectors/cover.rs` (`tour_skip`),
`src/flow/selectors/modal.rs` (`modal_dismiss`), `src/flow/selectors/agent.rs` (`agent_settings`) e
`src/browser/human.rs` (cursor, roda e pausas).
- **Como os elementos são achados:** as estratégias são tentadas na ordem **css → aria**. A primeira que acha vence, vai
  para `calls.jsonl` (`strategies.<elemento>`) e é logada (`warn` quando não é css).
- **Teclado:** entra só onde a UI aceita:
  - Enter **uma** vez no composer como fallback do envio (ADR 0007);
  - Escape para fechar menus;
  - Escape para fechar o tour de boas-vindas quando o "Pular" dele não recebe o clique;
  - Escape (e só Escape) para fechar um modal de anúncio (`modal_dismiss`).
- **Mapa:** UI real, projeto logado, mapeada por CDP sem enviar nada em 2026-12-11 (scripts e capturas na tarefa,
  [registro](2026-12-11-nanobanana-flow.md)). Decisão: [ADR 0011](decisions/0011-provedor-nanobanana-google-flow.md).

- **css**: seletor ou expressão JS com os helpers do prelúdio:
  - `visible` (tem caixa e não está oculto);
  - `text` (texto sem os nomes de ícone `mat-icon`);
  - `label` (texto sem o 🍌 inicial);
  - `overlay` (itens visíveis dentro de `.cdk-overlay-pane`);
  - `icon` (nome do ícone).
- **aria**: `Accessibility.queryAXTree` (nome exato) ou `getFullAXTree` (nome que contém), depois o centro da caixa do nó.
  O clique é sempre confiável (`Input.dispatchMouseEvent`).
- **Clique só no que recebe o ponteiro** (`flow_click` e o `tile_menu`): o clique sai quando três condições valem
  juntas no ponto de pouso (um deslocamento sorteado em ±25% em volta do centro). Até lá, o fluxo relê a cada 50 ms dentro do prazo do passo.
  - `document.elementFromPoint` cai no próprio elemento ou dentro dele.
  - A opacidade efetiva (o produto com a dos ancestrais) é ≥ 0,99.
  - Nenhuma animação finita da linha do tempo do documento roda no elemento ou nos ancestrais. Spinners infinitos e a
    animação ligada ao scroll do `mat-sidenav-container` não contam.
  - Motivo, medido em 2026-12-11: um menu do Material (menu do bloco, submenu de download, modelos, proporções) perde
    o clique em três janelas ao abrir.
    1. ~1–20 ms: o painel aparece opaco e clicável, mas com `_mat-menu-exit` ainda ativa.
    2. Em seguida, `_mat-menu-enter` o faz crescer a partir de opacidade 0.
    3. ~25–180 ms: o painel tem `mat-menu-panel-animating` (`pointer-events: none`), e o clique cai no
       `div.cdk-overlay-pane`.
  - Na janela 1 o press acerta o item, mas o release cai depois da troca e o menu fecha sem selecionar. Rodada live 2:
    `o Flow não aceitou a proporção "1:1"`.
  - Depois de cada download, o toast "O download da imagem foi concluído. Dispensar" (`mat-snack-bar-container`, canto
    superior direito) cobre por ~5,5 s o "Mais opções" dos blocos da direita. Hoje o fluxo clica em "Dispensar"
    (`toast_dismiss`) entre uma imagem e a próxima e espera até 2 s o aviso sumir. O prazo de 15 s do `tile_menu` fica
    como rede, e nele o aviso também é dispensado.
  - Se o elemento continua coberto ou animando até o fim do prazo, o erro é ``elemento `X` coberto ou em animação no
    Flow: o clique não chegaria nele`` (`element_not_found`), com um log `warn` que descreve o que está no ponto do
    clique (tag, role e até 3 classes; sem texto, URL ou id).
  - **Tour de boas-vindas** (visto no Flow real em 2026-12-16, [registro](2026-12-16-nanobanana-tour-do-flow.md)): um
    popover branco ancorado no item "Conversas" da barra lateral, com contador `1 / 5`, texto sobre as novidades,
    "Avançar" e "Pular". Uma camada da tela inteira toma o ponteiro, então nenhum clique chega ao alvo. A marcação
    nunca foi capturada (fica fora do `<main>` do artefato), e por isso o achado é por texto e role, não por classe.
    - Proativo: no início do `prepare`, antes do primeiro clique, um tour visível é fechado com um clique humano em
      "Pular" (`tour_skip`), e o fluxo espera até 2 s ele sumir.
    - Reativo: dentro de `flow_click`, a cada 10 leituras com o alvo achado mas sem receber o ponteiro, o fluxo procura o
      tour; se houver, pula e segue esperando no mesmo prazo (o tempo do clique no tour não conta). No máximo 2
      tentativas por clique; depois disso vale o erro `coberto` de sempre.
    - Se o "Pular" não recebe o clique em 2 s, Escape (`strategies.tour_skip = "key"`). Nada além do "Pular" é
      clicado.
  - **Modal de anúncio** (visto no Flow real em 2026-12-16, [registro](2026-12-16-nanobanana-modal-do-flow.md)): um
    cartão escuro centralizado sobre a página escurecida, com o selo "EARLY ACCESS · GOOGLE AI ULTRA", o título "A more
    powerful Flow", um texto rolável e, no rodapé, "Ver todos os registros de alterações" e "Começar"; sem ícone de
    fechar. A marcação nunca foi capturada (fica fora do `<main>`).
    - Achado por role (`modal_script`): um `[role=dialog]`, `[role=alertdialog]`, `[aria-modal="true"]` ou
      `dialog[open]` visível que contém o elemento do topo no ponto do clique ou no centro da tela. Ficam de fora os
      que a ponte trata: o painel de configurações (`flow-toggles`), menus (`[role=menu]`), o seletor de mídia
      (`[role=listbox]`, `[role=option]`, `button.asset-item`, `button.sidebar-upload-btn`), o diálogo de direitos de
      uso (Concordo / I agree) e o tour (contador, Avançar/Next, Pular/Skip).
    - Fechado só com Escape (`strategies.modal_dismiss = "keyboard"`), com espera de até 2 s para ele sumir. Nenhum
      botão do modal é clicado: "Começar" ativaria o Flow redesenhado, decisão do dono, e o link de alterações sai da
      página.
    - Proativo no `prepare`, logo depois do tour; com o modal fechado, o tour é procurado de novo. Reativo em
      `flow_click`, junto do tour (`uncover`, mesma cadência de 10 leituras). No máximo 2 Escapes por chamada
      (`BrowserSession::modal_escapes`). Um modal que ignora o Escape dá um `warn` com o título (≤ 80 caracteres, sem
      URL) e o erro `coberto` de sempre.
  - Achados pela árvore ARIA não têm esse teste. A árvore só entra depois de 1,2 s, quando o menu já assentou.
  - O Iniciar geração desabilitado também não recebe o ponteiro, mas o envio tem lógica própria: espera habilitar.
- **Interação humana** (`src/browser/human.rs`; só o Flow, o GPT segue com `click_at`, D3 do
  [registro de 2026-12-11](2026-12-11-nanobanana-humano-desempenho.md)): todo clique do Flow (`flow_click`, o "Mais
  opções" do bloco e o clique do fallback ARIA) segue esta ordem.
  1. **Reação** de 120–260 ms antes dos cliques deliberados (`settings`, `model_item`, `aspect_item`, `download_item`,
     `download_size`, `send`, `tile_menu`). Ela conta a partir do último evento do cursor e sobrepõe a espera do menu
     abrir em vez de somar.
  2. **Trajetória** desde a última posição do cursor: Bézier quadrática com desvio de até 10% da distância, suavização
     *smootherstep*, ±1 px de ruído e duração de 60 + 90·log2(1 + d/40) ms, limitada a 90–320 ms (forma da lei de
     Fitts, ponta rápida de um usuário treinado). São 6–20 eventos `mouseMoved`,
     o último no ponto exato.
  3. **Pouso** dentro de ±25% da largura e da altura em volta do centro, com o teste de ponto feito nesse ponto.
  4. **Repouso** de 20–60 ms e o teste de ponto de novo. Se o elemento se moveu (o cursor não está a 1,5 px do ponto),
     o cursor reposiciona, até 6 trajetórias. Depois de 10 leituras sem receber o ponteiro, o pouso volta ao centro
     exato.
  5. `mousePressed`, 50–95 ms, `mouseReleased`.
- **Submenu de download pela linha do gatilho** (S9 do
  [registro de 2026-12-11](2026-12-11-nanobanana-humano-desempenho.md)): o Angular Material fecha um submenu assim que
  o ponteiro entra em outra linha do menu pai.
  - Depois do clique em "Fazer o download", o cursor espera o submenu assentar e entra nele em linha reta, na altura
    da linha do gatilho, até 8 px dentro do painel. Só então vai até o tamanho.
  - Medido no Flow real: uma curva direta até "4K" fechou o submenu em 8 de 10 tentativas; pela linha, 0 de 20.
- **Rolagem só por roda:** fora da área visível, o alvo vem por `mouseWheel` de 100–240 px, 30–70 ms entre eventos, com
  o cursor sobre o rolável. Nunca `scrollIntoView` nem `scrollTop`. Depois de 4 rodadas seguidas sem efeito (ou 60 no
  total), o fallback é por script: log `warn` e `strategies.scroll = "programmatic"`.
  - Exceção conhecida: o caminho ARIA (`src/browser/ax.rs`, compartilhado com o GPT) ainda usa
    `DOM.scrollIntoViewIfNeeded` para achar o ponto. Ele só entra depois de 1,2 s sem o css.
- **Hover do bloco:** o "Mais opções" só recebe o ponteiro com o bloco em hover. O cursor desliza direto até ele, sem
  espera fixa (a de 400 ms saiu): o teste de ponto espera a transição de opacidade. Sem o botão no DOM ou fora da
  tela, o cursor vai antes ao bloco (até 1 s) e só então vem o ARIA mais próximo do bloco.
- **Aleatoriedade:** splitmix64 em std (D6). `AZAM_IMAGES_HUMAN_SEED` (um número, ou um texto que vira número por
  hash) fixa a sequência; sem ela, relógio e PID.

| Elemento | css | aria (role: nomes) | Teclado |
|---|---|---|---|
| `composer` | `div.ProseMirror[contenteditable="true"][role="textbox"]`, `[contenteditable="true"][role="textbox"]` | textbox: O que você quer criar?, What do you want to create? | texto por `Input.insertText` |
| `send` | `button.generate-icon-button[type="submit"]`, `button[aria-label="Iniciar geração"]`, `…"Start generating"` | button: Iniciar geração, Start generating, Generate | Enter uma vez, 2,5 s depois do clique sem sinal |
| `settings` | `button.settings-trigger-button`, `button[aria-label="Gatilho de configurações"]`, `…"Settings trigger"` (no compositor do agente fica `hidden` e vazio: `missing`) | button: Gatilho de configurações, Settings trigger | — |
| `model_picker` | `button[aria-label="Selecionar família de modelos"]`, `…"Select model family"`; no estado do painel, o botão do overlay cujo texto começa com 🍌 | button: Selecionar família de modelos, Select model family | — |
| `aspect_picker` | `button.aspect-ratio-menu-trigger`, `button[aria-label^="Proporção:"]`, `…^="Aspect ratio:"` | button contém: Proporção:, Aspect ratio: | — |
| `add_menu` | `button.add-menu-trigger`, `button[aria-label="Adicionar elementos à caixa de comando"]` | button: Adicionar elementos à caixa de comando, Add elements to the prompt box | — |
| `upload` | `button.sidebar-upload-btn` (texto "Fazer upload de mídia"); botão visível com ícone `upload` | button contém: Fazer upload, Enviar arquivo, Upload | — |
| `agent_toggle` | `button.switch[aria-label="Agente do Flow"]`, `button[aria-label="Agente do Flow"]`, `…"Flow agent"` (estado em `aria-pressed`) | button: Agente do Flow, Flow agent | — |
| `clear_prompt` | `button[aria-label="Apagar comando"]`, `…"Clear prompt"` | button: Apagar comando, Clear prompt | — |
| `consent_agree` | `mat-dialog-container button[cdkfocusinitial]`; botão do diálogo com texto Concordo / I agree | button: Concordo, I agree | — |
| `include_in_prompt` | `button.detail-add-to-prompt-btn` visível e habilitado | button contém: Incluir no comando, Include in prompt, Add to prompt | — |
| `download_item` | item `[role=menuitem]` do overlay com ícone `download` ou texto "download" | menuitem contém: download | Escape fecha |
| `tile_menu` | no `flow-image-tile` do `img[data-media-id=<id>]`: botão `aria-label` Mais opções / More options ou ícone `more_vert` (aparece no hover) | button: Mais opções, More options | — |
| rádios do painel (`radio`) | `flow-toggles button[role=radio]` cujo `text` é o rótulo | radio contém: o rótulo | — |
| `model_item` | `[role=menuitem]` do overlay cujo `label` é o modelo, ou começa com ele mais um espaço | menuitem contém: o modelo | Escape fecha |
| `aspect_item` | `[role=menuitemradio]` do overlay cujo texto começa com a proporção | menuitemradio contém: a proporção | Escape fecha |
| `asset_item` | `button.asset-item`, `[role=option]` com o nome único do arquivo | option contém: o nome | — |
| `download_size` | `[role=menuitem]` do overlay que começa com `1K`, `2K` ou `4K` (original: texto "original") | menuitem contém: o tamanho | Escape fecha |
| `toast_dismiss` | botão visível de `mat-snack-bar-container` (ou `.mat-mdc-snack-bar-container`) com texto Dispensar / Dismiss | button: Dispensar, Dismiss | — |
| `tour_skip` | `button`/`[role=button]` visível com texto exato Pular / Skip, num contêiner (até 6 níveis acima) que também mostra um contador `^\s*\d+\s*/\s*\d+\s*$` ou tem um botão Avançar / Next | button: Pular, Skip (nome exato; só vale com um contador ou um Avançar/Next visível na página) | Escape, só com o tour detectado e o Pular sem receber o clique |
| `modal_dismiss` (nunca clicado) | `[role=dialog]`, `[role=alertdialog]`, `[aria-modal="true"]`, `dialog[open]` visível com o elemento do topo no ponto do clique ou no centro da tela, fora os painéis da ponte e o tour | o próprio achado é por role e atributos ARIA (no DOM) | Escape, a única ação; no máximo 2 por chamada |
| `agent_settings` | `button.agent-settings-button`; `button[aria-haspopup="dialog"]` com aria-label que começa com "Agent settings" ou "Configurações do agente" | button contém: Agent settings, Configurações do agente | Escape fecha o diálogo (só no `check_ui`) |

## Estrutura real e receitas

### Página e login

- O projeto fica em `https://flow.google.com/project/<id>`, uma SPA Angular com overlays `cdk-overlay-pane`.
- Deslogado, o Flow redireciona para `/about?returnUrl=…` ou para `accounts.google.com`, com o link "Sign in".
  - O fluxo confere a página por até 25 s.
  - Erro: `login necessário: rode \`azam-images-bridge login --nanobanana\``.
- O switch "Agente do Flow" (`aria-pressed="true"`) muda o envio para o agente; o fluxo desliga antes de digitar.
- Rascunho antigo e chips de referência: "Apagar comando" limpa os dois.

### Compositor do agente (redesenho de 2026-12-16)

Visto no Flow real em 2026-12-16 entre 15:21 e 23:05 UTC ([registro](2026-12-16-nanobanana-flow-redesenhado.md)); o
diálogo do agente e o popup de `/` foram lidos pela sonda em 2026-12-17 00:27 UTC. A ponte gera nesse modo pelo
comando direto `/image` desde a etapa 2 ([registro](2026-12-17-nanobanana-flow-agente-imagem.md)).
- O compositor virou um cartão flutuante de conversa (`flow-creative-agent-prompt-box`), com o cabeçalho "Nova
  conversa" (`flow-agent-session-picker`).
- Editor: ProseMirror `div[role=textbox][contenteditable]` em `flow-rich-text-editor.prompt-input`, aria-label
  "Descreva seu objetivo, use @ para adicionar mídia e / para comandos diretos". O css do `composer` casa; o nome
  ARIA dele não.
- O gatilho antigo (`button.settings-trigger-button`) continua em `div.submit-controls`, com `hidden` e rótulo vazio:
  o `settings` sai `missing`. O switch "Agente do Flow" (`agent_toggle`) sumiu.
- Botão novo `agent_settings` em `div.agent-footer-actions > flow-agent-settings-popover`: `aria-haspopup="dialog"`,
  `aria-expanded`, aria-label "Agent settings, Standard", rótulo `.agent-settings-label` com o modo ("Padrão"), ícone
  `settings_2`, sem `aria-controls`.
- **Diálogo do agente** (visto): `div[role=dialog].agent-settings-popover[aria-label="Configurações do agente"]`, três
  seções `h2.popover-heading`:
  1. "Confirmar antes de gerar": `mat-button-toggle-group[role=radiogroup]` com `button[role=radio]` "Sempre"
     (`aria-checked=true`; aria-description "O agente vai pedir confirmação antes de gerar mídia.") e "Nunca" ("… vai
     gerar mídia e gastar créditos automaticamente."). Preferência da conta: só o `check_ui` lê (desde a etapa 2c a
     geração não abre o diálogo e `agent.confirm` sai `null`).
  2. "Padrões": `flow-generation-defaults-rows` com `button.image-defaults-row` (`.defaults-row-title` "Padrões de
     imagem", `.defaults-row-caption` "🍌 Nano Banana 3, 16:9, 2 saídas", ícone `arrow_forward`) e
     `button.video-defaults-row` ("Padrões de vídeo", "Omni 1.2 Flash, 16:9, 1 saída").
  3. "Mode": `flow-thinking-mode-picker` → `flow-radio-group[role=radiogroup][aria-label=Mode]` com
     `label.radio-option` "Padrão" (selecionado) e "Deep thinking" (input `cdk-visually-hidden`). Só lido.
- **Sub-painel "Padrões de imagem"** (nunca visto): a ponte clica na linha (navegação) e lê o diálogo de novo. Grupo
  de escolha = `[role=radiogroup]` visível (rádios `[role=radio]` ou os `label` dos inputs) ou menu de um
  `[aria-haspopup]` (até 6, cada um aberto, lido e fechado com Escape). A dimensão de cada grupo vem das entradas
  ("Nano Banana" = modelo; todas `N:M` = proporção; `1k/2k/4k` = resolução; Baixo/Médio/Alto = raciocínio; números
  = quantidade); grupo sem dimensão nunca é clicado. Sai com Escape ou, se o painel ficar, com o voltar
  ("Voltar"/"Back"/`arrow_back`).
- **Popup de `/`** (visto): `div[role=listbox].direct-command-options[aria-label=Comandos]` com
  `button[role=option].direct-command-option`, cada um com `.direct-command-option-command` e
  `.direct-command-option-hint`: `/image` "Generate an image directly" (`aria-selected=true`,
  `.direct-command-option-active`), `/video` "Generate a video directly", `/animate` "Animate from start & end frames".
- O "Iniciar geração" (`send`) segue `button.generate-icon-button[type=submit]`.
- A barra lateral mostra "Todas as mídias", "Conversas" e "Ferramentas" ("Criar ferramenta").
- **`check_ui` nesse modo:** o mapa sai com `settings: "missing"` e `options: null`, e o campo `agent` traz a sonda
  só leitura. Ela clica no `agent_settings`, lê o diálogo (título, headings, controles com o estado ARIA) e até 4
  menus dele, fechando cada um com Escape, e fecha o diálogo com Escape. Nada dentro dele é escolhido. Com
  `probe_commands: true`, digita um `/`, lê o popup de comandos, aperta Escape e apaga o `/`. O HTML lido vai para
  `artifacts/check-<uuid>/` (`agent_settings.html`, `commands.html`).
- **`check_ui` (etapa 2):** depois do diálogo, abre "Padrões de imagem", lê título, controles e grupos
  (`agent.image_defaults`), sai e fecha; `options` sai desse sub-painel. HTML em `image_defaults.html`.
- **"Padrões de imagem"** (visto, `check_ui` 2026-12-17T03:12Z): `mat-dialog` separado `flow-settings-dialog`
  ("Configurações", `h2.settings-title`, `button[aria-label=Fechar]`, abas Geral/Agente/Memória/Avatar,
  `button[aria-label=Voltar]`, `h3.defaults-title`); `flow-radio-group[role=radiogroup][aria-label=Modelo]` com
  `label.radio-option`; `flow-aspect-ratio-menu button[aria-label="Proporção: 16:9"]` (menu de 14 `menuitemradio`);
  `flow-toggles` "Número de respostas" (x1–x4), "Resolução" (1k, 2k), "Nível de raciocínio" (Baixo, Médio, Alto).
- **Caixa do compositor do agente** (vista no `dom.html` de 2026-12-17): `flow-creative-agent-prompt-box > … >
  flow-base-prompt-box > … > div.prompt-top-row > flow-rich-text-editor.prompt-input` com
  `span.prosemirror-placeholder`, `div.prosemirror-editor > div.ProseMirror[role=textbox]` e espelho oculto
  `div[hidden] > span > span.leading-items` (vazio); `div.bottom-controls` com `flow-add-menu`,
  `flow-agent-settings-popover` e `button[aria-label="Iniciar geração"]` (desabilitado vazio).
- **`/image` escolhido** (visto, `probe_image_command` 2026-12-17T04:47Z, `image_command.html` sem URL): o listbox
  fecha e `div.bottom-controls` passa a ter, depois do `flow-add-menu`, `flow-direct-command-chip >
  div.direct-command-chip` com `mat-icon.direct-command-chip-icon` "image", `span.direct-command-chip-label` "Imagem"
  e `button[aria-label="Remover comando"]` (ícone `close`), fora do ProseMirror; o placeholder e o aria-label do
  editor viram "Descreva a imagem"; `div.submit-controls` mostra o gatilho antigo visível
  (`button.settings-trigger-button[aria-label="Gatilho de configurações"]`, `span.mdc-button__label >
  span.direct-settings-summary` "🍌 Nano Banana 3 crop_landscape x1") ao lado do "Iniciar geração"; o
  `flow-agent-settings-popover` não aparece nessa leitura. A detecção da etapa 2b pega o chip como elemento novo
  (`new_item`).
- **Configurações do `/image`** (etapa 2c, HIPÓTESE até a sonda ler o popover): o gatilho ao lado do chip abre o
  popover antigo (tabela "Painel de configurações" abaixo) e é ele que decide modelo, proporção, quantidade,
  resolução e raciocínio do `/image`; "Padrões de imagem" não vale para ele (a primeira geração real pelo `/image`,
  com "Padrões de imagem" em 3:4 x2 2k, voltou 1 imagem 1493×640, 21:9 ~1k, como o gatilho). A sonda lê o popover
  (`agent.image_command.settings`, `direct_settings.html`) sem escolher nada.
- **Geração nesse modo** (`agent_settings` na tela e `settings` ausente ou escondido; com o gatilho visível vale o
  caminho antigo):
  1. preparo de sempre (tour, modal, composer vazio) e referências pelo upload de sempre;
  2. o modo (`.agent-settings-label`) é lido sem clique; o diálogo do agente e "Padrões de imagem" não são abertos
     (etapa 2c);
  3. `/` no editor, espera o listbox e clica no `/image` exato (nunca Enter); confere listbox fechado e `/image` como
     chip, texto inicial ou elemento novo da caixa (etapa 2b); se não, ``elemento `image_command` …`` com o estado da
     caixa no detalhe e `composer.html` salvo antes do Escape e do apagar;
  3b. espera o gatilho ao lado do chip (até 4 s; se não vier, ``elemento `settings` …`` com a mesma evidência) e
     ajusta modelo, proporção, resolução, raciocínio e quantidade pelo caminho antigo (`apply_settings`); o rádio
     Imagem/Vídeo é garantido se existir e pulado se faltar; depois confere que o chip continua;
  4. prompt literal (`Input.insertText`, cursor no fim); confere o texto todo (espaços normalizados, depois do
     `/image`) e o número de chips de referência;
  5. "Iniciar geração": daqui em diante conta como enviado (ADR 0007);
  6. sem bloco novo em 3 s e com botão "Gerar"/"Generate"/"Confirmar"/"Confirm"/"Continuar" visível na conversa
     (`flow-agent-conversation` ou `[role=log]`): `no_image`, sem clicar; senão coleta e baixa como antes;
  7. a conversa visível vai para `agent_transcript.txt` (0600, ≤ 200 KB, URLs removidas) e para `agent` no
     resultado.
- **Inventado no fixture** (`agent=1`, nunca visto): a conversa (`flow-agent-conversation[role=log]`, mensagens com
  `data-message-author-role`), o pedido de confirmação (`agent_confirm=1`), as formas negativas do comando
  (`cmd=lead|none|open`) e, como hipótese, o gatilho do chip abrir o popover antigo e as imagens seguirem esse popover.
  Real: o chip (`cmd=chip`, padrão) e o gatilho em `div.submit-controls`. Flags: `direct_trigger=hidden`,
  `direct_mode=none` (popover sem Modo), `deliver=wrong` (1 imagem 21:9 qualquer que seja o pedido).

### Painel de configurações (`settings`)

O gatilho mostra o resumo, por exemplo `🍌 Nano Banana 3 crop_16_9 x2`. O painel é ele mesmo um `.cdk-overlay-pane` e só
fecha pelo gatilho; Escape fecha só os menus.

| Grupo (`flow-toggles[aria-label]`) | Opções (texto dos rádios) | Modelos |
|---|---|---|
| Modo | Imagem, Vídeo | todos (o fluxo força Imagem) |
| Resolução da imagem | 1k, 2k | só Nano Banana 3 |
| Nível de raciocínio | Baixo, Médio, Alto (a descrição "Rápido e eficiente", "Aprofundamento equilibrado", "Muito detalhado" fica em `aria-description` do `mat-button-toggle`, fora do texto do rádio) | Nano Banana 3 e 2.1 |
| Quantidade de resultados | x1, x2, x3, x4 | todos |

- **Linha de custo:** "A geração vai usar N créditos" (`a.credit-cost-link`). Hoje o custo é 0; o Flow conta cotas diárias por modelo
  ([registro](2026-12-11-nanobanana-flow.md#pesquisa)).
- **Menu de modelos** (`[role=menuitem]`):
  - 🍌 Nano Banana Pro ("Disponível até 22 de dez.")
  - 🍌 Nano Banana 2 Lite
  - 🍌 Nano Banana 2.1
  - 🍌 Nano Banana 3
- **Menu de proporções** (`[role=menuitemradio]`, as mesmas 14 em todos os modelos):

| Proporção | Nome na UI |
|---|---|
| 8:1 | Banner largo |
| 4:1 | Panorâmica |
| 21:9 | Cinema |
| 16:9 | Widescreen |
| 3:2 | Foto |
| 4:3 | TV |
| 5:4 | Impressão |
| 1:8 | Arranha-céu |
| 1:4 | Banner alto |
| 9:16 | Stories |
| 2:3 | Pôster |
| 3:4 | Retrato |
| 4:5 | Redes sociais |
| 1:1 | Perfil |

Depois de aplicar, o fluxo relê o painel inteiro (modelo, proporção, cada grupo) e falha com
`o Flow não aceitou <opção> …` se algum valor não pegou.

### Grade e blocos

- **Grade:** `cdk-virtual-scroll-viewport.tiles-container`, virtualizada, com o mais novo primeiro.
- **Bloco pronto:** `flow-image-tile` > `img.image[data-media-id]`.
  - O `alt` é igual para upload e geração: "Bloco mostrando a imagem de um usuário".
  - Rodapé `button.footer-left[aria-label=<título>]` > `span.footer-title`. Num upload o título é o nome do arquivo.
  - `src`: `https://flow.google.com/asb/<token>=s512-rw` (miniatura WebP de 512 px).
  - **Upload × geração** (`dom.html` real de 2026-12-16, grade ociosa, 12 blocos renderizados):
    - os dois têm a hotbar `flow-image-hotbar` (favorito, download, `more_vert`, "Animar" `motion_blur`);
    - só o gerado tem `button.reuse-button[aria-label="Reutilizar comando"]`, ícone `redo`;
    - o upload do bridge tem o título do arquivo preparado, `ref-<n>-<8 hex>.<ext>`, de qualquer chamada;
    - o gerado tem o título que o Flow escolhe (ex.: "Four giant eagle designs lineup").
  - **Leitura** (`src/flow/grid/mod.rs`, `GridState`): para cada bloco pronto, `index` dá a posição entre todos os
    `flow-image-tile` na ordem do DOM e `redo` diz se a hotbar tem o redo. Há duas estratégias: css `.reuse-button`,
    ou `aria-label` Reutilizar comando/Reuse prompt ou ícone `redo`. Sem hotbar, `redo` é `null`. `top` diz que
    nenhuma grade está rolada.
  - **Bloco novo** (`src/flow/grid/fresh.rs`, etapa 2d): conta só se cumpre as três regras.
    - Está fora da linha de base.
    - Não é upload: o título não é nome preparado e a hotbar, quando existe, tem `redo`.
    - Está antes do primeiro bloco da linha de base ainda renderizado. Sem nenhum renderizado, a grade precisa estar
      no topo e o bloco entre os primeiros `count` + pendentes.
    - A janela virtual pode trazer um bloco antigo para o DOM depois do envio (falha real de 2026-12-17T06:54Z).
- **Estados do bloco** (sem `img[data-media-id]`, salvo o pronto). O status sai do bloco **sem o prompt**
  (`.footer .subtitle`): palavras do comando nunca viram progresso nem falha.
  - **Pendente `N%`:** `flow-image-tile` > `flow-pending-tile` com `N%` na área de status (cabeçalho). A marcação exata do
    "N%" não foi capturada; o fluxo lê o texto do bloco menos o `.subtitle`.
  - **Na fila:** `flow-image-tile > flow-pending-tile.queued`. Capturado em 2026-12-14 (marcação em
    [2026-12-15](2026-12-15-nanobanana-bloco-na-fila.md)):
    - `.header-title` = "Na fila" (dentro de `.header-leading.queued`);
    - o prompt em `.footer .subtitle`;
    - botão `button.cancel-button[aria-label=Cancelar]` em `.cancel-button-wrapper`;
    - sem "N%". A fila é curta (o bloco ganhou imagem ~60 s depois) e o fluxo espera: conta como pendente.
    - Duas estratégias: css (`flow-pending-tile`, `.queued`, `.cancel-button`, `aria-label` Cancelar/Cancel) e texto do
      status ("Na fila", "Queued", "In queue").
  - **Falho:** o texto de falha na área de status ("Falha na geração", "error", "policy", …) ou um `mat-snack-bar-container`.
    O fluxo devolve `no_image` com esse texto. A marcação do bloco falho não foi capturada: o fixture a supõe com o
    texto no `.header-title` e sem o botão de cancelar.
  - **Pronto:** `img.image[data-media-id]` (acima).
  - Ordem da leitura: pronto, `N%` (pendente), texto de falha, sinais de fila (pendente). `GridState.pending` conta os
    pendentes e os na fila.
- **Linha de base:** a grade é rolada ao topo e são precisas duas leituras iguais dos ids a 700 ms (até 10 s). O fixture
  `latetiles` cobre blocos antigos que aparecem tarde.

### Referências (`add_menu` → `upload`)

1. "+" abre o seletor (overlay) com "Fazer upload" e os assets do projeto.
2. O fluxo intercepta o seletor nativo:
   - liga `Page.setInterceptFileChooserDialog`;
   - recebe o evento `Page.fileChooserOpened`;
   - entrega os arquivos com `DOM.setFileInputFiles`, todos de uma vez.
3. Na primeira vez da conta aparece o diálogo "Direitos de uso desta imagem"; o fluxo clica em "Concordo".
4. O asset aparece como "Enviando <nome>" e depois com o nome. O fluxo usa nomes únicos `ref-<n>-<8hex>.<ext>`
   porque o upload também vira bloco na grade.
5. Clicar no asset adiciona o chip `flow-image-ingredient-chip` (`aria-busy` vai a `false` quando pronto). Em alguns
   estados o primeiro clique abre o detalhe, e aí "Incluir no comando" adiciona o chip.

### Download (`tile_menu` → `download_item` → `download_size`)

Fluxo: o cursor desliza até o "Mais opções" do bloco (os botões do bloco aparecem com o hover, por uma transição de
opacidade de ~200 ms que o teste de ponto espera) → "Fazer o download" → submenu com 3 itens. Cada download mostra o
toast "Baixando sua imagem…" e depois "O download da imagem foi concluído." por ~5,5 s, que o fluxo dispensa com
um clique em "Dispensar" (`toast_dismiss`) antes do próximo bloco.

| Item do submenu | Arquivo baixado (2026-12-11) |
|---|---|
| "1K Tamanho original (1K)" | JPEG 1024×1024, 262 KB |
| "2K Aprimorada" | JPEG 2048×2048, 875 KB |
| "4K Aprimorada" | JPEG 4096×4096, 2,9 MB |

- O download chega por CDP:
  - `Browser.setDownloadBehavior` grava numa pasta privada da chamada;
  - o evento `Browser.downloadProgress` sinaliza o fim;
  - o nome sugerido vira o `title` da saída.
- Upscale leva cerca de 10 s por imagem; o 4K exige plano Ultra.
- Sem o menu, o original vem da imagem mostrada com sufixo `=s0`. Medido: JPEG 1024×1024 de 92 KB, que é recomprimido e
  menor que o do menu. O upscale não tem fallback e falha com ``elemento `tile_menu` não encontrado``.

## Quando o Flow muda

1. `nanobanana_status` com `check_ui: true` diz a estratégia de cada elemento e as opções que a UI oferece agora, sem
   selecionar nem enviar.
2. Atualize este mapa, `src/flow/selectors.rs` e `tests/fixtures/fake-flow.html`. Escreva o teste vermelho antes da correção e o
   verde depois, registrados em `docs/`. Todo elemento novo tem pelo menos duas estratégias.
