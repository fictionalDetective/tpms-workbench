# SPDX-License-Identifier: Apache-2.0
"""Reproduce and independently verify the P2-00 thickness spike.

Before the run the fixed inputs are:

- gyroid preset on a 10 mm cell, fitted at 0.01 mm tolerance;
- constant thickness 0.3 mm and linear t(x) = 0.2 + 0.02 x mm;
- thickness tolerance max(0.02 mm, 2 percent of target);
- binary STL chordal tolerance 0.03 mm (the production default 0.01 mm and
  0.02 mm are recorded as a known f32 sliver limitation in the report);
- signed STEP export, no healing.

The script builds the standalone prototype, runs both cases twice for
determinism, runs the linear direct-continuation comparison candidate, checks
the three STEP files in headless FreeCAD without healing, verifies both STL
files edge by edge, recomputes thickness statistics from the CSV samples,
computes an independent 300^3 midpoint volume integral and samples the gyroid
mid-surface curvature.

Run from anywhere after Python with numpy is available:

    python experiments/p2-00-thickness/verify.py

The transcript is written to experiments/p2-00-thickness/verify/verify.txt.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import json
import math
import os
import re
import shutil
import struct
import subprocess
import sys
from pathlib import Path

import numpy as np

CELL_MM = 10.0
CONST_T_MM = 0.30
LINEAR_T0_MM = 0.20
LINEAR_T1_MM = 0.40
FIT_TOLERANCE_MM = 0.01
THICKNESS_ABS_TOLERANCE_MM = 0.02
THICKNESS_REL_TOLERANCE = 0.02
STL_CHORDAL_TOLERANCE_MM = 0.03
VOLUME_MIDPOINT_GRID = 300
CURVATURE_SEED = 20270101
CURVATURE_SAMPLES = 40000
VOLUME_GATE_REL = 0.01
DEFAULT_FREECAD = Path(
    r"C:\Users\Rohan\AppData\Local\Programs\FreeCAD 26.3\bin\freecadcmd.exe"
)
PAIR_RE = re.compile(r"([A-Za-z0-9_]+)=([^\s]+)")


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def rel(repo: Path, path: Path) -> str:
    return path.relative_to(repo).as_posix()


def pairs(text: str) -> dict[str, str]:
    return {match.group(1): match.group(2) for match in PAIR_RE.finditer(text)}


def parse_prototype(text: str) -> dict[str, dict[str, object]]:
    cases: dict[str, dict[str, object]] = {}
    current: dict[str, object] | None = None
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("CASE "):
            name = stripped.split()[1]
            current = {}
            cases[name] = current
            continue
        if current is None:
            continue
        if stripped.startswith("fit:"):
            values = pairs(stripped)
            current["fit"] = {
                "raw": stripped,
                "max_error_mm": float(values["max_error_mm"]),
                "skin_residual_mm": float(values["skin_residual_mm"]),
            }
        elif stripped.startswith("brep:"):
            current["brep"] = stripped
        elif stripped.startswith("shell_details:"):
            current["shell_details"] = stripped
        elif stripped.startswith("thickness:"):
            values = pairs(stripped)
            current["thickness"] = {
                "samples": int(values["samples"]),
                "min_mm": float(values["min_mm"]),
                "mean_mm": float(values["mean_mm"]),
                "max_mm": float(values["max_mm"]),
                "max_abs_error_mm": float(values["max_abs_error_mm"]),
                "rms_error_mm": float(values["rms_error_mm"]),
                "max_error_over_tolerance": float(
                    values["max_error_over_tolerance"]
                ),
                "within_tolerance": int(values["within_tolerance"]),
                "failures": int(values["failures"]),
                "min_shell_gradient": float(values["min_shell_gradient"]),
            }
        elif stripped.startswith("step:"):
            values = pairs(stripped)
            current["step"] = {
                "bytes": int(values["bytes"]),
                "sha256": values["sha256"],
            }
        elif stripped.startswith("stl:"):
            values = pairs(stripped)
            current["stl"] = {
                "bytes": int(values["bytes"]),
                "sha256": values["sha256"],
                "triangles": int(values["triangles"]),
                "shells": int(values["shells"]),
                "segments_per_edge": int(values["segments_per_edge"]),
                "chordal_tolerance_mm": float(values["chordal_tolerance_mm"]),
                "max_sampled_deviation_mm": float(
                    values["max_sampled_deviation_mm"]
                ),
                "signed_volume_mm3": float(values["signed_volume_mm3"]),
                "volume_mm3": float(values["volume_mm3"]),
                "relative_density": float(values["relative_density"]),
            }
        elif stripped.startswith("timings_ms:"):
            current["timings_ms"] = pairs(stripped)
    return cases


class Transcript:
    def __init__(self) -> None:
        self.lines: list[str] = []

    def say(self, text: str = "") -> None:
        print(text, flush=True)
        self.lines.append(text)

    def extend(self, text: str) -> None:
        for line in text.splitlines():
            self.say(line)

    def save(self, path: Path) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("w", encoding="utf-8", newline="\n") as handle:
            handle.write("\n".join(self.lines))
            handle.write("\n")


def run_command(
    command: list[str],
    cwd: Path,
    transcript: Transcript,
    env: dict[str, str] | None = None,
    timeout: int = 900,
) -> subprocess.CompletedProcess[str]:
    transcript.say("$ " + " ".join(command))
    result = subprocess.run(
        command,
        cwd=cwd,
        env=env,
        capture_output=True,
        text=True,
        errors="replace",
        timeout=timeout,
        check=False,
    )
    if result.stdout:
        transcript.extend(result.stdout.rstrip())
    if result.stderr.strip():
        transcript.extend("[stderr] " + result.stderr.strip().replace("\n", "\n[stderr] "))
    transcript.say(f"[exit {result.returncode}]")
    if result.returncode != 0:
        raise RuntimeError(
            f"command failed with exit {result.returncode}: {' '.join(command)}"
        )
    return result


def run_prototype(
    repo: Path,
    exe: Path,
    outdir: Path,
    extra: list[str],
    transcript: Transcript,
) -> tuple[str, dict[str, dict[str, object]]]:
    if outdir.exists():
        shutil.rmtree(outdir)
    outdir.mkdir(parents=True, exist_ok=True)
    command = [
        str(exe),
        "--case",
        "all" if not extra else "linear",
        "--out",
        rel(repo, outdir),
        *extra,
    ]
    result = run_command(command, repo, transcript)
    (outdir / "run.txt").write_text(result.stdout, encoding="utf-8", newline="\n")
    parsed = parse_prototype(result.stdout)
    if "linear" not in parsed:
        raise RuntimeError("prototype report is missing the linear case")
    return result.stdout, parsed


def run_freecad(
    repo: Path,
    freecad: Path,
    step_files: list[Path],
    transcript: Transcript,
) -> dict[str, dict[str, object]]:
    script = repo / "experiments" / "p2-00-thickness" / "freecad_check.py"
    command = [str(freecad), str(script), "--", *[rel(repo, p) for p in step_files]]
    result = run_command(command, repo, transcript, timeout=600)
    records: dict[str, dict[str, object]] = {}
    for line in result.stdout.splitlines():
        if line.startswith("FREECAD_P2_00 "):
            record = json.loads(line[len("FREECAD_P2_00 ") :])
            records[record["file"]] = record
    for path in step_files:
        key = rel(repo, path)
        if key not in records:
            raise RuntimeError(f"FreeCAD produced no record for {key}")
    return records


def csv_stats(path: Path) -> dict[str, object]:
    walls: list[float] = []
    errors: list[float] = []
    ratios: list[float] = []
    mismatches = 0
    with path.open(encoding="utf-8", newline="") as handle:
        reader = csv.DictReader(handle)
        for row in reader:
            wall = float(row["wall_mm"])
            error = float(row["error_mm"])
            tolerance = float(row["tolerance_mm"])
            expected_within = abs(error) <= tolerance
            if bool(int(row["within_tolerance"])) != expected_within:
                mismatches += 1
            walls.append(wall)
            errors.append(error)
            ratios.append(abs(error) / tolerance)
    if not walls:
        raise RuntimeError(f"empty thickness CSV: {path}")
    count = len(walls)
    return {
        "samples": count,
        "min_mm": min(walls),
        "mean_mm": math.fsum(walls) / count,
        "max_mm": max(walls),
        "max_abs_error_mm": max(abs(value) for value in errors),
        "rms_error_mm": math.sqrt(math.fsum(value * value for value in errors) / count),
        "max_error_over_tolerance": max(ratios),
        "failures": sum(1 for value in ratios if value > 1.0),
        "within_flag_mismatches": mismatches,
    }


def compare_stats(
    left: dict[str, object],
    right: dict[str, object],
    keys: list[str],
    tolerance: float = 1e-6,
) -> bool:
    for key in keys:
        a = left.get(key)
        b = right.get(key)
        if a is None or b is None:
            return False
        if abs(float(a) - float(b)) > tolerance:
            return False
    return True


def inspect_stl(path: Path) -> dict[str, object]:
    data = path.read_bytes()
    if len(data) < 84:
        raise RuntimeError(f"STL too short: {path}")
    count = struct.unpack_from("<I", data, 80)[0]
    expected = 84 + 50 * count
    if len(data) != expected:
        raise RuntimeError(f"STL length {len(data)} does not match {count} triangles")
    vertex_ids: dict[tuple[float, float, float], int] = {}
    vertices: list[tuple[float, float, float]] = []
    triangles: list[tuple[int, int, int]] = []
    bad_normals = 0
    flipped_normals = 0
    degenerate = 0

    def vertex_id(point: tuple[float, float, float]) -> int:
        found = vertex_ids.get(point)
        if found is not None:
            return found
        index = len(vertices)
        vertex_ids[point] = index
        vertices.append(point)
        return index

    for index in range(count):
        values = struct.unpack_from("<12fH", data, 84 + 50 * index)
        normal = values[0:3]
        corners = [values[3:6], values[6:9], values[9:12]]
        attribute = values[12]
        if attribute != 0:
            raise RuntimeError(f"triangle {index} has nonzero attribute {attribute}")
        if not all(math.isfinite(value) for value in (*normal, *corners[0], *corners[1], *corners[2])):
            raise RuntimeError(f"triangle {index} has a non-finite value")
        length = math.sqrt(sum(value * value for value in normal))
        if abs(length - 1.0) > 1e-3:
            bad_normals += 1
        a, b, c = corners
        edge_a = (b[0] - a[0], b[1] - a[1], b[2] - a[2])
        edge_b = (c[0] - a[0], c[1] - a[1], c[2] - a[2])
        cross = (
            edge_a[1] * edge_b[2] - edge_a[2] * edge_b[1],
            edge_a[2] * edge_b[0] - edge_a[0] * edge_b[2],
            edge_a[0] * edge_b[1] - edge_a[1] * edge_b[0],
        )
        cross_length = math.sqrt(sum(value * value for value in cross))
        if cross_length <= 0.0:
            degenerate += 1
        elif sum(cross[k] * normal[k] for k in range(3)) < 0.0:
            flipped_normals += 1
        ia = vertex_id(a)
        ib = vertex_id(b)
        ic = vertex_id(c)
        if ia == ib or ib == ic or ia == ic:
            degenerate += 1
        triangles.append((ia, ib, ic))

    directed: dict[tuple[int, int], int] = {}
    for a, b, c in triangles:
        for start, end in ((a, b), (b, c), (c, a)):
            key = (start, end) if start < end else (end, start)
            direction = 1 if start < end else -1
            entry = directed.setdefault(key, [0, 0])
            if direction > 0:
                entry[0] += 1
            else:
                entry[1] += 1
    non_manifold = sum(1 for forward, reverse in directed.values() if forward != 1 or reverse != 1)

    parent = list(range(len(vertices)))

    def find(node: int) -> int:
        while parent[node] != node:
            parent[node] = parent[parent[node]]
            node = parent[node]
        return node

    def union(left: int, right: int) -> None:
        a = find(left)
        b = find(right)
        if a != b:
            parent[b] = a

    for a, b, c in triangles:
        union(a, b)
        union(b, c)
    components: dict[int, list[int]] = {}
    for triangle_index, (a, _, _) in enumerate(triangles):
        components.setdefault(find(a), []).append(triangle_index)
    shells = []
    total_volume = 0.0
    for triangle_indices in components.values():
        volume_sum = 0.0
        used_vertices = set()
        edge_set = set()
        for triangle_index in triangle_indices:
            a, b, c = triangles[triangle_index]
            used_vertices.update((a, b, c))
            for start, end in ((a, b), (b, c), (c, a)):
                edge_set.add((start, end) if start < end else (end, start))
            pa, pb, pc = vertices[a], vertices[b], vertices[c]
            volume_sum += (
                pa[0] * (pb[1] * pc[2] - pb[2] * pc[1])
                + pa[1] * (pb[2] * pc[0] - pb[0] * pc[2])
                + pa[2] * (pb[0] * pc[1] - pb[1] * pc[0])
            )
        volume = volume_sum / 6.0
        total_volume += volume
        shells.append(
            {
                "triangles": len(triangle_indices),
                "vertices": len(used_vertices),
                "edges": len(edge_set),
                "signed_volume_mm3": volume,
                "positive": volume > 0.0,
            }
        )
    shells.sort(key=lambda item: -item["triangles"])
    return {
        "triangles": count,
        "vertices": len(vertices),
        "edges": len(directed),
        "shells": len(shells),
        "shell_details": shells,
        "non_manifold_edges": non_manifold,
        "degenerate_triangles": degenerate,
        "bad_normal_lengths": bad_normals,
        "flipped_normals": flipped_normals,
        "total_volume_mm3": total_volume,
        "watertight": non_manifold == 0 and degenerate == 0,
        "consistently_oriented": flipped_normals == 0
        and all(shell["positive"] for shell in shells),
        "finite": True,
    }


def implicit_inside(
    x: np.ndarray,
    y: np.ndarray,
    z: np.ndarray,
    case: str,
) -> np.ndarray:
    k = 2.0 * math.pi / CELL_MM
    phase_x = k * x
    phase_y = k * y
    phase_z = k * z
    sx, cx = np.sin(phase_x), np.cos(phase_x)
    sy, cy = np.sin(phase_y), np.cos(phase_y)
    sz, cz = np.sin(phase_z), np.cos(phase_z)
    f = sx * cy + sy * cz + sz * cx
    gx = k * (cx * cy - sz * sx)
    gy = k * (-sx * sy + cy * cz)
    gz = k * (-sy * sz + cz * cx)
    if case == "const":
        t = np.full_like(x, CONST_T_MM)
    else:
        t = LINEAR_T0_MM + (LINEAR_T1_MM - LINEAR_T0_MM) * (x / CELL_MM)
    return f * f <= (0.5 * t) ** 2 * (gx * gx + gy * gy + gz * gz)


def midpoint_volume(case: str, grid: int = VOLUME_MIDPOINT_GRID) -> dict[str, float]:
    spacing = CELL_MM / grid
    coordinates = (np.arange(grid, dtype=np.float64) + 0.5) * spacing
    inside = 0
    for coordinate in coordinates:
        y, z = np.meshgrid(coordinates, coordinates, indexing="ij")
        x = np.full_like(y, coordinate)
        inside += int(np.count_nonzero(implicit_inside(x, y, z, case)))
    volume = inside * spacing**3
    return {
        "grid": grid,
        "samples": grid**3,
        "inside_samples": inside,
        "volume_mm3": volume,
        "relative_density": volume / CELL_MM**3,
    }


def curvature_distribution(seed: int, samples: int) -> tuple[np.ndarray, int]:
    rng = np.random.default_rng(seed)
    k = 2.0 * math.pi / CELL_MM
    k2 = k * k

    def evaluate(points: np.ndarray) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        x, y, z = points[..., 0], points[..., 1], points[..., 2]
        phase_x, phase_y, phase_z = k * x, k * y, k * z
        sx, cx = np.sin(phase_x), np.cos(phase_x)
        sy, cy = np.sin(phase_y), np.cos(phase_y)
        sz, cz = np.sin(phase_z), np.cos(phase_z)
        f = sx * cy + sy * cz + sz * cx
        gradient = np.stack(
            [
                k * (cx * cy - sz * sx),
                k * (-sx * sy + cy * cz),
                k * (-sy * sz + cz * cx),
            ],
            axis=-1,
        )
        hessian = np.empty(points.shape[:-1] + (3, 3), dtype=np.float64)
        hessian[..., 0, 0] = k2 * (-sx * cy - sz * cx)
        hessian[..., 1, 1] = k2 * (-sx * cy - sy * cz)
        hessian[..., 2, 2] = k2 * (-sy * cz - sz * cx)
        hessian[..., 0, 1] = hessian[..., 1, 0] = k2 * (-cx * sy)
        hessian[..., 0, 2] = hessian[..., 2, 0] = k2 * (-sx * cz)
        hessian[..., 1, 2] = hessian[..., 2, 1] = k2 * (-cy * sz)
        return f, gradient, hessian

    points = rng.uniform(0.0, CELL_MM, (samples, 3))
    for _ in range(40):
        f, gradient, _ = evaluate(points)
        norm_sq = np.sum(gradient * gradient, axis=1)
        points = points - (f / norm_sq)[:, None] * gradient
        if float(np.max(np.abs(f))) < 1e-11:
            break
    points = np.mod(points, CELL_MM)
    f, gradient, hessian = evaluate(points)
    norm = np.linalg.norm(gradient, axis=1)
    keep = (np.abs(f) < 1e-7) & (norm > 1e-9)
    points = points[keep]
    gradient = gradient[keep]
    hessian = hessian[keep]
    norm = norm[keep]
    normal = gradient / norm[:, None]
    reference = np.tile(np.array([1.0, 0.0, 0.0]), (len(points), 1))
    reference[np.abs(normal[:, 0]) > 0.9] = np.array([0.0, 1.0, 0.0])
    tangent1 = np.cross(normal, reference)
    tangent1 /= np.linalg.norm(tangent1, axis=1)[:, None]
    tangent2 = np.cross(normal, tangent1)
    a = np.einsum("ni,nij,nj->n", tangent1, hessian, tangent1) / norm
    b = np.einsum("ni,nij,nj->n", tangent1, hessian, tangent2) / norm
    c = np.einsum("ni,nij,nj->n", tangent2, hessian, tangent2) / norm
    trace = a + c
    determinant = a * c - b * b
    discriminant = np.sqrt(np.maximum(trace * trace / 4.0 - determinant, 0.0))
    kappa1 = trace / 2.0 + discriminant
    kappa2 = trace / 2.0 - discriminant
    maximum = np.maximum(np.abs(kappa1), np.abs(kappa2))
    return maximum, len(points)


def curvature_check(seed: int, samples: int) -> dict[str, float]:
    maximum, converged = curvature_distribution(seed, samples)
    kappa_max = float(np.max(maximum))
    return {
        "seed": seed,
        "samples": samples,
        "converged": converged,
        "kappa_max_per_mm": kappa_max,
        "kappa_p99_per_mm": float(np.percentile(maximum, 99.0)),
        "kappa_median_per_mm": float(np.median(maximum)),
        "min_radius_of_curvature_mm": 1.0 / kappa_max,
        "max_symmetric_thickness_mm": 2.0 / kappa_max,
    }


def find_freecad(argument: str | None) -> Path:
    candidates = []
    if argument:
        candidates.append(Path(argument))
    if os.environ.get("FREECADCMD"):
        candidates.append(Path(os.environ["FREECADCMD"]))
    candidates.append(DEFAULT_FREECAD)
    found = shutil.which("freecadcmd")
    if found:
        candidates.append(Path(found))
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    raise RuntimeError("freecadcmd not found; pass --freecad")


def load_seeds(package: Path) -> dict[str, object]:
    seeds = json.loads((package / "seeds.json").read_text(encoding="utf-8"))
    cases = seeds["cases"]
    tolerance = seeds["thickness_tolerance"]
    curvature = seeds["curvature"]
    checks = [
        (seeds.get("schema") == "tpms-p2-00-seeds/1", "schema"),
        (seeds.get("family") == "gyroid", "family"),
        (float(seeds["cell_mm"]) == CELL_MM, "cell_mm"),
        (float(seeds["fit_tolerance_mm"]) == FIT_TOLERANCE_MM, "fit_tolerance_mm"),
        (
            cases["const"]["kind"] == "constant"
            and float(cases["const"]["thickness_mm"]) == CONST_T_MM,
            "cases.const",
        ),
        (
            cases["linear"]["kind"] == "linear_x"
            and float(cases["linear"]["t0_mm"]) == LINEAR_T0_MM
            and float(cases["linear"]["t1_mm"]) == LINEAR_T1_MM,
            "cases.linear",
        ),
        (
            float(tolerance["abs_mm"]) == THICKNESS_ABS_TOLERANCE_MM
            and float(tolerance["relative"]) == THICKNESS_REL_TOLERANCE,
            "thickness_tolerance",
        ),
        (
            float(seeds["stl_chordal_tolerance_mm"]) == STL_CHORDAL_TOLERANCE_MM,
            "stl_chordal_tolerance_mm",
        ),
        (
            int(seeds["volume_midpoint_grid"]) == VOLUME_MIDPOINT_GRID,
            "volume_midpoint_grid",
        ),
        (float(seeds["volume_gate_relative"]) == VOLUME_GATE_REL, "volume_gate_relative"),
        (
            int(curvature["seed"]) == CURVATURE_SEED
            and int(curvature["samples"]) == CURVATURE_SAMPLES,
            "curvature",
        ),
    ]
    for ok, name in checks:
        if not ok:
            raise RuntimeError(f"seeds.json disagrees with verify.py constants: {name}")
    return seeds


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--freecad", default=None)
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()

    repo = Path(__file__).resolve().parents[2]
    package = repo / "experiments" / "p2-00-thickness"
    seeds = load_seeds(package)
    exe = package / "target" / "release" / "p2-00-thickness.exe"
    out_a = package / "out" / "verify-a"
    out_b = package / "out" / "verify-b"
    out_direct = package / "out" / "verify-direct"
    freecad = find_freecad(args.freecad)
    transcript = Transcript()
    checks: list[dict[str, object]] = []

    def check(name: str, passed: bool, detail: str) -> None:
        checks.append({"name": name, "pass": bool(passed), "detail": detail})
        transcript.say(f"[{'PASS' if passed else 'FAIL'}] {name}: {detail}")

    transcript.say("P2-00 true-thickness spike verification")
    transcript.say(
        f"seeded inputs (seeds.json {seeds['schema']}): gyroid L={CELL_MM:g} mm, "
        f"fit tol {FIT_TOLERANCE_MM:g} mm, t const {CONST_T_MM:g} mm / "
        f"linear {LINEAR_T0_MM:g}+{(LINEAR_T1_MM - LINEAR_T0_MM) / CELL_MM:g}x mm, "
        f"thickness tol max({THICKNESS_ABS_TOLERANCE_MM:g} mm, "
        f"{THICKNESS_REL_TOLERANCE * 100:g}%), "
        f"STL tol {STL_CHORDAL_TOLERANCE_MM:g} mm, "
        f"{VOLUME_MIDPOINT_GRID}^3 midpoint grid, curvature seed {CURVATURE_SEED}"
    )

    env = os.environ.copy()
    env["RUSTC_WRAPPER"] = ""
    env["CARGO_BUILD_JOBS"] = "3"
    if not args.skip_build:
        transcript.say("\n== build ==")
        run_command(
            [
                "cargo",
                "build",
                "--release",
                "--manifest-path",
                "experiments/p2-00-thickness/Cargo.toml",
            ],
            repo,
            transcript,
            env=env,
        )

    transcript.say("\n== prototype run A ==")
    _, report_a = run_prototype(repo, exe, out_a, [], transcript)
    transcript.say("\n== prototype run B (determinism) ==")
    _, report_b = run_prototype(repo, exe, out_b, [], transcript)
    transcript.say("\n== prototype run direct (candidate 1 linear) ==")
    _, report_direct = run_prototype(
        repo, exe, out_direct, ["--direct"], transcript
    )
    cases = ("const", "linear")
    for case in cases:
        if case not in report_a or case not in report_b:
            raise RuntimeError(f"missing case {case} in prototype output")

    transcript.say("\n== FreeCAD STEP validation (no healing) ==")
    freecad_records = run_freecad(
        repo,
        freecad,
        [
            out_a / "const.step",
            out_a / "linear.step",
            out_direct / "linear.step",
        ],
        transcript,
    )
    for case in ("const", "linear"):
        key = rel(repo, out_a / f"{case}.step")
        record = freecad_records[key]
        check(
            f"FreeCAD {case}.step: valid closed solids, no healing",
            bool(record["ok"])
            and record["healing"] == "none"
            and record["valid"]
            and record["closed"]
            and not record["failures"],
            f"solids={record['solids']} faces={record['faces']} "
            f"volume={record['shape_volume']:.9f}",
        )
        check(
            f"FreeCAD {case}.step: no BOP self-intersection",
            not record["failures"],
            "check(True) clean",
        )
    direct_key = rel(repo, out_direct / "linear.step")
    direct_record = freecad_records[direct_key]
    check(
        "FreeCAD direct candidate STEP: valid closed solids, no healing",
        bool(direct_record["ok"])
        and direct_record["healing"] == "none"
        and direct_record["valid"]
        and direct_record["closed"]
        and not direct_record["failures"],
        f"volume={direct_record['shape_volume']:.9f}",
    )

    hashes = {}
    for case in cases:
        step_a = out_a / f"{case}.step"
        stl_a = out_a / f"{case}.stl"
        step_b = out_b / f"{case}.step"
        stl_b = out_b / f"{case}.stl"
        csv_a = out_a / f"{case}_thickness.csv"
        csv_b = out_b / f"{case}_thickness.csv"
        hashes[case] = {
            "step_sha256": sha256_file(step_a),
            "stl_sha256": sha256_file(stl_a),
            "step_bytes": step_a.stat().st_size,
            "stl_bytes": stl_a.stat().st_size,
            "csv_sha256": sha256_file(csv_a),
        }
        check(
            f"STEP {case}: prototype hash and size match file",
            hashes[case]["step_sha256"] == report_a[case]["step"]["sha256"]
            and hashes[case]["step_bytes"] == report_a[case]["step"]["bytes"],
            hashes[case]["step_sha256"],
        )
        check(
            f"STL {case}: prototype hash and size match file",
            hashes[case]["stl_sha256"] == report_a[case]["stl"]["sha256"]
            and hashes[case]["stl_bytes"] == report_a[case]["stl"]["bytes"],
            hashes[case]["stl_sha256"],
        )
        identical = all(
            sha256_file(left) == sha256_file(right)
            for left, right in (
                (step_a, step_b),
                (stl_a, stl_b),
                (csv_a, csv_b),
            )
        )
        check(
            f"determinism {case}: repeated run byte-identical STEP/STL/CSV",
            identical,
            "hashes equal",
        )
        measured_keys = ["min_mm", "mean_mm", "max_mm", "max_abs_error_mm", "rms_error_mm"]
        check(
            f"determinism {case}: measured values equal",
            compare_stats(report_a[case]["thickness"], report_b[case]["thickness"], measured_keys),
            "all thickness statistics equal",
        )

    transcript.say("\n== independent STL checks ==")
    stl_reports: dict[str, dict[str, object]] = {}
    for case in cases:
        stl_info = inspect_stl(out_a / f"{case}.stl")
        stl_reports[case] = stl_info
        transcript.say(f"STL {case}: {json.dumps(stl_info, sort_keys=True)}")
        check(
            f"STL {case}: watertight per shell, consistent outward orientation",
            stl_info["watertight"]
            and stl_info["consistently_oriented"]
            and stl_info["shells"] == report_a[case]["stl"]["shells"]
            and stl_info["triangles"] == report_a[case]["stl"]["triangles"],
            f"shells={stl_info['shells']} triangles={stl_info['triangles']} "
            f"volume={stl_info['total_volume_mm3']:.9f}",
        )
        check(
            f"STL {case}: volume agrees with prototype tessellation",
            abs(stl_info["total_volume_mm3"] - report_a[case]["stl"]["volume_mm3"]) < 1e-5,
            f"python={stl_info['total_volume_mm3']:.9f} "
            f"rust={report_a[case]['stl']['volume_mm3']:.9f}",
        )

    transcript.say("\n== thickness CSV recomputation ==")
    csv_reports: dict[str, dict[str, object]] = {}
    for case in cases:
        stats = csv_stats(out_a / f"{case}_thickness.csv")
        csv_reports[case] = stats
        reported = report_a[case]["thickness"]
        check(
            f"thickness {case}: CSV statistics match prototype report",
            stats["samples"] == reported["samples"]
            and stats["failures"] == reported["failures"]
            and compare_stats(
                stats,
                reported,
                [
                    "min_mm",
                    "mean_mm",
                    "max_mm",
                    "max_abs_error_mm",
                    "rms_error_mm",
                    "max_error_over_tolerance",
                ],
                tolerance=5e-7,
            )
            and stats["within_flag_mismatches"] == 0,
            f"samples={stats['samples']} min={stats['min_mm']:.9f} "
            f"mean={stats['mean_mm']:.9f} max={stats['max_mm']:.9f} "
            f"max_abs_error={stats['max_abs_error_mm']:.9f} "
            f"failures={stats['failures']}",
        )
        check(
            f"thickness {case}: all samples within max(0.02 mm, 2%) tolerance",
            stats["failures"] == 0,
            f"max_error_over_tolerance={stats['max_error_over_tolerance']:.6f}",
        )

    transcript.say("\n== independent volume and density check (300^3 midpoint) ==")
    volume_reports: dict[str, dict[str, object]] = {}
    for case in cases:
        midpoint = midpoint_volume(case)
        fc_record = freecad_records[rel(repo, out_a / f"{case}.step")]
        fc_volume = float(fc_record["shape_volume"])
        stl_volume = float(stl_reports[case]["total_volume_mm3"])
        fc_diff = abs(fc_volume - midpoint["volume_mm3"]) / midpoint["volume_mm3"]
        stl_diff = abs(stl_volume - midpoint["volume_mm3"]) / midpoint["volume_mm3"]
        volume_reports[case] = {
            "midpoint": midpoint,
            "freecad_volume_mm3": fc_volume,
            "freecad_diff_relative": fc_diff,
            "stl_volume_mm3": stl_volume,
            "stl_diff_relative": stl_diff,
            "mesh_volume_mm3": float(stl_reports[case]["total_volume_mm3"]),
            "density_from_midpoint": midpoint["relative_density"],
            "density_from_step": fc_volume / CELL_MM**3,
            "density_from_stl": stl_volume / CELL_MM**3,
        }
        transcript.say(
            f"volume {case}: midpoint={midpoint['volume_mm3']:.9f} "
            f"STEP={fc_volume:.9f} ({fc_diff * 100:.6f}%) "
            f"STL={stl_volume:.9f} ({stl_diff * 100:.6f}%)"
        )
        check(
            f"density {case}: STEP volume within 1% of independent midpoint",
            fc_diff <= VOLUME_GATE_REL,
            f"relative difference {fc_diff * 100:.6f}% <= 1%",
        )
        check(
            f"density {case}: STL volume within 1% of independent midpoint",
            stl_diff <= VOLUME_GATE_REL,
            f"relative difference {stl_diff * 100:.6f}% <= 1%",
        )

    transcript.say("\n== curvature feasibility and self-intersection ==")
    curvature = curvature_check(CURVATURE_SEED, CURVATURE_SAMPLES)
    transcript.say(f"curvature: {json.dumps(curvature, sort_keys=True)}")
    check(
        "self-intersection: target thickness range below sampled curvature limit",
        curvature["max_symmetric_thickness_mm"] > LINEAR_T1_MM,
        f"sampled kappa_max={curvature['kappa_max_per_mm']:.6f} 1/mm, "
        f"R_min={curvature['min_radius_of_curvature_mm']:.6f} mm, "
        f"feasible symmetric t < {curvature['max_symmetric_thickness_mm']:.6f} mm",
    )
    for case in cases:
        check(
            f"self-intersection {case}: shell gradient nonzero on all samples",
            report_a[case]["thickness"]["min_shell_gradient"] > 0.0,
            f"min_shell_gradient={report_a[case]['thickness']['min_shell_gradient']:.9f}",
        )

    transcript.say("\n== candidate comparison (linear direct vs hybrid) ==")
    direct_stats = csv_stats(out_direct / "linear_thickness.csv")
    direct_report = report_direct["linear"]
    hybrid_stats = csv_reports["linear"]
    comparison = {
        "direct_candidate1_linear": {
            "max_abs_error_mm": direct_stats["max_abs_error_mm"],
            "rms_error_mm": direct_stats["rms_error_mm"],
            "skin_residual_mm": direct_report["fit"]["skin_residual_mm"],
            "step_sha256": direct_report["step"]["sha256"],
            "stl_sha256": direct_report["stl"]["sha256"],
        },
        "hybrid_candidate3_linear": {
            "max_abs_error_mm": hybrid_stats["max_abs_error_mm"],
            "rms_error_mm": hybrid_stats["rms_error_mm"],
            "skin_residual_mm": report_a["linear"]["fit"]["skin_residual_mm"],
            "step_sha256": hashes["linear"]["step_sha256"],
            "stl_sha256": hashes["linear"]["stl_sha256"],
        },
    }
    transcript.say(json.dumps(comparison, sort_keys=True))
    check(
        "candidate 3 hybrid improves linear thickness accuracy over candidate 1 direct",
        hybrid_stats["max_abs_error_mm"] < direct_stats["max_abs_error_mm"]
        and report_a["linear"]["fit"]["skin_residual_mm"]
        < direct_report["fit"]["skin_residual_mm"],
        f"max_abs_error {direct_stats['max_abs_error_mm']:.9f} -> "
        f"{hybrid_stats['max_abs_error_mm']:.9f} mm",
    )

    all_pass = all(item["pass"] for item in checks)
    verification = {
        "seeded_inputs": {
            "family": "gyroid",
            "cell_mm": CELL_MM,
            "fit_tolerance_mm": FIT_TOLERANCE_MM,
            "const_t_mm": CONST_T_MM,
            "linear_t_mm": [LINEAR_T0_MM, LINEAR_T1_MM],
            "thickness_abs_tolerance_mm": THICKNESS_ABS_TOLERANCE_MM,
            "thickness_rel_tolerance": THICKNESS_REL_TOLERANCE,
            "stl_chordal_tolerance_mm": STL_CHORDAL_TOLERANCE_MM,
            "volume_midpoint_grid": VOLUME_MIDPOINT_GRID,
            "volume_gate_relative": VOLUME_GATE_REL,
            "curvature_seed": CURVATURE_SEED,
            "curvature_samples": CURVATURE_SAMPLES,
        },
        "prototype": report_a,
        "prototype_repeat": report_b,
        "prototype_direct_linear": direct_report,
        "hashes": hashes,
        "freecad": freecad_records,
        "stl": stl_reports,
        "csv": csv_reports,
        "volume": volume_reports,
        "curvature": curvature,
        "candidate_comparison": comparison,
        "checks": checks,
        "all_pass": all_pass,
    }
    (out_a / "verification.json").write_text(
        json.dumps(verification, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
        newline="\n",
    )
    transcript.say("\n== candidate comparison script ==")
    comparison_output = run_command(
        [
            sys.executable,
            rel(repo, package / "compare.py"),
            "--verify-out",
            rel(repo, out_a),
            "--direct-out",
            rel(repo, out_direct),
            "--json-out",
            rel(repo, out_a / "comparison.json"),
        ],
        repo,
        transcript,
        timeout=300,
    )
    if not comparison_output.stdout.strip().startswith("{"):
        raise RuntimeError("compare.py did not print a comparison JSON object")
    transcript.say(f"\nchecks: {sum(1 for item in checks if item['pass'])}/{len(checks)} passed")
    transcript.say(f"all_pass: {all_pass}")
    transcript.save(package / "verify" / "verify.txt")
    return 0 if all_pass else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:  # keep a clear nonzero failure
        print(f"verify.py: error: {type(error).__name__}: {error}", file=sys.stderr)
        sys.exit(1)
