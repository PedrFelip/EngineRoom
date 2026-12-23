# UCI header parsing on Stockfish 19 output

## Production Rust fast path

The current harness compares the guarded ASCII tokenizer to the same
parser body with unconditional Unicode splitting. On the 68 scored Stockfish
headers, the guarded parser matched every baseline field and reduced median
batch time per line by 25.2% in a six-round run pinned to CPU 2.
All six rounds favored the guarded parser. Both recorded zero allocations.

| Implementation | p50 ns/line | p95 | p99 |
|---|---:|---:|---:|
| Unicode baseline | 266.91 | 298.85 | 319.41 |
| Production Rust | 199.56 | 216.14 | 237.91 |
| Native Blood | 219.23 | 244.88 | 271.40 |

[Raw metrics](rust-fast-path.jsonl). The ASCII check is limited to 1024
bytes to bound scanning of long PVs. Longer lines, non-ASCII text and vertical
tabs use Unicode splitting. The threshold is a heuristic. This corpus measures
ordinary ASCII headers, not fallback performance or whole-search latency.

## Historical Phase 4 comparison before the Rust optimization

The following measurements used the original tokenizer and an unguarded
ASCII control. The current script replaces that control with the Unicode
baseline. Keep the production Rust parser. Blood saved about 30 ns per scored line
against the current implementation in this run. Changing only the Rust
tokenizer saved about 103 ns. Across the 48 scored lines in the MultiPV
fixture these differences would amount to roughly 1.4 and 4.9 microseconds
respectively, assuming the measured medians. Neither is a measured change
in search time. Profile the whole application before changing its parser.

## Standalone measurements

Run `taskset -c 2 ./compare.sh` on Linux x86-64-v3. The script defaults to a
fresh JSONL file per run. An explicit ENGINE_ROOM_METRICS_OUT appends instead.
Recorded on Ryzen 5 3600X with rustc 1.98.1 and Blood 0.0.20, release builds,
optimization level 3, overflow checks enabled, x86-64-v3 on both sides.

| Parser | p50 ns/line | p95 | p99 | Million lines/s at p50 |
|---|---:|---:|---:|---:|
| Rust header | 252.52 | 375.69 | 413.42 | 3.96 |
| Blood header | 222.54 | 300.47 | 374.35 | 4.49 |
| Rust ASCII control | 149.79 | 206.84 | 235.89 | 6.68 |
| Blood bestmove only | 41.72 | 58.83 | 65.74 | 23.97 |

| Round | Rust p50 | Blood p50 | Rust ASCII p50 | Blood / Rust |
|---|---:|---:|---:|---:|
| 1 | 249.73 | 221.19 | 149.68 | 0.886 |
| 2 | 254.56 | 222.26 | 150.96 | 0.873 |
| 3 | 252.37 | 222.77 | 149.86 | 0.883 |
| 4 | 255.18 | 220.99 | 149.39 | 0.866 |
| 5 | 250.79 | 224.11 | 147.81 | 0.894 |
| 6 | 253.64 | 223.25 | 150.44 | 0.880 |

Each variant cycles through the same 68 captured scored lines. Each round
rotates execution order and discards five warmups before 100 timed batches
of 4096 parses. The table divides batch percentiles by 4096. Samples within
a round are correlated. The four captured best moves run separately in
Blood only. Rust detects search completion differently. All measured batches
recorded zero heap allocations in their respective runtimes.

## What the figures cover

The build script extracts the private Rust header type and parser directly
from EngineRoom source. It also compiles a copy using split_ascii_whitespace
and checks all fields for equality across this corpus before timing. That
change loses Unicode whitespace support and remains experimental.

Rust records the first move boundary and converts mate scores to its internal
encoding. Blood scans ASCII separators, trims PV tails, preserves typed scores
and rejects duplicate scores. Both defer move decoding. The timers exclude
file I/O, process startup, full PV conversion and language boundary calls.
These results compare implementations on a small repeated corpus. They do
not predict speed on other CPUs, toolchains or engine output.

## Phase 5 integration decision

Both static and shared C ABI libraries passed the Linux wrapper tests,
including all 101 fixture lines, invalid UTF-8 and concurrent calls. Run
the [bridge suite](bridge/README.md) from this directory with

```sh
BLOOD_CPU=x86-64-v3 RUSTFLAGS='-C target-cpu=x86-64-v3' taskset -c 2 ./bridge/test.sh
```

The isolated run of the Rust wrapper used the same 68 scored headers and
600 measured batches per linking mode. Static linking took 330.59 ns/line
at p50 and shared linking took 338.01 ns/line. Each measured call allocated
once in Blood to convert input bytes into a string. These runs include
validation and wrapper work and were measured separately from Phase 4.
They do not isolate the cost of a C function call.

Keep this bridge experimental. Both modes cost more per line than the current
Rust implementation, and the Windows build remains unverified. If application
profiling makes parsing a priority, first evaluate ASCII tokenization with a
Unicode fallback in Rust. A future Blood implementation could accept byte
slices directly to avoid copying input across the boundary.
