# NanoBanana: modal de anúncio do Flow: registro de trabalho (2026-12-16)

Bug com evidência real. O bypass do dono respondeu "decida você"; o lead decidiu o tratamento genérico só por Escape.
Base `main` (`813f0fa`, PR #14). Provedor: NanoBanana (Google Flow). Nenhuma geração real, teste `live_` ou `login`
rodou nesta tarefa: só o fixture local ([ADR 0009](decisions/0009-risco-tos-aceito-uso-sob-demanda.md)).
Ledger de gerações reais desta tarefa: nenhuma.

## Defeito

Em 2026-12-16 (21:56 UTC), uma chamada real com o binário do PR #14 falhou em 15 s:
- `element_not_found`, "elemento `add_menu` coberto ou em animação no Flow: o clique não chegaria nele";
- `strategies` só com `add_menu: css` (nenhum `tour_skip`): não era o tour;
- o prompt não saiu (`send.exists: false`).

A captura de tela do erro mostra outro overlay (descrito só em palavras):
- um cartão escuro centralizado sobre a página escurecida;
- o selo `EARLY ACCESS · GOOGLE AI ULTRA` e o título `A more powerful Flow`;
- uma imagem de prévia e um texto rolável em inglês sobre acesso antecipado a um Flow redesenhado, com uma lista;
- no rodapé, um botão de texto "Ver todos os registros de alterações" à esquerda e um botão cheio "Começar" à direita;
- nenhum ícone de fechar.

O `dom.html` guarda só o `<main>` e não tem nada desse texto: o modal fica fora dele, e a marcação é desconhecida. O
Google mostra esses anúncios até alguém confirmar, e a ponte nunca confirmava, então todo anúncio novo quebraria
todas as chamadas.

## Decisão do lead (2026-12-16)

Tratamento genérico de modais de anúncio, **só com Escape**. Nunca clicar em "Começar" / "Get started" /
"Experimentar" / "Try" / "Ativar" / "Switch" nem em nada que ative o Flow redesenhado: isso pode mudar a conta para
uma UI nova e quebrar todos os seletores, e essa escolha é do dono. Nunca clicar no link de alterações (sai da página).

## Aceite

1. **Achado por role.** Um modal bloqueante é um `[role=dialog]`, `[role=alertdialog]`, `[aria-modal="true"]` ou
   `dialog[open]` visível que contém o elemento do topo no ponto do clique de um alvo ou no centro da tela. Não conta:
   painel de mídia/upload, painel de configurações, menus e o tour (que o `dismiss_tour` trata).
2. **Proativo.** No `prepare_composer`, logo depois do `dismiss_tour`: com modal, um Escape pelo caminho de teclado
   que já existe (`press_escape`); espera de até 2 s (como o `TOAST_GONE_WAIT`); `dismiss_tour` de novo;
   `strategies.modal_dismiss = "keyboard"`; um log `info` com o título (≤ 80 caracteres, sem URL nem ID).
3. **Reativo.** No caminho `coberto` do `flow_click`, junto do gancho do tour: com o elemento num modal bloqueante,
   Escape e a espera continua no mesmo prazo. No máximo 2 Escapes por chamada.
4. **Modal que ignora o Escape.** O erro `coberto` sai igual (mesmo prefixo, mesmo `error_kind`), com um `warn` com o
   título. Nunca há clique de fallback.
5. **Diagnóstico.** Na falha, o artefato ganha `overlays.html`: o outerHTML de cada `[role=dialog]`,
   `[role=alertdialog]`, `[aria-modal=true]` e `dialog[open]` visível fora do `<main>`, até 200 KB no total, com o
   mesmo tratamento e as mesmas permissões do `dom.html`.
6. **Sem modal, nada muda.** Nenhum Escape, nenhum clique a mais; os testes que existiam passam.
7. Sem dependência nova; contratos de erro iguais.

## Decisões de implementação

- **D1. Módulo novo `src/flow/selectors/modal.rs`.** `src/flow/` está em 7 arquivos e `selectors.rs` em ~780 linhas. O
  `cover.rs` ganhou só `uncover` (tour, senão modal), chamado pelo `flow_click`; `selectors.rs` e `generate.rs`
  mudaram só nas chamadas. `TOUR_HELPERS` virou `pub(super)` para o modal excluir o tour pelos mesmos sinais.
- **D2. Ponto do clique ou centro da tela, pelo elemento do topo.** O modal conta quando contém o
  `elementFromPoint` do ponto do clique ou do centro da tela. Num diálogo com fundo (como o CDK do Material), o ponto do
  clique cai no fundo, fora do diálogo; o centro cai no cartão centralizado. Exigir o elemento do topo, e não só a
  caixa sobre o centro, evita fechar um diálogo que está atrás de outra coisa.
- **D3. Painéis da ponte excluídos pelo conteúdo.** A marcação real deles como diálogo é desconhecida, então fica de
  fora um diálogo com `flow-toggles` (configurações), `[role=menu]`, `[role=listbox]`, `[role=option]`,
  `button.asset-item` ou `button.sidebar-upload-btn` (seletor de mídia), um botão Concordo / I agree (diálogo de
  direitos de uso que o `upload.rs` aceita; Escape o cancelaria) ou sinais do tour (contador, Avançar/Next,
  Pular/Skip).
- **D4. "No máximo 2 por chamada" = por chamada, somando o proativo.** O contador fica na `BrowserSession`
  (`modal_escapes`, um `AtomicU32`; a sessão é criada a cada chamada), em `src/browser/mod.rs`. Diferente do tour (D4
  do registro dele, por clique), o brief diz "per call"; contar o Escape proativo é a leitura mais conservadora (menos
  teclas na página). Depois de 2, o modal não é mais procurado: o clique segue até o `coberto`.
- **D5. Cadência.** O reativo usa a mesma do tour (a cada 10 leituras com o alvo coberto, `TourWatch`): primeiro o
  tour, depois o modal. O tempo gasto fechando não conta no prazo do clique. Limite conhecido: depois de 2 tours
  pulados no mesmo clique, esse clique não procura mais nada.
- **D6. Título.** `aria-labelledby`, senão o primeiro `h1`/`h2`/`h3`/`[role=heading]`, senão `aria-label`, com URLs
  removidas e cortado em 80 caracteres.
- **D7. `overlays.html` só quando há algum diálogo.** Pega só os mais externos (sem repetir os aninhados), fora do
  `<main>` (sem `<main>`, todos), com o mesmo `write_private` (0600) do `dom.html`. O seletor dos papéis (`DIALOGS`)
  fica em `src/telemetry/artifacts.rs`, e o `modal.rs` o importa: uma regra só.
- **D8. Fixture.** O `fake-flow.html` ganha `modal=<ms>` (depois da carga, ou do primeiro clique em "Apagar comando"
  com `modal_on=clear`, para o caso "no meio da chamada" sem depender de tempo), `modal_esc=0` e `tour_on=modal` (o
  tour aparece quando o modal fecha). O modal é um fundo `position: fixed; inset: 0` e um cartão `div[role=dialog]
  [aria-modal=true]` centralizado, com o selo, o título, o texto e os dois botões. "Começar" grava
  `window.__optin = true` e o link grava `window.__changelog = true`; os dois também vão ao `/__input`, que é como o
  teste os vê (`optin`, `changelog`). Cada Escape vai ao `/__input` (`kind: key`, com `at`).

## TDD

Comando (Xvfb `:94`; build sob `systemd-run`):

```bash
DISPLAY=:94 cargo test --locked --test flow -- --ignored --skip live_ --test-threads=1 announcement_modal
```

Testes novos em `tests/flow/human.rs`:

| Teste | Fixture | Cobre |
| --- | --- | --- |
| `an_announcement_modal_on_the_page_is_closed_with_escape_before_the_first_click` | `mode=ok&modal=0` | 1, 2: Escape antes do primeiro clique, `modal_dismiss = "keyboard"`, um envio |
| `an_announcement_modal_that_appears_over_the_add_menu_is_closed_and_the_upload_goes_on` | `mode=ok,dirty&modal=0&modal_on=clear`, 1 referência | 3: o "+" coberto no meio da chamada; 1 chip enviado |
| `an_announcement_modal_then_the_tour_are_both_closed` | `mode=ok&modal=0&tour=0&tour_on=modal` | 2: modal por Escape, depois um "Pular" |
| `an_announcement_modal_that_ignores_escape_fails_covered_and_is_never_clicked` | `mode=ok&modal=0&modal_esc=0` | 4, 5: `element_not_found` com "coberto", exatamente 2 Escapes, nenhum envio, `overlays.html` (0600) com o diálogo |
| `without_an_announcement_modal_no_escape_or_extra_click_is_made` | `mode=ok` | 6: nenhum Escape antes do envio (o download aperta Escape depois, como antes), sem `modal_dismiss` |

Em todos, nenhum clique em "Começar" nem no link, e nenhum `optin`/`changelog`.

Unit: `modal.rs` (script por role, ponto e centro, exclusões, URL removida, nenhum `.click(`; título ≤ 80; no máximo 2
Escapes por chamada) e `artifacts.rs` (`overlays_are_the_visible_dialogs_outside_main`).

**Vermelho** (código antigo, fixture e testes novos), `exit=101`:

```
an_announcement_modal_on_the_page_is_closed_with_escape_before_the_first_click ... FAILED
  elemento `settings` coberto ou em animação no Flow: o clique não chegaria nele
an_announcement_modal_that_appears_over_the_add_menu_is_closed_and_the_upload_goes_on ... FAILED
  elemento `add_menu` coberto ou em animação no Flow: o clique não chegaria nele
an_announcement_modal_that_ignores_escape_fails_covered_and_is_never_clicked ... FAILED
  assertion `left == right` failed (Escapes): left: 0, right: 2
an_announcement_modal_then_the_tour_are_both_closed ... FAILED
  elemento `settings` coberto ou em animação no Flow: o clique não chegaria nele
without_an_announcement_modal_no_escape_or_extra_click_is_made ... ok
test result: FAILED. 1 passed; 4 failed; 0 ignored; 0 measured; 51 filtered out
```

O vermelho reproduz a mensagem da chamada real (`add_menu` coberto).

**Verde** (com a correção):

- filtro `announcement_modal`: `5 passed; 0 failed` (`exit=0`, 63 s);
- suíte inteira do Flow com Chrome (`--test flow -- --include-ignored --skip live_ --test-threads=1`):
  `56 passed; 0 failed` (`exit=0`, 649 s), com os testes de clique, upload, tour e toast;
- contrato com Chrome, filtro `artifacts` (`--test contract -- --include-ignored`): `2 passed` (`exit=0`);
- unit `cargo test --locked --bin azam-images-bridge`: `211 passed; 0 failed`;
- `cargo fmt --check` limpo; `cargo clippy --locked --all-targets` (padrão, `--all-features` e
  `--no-default-features`) `-- -D warnings` limpo.

## Arquivos

`src/flow/selectors/modal.rs` (novo), `src/flow/selectors/cover.rs` (`uncover`, `TOUR_HELPERS` visível),
`src/flow/selectors.rs` (`mod modal`, gancho reativo via `uncover`), `src/flow/generate.rs` (chamada proativa),
`src/browser/mod.rs` (`modal_escapes`), `src/telemetry/artifacts.rs` (`DIALOGS`, `overlays.html`),
`tests/fixtures/fake-flow.html`, `tests/flow/human.rs`, `docs/flow-element-map.md`, `docs/operations.md`,
`docs/testing.md`, `docs/README.md`, `CHANGELOG.md`.

## Riscos e pendências

- A marcação real do modal nunca foi vista. Se ele não usar `role=dialog`, `role=alertdialog`, `aria-modal="true"` nem
  `<dialog open>`, nada o acha e o erro `coberto` de sempre sai; agora o `overlays.html` só ajuda se for um diálogo, e o
  `warn` do ponto coberto (tag, role, classes) continua sendo a evidência.
- O Escape pode não fechar o modal real (há anúncios que só fecham pelo botão). Nesse caso a chamada falha com
  `coberto` e um `warn` com o título; a saída é o dono decidir no perfil ("Começar" ou outro caminho), nunca a ponte.
- Se o painel de configurações ou o seletor de mídia do Flow real forem `role=dialog` sem os sinais de D3, um Escape
  pode fechá-los; o fluxo os reabre como já faz (`open_settings`, `open_picker`), dentro do limite de 2 por chamada.

## Fora desta tarefa

Gate completo (`scripts/gate.sh`, incluindo a cobertura por arquivo), commit/PR e `scripts/install.sh` (o binário em
uso pelo nycode continua o antigo até a instalação).
