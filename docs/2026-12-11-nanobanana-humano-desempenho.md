# NanoBanana mais rápido e com interação de pessoa: registro de trabalho (2026-12-11)

Pedido do dono, depois da entrega do PR #10: "Deixar ela performática também, like human, como humano acessando".
Escopo: o provedor NanoBanana (Google Flow). Branch `feat/nanobanana-humano`, base `main` `e05dfd2`. Decisão de
arquitetura: [ADR 0012](decisions/0012-sessao-quente-do-flow.md).

O ID e a URL do projeto do Flow continuam só em `AZAM_IMAGES_FLOW_URL` (repositório público).

## Objetivo

Duas coisas, que o desenho precisa conciliar:
- **Desempenho:** menos tempo por chamada no que depende do bridge. A geração no servidor do Flow (22–34 s) não muda.
- **Interação de pessoa:** a automação se comporta como alguém usando o Flow:
  - mantém a aba aberta entre imagens, em vez de relançar o navegador a cada pedido;
  - move o cursor até o que vai clicar;
  - faz pausas curtas de reação;
  - rola com a roda do mouse;
  - fecha o aviso de download.

## Fronteira (fora do escopo, por decisão de projeto)

Nada de stealth:
- **Não muda:** fingerprint, `navigator.webdriver`, a detecção de automação de páginas ou de CDP, e CAPTCHA.
- **Motivo:** isso é contornar proteção do serviço. Os Termos do Google proíbem "bypassing our systems or protective
  measures".
- **O que o Chrome já é:** um Chrome comum, com o perfil do dono e sem `--enable-automation`.
- **O que o ritmo humano faz:** reduz padrões robóticos e a carga no serviço. Não torna o uso conforme nem
  indetectável; o risco continua o aceito no [ADR 0011](decisions/0011-provedor-nanobanana-google-flow.md).

## Decisões

A entrevista não teve resposta ao vivo (o bypass recusou a pergunta). Por isso valem as opções recomendadas,
marcadas `[PREMISSA]`:

- **D1 `[PREMISSA]` Sessão quente.** O Chrome e a aba do projeto ficam abertos entre chamadas e fecham após 5 min sem
  uso.
  - Outro processo `serve`, de outra sessão do nycode, reaproveita a mesma aba em vez de esperar.
  - `AZAM_IMAGES_FLOW_IDLE_SECONDS` muda o tempo. `0` volta ao comportamento antigo (abre e fecha a cada chamada) e
    serve de rollback sem build.
  - Detalhes no ADR 0012.
- **D2 `[PREMISSA]` Ritmo humano leve.** Cursor em trajetória, pausas de reação de 120–260 ms antes dos cliques
  deliberados, botão segurado por 50–95 ms.
  - Meta original: no máximo ~2 s a mais numa geração padrão com a sessão quente.
  - **Revisão depois da fase A (2026-12-11).** As faixas iniciais (trajetória 80 + 120·log2(1 + d/40) ms em
    100–450 ms, 6–28 eventos, reação 150–350 ms, pouso 30–80 ms, botão 50–110 ms) custaram ~0,8 s por clique no
    fixture carregado: ~+8 s numa geração padrão de 10 cliques.
  - Valores novos, na ponta rápida de um usuário treinado: trajetória 60 + 90·log2(1 + d/40) ms em 90–320 ms,
    6–20 eventos, reação 120–260 ms, pouso 20–60 ms, botão 50–95 ms. Testes e docs mudaram juntos.
  - Um clique humano tem um piso físico (mover, pousar, apertar), que fica em ~0,3–0,4 s. A meta de ~2 s só vale
    contando o que a sessão quente e o aviso dispensado devolvem. A medida final está em Resultados.
- **D3 `[PREMISSA]` Só o NanoBanana.** O fluxo do GPT tem regras de envio próprias (ADR 0007) e fica como está:
  `click_at` em `src/browser/cdp.rs` não muda.
- **D4 `[PREMISSA]` Medição ao vivo.** Até 3 gerações reais (uma simples, uma com 2 imagens e referência, uma seguida
  para medir a sessão quente), no ledger. Autorização: "teste tudo E2E", que o dono deu para este MCP.
- **D5 Prompt colado.** O prompt continua entrando de uma vez (`Input.insertText`), como quem cola um texto longo.
  Digitar letra por letra somaria 10 a 40 s por prompt.
