#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
python3 scripts/test-headless-report.py
cargo build --locked
binary="target/debug/engineroom-rune"
# Debug builds report unkeyed sibling shifts on stderr; any one fails the check.
stderr_log="artifacts/headless-stderr.log"
: >"$stderr_log"
run_app() {
  { "$binary" "$@" 2>&1 1>&3 | tee -a "$stderr_log" >&2; } 3>&1
}
run_app --snap artifacts/home.png --tree artifacts/home.json --scale 1
for scene in puzzles puzzles-home puzzles-home-light puzzles-home-new puzzles-progress puzzles-daily puzzles-library puzzles-history puzzles-history-empty puzzles-celebration play play-game play-many play-grouped play-drag sessions sessions-colors sessions-grouped sessions-menu sessions-grouped-light sessions-drag folder-menu folder-editor home-file home-chesscom home-valid home-invalid home-light configure configure-deep manual review opening summary history settings settings-light settings-analysis settings-storage; do
  run_app --scene "$scene" --snap "artifacts/$scene.png" --tree "artifacts/$scene.json" --scale 1
done
run_app --scene puzzles --script scripts/puzzle-hints.json --at 1 --snap artifacts/hint.png --tree artifacts/hint.json --scale 1
run_app --scene puzzles-home-new --script scripts/puzzle-keys.json --at 1.6 --snap artifacts/puzzle-keys.png --tree artifacts/puzzle-keys.json --scale 1
run_app --scene puzzles --script scripts/puzzles.json --at 1 --tree artifacts/puzzles-solved.json --scale 1
run_app --scene review --script scripts/review.json --at 3.8 --snap artifacts/interaction.png --tree artifacts/interaction.json --scale 1
run_app --script scripts/settings.json --at 4 --snap artifacts/settings-interaction.png --tree artifacts/settings-interaction.json --scale 1
run_app --script scripts/import.json --at 3.8 --snap artifacts/import.png --tree artifacts/import.json --scale 1
run_app --scene opening --size 1100x860 --snap artifacts/compact.png --tree artifacts/compact.json --scale 1
for scene in home-file home-chesscom home-valid home-invalid configure configure-deep manual; do
  for size in 720x560 1440x1080; do
    run_app --scene "$scene" --size "$size" --snap "artifacts/$scene-$size.png" --tree "artifacts/$scene-$size.json" --scale 1
  done
done
# Sidebar states in both themes and at the minimum and roomy window sizes.
for scene in home-light review-light configure history settings settings-light demo-collapsed; do
  for size in 720x560 1440x1080; do
    run_app --scene "$scene" --size "$size" --snap "artifacts/sidebar-$scene-$size.png" --tree "artifacts/sidebar-$scene-$size.json" --scale 1
  done
done
run_app --script scripts/page-navigation.json --at 9 --snap artifacts/page-navigation.png --tree artifacts/page-navigation.json --scale 1
# The play captures and their assertions are produced by check-play.py.
python3 scripts/check-play.py
python3 scripts/check-sidebar.py
python3 scripts/check-tree.py
python3 scripts/check-puzzles.py
for scene in review review-light; do
  for checkpoint in 1.2 1.6 2.2; do
    run_app --scene "$scene" --size 1440x1080 --script scripts/right-sidebar.json --at "$checkpoint" --snap "artifacts/right-$scene-$checkpoint.png" --tree "artifacts/right-$scene-$checkpoint.json" --scale 1
  done
done
python3 scripts/check-right-sidebar.py
python3 scripts/check-review-matrix.py
if grep -F "unkeyed sibling shift" "$stderr_log"; then
  echo "Rune reported unkeyed sibling shifts; give dynamic siblings .key(...)" >&2
  exit 1
fi
