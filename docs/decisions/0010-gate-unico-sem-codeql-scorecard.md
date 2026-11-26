# ADR-0010: Gate único local = CI; sem CodeQL, Scorecard e dependency-review em repo privado

```yaml
status: accepted
date: 2026-11-26
```

## Context and Problem Statement

Até 2026-11-26 o repositório não tinha CI: o gate era uma sequência de comandos rodada à mão (registros de
2026-11-25). O repositório é privado, numa conta pessoal sem GitHub Advanced Security. Fonte: registro
`docs/2026-11-26-repo-harness.md`, decisões D2–D4.

## Considered Options

- Copiar o CI do nycode inteiro (CodeQL, Scorecard, dependency-review, vários workflows).
- Um script de gate versionado, chamado igual no local e no CI, com ferramentas que funcionam em repo privado.
- Continuar sem CI.

## Decision Outcome

Opção escolhida: **a segunda**. `scripts/gate.sh` tem os estágios `static`, `test`, `coverage` e `security`; o
workflow `ci.yml` roda um job por estágio com o mesmo nome, e esses nomes são os checks obrigatórios do ruleset da
`main`. A suíte com Chrome roda uma vez, sob `cargo llvm-cov`, no job `coverage`. Fora: CodeQL (exige licença GHAS em
código privado), OpenSSF Scorecard (só repositórios públicos) e `dependency-review-action` (exige GHAS em privado);
`cargo deny` cobre advisories, licenças, fontes e duplicatas, e o Dependabot cobre alertas e atualizações.

Boas: paridade local/CI, um lugar para mudar o gate, custo de CI previsível. Ruins: sem análise semântica de código
(SAST); se o repositório ficar público, reavaliar CodeQL e Scorecard num ADR novo.

## Confirmation

`.github/workflows/ci.yml` só chama `scripts/gate.sh <estágio>`; `.github/rulesets/main.json` exige `static`,
`test`, `coverage` e `security`.