- **D6 Sem dependência nova.** O gerador pseudoaleatório das pausas e trajetórias é um splitmix64 em std.

## Linha de base (antes, Chrome frio em toda chamada)

Cinco gerações reais de 2026-12-11. Fonte: `calls.jsonl`; os `call_id` estão no ledger do
[registro anterior](2026-12-11-nanobanana-flow.md).

| Etapa | Tempo | Natureza |
|---|---|---|
| `wait` (geração no servidor) | 22–34 s | fora do nosso controle |
| `download`, 1 imagem | 3,3–4,0 s | menu do bloco |
| `download`, 2 imagens | 11,1–12,6 s | o aviso "O download da imagem foi concluído" cobre o "Mais opções" do 2º bloco por ~5,5 s |
| `attach`, 1 referência | 9,9–10,1 s | upload, diálogo de direitos (repete em toda página nova) e chip |
| `chrome_start` + `page_load` + `login_check` | 3,0–4,0 s | partida a frio |
| `settings` | 1,0–2,0 s | menus do Material (~180 ms de animação cada) |
| `baseline` | 0,7 s | espera fixa `SETTLE_GAP` entre duas leituras da grade |
| `send` | 0,3–0,6 s | clique e sinal |

Interação atual, robótica:
- **Clique:** o cursor salta (um só `mouseMoved`) para o centro exato do elemento, e pressionar e soltar o botão
  acontecem no mesmo instante.
- **Rolagem:** é programática (`scrollIntoView`, `scrollTop`).
- **Hover do bloco:** é um salto, seguido de uma espera fixa de 400 ms.

## Aceite (EARS)

- **A1 Sessão quente.** QUANDO duas gerações rodam com menos de `AZAM_IMAGES_FLOW_IDLE_SECONDS` entre elas, ENTÃO a
  segunda DEVE:
  - reusar o Chrome e a aba;
  - ter o passo `reuse` no `calls.jsonl`, sem os passos `chrome_start` e `page_load`;
  - manter o mesmo PID de Chrome.
- **A2 Fechamento por ociosidade.** QUANDO o navegador quente passa do tempo sem uso e o lock do perfil está livre,
  ENTÃO um processo `serve` DEVE:
  - fechá-lo (grupo de processos e varredura do perfil);
  - apagar o arquivo de estado;
  - nunca fechar o Chrome com uma chamada em curso.
- **A3 Falha fecha.** QUANDO uma chamada termina em erro, timeout ou cancelamento, ENTÃO o Chrome DEVE ser fechado
  como hoje, com os artefatos capturados antes, e a próxima chamada começa do zero.
- **A4 Saída do processo.** QUANDO o `serve` recebe SIGTERM, SIGINT ou EOF com o lock livre, ENTÃO ele DEVE fechar o
  navegador quente: nenhum Chrome órfão. Os testes de cancelamento e SIGTERM continuam verdes.
- **A5 Outro processo.** QUANDO um segundo processo `serve` chama o NanoBanana com o navegador quente aberto pelo
  primeiro, ENTÃO ele DEVE se conectar ao mesmo Chrome, sem relançar.
  - Ele só se conecta depois de validar o PID: vivo e com `--user-data-dir=<perfil do Flow>` na linha de comando.
    Assim ninguém se conecta a um PID reaproveitado.
- **A6 Clique humano.** QUANDO o bridge clica no Flow, ENTÃO ele DEVE:
  - mover o cursor em ≥ 6 eventos `mouseMoved` até um ponto dentro da área central (±25% de largura e altura) do
    elemento;
  - fazer o teste de ponto nesse ponto (D9 do registro anterior);
  - segurar o botão por 50–95 ms.
  - O fixture registra os eventos, e um teste confere.
- **A7 Rolagem humana.** QUANDO o alvo está fora da área visível, ENTÃO a rolagem DEVE ser por `mouseWheel`, nunca
  por `scrollIntoView` ou `scrollTop`.
  - Depois de um número limitado de rodadas sem efeito, cai num fallback registrado.
  - O fixture conta as chamadas programáticas de scroll, e o teste exige 0 no caminho feliz.
- **A8 Aviso de download.** QUANDO uma geração baixa 2 ou mais imagens, ENTÃO o aviso de download DEVE ser
  dispensado por clique em "Dispensar".
  - No fixture, com o aviso durando 8 s, o passo `download` de 2 imagens fica abaixo de 6 s.
  - O elemento novo tem pelo menos 2 estratégias (css e aria).
