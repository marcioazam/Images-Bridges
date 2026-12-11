# ADR-0011: Provedor NanoBanana pelo Google Flow, com tools, perfil e lock próprios

```yaml
status: accepted
date: 2026-12-11
```

## Context and Problem Statement

O dono quer gerar imagens também com o NanoBanana (família Gemini Image) e manter o GPT. O NanoBanana não tem uma
tela de "Create image" no ChatGPT: ele roda no Google Flow (`flow.google.com/project/<id>`), uma SPA Angular com
painel de configurações (modelo, proporção, resolução, raciocínio, quantidade), grade virtualizada de blocos,
upload de referências com diálogo de direitos e download por menu (original, upscale 2K/4K). O repositório é
público, então o ID do projeto não pode ficar no código. O contrato do GPT (`generate_image`, `bridge_status`,
prefixos de erro, `error_kind`) é consumido pelo nycode e não pode mudar. Mapa e evidência:
[flow-element-map.md](../flow-element-map.md), [registro 2026-12-11](../2026-12-11-nanobanana-flow.md).

## Considered Options

- Um parâmetro `provider` em `generate_image`, que passa a aceitar as opções dos dois serviços.
- Tools novas no mesmo servidor (`generate_image_nanobanana`, `nanobanana_status`), com perfil Chrome e lock
  próprios e a URL do projeto só por variável de ambiente.
- Um segundo servidor MCP (binário separado) para o Flow.

## Decision Outcome

Opção escolhida: **a segunda**.

- Cada provedor tem schemas honestos: o enum de proporções e as opções do Flow não poluem o GPT, e o modelo cliente
  não precisa saber que opção vale para qual serviço.
- `flow-profile/` e `flow-profile.lock` (mesmo `AZAM_IMAGES_HOME`, mesmo `out/`) isolam os cookies do Google dos do
  ChatGPT. Uma geração de cada provedor pode rodar ao mesmo tempo; duas do mesmo provedor fazem fila (ADR 0004).
- `AZAM_IMAGES_FLOW_URL` aceita só `https://flow.google.com/project/<id>` (até 64 caracteres alfanuméricos e `-`) ou o
  fixture em `http://127.0.0.1:<porta>`. Valor fora disso impede o `serve` de subir. Sem a variável, a tool falha com
  `validation` antes do lock e do Chrome. Login: `azam-images-bridge login --nanobanana`.
- Opção que o modelo escolhido não tem (resolução fora do NB3, raciocínio fora do NB3 e do 2.1) é erro de
  validação, nunca ignorada. Depois de aplicar, o fluxo relê o painel e falha se o Flow não aceitou o valor.
- Imagem nova é o `data-media-id` que não estava na linha de base, que é a grade no topo com duas leituras iguais a 700 ms.
  Também não pode ser upload da própria chamada; as referências sobem com nome único `ref-<n>-<8hex>`, porque o bloco do upload
  usa o nome do arquivo como título.
- Envio pela regra do ADR 0007: clique confiável e um único Enter depois de 2,5 s sem sinal. Os sinais são composer vazio,
  bloco pendente novo ou id novo. Depois de qualquer sinal, nunca reenvia.
- A espera termina com a quantidade pedida, com um lote parcial após 3 leituras paradas, com texto de falha (bloco ou
  snackbar) ou com 45 s sem nenhum bloco.
- Download pelo menu do bloco. Os eventos `Browser.downloadProgress` vêm do CDP. Sem menu, o original vem da imagem
  que a página mostra com o sufixo `=s0`; o upscale 2K/4K exige o menu.
- Os prompts MCP (`nanobanana_image`, `nanobanana_edit`, `chatgpt_image`) levam o modelo cliente a uma chamada bem
  escrita, no padrão publicado pelo Google.

Boas:

- O contrato do GPT ficou intacto. Os testes de contrato do GPT só ganharam as duas tools novas na contagem.
- O ID do projeto vive só no `mcp.json` local.
- Cada elemento tem css e aria (ADR 0006), e a seleção de modelo, proporção e grupos é conferida pelo estado do
  painel.

Ruins:

- O nome do span OTLP continua `tools/call generate_image`, porque `info_span!` exige literal. A tool real vai em
  `gen_ai.tool.name` e no campo `tool` de `calls.jsonl`.
- Os termos próprios do Flow não foram lidos. A automação segue o risco aceito no ADR 0009, com a mesma regra de uma
  chamada por pedido.
- O Flow conta cotas diárias por modelo. Uma falha por filtro de segurança não conta.

## Confirmation

- Testes de contrato em `tests/flow/`, com fixture `tests/fixtures/fake-flow.html` e contagem de envios em `/__sent`:
  - `basic.rs`: schemas, prompts, validação sem Chrome, URL ausente ou estrangeira.
  - `generate.rs`: as configurações conferidas no payload enviado, referências com diálogo e "Incluir no comando",
    um único Enter, página surda sem envio, upscales.
  - `failures.rs`: login, falha de bloco e de snackbar, lote parcial, fallback sem menu, drift de css, cancelamento.
  - `status.rs`: `check_ui` só leitura e perfil ocupado sem tocar no lock do GPT.
- `tests/live.rs::live_nanobanana_*` (manual, ledger) e a geração real registrada no ledger do registro da tarefa.
