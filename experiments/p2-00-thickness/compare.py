# SPDX-License-Identifier: Apache-2.0
"""Compare P2-00 candidate constructions from the recorded verification run.

Reads the CSV/report output produced by verify.py, re-measures the exact
normalised-distance field shell (candidate 1 without any B-spline fit) in
Python, and prints a candidate comparison table. Candidate 2 (normal-projected
offset sampling and fitting) is not shipped as a separate B-rep because its
offset is not polynomial and needs trimming; its sampling step is what the
candidate 3 hybrid refit uses. The script records that status rather than
inventing numbers for it.

Run after verify.py from anywhere:

    python experiments/p2-00-thickness/compare.py
"""

from __future__ import annotations

import argparse
import csv
import json
import math
from pathlib import Path

import numpy as np

CELL_MM = 10.0
CONST_T_MM = 0.30
LINEAR_T0_MM = 0.20
LINEAR_T1_MM = 0.40
TOLERANCE_ABS_MM = 0.02
TOLERANCE_REL = 0.02
PROBE_SEED = 20270102
PROBE_SAMPLES = 2000
RAY_STEP_MM = 0.004
RAY_MAX_MM = 2.0


def csv_stats(path: Path) -> dict[str, float]:
    walls: list[float] = []
    errors: list[float] = []
    ratios: list[float] = []
    with path.open(encoding="utf-8", newline="") as handle:
        for row in csv.DictReader(handle):
            walls.append(float(row["wall_mm"]))
            errors.append(float(row["error_mm"]))
            ratios.append(abs(float(row["error_mm"])) / float(row["tolerance_mm"]))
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
    }


def target(x: np.ndarray, case: str) -> np.ndarray:
    if case == "const":
        return np.full_like(x, CONST_T_MM)
    return LINEAR_T0_MM + (LINEAR_T1_MM - LINEAR_T0_MM) * (x / CELL_MM)


def evaluate(points: np.ndarray) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    k = 2.0 * math.pi / CELL_MM
    k2 = k * k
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


def shell_value(points: np.ndarray, case: str) -> tuple[np.ndarray, np.ndarray]:
    f, gradient, hessian = evaluate(points)
    h = 0.5 * target(points[..., 0], case)
    gradient_sq = np.sum(gradient * gradient, axis=-1)
    value = f * f - h * h * gradient_sq
    # grad g = 2 f grad f - 2 h (dh/dx) |grad f|^2 e_x - 2 h^2 H grad f
    dh_dx = 0.0 if case == "const" else 0.5 * (LINEAR_T1_MM - LINEAR_T0_MM) / CELL_MM
    hessian_gradient = np.einsum("...ij,...j->...i", hessian, gradient)
    grad_value = 2.0 * f[..., None] * gradient - 2.0 * h[..., None] ** 2 * hessian_gradient
    if dh_dx:
        grad_value[..., 0] -= 2.0 * h * dh_dx * gradient_sq
    return value, grad_value


def project_mid_surface(seed: int, samples: int) -> np.ndarray:
    rng = np.random.default_rng(seed)
    points = rng.uniform(0.0, CELL_MM, (samples, 3))
    for _ in range(40):
        f, gradient, _ = evaluate(points)
        norm_sq = np.sum(gradient * gradient, axis=-1)
        points = points - (f / norm_sq)[..., None] * gradient
        if float(np.max(np.abs(f))) < 1e-11:
            break
    points = np.mod(points, CELL_MM)
    f, _, _ = evaluate(points)
    return points[np.abs(f) < 1e-7]