- **A9 Esperas fixas.** O hover do bloco deixa de ter os 400 ms fixos: o teste de ponto já espera a transição.
  - Com a aba quente, carregada há mais de 5 s, o `baseline` faz uma leitura só.
- **A10 Contrato.**
  - `nanobanana_status` ganha o campo aditivo `warm_browser`: aberto ou não, segundos sem uso, PID.
  - O `outputSchema` é atualizado.
  - Nada muda nas tools do GPT nem nos prefixos de erro e `error_kind` existentes.
- **A11 Qualidade.** Gate verde (`scripts/gate.sh`), cobertura ≥ 80% por arquivo de `src/`, arquivos ≤ 800 linhas,
  ≤ 7 arquivos de código por diretório (`src/flow/` e `tests/contract/` já estão em 7).

## Desenho

### Sessão quente

O ADR 0012 tem as alternativas.

- **Arquivo de estado** `<AZAM_IMAGES_HOME>/flow-browser.json` (0600, escrita atômica, sempre sob o lock do perfil),
  fora do perfil, que guarda os cookies: `pid`, `pgid`, `port`, `started_ms`, `last_used_ms`, `owner_pid`.
- **Ao começar** (com o lock):
  1. Se o estado aponta um Chrome vivo e válido (A5) e `/json/version` responde, conecta-se à aba do projeto (navega
     se a URL mudou), aperta Escape para fechar menus soltos e segue (passo `reuse`).
  2. Senão, mata o que sobrou (só um PID validado), varre o perfil, lança como hoje e grava o estado.
- **Ao terminar com sucesso:** não fecha. Solta a conexão CDP da aba, atualiza `last_used_ms` e solta o lock.
  - O processo que lançou guarda o `Child` num slot global para colher o zumbi. Sem isso, o `Drop` da sessão fecharia
    o Chrome.
- **Ao falhar:** fecha, como hoje (A3).
- **Fechador por ociosidade:** cada processo `serve` roda uma tarefa a cada 30 s. Com o estado vencido e o lock pego
  sem esperar (try-lock), fecha o grupo de processos, varre o perfil e apaga o estado. Ao sair, faz o mesmo sem olhar
  o tempo (A4).
- **`nanobanana_status`** lê o estado sem lock e informa `warm_browser`.

### Interação humana

Módulo novo `src/browser/human.rs` (`src/browser/` vai para 7 arquivos):
- **Cursor:** última posição guardada na `BrowserSession`.
- **Trajetória:**
  - duração segue a forma da lei de Fitts: 60 + 90·log2(1 + d/40) ms, limitada a 90–320 ms (D2 revisto);
  - os passos vêm da duração e ficam entre 6 e 28;
  - o caminho é uma Bézier quadrática com desvio perpendicular de até 10% da distância e suavização
    *smootherstep*, com ±1 px de ruído e o ponto final exato.
- **Ponto de pouso:** deslocamentos sorteados em ±25% do retângulo. O script de ponto (`point_script`) calcula o
  ponto e faz o teste de ponto nele.
- **Clique:** trajetória, pousa por 20–60 ms, confere de novo o teste de ponto no pouso (refaz se mudou), pressiona,
  segura 50–95 ms e solta.
- **Pausa de reação:** 120–260 ms, antes dos cliques deliberados: abrir as configurações, escolher item de menu, Iniciar
  geração, "Mais opções" do bloco.
- **Roda do mouse:** cursor sobre a área da grade, `mouseWheel` de ±100 a 240 px com 30–70 ms entre eventos, até o
  alvo ficar visível. O fallback fica registrado.
- **Determinismo nos testes:** a semente vem de `AZAM_IMAGES_HUMAN_SEED` quando definida. Os testes conferem faixas,
  não valores exatos.

### Download

- Depois de cada imagem baixada, se houver aviso visível com "Dispensar" ou "Dismiss", clica nele e espera sumir
  (até 2 s) antes do próximo bloco.
- Vira o elemento `toast_dismiss` do mapa, com css e aria.

## Plano de verificação

- **Unitários:**
  - limites da trajetória (início, fim exato, passos, duração);
  - pouso dentro dos ±25%;
  - faixas das pausas;
  - estado da sessão quente (leitura e escrita, validação de PID, vencimento).
