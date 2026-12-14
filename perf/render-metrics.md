# Métricas de renderização e do runtime

Harnesses reproduzíveis, opt-in (`#[ignore]`), que medem o custo de cada frame
das telas de histórico, resumo, gráfico e lista de lances, a ocupação das filas
do backend e a latência de cancelamento, fechamento e encerramento. Em eventos
`pull_request`, a CI compara a base com o PR sem limiares de aprovação. Push,
disparo manual e release não rodam essa comparação.

## O que é medido

| Suíte | Onde | Casos |
| --- | --- | --- |
| `render` | [`render_metrics.rs`](../crates/engineroom-rune/src/render_metrics.rs) | Navegação pelo teclado em partidas de 80, 240 e 480 meios-lances nas abas Lances e Resumo; reconstrução completa da revisão; histórico com 50, 200 e 1000 entradas, reconstruído e filtrado tecla a tecla |
| `runtime` | [`queue/metrics.rs`](../crates/engineroom-backend/src/runtime/queue/metrics.rs) | Cancelamento de uma busca ao vivo (até o descarte da leitura pendente do motor), fechamento logo após o cancelamento e com busca ativa, encerramento com 8 sessões buscando, profundidade da fila de sessões e eventos por `drain` com 8 janelas navegando |
| `stockfish` | [`real_process_lifecycle.rs`](../crates/engineroom-uci/tests/real_process_lifecycle.rs) | Encerramento de processos reais, cancelamento de `go movetime` e encerramento após o cancelamento (só com `ENGINE_ROOM_STOCKFISH`) |

Cada frame do harness de renderização roda o `Runtime` real do Rune em modo
headless (visão, layout e cena, sem GPU). Ele registra:

- `frame_time`: p50/p95/p99 do tempo de parede de `Runtime::frame`. É
  **informativo**.
- `frame_allocs` e `frame_alloc_bytes`: alocações e bytes pedidos pela thread
  do frame, contados pelo alocador global de teste do
  [`engineroom-metrics`](../crates/engineroom-metrics). Para o mesmo código e a
  mesma entrada, o valor é praticamente constante. Em 3 rodadas, a maior
  variação observada foi de 18 bytes.
- `elements`: elementos montados no fim do caso.
- `peak_live_growth`: pico de bytes vivos do processo durante o caso, acima do
  que já existia no início.

As partidas longas vêm de [`fixtures::long_pgn`](../crates/engineroom-rune/src/fixtures.rs).
Os lances são legais, determinísticos e sem capturas, então a partida nunca
termina antes do tamanho pedido. A análise usa os mesmos registros de produção
de `fixtures::result_for`.

A suíte `runtime` usa o `Backend` real (atores, mailboxes, outbox e
`ReviewSessions`) com um motor em processo cujas buscas nunca terminam sozinhas.
Assim, cada desmontagem medida é causada pelo comando sob teste. A latência vai
até a porta do motor, não até o fim de um processo do sistema. Esse caso é
coberto pela suíte `stockfish`.

## Como rodar

```sh
# Release, 3 repetições, adicionadas ao arquivo (nunca truncado):
./scripts/perf-metrics.sh /tmp/head.jsonl 3

# Mesma coisa em outro checkout, compartilhando o diretório de build:
CARGO_TARGET_DIR="$PWD/target" /caminho/da/base/scripts/perf-metrics.sh /tmp/base.jsonl 3

python3 .github/scripts/perf_compare.py --base /tmp/base.jsonl --head /tmp/head.jsonl
```

As repetições de uma chave são reduzidas à mediana de cada campo. No job
`Performance metrics` de [`checks.yml`](../.github/workflows/checks.yml), a base
e o PR compartilham `target/` e as rodadas se alternam (PR, base, PR, base…),
para que a deriva do runner afete os dois lados. O relatório vai para o resumo
do job e para o artefato `perf-metrics`, com o número de rodadas de cada lado.
Ele **nunca reprova por números**. O job falha só quando o harness do PR quebra
(pânico, asserção, suíte sem registros ou arquivo vazio ou malformado). Se a
base não tem harness, não pode ser preparada ou falha, isso vira aviso e apenas
o PR é medido. O PR que introduziu o harness caiu nesse caso, porque a sua base
não o tinha. Por isso a tabela abaixo veio de uma cópia de `develop` com o
harness aplicado por cima.

## Resultados (base = `develop` com o harness, 3 rodadas intercaladas)

