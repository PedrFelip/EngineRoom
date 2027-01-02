"""Verify headless "Find the Best Move" training scenes and interaction checkpoints.

The training board reuses the shared chessboard primitives but replaces the review
inspector with the challenge panel, so this checker deliberately does not impose
the review matrix's `review-inspector` geometry. Instead it checks the training
workspace/scroll layout, the 64 squares and the phase-specific controls, plus
absence of the review analysis affordances that training must conceal.
"""
import argparse
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ARTIFACTS = ROOT / "artifacts"
REPORT = ARTIFACTS / "training"

# case name -> expected phase. Static scenes cover both window sizes; the four
# interaction checkpoints replay scripts/training.json (entry, reveal, next, exit)
# on the wide layout, and scripts/training-compact.json replays the same flow from
# the compact Lances panel at the supported minimum 720x560.
CASES = {
    "training-720x560": "concealed",
    "training-1440x1080": "concealed",
    "training-evaluating-720x560": "evaluating",
    "training-evaluating-1440x1080": "evaluating",
    "training-feedback-720x560": "feedback",
    "training-feedback-1440x1080": "feedback",
    "training-feedback-miss-720x560": "feedback-miss",
    "training-feedback-miss-1440x1080": "feedback-miss",
    "training-feedback-close-720x560": "feedback-miss",
    "training-feedback-close-1440x1080": "feedback-miss",
    "training-revealed-720x560": "revealed",
    "training-revealed-1440x1080": "revealed",
    "training-summary-720x560": "summary",
    "training-summary-1440x1080": "summary",
    "training-identity-720x560": "concealed",
    "training-identity-1440x1080": "concealed",
    "training-empty-720x560": "gate",
    "training-empty-1440x1080": "gate",
    "training-interaction-0.75": "concealed",
    "training-interaction-0.95": "concealed",
    "training-interaction-1.0": "concealed",
    "training-interaction-1.35": "concealed",
    "training-interaction-1.9": "revealed",
    "training-interaction-2.0": "revealed",
    "training-interaction-2.2": "revealed",
    "training-interaction-2.75": "concealed",
    "training-interaction-2.95": "concealed",
    "training-interaction-3.0": "concealed",
    "training-interaction-3.35": "concealed",
    "training-interaction-4.0": "review",
    "training-compact-interaction-0.7": "concealed",
    "training-compact-interaction-0.95": "concealed",
    "training-compact-interaction-1.0": "concealed",
    "training-compact-interaction-1.3": "concealed",
    "training-compact-interaction-1.7": "revealed",
    "training-compact-interaction-1.9": "revealed",
    "training-compact-interaction-2.0": "revealed",
    "training-compact-interaction-2.2": "revealed",
    "training-compact-interaction-2.75": "concealed",
    "training-compact-interaction-3.0": "concealed",
    "training-compact-interaction-3.2": "concealed",
    "training-compact-interaction-4.0": "review",
}

# Checkpoint pairs that bracket a finite transition, plus the settled frame that
# follows it. The moving-piece overlay must exist between the two times, move,
# and be gone once the committed board is shown.
MOTION_PAIRS = (
    ("training-interaction-0.75", "training-interaction-0.95", "training-interaction-1.35"),
    ("training-interaction-1.9", "training-interaction-2.0", "training-interaction-2.2"),
    ("training-interaction-2.75", "training-interaction-2.95", "training-interaction-3.35"),
    ("training-compact-interaction-0.7", "training-compact-interaction-0.95", "training-compact-interaction-1.3"),
)
MOVING_KEY = "training-move-piece-0"
SQUARE_LABEL = re.compile(r"^[a-h][1-8] ([^,]+)")


def board_signature(tree):
    """Map each board square to its piece name from the accessibility label."""
    signature = {}
    for element in tree.get("elements", []) or []:
        if element.get("exiting") or element.get("opacity", 1) <= 0:
            continue
        key = element.get("key", "")
        label = element.get("label", "")
        if key.startswith("square-") and isinstance(label, str):
            match = SQUARE_LABEL.match(label)
            if match:
                signature[key] = match.group(1)
    return signature


def moving_rect(tree):
    """Rect of a *visible* moving piece; Rune keeps removed keys while they exit."""
    for element in tree.get("elements", []) or []:
        if element.get("key") == MOVING_KEY and not element.get("exiting") and element.get("opacity", 1) > 0.05:
            return element.get("rect")
    return None


