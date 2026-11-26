# ADR-0008: Observabilidade local com OTLP opcional

```yaml
status: accepted
date: 2026-11-25
```

## Context and Problem Statement

Falhas do fluxo web (UI mudou, envio ignorado, sessão expirada) só são diagnosticáveis com o estado da página no
momento do erro. O uso é local e single-user; mandar dados para fora da máquina não pode ser o padrão, e a spec MCP
2026-07-28 depreca o logging por `notifications/message` (SEP-2577). Fonte: registro SOTA, suposições A2, A3, A6, A8.

## Considered Options

- Só `tracing` em stderr.
- Logs e artefatos locais, com OTLP opcional desligado por padrão.
- Backend de observabilidade obrigatório.

## Decision Outcome

Opção escolhida: **local por padrão, OTLP opcional**. Em `$XDG_STATE_HOME/azam-images-bridge/`: `logs/` (uma linha
JSON por passo com `trace_id`, `call_id` UUIDv7, `duration_ms`, `outcome`; retenção 14 dias), `calls.jsonl` (uma linha
por chamada com passos, estratégias, `reasoning_effort`, `error_kind`) e `artifacts/<call_id>/` em todo erro
(screenshot, DOM, `elements.json`, console; 0700/0600, últimos 50). O prompt entra só como sha256, tamanho e início.
A feature `otel` (padrão) exporta spans por OTLP/HTTP apenas com `OTEL_EXPORTER_OTLP_ENDPOINT` ou
`OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`; `OTEL_SDK_DISABLED=true` desliga; `traceparent` em `_meta` vira o pai do span
raiz. TLS do exportador por rustls com ring (sem aws-lc).

Boas: todo erro cita `call_id` e a pasta de artefatos; `report` agrega sem backend. Ruins: artefatos contêm o DOM da
conversa (dados da conta) em disco; binário maior (teto medido: +3 MB sobre o v0.1.0).

## Confirmation

`tests/environment.rs` (linha JSON por passo com `trace_id`), `tests/contract/artifacts.rs` (artefatos, modos,
sufixo do erro), `tests/otel.rs` (coletor OTLP falso: atributos, endpoint, `traceparent`, nenhuma conexão sem
endpoint, `OTEL_SDK_DISABLED`), `tests/report_cli.rs`.