Máquina local com 12 CPUs e outros processos ativos. Os tempos são medianas de
3 rodadas e são apenas indicativos.

| Caso | p50 base → PR | p99 base → PR | Alocações/frame | Elementos |
| --- | --- | --- | --- | --- |
| `history-rebuild-1000` | 118,6 → 0,92 ms | 146,0 → 1,37 ms | 122 435 → 2 769 | 28 053 → 390 |
| `history-filter-1000` | 124,6 → 1,72 ms | 141,6 → 2,75 ms | 122 512 → 2 852 | 28 053 → 390 |
| `history-rebuild-200` | 18,8 → 0,88 ms | 23,8 → 1,25 ms | 24 823 → 1 967 | 5 653 → 390 |
| `history-rebuild-50` | 4,13 → 0,80 ms | 5,69 → 1,82 ms | 6 473 → 1 815 | 1 453 → 390 |
| `review-moves-480` | 15,2 → 9,1 ms | 25,5 → 14,8 ms | 17 430 → 9 322 | 2 985 → 1 105 |
| `review-rebuild-moves-480` | 11,1 → 3,1 ms | 19,3 → 6,0 ms | 17 087 → 7 546 | 2 913 → 1 063 |
| `review-moves-80` | 5,1 → 4,4 ms | 8,0 → 7,9 ms | 5 172 → 5 304 | 833 → 833 |
| `review-summary-480` | 3,7 → 2,9 ms | 5,5 → 4,8 ms | 6 329 → 4 679 | 453 → 453 |
| `review-rebuild-summary-480` | 2,3 → 2,0 ms | 3,7 → 3,4 ms | 5 991 → 4 340 | 386 → 386 |

O pico de memória viva do histórico com 1000 entradas caiu de 40,2 MiB para
514 KiB. No `runtime`, o PR não muda código, e mesmo assim a mediana de
cancelamento foi de 17 µs na base para 7 µs no PR, e o encerramento com 8
sessões de 659 µs para 299 µs. Essa diferença entre execuções idênticas é o
piso de ruído e mostra por que tempos não viram limiar. A fila de sessões ficou
no máximo em 8 intenções (uma por janela, já que a navegação mais recente
substitui a anterior), sem nenhum `Busy`.

## Decisões

- **Histórico virtualizado** (`virtual_rows`). Cada entrada tem cerca de 28
  elementos e o histórico cresce em páginas de 100. Com 200 entradas, um frame
  já passava de 16 ms. Agora só as linhas perto da viewport são construídas, e
  o número de elementos deixa de depender do total carregado. As alocações
  ainda crescem pouco (1 815 → 2 769 de 50 para 1000 entradas), pela filtragem
  e pela lista de índices.
- **Lista de lances virtualizada.** As linhas (até dois lances ou um bloco de
  variações) são calculadas numa passada, num buffer contíguo. A revelação do
  lance atual rola até a chave da linha, o que também monta uma linha ainda não
  construída. Com 80 lances, a janela cobre a lista inteira e o custo fica
  igual (+2,6% de alocações pelos `Rc` dos closures).
- **Gráfico de avaliação.** A curva é suavizada e dividida na linha média numa
  única passada, sobre um buffer contíguo com intervalos. Antes eram três
  vetores intermediários. O resultado é resolvido uma vez por construção, não
  uma vez por ponto. Um teste compara ponto a ponto com o algoritmo anterior.
- **Busca do histórico.** A consulta vazia não normaliza nada. As demais
  reutilizam um único buffer de caracteres, sem `format!` nem `String` por
  entrada.
- **Sem caches especulativos.** Nada é guardado entre frames além do que o Rune
  já mantém. `memo` não foi usado, porque a virtualização remove o trabalho em
  vez de reaproveitá-lo.

## Limitações

- Linhas fora da janela virtual não existem na árvore de acessibilidade. Leitores
  de tela veem as linhas montadas (a viewport e até duas viewports de cada lado).
- Os tempos headless não incluem GPU nem apresentação. `frame_time` mede o lado
  CPU do frame.
- O frame medido não inclui o handler que muda o estado (tecla, filtro). Mover
  trabalho da `view` para o handler reduziria os números sem melhorar a
  latência real.
- A profundidade da fila é amostrada depois de cada envio e conta só a mailbox
  da sessão: mostra que a navegação substitui intenções, não um pico exato.
- A latência `runtime` não inclui o fim de um processo real. A suíte `stockfish`
  cobre isso, mas exige o binário e não roda no job de comparação.
