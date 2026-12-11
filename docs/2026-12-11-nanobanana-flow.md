# Provedor NanoBanana (Google Flow): registro de trabalho (2026-12-11)

Tier: T3 (sinais: integração nova com serviço externo logado, contrato MCP público muda, harness do nycode muda,
gerações reais com a conta do dono). Pedido do dono: o MCP ganha a opção **NanoBanana**, que entra num projeto do
Google Flow e cria imagens, mantendo o **GPT** (ChatGPT). Inclui tools e prompts MCP, skill, agente e template de
prompt do nycode "completo SOTA", mapa de todo o HTML e das opções da UI, login na conta do dono, testes E2E e entrega
validada. Branch `feat/nanobanana-flow` (base `main` `8472234`). Decisão de arquitetura:
[ADR 0011](decisions/0011-provedor-nanobanana-google-flow.md).

O projeto do Flow fica só em `AZAM_IMAGES_FLOW_URL` (ambiente e `~/.nycode/agent/mcp.json`). O repositório é público:
o ID do projeto não aparece aqui nem no código.

## Objetivo

Gerar imagens com os modelos Nano Banana (3, 2.1, 2 Lite, Pro) pelo Google Flow no mesmo servidor MCP, com o mesmo
padrão de confiabilidade do GPT:
- Chrome dedicado no Xvfb `:94` com perfil e lock próprios.
- Elementos com pelo menos duas estratégias.
- Envio que nunca se repete.
- Observabilidade por passo.
- Erros com `error_kind` estável.

## Aceite (observável)

| # | Critério | Como se verifica |
|---|---|---|
| A1 | `tools/list` mostra 4 tools com `inputSchema` e `outputSchema`; `prompts/list` mostra 3 prompts | `tests/contract/status.rs`, `tests/flow/basic.rs` |
| A2 | Padrões (Nano Banana 3, 1:1, 2k, raciocínio alto, 1 imagem) geram uma imagem quadrada ≥ 2048 px no projeto real, baixada pelo menu do bloco | `live_nanobanana_defaults_give_one_native_2k_square` |
| A3 | Modelo, proporção, resolução, raciocínio e quantidade são aplicados e conferidos no painel antes do envio | fixture (payload enviado) e `live_nanobanana_reference_wide_pair` |
| A4 | Referências sobem, passam pelo diálogo de direitos e entram como chips; o upload nunca conta como resultado | fixture e live |
| A5 | Opção que o modelo não tem é `validation` antes do lock e do Chrome | testes unitários de `src/flow/options.rs` e `tests/flow/basic.rs` |
| A6 | Falhas: `login_required`, `no_image` com o texto do Flow, `send_ignored` sem reenvio, lote parcial, deriva de css → aria, cancelamento solta o lock, original sem menu pela imagem mostrada, upscale 2k/4k pelo menu | `tests/flow/failures.rs`, `tests/flow/generate.rs` |
| A7 | `nanobanana_status` com `check_ui` mapeia elementos e opções ao vivo sem enviar | `tests/flow/status.rs`, `live_nanobanana_check_ui_maps_the_real_project` |
| A8 | O GPT segue igual (contrato, fixture e textos de erro) | `tests/contract/` no gate |
| A9 | Harness do nycode: skill, agente, template e entrada do `mcp.json` com backup e rollback | checks do harness (seção Harness) |
| A10 | Gate verde: static, test, coverage ≥ 80% por arquivo de `src/`, security | `scripts/gate.sh` |
| A11 | Docs: mapa de elementos, ADR, arquitetura, testes, operação, README, CHANGELOG e este registro | revisão e links |

## Decisões

- **D1. Provedor separado.** Tools, perfil (`flow-profile/`) e lock (`flow-profile.lock`) separados. O contrato do GPT
  não muda, os cookies das contas ficam isolados e uma geração de cada provedor pode rodar ao mesmo tempo.
- **D2. Projeto só pelo ambiente.** A URL vem só de `AZAM_IMAGES_FLOW_URL`, porque o repositório é público.
  - Sem a variável, as tools do Flow respondem `validation` antes do Chrome.
  - Um valor inválido impede o `serve`. Só `https://flow.google.com/project/<id>` ou `http://127.0.0.1:<porta>`.
- **D3. Padrões.** Nano Banana 3, 1:1, 2k, raciocínio alto, 1 imagem, download original.
  - A API do Gemini usa `thinkingLevel` MEDIUM por padrão; ficou alto pela qualidade (o custo no Flow é 0 crédito).
  - Uma opção que o modelo não tem é erro de validação, nunca ignorada em silêncio.
- **D4. Painel conferido.** Depois de aplicar, o fluxo relê o painel inteiro. Uma diferença falha com
  `o Flow não aceitou <opção> …` (`internal`), em vez de gerar com a configuração errada.
- **D5. Download oficial.** O download sai pelo menu do bloco ("Fazer o download" → 1K/2K/4K) com eventos de download
  do CDP.
  - Sem menu, só o original tem fallback: a imagem mostrada com `=s0`, recomprimida e menor.
  - O upscale não tem fallback.