def check_motion(trees, errors):
    """Verify the piece actually glides and the board changes when it settles."""
    for early, late, settled in MOTION_PAIRS:
        if any(name not in trees for name in (early, late, settled)):
            continue
        early_rect = moving_rect(trees[early])
        late_rect = moving_rect(trees[late])
        settled_rect = moving_rect(trees[settled])
        if early_rect is None or late_rect is None:
            errors.append(f"{early}/{late}: missing moving-piece overlay mid animation")
        else:
            if early_rect[:2] == late_rect[:2]:
                errors.append(
                    f"{early}/{late}: moving piece did not interpolate "
                    f"({early_rect[:2]} -> {late_rect[:2]})"
                )
            if settled_rect is not None:
                errors.append(f"{settled}: moving piece is still visible after the transition")
        before = board_signature(trees[early])
        after = board_signature(trees[settled])
        if before and after and before == after:
            errors.append(f"{early}/{settled}: the animated move left the board unchanged")
        if early in ("training-interaction-0.75", "training-interaction-2.75", "training-compact-interaction-0.7", "training-compact-interaction-2.75"):
            texts = all_text(trees[early])
            if not any("Sua vez" in text for text in texts):
                errors.append(f"{early}: missing the turn cue during entry")
            if not any("Lance anterior:" in text for text in texts):
                errors.append(f"{early}: missing the preceding SAN during entry")

SAN = re.compile(r"^(?:O-O(?:-O)?|[KQRBN]?[a-h]?[1-8]?x?[a-h][1-8](?:=[QRBN])?)[+#]?$")
CLASS_LABELS = {
    "Livro", "Melhor", "Excelente", "Bom", "Imprecisão", "Erro", "Blunder",
}
LEAK_PREFIXES = (
    "candidate-", "evaluation-", "move-", "branches-", "variation-",
    "critical-", "review-", "analysis-", "dialog-",
)
LEAK_EXACT = {
    "position-evaluation", "compact-panel", "compact-review-tabs", "playback",
    "start-training", "learning-filter", "move-feedback", "move-list",
}
PHASE_KEYS = {
    "concealed": "training-prompt",
    "evaluating": "training-evaluating",
    "feedback": "training-feedback",
    "revealed": "training-revealed",
}
# Controls each phase must expose and must hide. A solved attempt only moves
# on (or opens the engine line); a miss offers retry first; a revealed
# challenge exposes the line stepper and never offers reveal, retry or skip.
PHASE_CONTROLS = {
    "concealed": (["training-reveal", "training-skip"], ["training-next", "training-retry"]),
    "evaluating": (["training-reveal", "training-skip"], ["training-next", "training-retry"]),
    "feedback": (["training-next", "training-reveal"], ["training-retry", "training-skip"]),
    "feedback-miss": (["training-retry", "training-reveal", "training-skip"], ["training-next"]),
    "revealed": (
        ["training-next", "training-open-review", "training-pv-reset",
         "training-pv-previous", "training-pv-next"],
        ["training-reveal", "training-retry", "training-skip"],
    ),
}
PHASE_TEXT = {
    "concealed": "Encontre o melhor lance",
    "evaluating": "Avaliando seu lance",
    "feedback": "Sua tentativa:",
    "revealed": "Solução revelada",
}


def walk(node):
    yield node
    for child in node.get("children", []) or []:
        yield from walk(child)


def keyed_elements(tree):
    return {e["key"]: e for e in tree.get("elements", []) or [] if "key" in e}


def accessible_nodes(tree):
    return {n["key"]: n for n in walk(tree.get("accessibility") or {}) if n.get("key")}


def all_text(tree):
    values = []
    for e in tree.get("elements", []) or []:
        # Rune keeps removed keyed elements in the tree while they exit; their
        # copy is no longer on screen and must not count as a leak.
        if e.get("exiting") or e.get("opacity", 1) <= 0.05:
            continue
        for field in ("text", "label"):
            value = e.get(field)
            if isinstance(value, str) and value:
                values.append(value)
    return values


