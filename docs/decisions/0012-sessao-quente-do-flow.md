# ADR-0012: Sessão quente do Chrome no NanoBanana, compartilhada entre processos

```yaml
status: accepted
date: 2026-12-11
```

## Context and Problem Statement

Hoje cada chamada do NanoBanana:
- pega o lock do perfil do Flow;
- lança um Chrome novo, carrega o projeto e confere o login (3–4 s);
- no upload de referências, passa de novo pelo diálogo de direitos, que reaparece em toda página nova;
- no fim, fecha o Chrome.

Uma pessoa não relança o navegador a cada imagem: mantém a aba do projeto aberta enquanto itera. O dono pediu o
bridge "performático" e agindo "como humano acessando" (registro
[2026-12-11-nanobanana-humano-desempenho](../2026-12-11-nanobanana-humano-desempenho.md)).

Restrições:
- Vários processos `serve` coexistem: cada sessão do nycode lança o seu. O perfil do Chrome só aceita uma instância
  viva; um segundo lançamento no mesmo perfil é repassado à instância que já existe.
- A máquina está com pouca memória, e houve OOM global em 2026-12-11.
- Nenhuma chamada pode deixar um Chrome órfão sem dono (testes de cancelamento e SIGTERM).

## Considered Options

- Manter o lançamento por chamada, como hoje.
- Sessão quente por processo: cada `serve` guarda o seu Chrome. Um segundo processo esperaria o primeiro fechar por
  ociosidade, ou daria `ocupado`.
- Sessão quente compartilhada: um arquivo de estado fora do perfil diz qual Chrome está quente. Qualquer processo
  `serve` se conecta a ele por CDP com o lock do perfil, que continua serializando as chamadas, e qualquer processo
  fecha por ociosidade.

## Decision Outcome

Escolhida a sessão quente compartilhada, com fechamento após 5 min sem uso.

- **Tempo configurável.** `AZAM_IMAGES_FLOW_IDLE_SECONDS` muda o tempo de ociosidade; `0` desliga a sessão quente.
- **Estado.** O estado fica em `<AZAM_IMAGES_HOME>/flow-browser.json` (0600, escrita atômica, sempre sob o lock),
  fora do perfil: PID, grupo, porta CDP, início, último uso, processo que lançou e a última posição do cursor, que a
  próxima chamada restaura para o cursor não "teletransportar".
- **Validação do PID.** Um processo só se conecta, ou mata, um PID vivo, líder do próprio grupo, cuja linha de
  comando tenha o `--user-data-dir` do perfil do Flow como argumento inteiro. Isso protege contra PID reaproveitado.
- **Reuso.** O reuso conecta na aba do projeto e aperta Escape. A conferida de login segue rodando, mas é instantânea
  com a aba carregada. Uma aba que não responde é fechada e trocada por uma partida a frio na mesma chamada.
- **Fechamento.** Erro, timeout e cancelamento continuam fechando o Chrome. Só o sucesso deixa a aba quente.
- **Saída do processo.** Na saída (SIGTERM, SIGINT ou EOF), o processo fecha o navegador quente se o lock estiver
  livre, dando ao Chrome até 5 s para gravar os cookies antes do SIGKILL.
- **Código.** A sessão (lançar, reusar, soltar) fica em `src/browser/mod.rs`; o estado, a validação e o fechador
  ficam em `src/browser/warm.rs`.
- **GPT.** O provedor GPT não muda.

### Consequences

- **Bom:**
  - ~3–4 s a menos por chamada seguida;
  - sem o diálogo de direitos repetido;
  - a grade já carregada, então o `baseline` faz uma leitura só;
  - um padrão de uso mais próximo de uma pessoa, porque a aba fica aberta.
- **Ruim:**
  - ~0,5 GB de RAM ocupados enquanto quente;
  - um Chrome que sobrevive à chamada, o que muda a invariante "nenhum Chrome depois da chamada" para "nenhum Chrome
    depois de 5 min sem uso ou da saída do processo";
  - mais código de ciclo de vida, com o arquivo de estado e o fechador.
- **Risco: Chrome órfão sem nenhum processo `serve`,** por exemplo depois de um SIGKILL.
  - O próximo `serve` o fecha por ociosidade, ou o próximo lançamento varre o perfil.
  - O Chrome também morre se o Xvfb `:94` parar.
- **Risco: porta CDP aberta por mais tempo.** A porta de depuração em `127.0.0.1`, sem autenticação, fica aberta
  enquanto a sessão está quente (até 5 min após a última chamada), em vez de só durante a chamada.
  - Qualquer processo local do usuário pode controlar a sessão logada do Google por ela.
  - A exposição é a mesma de antes: uma máquina de usuário único e processos que já rodam como o dono. Só a
    janela de tempo cresce.
  - Para fechar a porta de vez, `AZAM_IMAGES_FLOW_IDLE_SECONDS=0`.
- **Rollback:** `AZAM_IMAGES_FLOW_IDLE_SECONDS=0` no `env` da entrada do nycode, sem build. Ou reverter o PR.
