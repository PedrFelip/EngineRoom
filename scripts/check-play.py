"""Verify play setup sizing, shared board layout, and the game session dock."""
import json
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parent.parent
artifacts = root / "artifacts"
binary = root / "target" / "debug" / "engineroom-rune"
scenes = ("play", "play-game", "play-many", "play-assisted", "play-special", "play-draw-preview", "play-draw-game")
sizes = ("720x560", "900x700", "1440x1080")
# Regenerate the captures so stale artifacts cannot make these assertions pass.
for scene in scenes:
    for size in sizes:
        name = f"{scene}-{size}"
        subprocess.run(
            [str(binary), "--scene", scene, "--size", size,
             "--snap", str(artifacts / f"{name}.png"),
             "--tree", str(artifacts / f"{name}.json"), "--scale", "1"],
            check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
for scene in scenes:
    for size in sizes:
        name = f"{scene}-{size}"
        tree = json.loads((artifacts / f"{name}.json").read_text())
        assert not tree["warnings"], (name, tree["warnings"])
        keyed = {node["key"]: node for node in tree["elements"] if node.get("key")}
        width, height = tree["viewport"]
        if scene in ("play", "play-special", "play-draw-preview"):
            if "play-setup-card" in keyed:
                assert keyed["play-setup-card"]["rect"][2] <= 520.5, name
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
            assert sum(key.startswith("play-session-") for key in keyed) == (15 if scene == "play-many" else 1), name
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
