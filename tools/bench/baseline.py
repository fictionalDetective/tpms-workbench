# SPDX-License-Identifier: Apache-2.0
"""Record and compare criterion benchmark baselines for P1-27.

Dev-only tooling. It reads criterion's JSON estimates under
``target/criterion/<group>/<benchmark>/new/estimates.json`` and writes or
checks the small machine-readable baselines kept in ``docs/performance/``.

Usage (from the repository root, after running the benchmarks)::

    python tools/bench/baseline.py collect \\
        --criterion-dir target/criterion \\
        --label "Windows 10, Intel Core i7-10510U, rustc 1.100.1" \\
        --output docs/performance/baseline-windows-i7-10510u.json

    python tools/bench/baseline.py check \\
        --criterion-dir target/criterion \\
        --baseline docs/performance/baseline-ubuntu-24.04.json

``check`` compares the mean wall time in nanoseconds against the stored
baseline. A benchmark missing from the current run, or a mean more than 10
percent above the stored mean (the default ``--max-regression``), is reported
as a failure and makes the process exit 1; the nightly workflow opens or
updates an issue when that happens.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

SCHEMA = "tpms-bench-baseline/1"
DEFAULT_MAX_REGRESSION = 0.10


def fail(message: str) -> int:
    print(f"error: {message}", file=sys.stderr)
    return 2


def read_estimates(path: Path) -> dict:
    with path.open("r", encoding="utf-8") as handle:
        data = json.load(handle)
    mean = data["mean"]
    median = data["median"]
    interval = mean["confidence_interval"]
    return {
        "mean_ns": float(mean["point_estimate"]),
        "median_ns": float(median["point_estimate"]),
        "mean_ci_lower_ns": float(interval["lower_bound"]),
        "mean_ci_upper_ns": float(interval["upper_bound"]),
    }


def discover(criterion_dir: Path) -> dict[str, dict]:
    found: dict[str, dict] = {}
    for path in sorted(criterion_dir.rglob("estimates.json")):
        if path.parent.name != "new":
            continue
        parts = path.relative_to(criterion_dir).parts
        # <group>/<benchmark>/new/estimates.json
        if len(parts) < 4:
            continue
        name = "/".join(parts[:-2])
        found[name] = read_estimates(path)
    return found


def cmd_collect(args: argparse.Namespace) -> int:
    criterion_dir = Path(args.criterion_dir)
    if not criterion_dir.is_dir():
        return fail(f"criterion output directory not found: {criterion_dir}")
    benchmarks = discover(criterion_dir)
    if not benchmarks:
        return fail(f"no criterion estimates found under {criterion_dir}")
    document = {
        "schema": SCHEMA,
        "label": args.label,
        "unit": "nanoseconds",
        "benchmarks": benchmarks,
    }
    output = Path(args.output)
    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open("w", encoding="utf-8", newline="\n") as handle:
        json.dump(document, handle, indent=2, sort_keys=True)
        handle.write("\n")
    print(f"wrote {len(benchmarks)} benchmarks to {output}")
    return 0


def cmd_check(args: argparse.Namespace) -> int:
    criterion_dir = Path(args.criterion_dir)
    if not criterion_dir.is_dir():
        return fail(f"criterion output directory not found: {criterion_dir}")
    baseline_path = Path(args.baseline)
    try:
        with baseline_path.open("r", encoding="utf-8") as handle:
            baseline = json.load(handle)
    except (OSError, json.JSONDecodeError) as error:
        return fail(f"cannot read baseline {baseline_path}: {error}")
    if baseline.get("schema") != SCHEMA:
        return fail(
            f"unsupported baseline schema {baseline.get('schema')!r}; expected {SCHEMA!r}"
        )
    max_regression = float(args.max_regression)
    if max_regression < 0.0:
        return fail("--max-regression must be non-negative")
    expected = baseline.get("benchmarks")
    if not isinstance(expected, dict) or not expected:
        return fail(f"baseline {baseline_path} contains no benchmarks")
    current = discover(criterion_dir)
    print(f"baseline: {baseline_path} ({baseline.get('label', 'unlabelled')})")
    print(f"criterion: {criterion_dir}")
    print(
        f"policy: fail when mean wall time is more than {max_regression * 100:.1f}% "
        "above the stored mean or a stored benchmark is missing"
    )
    failures: list[str] = []
    for name in sorted(expected):
        record = expected[name]
        try:
            base_mean = float(record["mean_ns"])
        except (KeyError, TypeError, ValueError):
            failures.append(f"{name}: malformed baseline record")
            print(f"FAIL {name}: malformed baseline record")
            continue
        if name not in current:
            failures.append(f"{name}: missing from current run")
            print(f"FAIL {name}: missing from current run (baseline {base_mean:.1f} ns)")
            continue
        current_mean = current[name]["mean_ns"]
        if base_mean <= 0.0:
            failures.append(f"{name}: non-positive baseline mean")
            print(f"FAIL {name}: non-positive baseline mean {base_mean}")
            continue
        change = (current_mean - base_mean) / base_mean
        status = "ok"
        if current_mean > base_mean * (1.0 + max_regression):
            status = "REGRESSION"
            failures.append(
                f"{name}: {change * 100:+.1f}% slower "
                f"({base_mean:.1f} ns -> {current_mean:.1f} ns)"
            )
        elif change < -max_regression:
            status = "improved"
        print(
            f"{status:<10} {name}: baseline {base_mean:.1f} ns, "
            f"current {current_mean:.1f} ns, change {change * 100:+.1f}%"
        )
    extra = sorted(set(current) - set(expected))
    for name in extra:
        print(f"note       {name}: current mean {current[name]['mean_ns']:.1f} ns (not in baseline)")
    if failures:
        print("\nperformance regression check FAILED:")
        for line in failures:
            print(f"  - {line}")
        return 1
    print(f"\nperformance regression check PASSED ({len(expected)} benchmarks)")
    return 0


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)

    collect = subparsers.add_parser("collect", help="write a baseline JSON from criterion output")
    collect.add_argument("--criterion-dir", default="target/criterion")
    collect.add_argument("--output", required=True)
    collect.add_argument("--label", default="unspecified host")
    collect.set_defaults(func=cmd_collect)

    check = subparsers.add_parser("check", help="compare criterion output with a stored baseline")
    check.add_argument("--criterion-dir", default="target/criterion")
    check.add_argument("--baseline", required=True)
    check.add_argument("--max-regression", type=float, default=DEFAULT_MAX_REGRESSION)
    check.set_defaults(func=cmd_check)

    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
