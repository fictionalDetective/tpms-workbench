# SPDX-License-Identifier: Apache-2.0
"""P1-00 quick exploration: section curves of the gyroid on the cut planes."""
from __future__ import annotations

import itertools
import math
import sys
from pathlib import Path

import numpy as np

TAU = 2.0 * math.pi
OUT = Path(__file__).resolve().parent / "out"
OUT.mkdir(exist_ok=True)


def gyroid(x, y, z):
    X, Y, Z = TAU * np.asarray(x), TAU * np.asarray(y), TAU * np.asarray(z)
    return np.sin(X) * np.cos(Y) + np.sin(Y) * np.cos(Z) + np.sin(Z) * np.cos(X)


def main() -> None:
    import matplotlib

    matplotlib.use("Agg")
    import matplotlib.pyplot as plt

    planes = [("x", v) for v in (0.0, 0.5, 1.0)]
    planes += [("y", v) for v in (0.0, 0.5, 1.0)]
    planes += [("z", v) for v in (0.0, 0.5, 1.0)]

    n = 500
    a = np.linspace(0.0, 1.0, n)
    A, B = np.meshgrid(a, a, indexing="ij")

    fig, axes = plt.subplots(3, 3, figsize=(15, 15))
    for ax, (axis, value) in zip(axes.flat, planes, strict=True):
        if axis == "x":
            G = gyroid(value, A, B)
        elif axis == "y":
            G = gyroid(A, value, B)
        else:
            G = gyroid(A, B, value)
        cs = ax.contour(A, B, G, levels=[0.0], colors="black", linewidths=1.2)
        ax.set_title(f"{axis} = {value}")
        ax.set_aspect("equal")
        ax.set_xlim(0, 1)
        ax.set_ylim(0, 1)
        paths = cs.allsegs[0]
        closed = sum(1 for p in paths if np.hypot(*(p[0] - p[-1])) < 1e-6)
        print(f"plane {axis}={value}: {len(paths)} arcs/loops, {closed} closed-looking, "
              f"endpoints match-domain ~{sum(1 for p in paths if all(abs(c) < 1e-9 or abs(c-1) < 1e-9 for c in p[0][:2]))}")
    fig.tight_layout()
    fig.savefig(OUT / "explore_sections.png", dpi=90)

    # intersection lines of pairs of cut planes
    values = (0.0, 0.5, 1.0)
    lines = []
    for axis in ("x", "y", "z"):
        others = [o for o in ("x", "y", "z") if o != axis]
        for (o1, v1), (o2, v2) in itertools.product(itertools.product(others, values), repeat=2):
            if o1 >= o2:
                continue
            lines.append(((o1, v1), (o2, v2)))
    print(f"\n{len(lines)} intersection lines")
    for (o1, v1), (o2, v2) in lines:
        t = np.linspace(0.0, 1.0, 20001)
        coords = {}
        for name, val in ((o1, v1), (o2, v2)):
            coords[name] = np.full_like(t, val)
        coords[({"x", "y", "z"} - {o1, o2}).pop()] = t
        vals = gyroid(coords["x"], coords["y"], coords["z"])
        sign_changes = np.where(np.sign(vals[:-1]) * np.sign(vals[1:]) <= 0)[0]
        roots = [float(t[i]) for i in sign_changes]
        eps_roots = []
        for r in roots:
            if not eps_roots or abs(r - eps_roots[-1]) > 1e-3:
                eps_roots.append(r)
        print(f"  {o1}={v1} & {o2}={v2}: roots t = {['%.6f' % r for r in eps_roots]}")


if __name__ == "__main__":
    sys.exit(main())
