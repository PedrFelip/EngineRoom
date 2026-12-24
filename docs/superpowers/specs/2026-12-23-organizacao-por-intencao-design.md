# Organização por intenção

Data: 23/12/2026. Estado: aprovado.

## Intenção

Ao abrir o app, a pessoa deve reconhecer o que estava fazendo e retomar com um
clique. Cada tela responde a uma intenção: continuar, jogar, revisar, treinar
ou encontrar uma partida.

## Metas

- Um ponto de partida com destaque para "Continuar".
- Partida e perfil de análise escolhidos na mesma página.
- Um só lugar para procurar revisões salvas.
- Cada ajuste no lugar em que é usado.

## Fora do escopo

- Novas modalidades de puzzle (seguem no roadmap de puzzles).
- Mover as pastas da barra lateral ou aplicar pastas a revisões salvas.
- Mudar motor, pontuação ou esquema dos bancos SQLite.

## O que não pode acontecer

- Perder sessões, pastas ou rascunhos ao atualizar.
- Deixar o workspace ilegível para a versão anterior do app.
- Início virar um painel de números: ele serve para agir.

## Abordagens consideradas

- **A. Arrumar cada tela:** menor risco, mas sem ponto de partida.
- **B. Organizar por intenção (escolhida):** nova tela Início.
- **C. Tudo em volta do tabuleiro:** quase uma reescrita; aperta as listas.

## Navegação

Início, Jogar, Revisar, Puzzles, Histórico; depois as sessões abertas, com
pastas, e Configurações no rodapé. O trilho recolhido segue a mesma ordem.

## Início

1. **Continuar**, em destaque: tabuleiro na posição atual, jogadores, estado
   ("Sua vez", "Analisando 12 de 40", "Análise concluída") e um botão. Até
   duas outras sessões abertas aparecem ao lado, como linhas.
2. **Hoje**: puzzle diário e meta do dia.
3. **Começar**: jogar, revisar uma partida, treinar puzzles.
4. **Recentes**: as três últimas revisões salvas, com "Ver histórico".

Regra de "Continuar": a última sessão visitada que ainda está aberta. Sem ela,
a primeira partida em andamento na ordem da barra lateral; depois, a primeira
revisão aberta. Partida encerrada só entra se foi a última visitada.

Estados: sem sessões, "Começar" ocupa o destaque. Sem revisões salvas,
"Recentes" some. Se os puzzles falharem, "Hoje" mostra só o acesso à tela.
Em janelas estreitas, uma coluna na ordem acima.

## Revisar

Uma página: origem, partida escolhida, perfil e "Iniciar análise".

- Arquivo, Chess.com e "Analisar partida" vindo de Jogar preenchem a partida,
  mostram um cartão com jogadores e a ação "Trocar partida".
- Em "Colar PGN", o editor continua visível.
- O perfil aparece sempre; "Iniciar análise" só habilita com partida válida.
- Os indicadores de etapa saem.

## Revisão

- **Resumo:** acurácia, gráfico, qualidade dos lances e treino.
- **Exportar:** diálogo aberto pelo botão do topo, com política, script,
  prévia e exportação. O botão deixa de exportar direto.
- **Menu "…":** só o que muda a leitura: motor ao vivo, feedback, linhas e
  tempo de busca. Threads e memória ficam em Configurações.

## Histórico

Lista só as revisões salvas, com busca. O filtro "Salvas | Abertas" e o nome
"Biblioteca" chegaram a ser feitos e saíram: a barra lateral e Início já
mostram as sessões abertas.

## Restrições técnicas

- `Page` é gravada no workspace. As variantes atuais mantêm o nome gravado;
  `Home` continua sendo a importação e muda só o rótulo.
- A nova variante de Início nunca é gravada: a versão anterior rejeitaria o
  documento inteiro. Em seu lugar grava-se `Home`.
- `Configure` continua existindo como o estado "partida já escolhida" da mesma
  página Revisar (arquivo ou partida encerrada). O formato gravado não muda.
- A última sessão visitada entra em `Globals` como campo opcional, com
  `serde(default)`.
- Navegação passa por `begin_transition` e `finish_transition`.
- Atualizar o histórico também ao entrar em Início. A leitura dos puzzles já
  existe (`Overview`) e não deve atrasar o primeiro quadro.
- Início só lê os puzzles locais. A busca por uma base mais nova continua
  acontecendo apenas ao abrir Puzzles.
- O início da análise vindo do Chess.com preserva avatar e lado do jogador,
  hoje definidos em `select_chesscom` só quando a página é `Configure`.

## Entregas

Cada uma é utilizável sozinha e termina com a sequência completa de
verificação do `AGENTS.md`.

1. **Revisar em uma página.** Junta importar e configurar. Atualiza
   `import.json`, `page-navigation.json` e os testes que esperam `Configure`.
2. **Resumo e ajustes.** Diálogo de exportação e menu "…" enxuto. Atualiza
   `preview-transition.json`, `check-preview.py` e `check-review-matrix.py`.
3. **Histórico.** Sem mudança de função; ver a seção acima.
4. **Início.** Nova página, regra de "Continuar" e abertura do app. Feita logo
   após a primeira, a pedido.

## Aceite

- Retomar a última sessão: um clique após abrir o app.
- Analisar um PGN colado: uma página e um botão.
- Workspaces gravados em qualquer página atual abrem sem perda, e o gravado
  pela nova versão abre na anterior.
- Início, Revisar e Histórico sem corte em 720x560, 1220x900 e 1440x1080, nos
  temas claro e escuro, com foco de teclado visível.
- Cenas headless para Início: com partida, com revisão em análise, vazio e com
  falha nos puzzles.

## Abertura do app

Sempre em Início. A última tela usada deixa de ser restaurada; sessões,
rascunho de importação e larguras dos painéis continuam sendo.

## A cargo de quem implementa

Textos finais, medidas, animações e divisão dos módulos.
