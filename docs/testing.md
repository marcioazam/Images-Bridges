# Testes e gate

## Camadas

| Camada | Onde | Precisa de | Roda em |
| --- | --- | --- | --- |
| Unit | `#[cfg(test)]` em `src/**` | nada | `test`, `coverage` |
| Contrato sem Chrome | `tests/contract/`, `tests/flow/basic.rs`, `tests/report_cli.rs`, `tests/otel.rs`, `tests/environment.rs` (parte) | binário | `test`, `coverage` |
| Fixture (com Chrome) | testes `#[ignore]` em `tests/contract/`, `tests/flow/`, `tests/map_cli.rs`, `tests/environment.rs` | Chrome + Xvfb `:94`, `tests/fixtures/fake-chatgpt.html` e `tests/fixtures/fake-flow.html` servidos em `127.0.0.1` | `coverage` |
| Live | `tests/live.rs`, nomes `live_*` (os do Flow são `live_nanobanana_*` e leem `AZAM_IMAGES_FLOW_URL` do ambiente) | perfil logado real, chatgpt.com ou Google Flow | **só manual**, com decisão do dono ([ADR-0009](decisions/0009-risco-tos-aceito-uso-sob-demanda.md)) |

O fixture imita o chatgpt.com e aceita modos por query, combináveis por vírgula (`?mode=growsend,pill`): `ok`,
`slow`, `logged_out`, `draft`, `stuck`, `nocss`, `pill`, `growsend`, `ignoreclick`, `senddisabled`, `slowclear`,
`latereasoning`, `slowconversation`, entre outros (lista completa no próprio HTML). O servidor de teste conta os envios
(`GET /__sent`) para provar que nada foi reenviado.

O fixture do Flow responde em `/flow?mode=…` (`tests/common/mod.rs::flow_url`): `ok`, `logged_out`, `agent`, `video`,
`dirty`, `detail`, `fail`, `partial`, `snackfail`, `queued`, `ignoreclick`, `deaf`, `nomenu`, `nocss`, `slow`, `latetiles`, `scrolled`, e
`delay=<ms>` para o tempo de geração e `queue=<ms>` (com `queued`: "N%" por 2 s, depois "Na fila"). O tour de boas-vindas
(2026-12-16) vem com `tour=<ms>` (depois da carga, ou do primeiro clique no "+" com `tour_on=add`): camada da tela
inteira que toma o ponteiro e popover com `1 / 5`, "Avançar" e "Pular"; Escape também fecha; `tour_skip=0` faz o
"Pular" ignorar o ponteiro; `tour_on=modal` mostra o tour quando o modal de anúncio fecha. O modal de anúncio
(2026-12-16) vem com `modal=<ms>` (depois da carga, ou do primeiro clique em "Apagar comando" com `modal_on=clear`):
fundo da tela inteira que toma o ponteiro e um cartão `role=dialog aria-modal=true` com "A more powerful Flow",
"Ver todos os registros de alterações" e "Começar" (gravam `changelog` e `optin` no `/__input`); Escape fecha, menos
com `modal_esc=0`. Toda tecla Escape também vai ao `/__input` (`kind: key`). O compositor do agente (2026-12-16) vem com `agent=1`:
gatilho antigo oculto, sem o switch do agente, editor com o rótulo novo e `button.agent-settings-button`; o diálogo
dele (três seções) e o popup do `/` (`/image`, `/video`, `/animate`) copiam a estrutura real lida em 2026-12-17. São
**reais** também o diálogo "Configurações" de "Padrões de imagem" (`check_ui` 2026-12-17T03:12Z: abas, Voltar, rádio
Modelo, menu Proporção de 14, x1–x4, 1k/2k, Baixo/Médio/Alto) e o placeholder e o espelho `.leading-items` do editor.
São **inventados**: o popover seguir aberto atrás desse diálogo, a forma do `/image` escolhido (`cmd=lead` chip no
começo do editor, padrão; `cmd=pill` pill `span.leading-items` fora do editor com ícone "image", "Imagem" e
"Remover"; `cmd=none` o `/` some e nada aparece; `cmd=open` a lista fica), a conversa e a resposta do agente. Clique proibido (toggles de confirmação, Mode, "Gerar" da conversa)
grava `window.__clicked` e `forbidden` no `/__input`; escolha grava `choice`. `agent_confirm=1` faz o agente pedir
confirmação em vez de gerar; `agent_cmds=noimage` tira o `/image` do popup. Cada envio aceito manda as configurações vistas pela página em
`/__sent?d=<json>` (`SENT_PAYLOADS`), e os testes conferem modelo, proporção, grupos, modo, agente e chips no que
foi enviado. Imagens falsas: `/flow-img/*` (512 px) e `/flow-dl/<id>-<1K|2K|4K>.png` (download).
Etapa 2d: o bloco gerado tem "Reutilizar comando" (`redo`) na hotbar e o upload não, como no real. `stale_upload=1`
(derivado da falha real de 2026-12-17T06:54Z) põe um upload antigo `ref-1-0123abcd.png`, sem `redo` e sem menu, no
DOM abaixo da linha de base logo depois do envio. `deliver=echo` (inventado) entrega como único bloco novo a própria
referência enviada.

