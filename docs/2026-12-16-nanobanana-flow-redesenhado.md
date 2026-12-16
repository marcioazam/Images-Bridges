# NanoBanana: Flow redesenhado com o compositor do agente, etapa 1 (sonda só leitura): registro (2026-12-16)

Mudança de UI do Google Flow com evidência real. O dono delegou ("Continuar e decida voce oque e melhor"); o lead
decidiu as duas etapas. Base `main` (`24f6599`, PR #15). Nenhuma geração real, teste `live_` ou `login` rodou nesta
tarefa: só o fixture local ([ADR 0009](decisions/0009-risco-tos-aceito-uso-sob-demanda.md)).
Ledger de gerações reais desta tarefa: nenhuma.

## Objetivo

Entre 15:21 UTC (última chamada ok, que achou `agent_toggle` e `settings` por css) e 23:05 UTC de 2026-12-16 o Flow
trocou o compositor por um cartão de conversa com o agente. Desde então toda chamada do NanoBanana e todo `check_ui`
falham em `settings`. Esta etapa só junta evidência, sem mudar a geração: o `check_ui` volta a mapear a página e lê o
diálogo de configurações do agente e, se pedido, os comandos `/`.

## Evidência (em palavras; sem captura, URL, ID de projeto ou conta)

Chamada real com o binário do PR #15, 2026-12-16T23:05:24Z, falhou em 27 s:
- `element_not_found`, "elemento `settings` não encontrado no Flow (estratégias tentadas: css, aria)";
- `strategies`: `tour_skip`, `add_menu`, `upload`, `asset_item`, `include_in_prompt`, todos `css`; passos `attach`
  12,3 s e `settings` 10,1 s; sem modal; o prompt não saiu.

`nanobanana_status` com `check_ui` falhava com o mesmo erro: o `inspect_flow` anotava as estratégias, mas o
`open_settings` abortava o mapa inteiro. Os artefatos da falha (`dom.html`, `elements.json`, captura) mostram:
- o compositor virou um cartão flutuante de conversa, com o cabeçalho "Nova conversa"
  (`flow-agent-session-picker`), dentro de `flow-creative-agent-prompt-box`;
- o editor é um ProseMirror `div[role=textbox][contenteditable]` em `flow-rich-text-editor.prompt-input`, com o
  aria-label "Descreva seu objetivo, use @ para adicionar mídia e / para comandos diretos";
- o gatilho antigo continua em `div.submit-controls` (`button.settings-trigger-button`, aria-label "Gatilho de
  configurações"), mas com o atributo `hidden` e rótulo vazio;
- botão novo em `div.agent-footer-actions > flow-agent-settings-popover`: `button.agent-settings-button`,
  `aria-haspopup="dialog"`, `aria-expanded="false"`, aria-label "Agent settings, Standard", `cdkoverlayorigin`,
  rótulo `.agent-settings-label` "Padrão" e ícone `settings_2`; sem `aria-controls`;
- o switch "Agente do Flow" sumiu do DOM;
- a barra lateral mostra "Todas as mídias", "Conversas" e "Ferramentas" ("Criar ferramenta").

**`Target::Send` ainda acha o "Iniciar geração".** No `dom.html` ele é `button[type=submit]` com a classe
`generate-icon-button` e aria-label "Iniciar geração", sem `disabled`: os três seletores css do `send` casam. O
`send.exists: false` do `elements.json` não vem do Flow: o `capture` dos artefatos é compartilhado com o GPT e procura
o Send com os seletores do ChatGPT (`SEND_SELECTORS`: "Send", "Enviar…", `data-testid`). A geração não mudou nesta
etapa. Pendências: o nome ARIA do `composer` ("O que você quer criar?") não casa com o rótulo novo, só o css; e o
`elements.json` do Flow segue com seletores do GPT.

Três perguntas ficaram em aberto, e a etapa 2 depende delas: o que o diálogo "Agent settings" contém (modos, switch,
modelo ou proporção), se há um caminho de geração direta, sem o agente (o "/ para comandos diretos" do placeholder), e
se o agente reescreve o prompt.

## Decisão (lead, 2026-12-16)

- Duas etapas. **Etapa 1 (esta): só evidência.** A geração segue igual, com um erro mais claro. **Etapa 2 (outro
  brief):** adaptar a geração a partir da evidência, com a regra de que o prompt chega literal ao modelo de imagem.
- Por quê: o conteúdo do diálogo e o caminho direto são desconhecidos, e chutar o fluxo novo arriscaria um prompt
  reescrito pelo agente ou uma escolha errada de modo na conta do dono. Uma sonda que só lê responde às perguntas sem
  enviar nada.
- Nunca clicar em modo, switch, rádio, opção, "Começar" ou link dentro de um diálogo do Flow. Só valem os cliques que
  abrem um diálogo ou menu para lê-lo. Tudo fecha com Escape.

## Aceite da etapa 1

1. `check_ui` não aborta sem `settings`: devolve o mapa (`settings: "missing"`), `options: null` e o campo `agent`.
   Os outros erros do `check_ui` seguem iguais.
2. Elemento novo `agent_settings`: css `button.agent-settings-button`, depois `button[aria-haspopup="dialog"]` com
   aria-label que começa com "Agent settings" ou "Configurações do agente"; aria `button` que contém esses nomes;
   estratégia no `ui`; linha no [mapa](flow-element-map.md).
3. Diálogo do agente, só leitura (só no `check_ui`, com `agent_settings` visível): um clique, espera limitada pelo
   diálogo; título, headings e cada controle (tag, role, nome ≤ 80, `aria-checked`, `aria-pressed`, `aria-selected`,
   `aria-expanded`, `aria-haspopup`, disabled); até 4 menus (`aria-haspopup`), um por vez, lidos como o
   `menu_entries` (texto e estado) e fechados com Escape; o diálogo fecha com Escape e a ponte confirma; se ele fica
   aberto, `warn` e o navegador fecha, nunca um clique.
4. Artefatos do `check_ui`: `agent_settings.html` (diálogo e menus) e `commands.html` (popup) numa pasta nova por
   checagem (`artifacts/check-<uuid>/`), até 200 KB no total, 0700/0600 como o `dom.html`; caminho em
   `agent.artifacts_dir`.
5. `probe_commands: bool` (padrão false), só com `check_ui: true` (senão erro de validação): foca o editor, digita
   um `/`, espera o popup, lê até 40 entradas (texto, aria-label, role, texto secundário ≤ 120) em `agent.commands`,
   Escape, apaga o `/` e confere o editor vazio. Nunca Enter, nunca clique numa entrada, nunca envio.
6. Geração: sem `settings` e com `agent_settings` visível, o erro mantém `element_not_found` e o prefixo
   ``elemento `settings` não encontrado no Flow`` e ganha a dica "; o Flow abriu o compositor do agente (redesenho de
   2026-12-16) e a ponte ainda não gera nesse modo: rode `nanobanana_status` com `check_ui`". Nada é enviado.
7. Sem dependência nova; o schema do status muda só por adição (`agent`, `probe_commands`); os testes que existiam
   passam.

## Decisões de implementação

- **D1. Código em `src/flow/selectors/agent.rs`.** `src/flow/` está em 7 arquivos e `selectors.rs` em ~780 linhas:
  ali entram só o `mod agent;` e a variante `Target::AgentSettings`. O `settings.rs` (`inspect_flow`) chama a sonda,
  o `generate.rs` chama a dica e o `check_flow_ui` recebe `probe_commands` e a pasta de estado.
- **D2. Como o diálogo é achado.** O botão real não tem `aria-controls`. Ordem: o `aria-controls` do botão; senão o
  `[role=dialog]` visível mais novo que os que já havia antes do clique (fora do cartão do botão); senão, com o botão
  `aria-expanded="true"`, o último `.cdk-overlay-pane` visível que não é menu. Um modal de anúncio que já estava
  aberto não conta.
- **D3. Menus.** Abridores são os controles visíveis e habilitados do diálogo com `aria-haspopup` diferente de
  `false`, fora rádios, switches, checkboxes, opções, abas e itens de menu. As entradas são `menuitem*`/`option`
  visíveis fora do diálogo. Escape só quando algo abriu (o abridor `aria-expanded="true"` ou entradas visíveis): um
  Escape sem menu fecharia o diálogo. Se o diálogo some com o Escape de um menu, a leitura dos menus para (`warn`).
- **D4. "Fechado".** O diálogo resolvido pelo D2 sumiu. Pelo caminho do overlay, `aria-expanded="false"` já o faz
  sumir. Diálogo que fica aberto: `agent.closed = false`, `warn`, o `check_flow_ui` fecha o navegador em vez de
  deixá-lo quente, e a sonda `/` não roda.
- **D5. "Presente".** O compositor do agente está presente quando o `agent_settings` é achado; sem ele, `agent` é
  null. O "editor do agente" da sonda `/` é o `composer` (css `COMPOSER_CSS`, que casa com o ProseMirror novo); sem
  ele, `commands` fica null e há um `warn`.
- **D6. O `/` é digitado como tecla** (`Input.dispatchKeyEvent` com `text: "/"`), não por `insertText`, para que
  plugins de sugestão que ouvem `keydown` também vejam. O popup é o `aria-controls`/`aria-owns` do editor, senão o
  último de mais `[role=listbox]`, `[role=menu]` ou `.cdk-overlay-pane` visíveis do que havia antes da tecla. Sem
  popup em 4 s: `commands: []`, `commands_popup: null` e nenhum Escape.
- **D7. Apagar o `/` sem tocar nos anexos.** O brief pede o caminho de limpeza que já existe e anexos intactos; o
  `clear_composer` clica em "Apagar comando", que no Flow também tira os chips. Então: sem chips, `clear_composer`
  (o caminho existente); com chips (por exemplo, a aba quente de uma geração que falhou depois do `attach`), um
  Backspace só, e o editor tem de ler vazio em até 4 s, senão `composer_stuck`.
- **D8. Artefatos.** `artifacts::save_check` cria `artifacts/check-<uuidv7>/` (0700, arquivos 0600, mesmo
  `write_private`), corta no limite de 200 KB somado (o mesmo `OVERLAYS_MAX_BYTES`) em fronteira UTF-8 e entra na
  retenção de 50 pastas. Como o `dom.html`, o HTML não é redigido além do corte; fica só no estado local.
- **D9. Dica na geração.** `agent_hint` acrescenta a dica só a `element_not_found` com o prefixo exato de `settings`
  e o `agent_settings` visível (css). Os outros erros ficam intactos.
- **D10. Fixture.** `agent=1` (parâmetro próprio; o modo `agent` antigo liga o switch) esconde o gatilho, tira o
  switch, embrulha o editor em `flow-rich-text-editor.prompt-input` com o rótulo novo e põe o
  `button.agent-settings-button`. O diálogo e o popup `/` são **inventados** e marcados assim no HTML: um grupo de
  rádios, um switch, um abridor com menu de 2 entradas e um listbox de 3 comandos. Todo clique num item grava
  `window.__clicked = true` e manda `agent_item` ao `/__input`, que é como o teste o vê.

## Saída

`agent` (null sem o compositor do agente):

```json
{"mode": "Padrão", "label": "Agent settings, Standard", "dialog": true, "title": "…", "headings": ["…"],
 "controls": [{"tag": "button", "role": "radio", "name": "…", "checked": "true", "pressed": null,
   "selected": null, "expanded": null, "haspopup": null, "disabled": false}],
 "menus": [{"opener": "…", "entries": [{"text": "…", "checked": "true"}]}], "closed": true,
 "commands": null, "commands_popup": null, "artifacts_dir": "…/artifacts/check-<uuid>"}
```

Com `probe_commands: true`, `commands` é a lista `[{"text", "label", "role", "secondary"}]` e `commands_popup` o role
(ou a tag) do popup.

## TDD

Comando (Xvfb `:94`):

```bash
DISPLAY=:94 cargo test --locked --test flow -- --include-ignored --skip live_ --test-threads=1 agent probe_commands check_ui_maps_elements
```

Testes em `tests/flow/status.rs`:

| Teste | Fixture | Cobre |
| --- | --- | --- |
| `check_ui_on_the_agent_composer_reads_the_agent_dialog_without_choosing` | `mode=ok&agent=1` | 1–4: `settings` missing, `agent_settings` css, `options` null, controles e menu lidos, nenhum `agent_item`, só os cliques nos dois abridores, 2 Escapes, `closed`, `agent_settings.html` 0600 |
| `probe_commands_reads_the_slash_popup_and_leaves_the_editor_empty` | `mode=ok&agent=1` | 5: 3 comandos com texto secundário, `commands.html`, limpeza por "Apagar comando", 3 Escapes, nenhum envio |
| `probe_commands_without_check_ui_is_a_validation_error` | `mode=ok` (sem Chrome) | 5: `probe_commands` sem `check_ui` é `validation`; `false` passa |
| `generation_on_the_agent_composer_fails_at_settings_with_a_hint` | `mode=ok&agent=1` | 6: prefixo e kind iguais, mais a dica; nenhum envio |
| `check_ui_maps_elements_and_current_options_without_sending` (ampliado) | `mode=ok` | sem o compositor do agente: `agent` null, `agent_settings` missing, `options` como antes |

Unit: `agent.rs` (estratégias do botão, scripts sem `.click(`/`dispatchEvent`/`focus`, dica só para o `settings`
ausente, menu aberto), `artifacts.rs` (`check_artifacts_are_private_and_share_200_kb`) e o schema do status com
`agent` em `src/mcp/flow.rs`.

**Vermelho** (código antigo, fixture e testes novos), `exit=101`:

```
check_ui_maps_elements_and_current_options_without_sending ... FAILED
  no entry found for key                (sem `agent_settings` no ui)
check_ui_on_the_agent_composer_reads_the_agent_dialog_without_choosing ... FAILED
  nanobanana_status check_ui (element_not_found): elemento `settings` não encontrado no Flow (estratégias tentadas: css, aria)
generation_on_the_agent_composer_fails_at_settings_with_a_hint ... FAILED
  elemento `settings` não encontrado no Flow (estratégias tentadas: css, aria) (call_id …)   (sem a dica)
probe_commands_reads_the_slash_popup_and_leaves_the_editor_empty ... FAILED
  nanobanana_status check_ui (element_not_found): elemento `settings` não encontrado no Flow …
probe_commands_without_check_ui_is_a_validation_error ... FAILED
  {"probe_commands":true}               (aceito em silêncio)
test result: FAILED. 1 passed; 5 failed; 0 ignored; 0 measured; 54 filtered out
```

O vermelho reproduz a mensagem da chamada real e do `check_ui` real.

**Verde** (com a mudança):

- filtro acima: `10 passed; 0 failed` (`exit=0`, 50 s);
- suíte inteira do Flow com Chrome (`--test flow -- --include-ignored --skip live_ --test-threads=1`):
  `60 passed; 0 failed` (`exit=0`, 659 s), com os testes de status, sessão quente, clique humano, tour e modal;
- contrato com Chrome, filtros `status` e `artifacts` (`--test contract -- --include-ignored --skip live_`):
  `8 passed; 0 failed` (`exit=0`);
- unit `cargo test --locked --bin azam-images-bridge`: `216 passed; 0 failed`;
- `cargo fmt --check` limpo; `cargo clippy --locked --all-targets` (padrão, `--all-features` e
  `--no-default-features`) `-- -D warnings` limpo.

## Arquivos

`src/flow/selectors/agent.rs` (novo), `src/flow/selectors.rs` (`mod agent`, `Target::AgentSettings`),
`src/flow/settings.rs` (`inspect_flow`), `src/flow/generate.rs` (`check_flow_ui`, dica no passo `settings`,
`clear_composer`/`key` visíveis no módulo), `src/mcp/flow.rs` (`probe_commands`, `agent`, descrições),
`src/telemetry/artifacts.rs` (`save_check`), `tests/fixtures/fake-flow.html` (`agent=1`), `tests/flow/status.rs`,
`tests/flow/main.rs` (`inputs_during`/`of_kind` saíram do `human.rs` para serem compartilhados),
`tests/flow/human.rs`, `docs/flow-element-map.md`, `docs/testing.md`, `docs/README.md`, `docs/product/prd.md`,
`README.md`, `CHANGELOG.md`.

## Riscos e pendências

- O diálogo real nunca foi visto: o do fixture é inventado. Se ele não for `role=dialog`, não tiver `aria-controls` e
  o botão não marcar `aria-expanded="true"`, `agent.dialog` sai `false` e só o rótulo do modo é lido; o
  `agent_settings.html` não é gravado.
- O popup do `/` pode não ser um listbox, menu ou overlay CDK (um `div` solto dentro do cartão, por exemplo). Aí
  `commands: []` e `commands_popup: null`; o `/` é apagado do mesmo jeito.
- Um abridor de menu que some entre a leitura e o clique cai no fallback ARIA pelo nome exato (role `button`), que
  poderia achar outro botão com o mesmo nome fora do diálogo.
- A skill `azam-images` do nycode não foi tocada (fora do escopo); ela ainda não cita `probe_commands` nem `agent`.

## Fora desta tarefa

Gate completo (`scripts/gate.sh`, incluindo a cobertura por arquivo), commit/PR, `scripts/install.sh` e a etapa 2
(gerar no compositor do agente).
