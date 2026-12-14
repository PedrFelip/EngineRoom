#!/usr/bin/env bash
# Runs the opt-in metrics harnesses (render, runtime) in release and appends
# their JSON lines to OUT (never truncated, so callers can interleave base and
# head runs into two files). Repeated runs let perf_compare.py take medians.
#
#   scripts/perf-metrics.sh OUT.jsonl [REPEAT]
#
# Compare two checkouts with:
#   python3 .github/scripts/perf_compare.py --base base.jsonl --head head.jsonl
set -euo pipefail
out="$(realpath -m "${1:?uso: scripts/perf-metrics.sh OUT.jsonl [REPEAT]}")"
repeat="${2:-3}"
cd "$(dirname "$0")/.."
export ENGINE_ROOM_METRICS_OUT="$out"
cargo test --release --locked -p engineroom-rune -p engineroom-backend --no-run
for _ in $(seq "$repeat"); do
  cargo test --release --locked -p engineroom-rune render_metrics -- --ignored --test-threads=1
  cargo test --release --locked -p engineroom-backend runtime_metrics -- --ignored --test-threads=1
done
test -s "$out"
