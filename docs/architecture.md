# Arquitetura

Visão do sistema como ele é na `main`. Decisões e alternativas ficam nos [ADRs](decisions/README.md); produto no
[PRD](product/prd.md).

## Contexto

```mermaid
flowchart LR
    client["Cliente MCP (nycode)"] -- "stdio JSON-RPC" --> serve["azam-images-bridge serve"]
    serve -- "flock" --> lock[("profile.lock")]
    serve -- "flock" --> flock[("flow-profile.lock")]
    serve -- "spawn + CDP WebSocket" --> chrome["Chrome dedicado<br/>perfil chrome-profile/"]
    serve -- "spawn + CDP WebSocket" --> fchrome["Chrome dedicado<br/>perfil flow-profile/"]
    chrome -- "DISPLAY=:94" --> xvfb["Xvfb :94<br/>(unit systemd de usuário)"]
    fchrome -- "DISPLAY=:94" --> xvfb
    chrome -- "HTTPS" --> chatgpt["chatgpt.com"]
    fchrome -- "HTTPS" --> flow["flow.google.com/project/&lt;id&gt;"]
    serve --> out[("out/ (0600)")]
    serve --> state[("logs/, calls.jsonl,<br/>artifacts/")]
    serve -. "OTLP/HTTP opcional" .-> otel["coletor OTLP"]
```

Um processo `serve` por cliente e dois provedores ([ADR-0011](decisions/0011-provedor-nanobanana-google-flow.md)):
**GPT** (`generate_image`, `bridge_status`, chatgpt.com) e **NanoBanana** (`generate_image_nanobanana`,
`nanobanana_status`, Google Flow, projeto em `AZAM_IMAGES_FLOW_URL`). Cada perfil tem o seu lock: duas chamadas do
mesmo provedor fazem fila, uma de cada pode rodar ao mesmo tempo
([ADR-0004](decisions/0004-perfil-chrome-dedicado-com-lock.md)). O servidor também expõe os prompts MCP
`nanobanana_image`, `nanobanana_edit` e `chatgpt_image`.

Ciclo de vida do Chrome:
- **GPT:** cada chamada abre um Chrome novo com o perfil dedicado, faz o fluxo e fecha o Chrome (o grupo de processos
  inteiro).
- **NanoBanana:** usa a sessão quente ([ADR-0012](decisions/0012-sessao-quente-do-flow.md)).
  - Depois de uma chamada com sucesso, o Chrome e a aba do projeto ficam abertos, e `flow-browser.json` (0600, fora do
    perfil) registra PID, porta, último uso e posição do cursor.
  - A próxima chamada, deste ou de outro processo `serve`, se conecta à mesma aba com o lock do perfil (passo `reuse`).
    Antes de conectar ou sinalizar qualquer PID do arquivo, confere se ele está vivo, se lidera o próprio grupo e se
    tem o `--user-data-dir` do perfil do Flow.
  - Erro, timeout ou cancelamento fecham o Chrome e apagam o estado.
  - Cada `serve` roda um fechador que, com o lock livre, fecha o Chrome depois de `AZAM_IMAGES_FLOW_IDLE_SECONDS`
    (padrão 300) sem uso.
  - Ao sair (EOF, SIGTERM, SIGINT), o `serve` fecha o navegador quente se nenhuma chamada o estiver usando.
  - Com `AZAM_IMAGES_FLOW_IDLE_SECONDS=0`, vale o ciclo do GPT.
- **Cliques no Flow:** são humanos (`src/browser/human.rs`): o cursor anda por uma trajetória, pousa dentro do
  elemento, pausa e segura o botão. A rolagem é pela roda do mouse (regras em
  [flow-element-map.md](flow-element-map.md)).

## Fluxo de `generate_image`

Cada passo é medido (`StepRecorder`): uma linha JSON em `logs/`, um span e uma entrada em `calls.jsonl`.

| Passo | O que faz | Erros típicos |
| --- | --- | --- |
| `validate` | valida todas as opções antes de qualquer efeito | `validation` |
| `lock` | `flock` no `profile.lock`, esperando dentro do prazo | `busy` |
| `chrome_start`, `page_load` | garante o Xvfb, lança o Chrome, conecta por CDP e abre a URL | `xvfb_unavailable`, `chrome_start` |
| `login_check` | estado da página: logado ou não, sem digitar nada | `login_required` |
| `new_chat` | conversa nova, ou abre `conversation_url` e espera a hidratação; limpa rascunho | `internal` |
| `chat_mode`, `create_image` | modo Chat, menu `+` → "Create image" (pílula no composer) | `element_not_found` |
| `reasoning` | sobe o esforço para Alta; falha vira `unavailable`, não erro | — |
| `attach` | `DOM.setFileInputFiles` e espera os previews prontos | `attach_failed` |
| `type` | foca no fim e digita com `Input.insertText`, preservando a pílula | `internal` |
| `send` | clique estável, confirmação por sinal, Enter uma vez, nunca reenvia ([ADR-0007](decisions/0007-envio-confiavel-nunca-reenvia.md)) | `send_disabled`, `send_ignored`, `composer_stuck` |
| `wait` | espera a imagem nova (baseline de `src`), progresso a cada 10 s | `timeout`, `no_image` |
| `download`, `save` | baixa pelo Chrome, confere o formato pelos bytes, grava em `out/` e a cópia opcional | `download_invalid` |
| `close` | fecha o Chrome e solta o lock | — |

