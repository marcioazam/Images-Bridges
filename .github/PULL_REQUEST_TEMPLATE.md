## O que muda e por quê

<!-- Uma ou duas frases. Ligue a issue: Closes #123. Registro em docs/: docs/AAAA-MM-DD-<tema>.md -->

## Risco

- [ ] Normal
- [ ] Alto (contrato MCP incompatível, validação de entrada, dados em disco, perfil/sessão do Chrome, CI ou supply chain): descreva fronteira de confiança e rollback abaixo

## Evidência

- [ ] Bug fix: teste que falha antes (vermelho) e passa depois (verde); cole os dois resultados
- [ ] `scripts/gate.sh`: <!-- exit e última linha de cada estágio -->
- [ ] Gerações reais (`live_`) usadas: <!-- 0, ou quantas e a autorização -->
- [ ] Checks não rodados ou só no CI: <!-- lista, ou "nenhum" -->

## Risco residual e rollback

<!-- O que ainda pode dar errado e como desfazer. "Nenhum" é válido. -->

## Checklist

- [ ] Docs atualizadas onde comportamento, configuração ou contrato mudou (README, docs/, CHANGELOG `[Unreleased]`)
- [ ] Decisão de arquitetura nova tem ADR em docs/decisions/
- [ ] Sem segredos, cookies, IDs de conversa ou caminhos pessoais no diff (gitleaks no gate e no CI)
- [ ] Dependência nova justificada, licença em `deny.toml`, `Cargo.lock` revisado
- [ ] Workflows: actions por SHA, `permissions` mínimas, nada de `${{ }}` não confiável em `run:`
- [ ] Mudança incompatível marcada com `!` no título
- [ ] Assistência de IA declarada (`Co-Authored-By:` ou aqui), se houver
