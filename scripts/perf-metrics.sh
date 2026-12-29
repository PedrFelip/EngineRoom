#!/usr/bin/env bash
# Runs the opt-in metrics harnesses (render, restore, runtime) in release and appends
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
# A filter that matches no test still exits 0, so each suite must add records.
suite() {
  local before
  before=$({ wc -l <"$out"; } 2>/dev/null || echo 0)
  cargo test --release --locked -p "$1" "$2" -- --ignored --test-threads=1
  if [ "$({ wc -l <"$out"; } 2>/dev/null || echo 0)" -le "$before" ]; then
    echo "perf-metrics: $2 não gravou métricas em $out" >&2
    exit 1
  fi
}
for _ in $(seq "$repeat"); do
  suite engineroom-rune render_metrics
  suite engineroom-rune restore_metrics
  suite engineroom-backend runtime_metrics
done
# REPEAT=0 (or not a number) runs nothing: still an error.
test -s "$out"
