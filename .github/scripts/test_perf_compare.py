import json
import tempfile
import unittest
from pathlib import Path

import perf_compare


def write(directory: Path, name: str, records: list[dict]) -> Path:
    path = directory / name
    path.write_text("".join(json.dumps(r) + "\n" for r in records), encoding="utf-8")
    return path


def timing(case: str, p50: int) -> dict:
    return {"suite": "render", "case": case, "metric": "frame_time", "unit": "us", "kind": "timing",
            "n": 10, "min": p50, "p50": p50, "p95": p50 * 2, "p99": p50 * 3, "max": p50 * 3, "mean": p50}


def count(case: str, mean: int) -> dict:
    return {"suite": "render", "case": case, "metric": "frame_allocs", "unit": "count", "kind": "count",
            "n": 10, "min": mean, "p50": mean, "p95": mean, "p99": mean, "max": mean, "mean": mean}


class PerfCompareTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.dir = Path(self.temp.name)

    def tearDown(self):
        self.temp.cleanup()

    def test_repeated_runs_reduce_to_the_median(self):
        path = write(self.dir, "head.jsonl", [timing("a", 100), timing("a", 900), timing("a", 200)])
        merged = perf_compare.load(path)
        record = merged[("render", "a", "frame_time")]
        self.assertEqual(record["p50"], 200)
        self.assertEqual(record["runs"], 3)

    def test_slower_timings_never_fail_and_count_changes_are_listed(self):
        base = write(self.dir, "base.jsonl", [timing("a", 100), count("a", 50)])
        head = write(self.dir, "head.jsonl", [timing("a", 1000), count("a", 40)])
        out = self.dir / "report.md"
        code = perf_compare.main(["--base", str(base), "--head", str(head), "--output", str(out)])
        self.assertEqual(code, 0)
        text = out.read_text(encoding="utf-8")
        self.assertIn("+900.0%", text)
        self.assertIn("-20.0%", text)
        self.assertIn("1 métrica(s) de contagem mudaram", text)

    def test_missing_base_is_reported_but_broken_head_fails(self):
        head = write(self.dir, "head.jsonl", [timing("a", 100)])
        out = self.dir / "report.md"
        code = perf_compare.main(["--base", str(self.dir / "none.jsonl"), "--head", str(head), "--output", str(out)])
        self.assertEqual(code, 0)
        report = out.read_text(encoding="utf-8")
        self.assertIn("só o PR foi medido", report)
        self.assertNotIn("mudaram", report)
        broken = self.dir / "broken.jsonl"
        broken.write_text("{not json\n", encoding="utf-8")
        self.assertEqual(perf_compare.main(["--head", str(broken)]), 1)
        self.assertEqual(perf_compare.main(["--head", str(self.dir / "empty.jsonl")]), 1)
        incomplete = write(self.dir, "incomplete.jsonl", [{"suite": "render", "case": "a"}])
        self.assertEqual(perf_compare.main(["--head", str(incomplete)]), 1)

    def test_cases_removed_by_the_pr_are_listed(self):
        base = write(self.dir, "base.jsonl", [timing("a", 100), timing("gone", 100)])
        head = write(self.dir, "head.jsonl", [timing("a", 100)])
        text = perf_compare.render(perf_compare.load(base), perf_compare.load(head), "b", "h")
        self.assertIn("render · gone · frame_time", text)

    def test_units_are_human_readable(self):
        self.assertEqual(perf_compare.number(1500, "us"), "1.50 ms")
        self.assertEqual(perf_compare.number(2048, "bytes"), "2.0 KiB")
        self.assertEqual(perf_compare.number(None, "us"), "—")
        self.assertEqual(perf_compare.change(0, 5), "novo")
        self.assertEqual(perf_compare.change(5, 5), "=")

    def test_malformed_base_is_ignored_and_malformed_head_fails(self):
        head = write(self.dir, "head.jsonl", [timing("a", 100)])
        bad = [
            b"[1, 2]\n",
            b'{"suite": ["x"], "case": "a", "metric": "m", "unit": "us", "kind": "timing", "p50": 1}\n',
            b'{"suite": "s", "case": "a", "metric": "m", "unit": "us", "kind": "timing", "p50": "1"}\n',
            b"\xff\xfe\n",
            b'{"suite": "s", "case": "a", "metric": "m", "unit": "us", "kind": "timing", "p50": NaN}\n',
            b'{"suite": "s", "case": "a", "metric": "m", "unit": "us", "kind": "timing", "p50": true}\n',
            b'{"suite": "s", "case": "a", "metric": "m", "unit": "us", "kind": "timing", "p50": 1' + b"0" * 400 + b"}\n",
        ]
        for number, content in enumerate(bad):
            path = self.dir / f"bad{number}.jsonl"
            path.write_bytes(content)
            out = self.dir / "report.md"
            self.assertEqual(perf_compare.main(["--base", str(path), "--head", str(head), "--output", str(out)]), 0)
            self.assertIn("só o PR foi medido", out.read_text(encoding="utf-8"))
            self.assertEqual(perf_compare.main(["--head", str(path)]), 1)

    def test_unit_change_makes_the_base_incomparable_and_runs_are_shown(self):
        old = dict(timing("a", 100), unit="ns")
        base = write(self.dir, "base.jsonl", [old, old])
        head = write(self.dir, "head.jsonl", [timing("a", 100)] * 3)
        text = perf_compare.render(perf_compare.load(base), perf_compare.load(head), "b", "h")
        self.assertNotIn("| = |", text)
        self.assertIn("Rodadas por caso: base 2 · PR 3", text)
        counted = perf_compare.render(
            perf_compare.load(write(self.dir, "b2.jsonl", [timing("a", 100)])),
            perf_compare.load(write(self.dir, "h2.jsonl", [timing("a", 100), count("new", 5)])),
            "b", "h",
        )
        self.assertIn("1 sem base comparável", counted)


if __name__ == "__main__":
    unittest.main()
