"""Compare the JSON-lines metrics of a base and a head run, without thresholds.

Each line is one record written by ``engineroom-metrics``::

    {"suite","case","metric","unit","kind", "n","min","p50","p95","p99","max","mean"}
    {"suite","case","metric","unit","kind", "value"}

Repeated runs of the same harness append the same keys again; every field is
reduced to the median across runs, which damps one noisy run without hiding a
steady change.

The report never fails on numbers: timings depend on the runner and its load,
so they are shown as information. Counts (elements, allocations) are nearly
deterministic for the same code and input (a few bytes of allocator jitter), so
a change in them is listed as a change, not judged. The script exits non-zero only when the head run is
missing, empty or malformed, which means the harness itself broke.
"""
from __future__ import annotations

import argparse
import json
import math
import statistics
import sys
from pathlib import Path

FIELDS = ("n", "min", "p50", "p95", "p99", "max", "mean", "value")
KINDS = ("timing", "count", "memory", "scheduling")
REQUIRED = ("suite", "case", "metric", "unit", "kind")


class MetricsError(ValueError):
    """A metrics file that a working harness could not have written."""


def load(path: Path) -> dict[tuple[str, str, str], dict]:
    if not path.is_file():
        raise MetricsError(f"{path}: arquivo inexistente")
    runs: dict[tuple[str, str, str], list[dict]] = {}
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as error:
        raise MetricsError(f"{path}: ilegível ({error})") from error
    for number, line in enumerate(text.splitlines(), 1):
        if not line.strip():
            continue
        try:
            record = json.loads(line)
        except json.JSONDecodeError as error:
            raise MetricsError(f"{path}:{number}: JSON inválido ({error})") from error
        if not isinstance(record, dict):
            raise MetricsError(f"{path}:{number}: registro não é um objeto")
        missing = [field for field in REQUIRED if not isinstance(record.get(field), str)]
        if missing or record["kind"] not in KINDS:
            raise MetricsError(f"{path}:{number}: registro incompleto {missing or record['kind']}")
        values = [record[field] for field in FIELDS if field in record]
        if not values:
            raise MetricsError(f"{path}:{number}: registro sem valores")
        if not all(finite(v) for v in values):
            raise MetricsError(f"{path}:{number}: valor não numérico ou não finito")
        key = (record["suite"], record["case"], record["metric"])
        runs.setdefault(key, []).append(record)
    if not runs:
        raise MetricsError(f"{path}: nenhum registro")
    merged = {}
    for key, records in runs.items():
        first = dict(records[0])
        for field in FIELDS:
            values = [r[field] for r in records if field in r]
            if values:
                first[field] = statistics.median(values)
        first["runs"] = len(records)
        merged[key] = first
    return merged


def finite(value) -> bool:
    """A number the harness could write: not a bool, finite, within u64."""
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return False
    return abs(value) < 2**64 and math.isfinite(value)


def number(value: float | None, unit: str) -> str:
    if value is None:
        return "—"
    if unit == "us":
        return f"{value / 1000:.2f} ms" if value >= 1000 else f"{value:.0f} µs"
    if unit == "bytes":
        for scale, suffix in ((1 << 20, "MiB"), (1 << 10, "KiB")):
            if abs(value) >= scale:
                return f"{value / scale:.1f} {suffix}"
        return f"{value:.0f} B"
    return f"{value:g}"


def change(base: float | None, head: float | None) -> str:
    if base is None or head is None:
        return "—"
    if base == head:
        return "="
    if base == 0:
        return "novo"
    return f"{(head - base) / base * 100:+.1f}%"


def headline(record: dict) -> list[str]:
    """Fields shown for a record: distributions by percentile, single values as is."""
    if "value" in record:
        return ["value"]
    if record["kind"] in ("count", "memory"):
        return ["mean", "max"]
    return ["p50", "p95", "p99"]


