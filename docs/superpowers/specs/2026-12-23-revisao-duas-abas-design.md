# Revisão em duas abas

Data: 23/12/2026. Estado: aprovado.

## Intenção

Entender um lance sem trocar de aba: o que ele foi, qual era o melhor, as
alternativas, a lista e o gráfico ficam juntos.

## Abordagens consideradas

- **A. Só visual:** mantém três abas; a troca constante continua.
- **B. Lances e Resumo (escolhida):** a posição em uma, a partida na outra.
- **C. Painel único:** nada escondido, mas a lista some em janelas baixas.

## Lances

De cima para baixo: cartão do lance, alternativas, lista e gráfico fixo.

- **Cartão:** classificação, melhor lance e custo. "Ver o melhor" abre no
  tabuleiro a linha que deveria ter sido jogada; "Próximo erro" percorre os
  erros do jogador escolhido e substitui os botões de momentos críticos.
- **Alternativas:** um clique explora a linha.
- **Lista:** selo só em imprecisão, erro e blunder.
- **Gráfico:** marca os erros; clicar leva à posição.
- Durante a análise, o progresso ocupa o lugar do cartão.

## Resumo

Acurácia dos dois lados, gráfico, qualidade espelhada por jogador e treino.
Uma análise recém-concluída abre aqui. Gráfico e categorias levam a Lances.

## Tabuleiro

Acurácia ao lado de cada jogador e avaliação dentro da barra. "Linhas" vai
para o menu "…".

## Janela estreita

Tabuleiro, Lances e Resumo; cartão resumido sob o tabuleiro.

## Restrições

- Motor, pontuação e treino não mudam.
- `ReviewTab::Analysis` continua legível no workspace e abre em Lances. O
  formato gravado segue aceito pela versão anterior.
- Sem corte em 720x560, 1220x900 e 1440x1080, nos dois temas.
