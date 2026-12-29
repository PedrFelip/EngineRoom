"""Verify the inline Luau annotation preview trees at both supported sizes."""
import json
from pathlib import Path

ARTIFACTS = Path(__file__).resolve().parent.parent / "artifacts"
SCENES = (
    "preview-coach",
    "preview-worksheet",
    "preview-loading",
    "preview-error",
    "preview-empty",
    "preview-exporting",
    "preview-export-error",
)
SIZES = ("720x560", "1440x1080")


def walk(node):
    yield node
    for child in node.get("children", []):
        yield from walk(child)


for scene in SCENES:
    for size in SIZES:
        tree = json.loads((ARTIFACTS / f"{scene}-{size}.json").read_text())
        assert not tree["warnings"], (scene, size, tree["warnings"])
        keyed = {e["key"]: e for e in tree["elements"] if "key" in e}
        accessible = {
            n.get("key"): n for n in walk(tree["accessibility"]) if n.get("key")
        }
        # The preview owns the whole screen; neither the interactive review
        # board nor the normal inspector/eval/move-list stays mounted.
        for key in ("preview-board", "preview-panel", "preview-export", "preview-exit"):
            assert key in keyed, (scene, size, "missing", key)
        for key in ("chessboard", "review-inspector", "move-list", "candidate-arrow-0"):
            assert key not in keyed, (scene, size, "leaked", key)
        for key in ("square-e2", "move-11"):
            assert key not in accessible, (scene, size, "accessible leak", key)

        if size == "720x560":
            for key in ("preview-export", "preview-previous", "preview-next"):
                if key in keyed:
                    _, y, _, height = keyed[key]["rect"]
                    assert 0 <= y <= 560 - height, (scene, key, y, height)
        if scene == "preview-coach":
            assert not keyed["preview-previous"]["focusable"]
            assert not keyed["preview-next"]["focusable"]
            assert "preview-nag" in keyed, (scene, size)
            assert "preview-variation" in keyed, (scene, size)
        if scene == "preview-worksheet":
            assert "preview-question" in keyed, (scene, size)
            for key in ("preview-annotation", "preview-nag", "preview-variation"):
                assert key not in keyed, (scene, size, "worksheet disclosed", key)
        if scene == "preview-error":
            assert "preview-error" in keyed, (scene, size)
        if scene == "preview-empty":
            assert "preview-empty" in keyed, (scene, size)
        if scene == "preview-loading":
            assert not keyed["preview-export"]["focusable"]
            assert "preview-error" not in keyed, (scene, size)
            # Ply 0 must still render the real initial/FEN setup position.
            assert "posição inicial da partida" in keyed["preview-chessboard"]["label"], (
                scene, size, keyed["preview-chessboard"]["label"]
            )

        if scene == "preview-exporting":
            status = keyed.get("preview-export-status")
            assert status is not None, (scene, size, "missing export status")
            assert "Exportando" in status.get("text", status["label"]), (scene, size, status)
            # Repeating the export while busy is blocked: no focus handler.
            assert not keyed["preview-export"]["focusable"], (
                scene, size, "busy export button is still focusable"
            )

        if scene == "preview-export-error":
            status = keyed.get("preview-export-status")
            assert status is not None, (scene, size, "missing export error")
            assert "Não foi possível salvar" in status.get("text", status["label"]), (
                scene, size, status
            )
            assert keyed["preview-export"]["focusable"], (
                scene, size, "export button must recover after an error"
            )

print("preview headless trees OK")
