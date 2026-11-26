# Harness do repositório e do GitHub — registro de trabalho (2026-11-26)

Tier: T2 (sinais: harness de repositório, CI novo, docs; nenhum código de produção muda). Pedido do dono: "melhorar harness do repositório + repositório no GitHub: README, licença, conduta, outros docs, PRD, ADR, AGENTS.md, regras; melhore a descrição, coloque tags; se baseie no nycode, 100% configurado SOTA".

## Objetivo

Deixar o repositório no padrão do `marcioazam/nycode` (arquivos de comunidade, templates, CI endurecido, regras de agente, ruleset), adaptado a um crate Rust único, privado e de um mantenedor.

## Aceite (observável)

1. Raiz: `README.md` reescrito (o que é, aviso ToS, quickstart, tools, config, docs), `AGENTS.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md` (Contributor Covenant 3.0), `SECURITY.md`, `SUPPORT.md`, `CHANGELOG.md` (Keep a Changelog 1.1.0), `LICENSE` com o copyright do dono além do upstream, `NOTICE` correto para este repositório.
2. `docs/`: índice `docs/README.md`, PRD `docs/product/prd.md`, ADRs MADR 4.0.0 em `docs/decisions/`, `docs/architecture.md`, `docs/testing.md`, `docs/operations.md`. Registros datados existentes ficam onde estão (são citados por código, unit systemd e IA-Brain).
3. Gate único `scripts/gate.sh` usado igual no local e no CI (paridade): fmt, clippy nas duas combinações de features, testes, suíte de fixture com Chrome em Xvfb sob `cargo llvm-cov` com ≥80% por arquivo, limites de estrutura (≤800 linhas, ≤7 arquivos de código por diretório), shellcheck, `cargo deny`, gitleaks, actionlint, zizmor.
4. `.github/`: workflow `ci.yml` (actions por SHA com comentário de versão, `permissions: {}` no topo, `timeout-minutes`, `concurrency`, `persist-credentials: false`, harden-runner), `dependabot.yml` (cargo, github-actions, rust-toolchain; cooldown), `zizmor.yml`, `CODEOWNERS`, `PULL_REQUEST_TEMPLATE.md`, `ISSUE_TEMPLATE/`, `release.yml`, `rulesets/main.json`.
5. Toolchain e higiene: `rust-toolchain.toml`, `deny.toml`, `.editorconfig`, `.gitattributes`, `.pre-commit-config.yaml`, `.gitignore`.
6. GitHub: descrição e tópicos novos; squash-only, apagar branch no merge; labels do template; alertas e atualizações de segurança do Dependabot; ruleset `main` aplicado (se o plano da conta permitir em repo privado).
7. CI verde no PR; gate local verde na head do PR.

## Decisões

- D1 Registros `docs/2026-11-25-*.md` não são movidos: são histórico append-only citado em `src/chatgpt/selectors.rs`, na unit systemd e no IA-Brain; o índice `docs/README.md` aponta para eles.
- D2 Sem CodeQL (repo privado sem licença GHAS; contrato: em código privado usar Semgrep/gitleaks/trivy), sem Scorecard (só repos públicos) e sem `dependency-review-action` (exige GHAS em privado); `cargo deny` cobre advisories, licenças, fontes e duplicatas.
- D3 Testes `live_` (geração real no ChatGPT) nunca rodam no CI: gastam conta logada e violam ToS em automação.
- D4 Fixture e cobertura rodam juntos no mesmo job (`cargo llvm-cov`), para não executar a suíte com Chrome duas vezes.
- D5 Sem `CLAUDE.md`: o nycode já carrega `AGENTS.md`; um segundo arquivo duplicaria regras.
- D6 Contributor Covenant 3.0 (versão atual publicada em contributor-covenant.org/version/3/0, lida 2026-11-26).

## Custo e qualidade (harness-economy)

- Custo por sessão de agente neste repo: `AGENTS.md` sempre carregado (~4 KB). CI: 4 jobs por PR/push; o mais caro é `coverage` (suíte com Chrome, ~7 min local).
- Qualidade comprada: gate reproduzível fora da máquina do dono, supply chain verificada (deny, Dependabot, SHAs), regras explícitas para agentes, ruleset contra push direto na `main`.

## Progresso

- [x] Arquivos de comunidade e AGENTS.md
- [x] Docs (PRD, ADRs 0001–0010, arquitetura, testes, operação). PRD, índices e ADRs 0001–0006 pelo `docs-architect`; o resto no main thread.
- [x] Gate, CI e higiene (main thread: os dois lanes de subagente pararam por cota do Devin, "Reached free model rate limit", sem escrever esses arquivos)
- [x] Configuração do GitHub (descrição, 18 tópicos, squash-only com título/corpo do PR, apagar branch no merge, auto-merge, wiki e projects desligados, labels `type: *`/`dependencies`/`rust`/`github_actions`/`area: selectors`/`ignore-for-release`, alertas e correções de segurança do Dependabot)
- [ ] Gate final e entrega (ruleset depois do primeiro CI verde, para os nomes dos checks existirem)

## Decisões durante a execução

- `.gitattributes` marca `docs/evidence/**` como `linguist-generated` (recolhido no diff do PR) mas **sem** `-diff`: o gitleaks lê `git log -p`, e `-diff` esconderia o conteúdo da evidência do scan.
- `deny.toml`: allowlist mínima do lock atual (Apache-2.0, BSD-3-Clause, CDLA-Permissive-2.0, ISC, MIT, Unicode-3.0); único advisory ignorado é o já aceito RUSTSEC-2026-0543 (chrono via rmcp/schemars); duplicatas só avisam.
- actionlint e gitleaks não estão no `taiki-e/install-action`: `scripts/ci-tools.sh` instala com sha256 (mesmos pins do nycode). cargo-llvm-cov, cargo-deny, zizmor e shellcheck vêm do install-action fixado por SHA.
- Toolchain fixada em `1.100.0` (a local); Dependabot `rust-toolchain` propõe as subidas.
- Labels padrão do GitHub (`bug`, `enhancement`, …) trocadas pelo conjunto `type: *` usado por templates e `release.yml` (nenhuma issue usava as antigas).

## Evidência

- Gate local `scripts/gate.sh all` em 2026-11-26 sobre a árvore de trabalho da branch `chore/repo-harness` (base `974775c`, nenhum arquivo de `src/` ou `tests/` mudou): EXIT=0 em 7 min 04 s. static (fmt, clippy nas duas features, estrutura, `systemd-analyze --user verify`), test (sem default features), coverage (325 testes passaram, 0 falharam, `live_` pulados; menor arquivo `src/browser/process.rs` 81,65% de linhas, todos ≥80%), security (gitleaks do histórico, `cargo deny` ok, actionlint, zizmor sem achados, shellcheck). Log filtrado: `docs/evidence/harness/gate-local-2026-11-26.txt`.
- Links relativos dos `.md` (raiz, `docs/`, `.github/`): 0 quebrados (script ad hoc). YAML/JSON de `.github/` e `.pre-commit-config.yaml`: parse ok.
- Não verificado localmente: o CI no GitHub (endpoints de egress do harden-runner, Xvfb/Chrome do runner, `systemd-analyze` sem sessão de usuário) — confirmado só pelo primeiro run do PR.