def check_control(key, elements, nodes, errors, height):
    element = elements.get(key)
    if not element:
        errors.append(f"Missing element: {key}")
        return
    node = nodes.get(key)
    if not node:
        errors.append(f"Missing accessible control: {key}")
        return
    if node.get("role") != "button":
        errors.append(f"Invalid accessibility role for {key}: {node.get('role')}")
    if not str(node.get("name", "")).strip() or node.get("name") == key:
        errors.append(f"Accessible control has no name: {key}")
    disabled = "disabled" in node.get("states", []) or []
    if not disabled:
        actions = node.get("actions", []) or []
        if not {"click", "focus"}.issubset(actions):
            errors.append(f"Accessible control is not clickable/focusable: {key}")
        if not element.get("focusable"):
            errors.append(f"Control is not focusable: {key}")
        rect = element.get("rect", [0, 0, 0, 0])
        if rect[3] < 32:
            errors.append(f"Control target too short: {key} ({rect[3]} pt)")
        if rect[1] < -0.5 or rect[1] + rect[3] > height + 0.5:
            errors.append(f"Control exceeds viewport height: {key} ({rect})")


def check_leaks(elements, nodes, errors, phase):
    for key, element in elements.items():
        # A removed key stays in the tree only while its exit motion fades;
        # it is no longer shown and is not a real leak.
        if element.get("exiting") or element.get("opacity", 1) <= 0.05:
            continue
        if key in LEAK_EXACT or key.startswith(LEAK_PREFIXES):
            errors.append(f"{phase}: leaked review control {key}")
    for key in nodes:
        if key in LEAK_EXACT or key.startswith(LEAK_PREFIXES):
            errors.append(f"{phase}: leaked accessible review control {key}")
    for node in nodes.values():
        if node.get("role") == "img" and node.get("name") in CLASS_LABELS:
            errors.append(f"{phase}: leaked classification badge {node['name']}")
    for element in elements.values():
        if element.get("role") == "img" and element.get("label") in CLASS_LABELS:
            errors.append(f"{phase}: leaked classification badge {element['label']}")


def check_reveal(texts, errors):
    best = None
    pv = None
    for value in texts:
        if value.startswith("Melhor lance:"):
            best = value.split(":", 1)[1].strip()
        if value.startswith("Linha:"):
            pv = value.split(":", 1)[1].strip()
    if best is None:
        errors.append("Reveal is missing the best-move text")
    elif best in ("", "—", "-"):
        errors.append("Reveal shows a placeholder best move")
    elif not SAN.fullmatch(best):
        errors.append(f"Reveal best move is not SAN: {best!r}")
    if pv is None:
        errors.append("Reveal is missing the SAN continuation (PV)")
    elif pv in ("", "—", "-"):
        errors.append("Reveal shows a placeholder continuation")
    else:
        tokens = pv.split()
        if len(tokens) < 2:
            errors.append("Reveal continuation has no follow-up moves")
        for token in tokens:
            if not SAN.fullmatch(token):
                errors.append(f"Reveal continuation contains a non-SAN token: {token!r}")
        if best and tokens and tokens[0] != best:
            errors.append("Reveal continuation does not start with the best move")


