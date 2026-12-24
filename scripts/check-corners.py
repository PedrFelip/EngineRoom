#!/usr/bin/env python3
"""Fails when a drawn element rounds its corners outside the shared scale.

4 details, 8 controls and the board, 12 surfaces; circles and capsules round by
half their height. 6 is a segmented pill, 2 points inside its control's 8.
"""
import json
import sys
from pathlib import Path

SCALE = (4, 6, 8, 12)


def off_scale(tree):
    for element in tree["elements"]:
        radius = element["radius"]
        _, _, width, height = element["rect"]
        side = min(width, height)
        # Slivers of a bar near zero, and a corner animating away, show no corner.
        if radius < 1 or side < 4 or radius >= side / 2 - 0.1:
            continue
        # A thumbnail board has squares too small for the full corner.
        if "square-" in element.get("key", "") and radius < 8:
            continue
        if not any(abs(radius - step) < 0.1 for step in SCALE):
            yield element["path"], radius


def main():
    root = Path(__file__).resolve().parent.parent
    # Captures of an older build may still lie around; they say nothing about this one.
    built = (root / "target/debug/engineroom-rune").stat().st_mtime
    paths = [Path(arg) for arg in sys.argv[1:]] or sorted(
        path for path in (root / "artifacts").glob("*.json") if path.stat().st_mtime >= built
    )
    errors = {}
    checked = 0
    for path in paths:
        tree = json.loads(path.read_text())
        if not isinstance(tree, dict) or "elements" not in tree:
            continue
        checked += 1
        for element, radius in off_scale(tree):
            errors.setdefault((element, round(radius, 1)), path.name)
    for (element, radius), name in sorted(errors.items()):
        print(f"{name}: {element} has radius {radius}", file=sys.stderr)
    assert checked, "no trees to check"
    if errors:
        sys.exit(1)
    print(f"corners: {checked} trees follow the scale")


if __name__ == "__main__":
    main()
