# NanoBanana: bloco "Na fila" e status fora do prompt: registro de trabalho (2026-12-15)

Pedido do dono (bug com evidência real). Branch `fix/flow-queued-tile`, base `main`. Provedor: NanoBanana (Google Flow).
Nenhuma geração real, teste `live_` ou `login` rodou nesta tarefa: só o fixture local ([ADR 0009](decisions/0009-risco-tos-aceito-uso-sob-demanda.md)).
Ledger de gerações reais desta tarefa: nenhuma.

## Defeito

4 chamadas de `generate_image_nanobanana` (2026-12-14T22:43Z a 2026-12-15T05:03Z) devolveram `no_image` ("o Flow não
gerou a imagem: a geração terminou sem imagem") depois de 7–8 s em `steps.wait`; uma chamada boa espera 60–100 s.

- **Causa 1:** `grid_state_script` só contava um bloco como pendente se o texto casasse `(\d{1,3})\s?%`. Um bloco "Na
  fila" não tem "N%": o `Tracker` (com `seen` já verdadeiro por um "N%" anterior) chegava a `IDLE_POLLS` e falhava. Os
  mesmos blocos tinham imagem 59 s depois.
- **Causa 2 (irmã):** as regexes de "%" e de falha liam o texto do bloco inteiro, prompt incluído. "10%" no prompt virava
  progresso; "violet" (casa `viol`), "error" ou "policy" virava falha.

Marcação capturada do bloco na fila (sem dados da conta; o prompt é o `.subtitle`):

```html
<flow-image-tile><div class="container">
  <flow-pending-tile class="queued"><div class="container">
    <div class="header"><div class="header-leading queued"><mat-icon>image</mat-icon><div class="header-title">Na fila</div></div></div>
    <div class="footer"><div class="text-content"><div class="subtitle">…prompt…</div></div>
      <div class="cancel-button-wrapper"><button class="cancel-button" aria-label="Cancelar"><mat-icon>close</mat-icon></button></div></div>
  </div></flow-pending-tile>
</div></flow-image-tile>
```

## Aceite

- **A1.** Um bloco na fila conta como pendente (`GridState.pending`), então a espera segue até as imagens ou até o
  `timeout_seconds`. Sinais (≥ 2 estratégias): css (`flow-pending-tile`, `.queued`, `.cancel-button`, `aria-label`
  Cancelar/Cancel) e texto do status ("Na fila", "Queued", "In queue").
- **A2.** O status (porcentagem, fila, falha) sai do bloco menos o `.subtitle` (o prompt).
- **A3.** Texto de falha, snackbar e `error_kind` iguais; os testes que existiam passam sem mudar asserção.

## Decisões

- A leitura mantém a ordem antiga (pronto, `N%`, falha) e acrescenta a fila por último: um bloco com texto de falha nunca
  vira pendente por ter um `flow-pending-tile` ou um botão de cancelar.
- O fixture `fake-flow.html` passa a imitar o bloco pendente real (`flow-pending-tile`, cabeçalho, `.subtitle`,
  "Cancelar") em todos os modos, e ganha o modo `queued` (`queue=<ms>`, padrão 6000): "N%" por 2 s, "Na fila" por `queue`
  ms, depois as imagens. 6 s passa de `IDLE_POLLS` (3 leituras de 1 s).
- Hipótese do fixture: o bloco falho real nunca foi capturado. O fixture o supõe com o texto no `.header-title`. Se o Flow
  real puser a mensagem de falha dentro de `.subtitle`, ela não será lida do bloco (o snackbar continua valendo). Capturar
  um bloco falho quando um aparecer.

## TDD

Comando (Xvfb `:94`; build sob `systemd-run`):

```bash
DISPLAY=:94 cargo test --locked --test flow -- --ignored --skip live_ --test-threads=1 <filtro>
```

Testes novos em `tests/flow/failures.rs`:

| Teste | Fixture | Cobre |
| --- | --- | --- |
| `a_queued_tile_keeps_the_wait_going_until_the_images_arrive` | `queued` | A1: sucesso e `steps.wait` ≥ 7000 ms |
| `a_queue_longer_than_the_call_ends_with_its_timeout` | `queued&queue=120000`, `timeout_seconds` 30 | A1: `timeout`, nunca "terminou sem imagem" |
| `a_queued_tile_is_not_failed_by_words_in_its_prompt` | `queued`, prompt "violet, error e policy" | A2 |
| `a_failed_tile_is_read_from_its_status_not_from_the_prompt` | `fail`, prompt "violet a 10% de azul" | A2 e A3: `no_image` com "Falha na geração", sem o prompt |

Mais a asserção de sinais em `scripts_and_messages` (unit).

**Vermelho** (código antigo, fixture novo):

```
a_queue_longer_than_the_call_ends_with_its_timeout:  left: "no_image"  right: "timeout"
  assertion: o Flow não gerou a imagem: a geração terminou sem imagem
a_queued_tile_keeps_the_wait_going_until_the_images_arrive:  isError: true …
  "o Flow não gerou a imagem: a geração terminou sem imagem" (error_kind no_image)
a_queued_tile_is_not_failed_by_words_in_its_prompt:
  o Flow não gerou a imagem: Na filaum gato violet, error e policy
a_failed_tile_is_read_from_its_status_not_from_the_prompt:  left: "timeout"  right: "no_image"
  (timeout: a geração passou de 30 s: o "10%" do prompt manteve o bloco falho como pendente)
test result: FAILED (3 de 3 no filtro `queue`; 1 de 2 no filtro `a_failed_tile`)
```

**Verde** (com a correção): `cargo test … failures::` → `11 passed; 0 failed`; suíte inteira do Flow com Chrome
(`--test flow -- --ignored --skip live_ --test-threads=1`) → `37 passed; 0 failed`; `scripts_and_messages` (unit) ok;
`cargo clippy --locked --all-targets -- -D warnings` limpo.

## Arquivos

`src/flow/generate.rs` (`grid_state_script`, comentários de `GridState.pending`), `tests/fixtures/fake-flow.html`,
`tests/flow/failures.rs`, `docs/flow-element-map.md`, `docs/testing.md`, `docs/README.md`.

## Fora desta tarefa

Gate completo, commit/PR e `scripts/install.sh` (o binário em uso pelo nycode continua o antigo até a instalação).
