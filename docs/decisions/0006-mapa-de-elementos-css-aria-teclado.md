# ADR-0006: Registro de elementos com cadeia css→aria→teclado

```yaml
status: accepted
date: 2026-11-25
```

## Context and Problem Statement

O chatgpt.com muda de DOM com frequência e cada seletor quebrado derruba a geração inteira. Fonte: D7/A9 e SOTA-AC19/AC20 do registro `docs/2026-11-25-sota-bridge.md`.

## Considered Options

- Registro central de elementos, cada um com estratégias ordenadas css → árvore ARIA (role + nome en/pt) → atalho de teclado.
- Seletores CSS únicos espalhados pelo fluxo (estado inicial do v0.1.0).
- Heurísticas de visão computacional/screenshot.

## Decision Outcome

Opção escolhida: **registro de elementos** em `src/chatgpt/selectors.rs` (`element_spec`, 15 elementos do glossário, ≥ 2 estratégias cada). Todas as buscas do fluxo passam por `src/chatgpt/locate.rs`; a primeira estratégia que acha vence, é registrada em `calls.jsonl` (`strategies.<elemento>`) e logada com `warn` quando não é css. Teclado só para `send` (Enter, após 1,5 s) e `new_chat` (Ctrl+Shift+O). Só falha com `element_not_found` quando todas falham — citando elemento e estratégias tentadas. O subcomando `map`/`probe` mapeia a UI sem enviar nada, e `docs/chatgpt-element-map.md` é a referência versionada do mapa.

Consequências boas: a ponte sobrevive a mudanças parciais de UI; o `report` mostra a migração de estratégias (css→aria é sinal de alerta). Ruins: clique via ARIA depende de `DOM.getBoxModel`; atalhos de teclado assumidos não são verificáveis sem agir (`visible: false` no `map`).

## Confirmation

Fixture `mode=nocss` conclui geração com `strategies.send == "aria"` e `strategies.plus == "aria"`; `azam-images-bridge map` imprime JSON por elemento com `strategy`/`visible` (SOTA-AC20, verificado na tarefa 7 e no gate SOTA, `docs/evidence/sota/gate-map.txt`).
