# Painel: Início, Revisar e Puzzles

Data: 23/12/2026. Estado: direção A (Painel) escolhida; desenho aprovado e implementado.
Substitui as seções Início, Revisar e Puzzles (tela inicial) da
[Mesa de estudo](2026-12-23-mesa-de-estudo-design.md). O resto dela continua valendo.

## Problema

As três telas são estreitas e boiam num fundo vazio, mostram pouco xadrez e dão o
mesmo peso a tudo. Puzzles é uma tabela de números.

## Metas

- Cada tela tem um destaque óbvio, com um tabuleiro ou a curva de rating.
- Em 1440×900, as três usam a largura da página e a ação principal aparece sem rolar.
- Início responde "o que faço agora?"; Revisar, "qual partida?"; Puzzles, "como estou
  indo e o que treino?".
- Nenhuma função atual se perde.

## Fora do escopo

Lateral, Ctrl K, Histórico, tela de Revisão, Jogar, o exercício de puzzle (exceto
mostrar o tema), motor, fórmula de rating e Rune. Análise do desempenho por tema.

## Não pode acontecer

- Acesso à internet sem a pessoa pedir.
- Número inventado: sem dados, a tela diz o que falta para mostrá-lo.
- Relógio de um puzzle correr antes de a pessoa abri-lo.
- Banco ou workspace deixar de abrir na versão anterior.

## Regras comuns

- **Largura:** até 1120, centralizada. Dois lados em 7:4 (Início e Puzzles) ou 1:1
  (Revisar).
- **Cartões:** fundo de cartão, sem borda, canto 12, recuo 20, espaço 16 entre eles.
  Só o que é um bloco próprio vira cartão; não há cartão dentro de cartão.
- **Hierarquia:** um título ou número grande por tela (24 em Início, 44 no rating) e
  uma ação verde. O resto segue os tamanhos atuais.
- **Cor com sentido:** verde de sucesso para vitória e meta, vermelho para derrota,
  sempre com texto ou forma junto.
- **Largura do conteúdo abaixo de 860:** uma coluna. **Abaixo de 520:** o tabuleiro de
  destaque cai para 160 e some a decoração que não informa.
- Cartão clicável funciona por teclado e tem nome para o leitor de tela. Gráficos têm
  um resumo em texto. "Reduzir animações" vale para os anéis e barras.

## Início

1. **Retomar** (lado maior): tabuleiro de até 336 com o último lance marcado, estado, nome,
   lance e "Continuar partida" ou "Continuar revisão". Com análise rodando, a barra de
   progresso. Mesma regra atual de qual sessão aparece.
2. **Hoje** (lado menor): anel da meta com acertos do dia, quantos faltam e dias
   seguidos; abaixo, o puzzle diário com miniatura, dificuldade e Resolver, ou o
   resultado se já foi feito.
3. **Campo de estudo** em uma linha; cresce quando recebe um PGN ou abre Manual.
4. **Revisões recentes:** três cartões, com posição final, nomes, resultado, data,
   precisão de cada lado e lances para treinar.

"Lances para treinar" usa a mesma escolha do treino da Revisão, até cinco por jogador.
Se um dos nomes é o usuário do Chess.com em uso, conta só os dele; senão, os dois. O
app não guarda quais já foram treinados, então o cartão não diz quantos "faltam".

**Sem sessão aberta:** o destaque vira "Revise uma partida" com o campo grande e
"Jogar contra Stockfish"; o campo não se repete abaixo. **Sem revisões:** a seção some.

## Revisar

**Esquerda:** campo de estudo e, abaixo, "Suas partidas no Chess.com".

- Linha: adversário e rating, resultado por extenso em cor, ritmo e data. A cor jogada
  aparece na dica da linha e no lado em que o tabuleiro é mostrado. Clique seleciona; duplo clique ou Enter com a linha selecionada analisa.
- Filtros: ritmo e jogador, como hoje, e resultado (Todos, Vitórias, Derrotas,
  Empates). Agem sobre as partidas carregadas, e a contagem deixa isso claro.
- **A última busca fica guardada** (até 50 partidas) e aparece ao abrir a tela, com
  "Atualizado em 21/12" e o botão Atualizar. Só Atualizar, Buscar e Mais partidas usam
  a internet. "Esquecer usuário" apaga também essa lista.
- Lista vazia: explica o que digitar. Carregando, erro e avisos atuais continuam.
- A lista rola dentro da página; o cartão da direita fica parado.

