# ADR-0001: Registrar decisões em ADR MADR

```yaml
status: accepted
date: 2026-11-26
```

## Context and Problem Statement

O projeto acumulou decisões relevantes (stack, automação de navegador, observabilidade, risco de ToS) dentro de registros datados de trabalho, que são append-only e misturam plano, evidência e decisão. Sem um índice próprio, uma decisão duradoura fica impossível de achar e de citar.

## Considered Options

- ADRs em MADR 4.0.0 em `docs/decisions/NNNN-titulo-com-hifens.md`.
- Manter decisões só nos registros datados.
- Um único documento "DECISÕES.md".

## Decision Outcome

Opção escolhida: **ADRs MADR 4.0.0**, porque é o formato padrão dos repositórios do dono (ver `documentation.md` dos engineering-standards), append-only, um arquivo por decisão com status e data da decisão real.

Consequências boas: histórico imutável, supersession explícita, citação estável (`docs/decisions/`). Ruins: mais arquivos; exige disciplina de nunca reescrever.

## Confirmation

Este diretório existe, com índice em [README.md](README.md) e ADRs no formato MADR 4.0.0; referência citada a partir do README/AGENTS da raiz.