Em todos os modos, o fixture reproduz as armadilhas de clique medidas no Flow real
([mapa](flow-element-map.md), regra "Clique só no que recebe o ponteiro"):
- Cada menu abre com 30 ms opaco e com a animação de saída ainda ativa.
- Depois o menu cresce a partir de opacidade 0, com `mat-menu-panel-animating` (`pointer-events: none`).
- Um press que cai nessas janelas se perde.
- Cada download mostra por 8 s um toast (`mat-snack-bar-container`) que cobre a primeira linha de blocos até alguém
  clicar em "Dispensar".
- Os botões do bloco (`.hotbar`, com o "Mais opções") têm opacidade 0 e só aparecem com o hover (transição de 200 ms).

Um clique sem o teste de ponto falha em quase toda a suíte.

O fixture do Flow também grava a entrada, para conferir a interação humana (A6–A8 do
[registro de 2026-12-11](2026-12-11-nanobanana-humano-desempenho.md)):
- Cada clique, evento de roda e scroll programático (`scrollIntoView`, `scrollTop=`, `scrollTo`, `scrollBy`) vai em
  `/__input?d=<json>` (`INPUT_EVENTS` em `tests/common/mod.rs`, ao lado do `SENT_PAYLOADS`).
- O registro do clique traz `moves` (eventos `mousemove` desde o clique anterior), `held` (ms entre `mousedown` e
  `mouseup`), `fx` e `fy` (onde caiu, em fração da caixa do alvo), `glide` e `rest` (ms de trajetória e de repouso) e
  `at`.
- O modo `scrolled` abre a grade rolada para longe, com 40 blocos antigos, e a rola de novo a cada bloco gerado: só a
  roda do mouse a traz de volta.
- O menu do bloco tem as linhas reais, contíguas, de 40 px, e o submenu de download abre à direita, na altura do
  gatilho. Como no Angular Material, o hover de outra linha fecha o submenu e grava `submenu_closed` no `/__input`
  (S9).
- `tests/flow/human.rs` confere faixas, não valores exatos. As linhas `MEASURE …` (passo `download` de 2 imagens,
  duração da geração padrão e uma por clique) saem no stderr com `--nocapture`.
- `AZAM_IMAGES_HUMAN_SEED=<número ou texto>` fixa o sorteio das pausas e trajetórias para reproduzir uma falha.
- `tests/flow/warm.rs` cobre a sessão quente ([ADR-0012](decisions/0012-sessao-quente-do-flow.md)):
  - reuso na segunda chamada (passo `reuse`, mesmo PID);
  - fechamento por ociosidade com `AZAM_IMAGES_FLOW_IDLE_SECONDS=2`;
  - falha que fecha e apaga o estado;
  - EOF e SIGTERM sem órfão;
  - dois processos `serve` dividindo um Chrome;
  - estado que aponta um PID estranho (nunca sinalizado), aba que não responde (troca na mesma chamada) e `0` (fecha
    a cada chamada);
  - `warm_browser` no status.
