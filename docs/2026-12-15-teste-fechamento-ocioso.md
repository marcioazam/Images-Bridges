# Teste instável do fechamento ocioso: registro de trabalho (2026-12-15)

Branch `fix/flow-queued-tile` (PR #12). Só o teste muda; `src/` fica como está. Nenhuma geração real, teste `live_` ou
`login` rodou: só o fixture local ([ADR 0009](decisions/0009-risco-tos-aceito-uso-sob-demanda.md)).
Ledger de gerações reais desta tarefa: nenhuma.

## Sintoma

No PR #12 o job `coverage` do CI falhou (run 49484116507, job 152334557986) em
`warm::the_browser_closes_after_the_idle_time_with_the_client_alive`, que já existia antes do PR:

```
MEASURE idle close (2 s limit): Chrome gone 2.23365543s after the call
thread '...' panicked at tests/flow/warm.rs:207:5:
the closer erased the state
```

Os 4 testes novos do PR passaram e `scripts/gate.sh` local passou no mesmo head.

## Causa

`close_warm` (`src/browser/warm.rs`) faz três passos, nesta ordem: encerra o grupo do Chrome, roda `sweep_profile` e só
então chama `erase_state`. O teste esperava só `!browser_is_open` (nenhum processo com o perfil no argv) e logo
afirmava `!state_file.exists()`, sem esperar. Sob `llvm-cov` no runner, o intervalo entre "os processos sumiram" e "o
estado foi apagado" ficou visível.

A ordem do produto fica: o estado nomeia o PID até ele morrer, então apagá-lo antes deixaria um Chrome vivo sem dono
registrado se o fechamento falhasse no meio.

## Contrato do teste

- **Antigo:** o estado está apagado no instante em que nenhum processo do perfil aparece.
- **Novo:** o estado está apagado em até 5 s depois que o Chrome some (`wait_until`, o mesmo limite de
  `assert_no_process_with`), e o fechador continua obrigado a apagá-lo. Mantidos: a espera pelo fechamento do Chrome,
  o `took` e a linha `MEASURE`; nenhuma outra asserção mudou.

## Varredura em `tests/`

Nenhum outro teste afirma um efeito do fechador em segundo plano (idle closer) junto com um passo anterior dele. As
demais asserções de estado vêm depois de chamadas síncronas (a falha e o fechamento por `AZAM_IMAGES_FLOW_IDLE_SECONDS=0`
fecham dentro da chamada), de `drop(client)` (que espera o `serve` sair) ou de `wait_until` que já inclui o estado
(`an_idle_serve_closes_an_expired_browser_…`). O cancelamento (`a_cancel_erases_the_state_…`) também fecha dentro da
chamada; não foi alterado.

## Evidência

Comando focado (Xvfb `:94` do serviço do usuário):

```bash
DISPLAY=:94 AZAM_IMAGES_DISPLAY=:94 systemd-run --user --scope --slice=build.slice --quiet --collect -- \
  cargo test --locked --all-features --test flow -- --ignored --skip live_ --test-threads=1 --nocapture \
  warm::the_browser_closes_after_the_idle_time_with_the_client_alive
```

**Vermelho (determinístico).** `std::thread::sleep(500 ms)` temporário antes de `erase_state(paths)` em `close_warm`,
teste antigo:

```
MEASURE idle close (2 s limit): Chrome gone 3.017240952s after the call
thread '...' panicked at tests/flow/warm.rs:207:5:
the closer erased the state
test result: FAILED. 0 passed; 1 failed
```

**Verde com o sleep** (teste novo): `MEASURE … Chrome gone 2.13370773s after the call` e
`test result: ok. 1 passed; 0 failed`.

**Verde sem o sleep** (sleep removido, `git diff --stat -- src/` vazio): `MEASURE … Chrome gone 2.664532457s after the
call` e `test result: ok. 1 passed`. O módulo inteiro (`… --test-threads=1 warm::`): `12 passed; 0 failed`.
