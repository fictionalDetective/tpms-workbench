# SPDX-License-Identifier: Apache-2.0
"""P1-00 layout experiment, stage 1: field, section-curve tracer, graph, faces.

Throwaway prototype (Python + NumPy); never merged into the product.

Question: does the "section curves on coordinate planes + n-gon split +
Coons-Newton patches" layout work for one gyroid unit cell (L=1, c=0)?
The prototype works on the periodic cell (the unit torus [0,1)^3):

  1. The cut planes are x,y,z in {0, 0.5}. Their intersection with the gyroid
     f=0 is traced plane by plane (predictor-corrector, torus coordinates).
  2. Vertices are the 2x2x2 grid {0,0.5}^3 (all on f=0); edges are the traced
     arcs between them; the surface graph is embedded with a rotation system
     built from the surface normal and the edge tangents at each vertex.
  3. Faces are the cycles of the rotation system. Result: V=8, E=24, F=8
     hexagons, V-E+F=-8, i.e. the genus-5 gyroid surface of the unit cell.

Stage 2 (n-gon split, Coons-Newton patches, fold checks, plots) is layout.py.
"""
from __future__ import annotations

import math
import sys
from dataclasses import dataclass
from pathlib import Path

import numpy as np

TAU = 2.0 * math.pi
C_LEVEL = 0.0
OUT = Path(__file__).resolve().parent / "out"
OUT.mkdir(exist_ok=True)

# Tolerances (guide 18.2), cell units L = 1.
NEWTON_TOL = 1e-12
MIN_GRAD_PHASE = 1e-6
MIN_GRAD_NORM = MIN_GRAD_PHASE / TAU


# ---------------------------------------------------------------------------
# Field and gradient (phase coordinates X = 2*pi*x)
# ---------------------------------------------------------------------------

def field_vec(p: np.ndarray) -> np.ndarray:
    """Vectorised field on an (..., 3) array."""
    x, y, z = TAU * p[..., 0], TAU * p[..., 1], TAU * p[..., 2]
    return np.sin(x) * np.cos(y) + np.sin(y) * np.cos(z) + np.sin(z) * np.cos(x) - C_LEVEL


def grad(p: np.ndarray) -> np.ndarray:
    x, y, z = (TAU * p[0], TAU * p[1], TAU * p[2])
    gx = math.cos(x) * math.cos(y) - math.sin(z) * math.sin(x)
    gy = -math.sin(x) * math.sin(y) + math.cos(y) * math.cos(z)
    gz = -math.sin(y) * math.sin(z) + math.cos(z) * math.cos(x)
    return TAU * np.array([gx, gy, gz])


# Plane parameterisation: uv -> 3D on torus, basis vectors e_u, e_v.
AXES = ("x", "y", "z")


def plane_to_xyz(axis: int, value: float, uv) -> np.ndarray:
    u, v = uv[..., 0], uv[..., 1]
    if axis == 0:
        return np.stack([np.full_like(u, value), u, v], axis=-1)
    if axis == 1:
        return np.stack([u, np.full_like(u, value), v], axis=-1)
    return np.stack([u, v, np.full_like(u, value)], axis=-1)


def plane_basis(axis: int) -> tuple[np.ndarray, np.ndarray]:
    if axis == 0:
        return np.array([0.0, 1.0, 0.0]), np.array([0.0, 0.0, 1.0])
    if axis == 1:
        return np.array([1.0, 0.0, 0.0]), np.array([0.0, 0.0, 1.0])
    return np.array([1.0, 0.0, 0.0]), np.array([0.0, 1.0, 0.0])


def plane_g_grad(axis: int, value: float, uv: np.ndarray) -> tuple[float, np.ndarray]:
    p = plane_to_xyz(axis, value, uv)
    g = field_vec(p)
    G3 = grad(np.array([p[0], p[1], p[2]]))
    if axis == 0:
        G2 = np.array([G3[1], G3[2]])
    elif axis == 1:
        G2 = np.array([G3[0], G3[2]])
    else:
        G2 = np.array([G3[0], G3[1]])
    return float(g), G2


def wrap_delta(a: np.ndarray) -> np.ndarray:
    """Shortest periodic difference on the unit torus."""
    return (a + 0.5) % 1.0 - 0.5


# ---------------------------------------------------------------------------
# Vertices and arcs
# ---------------------------------------------------------------------------

def vertex_id(ix: int, iy: int, iz: int) -> int:
    return 4 * ix + 2 * iy + iz


def vertex_coords(vid: int) -> np.ndarray:
    ix, iy, iz = (vid >> 2) & 1, (vid >> 1) & 1, vid & 1
    return np.array([0.5 * ix, 0.5 * iy, 0.5 * iz])


