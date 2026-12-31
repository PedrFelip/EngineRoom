#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
if [[ "${1:-}" != --already-built ]]; then
  cargo build --locked
fi
binary="target/debug/engineroom-rune"
# Debug builds report unkeyed sibling shifts on stderr; any one fails the check,
# as in check-headless.sh.
stderr_log="artifacts/responsive-stderr.log"
: >"$stderr_log"
# Captures are independent: a few run at once, and `captured` waits for them all.
jobs_limit=$(( ($(nproc) + 1) / 2 ))
run_app() {
  while (( $(jobs -rp | wc -l) >= jobs_limit )); do
    wait -n
  done
  { "$binary" "$@" 2>&1 1>&3 | tee -a "$stderr_log" >&2; } 3>&1 &
}
captured() {
  while [[ -n "$(jobs -p)" ]]; do
    wait -n
  done
}
for size in 720x560 900x700 1024x768 1440x1080; do
  run_app --size "$size" --snap "artifacts/home-$size.png" --tree "artifacts/home-$size.json" --scale 1
  for scene in start start-review start-empty start-puzzles-failed review-export-custom puzzles puzzles-home review settings settings-analysis manual play-game; do
    run_app --scene "$scene" --size "$size" --snap "artifacts/$scene-$size.png" --tree "artifacts/$scene-$size.json" --scale 1
  done
done
for scene in home-chesscom-results history-list palette-results; do
  run_app --scene "$scene" --size 720x560 --snap "artifacts/$scene-720x560.png" --tree "artifacts/$scene-720x560.json" --scale 1
done
run_app --scene settings-light --size 720x560 --snap artifacts/settings-light-720x560.png --tree artifacts/settings-light-720x560.json --scale 1
run_app --scene review --size 720x560 --script scripts/narrow-review.json --at 2 --snap artifacts/review-narrow-scrolled.png --tree artifacts/review-narrow-scrolled.json --scale 1
run_app --scene settings --size 720x560 --script scripts/narrow-settings.json --at 1.3 --snap artifacts/settings-narrow-scrolled.png --tree artifacts/settings-narrow-scrolled.json --scale 1
run_app --scene review --size 720x560 --script scripts/sidebar-responsive.json --at 1 --snap artifacts/review-collapsed-720x560.png --tree artifacts/review-collapsed-720x560.json --scale 1
run_app --scene settings --size 720x560 --script scripts/sidebar-wide.json --at 1 --snap artifacts/settings-sidebar-wide-720x560.png --tree artifacts/settings-sidebar-wide-720x560.json --scale 1
captured
python3 scripts/check-responsive.py
python3 scripts/check-corners.py
if grep -F "unkeyed sibling shift" "$stderr_log"; then
  echo "Rune reported unkeyed sibling shifts; give dynamic siblings .key(...)" >&2
  exit 1
fi
