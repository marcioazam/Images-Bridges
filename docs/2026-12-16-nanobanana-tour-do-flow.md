# NanoBanana: tour de boas-vindas do Flow: registro de trabalho (2026-12-16)

Bug com evidência real; o dono delegou a decisão ("Continuar e decida você o que é melhor"), e o lead escolheu corrigir a
ponte para ninguém precisar mexer no perfil. Base `main` (`377acec`). Provedor: NanoBanana (Google Flow).
Nenhuma geração real, teste `live_` ou `login` rodou nesta tarefa: só o fixture local ([ADR 0009](decisions/0009-risco-tos-aceito-uso-sob-demanda.md)).
Ledger de gerações reais desta tarefa: nenhuma.

## Defeito

Em 2026-12-16 o Google Flow passou a mostrar um tour de boas-vindas na página do projeto. Pela captura de tela de uma
chamada real:

- um popover branco ancorado no item "Conversas" da barra lateral, que ganha um anel de destaque;
- contador de passos `1 / 5`, um texto sobre as novidades do Flow (o modo "Chats" em tela cheia com o agente), um botão
  escuro "Avançar" e um botão de texto "Pular";
- o ponteiro fica bloqueado na página inteira: o painel de mídia já estava aberto, com o "Fazer upload" longe do
  popover, e mesmo assim o teste de ponto falhou. Uma camada da tela inteira (fundo ou máscara do destaque) toma o
  ponteiro.

A chamada falhou em ~14 s com `element_not_found`, "elemento `upload` coberto ou em animação no Flow: o clique não
chegaria nele", sem imagem e sem enviar o prompt. Nada na ponte tratava o tour (só o aviso de download,
`toast_dismiss`), então toda chamada falharia até alguém clicar em "Pular" no perfil.

O `dom.html` do artefato guarda só o `<main>`: a marcação do tour, fora dele, é desconhecida.

## Aceite

- **A1 (proativo).** Depois que a página do projeto assenta e antes do primeiro clique da geração, um tour visível é
  fechado por um clique humano no botão de pular ("Pular", ou "Skip" em inglês); o fluxo espera até 2 s ele sumir.
- **A2 (reativo).** Quando um alvo fica achado mas sem receber o ponteiro (o caminho que terminava em `coberto`), o
  fluxo procura o tour; se houver, pula e segue esperando no mesmo prazo. No máximo 2 tentativas por clique; depois, o
  erro `coberto` sai igual (mesmo prefixo, mesmo `error_kind`).
- **A3 (achado com ≥ 2 estratégias).** css: `button`/`[role=button]` visível com texto exato Pular/Skip num contêiner
  que mostra um contador `^\s*\d+\s*/\s*\d+\s*$` ou tem um botão Avançar/Next. aria: o mesmo botão pela árvore ARIA,
  nome exato. Teclado: Escape, só com o tour detectado e o botão sem receber o clique. Nada além disso é clicado, e só
  pelo `flow_click` (D9).
- **A4.** `calls.jsonl` grava `strategies.tour_skip`; log `info` quando um tour é fechado e `warn` com a descrição curta
  do elemento no ponto do clique quando um alvo fica coberto (sem URL nem IDs).
- **A5.** Sem tour, nada muda: nenhum clique a mais, e os testes que existiam passam.
- **A6.** Sem dependência nova; contratos de erro iguais.

## Decisões

- **D1. Achado por texto e role, nunca por classe.** A marcação real nunca foi vista. O css exige o texto exato do botão
  e um sinal do tour no mesmo contêiner (até 6 níveis acima, sem passar do `body`): o contador ou o Avançar/Next.
- **D2. O ARIA só vale com um sinal do tour na página.** Um botão chamado exatamente "Pular" ou "Skip" sozinho não é
  tour; o fallback ARIA só é aceito quando a página mostra um contador ou um Avançar/Next visível. A ordem é css →
  árvore ARIA (consulta por nome exato) → sinais, então sem tour o custo é uma avaliação JS e uma consulta ARIA.
- **D3. Onde fica.** Proativo no início do `prepare` (`prepare_composer`), logo depois do `login_check`: é o primeiro
  ponto com a página aberta e antes de qualquer clique. Reativo dentro de `flow_click`, a cada 10 leituras com o alvo
  achado e coberto (≈ 0,6–1 s), para não somar uma avaliação a cada leitura de 50 ms. O tempo gasto pulando o tour
  não conta no prazo do clique, como o trajeto do cursor.
- **D4. "2 tentativas por chamada" = por clique.** O brief diz que o alvo ainda coberto "depois disso" devolve o
  `coberto`; isso descreve uma espera de clique. O limite é local a cada `flow_click` (`TourWatch`), sem estado novo na
  sessão. Cada chamada continua limitada: cada clique tenta no máximo 2 vezes.
- **D5. Escape é fallback.** Só depois de 2 s sem o "Pular" receber o clique; grava `strategies.tour_skip = "key"`. Num
  tour que aparece com o painel de mídia aberto, o Escape também pode fechar o painel (no fixture fecha); o clique
  seguinte então falha com `não encontrado`, e não com sucesso falso.
