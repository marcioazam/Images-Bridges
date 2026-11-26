# Suporte

| Você quer | Faça |
| --- | --- |
| Diagnosticar uma falha | Siga [docs/operations.md](docs/operations.md) (por `error_kind`), rode `bridge_status` e `azam-images-bridge report`. |
| Reportar um bug | Abra uma issue com o formulário **Bug report**, com o `call_id` e o `error_kind`. |
| Propor uma melhoria | Abra uma issue com o formulário **Feature request**. |
| Reportar uma vulnerabilidade | Siga [SECURITY.md](SECURITY.md). Nunca em issue. |
| Contribuir com código | Leia [CONTRIBUTING.md](CONTRIBUTING.md). |

Antes de colar logs ou artefatos, remova o prompt, a URL da conversa, cookies, tokens e dados pessoais: os artefatos
de erro contêm o DOM da conversa.

Projeto de um mantenedor, privado e de uso pessoal: resposta por melhor esforço, sem prazo. Só a `main` tem suporte.

## Sem suporte

- Mudanças no chatgpt.com que o mapa de elementos ainda não cobre: rode `azam-images-bridge map` e abra uma issue com
  a saída (procedimento em [docs/operations.md](docs/operations.md)).
- Suspensão da conta OpenAI por automação (risco aceito, ver [ADR 0009](docs/decisions/0009-risco-tos-aceito-uso-sob-demanda.md)).
- Sistemas que não sejam Linux com systemd de usuário, Xvfb e Google Chrome.
