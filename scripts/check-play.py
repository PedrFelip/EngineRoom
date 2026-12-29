"""Verify play setup sizing, shared board layout, and the game session dock."""
import json
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from itertools import product
from pathlib import Path

root = Path(__file__).resolve().parent.parent
artifacts = root / "artifacts"
binary = root / "target" / "debug" / "engineroom-rune"
scenes = ("play", "play-game", "play-many", "play-grouped", "play-drag", "play-assisted", "play-special", "play-draw-preview", "play-draw-game")
sizes = ("720x560", "900x700", "1440x1080")
# Regenerate the captures so stale artifacts cannot make these assertions pass.
def capture(scene, size):
    name = f"{scene}-{size}"
    return name, subprocess.run(
        [str(binary), "--scene", scene, "--size", size,
         "--snap", str(artifacts / f"{name}.png"),
         "--tree", str(artifacts / f"{name}.json"), "--scale", "1"],
        check=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True,
    )


with ThreadPoolExecutor(max(1, (os.cpu_count() or 2) // 2)) as pool:
    for name, run in pool.map(lambda case: capture(*case), product(scenes, sizes)):
        sys.stderr.write(run.stderr)
        # Debug builds report unkeyed sibling shifts on stderr only.
        assert "unkeyed sibling shift" not in run.stderr, (name, "unkeyed sibling shift")
for scene in scenes:
    for size in sizes:
        name = f"{scene}-{size}"
        tree = json.loads((artifacts / f"{name}.json").read_text())
        assert not tree["warnings"], (name, tree["warnings"])
        keyed = {node["key"]: node for node in tree["elements"] if node.get("key")}
        width, height = tree["viewport"]
        if scene in ("play", "play-special", "play-draw-preview"):
            if "play-setup-card" in keyed:
                assert keyed["play-setup-card"]["rect"][2] <= 860.5, name
            keys = ("play-setup-card", "play-color", "play-start")
            if scene == "play-special":
                keys = ("play-special-card", "play-draw-preview", "play-normal-back")
                assert "play-start" not in keyed and "play-rating-label" not in keyed, name
            elif scene == "play-draw-preview":
                keys = ("play-setup-card", "play-color", "play-special-back")
                assert "play-start" in keyed, (name, "mode must start matches")
                assert "play-rating-label" not in keyed, (name, "draw mode must not offer Elo control")
        else:
            assert sum(key.startswith("square-") for key in keyed) == 64, name
            expected_sessions = {"play-many": 15, "play-grouped": 3, "play-drag": 2}.get(scene, 1)
            assert sum(key.startswith("play-session-") for key in keyed) == expected_sessions, name
            assert "board-workspace" in keyed and "move-navigation" in keyed, name
            assert ("evaluation-meter" in keyed) == (scene == "play-assisted"), name
            if scene == "play-assisted" and size == "1440x1080":
                assert "play-move-feedback" in keyed, name
                x, y, w, h = keyed["play-feedback-preliminary"]["rect"]
                assert 0 <= x and x + w <= width + 0.5, (name, "preliminary horizontal bounds")
                assert 0 <= y and y + h <= height + 0.5, (name, "preliminary vertical bounds")
            keys = ("chessboard", "play-add", "play-resign")
            if size == "1440x1080":
                assert "review-inspector" in keyed, name
                assert all(f"move-{ply}" in keyed for ply in range(1, 9)), name
                board_x, _, board_width, _ = keyed["chessboard"]["rect"]
                assert keyed["review-inspector"]["rect"][0] >= board_x + board_width, name
        for key in keys:
            x, y, w, h = keyed[key]["rect"]
            assert 0 <= x and x + w <= width + 0.5, (name, key, "horizontal bounds")
            assert 0 <= y and y + h <= height + 0.5, (name, key, "vertical bounds")
        print(f"{name}: setup, board, move list and session bounds OK")


def walk(node):
    yield node
    for child in node.get("children", []):
        yield from walk(child)


for scene in ("play-grouped", "play-drag"):
    for size in sizes:
        name = f"{scene}-{size}"
        tree = json.loads((artifacts / f"{name}.json").read_text())
        assert not tree["warnings"], (name, tree["warnings"])
        nodes = list(walk(tree["accessibility"]))
        keyed = {n["key"]: n for n in nodes if n.get("key")}
        rows = [n for n in nodes if (n.get("key") or "").startswith("play-session-")]
        assert len(rows) == (3 if scene == "play-grouped" else 2), name
        assert all("context-menu" in n.get("actions", []) for n in rows), name
        assert all("Pasta:" in n.get("name", "") for n in rows), name
        for key in ("session-folder-fixture-blue", "session-folder-fixture-amber", "session-unfiled"):
            assert key in keyed, (name, key)
        if scene == "play-grouped":
            assert any("Pasta: Aberturas" in n.get("name", "") for n in rows), name
            assert any("Pasta: Torneios" in n.get("name", "") for n in rows), name
        else:
            assert any(e.get("key") == "session-drag-preview" for e in tree["elements"]), name
            assert any(
                n.get("name") == "Solte aqui para deixar fora de pastas" for n in nodes
            ), name
        print(f"{name}: game folders, menus and drag affordances OK")
