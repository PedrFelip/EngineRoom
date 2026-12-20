"""Prove the review -> preview swap never crossfades normal review surfaces.

At 0.55 s the script has pressed `export-preview` (0.4 s). Before the fix the
review board, its candidate arrow and the inspector were still mounted at ~0.36
opacity while the preview faded in at ~0.52, visibly leaking move arrows and
engine hints over a Worksheet question. The settle-on-swap fix makes the whole
surface change in one frame: from that checkpoint on, no review key remains.
"""
import json
from pathlib import Path

ARTIFACTS = Path(__file__).resolve().parent.parent / "artifacts"
CHECKPOINTS = ("0.3", "0.45", "0.55", "0.7", "0.9", "1.3", "2.0")
REVIEW_KEYS = (
    "chessboard",
    "candidate-arrow-0",
    "review-inspector",
    "review-summary",
    "review-board",
)

for at in CHECKPOINTS:
    tree = json.loads((ARTIFACTS / f"preview-transition-{at}.json").read_text())
    assert not tree["warnings"], (at, tree["warnings"])
    keyed = {e["key"]: e for e in tree["elements"] if "key" in e}
    preview = "preview-board" in keyed
    leaked = [key for key in REVIEW_KEYS if key in keyed]
    if at in ("0.3", "0.45"):
        assert not preview, (at, "preview opened too early")
        continue
    assert preview, (at, "preview failed to open")
    assert not leaked, (at, "review surface leaked into preview", leaked)
    # No partially transparent transition remnant either.
    fading = [
        key
        for key, node in keyed.items()
        if key in REVIEW_KEYS and 0.0 < node.get("opacity", 1.0) < 1.0
    ]
    assert not fading, (at, "crossfaded review surface", fading)

print("preview transition headless trees OK")
