# Strobe na pipeline de análise

Infraestrutura reproduzível para medir e verificar partes da pipeline de revisão
do EngineRoom em Rust com [Strobe](https://github.com/Hona/strobe), sem depender
da janela nativa. Ela complementa (não substitui) os testes Rust, o
`strobe_review.rs` existente e as cenas headless de `perf_headless.rs`.

## Qual Strobe?

Há projetos com nomes parecidos no GitHub; o contexto deste repositório resolve
a ambiguidade:

- **Correto:** [Hona/strobe](https://github.com/Hona/strobe) (espelho
  [anomalyco/strobe](https://github.com/anomalyco/strobe)), pacote
  [`@hona/strobe`](https://www.npmjs.com/package/@hona/strobe), fixado em
  [`package.json`](../package.json) como `0.32.0`. É a ferramenta
  de medição/explicação de performance que roda processos, páginas e apps
  nativos. Evidências no
  [README oficial](https://github.com/Hona/strobe/blob/main/README.md):
  `bunx strobe run --base "<cmd>" --head "<cmd>"`, `bunx strobe bench …`, e a
  instrução explícita “**Agents:** read [skill/SKILL.md](https://github.com/Hona/strobe/blob/main/skill/SKILL.md)”.
  O desenho está em [SPEC.md](https://github.com/Hona/strobe/blob/main/SPEC.md).
- **Não é este projeto:** [`rozbb/strobe-rs`](https://github.com/rozbb/strobe-rs)
  é uma implementação do protocolo criptográfico Strobe; `strobe-audio/*` é um
  sistema de áudio. Nenhum dos dois faz instrumentação de processos Rust e
  nenhum aparece nas dependências do repositório.

A [skill oficial](https://github.com/Hona/strobe/blob/main/skill/SKILL.md) foi
lida e seguida nos pontos aplicáveis: usar `cli()` para um binário, rodar
`--check` antes de cronometrar, declarar contadores `metric.*`, ler
`verdict_kind` (não o texto do veredito) e não transformar números de `--check`
em resultado de performance. **`bunx strobe up` não foi executado**: isso
instalaria a skill globalmente e iniciaria o daemon; a skill permanece apenas
como referência versionada neste documento, conforme a versão fixada no lockfile.

## O que existe aqui

| Arquivo | Função |
| --- | --- |
| [`strobe.json`](../strobe.json) | Referência ao schema da config do Strobe 0.32.0. |
| [`pipeline.bench.ts`](pipeline.bench.ts) | Casos determinísticos da pipeline com engine falsa e cache SQLite isolado. |
| [`review-frames.bench.ts`](review-frames.bench.ts) | Quadros da revisão e do histórico (runtime Rune headless): dois binários de teste em `STROBE_BASE` e `STROBE_HEAD`. |
| [`real-game.bench.ts`](real-game.bench.ts) | Casos com Stockfish real, reaproveitando `crates/engineroom-backend/examples/strobe_review.rs`. |
| [`../crates/engineroom-backend/examples/pipeline_strobe.rs`](../crates/engineroom-backend/examples/pipeline_strobe.rs) | Harness: dirige o `Pipeline` de produção pelas portas públicas `EnginePort`/`EngineFactory`/`Repository` e imprime contadores `strobe:metric`. |
| [`../crates/engineroom-backend/examples/pipeline_strobe_cache.rs`](../crates/engineroom-backend/examples/pipeline_strobe_cache.rs) | Harness de cache parcial e retomada: interrompe uma revisão no barreira, confirma o flush parcial e relê o resultado com um segundo `Pipeline`. |
| [`../crates/engineroom-backend/examples/pipeline_strobe_sessions.rs`](../crates/engineroom-backend/examples/pipeline_strobe_sessions.rs) | Harness de `ReviewSessions`: cancelamento, navegação latest-wins e ciclo de vida com portas e lease falsos. |
| [`fixtures/`](fixtures/) | Fixtures `short.pgn` (8 posições), `long.pgn` (45) e `fen.pgn` (6, com FEN inicial). |
| [`../scripts/test-strobe-harness.py`](../scripts/test-strobe-harness.py) | Testes que validam os contadores de cada estágio, incluindo os três fixtures de cache. |
| [`../crates/engineroom-uci/tests/real_process_lifecycle.rs`](../crates/engineroom-uci/tests/real_process_lifecycle.rs) | Teste `#[ignore]` com Stockfish real: verifica PIDs em `/proc` após `shutdown()`/cancelamento e a readquisição do lease. |
| [`render-metrics.md`](render-metrics.md) | Harnesses de frames (p50/p95/p99, alocações, memória), filas e latência de cancelamento/encerramento, com comparação base × PR na CI. |
| [`measurement-contract.md`](measurement-contract.md) | Contrato de nomes, unidades e escopos: app, trabalho Stockfish e render headless não são comparáveis. |
| [`../scripts/check-strobe.sh`](../scripts/check-strobe.sh) | Comando único: build, testes, `--check` dos benches e, com `ENGINE_ROOM_STOCKFISH`, o gate de lifecycle real. |

Os harnesses não alteram o núcleo nem as portas: a engine falsa é implementada
em cada example, o cache é um `SqliteRepository` apontando para um diretório
temporário removido ao final, e o PGN do harness original é o fixture
[`perf/data/immortal.pgn`](data/immortal.pgn) (46 posições, 45 lances). O
harness de cache usa os próprios fixtures e gera um PV **legal para cada FEN**
a partir da posição, para que a asserção de PV teste o transporte UCI e não
repita uma constante como `e2e4` (ilegal fora da posição inicial). Ambos os
harnesses emitem `fake_engine=1`: nenhum deles mede Stockfish.

## Como rodar

A partir da raiz do repositório:

```sh
bun install --frozen-lockfile          # instala @hona/strobe 0.32.0 do lockfile
./scripts/check-strobe.sh              # build release + testes + 11 casos --check
```

Para incluir o Stockfish real (o sidecar pode vir do downloader do app principal):

```sh
node scripts/fetch-stockfish.mjs
ENGINE_ROOM_STOCKFISH="$PWD/binaries/stockfish-x86_64-unknown-linux-gnu" \
  ./scripts/check-strobe.sh
```

Com a variável definida, o script também roda o gate `#[ignore]` de lifecycle
real (somente Linux): ele confirma que os PIDs do Stockfish desaparecem de
`/proc` após `shutdown()` e após o cancelamento de uma busca, e que o lease é
readquirido. Sem a variável, bench real **e** gate são pulados — nunca são
reportados como passados.

## Contrato de medição

[`perf/measurement-contract.md`](measurement-contract.md) fixa o que cada
métrica significa e, sobretudo, o que não se pode concluir dela:

- `cpu.work` do harness com engine falsa e o do bench com Stockfish medem
  **árvores de processos diferentes**; não vão na mesma frase de conclusão.
- Soma de CPU de workers concorrentes **não** é wall time: não subtrair
  `cpu.work` de `run.duration` nem somar CPU paralela para chamar isso de tempo.
- Render headless é outro escopo: `frames.*`/latência são recusados
  (`Headless`), e o custo da cena se mede com `cpu.work`/`run.duration`.
- `--check` prova que o cenário roda e que os contadores são lidos; um veredito
  vem de `series[].primary.verdict_kind` em `--json` com ≥8 pares e máquina
  silenciosa.

O script invoca o Strobe a partir da **raiz do repositório**, porque é assim
que ele resolve variantes de diretório/git; os caminhos nos arquivos `.bench.ts`
são relativos à raiz. Para rodar manualmente:

```sh
# raiz do repositório
node_modules/.bin/strobe bench \
  perf/pipeline.bench.ts --head . --check

# com Stockfish
ENGINE_ROOM_STOCKFISH=/caminho/stockfish \
  node_modules/.bin/strobe bench \
  perf/real-game.bench.ts --head . --check
```

## Cenários e contadores

| Cenário | Estágio da pipeline | Contadores esperados no fixture |
| --- | --- | --- |
| `pgn` | `core::extract` (PGN → posições/FEN) | `positions=46`, `moves=45` |
| `manual` | revisão manual em cache frio | `cached=0`, `searched=45`, `searches=45` |
| `manual-warm` | duas revisões no mesmo SQLite | `cached=45`, `searched=0`, `searches=45` |
| `live` | `Pipeline::live` com feedback de lance | `live=1`, `classifications=1`, `searches=2` |
| `automatic` | perfil `auto-fast` / fila adaptativa | `positions=46`, `moves=45`, `searched=51` |
| `cache-partial-short` | interrompe após 2 buscas, retoma 5 | `fixture_positions=8`, `interrupt_completed=2`, `partial_cache_entries=2`, `resume_searched=5`, `ports=2/2 active=0` |
| `cache-partial-long` | interrompe após 15 buscas (cruza o flush de 8), retoma 30 | `fixture_positions=45`, `interrupt_completed=15`, `partial_cache_entries=15`, `resume_searched=30` |
| `cache-partial-fen` | fixture com FEN inicial; interrompe após 2, retoma 4 | `fixture_positions=6`, `resume_searched=4` |
| `sessions-cancel-analysis` | cancela uma busca em voo e fecha a sessão | `searches=1`, `cancels_acked=1`, `live_completed=0` |
| `sessions-navigation-latest-wins` | 4 intenções, só a última publica resultado | `jobs_enqueued=4`, `searches=2`, `latest_completed=1`, `stale_completed=0` |
| `sessions-lifecycle` | owner isolation, substituição e shutdown idempotente | `sessions_opened=2`, `auth_rejected=2`, `shutdown_rejects=1` |

Todos os cenários de sessões aceitam um PGN opcional como último argumento;
`navigation-latest-wins` exige pelo menos 5 FENs (o PGN inline e o fixture
`short.pgn` satisfazem isso). `acquires=shutdowns`, `active=0`, `permits=1` e
`peak_active=1` valem para os três cenários.

`ports_*` conta **portas da trait** (`EnginePort`/`EngineFactory`), não processos
do sistema: a engine é falsa e `shutdown()` não encerra nenhum PID. O contador
`fake_engine=1` deixa isso explícito no `--json`.

`searches` conta chamadas efetivas à engine; `searched`/`cached` vêm do último
`Event::Progress`. A engine falsa devolve uma avaliação determinística derivada
do FEN, então os números não mudam entre máquinas. As linhas
`strobe:metric <nome>=<valor> [lower|higher]` são lidas pelo alvo `cli()` e
aparecem como `metric.<nome>` no `-json`/no relatório.

## Vereditos e diagnóstico

`--check` responde “o cenário roda e os contadores são lidos”; **não** é um
veredito de performance. Para comparar duas revisões em máquina silenciosa:

```sh
node_modules/.bin/strobe bench \
  perf/pipeline.bench.ts --base <ref> --head . --pairs 8
node_modules/.bin/strobe query <exp_…> insights
node_modules/.bin/strobe report <exp_…> --format md
```

Leia `series[].primary.verdict_kind` em `--json` (`faster`/`slower`/`same`/
`unclear`/`underpowered`/`refused`); um `unclear` pede mais pares ou menos
ruído, não significa “sem mudança”. `./scripts/check-strobe.sh --timed` roda um
bloco A/A de 8 pares para conferir o método nesta máquina antes de comparar
branches.

## Limitações observadas

- Nesta máquina o Strobe avisou `! Background` (outros processos ocuparam
  18–53% das CPUs) e `i StaleCalibration` (sem calibração; `strobe up` faria
  isso, mas instala skill/daemon e está fora deste escopo). Por isso os números
  acima são de checagem, não vereditos.
- `memory.peak` é recusado (`NotOnThisOs`) nos casos do harness determinístico:
  o Linux carrega o RSS do processo pai no `ru_maxrss`; no bench com Stockfish
  o pico próprio foi alto o bastante para ser lido (320 MB).
- Um runner compartilhado de CI recusa comparações cronometradas (`SharedRunner`);
  `--check` e contadores contra a base continuam disponíveis.
- A engine falsa exercita o transporte UCI e o pipeline, não a busca do
  Stockfish; o bench real cobre isso, mas exige o sidecar. Ele usa `cd
  experimental && …`, então o custo do shell entra na medição.
- Os benches do Strobe não rodam na CI: a integração permanece opt-in, como os
  testes `#[ignore]` de
  [`perf_headless.rs`](../crates/engineroom-rune/src/perf_headless.rs). Só os
  harnesses de [`render-metrics.md`](render-metrics.md) têm job próprio
  (`Performance metrics`), e ele é informativo.

## Ramificação e consulta de candidatos

Os dois testes ignorados em [analysis_lookup_bench.rs](../crates/engineroom-rune/src/analysis_lookup_bench.rs)
usam a mesma partida de `perf/data/immortal.pgn`. Para comparar revisões, compile
cada uma com `cargo test --workspace --locked --no-run` em diretórios de build
separados. Copie o executável de testes de `engineroom-rune` indicado pelo Cargo
para um caminho diferente por revisão. Os dois binários precisam conter os
mesmos casos. Confira com `--list`, pois o harness aceita filtros sem correspondência.

```sh
for case in variation_branch_bench analysis_lookup_bench::analysis_lookup_bench
do
  bunx strobe run --check --head "$before --ignored $case"
  bunx strobe run --check --head "$after --ignored $case"
  bunx strobe run --base "$before --ignored $case" --head "$after --ignored $case" \
    --primary cpu.work --pairs 12 --runs 2
done
```

Defina `before` e `after` com os caminhos dos executáveis antes de rodar.
A primeira carga cria 256 ramos no meio-lance 32 e copia o estado das variações,
100 vezes. A segunda consulta a avaliação, as raízes e a prévia de candidatos
no mesmo ponto, com uma continuação legal de oito lances. A posição final da
partida é mate e não exercitaria a decodificação de PVs. Os tempos incluem o
processo de teste e a montagem dos dados. Nenhuma das cargas executa Stockfish
ou mede a renderização de uma janela.

## Troca de revisões no desktop

```sh
cargo test --locked -p engineroom-rune workspace_switch_bench -- --ignored --nocapture --test-threads=1
```

O teste alterna 100 mil vezes entre 2, 5, 10 e 20 revisões já abertas.
A preparação das partidas e a verificação final dos endereços dos vetores de
lances ficam fora do intervalo cronometrado. O teste mede a seleção no estado
da interface, sem renderizar quadros, gravar checkpoints ou chamar o motor.
Compare execuções no mesmo perfil de compilação e na mesma máquina. A
estabilidade dos endereços verifica a retenção dos vetores originais e não
mede o total de alocações temporárias.
