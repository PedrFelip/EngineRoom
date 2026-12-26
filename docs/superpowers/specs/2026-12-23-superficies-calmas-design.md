# Superfícies calmas

Direção B, aprovada em 23/12/2026. Motivos e medições em
[ui-moderna-2026-12.md](../../research/ui-moderna-2026-12.md).

**Objetivo:** cantos com uma regra só e componentes atuais, sem esconder
informação, acrescentar cliques nem mudar a paleta, a fonte ou os atalhos.

## Abordagens consideradas

- **A. Só cantos:** risco baixo, mas mantém caixas, seleções e listas diferentes.
- **B. Superfícies calmas (escolhida):** resolve os seis achados da pesquisa.
- **C. Expressiva:** mais personalidade, menos densidade; compete com o tabuleiro.

## Regras

1. **Cantos:** 4 em detalhes, 8 em controles, itens e tabuleiro, 12 em
   superfícies. Círculos usam metade da altura. Elemento encostado na borda de
   outro usa o raio de fora menos a distância. Menus pequenos usam 8, com itens
   de 4, porque o kit liga esse raio ao dos controles.
2. **Superfícies:** cartão se separa pelo fundo, sem contorno. Dentro dele não
   há outro cartão. Linha divisória só entre assuntos diferentes.
3. **Campos:** fundo mais escuro (claro, no tema claro) e um traço discreto, para
   continuarem reconhecíveis.
4. **Seleção:** sempre por preenchimento. Neutro em navegação e seletores,
   esverdeado em itens de lista.
5. **Botões:** planos, sem degradê nem relevo.
6. **Lista:** um componente só (`ui::list`), com itens encostados em uma única
   superfície: Início, Histórico, Chess.com, Tentativas e resultado do treino.
7. **Página:** largura de 960 e título sempre no mesmo lugar. O exercício de
   puzzle e as telas com tabuleiro grande continuam usando a janela.
8. **Lateral:** logo menor e títulos sem maiúsculas.
9. **Alvos:** botões de ícone com pelo menos 24×24. Exceção: o fechar dos
   diálogos, fixo em 20×20 no kit.

## Onde fica

Raios, cores, botões, campos e diálogos saem do tema em `engineroom-ui`. O
contorno do seletor é fixo no kit, então `ui::segmented_kit` cria um tema
derivado para ele. O Rune não é alterado.

`scripts/check-corners.py` lê as árvores das cenas e falha se aparecer um raio
fora da regra.

## Etapas

1. Tema e componentes compartilhados.
2. Início, Revisar e Histórico.
3. Revisão, Jogar, Treino, Puzzles e Configurações.
4. Verificação completa nos dois temas e nos tamanhos suportados.
