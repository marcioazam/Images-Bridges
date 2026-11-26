# Política de segurança

O azam-images-bridge roda localmente, como o usuário que o inicia, e dirige um Chrome com uma sessão **logada** do
ChatGPT. Quem controla o processo, o perfil ou os arquivos desse usuário controla a sessão; o projeto não tem sandbox
própria.

## Modelo de ameaça

- **Fronteira de confiança:** a entrada da tool MCP (`generate_image`, `bridge_status`) vem de um modelo de linguagem e
  é tratada como não confiável. Toda opção é validada antes de pegar o lock do perfil ou abrir o Chrome: limites de
  tamanho, `reference_images` e `output_dir` só sob `$HOME` ou `/tmp` (sem `..`), `conversation_url` só
  `https://chatgpt.com/c/<id>`, `AZAM_IMAGES_URL` só chatgpt.com (https) ou `http://127.0.0.1:<porta>` (fixture).
- **Dados sensíveis em disco:** o perfil do Chrome (cookies da conta), `out/` (imagens) e `artifacts/<call_id>/`
  (screenshot e DOM da conversa) ficam em diretórios 0700 com arquivos 0600; artefatos têm retenção de 50 chamadas.
  Logs guardam hash, tamanho e os 80 primeiros caracteres do prompt (inteiro só com `RUST_LOG=debug`).
- **Rede:** nada sai da máquina além do próprio Chrome falando com o chatgpt.com, a menos que
  `OTEL_EXPORTER_OTLP_ENDPOINT` seja definido.
- **Supply chain:** `Cargo.lock` versionado e instalação com `--locked`; `cargo deny` (advisories, licenças, fontes),
  gitleaks, actionlint e zizmor no gate; actions fixadas por SHA; Dependabot semanal.
- **Termos de uso:** automatizar o ChatGPT web viola os termos da OpenAI e pode suspender a conta. É um risco aceito
  pelo dono, não uma vulnerabilidade ([ADR 0009](docs/decisions/0009-risco-tos-aceito-uso-sob-demanda.md)).

## Versões com suporte

Só a `main`.

## Como reportar

O repositório é privado. Reporte ao mantenedor, [@marcioazam](https://github.com/marcioazam), pelo e-mail dos
commits, nunca em issue. Inclua descrição e impacto, passos ou prova de conceito, commit afetado e mitigação conhecida.
Meta (um mantenedor, sem garantia): confirmação em 7 dias, avaliação em 14.

## Fora de escopo

- Ataques que exigem escrita prévia nos arquivos do usuário (`~/.local/share/azam-images-bridge/`, `~/.nycode/`,
  shell, variáveis de ambiente).
- Prompt injection vinda do conteúdo gerado pelo ChatGPT ou do cliente MCP, fora das validações acima.
- Suspensão da conta OpenAI por automação (risco aceito).
- Falhas do Chrome, do chatgpt.com ou de outro terceiro: reporte a eles.
