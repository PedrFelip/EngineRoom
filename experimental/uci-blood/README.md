# UCI in Blood

Run from this directory with Blood 0.0.20 and Cargo.

```sh
blood test
blood check
blood lint
./compare.sh
```

Pass one complete engine line to `uci.parse_info` or `uci.parse_bestmove`.
Both return an option. Slice the original string with `line[span.start..span.end]`
for a PV, best move or ponder move. Offsets are bytes and the end is exclusive.
The caller keeps the original line. No board legality checks are performed.

Info accepts partial updates, defaults depth to 0 and MultiPV to 1, skips
unknown tokens, stops at string and treats the rest after pv as opaque text.
Invalid depth, rank or score rejects the line. Malformed nodes/time are skipped
without consuming the next keyword. An empty PV is treated as absent. Duplicate
scores and repeated or misplaced bounds are rejected. A valid best move survives
a malformed suffix, with ponder omitted. Scores retain signed mate
distances or centipawns. Bestmove accepts coordinate moves, 0000 and (none).

The [benchmark and integration decision](RESULTS.md) explains the measured
workloads, per-round results and limitations. The Linux x86-64-v3 comparison
script uses engineroom-metrics and checks both runtimes for allocations.

## Differential replay

Run `cargo test --test replay -- --nocapture` with Blood on PATH. No engine
is required for replay. The four captured fixtures contain Stockfish 19 search output
with WDL enabled, captured from the bundled Linux binary. Run
`python3 capture.py` or `python3 capture.py /path/to/stockfish` to replace them.
Timing, processor diagnostics and search results can vary. Review changes
before committing. The corpus expects exact evaluations and info strings.

The test compares depth, MultiPV rank, score and the full PV to EngineRoom's
public Rust parse_info. Only the replay adapter converts signed mate distances
to EngineRoom's centipawn encoding (including mate 0). Nodes and time are
checked against the original tokens, treating missing fields as zero.
Best moves and ponder moves must round-trip. Diagnostic strings must stay
unscored. The additional synthetic bounds and recovery fixtures exercise aspiration
failures, malformed optional fields, mate encoding limits and broken ponder.

## Property tests

Run `blood test -k generated --seeds 256` for 32 iterations per seed in each
of three properties. Use `blood test -k generated --seed 17` to reproduce one
seed. The suite generates typed headers, UTF-8 tails and promotion/ponder
spans. The release harness fails on any measured Blood heap allocation.

## Rust automatic review and checkpoints

Run `cargo test --release --locked --test pipeline` to check serialized
final-result parity. To measure, run
`taskset -c 2 cargo test --release --locked --test pipeline -- --ignored --nocapture`.
Set ENGINE_ROOM_METRICS_OUT to a fresh path for JSONL.

The benchmark replays 53 captured Stockfish 19 lines after 1.e4 c5 2.Nf3 d6
with four variations and twelve depths. A current-thread Tokio runtime
alternates the order of two modes. Five warmup pairs precede 100 measured
pairs of 64 searches. Each sample is a batch average per replay.
The observed path holds its receiver until bestmove without reading it,
as the previous automatic queue did. The final-only path calls evaluate
with Mode::Time and no history, which uses the same internal search as
the new queue. Both include owned input lines, async port calls and result
destruction. Neither includes engine computation, worker dispatch, SAN,
persistence or scheduler cache lookups.

| Mode | p50 µs | p95 µs | Allocations | Bytes requested |
|---|---:|---:|---:|---:|
| With checkpoints | 31.995 | 35.398 | 222 | 15,451 |
| Final only | 17.549 | 19.123 | 127 | 9,155 |

[Raw measurements](pipeline.jsonl). These numbers describe the cost of
processing the transcript, not the duration of a Stockfish search.
