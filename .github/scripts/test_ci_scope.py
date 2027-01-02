import unittest
from ci_scope import needs_nix, needs_desktop, needs_perf, needs_installers, version_only, classify

OLD = '[package]\nname="engineroom-rune"\nversion="3.4.1"\n[dependencies]\nserde="1"\n'
NEW = OLD.replace("3.4.1", "3.5.0")
OLD_LOCK = 'version=4\n[[package]]\nname="engineroom-rune"\nversion="3.4.1"\n[[package]]\nname="serde"\nversion="1.0.0"\nsource="registry"\n'
NEW_LOCK = OLD_LOCK.replace("3.4.1", "3.5.0")

class ScopeTests(unittest.TestCase):
    def test_published_package_is_independent_of_rust_sources(self):
        for path in ["nix/release.json", "nix/package.nix", "flake.lock", "scripts/verify_nix.py"]:
            self.assertTrue(needs_nix([path]))
            self.assertFalse(needs_desktop([path]))
        self.assertFalse(needs_nix(["crates/main.rs", "Cargo.lock"]))
        self.assertTrue(needs_desktop(["docs/brand/icon.svg"]))
        self.assertFalse(needs_desktop(["docs/releases.md"]))
        for mode in ["desktop", "nix"]:
            self.assertTrue(classify(mode, "invalid", "invalid"))

    def test_metadata_only_skips_perf(self):
        paths = ["README.md", "docs/releases.md", "nix/package.nix", "flake.lock", ".github/workflows/ci.yml"]
        self.assertFalse(needs_perf(paths, lambda _: "", lambda _: ""))

    def test_unknown_code_and_harness_run_perf(self):
        for path in ["crates/a/src/lib.rs", "scripts/perf-metrics.sh", ".github/scripts/perf_compare.py", "perf/a.ts", "assets/puzzles.zst", "unknown"]:
            self.assertTrue(needs_perf([path], lambda _: "", lambda _: ""), path)

    def test_version_only_does_not_hide_dependency_changes(self):
        self.assertTrue(version_only("Cargo.toml", OLD, NEW))
        self.assertFalse(version_only("Cargo.toml", OLD, NEW.replace('serde="1"', 'serde="2"')))
        self.assertTrue(version_only("Cargo.lock", OLD_LOCK, NEW_LOCK))
        self.assertFalse(version_only("Cargo.lock", OLD_LOCK, NEW_LOCK.replace("1.0.0", "1.1.0")))
        self.assertFalse(needs_perf(["Cargo.toml"], lambda _: OLD, lambda _: NEW))
        self.assertTrue(needs_perf(["Cargo.toml"], lambda _: OLD, lambda _: NEW.replace('serde="1"', 'serde="2"')))

    def test_checks_changes_skip_only_without_perf_job_changes(self):
        old = "jobs:\n  rune:\n    name: Rune\n  perf:\n    name: Perf\n  automation:\n    name: Automation\n"
        new = old + "  nix:\n    name: Nix\n"
        path = [".github/workflows/checks.yml"]
        self.assertFalse(needs_perf(path, lambda _: old, lambda _: new))
        self.assertTrue(needs_perf(path, lambda _: old, lambda _: new.replace("name: Perf", "name: Changed")))

    def test_preview_for_packaging_and_dependency_changes(self):
        for path in ["packaging/linux.json", "assets/puzzles.zst", "scripts/package.py", "crates/a/build.rs"]:
            self.assertTrue(needs_installers([path], lambda _: "", lambda _: ""), path)
        self.assertFalse(needs_installers(["crates/a/src/lib.rs", "README.md"], lambda _: "", lambda _: ""))
        self.assertFalse(needs_installers(["Cargo.lock"], lambda _: OLD_LOCK, lambda _: NEW_LOCK))
        self.assertTrue(needs_installers(["Cargo.lock"], lambda _: OLD_LOCK, lambda _: NEW_LOCK.replace("1.0.0", "1.1.0")))

    def test_unavailable_comparison_runs_both(self):
        self.assertTrue(classify("perf", "bad", "bad"))
        self.assertTrue(classify("installers", "bad", "bad"))

if __name__ == "__main__":
    unittest.main()
