"""Check the puzzle hub, its modes and its keyboard shortcuts."""
import json
from pathlib import Path

ARTIFACTS = Path(__file__).resolve().parent.parent / "artifacts"


def load(name):
    tree = json.loads((ARTIFACTS / f"{name}.json").read_text())
    assert not tree["warnings"], (name, tree["warnings"])
    keys = {e["key"] for e in tree["elements"] if "key" in e}
    texts = {e["text"] for e in tree["elements"] if e.get("text")}
    return keys, texts


for name in ("puzzles-home", "puzzles-home-light", "puzzles-home-new"):
    keys, texts = load(name)
    assert {"puzzle-adaptive", "puzzle-daily", "puzzle-goal-trigger", "puzzle-records"} <= keys, name
    assert "chessboard" not in keys, name
    new = name == "puzzles-home-new"
    assert ("Nível 1" if new else "Nível 8") in texts, name
    assert ("0 de 10 acertos hoje" if new else "7 de 10 acertos hoje") in texts, name
    assert {"puzzle-curve", "puzzle-week", "puzzle-topics", "topic-fork"} <= keys, name
    assert ("rating-plot" in keys) != new, name
    assert ("Resolver puzzle" if new else "Rever puzzle") in texts, name

keys, texts = load("puzzles-home-records")
assert "puzzle-records-list" in keys and "Tentativas com rating" in texts
# Without data no number is made up.
keys, texts = load("puzzles-home-empty")
assert "—" in texts and not {"1500", "puzzle-goal-trigger", "week-0"} & (keys | texts)

keys, texts = load("puzzles-progress")
assert {"chessboard", "puzzle-auto", "puzzle-home"} <= keys
assert {"Treino adaptativo", "Nível 8", "Meta de hoje"} <= texts

keys, texts = load("puzzles-daily")
assert "chessboard" in keys and "puzzle-auto" not in keys
assert "Puzzle diário" in texts

keys, _ = load("puzzles-library")
assert {"puzzle-home", "puzzle-update", "puzzle-import"} <= keys

keys, texts = load("puzzles-history")
assert "attempt-4" in keys and "older" not in keys
assert "−13" in texts
keys, texts = load("puzzles-history-empty")
assert "history-start" in keys and "Nenhuma tentativa ainda" in texts
keys, texts = load("puzzles-celebration")
assert "puzzle-notice" in keys
assert "Nível 9 alcançado! · Meta diária concluída!" in texts
assert "Concluída · 10 acertos" in texts

# "2" opens the daily puzzle, "H" asks for a hint and "S" shows the solution.
keys, texts = load("puzzle-keys")
assert {"puzzle-next", "puzzle-replay"} <= keys
assert {"Puzzle diário", "Puzzle concluído"} <= texts
assert any(t.startswith("Solução · ") for t in texts)
print("puzzles: hub, modes and shortcuts OK")