def wall_error(points: np.ndarray, case: str) -> dict[str, float]:
    f, gradient, _ = evaluate(points)
    norm = np.linalg.norm(gradient, axis=-1)
    normal = gradient / norm[..., None]
    # Move from the mid-surface to the nearest f > 0 shell sheet along the
    # normal. A coarse first bracket avoids jumping to a far gyroid sheet.
    count = len(points)
    probe_step = 0.005
    low = np.zeros(count)
    high = np.full(count, np.nan)
    found = np.zeros(count, dtype=bool)
    for step_index in range(1, 201):
        distance = step_index * probe_step
        value, _ = shell_value(points + distance * normal, case)
        newly = (~found) & (value > 0.0)
        low[newly] = distance - probe_step
        high[newly] = distance
        found |= newly
        if bool(np.all(found)):
            break
    if not bool(np.all(found)):
        raise RuntimeError("mid-surface normal did not reach the shell sheet")
    for _ in range(60):
        mid = 0.5 * (low + high)
        value, _ = shell_value(points + mid[:, None] * normal, case)
        left = value <= 0.0
        low = np.where(left, mid, low)
        high = np.where(left, high, mid)
    sheet = points + 0.5 * (low + high)[:, None] * normal
    _, grad_sheet = shell_value(sheet, case)
    outward = grad_sheet / np.linalg.norm(grad_sheet, axis=-1)[:, None]
    inward = -outward
    g_start, _ = shell_value(sheet, case)
    inside = g_start <= 0.0
    previous = np.zeros(len(points))
    wall = np.full(len(points), np.nan)
    active = np.ones(len(points), dtype=bool)
    steps = int(math.ceil(RAY_MAX_MM / RAY_STEP_MM))
    for step_index in range(1, steps + 1):
        distance = step_index * RAY_STEP_MM
        probe = sheet + distance * inward
        value, _ = shell_value(probe, case)
        entered = (~inside) & (value <= 0.0)
        inside = inside | entered
        crossed = active & inside & (value > 0.0)
        if bool(np.any(crossed)):
            indices = np.flatnonzero(crossed)
            low = np.full(len(indices), distance - RAY_STEP_MM)
            high = np.full(len(indices), distance)
            base = sheet[indices]
            direction = inward[indices]
            for _ in range(50):
                mid = 0.5 * (low + high)
                mid_value, _ = shell_value(base + mid[:, None] * direction, case)
                inside_mid = mid_value <= 0.0
                low = np.where(inside_mid, mid, low)
                high = np.where(inside_mid, high, mid)
            wall[indices] = 0.5 * (low + high)
            active[indices] = False
        previous[:] = distance
        if not bool(np.any(active)):
            break
    if not bool(np.all(np.isfinite(wall))):
        raise RuntimeError(f"wall ray did not exit for {int(np.sum(~np.isfinite(wall)))} samples")
    end = sheet + wall[:, None] * inward
    f_start, _, _ = evaluate(sheet)
    f_end, _, _ = evaluate(end)
    low = np.zeros(len(points))
    high = wall.copy()
    fa = f_start
    for _ in range(60):
        mid = 0.5 * (low + high)
        fm, _, _ = evaluate(sheet + mid[:, None] * inward)
        left = (fm > 0.0) == (fa > 0.0)
        low = np.where(left, mid, low)
        high = np.where(left, high, mid)
    same_sign = np.sign(f_start) == np.sign(f_end)
    mid_x = np.where(
        same_sign,
        (sheet + 0.5 * wall[:, None] * inward)[:, 0],
        (sheet + 0.5 * (low + high)[:, None] * inward)[:, 0],
    )
    mid_x = np.clip(mid_x, 0.0, CELL_MM)
    expected = target(mid_x, case)
    tolerance = np.maximum(TOLERANCE_ABS_MM, TOLERANCE_REL * expected)
    error = wall - expected
    ratio = np.abs(error) / tolerance
    return {
        "samples": int(len(wall)),
        "min_mm": float(np.min(wall)),
        "mean_mm": float(np.mean(wall)),
        "max_mm": float(np.max(wall)),
        "max_abs_error_mm": float(np.max(np.abs(error))),
        "rms_error_mm": float(np.sqrt(np.mean(error * error))),
        "max_error_over_tolerance": float(np.max(ratio)),
        "failures": int(np.count_nonzero(ratio > 1.0)),
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    package = Path(__file__).resolve().parent
    parser.add_argument("--verify-out", type=Path, default=package / "out" / "verify-a")
    parser.add_argument("--direct-out", type=Path, default=package / "out" / "verify-direct")
    parser.add_argument("--json-out", type=Path, default=None)
    args = parser.parse_args()

    verification = json.loads(
        (args.verify_out / "verification.json").read_text(encoding="utf-8")
    )
    comparison: dict[str, object] = {
        "candidates": {
            "candidate_1_exact_field": {},
            "candidate_2_offset_fit_trim": {
                "status": "rejected before full B-rep build",
                "reason": (
                    "offset of a polynomial B-spline is not polynomial and needs "
                    "self-intersection trimming; sampling step retained in candidate 3"
                ),
            },
            "candidate_3_hybrid_fitted_brep": {},
        }
    }
    mid = project_mid_surface(PROBE_SEED, PROBE_SAMPLES)
    for case in ("const", "linear"):
        exact = wall_error(mid, case)
        comparison["candidates"]["candidate_1_exact_field"][case] = exact
        hybrid_csv = csv_stats(args.verify_out / f"{case}_thickness.csv")
        hybrid = {
            **hybrid_csv,
            "skin_residual_mm": verification["prototype"][case]["fit"]["skin_residual_mm"],
            "freecad_ok": verification["freecad"][f"experiments/p2-00-thickness/out/verify-a/{case}.step"]["ok"],
            "step_sha256": verification["hashes"][case]["step_sha256"],
            "stl_sha256": verification["hashes"][case]["stl_sha256"],
        }
        comparison["candidates"]["candidate_3_hybrid_fitted_brep"][case] = hybrid
    direct = csv_stats(args.direct_out / "linear_thickness.csv")
    comparison["candidates"]["candidate_3_hybrid_fitted_brep"]["linear_direct_comparison"] = {
        "candidate_1_direct_brep": {
            **direct,
            "skin_residual_mm": verification["prototype_direct_linear"]["fit"]["skin_residual_mm"],
            "step_sha256": verification["prototype_direct_linear"]["step"]["sha256"],
        },
        "candidate_3_hybrid_brep": comparison["candidates"]["candidate_3_hybrid_fitted_brep"]["linear"],
    }
    comparison["curvature_feasibility"] = verification["curvature"]
    print(json.dumps(comparison, indent=2, sort_keys=True))
    output = args.json_out or (args.verify_out / "comparison.json")
    output.write_text(
        json.dumps(comparison, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
        newline="\n",
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