- **D6. Módulo novo em subdiretório.** `src/flow/selectors.rs` passaria de 800 linhas e `src/flow/` já tem 7 arquivos.
  O tour, sua dispensa e a descrição do ponto coberto ficam em `src/flow/selectors/cover.rs` (submódulo de
  `selectors.rs`, sem mover o arquivo). A recursão `flow_click` → `dismiss_tour` → `flow_click` usa `Box::pin`;
  `dismiss_tour` nunca procura tour enquanto clica o próprio "Pular".
- **D7. Fixture.** `fake-flow.html` ganha `tour=<ms>` (depois da carga, ou do primeiro clique no "+" com
  `tour_on=add`, para o caso "no meio da chamada" sem depender de tempo) e `tour_skip=0` ("Pular" com
  `pointer-events: none`). Camada `position: fixed; inset: 0` e popover com contador, texto, "Avançar" (sobe até `5 / 5`
  e o último fecha) e "Pular"; Escape fecha.

## TDD

Comando (Xvfb `:94`; build sob `systemd-run`):

```bash
DISPLAY=:94 cargo test --locked --test flow -- --ignored --skip live_ --test-threads=1 tour
```

Testes novos em `tests/flow/human.rs`:

| Teste | Fixture | Cobre |
| --- | --- | --- |
| `an_onboarding_tour_on_the_page_is_skipped_before_the_first_click` | `mode=ok&tour=0` | A1, A3 (css), A4: o primeiro clique é "Pular", um só, nenhum "Avançar"; `tour_skip = "css"`; um envio |
| `a_tour_that_appears_over_the_upload_button_is_skipped_and_the_upload_goes_on` | `mode=ok&tour=0&tour_on=add`, 1 referência | A2: "Pular" antes do "Fazer upload", 1 chip enviado |
| `a_tour_whose_skip_button_ignores_the_pointer_is_closed_with_escape` | `mode=ok&tour=0&tour_skip=0` | A3 (teclado): nenhum clique em "Pular"/"Avançar", `tour_skip = "key"` |
| `without_a_tour_no_extra_click_is_made` | `mode=ok` | A5: nenhum clique em Pular/Skip/Avançar/Next, sem `strategies.tour_skip` |

Unit em `src/flow/selectors/cover.rs`: estratégias css e ARIA exata, descrição do ponto sem texto, `TourWatch` (a cada
10 leituras, no máximo 2, nunca no próprio "Pular"). `every_target_has_css_and_aria_strategies` passa a cobrir
`tour_skip`.

**Vermelho** (código antigo, fixture e testes novos), `exit=101`:

```
a_tour_that_appears_over_the_upload_button_is_skipped_and_the_upload_goes_on ... FAILED
  elemento `upload` coberto ou em animação no Flow: o clique não chegaria nele
a_tour_whose_skip_button_ignores_the_pointer_is_closed_with_escape ... FAILED
  elemento `settings` coberto ou em animação no Flow: o clique não chegaria nele
an_onboarding_tour_on_the_page_is_skipped_before_the_first_click ... FAILED
  elemento `settings` coberto ou em animação no Flow: o clique não chegaria nele
without_a_tour_no_extra_click_is_made ... ok
test result: FAILED. 1 passed; 3 failed; 0 ignored; 0 measured; 47 filtered out
```

O vermelho reproduz a mensagem da chamada real (`upload` coberto).

**Verde** (com a correção):

- filtro `tour`: `4 passed; 0 failed` (`exit=0`);
- suíte inteira do Flow com Chrome (`--test flow -- --include-ignored --skip live_ --test-threads=1`):
  `51 passed; 0 failed` (`exit=0`, 575 s);
- unit `cargo test --locked --bin azam-images-bridge flow::`: `43 passed; 0 failed`;
- `cargo fmt --check` limpo; `cargo clippy --locked --all-targets` (padrão, `--all-features` e
  `--no-default-features`) `-- -D warnings` limpo.

## Arquivos

`src/flow/selectors.rs` (`Target::TourSkip`, gancho reativo em `flow_click`), `src/flow/selectors/cover.rs` (novo),
`src/flow/generate.rs` (chamada proativa em `prepare_composer`), `tests/fixtures/fake-flow.html`, `tests/flow/human.rs`,
`docs/flow-element-map.md`, `docs/testing.md`, `docs/README.md`, `CHANGELOG.md`.

## Riscos e pendências

- A marcação real do tour nunca foi vista. Se o "Pular" não for `button`/`[role=button]`, ou se o contador e o
  Avançar ficarem a mais de 6 níveis dele, o css não acha; o ARIA (nome exato com sinal na página) é a rede. Se nada
  achar, o erro `coberto` de sempre sai, agora com o `warn` do elemento no ponto: é a evidência para o próximo ajuste.
  Capturar a marcação real (fora do `<main>`) quando o tour aparecer de novo.
- O menu do bloco (`tile_menu`, `open_tile_menu`) tem laço próprio e não procura o tour; o tour costuma aparecer na
  carga, e o proativo cobre esse caso.

## Fora desta tarefa

Gate completo (`scripts/gate.sh`, incluindo a cobertura por arquivo), commit/PR e `scripts/install.sh` (o binário em
uso pelo nycode continua o antigo até a instalação).
