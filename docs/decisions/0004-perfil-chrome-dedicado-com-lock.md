# ADR-0004: Perfil Chrome dedicado + lock de perfil (uma geração por vez)

```yaml
status: accepted
date: 2026-11-25
```

## Context and Problem Statement

A automação usa uma conta ChatGPT logada. Dois Chromes no mesmo perfil corrompem o perfil e duplicam gerações; usar o perfil do usuário ou o da martha-voz misturaria sessões e locks. Fonte: D3 do registro de 2026-11-25 e AC5/SOTA-AC5.

## Considered Options

- Perfil próprio dedicado + flock em `profile.lock`, com espera dentro do `timeout_seconds`.
- Perfil efêmero por chamada (login por chamada seria necessário — inviável).
- Compartilhar o perfil/lock da martha-voz.

## Decision Outcome

Opção escolhida: **perfil dedicado** em `~/.local/share/azam-images-bridge/chrome-profile` (dirs 0700) com flock `profile.lock`. Uma segunda chamada espera o lock dentro do seu `timeout_seconds` e, esgotado, falha com `ocupado` (`error_kind=busy`); nunca dois Chromes no perfil. Não toca o perfil da martha-voz. Chrome é lançado por chamada e encerrado ao fim (sem Chrome ocioso; custo de alguns segundos por chamada).

Consequências boas: gerações serializadas e isoladas; o login humano (`azam-images-bridge login`) persiste no perfil. Ruins: chamadas concorrentes enfileiram e podem estourar o timeout; o encerramento do Chrome exigiu cuidado (SIGTERM só ao líder até 10 s, depois SIGKILL no grupo) porque matar o network service antes da gravação deslogava o perfil — bug registrado com TDD no registro de 2026-11-25.

## Confirmation

Testes de contrato exercitam concorrência (segunda chamada espera/falha com `busy`) e a ausência de Chrome restante no perfil temporário; o gate SOTA terminou com `pgrep` do perfil vazio e a sessão ainda logada após gerações seguidas (`docs/2026-11-25-azam-images-bridge.md`, gate 2/3).
