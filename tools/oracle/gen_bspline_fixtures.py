# SPDX-License-Identifier: Apache-2.0
"""Generate B-spline reference fixtures with SciPy. Dev-only, never shipped.

Run from the repository root:
    python tools/oracle/gen_bspline_fixtures.py
Writes crates/tpms-fit/tests/fixtures/bspline_scipy.json
"""
import json
from pathlib import Path

import numpy as np
import scipy
from scipy.interpolate import BSpline

SEED = 20261214
rng = np.random.default_rng(SEED)


def make_case(degree: int, n_ctrl: int, repeated: bool) -> dict:
    """One random clamped spline on [0, 1] with 3D control points."""
    n_interior = n_ctrl - degree - 1
    interior = np.sort(rng.uniform(0.05, 0.95, n_interior))
    if repeated and n_interior >= 2:
        interior[1] = interior[0]  # a knot of multiplicity 2 (always <= degree here)
    knots = np.concatenate([np.zeros(degree + 1), interior, np.ones(degree + 1)])
    control_points = rng.uniform(-10.0, 10.0, (n_ctrl, 3))
    spline = BSpline(knots, control_points, degree)
    random_u = rng.uniform(0.0, 1.0, 200)  # almost surely not on a knot
    value_u = np.unique(np.concatenate([[0.0, 1.0], interior, random_u]))
    case = {
        "degree": degree,
        "knots": knots.tolist(),
        "control_points": control_points.tolist(),
        "value_u": value_u.tolist(),
        "value": spline(value_u).tolist(),
        # SciPy 1.18.1's BSpline.derivative() rejects repeated interior knots
        # (FITPACK splder), while BSpline.__call__(u, nu=k) evaluates the same
        # derivatives directly and supports repeated knots.
        "deriv_u": random_u.tolist(),  # derivatives are checked away from knots
        "d1": spline(random_u, nu=1).tolist(),
    }
    if degree >= 2:
        case["d2"] = spline(random_u, nu=2).tolist()
    return case


cases = []
for degree in (1, 2, 3, 4, 5):
    for n_ctrl in (degree + 1, degree + 4, degree + 12):
        cases.append(make_case(degree, n_ctrl, repeated=False))
        if n_ctrl - degree - 1 >= 2:
            cases.append(make_case(degree, n_ctrl, repeated=True))
out = Path("crates/tpms-fit/tests/fixtures/bspline_scipy.json")
out.parent.mkdir(parents=True, exist_ok=True)
out.write_text(
    json.dumps(
        {
            "generator": "scipy",
            "scipy": scipy.__version__,
            "numpy": np.__version__,
            "seed": SEED,
            "cases": cases,
        },
        indent=1,
    )
)
print(f"wrote {len(cases)} cases to {out}")
