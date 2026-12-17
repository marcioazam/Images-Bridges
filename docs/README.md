# Documentação do azam-images-bridge

Índice de tudo que vive em `docs/`. Arquivos de raiz (`README.md`, `AGENTS.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `SUPPORT.md`, `CHANGELOG.md`, `LICENSE`, `NOTICE`) ficam na raiz do repositório.

## Documentos mantidos

| Documento | Tipo | Conteúdo |
|---|---|---|
| [product/prd.md](product/prd.md) | PRD | Problema, usuário, objetivos, requisitos, métricas, riscos |
| [architecture.md](architecture.md) | Explicação/referência | Fluxo ponta a ponta, mapa de módulos, estado em disco, fronteiras de confiança |
| [testing.md](testing.md) | How-to | Camadas de teste, comandos, gate, TDD, regras de nome |
| [operations.md](operations.md) | How-to operacional | Instalação, login, atualização, rollback, troubleshooting por `error_kind` |
| [chatgpt-element-map.md](chatgpt-element-map.md) | Referência | Mapa de elementos do ChatGPT com cadeia css→aria→teclado e receitas da UI real |
| [flow-element-map.md](flow-element-map.md) | Referência | Mapa de elementos e opções do Google Flow (NanoBanana): painel, grade, referências, download |
| [decisions/](decisions/README.md) | ADRs (MADR 4.0.0) | Registro append-only de decisões de arquitetura |

## Registros datados (append-only, histórico de trabalho)

Não são movidos nem editados retrocativamente: são citados em `src/chatgpt/selectors.rs`, na unit systemd e em notas externas.

| Registro | Sobre |
|---|---|
| [2026-11-25-azam-images-bridge.md](2026-11-25-azam-images-bridge.md) | Construção do v0.1.0: plano, spike de seletores, bugs (HTTP/1.0 DevTools, logout do perfil), gates 1–3 |
| [2026-11-25-sota-bridge.md](2026-11-25-sota-bridge.md) | Evolução SOTA: observabilidade, mapa de elementos, correção do composer, opções, gate live com ledger de gerações |
| [2026-11-26-repo-harness.md](2026-11-26-repo-harness.md) | Harness do repositório e do GitHub: gate único, CI, arquivos de comunidade |
| [2026-12-11-nanobanana-flow.md](2026-12-11-nanobanana-flow.md) | Provedor NanoBanana (Google Flow): mapa da UI, tools, prompts, harness do nycode, E2E e ledger |
| [2026-12-11-nanobanana-humano-desempenho.md](2026-12-11-nanobanana-humano-desempenho.md) | NanoBanana mais rápido e com interação de pessoa: cursor humano, roda do mouse, aviso de download e sessão quente |
| [2026-12-15-nanobanana-bloco-na-fila.md](2026-12-15-nanobanana-bloco-na-fila.md) | NanoBanana: bloco "Na fila" conta como pendente e o status sai do bloco, não do prompt (bug `no_image` após 7–8 s) |
| [2026-12-15-teste-fechamento-ocioso.md](2026-12-15-teste-fechamento-ocioso.md) | Teste instável do fechamento ocioso (`warm::the_browser_closes_after_the_idle_time…`): espera limitada pelo apagar do estado |
| [2026-12-16-nanobanana-tour-do-flow.md](2026-12-16-nanobanana-tour-do-flow.md) | NanoBanana: o tour de boas-vindas do Flow tomava o ponteiro da página inteira (`element_not_found` "coberto"); agora é pulado (`tour_skip`) |
| [2026-12-16-nanobanana-modal-do-flow.md](2026-12-16-nanobanana-modal-do-flow.md) | NanoBanana: o modal de anúncio "A more powerful Flow" bloqueava toda chamada (`add_menu` "coberto"); agora é fechado só com Escape (`modal_dismiss`), e os artefatos ganham `overlays.html` |
| [2026-12-16-nanobanana-flow-redesenhado.md](2026-12-16-nanobanana-flow-redesenhado.md) | NanoBanana: o Flow trocou o compositor pelo do agente (`settings` sumiu); etapa 1, só leitura: `check_ui` não aborta, lê o diálogo do agente (`agent`, `probe_commands`) e a geração ganha uma dica |
| [2026-12-17-nanobanana-flow-agente-imagem.md](2026-12-17-nanobanana-flow-agente-imagem.md) | NanoBanana, etapa 2: geração no compositor do agente pelo comando direto `/image` ("Padrões de imagem", prompt literal, sem confirmar pelo agente, transcrição); `check_ui` lê o sub-painel |

## Evidência

`docs/evidence/` guarda saídas dos gates e probes (não é documentação de leitura): `gate-*.log` (gate do v0.1.0), `gate3/` e `gate2.hA4kJ5/` (árvores e logs do gate final), `sota/` (evidência do gate SOTA: live, E2E, mapa, report).