- **D6. Envio.** O envio segue o [ADR 0007](decisions/0007-envio-confiavel-nunca-reenvia.md): clique e sinal (composer
  vazio, bloco pendente ou id novo), Enter uma vez, nunca reenvio.
- **D7. Prompts e agentes.** O servidor expõe prompts MCP (`nanobanana_image`, `nanobanana_edit`, `chatgpt_image`), que
  no nycode viram `/mcp__azam-images-bridge__<prompt>`. O agente do nycode só escreve e revisa prompts: nunca chama a
  geração nem dirige o navegador.
- **D8. Limitação conhecida.** O nome do span OTLP continua `tools/call generate_image` nas duas tools. A tool real
  fica em `gen_ai.tool.name` e no campo `tool` de `calls.jsonl`.
- **D9 (live, 2026-12-11). Clique só no que recebe o ponteiro.** `flow_click` e o `tile_menu` só clicam quando três
  condições valem juntas. Até lá, releem a cada 50 ms dentro do prazo do passo (o `tile_menu` espera até 15 s).
  - O centro do elemento passa no teste de `document.elementFromPoint`.
  - A opacidade efetiva é ≥ 0,99.
  - Nenhuma animação finita da linha do tempo do documento roda no elemento ou nos ancestrais.
  - Motivo em Surpresas S2 e S5.

## Mudanças de contrato (antigo → novo)

| Superfície | Antigo | Novo | Testes e docs |
|---|---|---|---|
| `tools/list` | 2 tools (`generate_image`, `bridge_status`) | 4 tools (+ `generate_image_nanobanana`, `nanobanana_status`) e a capacidade `prompts` com 3 prompts | `tools_list_shows_every_tool_with_input_and_output_schemas` (esperava 2), README, CHANGELOG |
| Timeout da carga da página | "ChatGPT page did not finish loading in time" | "The page did not finish loading in time" (mesmo `error_kind` `timeout`) | CHANGELOG |
| `calls.jsonl` | sem `tool` | campo `tool`; linhas antigas sem o campo contam como `generate_image` | `src/telemetry/report.rs`, `docs/architecture.md` |
| `bridge_status` | última chamada e contagem de 24 h de todas as linhas | só as linhas de `generate_image` (`nanobanana_status` filtra as suas) | `src/status.rs` |
| CLI e ambiente | `login` | `login [--nanobanana]` e `AZAM_IMAGES_FLOW_URL` | README, `docs/operations.md` |
| `instructions` do servidor | só o GPT | os dois provedores e quando usar cada um | `src/mcp/mod.rs` |

Os textos de erro do GPT e todos os `error_kind` ficam iguais. O NanoBanana não cria um `ErrorKind` novo.

## Pesquisa

Consultas e fontes de 2026-12-11 (handback do `perplexity-scout`; Perplexity com 3 de 4 chamadas, Brave
`brave_llm_context` com 3 de 4, 12 páginas lidas). "Lida" quer dizer que a página foi aberta e a frase conferida.

| Tema | Fonte | Estado |
|---|---|---|
| Descrever a cena em prosa, não listar palavras-chave; prompt positivo; template fotorrealista | https://developers.googleblog.com/en/how-to-prompt-gemini-2-5-flash-image-generation-for-the-best-results/ (2025-08-28) | lida |
| Câmera e luz primeiro, camadas passo a passo, referências rotuladas "image 1/2", HEX e fontes no texto | https://docs.cloud.google.com/gemini/platform/models/capabilities/gemini-image-generation-best-practices (2026-12-05) | lida |
| Estrutura assunto/composição/ação/local/estilo, texto entre aspas, proporção descrita | https://deepmind.google/models/gemini-image/prompt-guide/ (2026-04-29) | lida |
| Nano Banana 3: 1K/2K nativos, até 14 referências, níveis de raciocínio, SynthID e C2PA | https://blog.google/innovation-and-ai/models-and-research/gemini-models/nano-banana-3/ (2026-12-08) | lida |
| Nano Banana 2 | https://blog.google/innovation-and-ai/technology/ai/nano-banana-2/ (2026-03-19) | lida |
| Modelos do Flow; o Pro sai em 2026-12-22 | https://support.google.com/flow/answer/16352836 | lida |
| 0 crédito, cotas diárias por modelo; falha bloqueada não conta | https://support.google.com/flow/answer/16729550 | lida |
| Política de uso de IA generativa | https://policies.google.com/terms/generative-ai/use-policy | lida |
| Termos gerais do Google (meios automatizados) | https://policies.google.com/terms | lida |

Cotas diárias (16729550): Nano Banana 3 1K 20/150/600 (sem plano/Plus e Pro/Ultra), 2K –/75/300; 2.1 e 2 Lite
compartilham 400/1000; upscale 2K 200/500; 4K só Ultra (200); 8K só Ultra (50).

Lacunas:
- Os Termos próprios do Flow não foram lidos. Não há prova de que o Flow permita ou proíba automação; o risco é o do
  [ADR 0009](decisions/0009-risco-tos-aceito-uso-sob-demanda.md), estendido pelo ADR 0011.
- Algumas práticas vêm só de snippet: a cláusula "Change nothing else" e os nomes por personagem.
- Não há guia oficial de infográficos.
- Os preços por imagem vêm só de terceiros e não são usados.

