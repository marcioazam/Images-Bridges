# ADR-0007: Envio confiável: confirma por sinal e nunca reenvia

```yaml
status: accepted
date: 2026-11-25
```

## Context and Problem Statement

Em 2026-11-25, 4 de 6 chamadas reais falharam com "o ChatGPT não aceitou a mensagem: o composer ainda contém o texto"
(~12 s, prompts de várias linhas). A causa, observada no artefato `01a214d7…`: o clique no Send usava um ponto medido
enquanto o composer crescia, caía no texto e nada era enviado; e a limpeza do composer apagava a pílula
`Create image`. Um reenvio às cegas arrisca gerar duas imagens (duas mensagens na conta). Fonte: registro SOTA,
Decisões da tarefa 8 e 9.

## Considered Options

- Clicar uma vez e checar só o composer vazio (v0.1.0).
- Repetir clique/Enter até o composer esvaziar.
- Clicar num ponto estável, confirmar por qualquer sinal independente, um único Enter de fallback, nunca reenviar.

## Decision Outcome

Opção escolhida: **a terceira**. Send habilitado em até 5 s (senão `send_disabled`); duas leituras iguais do ponto a
cada 150 ms e `elementFromPoint(...).closest('button')` no Send antes do clique; envio confirmado por qualquer sinal
(composer vazio, URL `/c/` nova, botão Stop ou turno do usuário novo); sem sinal 2,5 s após o clique, Enter **uma**
vez; 20 s no total. Depois de qualquer sinal o fluxo nunca reenvia. Falhas classificadas: `send_disabled`,
`send_ignored`, `composer_stuck`. O rascunho é limpo com Ctrl+A + Backspace antes de `create_image`, e o texto é
digitado no fim (Ctrl+End + `Input.insertText`) para preservar a pílula.

Boas: a falha dominante sumiu (7 gerações reais seguidas OK no gate live). Ruins: um Send achado só pela árvore ARIA e
ignorado vira `composer_stuck` em vez de `send_ignored` (limite conhecido).

## Confirmation

Unit `compose.rs::classify_submit_confirms_on_any_single_signal` e `::never_resends_once_a_signal_appeared`; fixture
`tests/contract/send.rs` (`ignored_click_falls_back_to_enter`, `long_prompt_with_pill_and_a_moving_send_generates_an_image`,
`send_that_never_enables_is_classified_send_disabled`) com contagem de envios do servidor de teste (`/__sent`).
