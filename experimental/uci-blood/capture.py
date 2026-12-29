"""Capture Stockfish search responses only, one search per file."""
from pathlib import Path
import subprocess
import sys

root = Path(__file__).resolve().parent
engine = sys.argv[1] if len(sys.argv) > 1 else root.parents[1] / "binaries/stockfish-x86_64-unknown-linux-gnu"
cases = [
    ("start", "startpos", 1, 14),
    ("multi", "startpos moves e2e4 c7c5 g1f3 d7d6", 4, 12),
    ("mate", "fen 7k/5Q2/6K1/8/8/8/8/8 w - - 0 1", 1, 5),
    ("terminal", "fen 7k/6Q1/6K1/8/8/8/8/8 b - - 0 1", 1, 5),
]
for name, position, count, depth in cases:
    with subprocess.Popen([engine], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as p:
        print(p.stdout.readline().strip())
        print("uci", file=p.stdin, flush=True)
        for line in p.stdout:
            if line.strip() == "uciok":
                break
        print(f"setoption name MultiPV value {count}\nsetoption name UCI_ShowWDL value true\nisready", file=p.stdin, flush=True)
        for line in p.stdout:
            if line.strip() == "readyok":
                break
        print(f"position {position}\ngo depth {depth}", file=p.stdin, flush=True)
        rows = []
        for line in p.stdout:
            if line.startswith(("info ", "bestmove ")):
                rows.append(line)
            if line.startswith("bestmove "):
                break
        print("quit", file=p.stdin, flush=True)
        if p.wait(timeout=10) or not rows or not rows[-1].startswith("bestmove "):
            raise RuntimeError(name)
        (root / "fixtures" / f"{name}.uci").write_text("".join(rows))
