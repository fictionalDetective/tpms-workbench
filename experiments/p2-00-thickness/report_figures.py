# SPDX-License-Identifier: Apache-2.0
"""Generate the P2-00 report figures from the verification run output.

Run after verify.py:

    python experiments/p2-00-thickness/report_figures.py

Writes docs/reports/p2-00/thickness-error-map.png, wall-section.png and
curvature-feasibility.png.
"""

from __future__ import annotations

import argparse
import csv
import json
import sys
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np

import compare
import verify


def load_csv(path: Path) -> dict[str, np.ndarray]:
    columns: dict[str, list[float]] = {
        "x": [],
        "y": [],
        "z": [],
        "error": [],
        "wall": [],
        "mid_x": [],
        "target": [],
        "tolerance": [],
    }
    with path.open(encoding="utf-8", newline="") as handle:
        for row in csv.DictReader(handle):
            columns["x"].append(float(row["x_mm"]))
            columns["y"].append(float(row["y_mm"]))
            columns["z"].append(float(row["z_mm"]))
            columns["error"].append(float(row["error_mm"]))
            columns["wall"].append(float(row["wall_mm"]))
            columns["mid_x"].append(float(row["mid_x_mm"]))
            columns["target"].append(float(row["target_mm"]))
            columns["tolerance"].append(float(row["tolerance_mm"]))
    return {key: np.asarray(value) for key, value in columns.items()}


def thickness_error_map(csv_dir: Path, out_path: Path, verification: dict[str, object]) -> None:
    fig = plt.figure(figsize=(12.5, 9.0))
    for row, case in enumerate(("const", "linear")):
        data = load_csv(csv_dir / f"{case}_thickness.csv")
        error = data["error"]
        limit = 0.005 if case == "linear" else 0.0035
        ax3d = fig.add_subplot(2, 2, row * 2 + 1, projection="3d")
        scatter = ax3d.scatter(
            data["x"],
            data["y"],
            data["z"],
            c=error,
            cmap="coolwarm",
            vmin=-limit,
            vmax=limit,
            s=1.6,
            alpha=0.55,
            linewidths=0,
        )
        ax3d.set_xlabel("x (mm)")
        ax3d.set_ylabel("y (mm)")
        ax3d.set_zlabel("z (mm)")
        ax3d.set_xlim(0.0, 10.0)
        ax3d.set_ylim(0.0, 10.0)
        ax3d.set_zlim(0.0, 10.0)
        ax3d.view_init(elev=24.0, azim=-58.0)
        ax3d.set_box_aspect((1.0, 1.0, 1.0))
        stats = verification["csv"][case]
        if case == "const":
            title = "const: wall error map, target 0.30 mm"
        else:
            title = "linear: wall error map, target 0.20 + 0.02x mm"
        ax3d.set_title(title, fontsize=10)
        colorbar = fig.colorbar(scatter, ax=ax3d, shrink=0.68, pad=0.08)
        colorbar.set_label("wall error (mm)")

        ax = fig.add_subplot(2, 2, row * 2 + 2)
        ax.scatter(data["mid_x"], error, s=5, alpha=0.35, color="#2b6cb0", linewidths=0)
        ax.axhline(0.0, color="black", linewidth=0.7)
        tolerance = float(np.max(data["tolerance"]))
        ax.axhline(tolerance, color="#c53030", linestyle="--", linewidth=1.0)
        ax.axhline(-tolerance, color="#c53030", linestyle="--", linewidth=1.0)
        ax.set_xlim(0.0, 10.0)
        ax.set_ylim(-0.022, 0.022)
        ax.set_xlabel("mid-surface x (mm)")
        ax.set_ylabel("wall error (mm)")
        ax.grid(True, alpha=0.25)
        ax.set_title(
            f"{case}: max |err| {stats['max_abs_error_mm']:.5f} mm, "
            f"RMS {stats['rms_error_mm']:.5f} mm (band +/-{tolerance:.2f} mm)",
            fontsize=8.5,
        )
    fig.suptitle(
        "P2-00 true-thickness shell: signed normal-wall error at 9,408 B-rep skin samples",
        fontsize=12,
    )
    fig.tight_layout(rect=(0.0, 0.0, 1.0, 0.96))
    fig.savefig(out_path)
    plt.close(fig)