- **Fixture** (`tests/flow/`):
  - A1 e A5: duas chamadas e dois clientes;
  - A2: tempo curto por env;
  - A3: erro fecha;
  - A4: SIGTERM sem órfão;
  - A6 e A7: eventos registrados pelo fixture;
  - A8: aviso de 8 s.
- **Vermelho antes do código:** A6–A8 e A9 começam com o fixture mais fiel (eventos, aviso de 8 s, contador de scroll)
  e falham no código atual. Os logs entram na seção Evidência.
- **Ao vivo** (D4): até 3 gerações, para comparar antes e depois por etapa.
- **Gate:** uma vez no head final, numa janela de memória calma (S8 do registro anterior).

## Evidência

### Fase A (interação humana, aviso de download, esperas fixas)

Branch `feat/nanobanana-humano`; a sessão quente (fase B) não foi tocada. Logs em
`~/.cache/azam-images-bridge/logs/`. A máquina estava com carga de 30 a 70 (24 threads) e swap quase cheia, então os
tempos abaixo estão inflados em relação a uma máquina calma.

**Vermelho** (fixture e testes novos, nenhuma edição em `src/` ainda):
- Comando: `DISPLAY=:94 CARGO_BUILD_JOBS=4 RUSTC_WRAPPER= systemd-run --user --scope --slice=build.slice --quiet
  --collect -- cargo test --locked --test flow -- --ignored --test-threads=1 --nocapture human::`
- Resultado: 3 falhas, 0 passes (`flow-red-human-a.log`, exit 101).
  - A6: `moves: 2` no primeiro clique, esperado ≥ 6.
  - A7: `scrollIntoView` programático registrado.
  - A8: passo `download` de 2 imagens em 9484 ms (o aviso de 8 s foi esperado até sumir).

**Verde** (código da fase A, árvore final):
- Mesmo comando: 3 passes (`flow-diag-a8b.log`, exit 0).
- Suíte inteira do Flow (`--test flow -- --ignored --test-threads=1 --nocapture`): 20 passes (`flow-green-suite-a.log`,
  exit 0).
- Unitários (`cargo test --locked --bin azam-images-bridge -- human:: flow::`): 59 passes (`unit-human-a.log`).
- `cargo fmt --all -- --check` limpo; `cargo clippy --locked --all-targets -- -D warnings` exit 0
  (`clippy-human-a.log`).
- Cobertura por arquivo: não medida aqui (o estágio `coverage` do gate roda os testes de Chrome com `--include-ignored`).

**Medidas no fixture** (antes = vermelho, depois = suíte verde; máquina carregada):

| Medida | Antes | Depois |
|---|---|---|
| `download`, 2 imagens (A8, limite 6000 ms) | 9484 ms | 5262 ms |
| geração padrão, total | 5472 ms | 13576 ms |
| `settings` | 349 ms | 4402 ms |
| `send` | 323 ms | 1201 ms |
| `type` | 38 ms | 697 ms |
| `download`, 1 imagem | 922 ms | 2386 ms |
| `baseline` e `wait` | 712 e 2008 ms | 716 e 2016 ms |

- **Meta de ~2 s a mais (D2): não atingida.** A geração padrão ficou ~8 s mais lenta no fixture.
  - Uma geração padrão tem 10 cliques. Cada um custa a trajetória (100–450 ms, lei de Fitts; o tempo de ida e volta
    de cada `mouseMoved` entra na conta, e sob carga ela passa um pouco do planejado), o repouso (30–80 ms) e o botão
    segurado (50–110 ms).
  - A pausa de reação (150–350 ms) conta a partir do último evento do cursor e sobrepõe a espera do menu.
  - Medido por clique (`MEASURE click`): trajetória de 215 a 940 ms (a primeira é a mais longa, o cursor vem de longe),
    repouso de 46 a 154 ms, botão segurado de 58 a 116 ms, 0,7 a 0,9 s entre cliques de configurações.
  - Com os intervalos do próprio desenho, o piso é ~180 ms por clique (100 + 30 + 50), ou ~1,8 s para 10 cliques, e a
    soma típica passa de 5 s. Para chegar perto de 2 s, é preciso estreitar `TRAVEL_MS`, `FITTS_*`, `REACTION_MS`,
    `LANDING_PAUSE_MS` ou `HOLD_MS` em `src/browser/human.rs` (uma linha cada). Decisão do dono.
  - Os ganhos da sessão quente (fase B: sem `chrome_start`, `page_load` e `login_check`, ~1,5 s no fixture e 3–4 s no
    Flow real) ainda não entram nessa conta.
