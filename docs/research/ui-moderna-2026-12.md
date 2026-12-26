# Pesquisa de UX/UI: cantos e componentes

Data: 23/12/2026. Objetivo: decidir como unificar os cantos arredondados e
modernizar os componentes antes de mexer no código.

## Método e limites

- 32 cenas do app em 1440×900, com medição dos elementos desenhados pelo Rune.
- Leitura dos tokens e componentes (`engineroom-ui`, `engineroom-rune`, rune-kit).
- Referências: Linear, Atlassian, Fluent 2, Cloud Four e fóruns do Chess.com.
- **Ninguém foi entrevistado.** Os achados vêm de inspeção. Relatos de fórum são
  poucos e tendem a reunir quem está insatisfeito.

## Achados

### 1. Não há regra para os cantos (alto)

- Sete raios fixos aparecem na tela: 2, 4, 5, 6, 8, 10 e 12. O marcador do
  último lance e os cantos do tabuleiro ainda variam com o tamanho da casa.
- O raio dos botões do kit muda com a altura: 4, 6, 8 ou 10.
- Itens iguais têm cantos diferentes: linha de partida tem 6 no Início e 12 no
  Histórico.
- No diálogo de exportação, o painel tem 6 e os botões dentro dele têm 10.
- O painel principal tem 8, menos que os cartões (12) que ele contém.

### 2. Caixas dentro de caixas (alto)

- Em Revisar › Chess.com há cartão, seletor, campo, outro seletor, outro campo e
  cartões de partida, todos com contorno, mais duas linhas divisórias.
- `border_muted` e `border_base` têm a mesma cor, então todo contorno pesa igual.

### 3. "Selecionado" tem quatro aparências (alto)

Preenchimento na barra lateral, contorno fino nos seletores, contorno grosso na
lista de partidas e fundo verde na lista de lances.

### 4. A mesma lista existe em três formatos (médio)

Cartões soltos no Início, cartões altos com botões no Histórico e linhas com
divisória em Tentativas.

### 5. O conteúdo muda de lugar entre páginas (médio)

Larguras de 780, 800, 960, 1008 e 1126. O início do conteúdo varia de x=266 a
x=439, e o título salta ao navegar.

### 6. Alvos pequenos (médio)

Fechar sessão, criar pasta e fechar diálogo têm 20×20. A WCAG 2.2 (2.5.8, AA)
pede 24×24 ou espaçamento equivalente, que não foi medido.

### 7. Detalhes que envelhecem o visual (baixo)

- Botão principal com degradê e relevo, enquanto o resto é plano.
- Logo com cerca de 82 px de altura, mais forte que a navegação.
- Títulos de seção ora em maiúsculas, ora não.
- Dois verdes próximos: oliva para ação e verde vivo para sucesso.

### O que manter

Paleta neutra quente, IBM Plex, tabuleiro como protagonista, teclado e densidade.

## Referências

- [Linear, março de 2026](https://linear.app/now/behind-the-latest-design-refresh):
  "Structure should be felt not seen". Menos separadores, lateral mais apagada,
  ícones menores, abas compactas e cinza mais quente, sem perder densidade.
- [Atlassian](https://atlassian.design/foundations/radius): raio por função:
  2 e 4 em detalhes, 6 em controles, 8 em cartões, 12 em modais.
- [Fluent 2](https://fluent2.microsoft.design/shapes): 4 por padrão, 8 e 12 em
  componentes maiores.
- [Cloud Four](https://cloudfour.com/thinks/the-math-behind-nesting-rounded-corners/):
  raio interno = raio externo − distância entre os dois.
- Chess.com, [2024](https://www.chess.com/forum/view/site-feedback/new-review-presentation-is-awfull)
  e [2025](https://www.chess.com/forum/view/site-feedback/detailed-critique-of-new-game-review-110227953):
  há reclamações de lista de lances cortada, gráfico que some e cliques demais.
  Conclusão: modernizar sem esconder informação nem acrescentar cliques.

## Regra de cantos proposta

| Papel | Raio | Onde |
|---|---|---|
| Detalhe | 4 | selos, teclas, notas da engine |
| Controle | 8 | botões, campos, seletores, itens de lista e navegação |
| Superfície | 12 | cartões, painéis, diálogos, menus |
| Círculo | metade da altura | chaves, barras de progresso, pontos |

Elemento colado à borda de outro usa raio externo menos a distância: a opção
marcada de um seletor de raio 8 com folga de 2 fica com 6. O tabuleiro usa 8
fixo. O kit aceita esses valores no tema (`Radius` e `Metrics`), sem alterar o
Rune. O código do app passa a usar só os tokens.

## Direções

- **A. Só cantos:** aplica a regra acima. Risco baixo; os achados 2 a 5 continuam.
- **B. Superfícies calmas (recomendada):** A, mais um só nível de cartão, seleção
  sempre por preenchimento, botões planos, um único componente de lista, largura
  comum de página e lateral mais discreta. Toca todas as telas.
- **C. Expressiva:** B, mais cantos de 16, botões em pílula, cor de destaque em
  áreas grandes e números enormes. Mais personalidade, menos densidade, e
  compete com o tabuleiro.

## Como validar depois

Com cinco jogadores, sem ajuda: achar o pior erro de uma partida e ver o melhor
lance; importar uma partida do Chess.com; reabrir uma revisão antiga. Medir
conclusão, tempo e cliques errados, antes e depois.
