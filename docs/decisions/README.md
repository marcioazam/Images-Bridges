# ADRs — azam-images-bridge

Log append-only de decisões de arquitetura, formato [MADR 4.0.0](https://github.com/adr/madr/releases/tag/4.0.0). Nunca reescreva, mescle ou apague um ADR accepted/rejected: escreva um novo ADR que o substitui, ligue os dois nos dois sentidos e mude só o status do antigo para `superseded by ADR-NNNN`.

## Índice

| ADR | Decisão | Status |
|---|---|---|
| [0001](0001-registrar-decisoes-em-adr-madr.md) | Registrar decisões em ADR MADR | accepted |
| [0002](0002-rust-rmcp-servidor-mcp-stdio.md) | Rust + rmcp, servidor MCP stdio | accepted |
| [0003](0003-cdp-direto-sem-playwright.md) | Dirigir o Chrome por CDP direto, fallback ARIA via `Accessibility.queryAXTree` | accepted |
| [0004](0004-perfil-chrome-dedicado-com-lock.md) | Perfil Chrome dedicado + lock de perfil (uma geração por vez) | accepted |
| [0005](0005-xvfb-dedicado-94-systemd.md) | Xvfb dedicado `:94` por unit systemd de usuário; DISPLAY herdado ignorado | accepted |
| [0006](0006-mapa-de-elementos-css-aria-teclado.md) | Registro de elementos com cadeia css→aria→teclado | accepted |
| [0007](0007-envio-confiavel-nunca-reenvia.md) | Envio confiável: confirma por sinal e nunca reenvia | accepted |
| [0008](0008-observabilidade-local-otlp-opcional.md) | Observabilidade local (logs JSON, calls.jsonl, artefatos) + OTLP opcional | accepted |
| [0009](0009-risco-tos-aceito-uso-sob-demanda.md) | Risco de ToS aceito: uso sob demanda, sem loops, testes live fora do CI | accepted |
| [0010](0010-gate-unico-sem-codeql-scorecard.md) | Gate único local=CI; sem CodeQL/Scorecard/dependency-review em repo privado | accepted |
| [0011](0011-provedor-nanobanana-google-flow.md) | Provedor NanoBanana pelo Google Flow: tools, perfil e lock próprios; URL só por env | accepted |
| [0012](0012-sessao-quente-do-flow.md) | Sessão quente do Chrome no NanoBanana, compartilhada entre processos `serve` | accepted |

## Como escrever um ADR

1. Crie `NNNN-titulo-com-hifens.md` com o próximo número livre (4 dígitos).
2. Cabeçalho YAML: `status` (`proposed` | `accepted` | `rejected` | `deprecated` | `superseded by ADR-NNNN`) e `date` (data real da decisão, AAAA-MM-DD).
3. Seções MADR: **Context and Problem Statement**, **Considered Options**, **Decision Outcome** (opção escolhida + consequências, boas e ruins), **Confirmation** (o teste/check/observação que confirma a decisão — fitness check, não aspiração).
4. Conciso: contexto suficiente para quem não estava na conversa; sem duplicar o manual.
5. Ao aceitar, atualize a tabela acima. Não edite ADRs antigos além do status de supersession.