- **A8:** o passo `download` de 2 imagens caiu de 9484 para 5262 ms; a margem sobre o limite do spec (6000 ms) é de
  ~0,7 s sob carga. O teste mantém o limite do spec e confere também o clique em "Dispensar" e
  `strategies.toast_dismiss == "css"`.
- **Faixas reajustadas (D2 revisto).** As medidas acima são das faixas iniciais (trajetória 100–450 ms, 6–28
  eventos, reação 150–350 ms, pouso 30–80 ms, botão 50–110 ms). Depois delas, as faixas ficaram em 90–320 ms,
  6–20, 120–260, 20–60 e 50–95 ms. Os unitários de `human.rs` mudaram para os valores novos, e o teste A6 do
  fixture continua conferindo o botão entre 45 e 260 ms, com folga de medição. A medida com as faixas novas está em
  Resultados.

**Desvios e pendências:**
- A pausa de reação é contada a partir do último evento do cursor (`pause_left`), não somada antes do clique: ela
  sobrepõe a espera do menu abrir, e depois de uma espera longa o clique deliberado não ganha pausa extra.
- O aviso é dispensado só entre uma imagem e a próxima, não depois da última.
- O repouso (20–60 ms; eram 30–80) também conta a partir do último evento do cursor, para que a espera do hover não some a ele.
- `src/browser/ax.rs::visible_point` (compartilhado com o GPT, D3) ainda chama `DOM.scrollIntoViewIfNeeded` no caminho
  ARIA; fica fora do escopo da fase A.
- A semente `AZAM_IMAGES_HUMAN_SEED` é lida em `human.rs`, não em `config.rs`. A linha dela na tabela de variáveis do
  README entrou com a fase B.
- A9, segundo item (`baseline` com uma leitura só na aba quente) pertence à fase B.

### Fase B (sessão quente, ADR 0012)

**Vermelho** (testes novos contra o código sem a sessão quente, numa cópia da árvore):
- `flow-red-warm-b.log`: 4 falhas pelo motivo esperado.
  - `a_cancel_erases_the_state_with_the_browser`: "gave up waiting for the state of the launched browser". O estado
    nunca foi gravado.
  - `a_failed_generation_leaves_no_browser_and_no_state`, `a_failure_closes_the_browser_it_reused` e
    `a_process_exiting_while_another_uses_the_browser_leaves_it_open`: "warm_browser in the status: null".
- Antes do resto, um OOM global da máquina, causado por outras cargas, matou a rodada (exit 137). O vermelho dos
  outros 11 testes não foi observado.

**Verde** (código da fase B, com as faixas reajustadas do D2):
- `flow-green-warm-b.log`: 16 passes de 16, exit 0, em 271 s.
  - A1, reuso, com o mesmo PID.
  - A2, ociosidade: "Chrome gone 2.54 s after the call" com limite de 2 s.
  - A3, falha e cancelamento.
  - A4, EOF e SIGTERM.
  - A5, dois `serve`.
  - A10, status.
  - PID estranho nunca sinalizado, aba que não responde (troca na mesma chamada), `check_ui` quente, ociosidade `0`
    e valor inválido de ociosidade.
- Depois da rodada, nenhum Chrome ficou no perfil de teste.
- Unitários: 203 passes (`unit-warm-b.log`). `cargo fmt --check` limpo e `clippy -D warnings` com exit 0
  (`clippy-warm-b.log`).
- O resto (suíte inteira, as duas variantes do clippy, `structure`, cobertura e `security`) vem do gate, no head
  final.

**Medidas no fixture** (mesmo cliente, geração padrão, máquina com carga ~90–100):

| Geração | Total | Passos que mudam |
|---|---|---|
| 1ª, fria | 16142 ms | `chrome_start` 3253, `page_load`, `baseline` 710 |
| 2ª, quente | 8741 ms | `reuse` 118, `baseline` 6, `login_check` 63, `prepare` 10 |

**Asserção mudada** (contrato antigo → novo):
- `tests/flow/basic.rs`: a lista de campos do `outputSchema` de `nanobanana_status` passou de 5 para 6 nomes, com
  `warm_browser`.
- É uma mudança aditiva (A10). Nenhuma outra asserção foi mudada ou afrouxada.
- Os `assert_no_process_with` já vinham depois de `drop(client)`, que agora também fecha o navegador quente (A4).