Cancelamento (`notifications/cancelled`) e SIGTERM/SIGINT derrubam a chamada: o `Drop` de `BrowserSession` e do lock
mata o Chrome e solta o `flock`; `calls.jsonl` recebe `cancelled`.

## Fluxo de `generate_image_nanobanana`

Mesma medição por passo. A linha de `calls.jsonl` traz `"tool": "generate_image_nanobanana"` (linhas antigas sem
`tool` contam como `generate_image`).

| Passo | O que faz | Erros típicos |
| --- | --- | --- |
| `validate` | prompt, prazo, opções por modelo, paths e `AZAM_IMAGES_FLOW_URL` configurada, antes de qualquer efeito | `validation` |
| `lock` | `flock` no `flow-profile.lock`, esperando dentro do prazo | `busy` |
| `chrome_start`, `page_load` | Xvfb, Chrome com `flow-profile/`, CDP e a URL do projeto (só na partida a frio) | `xvfb_unavailable`, `chrome_start`, `timeout` |
| `reuse` | sessão quente: valida o PID de `flow-browser.json`, conecta na aba do projeto (navega se saiu dele), Escape e cursor restaurado; se a aba não responde, fecha e parte a frio na mesma chamada | — |
| `login_check` | logado (composer do projeto) ou não (`/about`, accounts.google.com, "Sign in"), até 25 s | `login_required`, `element_not_found` |
| `prepare` | desliga o Agente do Flow, limpa rascunho e chips | `element_not_found` |
| `attach` | sobe as referências pelo seletor interceptado, aceita os direitos uma vez, inclui os chips | `attach_failed` |
| `settings` | abre o painel, escolhe modo Imagem, modelo, proporção, resolução, raciocínio e quantidade e relê tudo | `element_not_found`, `internal` |
| `baseline` | ids da grade com duas leituras iguais a 700 ms; numa aba reusada carregada há mais de 5 s, uma leitura só | — |
| `type`, `send` | digita com `Input.insertText`; clique, sinal (composer vazio, bloco pendente ou id novo) e Enter uma vez, nunca reenvia | `send_disabled`, `send_ignored` |
| `wait` | ids novos que não são uploads; para na quantidade, num parcial após 3 leituras paradas, em texto de falha ou 45 s sem bloco | `timeout`, `no_image` |
| `download`, `save` | menu do bloco → original/2K/4K por eventos de download do CDP (sem menu: imagem mostrada com `=s0`); entre duas imagens, dispensa o aviso "download concluído"; confere os bytes e grava em `out/` | `download_invalid`, `element_not_found` |
| `close` | sucesso com sessão quente: solta a conexão CDP, grava último uso e cursor e deixa o Chrome aberto; falha: fecha o Chrome e apaga o estado. Sempre apaga `flow-work/<uuid>/` e solta o lock | — |

## Localização de elementos

`src/chatgpt/selectors.rs` registra cada elemento lógico (composer, send, stop, plus, item e pílula Create image,
controle de esforço, anexos…) com pelo menos duas estratégias, tentadas em ordem: CSS/`data-testid`/`aria-label`,
árvore de acessibilidade (`Accessibility.queryAXTree`, nome en/pt) e atalho de teclado
([ADR-0006](decisions/0006-mapa-de-elementos-css-aria-teclado.md)). A estratégia vencedora vai para `calls.jsonl`; um
aumento de `aria`/`key` no `report` indica que o chatgpt.com mudou. Contrato completo:
[chatgpt-element-map.md](chatgpt-element-map.md). O Flow segue a mesma regra em `src/flow/selectors.rs` (css → aria,
mais Enter e Escape): [flow-element-map.md](flow-element-map.md).

## Módulos

