# Índices de lances e histórico no Rune

O histórico mantém a última projeção por revisão dos itens e texto de busca
sem espaços externos. Acesso mutável invalida a revisão. Consultas diferentes
que produzem os mesmos índices sobre a mesma revisão preservam as chaves das
linhas. O filtro ainda percorre todos os itens quando a consulta muda.

A revisão mantém um índice da partida exibida. A quantidade de meios-lances,
o lado inicial e a revisão das variantes determinam as linhas. A partida
contra o motor ignora as variantes de revisão. A navegação usa uma consulta
direta por meio-lance e a renderização passa a chave estrutural ao Rune.
A primeira montagem custa O(n) na linha principal, mais a ordenação das
variantes. O cache retém uma tabela de índices e um vetor de linhas.

## Medição

Linux, Ryzen 5 3600X, Rune headless em release, sem GPU. Antes e depois,
rodamos `scripts/perf-metrics.sh <arquivo-novo.jsonl> 3` e comparamos com
`.github/scripts/perf_compare.py`. Cada célula mostra a mediana dos p50
das três rodadas. A captura inicial já incluía a otimização do parser UCI.
Os tempos incluem o frame completo e excluem o evento que o disparou.

| Cenário | Alocações por frame, antes → depois | Bytes solicitados por frame | Tempo em µs |
|---|---:|---:|---:|
| Reconstrução do histórico, 1.000 partidas | 2.092 → 1.082 | 400.903 → 348.535 | 451 → 389 |
| Filtro do histórico, 1.000 partidas | 2.176 → 1.176 | 418.495 → 382.448 | 1.163 → 1.092 |
| Navegação, 480 meios-lances | 19.066 → 19.063 | 2.523.834 → 2.506.426 | 6.731 → 6.203 |
| Reconstrução dos lances, 480 meios-lances | 18.309 → 18.307 | 2.266.025 → 2.254.425 | 4.431 → 4.134 |
| Rolagem, 480 meios-lances | 31 → 31 | 3.636 → 3.636 | 340 → 337 |

As 15 cenas mantiveram o número final de elementos. O ganho mais claro
está nas alocações do histórico. As buscas sintéticas têm muitos prefixos
com os mesmos resultados. Consultas que mudam a lista precisam renovar as
chaves. O p95 do filtro passou de 1,72 para 1,77 ms. Os tempos oscilam
mesmo em cenários sem mudança de alocações. O backend não foi alterado.

## Strobe

Strobe 0.44.0, `perf/review-frames.bench.ts`, binários release preservados
em STROBE_BASE e STROBE_HEAD. O `--check` passou nos quatro casos de cada
binário. A comparação com `--base base --head head --pairs 3 --why never
--power keep` registrou variação de cpu.work de −3,13% em history, +1,5%
em review-moves, +0,8% em review-summary e +0,62% em review-scroll.
Os quatro resultados foram classificados como `underpowered`. Três pares
não bastam para afirmar melhora ou regressão de CPU. Em particular, a redução
de alocações na navegação foi pequena diante do custo total do frame.

## Fase 3 — contagem de exercícios por resultado e cor

A tela executava a seleção completa de exercícios para mostrar um número.
Cada chamada validava posições e variantes, ordenava os candidatos e removia
duplicatas. O resumo consultava a mesma contagem duas vezes. Agora cada
revisão guarda somente dois números calculados sob demanda. Substituir, limpar
ou acessar o resultado para edição invalida as duas contagens. Iniciar o treino
continua usando a seleção completa. O gráfico recebe uma projeção emprestada
das posições e dos dados de exibição. A curva continua sendo construída por frame.

Usamos a versão final da fase 2 como base e repetimos o mesmo procedimento
com engineroom-metrics. Cada valor é a mediana de três rodadas em release.
Os testes medem frames após o aquecimento, sem GPU. Não medem a primeira
seleção de exercícios ou o tempo de análise do Stockfish.

| Cena de 480 meios-lances | p50 em ms | p95 em ms | Alocações por frame, p50 |
|---|---:|---:|---:|
| Navegação no resumo | 8,76 → 2,42 | 10,04 → 3,30 | 32.519 → 4.909 |
| Navegação nos lances | 6,20 → 3,03 | 7,89 → 3,99 | 19.063 → 5.258 |
| Reconstrução do resumo | 7,63 → 1,65 | 8,81 → 2,04 | 32.186 → 4.576 |

O número final de elementos permaneceu igual nas 15 cenas. As versões foram
medidas em sequência, sem alternância. A carga da máquina pode afetar os
tempos. A mediana de 4.909 alocações no resumo se repetiu nas três rodadas.
