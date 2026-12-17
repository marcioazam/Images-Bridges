# NanoBanana: geração no compositor do agente pelo comando direto `/image`, etapa 2: registro (2026-12-17)

Continuação da [etapa 1](2026-12-16-nanobanana-flow-redesenhado.md). O dono delegou ("Continuar e decida voce oque e
melhor") e o lead decidiu. Base `main` (`b03e579`, PR #16). Nenhuma geração real, teste `live_` ou `login` rodou nesta
tarefa, e nada chegou ao Google Flow: só o fixture local ([ADR 0009](decisions/0009-risco-tos-aceito-uso-sob-demanda.md)).
Ledger de gerações reais desta tarefa: nenhuma. A primeira chamada real depois desta mudança fica com o lead.

## Objetivo

Desde o redesenho de 2026-12-16 toda geração do NanoBanana falha em `settings`: o gatilho antigo está no DOM com
`hidden` e o switch "Agente do Flow" sumiu. O caminho antigo desligava esse switch para que o prompt chegasse literal
ao modelo de imagem. O substituto é o comando direto `/image` ("Generate an image directly"). Esta etapa gera nesse
modo e, no `check_ui`, lê o sub-painel "Padrões de imagem".

## Evidência (em palavras; sem captura, URL, ID de projeto ou conta)

`nanobanana_status` com `check_ui` e `probe_commands`, binário do PR #16, 2026-12-17T00:27Z:
- `ui`: `add_menu`, `agent_settings`, `composer` e `send` por css; `settings` e `agent_toggle` `missing`.
- Diálogo do agente: `div[role=dialog].agent-settings-popover` com aria-label "Configurações do agente" e três seções
  `h2.popover-heading`:
  1. "Confirmar antes de gerar": `mat-button-toggle-group[role=radiogroup]` com `button[role=radio]` "Sempre"
     (marcado; "O agente vai pedir confirmação antes de gerar mídia.") e "Nunca" ("… vai gerar mídia e gastar
     créditos automaticamente.").
  2. "Padrões": `button.image-defaults-row` ("Padrões de imagem", legenda "🍌 Nano Banana 3, 16:9, 2 saídas", ícone
     `arrow_forward`, ou seja, navega para um sub-painel) e `button.video-defaults-row` ("Padrões de vídeo").
  3. "Mode": `flow-radio-group[role=radiogroup][aria-label=Mode]` com `label.radio-option` "Padrão" (marcado) e "Deep
     thinking".
- Popup do `/`: `div[role=listbox].direct-command-options[aria-label=Comandos]` com `button[role=option]
  .direct-command-option`, cada um com `.direct-command-option-command` e `.direct-command-option-hint`: `/image`
  "Generate an image directly" (ativo), `/video` "Generate a video directly", `/animate` "Animate from start & end
  frames". A sonda da etapa 1 lê o texto colado ("/imageGenerate an image directly"), porque os dois `span` não têm
  espaço entre si.
- A grade de mídia continua: os artefatos da falha de 2026-12-16T23:05Z têm 14 `flow-image-tile` com
  `img[data-media-id]` e `.footer-title`, então o coletor de blocos atual serve. Os títulos são gerados pelo Flow, não
  o prompt.
- Nunca visto: o sub-painel "Padrões de imagem", como o editor mostra o `/image` escolhido e o que acontece depois do
  envio (pedido de confirmação, conversa).

## Decisão (lead, 2026-12-16)

- No modo agente, gerar só pelo `/image`, com o prompt digitado literal.
- "Confirmar antes de gerar" e "Mode" são preferências da conta: só lidos e informados.
- Nunca clicar numa confirmação que o agente pedir: ela mostra que o agente, e não o comando direto, cuida do pedido, e
  o prompt pode ter sido reescrito.
- Markup desconhecido é lido ao vivo; o que não confere falha **antes do envio** (sem crédito gasto, sem reenvio).

## Aceite

1. **`check_ui` lê o sub-painel.** Com `agent_settings` visível, depois do diálogo (etapa 1): um clique na
   `button.image-defaults-row` (navegação); título, controles (tag, role, nome ≤ 80, estados ARIA, disabled) e grupos
   de escolha; até 6 abridores `aria-haspopup`, um por vez, lidos e fechados com Escape; sai com Escape (ou com o
   voltar do painel) e fecha o diálogo; nada é escolhido. Saída `agent.image_defaults` (null sem a linha) e
   `image_defaults.html` na pasta da checagem (mesmo teto de 200 KB). No modo agente, `options` sai do sub-painel
   quando dá para mapear; senão `null` e `warn`.
2. **Geração no modo agente** (`agent_settings` visível e gatilho antigo ausente ou escondido; com o gatilho visível
   vale o caminho antigo): preparo de sempre; "Padrões de imagem" com modelo, proporção e quantidade (resolução e
   raciocínio só se o painel tiver) e legenda conferida; `/image` por clique; prompt literal conferido com os chips;
   envio; sem bloco e com pedido de confirmação na conversa, `no_image` sem clicar; transcrição e objeto `agent`.
3. **Inalterado e aditivo:** o fixture antigo e os testes antigos verdes; sem dependência nova; schemas só por adição;
   prefixos antigos iguais e o novo documentado.

## Decisões de implementação

- **D1. Código em `src/flow/agent/`** (`src/flow/` já tinha 7 arquivos; `generate.rs` 733 e `selectors.rs` 787
  linhas): `mod.rs` (modo agente, diálogo, legenda), `defaults.rs` (puro: classificação dos grupos, escolha,
  legenda, `options`), `panel.rs` (sub-painel no navegador), `command.rs` (`/image` e prompt), `conversation.rs`
  (confirmação, mensagens, transcrição). `generate.rs` só escolhe o caminho e chama os passos; `selectors/agent.rs`
  expõe os scripts do diálogo, perde a dica da etapa 1 e chama a leitura do sub-painel.
- **D2. Modo agente** = `agent_settings` achado e `settings` não achado (o `settings` já exige elemento visível, então
  o gatilho `hidden` conta como ausente). Decidido antes do passo `settings`.
- **D3. Dimensão de um grupo pelas entradas**, porque o markup do sub-painel é desconhecido: algum "Nano Banana" =
  modelo; todas `N:M` = proporção; todas `1k/2k/4k` = resolução; todas Baixo/Médio/Alto (ou Low/Medium/High) =
  raciocínio; todas números (`x2`, `2`, `2 saídas`) = quantidade. Grupo sem dimensão nunca é clicado, então os
  toggles de confirmação e o Mode ficam de fora mesmo se aparecerem no painel. Os grupos são os `[role=radiogroup]`
  visíveis do diálogo e os menus dos abridores (até 6).
- **D4. Ordem e clique só quando difere:** modelo primeiro (o modelo pode mudar os grupos, como no painel antigo, e
  então o painel é relido), depois proporção, resolução, raciocínio e quantidade. Rádio: confere `aria-checked`.
  Menu: reabre e confere a entrada marcada quando as entradas têm estado; a legenda cobre o resto.
- **D5. Explícito × padrão.** `FlowOptions` ganha `resolution_explicit` e `reasoning_explicit`. Pedido explícito sem
  o grupo no painel: `element_not_found`, ``elemento `resolution` não encontrado no Flow (Padrões de imagem não tem
  resolução; oferece: modelo, proporção, quantidade)``, com o mesmo kind e prefixo que o caminho antigo dá quando o
  controle não existe (`not_found` do `selectors.rs`). Padrão sem grupo: pulado e `null` no resultado
  (`resolution`/`reasoning`). Entrada pedida fora do grupo: ``elemento `model_item`|`aspect_item`|… não encontrado no
  Flow (… não está em Padrões de imagem; oferece: …)``. Clique que não pegou: `internal`, `o Flow não aceitou …`
  (o prefixo do `not_applied` antigo).
- **D6. Legenda.** Depois de sair do sub-painel lê a `.defaults-row-caption` (se o Escape fechou o diálogo todo,
  reabre para ler), fecha o diálogo e exige, separando por vírgula, o rótulo do modelo, a proporção e a quantidade.
  Divergência: `internal`, `o Flow não aceitou os padrões de imagem: a legenda mostra …; nada foi enviado`.
- **D7. `/image`.** O `/` é tecla (como na sonda); o clique vai no `button[role=option]` do listbox cujo
  `.direct-command-option-command` é exatamente `/image` (css, sem fallback ARIA). Confirma com o listbox fechado e
  `/image` num elemento do cartão cujo texto inteiro é `/image` (chip) ou no começo do texto do editor. Falhas:
  ``elemento `image_command` não encontrado no Flow (…); nada foi enviado``; Escape e editor limpo antes de devolver.
- **D8. Prompt.** Mesmo caminho do antigo (clique no editor e `Input.insertText`), com `End` antes para o cursor ir
  depois do chip. Confere o texto inteiro com espaços normalizados (o texto do chip pode vir colado ao do prompt no
  `innerText`) e o número de chips de referência. Falhas com os kinds existentes (`composer_stuck`,
  `attach_failed`).
- **D9. Depois do envio.** O `wait_flow` de sempre; no modo agente, sem nenhum bloco (pendente ou pronto) depois de
  3 s, cada volta lê a conversa: um botão visível "Gerar", "Generate", "Confirmar", "Confirm" ou "Continuar" dentro
  de `flow-agent-conversation` ou `[role=log]` (não no compositor) dá `no_image` com o prefixo novo, sem clique.
- **D10. Transcrição.** Toda chamada do modo agente que passou do prompt digitado (`sent_agent`) lê a conversa com
  orçamento próprio de 5 s, fora do prazo da geração, e grava `agent_transcript.txt` em
  `artifacts/<call_id>/` (`artifacts::save_call_text`: pasta 0700, arquivo 0600, ≤ 200 KB em fronteira UTF-8,
  retenção de 50). O `dom.html` não tem redação além do corte; a transcrição tira as URLs `http(s)://` (o texto da
  conversa pode citar o projeto). No erro, a pasta da transcrição vira o `artifacts_dir` quando a falha não gerou
  outra (a captura de erro grava na mesma pasta). `agent.messages`: até 10, `{role, text ≤ 500}`, papel por
  `data-message-author-role` ou classe (`user`, `agent`), senão `null`.
- **D11. `check_ui`.** O `probe_agent` devolve também o `options` mapeado; o `inspect_flow` usa esse `options` só
  quando o gatilho antigo falta. `agent.image_defaults` = `{title, caption, controls, groups: [{label, kind:
  "radiogroup"|"menu", dimension, entries: [{text, checked, disabled}]}], left}`. `options` no modo agente =
  `{model, models, aspect_ratio, aspect_ratios, counts, resolutions, reasoning_levels, groups, credits: null,
  trigger: <legenda>}` (precisa dos grupos de modelo, proporção e quantidade; senão `null` e `warn`).
- **D12. Fixture `agent=1`.** Diálogo e popup copiam a estrutura real (atributos enxutos). Inventados e marcados no
  HTML: o sub-painel (`section.image-defaults-panel` com voltar, menus "Modelo" e "Proporção" e rádios "Saídas", sem
  resolução nem raciocínio; Escape volta ao diálogo), o chip `span.direct-command-chip` no começo do editor, a
  conversa e a resposta do agente. Clique proibido (toggles, Mode, "Gerar" da conversa) grava `window.__clicked` e
  `forbidden` no `/__input`; escolha grava `choice`. `agent_confirm=1`: depois do envio o agente pede confirmação e
  não gera. `agent_cmds=noimage`: o popup sem `/image`. O envio manda `command` no `/__sent`.
- **D13. Teste removido:** `generation_on_the_agent_composer_fails_at_settings_with_a_hint` (etapa 1) cobria a dica
  "a ponte ainda não gera nesse modo"; o contrato mudou (agora gera), e os testes novos em `tests/flow/agent/`
  cobrem o caminho. O teste da sonda `/` passou a esperar o texto real do popup (`/imageGenerate an image directly`)
  em vez do inventado da etapa 1; o comportamento da sonda não mudou.

## Erros (kinds existentes; um prefixo novo)

| Situação | `error_kind` | Prefixo |
| --- | --- | --- |
| Agente pediu confirmação | `no_image` | **`o agente do Flow pediu confirmação antes de gerar; o bridge não confirma`** (novo) |
| Painel sem a dimensão pedida explicitamente | `element_not_found` | ``elemento `resolution`|`reasoning` não encontrado no Flow`` |
| Entrada pedida ausente do grupo | `element_not_found` | ``elemento `model_item`|`aspect_item`|`count` não encontrado no Flow`` |
| Linha, sub-painel ou diálogo ausente | `element_not_found` | ``elemento `image_defaults`|`image_defaults_panel`|`agent_settings_dialog` não encontrado no Flow`` |
| `/image` ausente ou não aplicado | `element_not_found` | ``elemento `image_command` não encontrado no Flow`` |
| Clique ou legenda não conferem | `internal` | `o Flow não aceitou …` |
| Prompt ou chips não conferem | `composer_stuck` / `attach_failed` | os de sempre |

## TDD

Comando (Xvfb `:94`):

```bash
DISPLAY=:94 cargo test --locked --test flow -- --ignored --skip live_ --test-threads=1 agent:: check_ui_on_the_agent check_ui_reads_the_image_defaults probe_commands_reads
```

| Teste | Fixture | Cobre |
| --- | --- | --- |
| `status::check_ui_reads_the_image_defaults_sub_panel_without_choosing` | `mode=ok&agent=1` | aceite 1: sub-painel lido, 4 grupos, `options` mapeado, 4 cliques (botão, linha, 2 abridores), 4 Escapes, nenhum `choice`/`forbidden`, `image_defaults.html` |
| `status::check_ui_on_the_agent_composer_reads_the_agent_dialog_without_choosing` | `mode=ok&agent=1` | etapa 1 com o diálogo real: headings, toggles lidos, nenhum menu, nenhum clique proibido |
| `status::probe_commands_reads_the_slash_popup_and_leaves_the_editor_empty` | `mode=ok&agent=1` | popup real, 5 Escapes |
| `agent::agent_mode_generates_through_the_image_command_with_the_prompt_literal` | `mode=ok&agent=1` | 2.1–2.7: NB 2.1, 9:16, 3 saídas, 1 referência; `command: "/image"`; prompt literal; 3 blocos; `resolution`/`reasoning` null; `agent` com transcrição 0600 e 2 mensagens; nada proibido; nunca Enter |
| `agent::an_explicit_resolution_the_image_defaults_lack_fails_before_send` | `mode=ok&agent=1` | 2.2: `resolution: "2k"` → `element_not_found`, prefixo e oferta; nada enviado |
| `agent::an_agent_that_asks_to_confirm_is_no_image_and_never_confirmed` | `…&agent_confirm=1` | 2.6/2.7: `no_image`, prefixo novo, um envio, nenhum clique no "Gerar", transcrição salva |
| `agent::a_missing_image_command_fails_before_send` | `…&agent_cmds=noimage` | 2.3: `image_command`, nada enviado, nenhum outro comando |
| `agent::the_legacy_composer_keeps_the_settings_path` | `mode=ok` | 3: sem `command`, `agent` null, resolução e raciocínio como antes |

Unit: `src/flow/agent/{defaults,panel,command,conversation}.rs`, `artifacts::save_call_text`, o resultado com
`agent` no schema (`src/mcp/flow.rs`) e os campos `*_explicit` em `options.rs`.

**Vermelho** (código de `b03e579`, fixture e testes novos), `exit=101`:

```
agent::a_missing_image_command_fails_before_send ... FAILED
  elemento `settings` não encontrado no Flow (estratégias tentadas: css, aria); o Flow abriu o compositor do agente (redesenho de 2026-12-16) e a ponte ainda não gera nesse modo: …
agent::agent_mode_generates_through_the_image_command_with_the_prompt_literal ... FAILED   (mesma mensagem)
agent::an_agent_that_asks_to_confirm_is_no_image_and_never_confirmed ... FAILED
  left: "element_not_found"  right: "no_image"
agent::an_explicit_resolution_the_image_defaults_lack_fails_before_send ... FAILED   (mesma mensagem de `settings`)
status::check_ui_reads_the_image_defaults_sub_panel_without_choosing ... FAILED
  left: Null  right: "Padrões de imagem"
status::probe_commands_reads_the_slash_popup_and_leaves_the_editor_empty ... FAILED
  (expectativa do teste com espaço entre comando e dica; corrigida para o texto real que a sonda lê)
agent::the_legacy_composer_keeps_the_settings_path ... ok
status::check_ui_on_the_agent_composer_reads_the_agent_dialog_without_choosing ... ok
test result: FAILED. 2 passed; 6 failed; 0 ignored; 0 measured; 57 filtered out
```

**Verde** (com a mudança):

- filtro acima: `8 passed; 0 failed`;
- suíte inteira do Flow com Chrome (`--test flow -- --include-ignored --skip live_ --test-threads=1`):
  `65 passed; 0 failed` (`exit=0`, 705 s);
- contrato com Chrome (`--test contract -- --include-ignored --skip live_ --test-threads=1`): `44 passed; 0 failed`
  (`exit=0`, 333 s);
- `cargo test --locked` (unit e testes sem Chrome): unit `232 passed`, todos os binários `exit=0`;
- `cargo fmt --all --check` limpo; `cargo clippy --locked --all-targets` (padrão, `--all-features`,
  `--no-default-features`) `-- -D warnings` limpo;
- cobertura: `scripts/gate.sh coverage` (só esse estágio), `exit=0`; números na seção seguinte.

## Cobertura

`scripts/gate.sh coverage` (só esse estágio, Xvfb `:94`), `exit=0`: todos os arquivos de `src/` ≥ 80%. Arquivos
tocados: `flow/agent/mod.rs` 93,63%, `agent/defaults.rs` 100%, `agent/panel.rs` 91,63%, `agent/command.rs` 86,96%,
`agent/conversation.rs` 94,29%, `flow/generate.rs` 90,79%, `flow/settings.rs` 95,47%, `flow/options.rs` 100%,
`flow/selectors.rs` 95,48%, `flow/selectors/agent.rs` 87,36%, `flow/mod.rs` 97,92%, `mcp/flow.rs` 97,90%,
`telemetry/artifacts.rs` 92,34%. A primeira rodada deu `agent/mod.rs` 64% (só os ramos de erro sem teste); os erros
viraram `Stop::error` e `caption_mismatch`, com teste unitário. Rodado com o `TMPDIR` da sessão: com o `/tmp` direto,
`chatgpt::options::tests::reference_images_reject_every_bad_input` (fora desta mudança) falha, porque
`/tmp/.tmpX/../small.png` continua sob `/tmp`.

## Arquivos

`src/flow/agent/{mod,defaults,panel,command,conversation}.rs` (novos), `src/flow/mod.rs`, `src/flow/generate.rs`,
`src/flow/settings.rs`, `src/flow/options.rs`, `src/flow/selectors.rs` (`pub(super) mod agent`),
`src/flow/selectors/agent.rs`, `src/mcp/flow.rs`, `src/telemetry/artifacts.rs`, `tests/fixtures/fake-flow.html`,
`tests/flow/agent/mod.rs` (novo), `tests/flow/main.rs`, `tests/flow/status.rs`, `docs/flow-element-map.md`,
`docs/testing.md`, `docs/README.md`, `docs/product/prd.md`, `README.md`, `CHANGELOG.md`.

## Riscos para a página real (o que a primeira chamada testa, nesta ordem)

1. **O sub-painel.** A linha `button.image-defaults-row` abre um painel dentro do mesmo `role=dialog` (se abrir outro
   diálogo, o `dialog_prelude` acha o mais novo; se navegar para fora do diálogo, falha `image_defaults_panel`).
2. **Os grupos.** Modelo, proporção e quantidade aparecem como `[role=radiogroup]` ou como menu de um
   `[aria-haspopup]`, com textos que a classificação reconhece (D3). Um seletor tipo `mat-select`/`role=combobox` sem
   `aria-haspopup`, ou rótulos como "Duas saídas", fazem o grupo faltar: `element_not_found` antes do envio, com a
   oferta listada para ajustar.
3. **A saída do sub-painel** com Escape (ou o voltar) sem fechar o diálogo, e a legenda no formato visto ("🍌 Nano
   Banana 3, 16:9, 2 saídas").
4. **O `/image` escolhido:** o listbox fecha e o `/image` vira chip ou texto inicial. Se o Flow mostrar o comando de
   outro jeito (por exemplo só um placeholder mudado), falha `image_command` antes do envio.
5. **O prompt depois do chip:** `End` + `insertText` caem depois do comando, e o texto lido confere.
6. **Depois do envio:** com "Confirmar antes de gerar" = "Sempre" na conta, o agente pode pedir confirmação mesmo no
   `/image`; aí a chamada sai `no_image` (o lead decide se troca a preferência na mão). Se o pedido não usar os textos
   da lista ou não ficar em `flow-agent-conversation`/`[role=log]`, a chamada espera o prazo e sai `timeout`/`no_image`
   pelo caminho de sempre, ainda sem confirmar.
7. **A transcrição:** a conversa real pode não estar em `flow-agent-conversation`/`[role=log]`; aí
   `agent.transcript` sai `null` e `messages` vazio, sem afetar a geração.
8. Pendência herdada: o `elements.json` dos artefatos do Flow segue com seletores do GPT.

## Etapa 2b: ver e conferir como o Flow mostra o `/image` escolhido (2026-12-17)

### Evidência (em palavras; sem URL, ID de projeto ou conta)

- **Primeira chamada real com a etapa 2** (2026-12-17T03:13Z): falhou antes do envio em 29 s, `element_not_found`,
  ``elemento `image_command` não encontrado no Flow (o comando /image não ficou no compositor); nada foi enviado``.
  Passos: `settings` 10,2 s OK (o "Padrões de imagem" real ficou em Nano Banana 3, 3:4, x2, 2k, Alto, e a legenda
  conferiu), `attach` 12,6 s OK, `command` 5,7 s falhou, `send: null`. O `/` abriu a lista com `/image`, o clique foi
  dado e em 4 s o `took` nunca ficou verdadeiro.
- **A evidência se perdeu:** a falha apertava Escape e limpava o compositor antes de `artifacts::capture`; o
  `dom.html` mostra o editor vazio.
- **Compositor real** (lido nesse `dom.html` só para conferir seletores): o editor fica em
  `flow-creative-agent-prompt-box > … > flow-base-prompt-box > … > div.prompt-top-row > flow-rich-text-editor.prompt-input`,
  com `span.prosemirror-placeholder`, `div.prosemirror-editor > div.ProseMirror[role=textbox]` e um espelho oculto
  `div[hidden] > span > span.leading-items`, vazio (provável casa de chips, não confirmado). `div.bottom-controls`
  tem `flow-add-menu`, o gatilho antigo escondido, `flow-agent-settings-popover` e
  `button[aria-label="Iniciar geração"]`, desabilitado com o editor vazio.
- **"Padrões de imagem" real** (`check_ui`, 2026-12-17T03:12Z, `image_defaults.html`, sem URL): um `mat-dialog`
  separado, `flow-settings-dialog`, título "Configurações" (`h2.settings-title`), `button[aria-label=Fechar]`, abas
  Geral, Agente (selecionada), Memória e Avatar, `section[role=tabpanel]` com `button[aria-label=Voltar]` e
  `h3.defaults-title`; `flow-radio-group[role=radiogroup][aria-label=Modelo]` com 4 `label.radio-option` (Pro com
  "Disponível até 22 de dez.", 2 Lite, 2.1 e 3, selecionado); `button[aria-label="Proporção: 16:9"]` com menu de 14
  `menuitemradio`; `flow-toggles` "Número de respostas" (x1–x4), "Resolução" (1k, 2k) e "Nível de raciocínio"
  (Baixo, Médio, Alto). A etapa 2 já mapeava esse painel certo.

### Decisão (lead, 2026-12-17; o dono delegou)

Buscar a evidência que falta sem gerar e aceitar a forma real do comando; nada envia sem a conferência passar. Clicar
o `/image` é conteúdo do compositor e é reversível: vale numa sonda opt-in que limpa depois. "Confirmar antes de
gerar", "Mode" e qualquer confirmação do agente seguem intocados.

### Implementação

- **Evidência antes da limpeza** (`src/flow/agent/composer.rs`, `with_evidence`): quando `choose_image_command` ou
  `type_agent_prompt` falham, antes de qualquer Escape ou apagar, o `outerHTML` do
  `flow-creative-agent-prompt-box` (senão `flow-base-prompt-box`) vai para `composer.html` na pasta de artefatos da
  chamada (URLs removidas, 0600, ≤ 200 KB pelo `save_call_text`), e o detalhe entre parênteses ganha
  `estado: lista aberta sim|não; editor "…"; leading-items "…"; fora do editor: …` (texto do editor ≤ 80, até 10
  elementos visíveis da caixa fora do editor com tag, classe, texto e aria-label ≤ 40 cada). Kind e prefixo iguais;
  a pasta é a mesma do `capture` (que segue rodando depois).
- **Uma detecção** (`composer.rs`, `Commands::took`): `took` = listbox fechado E (chip OU lead OU new_item). `new_item`
  = elemento visível dentro da caixa, fora do editor e de qualquer listbox/menu/diálogo/overlay, que não estava no
  retrato de assinaturas (tag, classe, texto próprio, aria-label) tirado logo antes do clique, e cujo texto próprio,
  aria-label ou ligadura de `mat-icon` é `/image` ou a palavra "image"/"imagem" (sem diferenciar maiúsculas). Os
  scripts só leem: nada é escrito no DOM do Flow. A geração usa essa regra; se der falso, falha antes do envio com a
  evidência acima.
- **Sonda** (`src/flow/agent/probe.rs`): entrada nova `probe_image_command` do `nanobanana_status`, só com
  `check_ui: true` e `probe_commands: true` (senão
  `nanobanana_status probe_image_command (validation): probe_image_command só vale com check_ui: true e probe_commands: true`).
  Depois da leitura do `/`, um clique no `/image` (o finder da geração), leituras em 0,3, 1,5 e 4 s, `image_command.html`
  com a caixa na última leitura, depois Escape, o apagar de sempre e, se ainda houver chip ou pill, o próprio botão de
  remover (senão um Backspace no editor vazio); confere editor vazio, comando ausente e envio desabilitado. Saída
  `agent.image_command` = `{clicked, states: [{at_ms, box, open, took, chip, lead, new_item, editor_text,
  editor_html (≤ 2 KB), leading, placeholder, outside, send_disabled, images}], took, cleared}`; sem `/image` no popup,
  `clicked: false`. `cleared: false` fecha o navegador quente, como o diálogo que não fecha.
- **Fixture:** o sub-painel inventado saiu; o "Configurações" copia o real (marcado REAL 2026-12-17T03:12Z). São
  inventados: o popover do agente seguir aberto atrás dele, "Voltar"/"Fechar" voltarem ao popover, todos os grupos em
  todo modelo e a forma do comando escolhido: `cmd=lead` (padrão, o chip de antes), `cmd=pill` (`span.leading-items`
  novo fora do ProseMirror com `mat-icon` "image", "Imagem" e botão "Remover"), `cmd=none` (o `/` some e nada aparece),
  `cmd=open` (a lista fica). O editor ganhou o placeholder e o espelho oculto `.leading-items` reais.

### Contratos de teste alterados (antigo → novo, pela evidência real acima)

- `check_ui_reads_the_image_defaults_sub_panel_without_choosing`: título "Padrões de imagem" → "Configurações" (o
  primeiro heading do diálogo real); modelo `menu` → `radiogroup`; quantidades "1".."4" → "x1".."x4"; `resolutions` e
  `reasoning_levels` `null` → `["1k","2k"]` e `["Baixo","Médio","Alto"]`; cliques 4 → 3 e Escapes 4 → 3 (um menu só).
- `probe_commands_reads_the_slash_popup_and_leaves_the_editor_empty`: Escapes 5 → 4 (um menu só).
- `agent_mode_generates_…`: `reasoning` `null` → `"high"` (o painel real tem "Nível de raciocínio"); escolha "3" →
  "x3".
- `an_explicit_resolution_the_image_defaults_lack_fails_before_send` → `an_explicit_resolution_is_set_in_the_real_image_defaults`:
  o painel real oferece 1k/2k, então `resolution: "1k"` é aplicada e enviada; a mensagem "não oferecido" segue no
  teste unitário `panel::errors_name_the_dimension_and_what_is_offered`.

### TDD

- **Vermelho** (código da `main` `0b031ea` exportado por `git archive` em `/tmp/bridge-agent2b/base`, com o fixture e
  os testes novos): `--test flow -- --ignored agent:: check_ui probe_`: 10 ok, 5 falhas.
  `a_pill_outside_the_editor_counts_as_the_chosen_command` e `cmd=none` falham com
  ``elemento `image_command` não encontrado no Flow (o comando /image não ficou no compositor); nada foi enviado``
  (sem estado nem `composer.html`); a sonda: `lead: null` em `image_command.took`; os dois testes antigos de agente
  falham pela evidência real (`reasoning` "high" e 2k aplicado).
- **Verde:** os mesmos 15 passam com a mudança. `scripts/gate.sh coverage` (Xvfb `:94`, `--include-ignored --skip
  live_`), `exit=0`: unit 236, contrato 44, `flow` 69 (com os 4 novos), demais suítes verdes; todos os arquivos de
  `src/` ≥ 80%. Tocados: `agent/command.rs` 86,57%, `agent/composer.rs` 98,65%, `agent/probe.rs` 89,36%,
  `agent/mod.rs` 93,63%, `agent/panel.rs` 90,43%, `flow/generate.rs` 90,86%, `flow/settings.rs` 95,47%,
  `flow/mod.rs` 97,92%, `flow/selectors/agent.rs` 88,74%, `mcp/flow.rs` 97,94%. `cargo fmt --check` e os dois
  `cargo clippy … -D warnings` (todas as features, sem default) limpos.

### Riscos (o que a sonda real testa, nesta ordem)

1. O comando aparece como elemento novo na caixa, fora do editor, com texto, aria-label ou ícone "image"/"imagem"; se
   aparecer só como mudança de placeholder ou de atributo de um elemento que já existia, `took` sai falso (a sonda
   mostra o estado para ajustar).
2. O chip/pill tem botão próprio de remover reconhecível (remover/apagar/fechar/close); senão vale o Backspace no
   editor vazio, que pode não removê-lo: aí `cleared: false` e o navegador fecha.
3. Escape fecha a lista sem desfazer o comando; o apagar de sempre não apaga anexos.

## Etapa 2c: o `/image` tem as próprias configurações (2026-12-17)

### Evidência (em palavras; sem URL, ID de projeto ou conta)

- **Sonda real** (`probe_image_command`, 2026-12-17T04:47Z, nada enviado; `image_command.html` sem URL, lido): depois
  do clique no `/image` o listbox fecha e `div.bottom-controls` passa a ter, depois do `flow-add-menu`,
  `flow-direct-command-chip > div.direct-command-chip` com `mat-icon.direct-command-chip-icon` "image",
  `span.direct-command-chip-label` "Imagem" e `button[aria-label="Remover comando"]` (ícone `close`), fora do
  ProseMirror. O placeholder e o aria-label do editor viram "Descreva a imagem". Em `div.submit-controls` aparece,
  visível, o gatilho antigo `button.settings-trigger-button[aria-label="Gatilho de configurações"]`, cujo
  `span.mdc-button__label` (`span.direct-settings-summary`) lê "🍌 Nano Banana 3 crop_landscape x1"; antes do clique
  ele estava escondido e `ui.settings` saía `missing`. "Iniciar geração" fica desabilitado com o editor vazio. A
  detecção da 2b deu `took: true` por `new_item` em 0,3, 1,5 e 4 s, e `cleared: true`. No mesmo momento a legenda de
  "Padrões de imagem" lia "🍌 Nano Banana 3, 3:4, 2 saídas". O `flow-agent-settings-popover` não aparece nessa
  leitura da caixa.
- **Primeira geração pelo `/image`** (2026-12-17T04:47:38–04:49:21Z, `ok`, 103 s): `settings` 4,5 s ("Padrões de
  imagem" em Nano Banana 3, 3:4, x2, 2k, Alto; legenda conferida), `command` 1,2 s, `type` 0,7 s, `send` 1,2 s, `wait`
  78,8 s. WARN "Flow returned fewer images than asked" `{"got":1,"want":2}`; a única imagem tem 1493×640 (21:9, ~1k)
  em vez de 3:4 2k: bate com o gatilho direto (paisagem, x1), não com "Padrões de imagem". Sem pasta de artefatos e
  sem `agent_transcript.txt`: `save_call_text` pula texto vazio e o comando direto não deixou conversa (por desenho,
  sem mudança).

### Decisão (lead, 2026-12-17; o dono delegou: "Continuar e decida voce oque e melhor")

Hipótese: o `/image` tira modelo, proporção, quantidade, resolução e raciocínio do próprio gatilho (o popover antigo
reexibido ao lado do chip) e ignora "Padrões de imagem". No modo agente a geração ajusta as opções por esse gatilho,
depois que o chip pegou e antes de digitar, e confere antes do envio. A geração para de escrever "Padrões de imagem":
não vale para o `/image`, custa 4–10 s por chamada, pode barrar uma chamada por uma opção que o popover direto oferece
e grava preferência de conta sem efeito. O `check_ui` segue lendo o painel. "Confirmar antes de gerar", "Mode" e as
confirmações do agente seguem intocados. Nada envia sem todas as conferências passarem.

### Implementação

- **Ordem no modo agente** (`src/flow/generate.rs` `flow_steps` → `src/flow/agent/mod.rs` `direct_settings`):
  anexos → `agent_mode()` (decidido antes do clique; depois o gatilho fica visível) → modo lido do rótulo do botão,
  sem clique → `command` (`/image`, mesma detecção; devolve o retrato da caixa de antes do clique) → `settings`: espera
  o gatilho ao lado do chip (até 4 s), `apply_settings(options, true)` (o caminho antigo e suas conferências de
  modelo, proporção, resolução, raciocínio e quantidade) e de novo `took` com o mesmo retrato (o chip continua) →
  `baseline` → `type` → `send` → `wait` → `download`. O caminho antigo (gatilho visível, sem agente) chama
  `apply_settings(options, false)` e não muda.
- **Rádio Imagem/Vídeo** (`src/flow/settings.rs`): com `direct`, o popover é aberto e o Modo só é garantido se
  existir; se faltar é pulado (o chip conferido já fixa o modo imagem). Os demais grupos ausentes ou recusados falham
  antes do envio com os kinds e prefixos de sempre.
- **Gatilho que não aparece:** `element_not_found`,
  ``elemento `settings` não encontrado no Flow (o gatilho de configurações não apareceu ao lado do /image; estado: …); nada foi enviado``,
  com `composer.html` (a evidência da 2b, lida antes de qualquer limpeza). Chip que some depois das configurações:
  ``elemento `image_command` não encontrado no Flow (o comando /image saiu do compositor ao ajustar as configurações; estado: …); nada foi enviado``.
- **Sonda** (`src/flow/agent/probe.rs`): com o chip pegou e antes da limpeza, lê a legenda do gatilho, abre o
  popover (um clique de navegação), lê com a leitura antiga do `check_ui` (`read_settings`: entradas dos menus de
  modelo e proporção, grupos e entradas), nada escolhido, salva `direct_settings.html` (o `.cdk-overlay-pane` do
  popover, URLs removidas, 0600, no orçamento comum do `save_check`) e fecha pelo caminho antigo, conferindo.
  `agent.image_command.settings` = `{caption, opened, options, closed}` (sem gatilho: `caption: null, opened: false,
  options: null, closed: true`; sem `took`: `null`). `agent.image_command.trigger_hidden_after` diz se o gatilho sumiu
  depois que o chip saiu (relato, não falha). `closed: false` fecha o navegador quente, como `cleared: false`.
- **Resultado honesto** (`FlowOptions::delivery_warnings`, `src/flow/options.rs`): depois do download compara a
  quantidade e a proporção em pixels de cada imagem (medida pelo `dimensions` que o repo já tem: IHDR do PNG, SOFn do
  JPEG, VP8X/VP8/VP8L do WebP; imagem sem medida é pulada) com o pedido (±3%). Diferença: `warnings` (pt-BR) no
  resultado e na linha do `calls.jsonl`, e WARN no log (substitui o "Flow returned fewer images than asked"). As
  imagens nunca são descartadas (ADR 0007). Vale nos dois compositores.
- **Removido** (sem uso depois da mudança): `apply_image_defaults`, `set_image_defaults`, `choose_entry`, os finders
  de entrada/rádio/menu do sub-painel, `Applied`, os erros `lacking`/`missing_entry`/`not_accepted`/`caption_mismatch`
  e as paradas do diálogo, `defaults::{wanted, explicit, matches, caption_holds}`, `Dim::{ORDER, name, item, word}`,
  `Panel::confirm`, `FlowOptions::{resolution_explicit, reasoning_explicit}` e `AgentReport::{resolution,
  reasoning}`. O `check_ui` segue com `probe_image_defaults`, `options_of` e a classificação.
- **Fixture:** `cmd=chip` (padrão, REAL 2026-12-17T04:47Z) substitui o `cmd=pill` inventado; `lead`, `none` e `open`
  ficam como casos negativos inventados. Com o chip, `div.submit-controls` mostra o gatilho com a legenda
  "🍌 Nano Banana 3 crop_landscape x1" (o popover direto começa em 21:9, x1, 1k, como a primeira leitura) e abre o
  popover antigo do fixture, marcado como HIPÓTESE até a sonda confirmar. "Padrões de imagem" virou estado próprio
  (`defaults`), sem efeito no envio. As imagens falsas seguem as configurações do envio (quantidade e proporção: o id
  leva `-r<w>x<h>` e o servidor de teste mede por ele). Flags: `direct_trigger=hidden`, `direct_mode=none`,
  `deliver=wrong` (1 imagem 21:9).

### D14. Contrato alterado (antigo → novo, pela evidência acima)

| Antes (etapas 2/2b) | Agora (2c) |
| --- | --- |
| Geração abre o diálogo do agente e escreve "Padrões de imagem" antes do `/image` | Escolhe o `/image` e ajusta o gatilho que o chip mostra; nenhum clique no botão do agente |
| `agent.mode` lido no diálogo aberto; `agent.confirm` "Sempre"/"Nunca" | `agent.mode` do rótulo do botão, sem clique; `agent.confirm` `null` |
| `resolution`/`reasoning` do resultado = o que o painel aplicou (`null` se faltava) | = o pedido, como no compositor antigo |
| Explícito que o painel não tem falha; padrão pulado | Os erros do popover antigo (`not_applied`, finders) |
| Sem conferência do que veio | `warnings` quando quantidade ou proporção diferem (±3%) |
| `agent.image_command` = `{clicked, states, took, cleared}` | mais `settings` e `trigger_hidden_after` |

Testes alterados, com o motivo:

- `agent_mode_generates_…`: `agent.confirm` "Sempre" → `null` (a geração não abre mais o diálogo).
- `an_explicit_resolution_is_set_in_the_real_image_defaults` → `an_explicit_resolution_is_set_in_the_direct_settings`:
  pede 2k (o popover direto do fixture começa em 1k, como a imagem real ~1k), então o 2k precisa ser clicado nele.
- `a_pill_outside_the_editor_counts_as_the_chosen_command` → `the_real_chip_outside_the_editor_counts_as_the_chosen_command`
  (`cmd=chip`); na sonda por forma, `pill` → `chip`, placeholder "Descreva a imagem" no chip, `leading` vazio (o espelho
  oculto segue vazio no real) e `settings` lido só com o chip (`lead` pegou sem gatilho: `opened: false`).
- Unitários: `mcp::flow` `agent_mode_reports_what_the_image_defaults_set` → `agent_mode_reports_the_direct_settings_and_the_warnings`
  (`resolution`/`reasoning` = pedido; `warnings` no schema); os de `panel`/`defaults`/`agent::mod` que cobriam o código
  removido saíram; ficaram os de leitura.
- Novos (`tests/flow/agent/direct.rs`): chip com 3:4, x2, 2k, high ajusta o popover direto antes de digitar, nunca
  abre o diálogo e devolve 2 imagens 3:4 sem `warnings`; gatilho escondido falha antes do envio com a evidência;
  popover sem o Modo gera; entrega diferente dá `warnings` no resultado e no `calls.jsonl`; a sonda devolve
  `settings` sem escolher nada e com o popover fechado. Unitário novo: `options::deliveries_off_the_count_or_the_ratio_warn`.

### TDD

- **Vermelho** (código da `main` `15fdf47` com o fixture e os testes novos):
  `--test flow -- --ignored --skip live_ agent::`: 5 ok, 8 falhas. Ex.: o teste do chip recebeu
  `(Nano Banana 3, 21:9, x1)` em vez de `(Nano Banana 3, 3:4, x2)`; o de entrega diferente teve `warnings` `null`;
  o de gatilho escondido gerou (sem erro); a sonda teve `settings` `null`; o de resolução explícita enviou `1k`.
- **Verde:** `--test flow -- --ignored --skip live_ --test-threads=1`: 62 ok (depois de alinhar o aninhamento do chip
  do fixture ao `image_command.html` real, `agent::` e `status::` de novo: 19 ok); `cargo test --locked` (unit 233 e as
  suítes sem Chrome) ok; `cargo fmt --check` e os três `cargo clippy --all-targets … -D warnings` (padrão, todas as
  features, sem default) limpos. Cobertura (`cargo llvm-cov` com `--include-ignored --skip live_`, em duas rodadas
  por causa do limite de tempo da sessão: `--test flow` e o resto): todo arquivo de `src/` ≥ 80%; tocados:
  `agent/command.rs` 86,67%, `agent/conversation.rs` 93,94%, `agent/defaults.rs` 100%, `agent/mod.rs` 94,12%,
  `agent/panel.rs` 85,25%, `agent/probe.rs` 91,24%, `flow/generate.rs` 90,88%, `flow/options.rs` 99,43%,
  `flow/settings.rs` 95,70%, `flow/selectors/agent.rs` 88,85%, `mcp/flow.rs` 97,92%, `telemetry/calls.rs` 98,15%,
  `telemetry/trace.rs` 97,05%. Na rodada com cobertura, `generate::settings_are_applied_and_every_image_is_downloaded`
  falhou uma vez em `flow-work` com 1 sobra (caminho antigo, fora desta mudança) e passou 2 de 2 isolado: intermitente,
  registrado como risco.

### Riscos (o que a próxima sonda real testa, nesta ordem)

1. O gatilho ao lado do chip abre o popover antigo (`flow-toggles`, seletor de modelo, `aspect-ratio-menu-trigger`)
   num `.cdk-overlay-pane`: `settings.opened` e `options` com modelos, 14 proporções e os grupos.
2. O popover é o mesmo que o `/image` usa: a próxima geração real com 3:4 x2 volta 2 imagens 3:4 e sem `warnings`.
3. O popover direto tem ou não o rádio Imagem/Vídeo (sem ele a geração segue; com ele, Imagem fica garantido).
4. O gatilho fecha pelo próprio clique, como o antigo (`settings.closed: true`); se não, o navegador fecha.
5. O chip continua depois das configurações (`took` de novo) e o gatilho some quando o chip sai
   (`trigger_hidden_after`).
6. O rótulo `.agent-settings-label` está na tela antes do chip (o `mode` vem dele; a caixa com o chip não mostra o
   `flow-agent-settings-popover`).

## Etapa 2d: um bloco novo só conta no topo da grade e nunca quando é upload (2026-12-17)

### Evidência (em palavras; sem URL, ID de projeto ou conta)

- **Um `ok` falso.** Uma chamada real em 2026-12-17T06:54:23–06:55:02Z pediu 1 imagem 3:4, 2k, com 1 referência, no
  modo agente.
  - Passos: `attach` 11,7 s, `command` 0,8 s, `settings` 3,8 s (a etapa 2c funcionou), `baseline` 0 ms, `type` 0,4 s,
    `send` 1,0 s. Depois vieram **`wait` 2,0 s** (a geração real anterior levou 78,8 s) e `download` 18,4 s.
  - O log mostrou três WARN, em ordem:
    - a roda não trouxe o bloco à vista (`{what: tile}`);
    - "tile menu missing" (`download_size` não achado), então o fluxo buscou a imagem mostrada;
    - o aviso da 2c, "a imagem 1 tem 1664×936, fora da proporção pedida 3:4 (±3%)".
  - A imagem devolvida era o upload `v1_layout.png` da chamada V1 (2026-12-16, ~15:19Z): diferença média de 0,02/255
    contra o arquivo local.
  - A imagem real da chamada ficou no Flow. O bridge respondeu `ok`, `images: 1`.
- **Grade real** (`dom.html` de uma captura anterior, grade ociosa; lido só pelos seletores):
  - a grade renderiza 12 `flow-image-tile` (rolagem virtual), o mais novo primeiro;
  - os uploads têm o título do nome preparado pelo bridge em qualquer chamada (`ref-1-612077c6.png`,
    `ref-1-8a899146.png`…), e sua hotbar não tem `redo`;
  - os gerados têm título do Flow e `button.reuse-button` "Reutilizar comando" (`redo`);
  - o upload da V1 era o 12º bloco, na borda da janela virtual.
- **Causa** (confirmada no código):
  - `new_ids` contava qualquer id renderizado fora da linha de base que não tivesse um nome preparado *desta* chamada;
  - `settled_baseline` lê só a janela renderizada;
  - depois do envio a janela mudou e o upload antigo entrou no DOM abaixo dos blocos da linha de base;
  - `Tracker` encerrou a espera com ele como "novo".

### Decisão (lead, 2026-12-17; o dono delegou: "Continuar e decida voce oque e melhor")

Um bloco conta como geração nova só quando cumpre as três regras:

1. o id não está na linha de base;
2. não é upload:
   - o título não é um nome preparado desta chamada;
   - nem casa `^ref-\d+-[0-9a-f]{8}\.(png|jpe?g|webp)$` (sem caixa) de qualquer chamada;
   - nem tem uma hotbar sem `redo`, quando a hotbar aparece;
3. está no topo da grade:
   - na ordem do DOM, vem antes do primeiro id da linha de base ainda renderizado;
   - sem nenhum renderizado, a grade precisa estar no topo e o bloco entre os primeiros `count` + pendentes.

Blocos que falham 2 ou 3 são ignorados, sem erro, e a espera segue até o timeout ou a falha de sempre. Vale também no
compositor antigo. O download sem menu mantém o fallback. Uma imagem baixada idêntica, byte a byte, a uma referência
da chamada falha `internal` antes de salvar. É uma rede de segurança, nunca um sucesso.

### Implementação

- **`src/flow/grid/`** (novo; `src/flow/` segue com 7 arquivos de código): o código da grade saiu de
  `src/flow/generate.rs` (791 → 542 linhas) para três arquivos.
  - **`mod.rs`:** `GridState`, o script de leitura, `GRID_SCROLL`, `SCROLL_TOP`, `grid_state`, `settled_baseline` e
    `scroll_grid_top`.
  - **`fresh.rs`:** `new_ids(state, baseline, uploads, want)`, que aplica as três regras, e `staged_name`, o padrão
    sem regex (nenhuma dependência nova).
  - **`tracker.rs`:** `Tracker` e `Outcome`, sem mudança de lógica: pendentes, falhas e snackbar seguem iguais.
- **Script da grade:** para cada bloco pronto ganha `index` (posição entre todos os `flow-image-tile` no DOM, pendentes
  incluídos) e `redo` (`true`/`false`; `null` sem hotbar), e no estado `top` (nenhuma grade rolada). `redo` tem duas
  estratégias: css `.reuse-button` e `aria-label`/ícone.
- **Rede de segurança** (`generate.rs` `echoes_a_reference`): depois do download, antes de salvar, compara cada
  imagem com as cópias preparadas das referências. Se uma for igual, a chamada falha com `internal`, "o Flow devolveu
  a própria referência como imagem gerada; nada foi baixado como resultado" (prefixo novo; kind existente).
- **Sem mudança:** o sinal de envio de `send_flow` (qualquer id novo ainda conta como sinal; ADR 0007, nunca reenviar)
  e os contratos de pendente, falha e snackbar.
- **Fixture:**
  - **Hotbar:** os blocos gerados e antigos ganharam "Favorito" e "Reutilizar comando" (`redo`); os uploads não têm
    `redo`, como no real.
  - **`stale_upload=1`** (derivado da falha real): o upload antigo `ref-1-0123abcd.png`, sem `redo` e sem menu, fica
    fora do DOM até o envio. Logo depois entra abaixo dos blocos da linha de base. A geração real chega depois, no
    topo. A janela virtual é simplificada: só esse bloco entra e sai.
  - **`deliver=echo`** (inventado): o único bloco novo, no topo e com `redo`, mostra e baixa o arquivo enviado (blob).

### Contratos de teste alterados (antigo → novo)

- `generate::tests::new_ids_skip_the_baseline_and_this_calls_uploads` foi para `grid::fresh`. O título de upload do
  teste passou de `ref-1-abcd1234.png` para `my upload.png`, porque um nome preparado agora é excluído pela regra 2
  sozinha. A parte "títulos ausentes" virou `missing_tile_fields_never_panic`.
  - Antigo: sem títulos e com linha de base vazia, os 3 ids contavam.
  - Novo: o bloco precisa estar no topo; sem `index`, o bloco não conta e nada entra em pânico.
- `the_wait_ends_…`, `a_partial_result_…` e `failures_and_silence_…` foram movidos para `grid::tracker`, iguais.
- `scripts_and_messages` foi dividido: a parte da grade foi para `grid::tests`.

Testes novos:

- **Unitários:** `staged_names_of_any_call_are_uploads`, `staged_titles_from_another_call_are_never_fresh`,
  `a_fresh_id_counts_only_above_the_first_rendered_baseline_tile`, `a_hotbar_without_redo_is_an_upload`,
  `missing_tile_fields_never_panic`, `with_no_baseline_tile_rendered_the_grid_must_be_at_the_top`,
  `the_grid_script_reads_pending_tiles_and_the_hotbar`, `a_grid_state_parses_with_its_tile_fields` e
  `an_image_identical_to_a_reference_is_an_echo`.
- **Chrome** (`tests/flow/agent/grid.rs`):
  - `an_old_upload_below_the_baseline_is_never_the_agent_generation` e `…_legacy_generation`: o pedido da chamada
    falha (1, 3:4, 2k, 1 referência) devolve o bloco gerado `-r3x4`, 1024×1365, sem `warnings`, e `calls.jsonl` tem
    `ok`, `images: 1` e nenhum aviso;
  - `a_download_identical_to_the_calls_reference_fails_internal`: falha `internal` com o texto acima, 1 envio, nada
    em `out/`.

### TDD

- **Vermelho** (`src/` da `main` `269bdee` com o fixture e os testes novos):
  `--test flow -- --ignored --skip live_ --test-threads=1 agent::grid` deu 0 ok e 3 falhas.
  - Os dois `stale_upload` devolveram `media_ids: ["stale-upload-0123abcd"]` com
    `warnings: ["a imagem 1 tem 1024×1024, fora da proporção pedida 3:4 (±3%)"]`. É a falha real.
  - O `echo` devolveu `ok` com a referência de 64×64.
- **Verde:** `agent::grid` deu 3 ok. A suíte `--test flow -- --ignored --skip live_ --test-threads=1` deu 65 ok. A
  unidade `flow::` deu 75 ok. `scripts/gate.sh test` passou: 241 unitários e as suítes sem Chrome. `scripts/gate.sh
  static` passou: fmt, os dois clippy `-D warnings`, a estrutura e os nomes de teste.
- **Cobertura:** `scripts/gate.sh coverage` passou numa rodada só, com todo arquivo de `src/` ≥ 80% (suíte do Flow
  77 ok, contrato 44 ok). Arquivos tocados: `flow/generate.rs` 88,97%, `flow/grid/fresh.rs` 100%,
  `flow/grid/mod.rs` 92,96% e `flow/grid/tracker.rs` 99,05%.

### Leitura da grade no `check_ui` (pedido do lead, mesma etapa)

- **Por quê:** o risco 1 abaixo e o script novo (`index`, `redo`, `top`) não estão medidos no DOM real. Se o script
  quebrar, ou marcar `redo: false` nos blocos do `/image`, a próxima geração real falha depois do envio e perde o
  crédito. Os blocos no topo da grade real hoje são gerações reais do `/image` (2026-12-17T04:49Z e 06:54Z) e os
  uploads delas: uma sonda só de leitura responde às duas perguntas sem crédito.
- **O quê:** `nanobanana_status` com `check_ui: true` devolve `grid` (`src/flow/grid/fresh.rs` `report`, lido por
  `grid_report` em `src/flow/grid/mod.rs`, chamado primeiro em `inspect_flow`):
  - a forma é `{top, pending, tiles: [{index, staged_upload, redo}]}` por bloco pronto, com `redo` exatamente como
    `new_ids` o vê;
  - nunca traz id, título ou URL na saída, no log ou em artefato;
  - falha vira `grid: {error}` em pt-BR, sem o texto do erro de formato (ele pode citar um valor da página), e o
    resto do `check_ui` segue.
- **Próximo passo:** a próxima sonda real (`check_ui`), antes de qualquer geração, mede o risco 1 e o script no DOM
  real. O esperado é `staged_upload: true, redo: false` nos uploads e `staged_upload: false, redo: true` nos gerados.
- **Teste:** o fixture ganhou `old_upload=1`: um upload de outra chamada, `ref-1-89abcdef.png` sem `redo`, no topo,
  como na grade real.
  - `check_ui_reports_the_grid_tiles_without_ids_or_titles` (`tests/flow/agent/grid.rs`) falhou antes, com
    `grid` `null`, e passa depois.
  - Ele espera o upload em `index` 0 e os dois gerados com `redo: true`, `top: true`, `pending: 0`, e nenhum id,
    título ou URL do fixture na saída.
  - Unitário: `the_report_has_no_id_or_title`.

### Riscos (o que a próxima chamada real testa)

1. O gerado tem o `redo` na hotbar já quando a imagem aparece. Se a hotbar vier antes do `redo`, o bloco é ignorado
   até o `redo` chegar. Se ele nunca chegar, a espera termina por timeout ou falha, nunca por `ok` falso.
2. A linha de base renderizada fica no DOM depois do envio. Se a janela tirar todos esses blocos, vale a regra
   "grade no topo, entre os primeiros `count` + pendentes".
3. A rede de segurança só pega cópia byte a byte. O caso real (upload recodificado, diferença de 0,02/255) é coberto
   pelas regras 2 e 3, não por ela.
