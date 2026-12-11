# Contribuindo

Projeto pessoal e privado de um mantenedor. Este guia vale para o dono, para colaboradores convidados e para agentes
de código (que também seguem o [AGENTS.md](AGENTS.md)).

## A regra

**Entenda o seu código.** Usar IA para escrever é normal; enviar código que você não sabe explicar não é.

## Pré-requisitos

Linux com systemd de usuário, Google Chrome em `/usr/bin/google-chrome`, Xvfb, `rustup` (o
`rust-toolchain.toml` fixa a versão e os componentes) e, para o gate completo, `cargo-llvm-cov`, `cargo-deny`,
`gitleaks`, `actionlint`, `zizmor`, `shellcheck` e `jq`. Opcional: `pre-commit install` para os hooks de
`.pre-commit-config.yaml`.

## Fluxo

1. Abra uma issue (formulário de bug ou feature) quando a mudança não for trivial.
2. Crie uma branch curta a partir da `main` (`feat/…`, `fix/…`, `docs/…`, `chore/…`).
3. Mudança de comportamento: descreva o aceite antes do código num registro `docs/AAAA-MM-DD-<tema>.md`. Decisão de
   arquitetura: um ADR novo em [docs/decisions/](docs/decisions/).
4. Bug fix: TDD obrigatório. Escreva o teste que falha, observe o vermelho, corrija, observe o verde e cole os dois
   resultados no PR.
5. Rode o gate uma vez antes do commit:

   ```bash
   scripts/gate.sh          # static, test, coverage (Chrome em Xvfb) e security
   ```

6. Commits no formato [Conventional Commits](https://www.conventionalcommits.org/pt-br/v1.0.0/)
   (`feat(compose): …`, `fix(attach): …`); mudança incompatível com `!`. Atualize `CHANGELOG.md` em `[Unreleased]`.
7. Abra o PR com o template preenchido. A `main` só aceita PR com squash e os checks `static`, `test`, `coverage` e
   `security` verdes.

## Regras do repositório

- Nunca rode os testes `live_` (geração real no ChatGPT) sem decisão explícita do dono: gastam a conta logada e a
  automação viola os termos da OpenAI ([ADR 0009](docs/decisions/0009-risco-tos-aceito-uso-sob-demanda.md)). O CI nunca os roda.
- Nada de segredo, cookie, `chrome-profile/`, prompt real ou DOM com dados de conversa no repositório: o gitleaks roda
  no gate e no CI. Artefatos em `docs/evidence/` passam por revisão e têm IDs sensíveis zerados.
- Limites de estrutura: cada arquivo de código ≤ 800 linhas, ≤ 7 arquivos de código por diretório. `src/browser/`,
  `src/chatgpt/`, `src/flow/`, `src/telemetry/`, `tests/contract/` e `tests/flow/` estão em 7 arquivos: um arquivo novo
  ali exige um subdiretório.
- Cobertura ≥ 80% de linhas por arquivo de `src/`, medida com a suíte de fixture.
- Dependência nova: justificada no PR, licença na allowlist de `deny.toml`, `Cargo.lock` atualizado e revisado.
- Código de terceiros entra com origem, commit e licença no `NOTICE`.
- Seletores do chatgpt.com mudam só com evidência do `map` e teste de fixture vermelho → verde
  ([docs/operations.md](docs/operations.md)).
