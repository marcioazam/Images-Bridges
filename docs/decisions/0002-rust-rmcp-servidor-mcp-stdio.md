# ADR-0002: Rust + rmcp, servidor MCP stdio

```yaml
status: accepted
date: 2026-11-25
```

## Context and Problem Statement

O bridge precisa falar MCP com o nycode e controlar um Chrome com baixa latência e processo próprio, sem runtime extra instalado. Data da decisão: D4 do registro de 2026-11-25 (`docs/2026-11-25-azam-images-bridge.md`).

## Considered Options

- Rust com o SDK oficial `rmcp`, transporte stdio.
- TypeScript/Node com o SDK MCP de TS (padrão da martha-voz/nycode).
- Python com websockets/CDP à mão.

## Decision Outcome

Opção escolhida: **Rust + `rmcp` (stdio, features `server`, `macros`, `transport-io`)**, com cópia enxuta de `cdp.rs`/`process.rs` da martha-voz (MIT, derivada do GPTVoice; `NOTICE` no repo). Binário único, sem runtime, mesmo stack de automação já provado na martha-voz; a extração de crate compartilhado fica para depois (questão aberta no [PRD](../product/prd.md)).

Consequências boas: binário único instalado por `scripts/install.sh`; clippy/fmt/llvm-cov como gates nativos. Ruins: duplicação temporária de código com a martha-voz; o fluxo só é testável pela interface pública (sem `lib.rs`).

## Confirmation

`Cargo.toml` declara `rmcp = "3.11.0"` e `publish = false`; `azam-images-bridge serve` responde `initialize`/`tools/list` em stdio — exercido pelos testes de contrato em `tests/contract/` e pelo E2E `nycode -p` do gate SOTA (`docs/evidence/sota/gate-e2e-*.txt`).
