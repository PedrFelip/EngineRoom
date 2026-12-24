# Mesa de estudo

Data: 23/12/2026. Estado: direção B escolhida; este desenho aguarda aprovação.
Motivos e medições: [referencias-linear-t3-chatgpt-2026-12.md](../../research/referencias-linear-t3-chatgpt-2026-12.md).

## Intenção

Abrir o app, retomar ou começar um estudo e achar qualquer partida sem procurar
em qual tela ela está. Visual calmo e atual, na linha de Linear, T3 Code e
ChatGPT, sem perder a identidade nem a informação do EngineRoom.

## Metas

- Retomar a última sessão com um clique ao abrir o app.
- Colar um PGN e iniciar a análise sem escolher formato antes.
- Achar qualquer revisão salva pelo nome, de qualquer tela.
- Ver pelo menos o dobro de partidas por tela no Histórico.
- Tabuleiro da Revisão com 720 ou mais em 1440×900 (hoje 672).

## Fora do escopo

Novos modos de jogo ou puzzle, análise na nuvem, mudanças no motor ou na
pontuação, busca por abertura ou posição, links de partidas do Chess.com e
alterações no Rune.

## O que não pode acontecer

- Perder sessões, pastas, rascunhos ou a leitura do workspace pela versão
  anterior do app.
- Acessar a internet sem a pessoa confirmar.
- Esconder lances, linhas da engine, gráfico, avaliação ou navegação.
- Uma ação existir só ao passar o mouse.

## Abordagens consideradas

- **A. Acabamento Linear:** menor risco; mantém repetição, abas de formato e falta
  de busca.
- **B. Mesa de estudo (escolhida):** resolve também esses três.
- **C. Só o tabuleiro:** esconde a navegação e aperta as listas.

## Regras comuns

1. **Cores:** neutros com muito menos verde. O verde da marca fica na ação
   principal, no progresso e na seleção de listas. Ponto de partida no escuro:
   moldura `#121211`, página `#191918`, cartão `#232321`, controle `#2a2a27`. No
   claro: `#f3f3f1`, `#ffffff`, `#f6f6f4`, `#e8e8e5`. O teste de contraste decide
   o ajuste final.
2. **Barra:** 44 de altura em todas as telas, com título à esquerda e ações à
   direita. Substitui título de página, subtítulo e botão Concluir. Exceção:
   Início não tem barra; a sessão em destaque é o título.
3. **Uma ação principal por tela**, preenchida de verde. As demais são neutras.
4. **Lista:** linhas de 40, sem cartão em volta. Clique abre. Ações extras
   aparecem com mouse, foco do teclado ou seleção, e também no menu de contexto.
5. **Texto:** 14 no corpo, 13 em rótulos, 12 em apoio, 24 só para um destaque por
   tela. Continua IBM Plex.
6. **Coluna:** 720 em Início, Puzzles e Configurações; 860 em Revisar e Nova
   partida; largura toda em Histórico, Revisão, Jogar e treino.
7. Cantos 4/8/12, alvos de 24 ou mais e foco visível continuam valendo.

## Lateral

- Marca pequena com o nome; depois Buscar (Ctrl K), Início, Jogar, Revisar,
  Puzzles e Histórico, com ícones discretos. Configurações no rodapé.
- Pastas primeiro, como a pessoa organizou. Sessões soltas em até três grupos:
  **Sua vez**, **Em andamento** (engine pensando ou análise rodando) e **Prontas
  para rever** (análise concluída, com erro ou partida encerrada). Grupo vazio
  some.
- Cada sessão ocupa uma linha de 32: nome à esquerda, estado curto à direita
  ("lance 5", "12 de 40", "3 erros", "Falhou"). "Erros" usa a mesma contagem de
  "Próximo erro". Dentro de uma pasta o formato é o mesmo.
- Nomes: `Stockfish 1550` para partidas e `Silva × Costa` (sobrenomes) para
  revisões. O nome completo fica na dica e no leitor de tela. Dois nomes iguais
  ganham um número.
- **Muda:** arrastar continua ordenando e movendo para pastas, mas uma sessão
  solta só muda de posição dentro do próprio grupo. A ordem gravada é mantida.
- "Nova pasta" passa para o menu da sessão e o de contexto da lateral, e aparece
  no Ctrl K. O trilho recolhido ganha o ícone de busca.

## Início

De cima para baixo:

1. **Sessão a retomar:** tabuleiro de 216, nome, estado e um botão. Segue a regra
   atual de "Continuar". Com análise rodando, mostra o progresso.
2. **Campo de estudo** (seção seguinte).
3. **Hoje:** uma linha com puzzle diário, meta e botão.
4. **Revisões recentes:** até cinco linhas e "Ver histórico".

Saem "Também abertas" e "Começar", que repetem a lateral. Sem sessão, o campo sobe
para o topo com o título "Revise uma partida" e vira a ação principal; ao lado,
"Jogar contra Stockfish". Se os puzzles falharem, a linha Hoje avisa e leva à tela.

## Campo de estudo

O mesmo componente em Início e Revisar, com o mesmo rascunho.

| Conteúdo | O que mostra | Botão |
|---|---|---|
| Vazio | "Cole um PGN ou digite um usuário do Chess.com" | Analisar partida, desativado |
| PGN válido | Jogadores, lances e "Trocar partida" | Analisar partida |
| Uma palavra aceita como usuário | "Buscar no Chess.com. Exige internet." | Buscar partidas |
| Outro texto | O erro do PGN, só depois de confirmar | Analisar partida |