def wall_section(out_path: Path) -> None:
    full_x = np.linspace(0.0, verify.CELL_MM, 1000)
    full_y = np.linspace(0.0, verify.CELL_MM, 1000)
    zoom_x = np.linspace(2.0, 3.0, 700)
    zoom_y = np.linspace(0.75, 1.75, 700)
    fig, axes = plt.subplots(2, 2, figsize=(11.5, 10.0))
    z_plane = 5.0
    for column, case in enumerate(("const", "linear")):
        for row, (x_values, y_values, label) in enumerate(
            ((full_x, full_y, "full cell"), (zoom_x, zoom_y, "zoom near x=2.5, y=1.25"))
        ):
            x_grid, y_grid = np.meshgrid(x_values, y_values)
            points = np.stack(
                [x_grid, y_grid, np.full_like(x_grid, z_plane)], axis=-1
            )
            f, _, _ = compare.evaluate(points)
            g, _ = compare.shell_value(points, case)
            ax = axes[row, column]
            solid = (g <= 0.0).astype(np.float64)
            ax.contourf(
                x_grid,
                y_grid,
                solid,
                levels=[0.5, 1.5],
                colors=["#1f4e79"],
                antialiased=False,
            )
            ax.contour(
                x_grid,
                y_grid,
                f,
                levels=[0.0],
                colors=["#f6ad55"],
                linewidths=0.9,
            )
            ax.set_aspect("equal")
            if row == 0:
                ax.set_xlim(0.0, 10.0)
                ax.set_ylim(0.0, 10.0)
                target_label = "t = 0.30 mm" if case == "const" else "t(x) = 0.20..0.40 mm"
                ax.set_title(f"{case} cross-section z = 5 mm, {target_label}")
            else:
                ax.set_xlim(2.0, 3.0)
                ax.set_ylim(0.75, 1.75)
                ax.set_title(f"{case} wall zoom ({label})")
            ax.set_xlabel("x (mm)")
            ax.set_ylabel("y (mm)")
            ax.text(
                0.02,
                0.97,
                "blue: true-thickness shell {g <= 0}\norange: mid-surface f = 0",
                transform=ax.transAxes,
                va="top",
                ha="left",
                fontsize=8,
                color="black",
                bbox={"facecolor": "white", "alpha": 0.8, "edgecolor": "none", "pad": 2},
            )
    fig.suptitle(
        "P2-00 wall section on z = 5 mm: shell thickness is the physical normal wall, "
        "not apparent slice width",
        fontsize=12,
    )
    fig.tight_layout(rect=(0.0, 0.0, 1.0, 0.96))
    fig.savefig(out_path)
    plt.close(fig)


def curvature_feasibility(out_path: Path, verification: dict[str, object]) -> None:
    curvature = verification["curvature"]
    maximum, converged = verify.curvature_distribution(
        verify.CURVATURE_SEED, verify.CURVATURE_SAMPLES
    )
    fig, (left, right) = plt.subplots(1, 2, figsize=(11.5, 4.6))
    left.hist(maximum, bins=70, color="#2b6cb0", alpha=0.85)
    left.axvline(
        curvature["kappa_max_per_mm"],
        color="#c53030",
        linestyle="--",
        linewidth=1.2,
        label=f"sampled max {curvature['kappa_max_per_mm']:.4f} 1/mm",
    )
    left.set_xlabel("max |principal curvature| on gyroid mid-surface (1/mm)")
    left.set_ylabel("samples")
    left.set_title(f"Sampled curvature, {converged} projected points, seed {verify.CURVATURE_SEED}")
    left.legend(fontsize=8)
    left.grid(True, alpha=0.25)

    tested_low = verify.LINEAR_T0_MM
    tested_high = verify.LINEAR_T1_MM
    limit = curvature["max_symmetric_thickness_mm"]
    radius = curvature["min_radius_of_curvature_mm"]
    right.barh(
        [1.0],
        [tested_high - tested_low],
        left=[tested_low],
        height=0.35,
        color="#2f855a",
        label=f"tested symmetric t = {tested_low:.1f}..{tested_high:.1f} mm",
    )
    right.axvline(
        limit,
        color="#c53030",
        linestyle="--",
        linewidth=1.5,
        label=f"sampled curvature limit t < {limit:.3f} mm",
    )
    right.set_yticks([1.0])
    right.set_yticklabels(["P2-00 cases"])
    right.set_xlim(0.0, max(4.0, limit * 1.12))
    right.set_xlabel("symmetric wall thickness t (mm)")
    right.set_title(
        f"Feasible: R_min = {radius:.3f} mm, target h <= 0.20 mm", fontsize=10
    )
    right.legend(fontsize=8, loc="center right")
    right.grid(True, axis="x", alpha=0.25)
    fig.suptitle(
        "P2-00 self-intersection check: curvature feasibility and non-vanishing shell gradient",
        fontsize=12,
    )
    fig.tight_layout(rect=(0.0, 0.0, 1.0, 0.94))
    fig.savefig(out_path)
    plt.close(fig)


def main() -> int:
    parser = argparse.ArgumentParser()
    package = Path(__file__).resolve().parent
    parser.add_argument("--verify-out", type=Path, default=package / "out" / "verify-a")
    parser.add_argument(
        "--report-out", type=Path, default=package.parents[1] / "docs" / "reports" / "p2-00"
    )
    args = parser.parse_args()
    args.report_out.mkdir(parents=True, exist_ok=True)
    verification = json.loads(
        (args.verify_out / "verification.json").read_text(encoding="utf-8")
    )
    thickness_error_map(
        args.verify_out, args.report_out / "thickness-error-map.png", verification
    )
    wall_section(args.report_out / "wall-section.png")
    curvature_feasibility(
        args.report_out / "curvature-feasibility.png", verification
    )
    for name in (
        "thickness-error-map.png",
        "wall-section.png",
        "curvature-feasibility.png",
    ):
        path = args.report_out / name
        print(f"wrote {path} ({path.stat().st_size} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
