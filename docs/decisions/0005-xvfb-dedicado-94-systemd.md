# ADR-0005: Xvfb dedicado `:94` por unit systemd de usuário; DISPLAY herdado ignorado

```yaml
status: accepted
date: 2026-11-25
```

## Context and Problem Statement

O Chrome da automação não pode aparecer no display do usuário nem depender de ele estar logado no desktop. Chrome headless foi rejeitado (mais detectável pelo Cloudflare — pesquisa registrada no SOTA). Fonte: D2 e SOTA-AC3/AC4 do registro `docs/2026-11-25-sota-bridge.md`.

## Considered Options

- Xvfb dedicado `:94` gerenciado por unit systemd de usuário, display herdado sempre ignorado.
- Headless (`--headless`).
- Usar o `DISPLAY` herdado do processo cliente.

## Decision Outcome

Opção escolhida: **Xvfb dedicado**. `infra/azam-images-bridge-xvfb.service` roda `Xvfb :94 -screen 0 1280x800x24 -nolisten tcp` com hardening (`NoNewPrivileges`, `ProtectSystem=strict`, `ProtectHome=yes`, `ReadWritePaths=/tmp`, `UMask=0077`). `serve`, `map` e `bridge_status` usam só `AZAM_IMAGES_DISPLAY` (padrão `:94`), ignorando o `DISPLAY` herdado; se o socket não aceitar conexão em `AZAM_IMAGES_XVFB_WAIT` (1–60 s, padrão 10), há auto-start por `systemctl --user start` apenas para `:94`, e a falha é `xvfb_unavailable` sem lançar Chrome. `login` é a exceção: roda no display do desktop (a sessão humana precisa ser visível).

Consequências boas: Chrome sempre invisível e reproduzível; erro explícito quando o display não sobe (inclui o caso de `XDG_RUNTIME_DIR`/D-Bus ausente no processo filho do MCP). Ruins: dependência de systemd --user; um display a mais na máquina.

## Confirmation

Unit instalada e habilitada por `scripts/install.sh` (que roda `systemctl --user enable --now`); `systemd-analyze --user verify` sem achados no gate; testes unit de `src/browser/xvfb.rs` cobrem socket morto → `xvfb_unavailable` em <1 s e `DISPLAY` do comando `:94` mesmo com herdado `:0` (tarefa 6 do registro SOTA).