def runs(metrics: dict | None, side: str) -> str:
    if not metrics:
        return ""
    counts = sorted({r["runs"] for r in metrics.values()})
    shown = str(counts[0]) if len(counts) == 1 else f"{counts[0]}–{counts[-1]}"
    return f"{side} {shown} · "


def render(base: dict | None, head: dict, base_label: str, head_label: str) -> str:
    lines = [
        "## Métricas de desempenho (base × PR)",
        "",
        f"Base: `{base_label}` · PR: `{head_label}`. Sem limiares: tempos variam com o runner "
        "e são informativos; contagens são quase determinísticas, então uma diferença "
        "grande nelas indica mudança de trabalho (poucos bytes podem ser jitter do alocador).",
        "",
    ]
    if base is None:
        lines += [
            "Sem métricas válidas da base (ela não tem o harness ou a execução falhou; "
            "veja os avisos do job): só o PR foi medido.",
            "",
        ]
    lines += [f"Rodadas por caso: {runs(base, 'base')}{runs(head, 'PR')}".rstrip(" ·"), ""]
    sections = {
        "timing": "Tempos (informativo)",
        "count": "Contagens (quase determinísticas)",
        "memory": "Memória",
        "scheduling": "Filas e escalonamento (informativo)",
    }
    changed: set[tuple[str, str, str]] = set()
    unmatched: set[tuple[str, str, str]] = set()
    for kind, title in sections.items():
        keys = sorted(k for k, r in head.items() if r["kind"] == kind)
        if not keys:
            continue
        lines += [f"### {title}", "", "| Suíte | Caso | Métrica | Campo | Base | PR | Variação |", "| --- | --- | --- | --- | --- | --- | --- |"]
        for key in keys:
            record = head[key]
            previous = base.get(key) if base else None
            if previous and (previous["unit"], previous["kind"]) != (record["unit"], record["kind"]):
                # A unit or kind change makes the base incomparable for this key.
                previous = None
            for field in headline(record):
                before = previous.get(field) if previous else None
                after = record.get(field)
                delta = change(before, after)
                if kind == "count" and before is not None and before != after:
                    changed.add(key)
                if kind == "count" and before is None:
                    unmatched.add(key)
                lines.append(
                    f"| {key[0]} | {key[1]} | {key[2]} | {field} | {number(before, record['unit'])} | "
                    f"{number(after, record['unit'])} | {delta} |"
                )
        lines.append("")
    if base is not None:
        gone = sorted(set(base) - set(head))
        if gone:
            lines += ["### Casos ausentes no PR", ""] + [f"- {' · '.join(key)}" for key in gone] + [""]
    if base is not None:
        summary = f"{len(changed)} métrica(s) de contagem mudaram" if changed else "Nenhuma contagem comparável mudou"
        if unmatched:
            summary += f"; {len(unmatched)} sem base comparável (nova ou de unidade/tipo diferente)"
        lines.insert(4, f"**{summary}.**\n")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--base", type=Path, help="métricas da base (opcional)")
    parser.add_argument("--head", type=Path, required=True, help="métricas do PR")
    parser.add_argument("--base-label", default="base")
    parser.add_argument("--head-label", default="PR")
    parser.add_argument("--output", type=Path, help="Markdown gerado (padrão: stdout)")
    args = parser.parse_args(argv)
    try:
        head = load(args.head)
    except MetricsError as error:
        print(f"perf_compare: {error}", file=sys.stderr)
        return 1
    base = None
    if args.base is not None:
        try:
            base = load(args.base)
        except MetricsError as error:
            # A base without the harness (or a failed base run) is reported, not fatal.
            print(f"perf_compare: base ignorada: {error}", file=sys.stderr)
    report = render(base, head, args.base_label, args.head_label)
    if args.output:
        args.output.write_text(report + "\n", encoding="utf-8")
    else:
        print(report)
    return 0


if __name__ == "__main__":
    sys.exit(main())