**Desvios:**
- A sessão (lançar, reusar, soltar) ficou em `src/browser/mod.rs`, não em `warm.rs`. Junto, o `warm.rs` passava de 800
  linhas, e `src/browser/` já está no limite de 7 arquivos.
- O `login_check` continua no caminho quente. Com a aba carregada ele custa ~60 ms, e mantém o contrato de
  `login_required` caso a sessão do Google expire entre duas chamadas.
- `cdp.rs`: a tarefa leitora do websocket agora termina quando cai o último clone do cliente. Sem isso, cada chamada
  deixaria uma conexão aberta com o Chrome quente.
- Pior caso de saída do `serve` com navegador quente: ~14 s (5 s de graça do Chrome, para gravar os cookies, mais o
  término do grupo), contra 15 s do `CLEAN_EXIT_WAIT` dos testes. O normal é ~1 s.

### Fase C (ao vivo): S9, a trajetória fechava o submenu de download

- **Sintoma** (geração #1 do ledger, binário desta branch): a imagem saiu pelo fallback `page_fetch`, com o aviso
  ``elemento `download_size` não encontrado``. O teste live parou na asserção dos `titles` (só o download pelo menu
  traz o título). Num upscale (2K, 4K), que não tem fallback, a chamada falharia.
- **Causa, medida no Flow real** (sonda `~/.cache/azam-images-bridge/probes/glide_probe.py`, só leitura: abre
  menus, move o cursor, aperta Escape; nada selecionado, baixado ou enviado):
  - O Angular Material fecha um submenu assim que o ponteiro entra em outra linha do menu pai.
  - A trajetória curva da fase A, da linha "Fazer o download" direto para um tamanho abaixo dela, passava por cima
    de "Copiar" e das linhas seguintes antes de chegar ao painel do submenu.
  - Geometria lida: gatilho `[582, 326, 769, 350]`, submenu `[769, 326, 930, 498]`, linhas do menu pai a cada
    40 px.

  | Caminho, 10 tentativas cada | "2K Tamanho original" | "4K Aprimorada" |
  |---|---|---|
  | direto (curva da fase A) | 2 fechamentos | 8 fechamentos (6 cruzaram outra linha) |
  | pela linha do gatilho, reto, e só então para o tamanho | 0 | 0 |

  - Os 2 fechamentos sem cruzamento registrado no caminho direto vieram de pontos entre as amostras, que a sonda
    não via.
  - Regressão da fase A. Antes, o clique saltava o cursor, sem trajetória.
- **Correção:**
  - Depois do clique em "Fazer o download", o cursor espera o submenu assentar e entra nele em linha reta, na
    altura da linha do gatilho, até 8 px dentro do painel (`enter_submenu` em `src/flow/download.rs`).
  - O clique no tamanho parte de lá, com a trajetória curva de sempre, toda dentro do painel.
  - `plan_glide` ganhou o parâmetro `bend` (0 = reta).
- **Fixture mais fiel:**
  - o menu do bloco ganhou as linhas reais (Favorito, Incluir no comando, Fazer o download, Copiar, Renomear,
    Compartilhar), contíguas, de 40 px;
  - o submenu abre à direita, na altura do gatilho;
  - o hover de outra linha fecha o submenu e grava `submenu_closed` no `/__input`.
- **Teste novo** `human::the_cursor_enters_the_download_submenu_along_its_row`: downloads 4K, 2K e original sem
  nenhum `submenu_closed`.
- **Vermelho** (`flow-red-s9.log`, código da fase A com o fixture novo):
  - o teste novo falhou no 4K: `the path closed the submenu: [{"by": "content_copyCopiar", "kind":
    "submenu_closed"}]`;
  - o `generate::upscaled_downloads_come_from_the_tile_menu` existente também falhou: o 2K deu ``elemento
    `download_size` não encontrado``.
  - A primeira tentativa de rodar o vermelho morreu num OOM global da máquina, e o `quiet.sh` repetiu numa janela
    calma.
- **Verde:**
  - suíte do Flow inteira com Chrome: 33/33 (`flow-green-s9.log`), nenhum Chrome sobrou em perfil algum;
  - unitários de `browser::human` e `flow::download`: 25/25;
  - `cargo fmt --check` e `clippy --all-targets --all-features -D warnings`: limpos;
  - ao vivo: gerações #2 e #3 do ledger, com download pelo menu e `titles` preenchidos.

### Fase D (gate): S10, teste unitário instável no fixture da sessão quente

- **Sintoma.** A primeira rodada do gate no head `ba10ebf` falhou no estágio `test` (unitários, sem Chrome), em
  19 s e sem OOM no journal. Dois testes de `src/browser/warm.rs` caíram:
  - `only_the_profiles_own_group_leader_is_a_browser`: `is_browser` falso logo depois do spawn;
  - `the_status_counts_only_a_validated_browser`: `(false, None, None)` em vez de `(true, …)`.
- **Reprodução, intermitente:**
  - na suíte em paralelo, 2 falhas em 6 rodadas;
  - com uma thread só, também 2 em 6 (interferência entre testes descartada);
  - isolados, 1 em 80.
- **Causa.** O helper de teste `stand_in` devolvia o processo substituto do Chrome logo depois do spawn, e o teste lia
  `/proc/<pid>/cmdline` na hora.
  - O kernel acorda o processo pai (vfork do `posix_spawn`, ou o pipe `CLOEXEC` no caminho com fork) em
    `begin_new_exec`. Isso acontece antes de `create_elf_tables` gravar os argumentos do processo novo, e nessa janela o
    `cmdline` sai vazio.
  - Prova fora do bridge: lendo o `cmdline` logo depois do spawn do mesmo `sh`, 145 de 600 leituras vieram vazias, e
    1 veio com o `cmdline` do pai.
  - Produção não é afetada. O `is_browser` só valida um Chrome lançado há tempo: o estado é gravado depois de o
    Chrome responder no CDP. Mesmo na janela, o resultado seria seguro: o estado é descartado e a chamada parte a
    frio.
- **Correção.** O `stand_in` passou a esperar, até 5 s, o `cmdline` do substituto nomear o perfil, e falha com
  mensagem clara se não nomear. Nenhuma asserção mudou.
- **Verde:**
  - os dois testes isolados: 0 falhas em 80 rodadas;
  - a suíte de unitários: 8 de 8 em paralelo e 4 de 4 com uma thread (203 testes cada);
  - `clippy -D warnings` limpo nas variantes `--all-features` e `--no-default-features`.
- **Fora do escopo:** o teste `sweeping_kills_only_processes_on_the_profile`, em `src/browser/process.rs`, é de antes
  desta tarefa. Ele cobre a mesma janela com uma espera fixa de 100 ms e nunca falhou nos gates. Fica como está.

## Ledger de gerações reais

| # | Quando | Caso | Resultado |
|---|---|---|---|
| — | 2026-12-11 16:06 UTC, `live_nanobanana_check_ui_maps_the_real_project`, binário desta branch | só leitura, sem geração | ok em 13 s. Os cliques humanos abriram o painel e os menus reais do Flow. |
| 1 | 2026-12-11 16:07 UTC, `live_nanobanana_second_call_reuses_the_warm_tab`, 1ª chamada (fria) | Nano Banana 3, 1:1, 2k, alto, x1 | `ok` em 53,6 s, call_id `01a265db-c3e3-7345-a66c-4c18bd59165c`, JPEG 2048×2048. A imagem saiu pelo fallback `page_fetch`: o log registrou ``elemento `download_size` não encontrado``. O teste parou na asserção dos `titles` antes da 2ª chamada (S9). |
| — | 2026-12-11, sonda de S9 | menus do bloco abertos e fechados, cursor movido, Escape; nada selecionado, baixado nem enviado | não conta |
| 2 | 2026-12-11 19:24 UTC, `live_nanobanana_second_call_reuses_the_warm_tab`, 1ª chamada (fria), código com a correção S9 | Nano Banana 3, 1:1, 2k, alto, x1 | `ok` em 36,7 s, call_id `01a2668f-fb4c-7361-afd8-b995b7c01b64`; download pelo menu, com `title` |
| 3 | 2026-12-11 19:25 UTC, mesma execução, 2ª chamada (quente) | igual | `ok` em 35,5 s, call_id `01a26690-8b62-7461-bc06-7cbd5b2e1258`. Passo `reuse` de 31 ms, sem `chrome_start` nem `page_load`, mesmo PID de Chrome; download pelo menu. Na saída do `serve`, o Chrome fechou e o `flow-browser.json` foi apagado. |

Gerações reais nesta tarefa: 3, o orçamento do D4.

## Resultados

Tudo de 2026-12-11.

### Tempo do bridge numa geração padrão ao vivo

O tempo do bridge é a duração total menos o passo `wait`. A geração no servidor do Flow levou de 23 a 28 s em todas as
chamadas e não depende do bridge.

| Passo | Antes (PR #10, cliques instantâneos, sempre frio) | Agora, 1ª chamada (fria) | Agora, chamada seguida (quente) |
|---|---|---|---|
| `chrome_start` + `page_load` + `login_check` | 2,8–4,0 s | 3,4 s | 0,04 s (`reuse` 31 ms + `login_check` 5 ms) |
| `baseline` | 0,7 s | 0,7 s | 0,001 s |
| `settings` | 1,1–1,3 s | 1,1 s | 1,5 s |
| `type` + `send` | 0,5–0,7 s | 1,5 s | 1,5 s |
| `download`, 1 imagem | 3,3–4,0 s | 4,7 s | 4,2 s |
| **tempo do bridge** | **9,4–10,1 s** | **11,5 s** | **7,4 s** |

Fontes:
- "antes": calls `01a26397…` e `01a2639e…` do [registro anterior](2026-12-11-nanobanana-flow.md);
- "agora": ledger #2 e #3 acima.

- **Ritmo humano** (D2): custa ~1,7 s na primeira chamada de uma sequência (11,5 s contra ~9,8 s em média antes), dentro
  da meta de ~2 s.
- **Sessão quente** (D1): numa chamada seguida, o bridge fica ~2,4 s mais rápido que o antigo, que tinha cliques
  instantâneos e partia sempre a frio (7,4 s contra ~9,8 s). Contra a 1ª chamada de agora, são 4,1 s a menos.
- **Duas imagens:** o aviso de download dispensado (A8) só foi medido no fixture, onde o passo `download` caiu de 9,5 s
  para 5,5 s. Ao vivo, o antigo levava 11,1–12,6 s.

### Verificação

| Verificação | Resultado | Evidência |
|---|---|---|
| Suíte do Flow com Chrome (fixture) | 33/33, nenhum Chrome sobrou | `~/.cache/azam-images-bridge/logs/flow-green-s9.log` |
| Sessão quente no fixture: fria contra quente | 13,4 s contra 8,5 s; `reuse` 158 ms contra `chrome_start` 1,9 s + `page_load` 1,0 s | mesma suíte, linhas `MEASURE` |
| Ao vivo, `check_ui` com o binário desta branch | ok: painel e menus reais abertos por cliques humanos | ledger (linha sem número) |
| Ao vivo, reuso | ok: 2 gerações, mesmo PID, `reuse` 31 ms, downloads pelo menu, Chrome fechado na saída | ledger #2 e #3 |
| `test-gaming-check` (`doces.py --base main`) | 18 achados, todos marcadores `#[ignore]`, justificados abaixo | `~/.cache/azam-images-bridge/logs/doces-humano.log` |
| Gate (`scripts/gate.sh`), 1ª rodada no head `ba10ebf` | vermelho no estágio `test` por um teste instável do fixture (S10), sem OOM; corrigido | `~/.cache/git-deliver/azam-images-bridge/20261211T192801Z-gate/gate.log` |
| Gate (`scripts/gate.sh`) no head final | ver o PR e o relatório final, porque este registro faz parte do commit testado | prova do `git-deliver` |

Achados do `test-gaming-check`, mantidos com justificativa:
- **17 testes com Chrome** (4 em `tests/flow/human.rs`, 13 em `tests/flow/warm.rs`): usam
  `#[ignore = "requer Chrome + Xvfb (DISPLAY)"]`, a convenção de todos os testes de fixture do repositório. O estágio
  `coverage` do gate os roda com `--include-ignored --skip live_`, então eles não ficam de fora.
- **1 teste live** (`tests/live.rs`): é `#[ignore]` pela regra do repositório (ADR 0009). Rodou à mão, com o ledger.
- **Nenhuma asserção removida ou afrouxada.** Só uma mudou: a lista de campos do `outputSchema` de `nanobanana_status`
  em `tests/flow/basic.rs` passou de 5 para 6, com `warm_browser` (aditivo, A10).
- **Unitários de `human.rs`:** acompanharam a revisão das faixas do D2, com o contrato antigo e o novo registrados no
  próprio D2.

### Pendente (no PR)

O gate no head final, o PR, o CI, o merge e a reinstalação do binário a partir da `main`.
