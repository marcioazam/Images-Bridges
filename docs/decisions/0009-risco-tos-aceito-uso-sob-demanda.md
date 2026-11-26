# ADR-0009: Risco de ToS aceito: uso sob demanda, sem loops, testes live fora do CI

```yaml
status: accepted
date: 2026-11-25
```

## Context and Problem Statement

Os termos da OpenAI proíbem extrair dados do ChatGPT por meios automatizados; automatizar o ChatGPT web pode
suspender a conta do dono. A alternativa sem esse risco é a API paga de imagens, que o dono não quer usar para este
fluxo. Fonte: registro de 2026-11-25 (aviso aceito pelo dono) e README.

## Considered Options

- Não construir; usar a API paga.
- Construir e usar em lote ou em loops de agente.
- Construir, aceitar o risco e limitar o uso a chamadas humanas sob demanda.

## Decision Outcome

Opção escolhida: **a terceira**, aceita explicitamente pelo dono. Uma chamada por imagem pedida; nada de lote, fila ou
loop; as `instructions` do servidor e a descrição no `mcp.json` dizem isso ao agente. Testes que geram imagem real
(`live_*`, só em `tests/live.rs`) são `#[ignore]`, nunca rodam no gate nem no CI e cada execução manual entra no ledger
do registro da tarefa.

Boas: geração de imagem sem custo de API. Ruins: a conta pode ser suspensa a qualquer momento; o projeto não pode
ser distribuído como produto.

## Confirmation

`src/mcp.rs` (instructions: "UMA chamada por imagem pedida; nunca em loop nem em lote"); `scripts/gate.sh` e o CI
passam `--skip live_`; `AGENTS.md` proíbe gerações reais sem decisão do dono.