| Caminho | Responsabilidade |
| --- | --- |
| `src/main.rs` | parse dos subcomandos (`serve`, `login [--nanobanana]`, `map`, `report`, `probe`) |
| `src/mcp/` | servidor rmcp: `mod.rs` (instructions, roteadores, progresso, cancelamento, saída comum), `chatgpt.rs` (tools do GPT), `flow.rs` (tools do NanoBanana), `prompts.rs` (prompts MCP) |
| `src/config.rs` | variáveis `AZAM_IMAGES_*`, paths dos dois perfis e validação de URL |
| `src/status.rs` | snapshot sem efeitos de `bridge_status` e `nanobanana_status` (filtrado por tool) |
| `src/map.rs` | subcomando `map` e o mapeamento usado por `check_ui` |
| `src/browser/` | Chrome (`process.rs`), cliente CDP (`cdp.rs`), árvore ARIA (`ax.rs`), Xvfb (`xvfb.rs`), sessão e sessão quente (`mod.rs`), estado e fechador da sessão quente (`warm.rs`), cursor e roda humanos (`human.rs`) |
| `src/chatgpt/` | fluxo (`flow.rs`), composer e envio (`compose.rs`), registro de elementos (`selectors.rs`, `locate.rs`), opções e anexos (`options.rs`), download (`download.rs`) |
| `src/flow/` | fluxo do Google Flow: geração e espera (`generate.rs`), painel (`settings.rs`), elementos (`selectors.rs`), opções (`options.rs`), referências (`upload.rs`), download (`download.rs`) |
| `src/telemetry/` | tipos de erro (`error.rs`), passos e spans (`trace.rs`), `calls.jsonl` (`calls.rs`), artefatos (`artifacts.rs`), OTLP (`otel.rs`), `report` (`report.rs`) |

## Estado em disco

| Caminho | Conteúdo | Modo |
| --- | --- | --- |
| `$AZAM_IMAGES_HOME/chrome-profile/` | perfil do Chrome com a sessão do ChatGPT | 0700 |
| `$AZAM_IMAGES_HOME/profile.lock` | lock do perfil do GPT | — |
| `$AZAM_IMAGES_HOME/flow-profile/` | perfil do Chrome com a sessão do Google (Flow) | 0700 |
| `$AZAM_IMAGES_HOME/flow-profile.lock` | lock do perfil do NanoBanana | — |
| `$AZAM_IMAGES_HOME/flow-browser.json` | sessão quente do NanoBanana: PID, grupo, porta CDP, início, último uso e cursor do Chrome aberto; escrita atômica, sempre sob o lock; apagado quando o Chrome fecha | 0600 |
| `$AZAM_IMAGES_HOME/flow-work/<uuid>/` | referências com nome único e downloads de uma chamada; apagado no fim | 0700 |
| `$AZAM_IMAGES_HOME/out/` | imagens geradas | dir 0700, arquivos 0600 |
| `$XDG_STATE_HOME/azam-images-bridge/logs/` | JSON diário por passo, 14 arquivos | — |
| `$XDG_STATE_HOME/azam-images-bridge/calls.jsonl` | uma linha por chamada | 0600 |
| `$XDG_STATE_HOME/azam-images-bridge/artifacts/<call_id>/` | screenshot, DOM, elementos, console do erro; últimos 50 | 0700/0600 |

`AZAM_IMAGES_HOME` padrão: `~/.local/share/azam-images-bridge`; `XDG_STATE_HOME` padrão: `~/.local/state`.

## Fronteiras de confiança

- **Entrada da tool** (vem de um modelo): limites de tamanho e enumerações; `reference_images` e `output_dir`
  absolutos, sem `..`, resolvidos dentro de `$HOME` ou `/tmp`; referências conferidas pelos bytes (PNG/JPEG/WebP);
  `conversation_url` só `https://chatgpt.com/c/<id>`. Tudo antes do lock e do Chrome.
- **Configuração**: `AZAM_IMAGES_URL` só chatgpt.com (https) ou `http://127.0.0.1:<porta>`; `AZAM_IMAGES_FLOW_URL` só
  `https://flow.google.com/project/<id>` ou `http://127.0.0.1:<porta>` (valor inválido impede o `serve`; o ID do
  projeto nunca entra no repositório, que é público); `map --open` recusa outros esquemas.
- **Página**: o conteúdo do chatgpt.com e do Flow é dado, não instrução; o download confere o formato pelos bytes.
- **Estado da sessão quente** (`flow-browser.json`): não é confiável. Um PID só é conectado ou sinalizado depois de
  `is_browser` confirmar que ele está vivo, que lidera o próprio grupo e que tem o `--user-data-dir` do perfil do Flow
  como argumento inteiro. PID 0, 1 e negativos nunca são sinalizados. A porta CDP (`127.0.0.1`, sem autenticação)
  fica aberta enquanto a sessão está quente (ADR-0012).
- **Saída**: arquivos privados por padrão; a cópia em `output_dir` é 0644 porque o usuário pediu o arquivo lá.
