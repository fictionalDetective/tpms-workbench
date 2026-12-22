# SPDX-License-Identifier: Apache-2.0
"""Generate P1-12 curve-fit reference fixtures with SciPy. Dev-only, never shipped.

Run from the repository root:
    python tools/oracle/gen_fit_fixtures.py
Writes crates/tpms-fit/tests/fixtures/fit_scipy.json
"""

import json
import math
from pathlib import Path

import numpy as np
import scipy
from scipy.interpolate import BSpline

SEED = 20261222
rng = np.random.default_rng(SEED)


def placement_knots(degree: int, n_ctrl: int, parameters: np.ndarray) -> np.ndarray:
    """A8 parameter-count-spaced clamped knots on [0, 1]."""
    count = len(parameters)
    spans = n_ctrl - degree
    knots = np.zeros(n_ctrl + degree + 1)
    knots[n_ctrl:] = 1.0
    for j in range(1, spans):
        idx = (j * count) // spans
        knots[degree + j] = parameters[idx]
    return knots


def chord_parameters(points: np.ndarray, centripetal: bool) -> np.ndarray:
    diffs = np.diff(points, axis=0)
    chords = np.sqrt(np.sum(diffs * diffs, axis=1))
    weights = np.sqrt(chords) if centripetal else chords
    total = float(np.sum(weights))
    parameters = [0.0]
    acc = 0.0
    for weight in weights[:-1]:
        acc += float(weight)
        parameters.append(acc / total)
    parameters.append(1.0)
    return np.array(parameters)


def dense_fit(
    points: np.ndarray, degree: int, n_ctrl: int, knots: np.ndarray, parameters: np.ndarray
) -> np.ndarray:
    """Endpoint-constrained dense least squares using SciPy basis evaluation."""
    basis = BSpline(knots, np.eye(n_ctrl), degree)(parameters)
    rhs = points - np.outer(basis[:, 0], points[0]) - np.outer(basis[:, -1], points[-1])
    interior, *_ = np.linalg.lstsq(basis[:, 1:-1], rhs, rcond=None)
    ctrl = np.zeros((n_ctrl, 3))
    ctrl[0] = points[0]
    ctrl[-1] = points[-1]
    ctrl[1:-1] = interior
    return ctrl


def uneven_parameters(count: int) -> np.ndarray:
    """Strictly increasing parameters with uneven physical spacing."""
    raw = np.sort(rng.uniform(0.0, 1.0, count - 2))
    return np.concatenate([[0.0], raw, [1.0]])


cases = []


def add_case(
    name: str,
    degree: int,
    n_ctrl: int,
    n_points: int,
    centripetal: bool,
    point_fn,
) -> None:
    t = uneven_parameters(n_points)
    points = np.array([point_fn(float(value)) for value in t])
    parameters = chord_parameters(points, centripetal)
    knots = placement_knots(degree, n_ctrl, parameters)
    ctrl = dense_fit(points, degree, n_ctrl, knots, parameters)
    cases.append(
        {
            "name": name,
            "degree": degree,
            "n_ctrl": n_ctrl,
            "parameterization": "centripetal" if centripetal else "chord_length",
            "points": points.tolist(),
            "parameters": parameters.tolist(),
            "knots": knots.tolist(),
            "control_points": ctrl.tolist(),
        }
    )


def circle_x_const(t: float):
    angle = 0.35 + 5.4 * t
    return [2.5, 3.0 * math.cos(angle), 3.0 * math.sin(angle)]


def gyroid_like(t: float):
    angle = 0.2 + 6.0 * t
    return [
        1.2 * math.cos(angle),
        0.8 * math.sin(angle) + 0.15 * math.sin(3.0 * angle),
        0.9 * t + 0.25 * math.cos(2.0 * angle),
    ]


def sharp_turn(t: float):
    angle = 0.1 + 6.8 * t
    bend = math.exp(-18.0 * (t - 0.45) ** 2)
    return [
        math.cos(angle) + 0.45 * bend,
        math.sin(angle) + 0.35 * bend,
        math.sin(2.0 * angle) - 0.3 * bend,
    ]


def tilted_plane(t: float):
    u = 4.6 * t + 0.2
    # Points lie on 2*x - y + 2*z = 1.
    x = math.cos(u)
    y = 0.8 * math.sin(2.0 * u)
    z = (1.0 - 2.0 * x + y) / 2.0
    return [x + 1.5, y - 0.7, z + 0.3]


def line_segment(t: float):
    return [0.4 + 4.0 * t, -1.2 + 2.5 * t, 0.7 - 1.5 * t]


add_case("linear_arc_chord", 1, 8, 17, False, line_segment)
add_case("quadratic_tilted_plane_chord", 2, 8, 29, False, tilted_plane)
add_case("cubic_circle_xconst_chord", 3, 10, 41, False, circle_x_const)
add_case("quartic_sharp_turn_centripetal", 4, 10, 37, True, sharp_turn)
add_case("quintic_gyroid_chord", 5, 12, 51, False, gyroid_like)

out = Path("crates/tpms-fit/tests/fixtures/fit_scipy.json")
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