**Direita:** a partida escolhida, com jogadores e ratings, tabuleiro na posição final de
até 440, lances e resultado; os perfis Rápida, Profunda e Manual como três opções com
uma linha de explicação; limites, se Manual; "Analisar partida".

Entre o PGN do campo e a lista, vale a última escolha. Sem partida, o tabuleiro inicial e o botão
desativado. O perfil sai do campo nesta tela, porque está à direita; em Início continua
no campo. Partida encerrada em Jogar usa esta tela, sem a lista e com "Trocar partida".

**Uma coluna:** campo, partida, botão e lista. A prévia encolhe até 240 e só some quando
a altura não comporta o botão.

## Puzzles

1. **Seu rating** (lado maior): número grande, variação em 30 dias, curva e "Treinar
   agora" (ou "Continuar"). A curva mostra o fim de cada dia com treino; com menos de
   dois dias, texto no lugar.
2. **Puzzle diário** (lado menor): tabuleiro de até 232, dificuldade, quem joga e
   Resolver; depois de feito, o resultado e Rever. A miniatura não começa o relógio.
3. **Esta semana:** acertos por dia nos últimos sete dias, com a linha da meta, e o
   menu da meta.
4. **Nível:** anel de XP, dias seguidos e melhor sequência. Os demais recordes abrem em
   "Ver recordes".
5. **Treinar por tema:** Garfo, Cravada, Mate em 1, Mate em 2, Sacrifício, Ataque
   descoberto, Desvio, Atração, Finais de torre, Finais de peões, Defesa e Peça
   indefesa. Só aparecem temas que a biblioteca tem.

Tentativas e Biblioteca ficam na barra. Preparando, sem biblioteca e erro: a mesma
estrutura com a mensagem no lugar do destaque, sem esconder o progresso.

### Regras do treino por tema

- Escolhe puzzles do tema perto do rating atual, evitando os recentes.
- **Conta para meta, dias seguidos e XP, mas não muda o rating:** saber o tema já é uma
  dica e inflaria a nota.
- Tem partida própria: não descarta o puzzle adaptativo nem o diário em andamento.
- O exercício mostra "Tema: Garfo" e "Próximo" continua no tema.
- Se acabarem os puzzles novos do tema, repete os mais antigos.

## Dados

| Informação | Origem | Trabalho novo |
|---|---|---|
| Posição final e lances para treinar | PGN e revisão salvos | Consulta para as três recentes |
| Curva e semana | Tentativas salvas | Agregação por dia local |
| Puzzle por tema | Coluna de temas da biblioteca | Consulta com filtro |
| Última busca do Chess.com | Resultado já recebido | Arquivo próprio, fora do workspace |

- Uma revisão antiga ilegível mostra o cartão sem miniatura ou contagem, sem erro geral.
- Tudo passa por porta, sqlite, runtime e `State`, fora da thread da interface.
  Resposta atrasada é descartada. O PGN é lido uma vez por resultado, nunca por quadro.
- Nenhuma tabela existente muda. O arquivo do Chess.com corrompido é ignorado.
- Medido na biblioteca local de 100 mil puzzles: seis temas consultados perto do rating
  1500 levaram até 2,1 ms cada. Falta medir temas raros nas pontas de rating e a
  biblioteca completa. Se passar de 100 ms, a importação ganha um índice de temas.

## Etapas

Cada uma deixa o app utilizável e termina com testes e capturas nos dois temas.

1. Consultas novas, anel, curva, barras e cartão comum.
2. Início.
3. Revisar, com a busca guardada e o filtro de resultado.
4. Puzzles e treino por tema.
5. Verificação completa e README.

## Aceite

- Metas conferidas em 1440×900; sem cortes em 720×560, 1220×900, 1440×900 e 1440×1080,
  nos temas claro e escuro.
- Cenas: com dados, sem dados, carregando e erro em cada tela; revisão em análise;
  meta batida; diário resolvido; partida selecionada; busca guardada; nomes longos.
- Testes: agregação por dia com troca de fuso, rating da curva igual ao atual, tema sem
  alterar rating, rodadas independentes, filtro de resultado para brancas e pretas,
  nenhuma chamada de rede ao abrir Revisar, revisão e arquivo corrompidos.
- Todas as ações por teclado. Tempo por quadro até 2 ms nas três telas, medido como nas
  etapas anteriores.

## Decisões minhas, para conferir

- Treino por tema não muda o rating.
- As últimas 50 partidas buscadas ficam salvas no computador.
- Início mostra três revisões recentes, em vez de cinco.
- Recordes menos usados passam para "Ver recordes".

A cargo de quem implementa: textos finais, animações e divisão dos módulos.
