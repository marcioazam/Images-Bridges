# ADR-0003: Dirigir o Chrome por CDP direto, fallback ARIA via `Accessibility.queryAXTree`

```yaml
status: accepted
date: 2026-11-25
```

## Context and Problem Statement

Para resistir a mudanças de UI do chatgpt.com, os elementos precisam de fallback por role/nome (o equivalente ao `getByRole` do Playwright). Surge a opção de adotar Playwright ou outra biblioteca de automação. Fonte: suposição A9 do registro SOTA (`docs/2026-11-25-sota-bridge.md`).

## Considered Options

- CDP direto (WebSocket próprio) + árvore de acessibilidade nativa do Chrome.
- Playwright como dependência (exige Node ou driver embutido).
- Nenhum fallback (só CSS, como no v0.1.0 inicial).

## Decision Outcome

Opção escolhida: **CDP direto, sem Playwright**. `Accessibility.queryAXTree` (nome exato en/pt) e `getFullAXTree` (substring) + `DOM.getBoxModel` dão o mesmo poder do `getByRole` sem Node nem segundo driver; anexos usam `DOM.setFileInputFiles`; entrada usa `Input.insertText`/`Input.dispatchMouseEvent` (clique confiável nas coordenadas — necessário porque o menu Radix do `+` não abre com `el.click()`, observado no spike). Playwright entra na lista de não-objetivos.

Consequências boas: zero dependência de runtime extra; a cadeia css→aria→teclado vive no registro de elementos (ADR-0006). Ruins: implementação própria a manter (`src/browser/cdp.rs`, `src/browser/ax.rs`); cobertura exige Chrome real no Xvfb.

## Confirmation

`src/browser/ax.rs` implementa `queryAXTree`/`getFullAXTree` → `DOM.getBoxModel`; fixture `mode=nocss` conclui uma geração com `strategies.send == "aria"` e `strategies.plus == "aria"` (verificado na tarefa 7 do registro SOTA); não há nenhuma dependência Playwright no `Cargo.toml`.
