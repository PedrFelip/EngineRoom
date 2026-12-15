"""Headless coverage for the training right sidebar.

Reuses check-training.py's leak rules and accessibility helpers while asserting
the training-specific contract: a wide docked pane with the review inset/width/
resize behaviour, a compact inline panel with no nested scroll, Ctrl+Alt+B
hide/reopen that preserves the challenge, and an always-available exit.
"""
import importlib.util
import json
import re
from pathlib import Path

ARTIFACTS = Path(__file__).resolve().parent.parent / "artifacts"
REPORT = ARTIFACTS / "training-sidebar"

_spec = importlib.util.spec_from_file_location(
    "check_training", Path(__file__).with_name("check-training.py")
)
check_training = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(check_training)

SAN = re.compile(r"^(?:O-O(?:-O)?|[KQRBN]?[a-h]?[1-8]?x?[a-h][1-8](?:=[QRBN])?)[+#]?$")

CASES = {
    "training-sidebar-2.05": "docked",
    "training-sidebar-3.1": "resized",
    "training-sidebar-3.5": "hidden",
    "training-sidebar-4.1": "reopened",
    "training-sidebar-4.8": "review",
    "training-sidebar-compact-2.0": "open",
    "training-sidebar-compact-2.6": "hidden",
    "training-sidebar-compact-3.2": "reopened",
    "training-sidebar-compact-4.2": "review",
}


def visible(elements):
    return {
        key: el
        for key, el in elements.items()
        if not el.get("exiting") and el.get("opacity", 1) > 0.05
    }


def toggle(nodes, elements, state, errors, height):
    node = nodes.get("training-focus-board")
    if not node:
        errors.append("missing training-focus-board toggle")
        return
    check_training.check_control(
        "training-focus-board", elements, nodes, errors, height
    )
    if node.get("shortcut") != "Ctrl+Alt+B":
        errors.append(f"toggle shortcut is {node.get('shortcut')!r}")
    states = node.get("states") or []
    expected = "collapsed" if state == "hidden" else "expanded"
    if expected not in states:
        errors.append(f"toggle is not {expected}: {states}")
    header = elements.get("training-header", {}).get("rect")
    rect = elements.get("training-focus-board", {}).get("rect")
    if header and rect and not (header[1] - 0.5 <= rect[1] <= header[1] + header[3]):
        errors.append("toggle is not beside the header")


def revealed(texts, errors):
    if not any("Solução revelada" in text for text in texts):
        errors.append("solution was lost across the toggle")
    best = next((t for t in texts if t.startswith("Melhor lance:")), None)
    pv = next((t for t in texts if t.startswith("Linha:")), None)
    if not best or not SAN.fullmatch(best.split(":", 1)[1].strip()):
        errors.append(f"best move was lost or is not SAN: {best!r}")
    if not pv or len(pv.split(":", 1)[1].split()) < 2:
        errors.append(f"continuation was lost: {pv!r}")


def load(name):
    path = ARTIFACTS / f"{name}.json"
    tree = json.loads(path.read_text())
    elements = check_training.keyed_elements(tree)
    nodes = check_training.accessible_nodes(tree)
    return tree, elements, nodes


