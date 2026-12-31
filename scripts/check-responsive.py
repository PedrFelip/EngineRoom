"""Check width constraints, board reflow and reachable controls in compact windows."""
import json
from pathlib import Path

ARTIFACTS = Path(__file__).resolve().parent.parent / "artifacts"
paths = [ARTIFACTS / f"{scene}-{size}.json"
         for size in ("720x560", "900x700", "1024x768", "1440x1080")
         for scene in ("start", "start-review", "start-empty", "start-puzzles-failed", "review-export-custom", "home", "review", "puzzles", "puzzles-home", "settings", "settings-analysis", "manual")]
paths += [ARTIFACTS / f"{name}.json" for name in (
    "home-chesscom-results-720x560", "history-list-720x560", "palette-results-720x560", "settings-light-720x560", "review-narrow-scrolled", "settings-narrow-scrolled",
    "review-collapsed-720x560", "settings-sidebar-wide-720x560")]

def descendants(node):
    yield node
    for child in node.get("children", []):
        yield from descendants(child)

for path in paths:
    tree = json.loads(path.read_text())
    width, height = tree["viewport"]
    elements = tree["elements"]
    keyed = {e["key"]: e for e in elements if "key" in e}
    texts = {e.get("text") for e in elements}
    assert not tree["warnings"], (path.name, tree["warnings"])
    scroll_keys = {"review-scroll", "review-panel-scroll", "board-scroll", "review-settings-scroll", "move-list", "scroll"}
    scroll_keys.update(key for key in keyed if key.startswith("settings-scroll-"))
    if "page-content" in keyed:
        scroll_keys.add("page-body")
    scroll_paths = [e["path"] + "/" for e in elements if e.get("key") in scroll_keys]
    for element in elements:
        if element["opacity"] <= 0.01:
            continue
        x, y, w, h = element["rect"]
        assert x >= -0.5 and x + w <= width + 0.5, (path.name, "horizontal overflow", element["path"], element["rect"])
        scrolls = any(element["path"].startswith(prefix) for prefix in scroll_paths)
        assert scrolls or (y >= -0.5 and y + h <= height + 0.5), (path.name, "unscrollable vertical overflow", element["path"], element["rect"])
    if path.stem.startswith("start-"):
        main = "start-new-game" if path.stem.startswith("start-empty") else "start-continue"
        x, y, w, h = keyed[main]["rect"]
        assert w > 0 and y + h <= height, (path.name, "main action visible without scrolling")
    # The dialog covers the board, whose geometry the review scene checks.
    if path.stem.startswith("review-export-custom"):
        x, y, w, h = keyed["export-run"]["rect"]
        assert y >= 0 and y + h <= height, (path.name, "export reachable without scrolling")
    elif path.stem.startswith("puzzles-home-"):
        assert "chessboard" not in keyed
        for key in ("puzzle-adaptive", "puzzle-daily", "puzzle-goal-trigger", "puzzle-library", "puzzle-history", "puzzle-records"):
            assert key in keyed, (path.name, key)
        x, y, w, h = keyed["puzzle-adaptive"]["rect"]
        assert y + h <= height, (path.name, "adaptive training visible without scrolling")
    elif path.stem.startswith("puzzles-"):
        x, y, w, h = keyed["chessboard"]["rect"]
        assert w == h and w % 8 == 0 and y + h <= height, path.name
        assert "evaluation-meter" not in keyed
        assert "puzzle-reveal" in keyed and "puzzle-home" in keyed
        _, top, _, warning_h = keyed["puzzle-warning"]["rect"]
        assert 0 <= top and top + warning_h <= height, (path.name, "hint penalty visible")
        if "compact-hint" in keyed:
            assert top + warning_h <= y, (path.name, "hint penalty above board")
    elif "chessboard" in keyed:
        board = keyed["chessboard"]["rect"]
        meter = keyed["evaluation-meter"]["rect"]
        score = keyed["evaluation-score"]["rect"]
        assert 24 <= meter[2] <= 32 and meter[2] < board[2] / 8, (path.name, "meter width", meter, board)
        assert abs(meter[1] - board[1]) < 0.5 and abs(meter[3] - board[3]) < 0.5, (path.name, "meter alignment", meter, board)
        assert abs(board[0] - meter[0] - meter[2] - 8) < 0.5, (path.name, "meter gap", meter, board)
        assert score[0] >= meter[0] and score[0] + score[2] <= meter[0] + meter[2], (path.name, "score inside the meter", score, meter)
        assert score[1] >= meter[1] and score[1] + score[3] <= meter[1] + meter[3], (path.name, "score inside the meter", score, meter)
        body = keyed["page-body"]["rect"]
        inspector = keyed.get("review-inspector", {}).get("rect")
        assert board[2] == board[3] and board[2] % 8 == 0
        assert board[0] >= body[0] and board[0] + board[2] <= body[0] + body[2] + 0.5
        if "review-sidebar-pane" not in keyed:
            assert "review-scroll" in keyed
            assert inspector is None
            assert "compact-review-tabs" in keyed or "focus-board" in keyed
        else:
            assert "review-scroll" not in keyed
            assert inspector[0] >= board[0] + board[2]
            assert inspector[1] < 24, (path.name, "right sidebar uses shell height")
        for key in ("first", "previous", "next", "last", "flip"):
            assert keyed[key]["rect"][3] >= 32, (path.name, key, "target too short")
    if path.stem == "review-narrow-scrolled":
        assert "16 / 16" in texts, "last move remains clickable after nested scrolling"
        x, y, w, h = keyed["move-16"]["rect"]
        assert y >= 0 and y + h <= height, "selected move is on screen"
    if path.stem == "settings-narrow-scrolled":
        switch = next(n for n in descendants(tree["accessibility"]) if n.get("key") == "reduce-motion")
        assert "checked" in switch["states"], "bottom preference remains clickable"
        assert 0 <= switch["bounds"][1] <= height - switch["bounds"][3]
    if path.stem == "review-collapsed-720x560":
        assert keyed["page-body"]["rect"][0] < 100, "sidebar collapsed via keyboard"
    if path.stem == "settings-sidebar-wide-720x560":
        assert keyed["page-body"]["rect"][0] >= 280, "sidebar resized via dragging"
        assert "settings-dialog" in keyed, "settings opens over resized sidebar"
    print(f"{path.stem}: responsive bounds, reflow and controls OK")

# The match page keeps its own keyed root under the shell's `page-body`, at
# every size, so switching pages never reuses its unkeyed children.
for size in ("720x560", "900x700", "1024x768", "1440x1080"):
    tree = json.loads((ARTIFACTS / f"play-game-{size}.json").read_text())
    assert not tree["warnings"], (size, tree["warnings"])
    width, _ = tree["viewport"]
    keyed = {e["key"]: e for e in tree["elements"] if "key" in e}
    assert "play-page" in keyed and "page-body" in keyed, (size, "play-page keyed under page-body")
    page, body = keyed["play-page"], keyed["page-body"]
    assert page["path"].startswith(body["path"] + "/"), (size, page["path"], body["path"])
    x, _, w, _ = page["rect"]
    assert x >= -0.5 and x + w <= width + 0.5, (size, "play-page horizontal overflow", page["rect"])
