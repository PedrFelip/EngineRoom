#!/usr/bin/env python3
"""Build native Rune installers; run from any directory with Python 3.11+."""
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile
import tomllib
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1]


def run(*args, cwd=ROOT, env=None):
    subprocess.run(args, cwd=cwd, env=env, check=True)


def prepare_apprun():
    # cargo-packager 0.11.8 caches this launcher as 0764; the AppDir copy can
    # become 0744 under umask 022. Appimagetool now requires 0755.
    cache_root = os.environ.get("XDG_CACHE_HOME")
    cache = Path(cache_root) if cache_root and Path(cache_root).is_absolute() else Path.home() / ".cache"
    launcher = cache / ".cargo-packager/AppImage/AppRun-x86_64"
    if not launcher.is_file():
        url = "https://github.com/tauri-apps/binary-releases/releases/download/apprun-old/AppRun-x86_64"
        with urlopen(url, timeout=30) as response:
            data = response.read(128 * 1024)
        digest = "f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f"
        if hashlib.sha256(data).hexdigest() != digest:
            raise SystemExit("Unexpected SHA-256 for the AppImage launcher")
        launcher.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(dir=launcher.parent, delete=False) as staged:
            staged.write(data)
            temporary = Path(staged.name)
        try:
            temporary.chmod(0o755)
            temporary.replace(launcher)
        finally:
            temporary.unlink(missing_ok=True)
    launcher.chmod(0o755)


def main():
    system = platform.system()
    if system not in ("Linux", "Windows"):
        raise SystemExit("Only native Linux AppImage and Windows NSIS builds are supported")
    config = json.loads((ROOT / "packaging" / f"{system.lower()}.json").read_text())
    config["version"] = tomllib.loads(
        (ROOT / "Cargo.toml").read_text()
    )["package"]["version"]
    run("node", "scripts/fetch-stockfish.mjs", cwd=ROOT)
    run("cargo", "build", "--release", "--locked", "-p", "engineroom-rune")
    output = ROOT / "target/packages"
    output.mkdir(parents=True, exist_ok=True)
    # Refuse stale artifacts after a failed build or verification.
    for pattern in ("*.AppImage", "*.exe"):
        for old in output.glob(pattern):
            old.unlink()
    # cargo-packager resolves paths relative to the generated config directory.
    for key in ("licenseFile", "binariesDir", "outDir"):
        config[key] = str((ROOT / config[key]).resolve())
    for key in ("externalBinaries", "resources", "icons"):
        config[key] = [str((ROOT / path).resolve()) for path in config[key]]
    if system == "Windows":
        config["nsis"]["installerIcon"] = str(
            (ROOT / config["nsis"]["installerIcon"]).resolve()
        )
    generated = ROOT / "target/packager.json"
    generated.write_text(json.dumps(config, indent=2))
    env = os.environ.copy()
    env.pop("APPIMAGE_EXTRACT_AND_RUN", None)
    env.setdefault("NO_STRIP", "1")
    if system == "Linux":
        prepare_apprun()
    run("cargo", "packager", "--release", "--config", str(generated), env=env)
    if system == "Linux":
        images = list(output.glob("*.AppImage"))
        if not images:
            raise SystemExit("cargo-packager produced no AppImage")
        try:
            run("python3", "scripts/verify_appimage.py", "--smoke", *map(str, images))
        except BaseException:
            for image in images:
                image.unlink()
            raise
    else:
        installers = list(output.glob("*.exe"))
        if not installers:
            raise SystemExit("cargo-packager produced no NSIS installer")
        try:
            run("python", "scripts/verify_nsis.py", *map(str, installers))
        except BaseException:
            for installer in installers:
                installer.unlink()
            raise


if __name__ == "__main__":
    main()