def check(name, state):
    tree, elements, nodes = load(name)
    errors = []
    if tree.get("warnings"):
        errors.append(f"Rune warnings: {tree['warnings']}")
    width, height = tree.get("viewport") or [0, 0]
    vis = visible(elements)

    if state == "review":
        if name.startswith("training-sidebar-compact"):
            if "chessboard" not in elements:
                errors.append("return to review is missing the board")
        elif "review-inspector" not in elements:
            errors.append("return to review is missing review-inspector")
        if any(key.startswith("training-") for key in set(elements) | set(nodes)):
            errors.append("review still shows training controls")
        return tree, errors

    check_training.check_leaks(elements, nodes, errors, name)
    if len([k for k in elements if k.startswith("square-")]) != 64:
        errors.append("the 64-square board is missing")
    for element in tree.get("elements") or []:
        if element.get("opacity", 1) <= 0.01:
            continue
        x, _, w, _ = element.get("rect", [0, 0, 0, 0])
        if x < -0.5 or x + w > width + 0.5:
            errors.append(f"horizontal bounds: {element.get('key', '?')}")
    toggle(nodes, elements, state, errors, height)
    if "training-exit" not in vis:
        errors.append("exit is not always available")

    board = elements.get("chessboard", {}).get("rect")
    if not board:
        errors.append("missing chessboard geometry")

    if name.startswith("training-sidebar-compact"):
        if state == "hidden":
            if "training-panel" in vis or "training-scroll" in vis:
                errors.append("compact panel is still visible when hidden")
            if "training-workspace" not in vis:
                errors.append("compact board viewport is missing when hidden")
        else:
            if "training-panel" not in vis or "training-scroll" not in vis:
                errors.append("compact panel did not reopen inline")
            if "training-panel-scroll" in vis:
                errors.append("compact panel traps scroll in a nested viewport")
            for key in ("training-next", "training-open-review"):
                check_training.check_control(key, vis, nodes, errors, height)
            controls = vis.get("training-controls", {}).get("rect")
            if controls and controls[1] + controls[3] > height + 0.5:
                errors.append(f"compact controls are off screen: {controls}")
            revealed(check_training.all_text(tree), errors)
        return tree, errors

    # Wide: the panel is docked in the shell's trailing slot.
    panel = vis.get("training-panel", {}).get("rect")
    if state == "hidden":
        if panel:
            errors.append("wide panel is still visible when hidden")
        if "training-sidebar-grip" in vis or "training-panel-scroll" in vis:
            errors.append("wide resize grip/scroll is still visible when hidden")
        if "training-workspace" not in vis:
            errors.append("wide board viewport is missing when hidden")
    else:
        if not panel:
            errors.append("wide panel is missing")
        else:
            expected = 352.0 if state == "docked" else 384.0
            if abs(panel[2] - expected) > 1.0:
                errors.append(f"panel width {panel[2]} != {expected}")
            if board and panel[0] < board[0] + board[2] - 0.5:
                errors.append("wide panel overlaps the board")
            if panel[1] < -0.5 or panel[1] + panel[3] > height + 0.5:
                errors.append(f"panel exceeds viewport: {panel}")
        if "training-panel-scroll" not in vis:
            errors.append("wide panel has no independent scroll")
        else:
            controls = vis.get("training-controls", {}).get("rect")
            scroll = vis["training-panel-scroll"]["rect"]
            if controls and controls[1] + 1.0 < scroll[1] + scroll[3]:
                errors.append("controls are not pinned below the panel scroll")
        if "training-sidebar-grip" not in vis:
            errors.append("wide resize grip is missing")
        else:
            grip = nodes.get("training-sidebar-grip") or {}
            if grip.get("role") != "splitter":
                errors.append(f"grip role is {grip.get('role')!r}")
            rng = grip.get("range") or []
            if len(rng) < 4 or rng[1:4] != [304, 392, 8]:
                errors.append(f"grip range is {rng}")
            if not {"increment", "decrement", "set-value"}.issubset(
                grip.get("actions") or []
            ):
                errors.append("grip does not support keyboard resize")
            if state == "resized" and "focused" not in (grip.get("states") or []):
                errors.append("grip did not take focus for keyboard resize")
        for key in ("training-next", "training-open-review"):
            check_training.check_control(key, vis, nodes, errors, height)
        revealed(check_training.all_text(tree), errors)
    return tree, errors


def main():
    REPORT.mkdir(parents=True, exist_ok=True)
    results = []
    trees = {}
    for name, state in CASES.items():
        tree, errors = check(name, state)
        trees[name] = tree
        result = {"case": name, "state": state, "errors": errors}
        results.append(result)
        (REPORT / f"{name}.result.json").write_text(
            json.dumps(result, indent=2) + "\n"
        )
        print(f"{'FAIL' if errors else 'PASS'} {name}")

    geometry_errors = []
    for prefix, hidden, reopened in (
        ("wide", "training-sidebar-3.5", "training-sidebar-4.1"),
        ("compact", "training-sidebar-compact-2.6", "training-sidebar-compact-3.2"),
    ):
        before = trees[hidden]["elements"]
        after = trees[reopened]["elements"]
        a = next((e for e in before if e.get("key") == "chessboard"), {})
        b = next((e for e in after if e.get("key") == "chessboard"), {})
        if a.get("rect", [0, 0, 0, 0])[2:] != b.get("rect", [0, 0, 0, 0])[2:]:
            geometry_errors.append(
                f"{prefix}: board size changed across hide/reopen "
                f"({a.get('rect')} -> {b.get('rect')})"
            )
    wide_small = next(
        e for e in trees["training-sidebar-2.05"]["elements"]
        if e.get("key") == "chessboard"
    )
    wide_big = next(
        e for e in trees["training-sidebar-3.1"]["elements"]
        if e.get("key") == "chessboard"
    )
    if wide_big["rect"][2] >= wide_small["rect"][2]:
        geometry_errors.append("resizing the panel wider did not shrink the board")
    for error in geometry_errors:
        print(f"GEOMETRY FAIL {error}")

    failed = sum(bool(r["errors"]) for r in results) + len(geometry_errors)
    (REPORT / "report.json").write_text(
        json.dumps(
            {"cases": len(results), "failed": failed, "results": results,
             "geometry_errors": geometry_errors},
            indent=2,
        )
        + "\n"
    )
    lines = ["# Training sidebar headless verification", "",
             f"Cases: {len(results)}; failures: {failed}", "",
             "| Case | State | Status | Errors |", "| --- | --- | --- | --- |"]
    for r in results:
        lines.append(
            f"| [{r['case']}](../{r['case']}.png) | {r['state']} | "
            f"{'FAIL' if r['errors'] else 'PASS'} | {len(r['errors'])} |"
        )
    lines += ["", "## Failures", ""]
    for r in results:
        for error in r["errors"]:
            lines.append(f"- {r['case']} ({r['state']}): {error}")
    for error in geometry_errors:
        lines.append(f"- geometry: {error}")
    (REPORT / "report.md").write_text("\n".join(lines) + "\n")
    print(f"Report: {REPORT / 'report.md'}")
    return int(failed > 0)


if __name__ == "__main__":
    raise SystemExit(main())