def plane_vertices(axis: int, value: float) -> list[tuple[int, np.ndarray]]:
    """Vertices on a cut plane: their global id and plane (u, v)."""
    out = []
    for vid in range(8):
        c = vertex_coords(vid)
        if abs(c[axis] - value) < 1e-12:
            if axis == 0:
                out.append((vid, np.array([c[1], c[2]])))
            elif axis == 1:
                out.append((vid, np.array([c[0], c[2]])))
            else:
                out.append((vid, np.array([c[0], c[1]])))
    return out


def germ_tangent(axis: int, value: float, uv: np.ndarray, sign: int) -> np.ndarray:
    _, G2 = plane_g_grad(axis, value, uv)
    t = np.array([-G2[1], G2[0]]) / np.linalg.norm(G2)
    t = sign * t
    eu, ev = plane_basis(axis)
    return eu * t[0] + ev * t[1]


def vertex_on_segment(p: np.ndarray, q: np.ndarray, verts_uv: list[np.ndarray]):
    """If the chord p->q (unwrapped uv) passes a vertex image, return it.

    The tracer moves in tiny steps on the torus. The chord between two
    consecutive points passes within O(h^2 * curvature) of the true curve, so a
    vertex lying on the curve is found as a vertex whose image is within a
    tight distance of the chord. This detects the arrival exactly, instead of
    hoping a sample lands within a sphere around the vertex.
    """
    d = q - p
    l2 = float(d @ d)
    if l2 <= 0.0:
        return None
    for vi, vuv in enumerate(verts_uv):
        base = p + wrap_delta(vuv - p)
        t = float(np.dot(base - p, d)) / l2
        if t <= 1e-9 or t >= 1.0 - 1e-9:
            continue
        closest = p + t * d
        if float(np.linalg.norm(closest - base)) < 1e-7:
            return vi, base
    return None


def trace_arc(axis: int, value: float, start_uv: np.ndarray, sign: int,
              verts_uv: list[np.ndarray], max_steps: int = 40000):
    """Trace one arc on the torus plane from a vertex germ to the next vertex."""
    _, G2 = plane_g_grad(axis, value, start_uv)
    t2 = sign * np.array([-G2[1], G2[0]]) / np.linalg.norm(G2)
    p = start_uv.copy()
    pts = [p.copy()]
    arclen = 0.0
    h = 0.004
    for _ in range(max_steps):
        q = p + h * t2
        for _ in range(12):
            g, G = plane_g_grad(axis, value, q)
            nG = np.linalg.norm(G)
            if nG < MIN_GRAD_NORM * 0.01:
                raise RuntimeError("gradient collapsed during trace")
            if abs(g) / nG < 1e-14:
                break
            q = q - g * G / (nG * nG)
        g, G = plane_g_grad(axis, value, q)
        nG = np.linalg.norm(G)
        residual = abs(g) / nG
        if residual > 1e-10 or nG < MIN_GRAD_NORM:
            raise RuntimeError(f"correction failed: residual {residual:.3e}, |G| {nG:.3e}")
        ds = float(np.linalg.norm(q - p))
        arclen += ds
        hit = vertex_on_segment(p, q, verts_uv)
        if hit is not None:
            end_vi, base_uv = hit
            pts.append(base_uv.copy())
            # Incoming tangent in 2D: the continuous tangent is t2 rotated to
            # the vertex; the germ pointing back along the arc is its negative.
            _, G0 = plane_g_grad(axis, value, base_uv % 1.0)
            t_canon = np.array([-G0[1], G0[0]]) / np.linalg.norm(G0)
            arrive = 1.0 if float(np.dot(t2, t_canon)) > 0 else -1.0
            end_sign = -1 if arrive > 0 else 1
            return np.array(pts), end_vi, base_uv, end_sign, arclen
        # Giordano style adaptive step: shrink near a vertex, follow curvature.
        nearest = min(float(np.linalg.norm(wrap_delta(q - vuv))) for vuv in verts_uv)
        t_new = np.array([-G[1], G[0]]) / nG
        if np.dot(t_new, t2) < 0:
            t_new = -t_new
        if nearest < 0.02:
            h = max(min(h, nearest * 0.35 + 1e-6), 2e-5)
        else:
            turn = math.acos(max(-1.0, min(1.0, float(np.dot(t2, t_new)))))
            curv = turn / max(ds, 1e-12)
            h_curv = 0.03 / max(curv, 1e-6)
            h = float(np.clip(0.7 * h + 0.3 * h_curv, 2e-4, 0.02))
        p = q
        t2 = t_new
        pts.append(p.copy())
        if arclen > 4.0:
            raise RuntimeError("arc did not close/terminate")
    raise RuntimeError("trace exceeded max steps")


