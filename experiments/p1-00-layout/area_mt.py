# SPDX-License-Identifier: Apache-2.0
"""Independent area check: linear marching-tetrahedra area of f=0 on the torus.

Each cube of the N^3 periodic grid is split into the 6 Kuhn tetrahedra; on each
tetrahedron the level set of the piecewise-linear interpolant is a triangle or
a quad whose vertices are linear interpolation points on the tet edges. The
sum of the triangle areas converges to the smooth gyroid area as N grows.
No value from the patch pipeline is used here.
"""
from __future__ import annotations

import itertools
import sys

import numpy as np

import prototype as P

EDGES = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]
PERMS = list(itertools.permutations(range(3)))


def _tet_corner_offsets(perm: tuple[int, int, int]) -> np.ndarray:
    offs = np.zeros((4, 3), dtype=int)
    offs[1, perm[0]] = 1
    offs[2, [perm[0], perm[1]]] = 1
    offs[3] = 1
    return offs


def area_mt(n: int) -> float:
    t = np.arange(n) / n
    h = 1.0 / n
    X, Y, Z = np.meshgrid(t, t, t, indexing="ij")
    field = P.field_vec(np.stack([X, Y, Z], axis=-1))
    total = 0.0
    for perm in PERMS:
        offs = _tet_corner_offsets(perm).astype(float)
        vals = np.stack([np.roll(field, shift=tuple(-o), axis=(0, 1, 2)) for o in offs.astype(int)], axis=-1)
        neg = vals < 0.0
        k = neg.sum(axis=-1)

        def tri_area(single_idx: np.ndarray, single_corner: np.ndarray, values: np.ndarray) -> float:
            others = np.array([[o for o in range(4) if o != s] for s in single_corner])
            idx = np.arange(len(single_corner))
            p = np.zeros((len(single_corner), 3, 3))
            for j in range(3):
                a = single_corner
                b = others[:, j]
                va = values[idx, a]
                vb = values[idx, b]
                w = va / (va - vb)
                p[:, j, :] = offs[a] + w[:, None] * (offs[b] - offs[a])
            return float(np.linalg.norm(0.5 * np.cross(p[:, 1] - p[:, 0], p[:, 2] - p[:, 0]), axis=-1).sum())

        m1 = k == 1
        if m1.any():
            neg_idx = np.argmax(neg, axis=-1)[m1]
            total += tri_area(np.arange(len(neg_idx)), neg_idx, vals[m1])
        m3 = k == 3
        if m3.any():
            pos_idx = np.argmin(neg, axis=-1)[m3]
            total += tri_area(np.arange(len(pos_idx)), pos_idx, vals[m3])
        m2 = k == 2
        if m2.any():
            vv = vals[m2]
            nn = neg[m2]
            idx = np.arange(vv.shape[0])
            p = np.zeros((vv.shape[0], 4, 3))
            for e_i, (a, b) in enumerate(EDGES):
                crossing = nn[:, a] != nn[:, b]
                if not crossing.any():
                    continue
                va = vv[crossing, a]
                vb = vv[crossing, b]
                w = va / (va - vb)
                pts = offs[a] + w[:, None] * (offs[b] - offs[a])
                # store at the slot equal to the number of crossing edges so far for each row
                before = np.zeros_like(crossing, dtype=int)
                for e2, (a2, b2) in enumerate(EDGES[:e_i]):
                    before += (nn[:, a2] != nn[:, b2]).astype(int)
                rows = idx[crossing]
                p[rows, before[crossing]] = pts
            assert np.isfinite(p).all(), "missing quad vertex"
            c = p.mean(axis=1)
            nrm = np.cross(p[:, 1] - p[:, 0], p[:, 2] - p[:, 0])
            e1 = p[:, 0] - c
            e1 = e1 / np.linalg.norm(e1, axis=1, keepdims=True)
            e2 = np.cross(nrm, e1)
            rel = p - c[:, None, :]
            ang = np.arctan2(np.einsum("mki,mi->mk", rel, e2), np.einsum("mki,mi->mk", rel, e1))
            order = np.argsort(ang, axis=1)
            q = np.take_along_axis(p, order[:, :, None], axis=1)
            a1 = 0.5 * np.cross(q[:, 1] - q[:, 0], q[:, 2] - q[:, 0])
            a2 = 0.5 * np.cross(q[:, 2] - q[:, 0], q[:, 3] - q[:, 0])
            total += float(np.linalg.norm(a1, axis=-1).sum() + np.linalg.norm(a2, axis=-1).sum())
    return total * h * h


def main() -> int:
    vals = {}
    for n in (24, 48, 64):
        vals[n] = area_mt(n)
        print(f"marching-tetrahedra area N={n}: {vals[n]:.6f}")
    # Richardson extrapolation in h^2 from the two finest grids
    extra = (vals[64] * 64**2 - vals[48] * 48**2) / (64**2 - 48**2)
    print(f"O(h^2) extrapolation from N=48,64: {extra:.6f}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