def check_tree(tree, phase):
    """Return a list of problems; an empty list means the tree satisfies the phase."""
    errors = []
    if not isinstance(tree, dict):
        return ["Tree is not a JSON object"]
    viewport = tree.get("viewport") or [0, 0]
    width, height = viewport[0], viewport[1]
    if tree.get("warnings"):
        errors.append(f"Rune warnings: {tree['warnings']}")

    elements = keyed_elements(tree)
    # Removed keys remain in the tree while Rune fades them out; phase assertions
    # care about controls that are actually on screen. The "return to review"
    # case still uses the full set, where a compact tab switch fades the panel.
    visible = {
        key: element
        for key, element in elements.items()
        if not element.get("exiting") and element.get("opacity", 1) > 0.05
    }
    nodes = accessible_nodes(tree)
    texts = all_text(tree)
    squares = [key for key in elements if key.startswith("square-")]

    for element in tree.get("elements", []) or []:
        if element.get("opacity", 1) <= 0.01:
            continue
        x, _, w, _ = element.get("rect", [0, 0, 0, 0])
        if x < -0.5 or x + w > width + 0.5:
            errors.append(f"Horizontal bounds: {element.get('path', element.get('key', '?'))}")

    if phase == "review":
        # Training starts from the summary and returns to the tab it left.
        for key in ("chessboard", "review-inspector", "review-summary"):
            if key not in elements:
                errors.append(f"Return to review is missing {key}")
        if len(squares) != 64:
            errors.append(f"Expected 64 board squares after exit, got {len(squares)}")
        for key in set(elements) | set(nodes):
            if key.startswith("training-"):
                errors.append(f"Return to review still shows {key}")
        return errors

    if phase == "gate":
        allowed = {"training-header-status", "training-header", "training-gate", "training-exit"}
        for key in ("training-header", "training-gate", "training-exit"):
            if key not in elements:
                errors.append(f"Gate is missing {key}")
        if "chessboard" in elements or squares:
            errors.append("Gate must not render a chessboard")
        if not any("Treino indisponível" in text for text in texts):
            errors.append("Gate is missing its explanation heading")
        if not any("Jogador selecionado" in text for text in texts):
            errors.append("Gate must explain the selected player")
        # An incomplete review has no eligible challenges for either side, so
        # the gate must not offer the misleading opposite-side shortcut.
        if "training-opposite-side" in elements or "training-opposite-side" in nodes:
            errors.append("Gate must not offer the opposite side on an incomplete review")
        if any("Treinar lances das" in text for text in texts):
            errors.append("Gate leaked opposite-side training copy")
        check_control("training-exit", elements, nodes, errors, height)
        for key in set(elements) | set(nodes):
            if key.startswith("training-") and key not in allowed:
                errors.append(f"Gate leaked challenge control {key}")
        check_leaks(elements, nodes, errors, phase)
        return errors

    if phase == "summary":
        for key in ("training-header", "training-summary", "training-exit"):
            if key not in elements:
                errors.append(f"Summary is missing {key}")
        if "chessboard" in elements or squares:
            errors.append("Summary must not render a challenge board")
        if not any("Resultado do treino" in text for text in texts):
            errors.append("Summary is missing its heading")
        if not any(text.startswith(("Brancas:", "Pretas:")) for text in texts):
            errors.append("Summary must show per-side counts")
        if not any(text == "Resolvidos" for text in texts):
            errors.append("Summary must show the solved tally")
        check_control("training-exit", elements, nodes, errors, height)
        opened = [key for key in elements if key.startswith("training-open-")]
        if not opened:
            errors.append("Summary must let every challenge open in review")
        for key in opened:
            check_control(key, elements, nodes, errors, height)
        for key in set(elements) | set(nodes):
            if key.startswith("training-") and key not in {
                "training-header", "training-summary", "training-exit",
                "training-controls", "training-restart", "training-header-status", *opened,
            } and not key.startswith(("training-summary-row-", "training-summary-tally-")):
                errors.append(f"Summary leaked challenge control {key}")
        check_leaks(elements, nodes, errors, phase)
        return errors

    if phase not in PHASE_CONTROLS:
        return [f"Unknown phase {phase!r}"]
    case = phase
    phase = phase.split("-")[0]

    # All active challenge phases reuse the board and expose the challenge panel.
    for key in ("training-header", "training-board", "training-panel", "chessboard", "training-side-filter"):
        # The board key may still be the fading review board for a few frames
        # while the challenge board takes over; either has the same geometry.
        if key not in elements:
            errors.append(f"Training phase is missing {key}")
    if len(squares) != 64:
        errors.append(f"Expected 64 board squares, got {len(squares)}")

    board = elements.get("chessboard", {}).get("rect")
    if not board:
        errors.append("Missing chessboard geometry")
    else:
        if board[2] != board[3] or board[2] % 8:
            errors.append(f"Invalid board geometry: {board}")
        if "training-workspace" in visible:
            panel = visible.get("training-panel", {}).get("rect")
            if not panel:
                errors.append("Missing training panel geometry")
            elif panel[0] < board[0] + board[2] - 0.5:
                errors.append("Training panel overlaps the board")
            if panel and (panel[1] < -0.5 or panel[1] + panel[3] > height + 0.5):
                errors.append(f"Training panel exceeds viewport: {panel}")
        elif "training-scroll" in visible:
            panel = visible.get("training-panel", {}).get("rect")
            if panel and panel[0] + panel[2] > width + 0.5:
                errors.append("Stacked training panel exceeds viewport width")
        else:
            errors.append("Missing training-workspace or training-scroll layout")

    side = nodes.get("training-side-filter")
    if not side:
        errors.append("Missing accessible training-side-filter")
    elif not str(side.get("name", "")).strip():
        errors.append("training-side-filter has no accessible name")

    check_leaks(elements, nodes, errors, phase)

    expected_key = PHASE_KEYS[phase]
    if expected_key not in visible:
        errors.append(f"Phase {phase} is missing {expected_key}")
    if not any(PHASE_TEXT[phase] in text for text in texts):
        errors.append(f"Phase {phase} is missing text {PHASE_TEXT[phase]!r}")
    for other, key in PHASE_KEYS.items():
        if other != phase and (key in visible or key in nodes):
            errors.append(f"Phase {phase} leaked {key}")

    required, forbidden = PHASE_CONTROLS[case]
    required = ["training-exit", *required]
    if phase == "revealed" and "training-pv-controls" not in visible:
        errors.append("Reveal is missing the continuation controls")

    for key in required:
        check_control(key, visible, nodes, errors, height)
    for key in set(forbidden):
        if key in visible or key in nodes:
            errors.append(f"Phase {phase} must not expose {key}")

    reveal_texts = [t for t in texts if t.startswith("Melhor lance:") or t.startswith("Linha:")]
    if phase == "revealed":
        check_reveal(texts, errors)
    elif reveal_texts:
        errors.append(f"Phase {phase} leaked the revealed solution: {reveal_texts}")
    return errors