## Surpresas

- **S1 (mapa ao vivo).** Nos rádios de raciocínio, o texto é só "Baixo", "Médio" ou "Alto"; a descrição ("Rápido e
  eficiente"…) fica em `aria-description` do `mat-button-toggle`.
  - O primeiro fixture punha a descrição dentro do rádio.
  - Com ele, a suíte de fixture ficou vermelha: 10 de 17 falharam com
    `o Flow não aceitou reasoning "Alto" (modelo Some("Nano Banana 3"), proporção Some("1:1"))`.
  - O defeito estava no fixture, não no código. O fixture passou a imitar o DOM real e a suíte ficou verde, 17 de 17.
- **S2 (live, 2026-12-11).** Os menus do Material no Flow perdem cliques enquanto abrem. Isso vale para o menu do
  bloco, o submenu de download, o menu de modelos e o de proporções.
  - **Sintomas.** A geração de padrões (#2 no ledger) terminou `ok`, mas o download saiu pelo fallback `page_fetch`.
    A asserção de 2048 px passou porque o `=s0` de uma geração 2K nativa tem 2048×2048. O par com referência (#3)
    falhou com `download_invalid`, "o download não começou", depois de 195 s.
  - **Evidência.** Sondas CDP somente leitura (`/tmp/flowmap/menu_probe*.py`, `opacity_probe.py`), sem selecionar
    nem enviar.
  - **Quadro a quadro.** No primeiro quadro (~10 ms) o item já passa no teste de ponto, mas com opacidade 0. Depois o
    painel ganha `mat-menu-panel-animating`, com `pointer-events: none`, de ~25 a ~160 ms. Nesse intervalo
    `elementFromPoint` devolve o `div.cdk-overlay-pane`.
  - **Causa.** O fluxo clicava no primeiro quadro em que o item aparecia, e o clique caía no painel.
  - **Repetição manual.** O mesmo roteiro do bridge (`dl_replay.py`), com o submenu já assentado, baixou
    normalmente: `downloadWillBegin` e depois `completed`.
  - **Correção:** D9.
- **S3 (sonda).** O botão de upload do seletor "+" é `button.sidebar-upload-btn`, com o texto "Fazer upload de mídia".
  - O primeiro seletor css (`button.sidebar-upload-button`) errava.
  - A segunda alternativa css (o ícone `upload`) achava o botão, por isso a estratégia registrada era `css`.
  - O seletor e o fixture passaram a usar a classe real.
- **S4 (sonda).** O Iniciar geração desabilitado (composer vazio) fica coberto pelo invólucro
  `flow-generate-icon-button`. O envio não usa `flow_click`: espera habilitar e tem a sua própria lógica, então nada
  muda.
- **S5 (live 2, 2026-12-11).** A D9 da S2 ainda perdia cliques em duas situações.
  - **Sintoma 1.** `live_nanobanana_defaults_give_one_native_2k_square` falhou no passo `settings` com
    `o Flow não aceitou a proporção "1:1" (modelo Some("Nano Banana 3"), proporção Some("16:9"))`. Nada foi enviado.
  - **Sintoma 2.** `live_nanobanana_reference_wide_pair` terminou `ok`, mas a imagem 2 saiu pelo fallback: `titles`
    `["Pixel_creature_on_grassy_hill_…", null]`.
  - **Evidência.** Sondas CDP (`/tmp/flowmap/open_probe.py`, `sequence_probe.py`, `tile_probe2.py`) com amostras
    seguidas.
    1. Logo depois do clique que abre o menu, o painel aparece já na posição final, opaco e clicável, com
       `_mat-menu-exit` ainda ativa (~1–20 ms). É o estado inicial `void` do painel do Material.
    2. Só depois começa `_mat-menu-enter`, de opacidade 0 e escala 0,8. Por fim vem `mat-menu-panel-animating`.
  - **Reprodução.** A sonda que clica no primeiro quadro clicável reproduziu a perda duas vezes: proporção 1:1 → 16:9
    e modelo 2.1 → 3 ficaram sem efeito, e o menu fechou sem selecionar.
  - **Causa do sintoma 2.** O toast "O download da imagem foi concluído. Dispensar" (`mat-snack-bar-container`,
    retângulo 915,80 a 1271,168) cobre por ~5,5 s o "Mais opções" do bloco da direita. O `tile_menu` clicava sem teste
    de ponto, acertou o toast e o `download_item` não apareceu em 8 s, o que acionou o fallback.
  - **Correção.** Duas mudanças, ambas parte da D9:
    - o teste de ponto passou a exigir "nenhuma animação finita da linha do tempo do documento no elemento ou nos
      ancestrais";
    - o `tile_menu` passou a usar o mesmo teste.
  - **Detalhe.** A animação ligada ao scroll do `mat-sidenav-container` (`ScrollTimeline`, nunca termina) fica de
    fora. Sem esse filtro, a primeira versão da sonda nunca clicava.
  - **Verificação.** Com a regra nova, a sonda clicou os três menus do download, a 180, 166 e 213 ms, e o download
    começou.
- **S6 (gate, 2026-12-11).** A primeira rodada do gate, no commit `0e3f045`, ficou vermelha só no estágio `coverage`:
  `src/flow/settings.rs` teve 75,93% (< 80%). Todos os testes passaram.
  - **Causa.** O teste `check_ui_maps_elements_and_live_options_without_sending` (`tests/flow/status.rs`) tinha `live_`
    no nome. O `--skip live_` do `coverage` casa substring e o pulou: "22 passed; 1 filtered out" no binário `flow`.
    Ele é o único teste que exercita `inspect_flow` e `menu_entries`, as linhas 221–267 que o relatório de cobertura
    deu como descobertas.
  - **Reincidência.** Em 2026-11-25 o mesmo filtro pulou um teste de Xvfb. A regra ficou só em `docs/testing.md`.
  - **Correção.** O teste virou `check_ui_maps_elements_and_current_options_without_sending`, com as mesmas
    asserções. O estágio `static` ganhou `live_names`, que falha com qualquer `fn` com `live_` no nome fora de
    `tests/live.rs`.
    - Vermelho observado antes do renome: `live_ in a function name outside tests/live.rs …
      tests/flow/status.rs:16`.
    - Verde depois: `test names ok`.
  - **Contrato do teste.** Antes: o nome tinha `live_` e o teste ficava fora do gate. Agora: o mesmo corpo roda no
    `coverage`. A prova de que o teste estava errado é o log do gate
    (`~/.cache/git-deliver/azam-images-bridge/20261211T055441Z-gate/gate.log`).
- **S7 (gate, 2026-12-11).** A rodada 2 também cairia no estágio `security`: três avisos da RustSec, publicados
  depois do último CI verde da `main`, todos no `serde_json` 1.0.154 e corrigidos em 1.0.157:
  RUSTSEC-2026-0649 (`RawValue` a partir de `Map`), RUSTSEC-2026-0650 (estouro de pilha ao ler `Value`) e
  RUSTSEC-2026-0659 (mensagem não UTF-8 com chave `bool`).
  - **Achado num pré-teste.** Rodei só o estágio `security`, que não compila nada, antes da rodada completa. O
    `Cargo.lock` desta branch é igual ao da `main`, então a `main` também estava vermelha.
  - **Alcance.** O código não usa `RawValue` (0649). O JSON que o bridge lê vem do cliente MCP e do Chrome pelo CDP,
    os dois locais (0650 e 0659).
  - **Correção no mesmo PR, num commit próprio.** `fix(deps): serde_json 1.0.157 (RUSTSEC-2026-0649, -0650, -0659)`
    muda só o `Cargo.lock` (2 linhas) e o CHANGELOG (`Security`).
    - **Plano inicial:** um PR separado, na branch `fix/deps-serde-json-advisories`, que entraria na `main` antes da
      feature. Assim, reverter um dos dois não desfaria o outro.
    - **Por que mudou:** cada gate completo leva uns 15 min e morre num OOM global da máquina (S8). Com o ruleset
      `strict`, a feature precisaria de outro gate local depois do merge da correção, então seriam dois gates. Com
      tudo no mesmo PR, é um gate só.
    - **Custo:** o squash junta tudo num commit da `main`. Para reverter só a correção, é preciso desfazer duas
      linhas do `Cargo.lock`.
    - A branch do plano inicial nunca foi publicada e é removida.
  - **Verificação no worktree do PR.**
    - `cargo deny --locked check`: saída 0 ("advisories ok, bans ok, licenses ok, sources ok").
    - `osv-scanner scan source -L Cargo.lock`: só acusa o RUSTSEC-2026-0543 do `chrono`, exceção aceita em 2026-11-25
      no `deny.toml`.
  - **Ficam como alerta**, sem falhar o gate: `serde`, `serde_core` e `serde_derive` 1.0.229 e o
    `pin-project-lite`, marcados como *yanked*.
- **S8 (gate, 2026-12-11).** As duas tentativas do gate do PR de dependências (head `992498f`) morreram no estágio
  `coverage` por falta de memória na máquina, não por defeito do código. Uma aos 339 s e outra aos 346 s; o
  `git-deliver` registrou `rc=-15` nas duas.
  - **Evidência (`journalctl -k` e `--user`).**
    - Houve OOM global às 03:22:15–17 e às 03:37:49. As vítimas foram o `sccache`, o Chrome do teste (num scope
      `app-com.google.Chrome-*` próprio) e o `cargo`.
    - O scope do gate terminou com `oom-kill`. A `OOMPolicy=stop` do systemd então encerra o resto do scope com
      SIGTERM, daí o -15.
    - Entre 03:39 e 03:41 houve mais 14 mortes por OOM: o `sccache` em laço de reinício, renderizadores do Brave
      e o `chrome-headless` de outra sessão.
  - **Por que o gate morre primeiro.** O wrapper `~/.local/lib/build-slice/bin/cargo` põe `oom_score_adj` = 500
    em todo build, e os filhos herdam. É a política do dono: builds morrem antes de renderizadores (300) e apps
    (100). Os testes do gate (o binário e o Chrome) herdam esse valor. Num OOM global, o kernel escolhe um processo
    do gate mesmo que ele seja pequeno e não seja a causa. A política não foi alterada.
  - **Quem ocupava a memória.** Outras cargas da máquina: 25 a 28 de 30 GiB de RAM e a swap (31 GiB) esgotada.
    - Um benchmark de outra sessão: 35 contêineres (`pytorch-model-recovery`, `crack-7z-hash`,
      `extract-moves-from-video`, `regex-chess`, `postgres`…), com limite de 2 a 4 GiB cada.
    - Servidores vite e Playwright, o Blockbench e o `bedrock_server`.
    - O `rust-analyzer` desta sessão, com 1,46 GiB em swap, foi encerrado.
  - **O teste que falhou** (`options::a_slow_conversation_waits_for_hydration_and_plus`, do GPT) falhou no mesmo
    segundo em que o Chrome foi morto. Na tentativa seguinte ele passou, e o diff só muda o `serde_json` no
    `Cargo.lock`.
  - **O que ficou provado.** O estágio `security`, rodado sozinho no head `992498f`, passou (`gate: security ok`). Os
    estágios `static` e `test` passaram nas duas tentativas.
  - **Mitigação.** Nenhum processo de outro projeto foi encerrado, e a política de OOM não foi mudada.
    - **Ajustes de build no gate final.** Os checks e os resultados são os mesmos; só muda como o compilador roda.
      - `CARGO_BUILD_JOBS=4`. O pico de 3,3 GiB medido no scope com os 12 jobs do wrapper vem de vários alvos de
        teste compilando ao mesmo tempo.
      - `RUSTC_WRAPPER=` (vazio), que desliga o `sccache`. O servidor dele, compartilhado e com `oom_score_adj` 500,
        foi morto por OOM umas 20 vezes entre 03:20 e 04:10, e cada morte quebra as compilações em curso. O cache do
        `target/` do próprio cargo continua valendo.
    - **Janela para começar.** Nenhuma morte por OOM no `journalctl -k` nos últimos 5 min, `MemAvailable` ≥ 4 GiB e
      `MemAvailable` + `SwapFree` ≥ 5 GiB, em 2 amostras seguidas de 20 em 20 s. O gate precisa de uns 2 GiB.
      - As tempestades de OOM vieram às 03:22, 03:27, 03:37, 03:39–03:46, 04:02 e 04:07–04:08. Só um intervalo
        passou de 15 min, que é a duração do gate.
      - Os critérios mais rígidos não abriam janela: 10 min sem OOM com 6 a 8 GiB, e depois 5 min com 5 GiB e 8 GiB
        contando a swap. Em 74 amostras das 03:51 às 04:19, a swap livre ficou quase sempre abaixo de 2 GiB e a RAM
        disponível oscilou entre 1 e 10 GiB.
      - Uma tentativa que falha só custa tempo, porque o gate é a primeira vítima do OOM e não ameaça as outras
        cargas.
    - **Script.** `~/.cache/azam-images-bridge/gate-when-quiet.sh` faz a espera só lendo `/proc/meminfo` e o journal.
      Depois roda `git-deliver gate --check gate=scripts/gate.sh`.
    - **Nova tentativa só com OOM comprovado**, até 6 tentativas em 8 h. Conta como comprovado:
      - o journal do usuário registra o próprio scope do gate (`run-p<pid do bash do gate>-i*.scope`) com
        `Failed with result 'oom-kill'`;
      - ou o kernel matou por OOM, durante o gate, um `chrome` com o `oom_score_adj` 500 dos builds. O Chrome dos
        testes sai do scope do gate.
    - Qualquer outra falha para na hora, sem nova tentativa.

## Evidência

Os caminhos em `/tmp` citados neste registro já não existem: logs, sondas `/tmp/flowmap/` e a cópia
`/tmp/nycode-e2e-out`. O `/tmp` desta máquina é tmpfs, e o `tmp-guard` apaga por idade o que fica parado por ≥ 30 min
com o `/tmp` acima de ~80%. Os números e as mensagens de cada etapa ficam transcritos aqui. As imagens e o
`calls.jsonl` de cada `call_id` ficam em `~/.local/share/azam-images-bridge/out/` e `~/.local/state/azam-images-bridge/`.
Os logs dos gates ficam em `~/.cache/git-deliver/`.

### Fixture (Chrome + Xvfb `:94`, `tests/fixtures/fake-flow.html`)

| Etapa | Resultado | Log |
|---|---|---|
| Primeira suíte, com o fixture infiel nos rádios (S1) | vermelho: 7 ok, 10 falhas | `/tmp/flow-tests.log` |
| Fixture fiel aos rádios | verde: 17/17 | `/tmp/flow-tests2.log` |
| S2, vermelho 1: o fixture imita o `pointer-events: none` dos menus; código antigo | vermelho: 5 ok, 12 falhas (`o Flow não aceitou a proporção "1:1" …`, `send_ignored` virou `internal`) | `/tmp/flow-red-anim.log` |
| S2, verde 1: `flow_click` com teste de ponto | verde: 17/17 | `/tmp/flow-green-anim.log` |
| S2, vermelho 2: o fixture também imita o primeiro quadro transparente; código só com o teste de ponto | vermelho: 0 ok, 7 falhas em `generate::` | `/tmp/flow-red-opacity.log` |
| S2, verde 2: teste de ponto e opacidade ≥ 0,99 | verde: 17/17 | `/tmp/flow-green-opacity.log` |
| S5, vermelho A: o fixture imita o primeiro quadro opaco com a animação de saída (30 ms) e o toast que cobre a primeira linha (1,5 s); código da D9 sem a regra de animação | vermelho: 0 ok, 7 falhas em `generate::` (`o Flow não aceitou a proporção` ×4, `o modelo` ×2) | `/tmp/flow-red-exitframe.log` |
| S5, vermelho B: só a regra de animação; `tile_menu` ainda sem teste de ponto | vermelho: 6 ok, 1 falha (`settings_are_applied_and_every_image_is_downloaded`: `titles` `["Gerada_3_…", null, "Gerada_1_…"]`) | `/tmp/flow-red-toast.log` |
| S5, verde: regra de animação e `tile_menu` com teste de ponto | verde: 17/17 | `/tmp/flow-green-settled.log` |

Asserções novas que pegam a regressão de S2 no futuro:
- `settings_are_applied_and_every_image_is_downloaded` exige que nenhuma imagem use o fallback (sem a estratégia
  `download` em `calls.jsonl`).
- O helper `nanobanana()` de `tests/live.rs` exige um `title` por imagem, que só o download pelo menu traz.

Sem Chrome: `tests/flow` 6 ok e `tests/contract` 8 ok.

## Ledger de gerações reais

Cada geração usa a conta Google do dono no projeto do Flow (cota diária, sem crédito). Uploads e downloads não são
gerações, mas ficam aqui porque também tocam a conta. IDs de mídia só com o prefixo.

| # | Quando | Caso | Resultado |
|---|---|---|---|
| 1 | sessão anterior, mapeamento manual por CDP | 1 geração (mídia `b56c7489…`); 3 uploads (`ref-red`, `ref-green`, `ref-blue`); downloads 1K, 2K e 4K da mesma mídia (2 upscales) | ok: JPEG 1024², 2048² e 4096² |
| — | 2026-12-11, `live_nanobanana_check_ui_maps_the_real_project` | só leitura | ok, não conta |
| 2 | 2026-12-11 04:36 UTC, `live_nanobanana_defaults_give_one_native_2k_square` | Nano Banana 3, 1:1, 2k, alto, x1 | `ok` em 50,4 s, call_id `01a26362-d7de-719e-a765-bfbaf2328f3b`; download pelo fallback (S2): JPEG 2048×2048, 526 KB |
| 3 | 2026-12-11 04:39 UTC, `live_nanobanana_reference_wide_pair` | 1 upload (`docs/evidence/sota/live-reference.png`) e 1 geração de 2 imagens: Nano Banana 2.1, 16:9, x2 | erro `download_invalid` em 195 s (S2), call_id `01a26363-9d89-771d-abbf-4c4b119d45ca`; as 2 imagens ficaram no projeto |
| — | 2026-12-11, sondas de S2 | menus abertos e fechados sem seleção; 1 download do original de uma mídia existente (`dl_replay.py --click-size`) | não conta |
| — | 2026-12-11 05:05 UTC, rodada live 2, `live_nanobanana_check_ui_maps_the_real_project` | só leitura | ok, não conta |
| — | 2026-12-11 05:05 UTC, rodada live 2, `live_nanobanana_defaults_give_one_native_2k_square` | erro no passo `settings` (S5), call_id `01a2637e-2320-7570-ac43-e91a94f602b6`; nada enviado | não conta |
| 4 | 2026-12-11 05:05 UTC, rodada live 2, `live_nanobanana_reference_wide_pair` | 1 upload (`docs/evidence/sota/live-reference.png`) e 1 geração de 2 imagens: Nano Banana 2.1, 16:9, x2 | `ok` em 49,8 s, call_id `01a2637e-46d8-73a0-93c7-982d521ddc07`; JPEG 1376×768 (689 KB e 182 KB); imagem 2 pelo fallback (S5) |
| — | 2026-12-11, sondas de S5 | proporção trocada para 1:1 e tentativas de troca de modelo e proporção, sem envio; 1 download negado pelo CDP e 1 download do original da imagem 1 do #4 | não conta |
| — | 2026-12-11 05:33 UTC, rodada live 3, `live_nanobanana_check_ui_maps_the_real_project` | só leitura | ok, não conta |
| 5 | 2026-12-11 05:34 UTC, rodada live 3, `live_nanobanana_defaults_give_one_native_2k_square` | Nano Banana 3, 1:1, 2k, alto, x1 | `ok` em 38,4 s, call_id `01a26397-e773-7411-8bf7-4cc52c6f8f59`; download pelo menu: JPEG 2048×2048, 2,37 MB |
| 6 | 2026-12-11 05:35 UTC, rodada live 3, `live_nanobanana_reference_wide_pair` | 1 upload (`docs/evidence/sota/live-reference.png`) e 1 geração de 2 imagens: Nano Banana 2.1, 16:9, x2 | `ok` em 56,7 s, call_id `01a26398-7e43-7471-9b4c-e83f11d6033f`; as 2 pelo menu: JPEG 1376×768 (699 KB e 719 KB) |
| — | 2026-12-11 05:39 UTC, E2E pelo nycode (`nycode -p`, claude-sonnet-5-5) | `nanobanana_status` com `check_ui`, só leitura; a primeira tentativa morreu antes de qualquer tool (OAuth do provedor padrão expirado) | ok, não conta |
| 7 | 2026-12-11 05:41 UTC, E2E pelo nycode: template `/nanobanana` com a ideia "farol de pedra num penhasco ao pôr do sol, aquarela" e `16:9` | o modelo leu a skill e o `prompting.md`, carregou a tool com `tool_search` e fez 1 chamada: Nano Banana 3, 16:9, 2k, alto, x1, `output_dir` `/tmp/nycode-e2e-out` | `ok` em 32,6 s, call_id `01a2639e-27d6-7089-845e-5447c594a6c9`; download pelo menu: JPEG 2720×1530, 3,6 MB; cópia 0644 |

Gerações nesta sessão: 6 (9 imagens), todas no projeto do Flow e registradas acima.

## Harness do nycode

As peças ficam fora deste repositório. `~/.nycode/agent` é um repositório git local, sem remote, com lista branca. A
skill, o agente e o template não são versionados lá; o `mcp.json` é.

| Peça | Caminho (em `~/.nycode/agent/`) | Custo sempre carregado | Sob demanda |
|---|---|---|---|
| Skill visível `azam-images` (os dois provedores) | `skills/azam-images/SKILL.md` | descrição de 342 bytes na lista de skills | 8,3 KB quando lida |
| Referência de prompt | `skills/azam-images/references/prompting.md` | 0 | 9,2 KB |
| Agente `image-prompt-engineer` | `agents/image-prompt-engineer.md` | descrição de 198 bytes na lista de subagentes | 2,4 KB no processo filho |
| Template `/nanobanana` | `prompts/nanobanana.md` | descrição de 90 bytes na lista de comandos | 1,5 KB quando usado |
| Servidor MCP `azam-images-bridge` | entrada em `mcp.json` (`exposure: deferred`, `timeout: 600`, `env` com `DISPLAY` e `AZAM_IMAGES_FLOW_URL`) | 1 linha na seção `mcp_servers` (descrição de 317 bytes) | 4 tools via `tool_search` e 3 prompts |

O custo sempre carregado somado é de ~950 bytes.

Decisões:
- **A skill é o ponto de entrada.** Ela traz a escolha do provedor, as opções, as cotas e o diagnóstico.
  - O `prompting.md` só entra quando o pedido não é trivial.
  - Só cita frases verificadas na pesquisa. O que veio só de snippet está marcado como **ours** (personagem
    consistente, infográfico).
- **O agente só escreve e revisa (D7).** Ferramentas: `read, grep, find`; nega `edit, write, bash`. Ele devolve o
  prompt e o JSON dos argumentos, e a sessão principal faz a única chamada.
- **O template e os prompts MCP coexistem.**
  - O template `/nanobanana` passa pela skill e pelo self-check.
  - Os prompts MCP (`/mcp__azam-images-bridge__nanobanana_image`…) vêm do servidor e funcionam em qualquer cliente
    MCP.
- **Bedrock fica como está.** A entrada do projeto bedrock continua `enabled: false`, por decisão do dono em
  2026-12-10. Ela tem `command` e por isso substitui a global dentro daquele projeto, quando o config do projeto
  carrega.
  - **Observado em 2026-12-11.** Numa sessão `nycode -p` no bedrock, a seção `mcp_servers` listou o bridge global
    e nenhum servidor do projeto (`minecraft`, `bds-console`…), e o `nycode mcp list` de lá também.
  - **Hipótese, não confirmada na doc.** O bedrock tem confiança salva, mas o digest em `trust-digests.json` é de
    antes da mudança de hoje às 02:25 em `.nycode/`: o link `skills` aponta para `.agents/skills`, de onde a skill
    `azam-images` do projeto saiu às 02:28, fora desta tarefa.
  - **O que mantém a regra hoje.** O `AGENTS.md` do bedrock carrega mesmo sem confiança e diz que o bridge está
    desligado lá. A skill global ganhou a regra "a regra do projeto vence".
  - **Como restaurar a segunda camada.** Um `/trust` no bedrock traz de volta a entrada `enabled: false` do projeto.
    O bedrock não foi alterado.
- **A skill global foi criada do zero.** Ela não existia antes desta tarefa: os scans de skills do harness listam
  `azam-images` em 2026-11-25 e não a listam de 2026-11-30 a 2026-12-10, quando o de 2026-12-10 tem 284 skills.

Checagens:
- `check-agents.py image-prompt-engineer.md`: OK.
- `check-instructions.py`: 0 problemas. A primeira rodada acusou `nano-banana-3` entre crases no template como
  "nome desconhecido"; o template passou a escrever pares `parâmetro: valor`.
- `arg-expansion-check.mjs`: `[]`.

Rollback:
- **`mcp.json`:** `cp -p ~/.nycode/agent/mcp.json.bak-2026-12-11-nanobanana ~/.nycode/agent/mcp.json`, ou apagar a
  chave `azam-images-bridge`. O diff da mudança é só a entrada nova (+13 linhas).
- **Skill, agente e template:** apagar `skills/azam-images/`, `agents/image-prompt-engineer.md` e
  `prompts/nanobanana.md`. O estado anterior não tinha nenhum dos três.
- **Binário:** `~/.local/share/azam-images-bridge/bin/azam-images-bridge.prev` é a versão de 2026-11-25, e
  `azam-images-bridge.v0.1.0` continua lá.

## Resultados

Tudo de 2026-12-11, com o código final desta branch.

| Verificação | Resultado | Evidência |
|---|---|---|
| Fixture do Flow (Chrome + Xvfb) | 17/17 | `/tmp/flow-green-settled.log` |
| Unitários de `flow::selectors` | 3/3 | `cargo test --bin azam-images-bridge flow::selectors` |
| `cargo clippy --all-targets -D warnings` e `cargo fmt --check` | limpos | saída vazia |
| Live no projeto real, rodada 3 (A2, A3, A4, A7) | 3/3: `check_ui`, padrões (2048×2048 pelo menu) e par com referência (2× 1376×768 pelo menu, com `titles`) | `/tmp/flow-live3.log`, ledger #5 e #6 |
| E2E pelo nycode: registro (A9) | `nycode mcp list --json`: `azam-images-bridge` global `connected`, 4 tools; binário da branch instalado em `~/.local/share/azam-images-bridge/bin/` (`.prev` guardado) | saída do comando |
| E2E pelo nycode: status (A7) | `nanobanana_status` `check_ui`: URL configurada, login `ok`, nenhum elemento `missing`, 4 modelos, 14 proporções; US$ 0,05 | `/tmp/nycode-e2e-status.json` |
| E2E pelo nycode: geração (A2, A9) | `/nanobanana` → skill → `prompting.md` → 1 chamada → 2720×1530 pelo menu, cópia em `/tmp/nycode-e2e-out` | `/tmp/nycode-e2e-gen.jsonl`, ledger #7 |
| Harness (A9) | `check-agents` OK, `check-instructions` 0 problemas, `arg-expansion` `[]` | seção Harness |
| Estrutura | nenhum arquivo de código próprio acima de 800 linhas (maior: `src/flow/generate.rs`, 656); `src/flow/` e `tests/contract/` com 7 arquivos | `structure.py` só acusou `target/` (gerado e ignorado pelo git) |
| Test gaming (`test-gaming-check`) | TRAVESSURA, 22 achados, todos justificados abaixo | `doces.py --base main` |

Achados do `test-gaming-check`, mantidos com justificativa:
- **21 `skip-added`.** São os `#[ignore = "requer Chrome + Xvfb (DISPLAY)"]` dos 17 testes novos de `tests/flow/`, o
  comentário de módulo de `tests/flow/main.rs` que cita o `#[ignore]` e os 3 `#[ignore = "Google Flow real…"]` de
  `tests/live.rs`.
  - Os testes com Chrome já eram `#[ignore]` na `main` (11 só em `tests/contract/basic.rs`). O estágio `coverage`
    do gate os roda com `--include-ignored --skip live_` (`scripts/gate.sh`), então eles não são pulados. A exceção
    era o teste de `check_ui` com `live_` no nome, renomeado (S6). O estágio `static` agora barra esse caso.
  - Os `live_*` são `#[ignore]` pela regra do repositório (ADR 0009) e rodaram à mão, com autorização (ledger).
  - Nenhum teste existente perdeu asserção ou foi apagado.
- **1 `special-case` em `src/flow/selectors.rs:22`.** É falso positivo: o literal `'none'` é o
  `display !== 'none'` do teste de visibilidade, dentro da string JavaScript `PRELUDE`.

Gate e entrega:
1. A sessão principal roda o gate longo (`git-deliver gate --check gate=scripts/gate.sh`) numa janela calma (S8). A
   prova fica gravada para o head.
2. O `git-delivery` roda o `git-deliver ship` com o mesmo `--check`. O gate é pulado (`proof_valid`), e ele publica
   o PR squash para a `main`, espera o CI (`static`, `test`, `coverage`, `security`, exigidos pelo ruleset) e faz o
   merge.

| Rodada | Head | Resultado |
|---|---|---|
| 1 | `0e3f045` | vermelho só no `coverage` (S6). Os estágios `static` e `test` passaram; o `security` não chegou a rodar. Nada foi publicado. |
| 2 e 3 | `992498f` (PR de dependências, abandonado) | duas tentativas mortas por OOM global no `coverage`, aos 339 s e 346 s (S8). O `security` sozinho passou. Nada foi publicado. |
| 4 | o head final da branch: feature, correção de S6, commit do `serde_json` e este registro | registrado no PR e no relatório final, porque este registro faz parte do commit testado |

Na rodada 1, o runtime do worker (rota `antigravity-acp2`) deixou um `skills/system/run-workflow/SKILL.md` não
rastreado no repositório. O `git-deliver` o manteve fora do commit (`--keep-local`), e ele foi apagado depois.
