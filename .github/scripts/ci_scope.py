"""Conservative benchmark classification and opt-in installer previews."""
import argparse
import copy
import re
import subprocess
import tomllib

SHA = re.compile(r"[0-9a-f]{40}\Z")
WORKSPACE = {
    "engineroom-rune", "engineroom-application", "engineroom-backend",
    "engineroom-metrics", "engineroom-sqlite", "engineroom-uci", "engineroom-ui",
}
MANIFESTS = {"Cargo.toml"} | {f"crates/{name}/Cargo.toml" for name in WORKSPACE - {"engineroom-rune"}}
SAFE_CI = {
    ".github/workflows/ci.yml", ".github/workflows/release.yml",
    ".github/workflows/rune-packaging.yml", ".github/workflows/rune-installers.yml",
    ".github/scripts/automation.cjs", ".github/scripts/automation.test.cjs",
    ".github/scripts/release-policy.cjs", ".github/scripts/release-policy.test.cjs",
    ".github/scripts/release_version.py", ".github/scripts/test_release_version.py",
    ".github/scripts/ci_scope.py", ".github/scripts/test_ci_scope.py",
    ".release-please-manifest.json", "release-please-config.json",
    "flake.nix", "flake.lock", "scripts/verify_nix.py",
    ".github/scripts/ci-reuse.cjs", ".github/scripts/ci-reuse.test.cjs",
    ".github/scripts/installers.cjs", ".github/scripts/product.cjs", ".github/scripts/product.test.cjs",
    "README.md", "CHANGELOG.md", "AGENTS.md",
}
INSTALLER_INPUTS = {
    "Cargo.toml", "Cargo.lock", "LICENSE", "RUNE-LICENSE.txt", "THIRD_PARTY_NOTICES.md",
    ".github/workflows/rune-packaging.yml", ".github/workflows/rune-installers.yml",
    "scripts/package.py", "scripts/verify_appimage.py", "scripts/verify_nsis.py",
    "scripts/fetch-stockfish.mjs", "scripts/fetch-stockfish.test.mjs",
    "scripts/test_verify_appimage.py", "rust-toolchain", "rust-toolchain.toml",
}


def git(*args):
    return subprocess.check_output(["git", *args], stderr=subprocess.PIPE)


def changed_paths(base, head):
    if not SHA.fullmatch(base) or not SHA.fullmatch(head):
        raise ValueError("expected full commit SHAs")
    raw = git("diff", "--no-renames", "--name-only", "-z", base, head, "--")
    return [path.decode() for path in raw.split(b"\0") if path]


def read_at(ref, path):
    return git("show", f"{ref}:{path}").decode()


def version_only(path, before, after):
    """Ignore only version fields of known local packages, never dependency pins."""
    left, right = tomllib.loads(before), tomllib.loads(after)
    def normalize(data):
        result = copy.deepcopy(data)
        if path == "Cargo.lock":
            for package in result["package"]:
                if package["name"] in WORKSPACE and "source" not in package:
                    package.pop("version", None)
        else:
            package = result["package"]
            if package["name"] not in WORKSPACE:
                raise ValueError("unknown package")
            package.pop("version", None)
        return result
    return normalize(left) == normalize(right)


def perf_job(source):
    # Compare the complete job rather than assuming every edit to checks.yml
    # is unrelated to measurement. Unknown layout is treated conservatively.
    match = re.search(r"(?ms)^  perf:\n.*?(?=^  [^ \n].*?:\s*$|\Z)", source)
    if not match:
        raise ValueError("performance job not found")
    return match.group()


def needs_perf(paths, read_before, read_after):
    for path in paths:
        if path in SAFE_CI or path.startswith("nix/") or (
            path.startswith("docs/") and path.endswith(".md")
        ):
            continue
        if path == ".github/workflows/checks.yml":
            if perf_job(read_before(path)) == perf_job(read_after(path)):
                continue
        elif path in MANIFESTS or path == "Cargo.lock":
            if version_only(path, read_before(path), read_after(path)):
                continue
        return True
    return False


def needs_installers(paths, read_before, read_after):
    for path in paths:
        if path in MANIFESTS or path == "Cargo.lock":
            if not version_only(path, read_before(path), read_after(path)):
                return True
            continue
        if path in INSTALLER_INPUTS or path.startswith(("packaging/", "assets/")):
            return True
        if path.startswith("crates/") and (path.endswith("/build.rs") or path.endswith("/Cargo.toml")):
            return True
    return False


def needs_nix(paths):
    # The derivation consumes a published AppImage, not workspace sources.
    return not paths or any(
        path.startswith(("nix/", ".github/workflows/", ".github/scripts/"))
        or path in {"flake.nix", "flake.lock", "scripts/verify_nix.py"}
        for path in paths
    )


def needs_desktop(paths):
    return not paths or any(
        path not in SAFE_CI and not path.startswith("nix/")
        and not (path.startswith("docs/") and path.endswith(".md"))
        for path in paths
    )


def classify(mode, base, head):
    try:
        paths = changed_paths(base, head)
        if mode == "nix":
            return needs_nix(paths)
        if mode == "desktop":
            return needs_desktop(paths)
        predicate = needs_perf if mode == "perf" else needs_installers
        return predicate(paths, lambda path: read_at(base, path), lambda path: read_at(head, path))
    except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError):
        # Unknown/missing/deleted files or unavailable comparison => run, not skip.
        return True


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("perf", "installers", "desktop", "nix"))
    parser.add_argument("base")
    parser.add_argument("head")
    args = parser.parse_args()
    selected = classify(args.mode, args.base, args.head)
    if args.mode in ("desktop", "nix"):
        print(f"{args.mode}={str(selected).lower()}")
    elif args.mode == "perf":
        print(f"perf_base={args.base if selected else ''}")
    else:
        print(f"build_installers={'true' if selected else 'false'}")