def check_compact_verdict(tree, phase):
    """The answer reads without a scroll: whole, between board and controls."""
    keyed = keyed_elements(tree)
    verdict, controls, board = (
        keyed.get(key, {}).get("rect")
        for key in (PHASE_KEYS[phase.split("-")[0]], "training-controls", "chessboard"))
    if not verdict or not controls or not board:
        return ["Missing compact verdict, controls or board"]
    if verdict[1] < board[1] + board[3] or verdict[1] + verdict[3] > controls[1]:
        return [f"Compact verdict is covered: {verdict}, controls {controls}"]
    return []


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--quick", action="store_true", help="Only wide static scenes and interaction checkpoints")
    args = parser.parse_args()
    REPORT.mkdir(parents=True, exist_ok=True)
    cases = {name: phase for name, phase in CASES.items()
             if not args.quick or "720x560" not in name}
    results = []
    trees = {}
    for case, phase in cases.items():
        tree_path = ARTIFACTS / f"{case}.json"
        png_path = ARTIFACTS / f"{case}.png"
        errors = []
        if not tree_path.is_file():
            errors.append(f"Missing tree: {tree_path.name}")
        else:
            try:
                tree = json.loads(tree_path.read_text())
            except (OSError, ValueError) as error:
                errors.append(f"Unreadable tree {tree_path.name}: {error}")
            else:
                trees[case] = tree
                errors.extend(check_tree(tree, phase))
                if case.endswith("-720x560") and phase in PHASE_CONTROLS:
                    status = next((e for e in tree["elements"] if e.get("key") == "training-header-status"), {})
                    if not status.get("text") or status["rect"][1] + status["rect"][3] > 80:
                        errors.append("Missing compact training status in the visible header")
                    errors.extend(check_compact_verdict(tree, phase))
        if not png_path.is_file():
            errors.append(f"Missing screenshot: {png_path.name}")
        result = {"case": case, "phase": phase, "errors": errors,
                  "tree": tree_path.name, "png": png_path.name}
        results.append(result)
        prefix = REPORT / case
        prefix.with_suffix(".result.json").write_text(json.dumps(result, indent=2) + "\n")
        print(f"{'FAIL' if errors else 'PASS'} {case}", flush=True)

    motion_errors = []
    check_motion(trees, motion_errors)
    for error in motion_errors:
        print(f"MOTION FAIL {error}", flush=True)

    failed = sum(bool(r["errors"]) for r in results) + len(motion_errors)
    (REPORT / "report.json").write_text(
        json.dumps({"cases": len(results), "failed": failed, "results": results}, indent=2) + "\n"
    )
    lines = ["# Headless training verification", "",
             f"Cases: {len(results)}; failures: {failed}", "",
             "| Case | Phase | Status | Errors |", "| --- | --- | --- | --- |"]
    for r in results:
        lines.append(f"| [{r['case']}](../{r['png']}) | {r['phase']} | {'FAIL' if r['errors'] else 'PASS'} | {len(r['errors'])} |")
    lines += ["", "## Failures", ""]
    for r in results:
        for error in r["errors"]:
            lines.append(f"- {r['case']} ({r['phase']}): {error}")
    for error in motion_errors:
        lines.append(f"- motion: {error}")
    (REPORT / "report.md").write_text("\n".join(lines) + "\n")
    print(f"Report: {REPORT / 'report.md'}")
    return int(failed > 0)


if __name__ == "__main__":
    raise SystemExit(main())
