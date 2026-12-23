# UCI in Blood

Run from this directory with Blood 0.0.20 and Cargo.

```sh
blood test
blood check
blood lint
ENGINE_ROOM_METRICS_OUT="$PWD/target/results.jsonl" cargo run --release
```

Pass one complete engine line to `uci.parse_info` or `uci.parse_bestmove`.
Both return an option. Slice the original string with `line[span.start..span.end]`
for a PV, best move or ponder move. Offsets are bytes and the end is exclusive.
The caller keeps the original line. No board legality checks are performed.

Info accepts partial updates, defaults depth to 0 and MultiPV to 1, skips
unknown tokens, stops at string and treats the rest after pv as opaque text.
Malformed recognized numbers reject the line. Scores retain signed mate
distances or centipawns. Bestmove accepts coordinate moves, 0000 and (none).

The standalone Rust harness builds Blood and collects 100 paired samples
after five warmups. Each case cycles through three synthetic lines for 4096
parses. Blood times each loop and counts heap allocations across both loops.
engineroom-metrics reports batch nanoseconds and combined allocation counts.
Console ns/line figures divide each batch percentile by 4096. They describe
batch throughput, not individual latency. JSONL output appends to the given file.

## Differential replay

Run `cargo test --test replay -- --nocapture` with Blood on PATH. No engine
is required for replay. The four fixtures contain Stockfish 19 search output
with WDL enabled, captured from the bundled Linux binary. Run
`python3 capture.py` or `python3 capture.py /path/to/stockfish` to replace them.
Timing, processor diagnostics and search results can vary. Review changes
before committing. The corpus expects exact evaluations and info strings.

The test compares depth, MultiPV rank, score and the full PV to EngineRoom's
public Rust parse_info. Only the replay adapter converts signed mate distances
to EngineRoom's centipawn encoding (including mate 0). Nodes and time are
checked against the original tokens, treating missing fields as zero.
Best moves and ponder moves must round-trip. Diagnostic strings must stay
unscored. These captures do not exercise aspiration bounds or malformed input.