- "Abrir arquivo" e soltar arquivo funcionam nas duas telas.
- O perfil (Rápida, Profunda, Manual) é um menu no próprio campo. Manual abre os
  limites logo abaixo.
- Enter confirma quando há uma linha; com PGN de várias linhas, Ctrl+Enter.
- Em Início, PGN válido inicia a análise; usuário abre Revisar já buscando.
- O último usuário aparece como sugestão, com a opção de esquecer.

## Revisar

Campo à esquerda; prévia do tabuleiro e "Analisar partida" à direita, sempre
visíveis. Resultados do Chess.com: linhas com jogadores, resultado, ritmo e data,
um filtro de ritmo e outro por jogador, "Mais partidas" e os avisos atuais. Janela
estreita: campo, partida, botão e, por último, resultados.

## Buscar (Ctrl K)

- Abre no centro, de qualquer tela, pelo atalho ou pela lateral. Não abre sobre
  outro diálogo, promoção pendente, arraste ou reprodução inicial do treino.
- Sem texto: sessões abertas e as cinco revisões recentes. Com texto: **Sessões**,
  **Revisões salvas** (até oito) e **Ações**. A ordem dos grupos não muda.
- Ações: navegar, nova partida, abrir arquivo, treinar, puzzle diário, nova pasta,
  tema, som, animações e abas de Configurações. Em uma revisão ou partida também:
  virar, exportar, próximo erro e painel lateral. Só aparece o que está
  disponível, com o atalho ao lado.
- Se o texto serve como usuário: "Buscar partidas de X no Chess.com", nunca como
  primeira opção.
- Setas navegam, Enter abre, Esc fecha e devolve o foco. Busca ignora acentos e
  maiúsculas. Carregando e erro aparecem dentro do grupo de revisões.

## Histórico

- Colunas: partida, resultado, precisão das brancas e das pretas, data. Perfil e
  número de lances ficam na dica e no menu. Em janelas estreitas, a data e depois
  a precisão descem para uma segunda linha.
- Filtros: nome, resultado e período (tudo, 7 dias, 30 dias, este ano).
- Abrir com clique ou Enter. "Mais" traz Reanalisar e Excluir, com a confirmação
  atual.
- **Muda:** hoje o nome é procurado só nas partidas carregadas. A busca passa a
  consultar todas no banco, com paginação. É a mesma consulta do Ctrl K.

## Revisão

- Barra com jogadores, evento, Virar, Exportar e o menu "…".
- Painel dentro da mesma superfície, sem cartões: abas Lances e Resumo; veredito em
  destaque com "Ver o melhor" e "Próximo erro"; linhas da engine; lances; gráfico;
  navegação no pé.
- Com o painel fechado ou empilhado, a navegação volta para baixo do tabuleiro.
- Largura ajustável do painel, atalhos, variações, treino e prévia de exportação
  continuam como estão.

## Jogar

- **Nova partida:** força, cor e ajudas em um cartão; prévia e "Iniciar partida" à
  direita, sempre visíveis. "Modos especiais" na barra.
- **Partida:** mesma barra e mesmo painel da Revisão. Desistir continua
  funcionando como hoje. No fim, "Revisar partida" é a ação principal.

## Puzzles

- Treino adaptativo em destaque com "Treinar agora"; puzzle diário em uma linha;
  meta e nível lado a lado; recordes em lista. A meta é escolhida em um menu.
- Tentativas e Biblioteca na barra. Tentativas usa a lista comum.
- O exercício mantém a estrutura atual, com a barra e as cores novas.

## Configurações

Abas Preferências, Análise, Atalhos, Dados e Sobre. "Dados" é o novo nome de
Armazenamento, que não cabia em janelas pequenas. Atalhos ganha aba própria.

## Restrições técnicas

- `Page` e `ImportSource` gravados não mudam. O campo define a origem ao
  confirmar; rascunhos antigos abrem no campo.
- A busca é uma nova consulta em `engineroom-application`, com implementação em
  `engineroom-sqlite`, e passa pelo runtime. Resultado atrasado é descartado pelo
  número do pedido. Nenhuma migração que impeça a versão anterior de abrir o banco.
- Busca e abertura do Ctrl K não bloqueiam o quadro. Tempo por quadro não piora
  mais de 10% nas telas medidas.
- Transições puras em `features/`; efeitos nos módulos de ação de `State`.

## Etapas

Cada uma deixa o app utilizável e termina com testes e capturas nos dois temas.

1. Cores, barra, lista e lateral.
2. Busca no banco e Histórico.
3. Campo de estudo, Início e Revisar.
4. Ctrl K.
5. Revisão e Jogar.
6. Puzzles e Configurações, e verificação completa.

## Aceite

- As cinco metas, medidas nas cenas headless.
- Sem cortes em 720×560, 1220×900, 1440×900 e 1440×1080, nos dois temas; o tabuleiro
  não fica menor que hoje em nenhum desses tamanhos, exceto a miniatura de Início
  e as prévias.
- Todo o fluxo por teclado: Ctrl K, listas, campo e menus.
- Workspace gravado hoje abre sem perda e o novo abre na versão atual.
- Cenas novas: Ctrl K vazio, com resultados, sem resultado e com erro; campo com
  PGN, usuário e texto inválido; lateral com pastas e os três grupos.

## Decisões minhas, para conferir

- Sessões soltas só se reordenam dentro do próprio grupo.
- Busca do Histórico passa a consultar o banco inteiro.
- "Armazenamento" vira "Dados"; "Concluir" sai de Configurações.
- Início perde "Também abertas" e "Começar".

A cargo de quem implementa: textos finais, animações e divisão dos módulos.
