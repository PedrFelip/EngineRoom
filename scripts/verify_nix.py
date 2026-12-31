"""Smoke-test the installed Nix package, never the build-tree binary."""
import argparse
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time


ROOT = Path(__file__).resolve().parents[1]
FIRST_FRAME = "ENGINE_ROOM_FIRST_FRAME"
GRAPHICS_ERRORS = ("EGL_BAD", "panicked at", "NoAdapterFound", "VK_ERROR")


def verify(result):
    result = result.resolve(strict=True)
    app = result / "bin" / "engineroom"
    stockfish = result / "libexec" / "engineroom" / "stockfish"
    version = json.loads((ROOT / "nix/release.json").read_text())["version"]
    for path in (app, stockfish):
        if not path.is_file() or not os.access(path, os.X_OK):
            raise RuntimeError(f"Missing executable in Nix package: {path}")

    with tempfile.TemporaryDirectory(prefix="engineroom-nix-") as tmp:
        profile = Path(tmp)
        env = os.environ.copy()
        # Do not use the runner's profile, AppImage environment or host loader.
        for key in ("APPDIR", "APPIMAGE", "LD_PRELOAD", "LD_LIBRARY_PATH", "WAYLAND_DISPLAY"):
            env.pop(key, None)
        env["HOME"] = tmp
        for key in ("XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_RUNTIME_DIR"):
            directory = profile / key.lower()
            directory.mkdir(mode=0o700)
            env[key] = str(directory)
        env["ENGINE_ROOM_STARTUP_METRICS"] = "1"

        probe = [str(app), "--verify-update-version"]
        subprocess.run([*probe, version], env=env, check=True, timeout=30)
        wrong_version = subprocess.run([*probe, "0.0.0"], env=env, timeout=30)
        if wrong_version.returncode != 1:
            raise RuntimeError("Installed Nix executable accepted an incorrect version")
        motor = subprocess.run(
            [str(stockfish)], input="uci\nquit\n", capture_output=True,
            text=True, check=True, timeout=30, env=env,
        )
        if "id name Stockfish" not in motor.stdout or "uciok" not in motor.stdout.splitlines():
            raise RuntimeError(f"Stockfish UCI handshake failed:\n{motor.stdout}")

        # The desktop first-frame marker is only emitted after a real frame
        # is drawn. Liveness or a successful CLI probe alone is not sufficient.
        log_path = profile / "startup.log"
        with log_path.open("w") as log:
            process = subprocess.Popen(
                [str(app)], env=env, cwd=profile, stdout=log, stderr=log,
                start_new_session=True,
            )
            try:
                deadline = time.monotonic() + 60
                while time.monotonic() < deadline:
                    output = log_path.read_text(errors="replace")
                    if process.poll() is not None or any(error in output for error in GRAPHICS_ERRORS):
                        raise RuntimeError(f"Nix desktop failed to start:\n{output}")
                    if FIRST_FRAME in output.splitlines():
                        break
                    time.sleep(0.25)
                else:
                    raise RuntimeError(f"Nix desktop did not draw a frame:\n{output}")
            finally:
                try:
                    os.killpg(process.pid, signal.SIGTERM)
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    os.killpg(process.pid, signal.SIGKILL)
                    process.wait(timeout=5)
                except ProcessLookupError:
                    process.wait(timeout=5)

        # This uses the app's deterministic puzzle fixture, not an online
        # download or a claim that a user's progress has been persisted.
        screenshot, tree = profile / "puzzles.png", profile / "puzzles.json"
        subprocess.run(
            [str(app), "--scene", "puzzles", "--snap", str(screenshot), "--tree", str(tree)],
            cwd=profile, env=env, check=True, timeout=60,
        )
        if not screenshot.is_file() or not screenshot.read_bytes().startswith(b"\x89PNG\r\n\x1a\n"):
            raise RuntimeError("Installed Nix package did not render the puzzle fixture")
        if not json.loads(tree.read_text()):
            raise RuntimeError("Installed Nix package did not produce a puzzle tree")

    print(f"Verified Nix EngineRoom {version}: version, Stockfish UCI, desktop frame and puzzle fixture")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("result", type=Path)
    verify(parser.parse_args().result)