- A suíte roda com o padrão de produção (quente, 300 s). Cada teste solta o cliente no fim, e o `serve` fecha o
  navegador quente ao sair: nenhum Chrome passa de um teste para o outro.

## Gate

Um script, a mesma chamada no local e no CI ([ADR-0010](decisions/0010-gate-unico-sem-codeql-scorecard.md)):

```bash
scripts/gate.sh             # todos os estágios
scripts/gate.sh static      # fmt, clippy (todas as features e sem default) -D warnings, limites de estrutura, nomes de teste, systemd-analyze
scripts/gate.sh test        # cargo test --locked --no-default-features (sem Chrome)
scripts/gate.sh coverage    # Xvfb :94 + cargo llvm-cov com fixture; >= 80% de linhas por arquivo de src/
scripts/gate.sh security    # gitleaks, cargo deny, actionlint, zizmor, shellcheck
```

`coverage` sobe um Xvfb próprio em `:94` se o socket não existir (e o encerra no fim) e roda
`-- --include-ignored --skip live_ --test-threads=1`. Por isso **todo teste que gera imagem real precisa ter `live_`
no nome e ficar em `tests/live.rs`**, e nenhum outro teste pode conter `live_`.

O filtro do libtest casa substring, então pula qualquer nome que contenha `live_`. Isso já tirou testes do gate duas
vezes:
- 2026-11-25: um teste de Xvfb;
- 2026-12-11: `check_ui_maps_elements_and_live_options_without_sending`, e `src/flow/settings.rs` caiu para 75,9%.

Desde 2026-12-11 o estágio `static` barra qualquer `fn` com `live_` no nome fora de `tests/live.rs` (`live_names` em
`scripts/gate.sh`).

Durante a edição, rode só o que for rápido e focado:

```bash
cargo test --locked <nome>                                                     # um teste sem Chrome
DISPLAY=:94 cargo test --locked --test contract -- --ignored --test-threads=1 <filtro>   # fixture
DISPLAY=:94 cargo test --locked --test flow -- --ignored --test-threads=1 <filtro>       # fixture do Flow
```

## Regras

- **Bug fix = TDD.** Teste que reproduz o defeito (no fixture, quando é comportamento da página), vermelho observado
  contra o código antigo, correção, verde. Os dois resultados vão para o registro da tarefa em `docs/` e para o PR
  (exemplos nos registros de 2026-11-25: commits `test(...)` vermelhos seguidos de `fix(...)`).
- **Mudança na UI do chatgpt.com ou do Flow:** primeiro o fixture passa a imitar a estrutura real (vista pelo `map` ou
  pelo `nanobanana_status` com `check_ui`), depois o código. Procedimento em
  [operations.md](operations.md#quando-o-chatgptcom-muda) e [flow-element-map.md](flow-element-map.md#quando-o-flow-muda).
- **Sem rede externa nos testes** além do fixture em `127.0.0.1`; `tests/otel.rs` usa um coletor OTLP falso local.
- **Isolamento:** `tests/common/mod.rs` dá a cada servidor de teste um `AZAM_IMAGES_HOME` e um `XDG_STATE_HOME`
  temporários e remove as variáveis `OTEL_*` e `AZAM_IMAGES_FLOW_URL` herdadas (o teste passa a URL do fixture
  explicitamente). Testes que mexem em ambiente usam `serial_test`.
- **Cobertura** mínima de 80% das linhas por arquivo de `src/`, medida com a suíte de fixture; nenhum arquivo é
  excluído.
- **Flaky é defeito:** não se repete teste até passar; corrige-se a causa.
