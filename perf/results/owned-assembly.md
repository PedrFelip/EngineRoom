# Review assembly microbenchmark

Baseline 3aac35e and candidate built in release mode with the same
`bench_flat` harness. On the baseline use `core::build(&game, &batch)`
as explained in the example. Run `taskset -c 3 target/release/examples/bench_flat 3`
on Linux. Each process constructs 3,000 batches from a template with 100
plies, four lines per position and 12 moves per line. Batch cloning is
included on both sides. The payloads are synthetic and no engine runs.

| Run order | Baseline µs/op | Owned µs/op |
| --- | ---: | ---: |
| AB | 272.33 | 224.27 |
| BA | 179.84 | 227.16 |
| AB | 177.84 | 137.95 |
| BA | 176.11 | 143.88 |
| AB | 184.30 | 143.98 |

Median times were 179.84 and 143.98 µs. Other builds overlapped some
samples, so treat timing as indicative. Allocation counts were identical
across repetitions of each binary. Across 3,000 assemblies, calls fell
from 7,974,019 to 4,641,019 and allocated bytes from 615,758,187 to
417,125,187. Counters are sampled around the assembly loop (taken after
template construction), so they cover the per-iteration batch clone plus
assembly on both sides. They measure cumulative allocation traffic, not
peak memory. This workload excludes
scheduling, adaptive selection, SQLite, rendering and Stockfish.
