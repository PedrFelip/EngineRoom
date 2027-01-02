#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p artifacts
if [[ "${1:-}" != --preflight-done ]]; then
  python3 scripts/test-headless-report.py
  python3 scripts/test-training-check.py
fi
cargo build --locked
binary="target/debug/engineroom-rune"
# Debug builds report unkeyed sibling shifts on stderr; any one fails the check.
stderr_log="artifacts/headless-stderr.log"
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
run_app --snap artifacts/home.png --tree artifacts/home.json --scale 1
for scene in start start-light start-review start-empty start-goal start-puzzles-failed training-feedback-light puzzles puzzles-home puzzles-home-light puzzles-home-new puzzles-home-records puzzles-home-empty puzzles-progress puzzles-daily puzzles-library puzzles-history puzzles-history-empty puzzles-celebration review-export-coach review-export-custom play play-game play-many play-grouped play-drag sessions sessions-colors sessions-grouped sessions-menu sessions-grouped-light sessions-drag folder-menu folder-editor home-empty home-chesscom home-chesscom-results home-chesscom-loading home-known-user home-refresh-error home-manual home-valid home-invalid home-light configure configure-deep manual review review-opening review-loading review-loading-light review-loading-summary review-refining opening summary history history-list history-loading history-error history-no-results settings settings-light settings-analysis settings-storage palette palette-results palette-loading palette-none palette-error; do
  run_app --scene "$scene" --snap "artifacts/$scene.png" --tree "artifacts/$scene.json" --scale 1
done
run_app --scene puzzles --script scripts/puzzle-hints.json --at 1 --snap artifacts/hint.png --tree artifacts/hint.json --scale 1
run_app --scene puzzles-home-new --script scripts/puzzle-keys.json --at 1.6 --snap artifacts/puzzle-keys.png --tree artifacts/puzzle-keys.json --scale 1
run_app --scene puzzles --script scripts/puzzles.json --at 1 --tree artifacts/puzzles-solved.json --scale 1
# Find the Best Move: every phase at both sizes.
for scene in training training-evaluating training-feedback training-feedback-miss training-feedback-close training-revealed training-summary training-identity training-empty; do
  for size in 720x560 1440x1080; do
    run_app --scene "$scene" --size "$size" --snap "artifacts/$scene-$size.png" --tree "artifacts/$scene-$size.json" --scale 1
  done
done
# Review -> Worksheet preview swap: no review surface may crossfade in.
for checkpoint in 0.3 0.45 0.55 0.7 0.9 1.3 2.0; do
  run_app --scene summary --size 1440x1080 --script scripts/preview-transition.json --at "$checkpoint" --snap "artifacts/preview-transition-$checkpoint.png" --tree "artifacts/preview-transition-$checkpoint.json" --scale 1
done
captured
python3 scripts/check-preview-transition.py
# Entry -> reveal -> next -> exit. Checkpoints land inside each finite
# transition and after it settles, so the piece is seen interpolating.
for checkpoint in 0.75 0.95 1.0 1.35 1.9 2.0 2.2 2.75 2.95 3.0 3.35 4.0; do
  run_app --scene training-ready --size 1440x1080 --script scripts/training.json --at "$checkpoint" --snap "artifacts/training-interaction-$checkpoint.png" --tree "artifacts/training-interaction-$checkpoint.json" --scale 1
done
# The same flow from the compact Lances panel at the 720x560 minimum.
for checkpoint in 0.7 0.95 1.0 1.3 1.7 1.9 2.0 2.2 2.75 3.0 3.2 4.0; do
  run_app --scene training-ready --size 720x560 --script scripts/training-compact.json --at "$checkpoint" --snap "artifacts/training-compact-interaction-$checkpoint.png" --tree "artifacts/training-compact-interaction-$checkpoint.json" --scale 1
done
# Right pane toggle, resize and preservation while training.
for checkpoint in 2.05 3.1 3.5 4.1 4.8; do
  run_app --scene training-ready --size 1440x1080 --script scripts/training-sidebar.json --at "$checkpoint" --snap "artifacts/training-sidebar-$checkpoint.png" --tree "artifacts/training-sidebar-$checkpoint.json" --scale 1
done
for checkpoint in 2.0 2.6 3.2 4.2; do
  run_app --scene training-ready --size 720x560 --script scripts/training-sidebar-compact.json --at "$checkpoint" --snap "artifacts/training-sidebar-compact-$checkpoint.png" --tree "artifacts/training-sidebar-compact-$checkpoint.json" --scale 1
done
captured
python3 scripts/check-training-sidebar.py
# Inline Luau annotation preview: every state at both sizes.
for scene in preview-coach preview-worksheet preview-loading preview-error preview-empty preview-exporting preview-export-error; do
  for size in 720x560 1440x1080; do
    run_app --scene "$scene" --size "$size" --snap "artifacts/$scene-$size.png" --tree "artifacts/$scene-$size.json" --scale 1
  done
done
captured
python3 scripts/check-preview.py
python3 scripts/check-training.py
run_app --scene review --script scripts/review.json --at 3.8 --snap artifacts/interaction.png --tree artifacts/interaction.json --scale 1
run_app --script scripts/settings.json --at 4 --snap artifacts/settings-interaction.png --tree artifacts/settings-interaction.json --scale 1
run_app --script scripts/import.json --at 3.8 --snap artifacts/import.png --tree artifacts/import.json --scale 1
# Resuming the last session takes one press on the start page.
run_app --scene start --script scripts/start.json --at 1 --snap artifacts/start-resumed.png --tree artifacts/start-resumed.json --scale 1
run_app --scene opening --size 1100x860 --snap artifacts/compact.png --tree artifacts/compact.json --scale 1
for scene in home-empty home-chesscom home-valid home-invalid configure configure-deep manual; do
  for size in 720x560 1440x1080; do
    run_app --scene "$scene" --size "$size" --snap "artifacts/$scene-$size.png" --tree "artifacts/$scene-$size.json" --scale 1
  done
done
# Sidebar states in both themes and at the minimum and roomy window sizes.
for scene in start home-light review-light configure history settings settings-light demo-collapsed; do
  for size in 720x560 1440x1080; do
    run_app --scene "$scene" --size "$size" --snap "artifacts/sidebar-$scene-$size.png" --tree "artifacts/sidebar-$scene-$size.json" --scale 1
  done
done
run_app --script scripts/page-navigation.json --at 9 --snap artifacts/page-navigation.png --tree artifacts/page-navigation.json --scale 1
# The quick search, from the keys to the chosen entry and back.
run_app --scene review --script scripts/palette.json --at 1.8 --snap artifacts/palette-run.png --tree artifacts/palette-run.json --scale 1
# The play captures and their assertions are produced by check-play.py.
captured
python3 scripts/check-play.py
python3 scripts/check-sidebar.py
python3 scripts/check-tree.py
python3 scripts/check-puzzles.py
for scene in review review-light; do
  for checkpoint in 1.2 1.6 2.2; do
    run_app --scene "$scene" --size 1440x1080 --script scripts/right-sidebar.json --at "$checkpoint" --snap "artifacts/right-$scene-$checkpoint.png" --tree "artifacts/right-$scene-$checkpoint.json" --scale 1
  done
done
captured
python3 scripts/check-right-sidebar.py
python3 scripts/check-corners.py
python3 scripts/check-review-matrix.py
if grep -F "unkeyed sibling shift" "$stderr_log"; then
  echo "Rune reported unkeyed sibling shifts; give dynamic siblings .key(...)" >&2
  exit 1
fi