@dataclass
class Edge:
    eid: int
    axis: int
    value: float
    v0: int
    v1: int
    points_uv: np.ndarray  # unwrapped (k, 2) from v0's image to v1's image
    germ0_sign: int
    germ1_sign: int
    tangent0: np.ndarray  # 3D unit tangent leaving v0 along the edge
    tangent1: np.ndarray  # 3D unit tangent leaving v1 along the edge (towards v0)
    length: float


def build_graph(planes: list[tuple[int, float]]):
    edges: list[Edge] = []
    for axis, value in planes:
        verts = plane_vertices(axis, value)
        verts_uv = [uv for _, uv in verts]
        visited: set[tuple[int, int]] = set()
        for vi, (vid, uv) in enumerate(verts):
            for sign in (1, -1):
                if (vi, sign) in visited:
                    continue
                pts, end_vi, base_uv, end_sign, length = trace_arc(
                    axis, value, uv, sign, verts_uv)
                visited.add((vi, sign))
                visited.add((end_vi, end_sign))
                t0 = germ_tangent(axis, value, uv, sign)
                t1 = germ_tangent(axis, value, verts_uv[end_vi], end_sign)
                edges.append(Edge(
                    eid=len(edges), axis=axis, value=value,
                    v0=vid, v1=verts[end_vi][0], points_uv=pts,
                    germ0_sign=sign, germ1_sign=end_sign,
                    tangent0=t0, tangent1=t1, length=length,
                ))
        assert len(visited) == 8, f"plane {AXES[axis]}={value}: visited {len(visited)} of 8 germs"
    return edges


# ---------------------------------------------------------------------------
# Rotation system and faces
# ---------------------------------------------------------------------------

def build_rotation_system(edges: list[Edge]):
    # dart = (eid, end) where end=0 starts at edge.v0, end=1 starts at edge.v1
    darts_at_vertex: dict[int, list[tuple[int, int]]] = {v: [] for v in range(8)}
    for e in edges:
        darts_at_vertex[e.v0].append((e.eid, 0))
        darts_at_vertex[e.v1].append((e.eid, 1))
    # sort each vertex's outgoing darts CCW around +normal in a tangent basis
    sigma: dict[tuple[int, int], tuple[int, int]] = {}
    for v, darts in darts_at_vertex.items():
        p = vertex_coords(v)
        n = grad(p)
        n = n / np.linalg.norm(n)
        # basis e1, e2 with e1 x e2 = n
        ref = np.array([1.0, 0.0, 0.0])
        if abs(np.dot(ref, n)) > 0.9:
            ref = np.array([0.0, 1.0, 0.0])
        e1 = ref - np.dot(ref, n) * n
        e1 = e1 / np.linalg.norm(e1)
        e2 = np.cross(n, e1)
        angs = []
        for (eid, end) in darts:
            e = edges[eid]
            t3 = e.tangent0 if end == 0 else e.tangent1
            ang = math.atan2(float(np.dot(t3, e2)), float(np.dot(t3, e1)))
            angs.append((ang, (eid, end)))
        angs.sort()
        for i, (_, d) in enumerate(angs):
            sigma[d] = angs[(i + 1) % len(angs)][1]
    return sigma


def reverse_dart(d: tuple[int, int]) -> tuple[int, int]:
    return (d[0], 1 - d[1])


def dart_start_vertex(edges: list[Edge], d: tuple[int, int]) -> int:
    e = edges[d[0]]
    return e.v0 if d[1] == 0 else e.v1


def trace_faces(edges: list[Edge], sigma):
    """Faces of the rotation system: cycles of phi = sigma o alpha."""
    seen: set[tuple[int, int]] = set()
    faces = []
    for e in edges:
        for end in (0, 1):
            d = (e.eid, end)
            if d in seen:
                continue
            cyc = []
            cur = d
            while cur not in seen:
                seen.add(cur)
                cyc.append(cur)
                # next outgoing dart at the arrival vertex, continuing CCW
                cur = sigma[reverse_dart(cur)]
            faces.append(cyc)
    return faces


def main() -> int:
    planes = [(axis, val) for axis in range(3) for val in (0.0, 0.5)]
    edges = build_graph(planes)
    print(f"edges: {len(edges)}")
    for ax in range(3):
        sel = [e for e in edges if e.axis == ax]
        pairs = ", ".join(f"v{e.v0}-v{e.v1}" for e in sel)
        print(f"  {AXES[ax]} planes: {len(sel)} edges [{pairs}]")
    print("  arc length: min %.4f max %.4f (expect ~0.5774 = half a loop)"
          % (min(e.length for e in edges), max(e.length for e in edges)))

    sigma = build_rotation_system(edges)
    faces = trace_faces(edges, sigma)
    deg = sorted(len(f) for f in faces)
    V, E, F = 8, len(edges), len(faces)
    print(f"faces: F={F}, degrees={deg}, V-E+F={V - E + F} -> genus {(2 - (V - E + F)) // 2}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
