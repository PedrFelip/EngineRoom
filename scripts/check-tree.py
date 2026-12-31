"""Verify exported layouts and observable import/review/settings interactions."""
import json
from pathlib import Path

ARTIFACTS = Path(__file__).resolve().parent.parent / "artifacts"
SCENES = (
    "start", "start-light", "start-review", "start-empty", "start-goal", "start-puzzles-failed",
    "home", "configure", "manual", "review", "opening", "summary", "history", "history-list",
    "settings", "settings-light", "settings-analysis", "settings-storage",
    "palette", "palette-results", "palette-loading", "palette-none", "palette-error", "palette-run",
    "interaction", "settings-interaction", "import", "compact", "page-navigation",
)
# Every page root is keyed; the navigation script ends on the play setup.
PAGES = (
    "start-page", "import-page", "configure-page", "review-page", "history-page",
    "settings-page", "play-setup-page", "special-modes-page",
)
def walk(node):
    yield node
    for child in node.get("children", []):
        yield from walk(child)

BOARD_SCENES = {"review", "opening", "summary", "interaction", "import", "compact"}
for scene in SCENES:
    tree = json.loads((ARTIFACTS / f"{scene}.json").read_text())
    width, height = tree["viewport"]
    elements = tree["elements"]
    keyed = {e["key"]: e for e in elements if "key" in e}
    texts = {e.get("text") for e in elements}
    assert not tree["warnings"], (scene, tree["warnings"])
    for element in elements:
        if element["opacity"] <= 0.01:
            continue
        x, y, w, h = element["rect"]
        assert x >= -0.5 and x + w <= width + 0.5, (scene, element["path"], "horizontal overflow", element["rect"])
        scroll_keys = {"review-scroll", "review-panel-scroll", "board-scroll", "review-settings-scroll", "move-list", "scroll"}
        scroll_keys.update(key for key in keyed if key.startswith("settings-scroll-"))
        if "page-content" in keyed:
            scroll_keys.add("page-body")
        scroll_paths = [e["path"] + "/" for e in elements if e.get("key") in scroll_keys]
        scrolls = any(element["path"].startswith(path) for path in scroll_paths)
        assert scrolls or (y >= -0.5 and y + h <= height + 0.5), (
            scene, element["path"], "vertical overflow without a scroll viewport", element["rect"]
        )
    if scene in BOARD_SCENES:
        assert sum(key.startswith("square-") for key in keyed) == 64
        accessible = {n.get("key"): n for n in walk(tree["accessibility"]) if n.get("key")}
        for key in ("first", "previous", "next", "last", "flip"):
            node = accessible[key]
            disabled = "disabled" in node.get("states", [])
            assert keyed[key]["role"] == "button" and node.get("name"), (scene, key)
            if disabled:
                assert key != "flip" and not keyed[key]["focusable"] and "click" not in node.get("actions", []), (scene, key)
            else:
                assert keyed[key]["focusable"] and {"click", "focus"}.issubset(node.get("actions", [])), (scene, key)
            assert all(size > 0 for size in keyed[key]["rect"][2:]), (scene, key)
    elif scene == "palette-run":
        assert "chessboard" in keyed and "settings-dialog" in keyed
        assert not any(n.get("key") == "chessboard" for n in walk(tree["accessibility"]))
    else:
        assert "chessboard" not in keyed, scene
    if scene == "home":
        assert all(key in keyed for key in ("pgn-editor", "profile-fast", "start-review"))
    if scene.startswith("start"):
        assert "start-page" in keyed and "pgn-editor" in keyed, scene
        resumes = scene != "start-empty"
        assert ("start-continue" in keyed) == resumes, scene
        assert ("start-new-game" in keyed) != resumes, scene
        assert ("start-puzzles-failed" in keyed) == (scene == "start-puzzles-failed"), scene
        assert ("start-progress" in keyed) == (scene == "start-review"), scene
    if scene.startswith("palette"):
        names = {n.get("name") for n in walk(tree["accessibility"])}
        if scene == "palette-run":
            assert "palette-input" not in keyed and "settings-page" in keyed, "Enter ran the entry"
        else:
            assert "palette-input" in keyed, scene
            assert ("palette-empty" in keyed) == (scene == "palette-none"), scene
            assert ("palette-error" in keyed) == (scene == "palette-error"), scene
            assert ("palette-loading" in keyed) == (scene == "palette-loading"), scene
        if scene == "palette-results":
            assert {"Sessões", "Revisões salvas", "Ações"} <= names, scene
            chosen = [n for n in walk(tree["accessibility"]) if "checked" in n.get("states", [])]
            assert not any("Chess.com" in n.get("name", "") for n in chosen), "the network is never preselected"
    if scene == "manual":
        assert keyed["depth"]["role"] == "slider"
    if scene == "history":
        assert "open-demo" not in keyed
    if scene.startswith("settings"):
        assert {"settings-dialog", "settings-tabs", "settings-close"} <= keyed.keys()
    if scene in {"settings", "settings-light"}:
        assert keyed["sound"]["role"] == "switch"
        assert keyed["volume"]["role"] == "slider"
    if scene == "settings-analysis":
        assert keyed["lines-trigger"]["role"] == "combobox"
        assert keyed["threads"]["role"] == "slider"
    if scene == "settings-interaction":
        assert "5" in texts, "script chose five candidate lines"
        assert "lines-content" not in keyed, "selection closes the popup"
        assert keyed["live-engine"]["role"] == "switch"
    if scene == "interaction":
        assert "review-summary" in keyed and "move-list" not in keyed
        assert keyed["square-a1"]["rect"][0] > keyed["square-h1"]["rect"][0], "board flipped"
        assert "16 / 16" in texts, "last move selected"
    if scene == "import":
        assert "04 / 4" in texts, "typed PGN imported and End reached its final position"
        assert "move-5" not in keyed, "uses the typed game, not the bundled demo"
    if scene == "page-navigation":
        shown = [page for page in PAGES if page in keyed]
        assert shown == ["play-setup-page"], ("navigation ends on play setup", shown)
    print(f"{scene}: {len(elements)} elements, bounds and interactions OK")

resumed = json.loads((ARTIFACTS / "start-resumed.json").read_text())
assert not resumed["warnings"], resumed["warnings"]
keys = {e.get("key") for e in resumed["elements"]}
assert "start-page" not in keys and "square-e4" in keys, "one press resumes the match"
print("start-resumed: one press resumes the match")
