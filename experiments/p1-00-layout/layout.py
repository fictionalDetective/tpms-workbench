# SPDX-License-Identifier: Apache-2.0
"""P1-00 layout experiment, stage 2: n-gon split + Coons-Newton patches.

Builds on prototype.py (stage 1: graph, rotation system, faces):
  - one centre per face (mean of the face boundary loops, projected)
  - one interior curve per face side: chord from the centre to the edge
    midpoint, sampled densely and projected onto f = 0 (Primitive 1)
  - each n-gon split into n quads (centre, edge midpoint, face vertex,
    edge midpoint) with exact traced boundary curves
  - each quad sampled by a Coons blend of its four boundary curves;
    interior samples projected onto the surface; Jacobian sign / quality
    measured on every grid cell
"""
from __future__ import annotations

import json
import math
import sys
from dataclasses import dataclass, field
from pathlib import Path

import numpy as np

import prototype as P

OUT = P.OUT
N_GRID = 17          # samples per direction on a quad (boundary inclusive)
N_CURVE = 121        # samples on an interior curve


# ---------------------------------------------------------------------------
# Newton point projection (Primitive 1) for the full 3D field
# ---------------------------------------------------------------------------
def project_point(p: np.ndarray, max_iter: int = 30) -> tuple[np.ndarray, int, float]:
    q = np.array(p, dtype=float)
    for it in range(max_iter):
        g = float(P.field_vec(q))
        G = P.grad(q)
        nG = float(np.linalg.norm(G))
        if nG < P.MIN_GRAD_NORM:
            raise RuntimeError(f"projection: gradient too small ({nG:.3e}) at {q}")
        est = abs(g) / nG
        if est < 1e-12:
            return q, it + 1, est
        step = g / (nG * nG) * G
        if float(np.linalg.norm(step)) > 0.25:
            raise RuntimeError("projection runaway")
        q = q - step
    raise RuntimeError(f"projection did not converge in {max_iter} iterations")


def project_point_safe(p: np.ndarray) -> np.ndarray:
    q, _, _ = project_point(p)
    return q


# ---------------------------------------------------------------------------
# Arc-length parameterised polyline
# ---------------------------------------------------------------------------
class Polyline:
    def __init__(self, pts: np.ndarray):
        self.pts = np.asarray(pts, dtype=float)
        seg = np.linalg.norm(np.diff(self.pts, axis=0), axis=1)
        self.s = np.concatenate([[0.0], np.cumsum(seg)])
        self.length = float(self.s[-1])

    def at(self, t: float) -> np.ndarray:
        """Point at fraction t in [0, 1] of the total arc length."""
        t = min(max(t, 0.0), 1.0)
        if t <= 0.0:
            return self.pts[0].copy()
        if t >= 1.0:
            return self.pts[-1].copy()
        target = t * self.length
        i = int(np.searchsorted(self.s, target) - 1)
        i = min(max(i, 0), len(self.pts) - 2)
        ds = self.s[i + 1] - self.s[i]
        w = 0.0 if ds == 0.0 else (target - self.s[i]) / ds
        return (1.0 - w) * self.pts[i] + w * self.pts[i + 1]

    def reversed(self) -> "Polyline":
        return Polyline(self.pts[::-1])

    def sub(self, t0: float, t1: float) -> "Polyline":
        """Sub-polyline from arc-length fraction t0 to t1 (t0 <= t1)."""
        n = 64
        ts = np.linspace(t0, t1, n + 1)
        return Polyline(np.array([self.at(float(t)) for t in ts]))


def edge_xyz(e: P.Edge) -> np.ndarray:
    return np.array([P.plane_to_xyz(e.axis, e.value, uv) for uv in e.points_uv])


# ---------------------------------------------------------------------------
# Face boundary assembly (unwrapped copies, shifted by lattice vectors)
# ---------------------------------------------------------------------------
@dataclass
class FaceData:
    fid: int
    darts: list[tuple[int, int]]
    segs: list[np.ndarray]          # per dart: shifted xyz polyline in the face frame
    boundary: Polyline              # closed loop, resampled
    boundary_len: float
    centroid: np.ndarray            # projected face centre
    midpoints: list[np.ndarray]     # per dart: edge midpoint
    verts: list[np.ndarray]         # per dart: start vertex (shifted)
    interior: list[Polyline]        # interior[k]: centre -> midpoint[k]


def dart_polyline(edges: list[P.Edge], d: tuple[int, int]) -> np.ndarray:
    """xyz polyline of a dart in its own edge frame (start = d's origin image)."""
    pts = edge_xyz(edges[d[0]])
    return pts if d[1] == 0 else pts[::-1]


def assemble_face(edges: list[P.Edge], fid: int, darts: list[tuple[int, int]]) -> FaceData:
    segs: list[np.ndarray] = []
    shifts: list[np.ndarray] = []
    prev_end = None
    for d in darts:
        pts = dart_polyline(edges, d)
        if prev_end is None:
            shift = np.zeros(3)
        else:
            shift = np.round(prev_end - pts[0])
            # verify lattice-aligned match
            assert np.linalg.norm(prev_end - (pts[0] + shift)) < 1e-6, (
                f"face {fid}: dart {d} does not join previous dart "
                f"({np.linalg.norm(prev_end - (pts[0] + shift)):.3e})")
        pts = pts + shift
        segs.append(pts)
        shifts.append(shift)
        prev_end = pts[-1]
    # closure modulo a lattice vector
    gap = prev_end - segs[0][0]
    lattice = np.round(gap)
    residual = float(np.linalg.norm(gap - lattice))
    assert residual < 1e-6, f"face {fid}: boundary does not close ({residual:.3e})"
    # closed boundary polyline, uniformly resampled
    full = np.vstack([s[:-1] if i < len(segs) - 1 else s for i, s in enumerate(segs)])
    # drop the duplicate closure point if present
    if np.linalg.norm(full[0] - full[-1]) < 1e-9:
        full = full[:-1]
    full = np.vstack([full, full[0]])
    pl = Polyline(full)
    # resample uniformly so the centroid is not biased by traced point density
    m = 721
    uni = np.array([pl.at(i / (m - 1)) for i in range(m)])
    bpl = Polyline(uni)
    centroid_raw = uni[:-1].mean(axis=0)
    centroid = project_point_safe(centroid_raw)
    return FaceData(fid=fid, darts=darts, segs=segs, boundary=bpl,
                    boundary_len=bpl.length, centroid=centroid,
                    midpoints=[], verts=[], interior=[])


def split_face(face: FaceData, edges: list[P.Edge]) -> dict:
    """Add midpoints, vertices and interior curves to a face."""
    darts = face.darts
    n = len(darts)
    # Per-dart traversal polyline (shifted): start at face vertex k, end at vertex k+1.
    dart_pls: list[Polyline] = [Polyline(s) for s in face.segs]
    verts = [pl.at(0.0) for pl in dart_pls]
    mids = [pl.at(0.5) for pl in dart_pls]
    # Interior curves: centre -> edge midpoint via projected chord.
    interior: list[Polyline] = []
    jump_ratios: list[float] = []
    for k in range(n):
        c, m = face.centroid, mids[k]
        pts = [c]
        prev = c
        steps = []
        for i in range(1, N_CURVE):
            s = i / (N_CURVE - 1)
            if i == N_CURVE - 1:
                q = m.copy()
            else:
                q = project_point_safe((1.0 - s) * c + s * m)
            steps.append(float(np.linalg.norm(q - prev)))
            pts.append(q)
            prev = q
        interior.append(Polyline(np.array(pts)))
        med = float(np.median(steps))
        jump_ratios.append(float(np.max(steps) / med) if med > 0 else float("inf"))
    # Shared vertex check: end of dart k equals start of dart k+1
    for k in range(n):
        nxt = verts[(k + 1) % n]
        assert np.linalg.norm(dart_pls[k].at(1.0) - nxt) < 1e-6, (
            f"face {face.fid}: vertex gap between dart {k} and {k + 1}")
    face.midpoints = mids
    face.verts = verts
    face.interior = interior
    return {"dart_pls": dart_pls, "jump_ratios": jump_ratios}


# ---------------------------------------------------------------------------
# Coons-Newton quad patch
# ---------------------------------------------------------------------------
@dataclass
class QuadPatch:
    qid: int
    fid: int
    k: int
    corners: list[np.ndarray]       # P00 c, P10 m_k, P01 m_{k+1}, P11 v_{k+1}
    C0: Polyline                    # c -> m_k
    C1: Polyline                    # m_{k+1} -> v_{k+1}
    D0: Polyline                    # c -> m_{k+1}
    D1: Polyline                    # m_k -> v_{k+1}
    grid: np.ndarray = field(default_factory=lambda: np.zeros((0, 0, 3)))
    orient: float = 0.0
    cells_signed_area: np.ndarray = field(default_factory=lambda: np.zeros((0, 0)))
    cells_scaled_jac: np.ndarray = field(default_factory=lambda: np.zeros((0, 0)))
    folds: int = 0
    min_abs_area: float = 0.0
    min_scaled_jac: float = 0.0
    max_abs_area: float = 0.0
    area: float = 0.0
    max_proj_residual: float = 0.0

    def coons(self, u: float, v: float) -> np.ndarray:
        P00, P10, P01, P11 = self.corners
        return ((1.0 - v) * self.C0.at(u) + v * self.C1.at(u)
                + (1.0 - u) * self.D0.at(v) + u * self.D1.at(v)
                - ((1.0 - u) * (1.0 - v) * P00 + u * (1.0 - v) * P10
                   + (1.0 - u) * v * P01 + u * v * P11))


def sample_quad(patch: QuadPatch, n: int = N_GRID) -> None:
    us = np.linspace(0.0, 1.0, n)
    G = np.zeros((n, n, 3))
    max_res = 0.0
    for i, u in enumerate(us):
        for j, v in enumerate(us):
            if j == 0:
                q = patch.C0.at(u)
            elif j == n - 1:
                q = patch.C1.at(u)
            elif i == 0:
                q = patch.D0.at(v)
            elif i == n - 1:
                q = patch.D1.at(v)
            else:
                guess = patch.coons(float(u), float(v))
                q, _, res = project_point(guess)
                max_res = max(max_res, res)
            G[i, j] = q
    patch.grid = G
    patch.max_proj_residual = max_res

    # Cell geometry
    nrm = n - 1
    area_vecs = np.zeros((nrm, nrm, 3))
    areas = np.zeros((nrm, nrm))
    sjac = np.zeros((nrm, nrm))
    for i in range(nrm):
        for j in range(nrm):
            p00, p10, p01, p11 = G[i, j], G[i + 1, j], G[i, j + 1], G[i + 1, j + 1]
            a = 0.5 * np.cross(p10 - p00, p11 - p00) + 0.5 * np.cross(p11 - p00, p01 - p00)
            area_vecs[i, j] = a
            # cell normal: sum of the 4 surface normals
            nn = sum(P.grad(p) / np.linalg.norm(P.grad(p)) for p in (p00, p10, p01, p11))
            nn = nn / np.linalg.norm(nn)
            areas[i, j] = float(np.dot(a, nn))
    # patch orientation = sign of the total area vector dotted with the mean normal
    tot = area_vecs.sum(axis=(0, 1))
    nn_tot = sum(P.grad(G[i, j]) / np.linalg.norm(P.grad(G[i, j]))
                 for i in range(n) for j in range(n))
    nn_tot = nn_tot / np.linalg.norm(nn_tot)
    orient = 1.0 if float(np.dot(tot, nn_tot)) >= 0.0 else -1.0
    patch.orient = orient
    patch.cells_signed_area = orient * areas
    patch.area = float(np.abs(areas).sum())
    patch.folds = int((patch.cells_signed_area <= 0.0).sum())
    patch.min_abs_area = float(np.min(np.abs(areas)))
    patch.max_abs_area = float(np.max(np.abs(areas)))

    # scaled Jacobian at the four corners of every cell
    for i in range(nrm):
        for j in range(nrm):
            p00, p10, p01, p11 = G[i, j], G[i + 1, j], G[i, j + 1], G[i + 1, j + 1]
            vals = []
            for p, du, dv in ((p00, p10 - p00, p01 - p00),
                              (p10, p00 - p10, p11 - p10),
                              (p01, p11 - p01, p00 - p01),
                              (p11, p01 - p11, p10 - p11)):
                nrm_p = P.grad(p)
                nrm_p = nrm_p / np.linalg.norm(nrm_p)
                den = float(np.linalg.norm(du) * np.linalg.norm(dv))
                vals.append(float(np.dot(np.cross(du, dv), nrm_p)) / den if den > 0 else 0.0)
            sjac[i, j] = orient * min(vals)
    patch.cells_scaled_jac = sjac
    patch.min_scaled_jac = float(sjac.min())


def build_quads(face: FaceData, info: dict) -> list[QuadPatch]:
    darts = face.darts
    n = len(darts)
    dart_pls = info["dart_pls"]
    quads: list[QuadPatch] = []
    for k in range(n):
        k1 = (k + 1) % n
        pk = dart_pls[k]
        p1 = dart_pls[k1]
        C0 = face.interior[k]                       # c -> m_k
        D0 = face.interior[k1]                      # c -> m_{k+1}
        C1 = Polyline(np.array([p1.at(t) for t in np.linspace(0.5, 0.0, 65)]))   # m_{k+1} -> v_{k+1}
        D1 = Polyline(np.array([pk.at(t) for t in np.linspace(0.5, 1.0, 65)]))   # m_k -> v_{k+1}
        corners = [face.centroid, face.midpoints[k], face.midpoints[k1], face.verts[k1]]
        qp = QuadPatch(qid=0, fid=face.fid, k=k, corners=corners,
                       C0=C0, C1=C1, D0=D0, D1=D1)
        quads.append(qp)
    return quads


# ---------------------------------------------------------------------------
# Main experiment
# ---------------------------------------------------------------------------
def main() -> int:
    planes = [(axis, val) for axis in range(3) for val in (0.0, 0.5)]
    edges = P.build_graph(planes)
    sigma = P.build_rotation_system(edges)
    face_darts = P.trace_faces(edges, sigma)
    V, E, F = 8, len(edges), len(face_darts)
    chi = V - E + F
    genus = (2 - chi) // 2
    print(f"graph: V={V} E={E} F={F} chi={chi} genus={genus}")
    print("face degrees:", sorted(len(f) for f in face_darts))

    faces: list[FaceData] = []
    info_all: list[dict] = []
    for fid, darts in enumerate(face_darts):
        face = assemble_face(edges, fid, darts)
        info = split_face(face, edges)
        faces.append(face)
        info_all.append(info)
        print(f"face {fid}: n={len(darts)} boundary length={face.boundary_len:.4f} "
              f"centroid={np.round(face.centroid, 4)} "
              f"interior max jump ratio={max(info['jump_ratios']):.3f}")

    all_quads: list[QuadPatch] = []
    for face, info in zip(faces, info_all, strict=True):
        for qp in build_quads(face, info):
            qp.qid = len(all_quads)
            sample_quad(qp)
            all_quads.append(qp)

    total_area = sum(q.area for q in all_quads)
    total_folds = sum(q.folds for q in all_quads)
    min_sj = min(q.min_scaled_jac for q in all_quads)
    max_res = max(q.max_proj_residual for q in all_quads)
    min_area = min(q.min_abs_area for q in all_quads)
    q_min = min(all_quads, key=lambda q: q.min_scaled_jac)
    print(f"quads: {len(all_quads)} folds: {total_folds} min scaled Jacobian: {min_sj:.4f} "
          f"(quad {q_min.qid}, face {q_min.fid}, k={q_min.k})")
    print(f"min cell area: {min_area:.3e}  max Newton residual: {max_res:.3e}")
    print(f"total quad area (N={N_GRID}): {total_area:.5f}")
    # orientation signs
    print("patch orientations (relative to +grad f):",
          {fid: sorted({int(q.orient) for q in all_quads if q.fid == fid})
           for fid in range(F)})

    # ------------------------------------------------------------------
    # Save results
    # ------------------------------------------------------------------
    res = {
        "graph": {"V": V, "E": E, "F": F, "chi": chi, "genus": genus,
                  "face_degrees": [len(f) for f in face_darts]},
        "faces": [{"fid": f.fid, "boundary_len": f.boundary_len,
                   "centroid": f.centroid.tolist(),
                   "max_jump_ratio": max(info["jump_ratios"])} for f, info in zip(faces, info_all, strict=True)],
        "quads": len(all_quads),
        "folds": total_folds,
        "min_scaled_jac": min_sj,
        "min_scaled_jac_quad": q_min.qid,
        "max_proj_residual": max_res,
        "min_cell_area": min_area,
        "total_area": total_area,
        "per_quad": [{"qid": q.qid, "fid": q.fid, "k": q.k, "orient": q.orient,
                      "area": q.area, "folds": q.folds,
                      "min_scaled_jac": q.min_scaled_jac,
                      "min_abs_area": q.min_abs_area} for q in all_quads],
    }
    (OUT / "results.json").write_text(json.dumps(res, indent=2), encoding="utf-8")

    # ------------------------------------------------------------------
    # Plots
    # ------------------------------------------------------------------
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from mpl_toolkits.mplot3d.art3d import Line3DCollection

    # --- plot 1: faces (hexagons) unwrapped side by side in 2D ---------
    fig, axes = plt.subplots(2, 4, figsize=(18, 9))
    for ax, face in zip(axes.flat, faces, strict=True):
        # display chart: best-fit plane of the boundary loop, oriented so that
        # the 2D normal agrees with +grad f at the face centroid
        n = P.grad(face.centroid)
        n = n / np.linalg.norm(n)
        # unwrap boundary into a 2D chart using a plane fit
        pts = face.boundary.pts[:-1]
        c0 = pts.mean(axis=0)
        u, s, vt = np.linalg.svd(pts - c0)
        e1, e2 = vt[0], vt[1]
        if np.dot(np.cross(e1, e2), n) < 0:
            e2 = -e2
        xy = np.column_stack([(pts - c0) @ e1, (pts - c0) @ e2])
        ax.plot(np.append(xy[:, 0], xy[0, 0]), np.append(xy[:, 1], xy[0, 1]), "k-", lw=1.6)
        # vertices and midpoints
        vxy = np.array([[np.dot(v - c0, e1), np.dot(v - c0, e2)] for v in face.verts])
        mxy = np.array([[np.dot(m - c0, e1), np.dot(m - c0, e2)] for m in face.midpoints])
        cxy = np.array([np.dot(face.centroid - c0, e1), np.dot(face.centroid - c0, e2)])
        for k in range(len(face.darts)):
            pxy = np.array([[np.dot(p - c0, e1), np.dot(p - c0, e2)]
                            for p in face.interior[k].pts])
            ax.plot(pxy[:, 0], pxy[:, 1], "-", color="tab:red", lw=1.0, alpha=0.8)
        ax.plot(vxy[:, 0], vxy[:, 1], "ko", ms=5)
        ax.plot(mxy[:, 0], mxy[:, 1], "s", color="tab:blue", ms=4)
        ax.plot([cxy[0]], [cxy[1]], "*", color="tab:green", ms=11)
        for k, (vx, vy) in enumerate(vxy):
            ax.annotate(f"v{P.dart_start_vertex(edges, face.darts[k])}", (vx, vy),
                        textcoords="offset points", xytext=(5, 5), fontsize=8)
        ax.set_aspect("equal")
        ax.set_title(f"face {face.fid}: hexagon, L={face.boundary_len:.3f}")
        ax.grid(alpha=0.25)
    fig.suptitle("P1-00: 8 hexagonal faces of the gyroid layout (local chart), "
                 "centre + 6 interior curves per face")
    fig.tight_layout()
    fig.savefig(OUT / "faces_split.png", dpi=110)
    plt.close(fig)

    # --- plot 2: 3D view of unit cell: graph + one face quads ----------
    fig = plt.figure(figsize=(16, 8))
    ax = fig.add_subplot(121, projection="3d")
    cols = {"x": "tab:red", "y": "tab:green", "z": "tab:blue"}
    for e in edges:
        pts = edge_xyz(e) % 1.0
        # split at wraps for clean plotting
        jumps = np.where(np.abs(np.diff(pts, axis=0)).max(axis=1) > 0.5)[0]
        start = 0
        for j in list(jumps) + [len(pts) - 1]:
            seg = pts[start:j + 1]
            if len(seg) > 1:
                ax.plot(seg[:, 0], seg[:, 1], seg[:, 2], color=cols[P.AXES[e.axis]], lw=1.1, alpha=0.85)
            start = j + 1
    ax.set_title("24 traced arcs in the unit cell (wrapped), color = cut-plane axis")
    ax.set_xlim(0, 1); ax.set_ylim(0, 1); ax.set_zlim(0, 1)
    ax.set_xlabel("x"); ax.set_ylabel("y"); ax.set_zlabel("z")

    ax2 = fig.add_subplot(122, projection="3d")
    # pick face 0, in its own unwrapped frame
    f0 = faces[0]
    for seg in f0.segs:
        ax2.plot(seg[:, 0], seg[:, 1], seg[:, 2], "k-", lw=1.5)
    for k in range(6):
        p = f0.interior[k].pts
        ax2.plot(p[:, 0], p[:, 1], p[:, 2], "r-", lw=1.2)
    for qp in [q for q in all_quads if q.fid == 0]:
        G = qp.grid
        step = 2
        for i in range(0, N_GRID, step):
            ax2.plot(G[i, :, 0], G[i, :, 1], G[i, :, 2], "-", color="tab:cyan", lw=0.4, alpha=0.7)
            ax2.plot(G[:, i, 0], G[:, i, 1], G[:, i, 2], "-", color="tab:cyan", lw=0.4, alpha=0.7)
    ax2.set_title("face 0 split into 6 quads: boundary (black), interior curves (red), "
                  "Coons-Newton samples (cyan)")
    ax2.set_box_aspect((np.ptp(f0.boundary.pts[:, 0]), np.ptp(f0.boundary.pts[:, 1]),
                        np.ptp(f0.boundary.pts[:, 2])))
    fig.tight_layout()
    fig.savefig(OUT / "cell_and_face0.png", dpi=110)
    plt.close(fig)

    # --- plot 3: scaled Jacobian maps for all 48 quads -----------------
    fig, axes = plt.subplots(1, 2, figsize=(15, 6))
    sj_all = np.concatenate([q.cells_scaled_jac.ravel() for q in all_quads])
    ar_all = np.concatenate([q.cells_signed_area.ravel() for q in all_quads])
    axes[0].hist(sj_all, bins=60, color="tab:blue", alpha=0.85)
    axes[0].axvline(min_sj, color="r", ls="--", label=f"min = {min_sj:.3f}")
    axes[0].set_xlabel("cell scaled Jacobian (min over 4 corners)")
    axes[0].set_ylabel("count")
    axes[0].set_title("Scaled Jacobian of all Coons-Newton grid cells (48 quads)")
    axes[0].legend()
    axes[0].grid(alpha=0.25)
    qmins = [q.min_scaled_jac for q in all_quads]
    axes[1].bar(range(len(all_quads)), qmins, color=["tab:red" if q.folds else "tab:blue" for q in all_quads])
    axes[1].set_xlabel("quad id")
    axes[1].set_ylabel("min scaled Jacobian")
    axes[1].set_title(f"Per-quad minimum scaled Jacobian (folds = {total_folds})")
    axes[1].grid(alpha=0.25)
    fig.tight_layout()
    fig.savefig(OUT / "jacobian_quality.png", dpi=110)
    plt.close(fig)

    # --- plot 4: all 48 patches in the unit cell (wrapped) -------------
    fig = plt.figure(figsize=(16, 12))
    for view_i, (elev, azim) in enumerate([(20, -60), (20, 30), (-35, 45), (60, 10)]):
        ax = fig.add_subplot(2, 2, view_i + 1, projection="3d")
        for qp in all_quads:
            G = qp.grid % 1.0
            # paint a subsampled surface using scattered markers (cheap, clear)
            ii, jj = np.meshgrid(range(0, N_GRID, 2), range(0, N_GRID, 2), indexing="ij")
            pts = G[ii, jj].reshape(-1, 3)
            ax.scatter(pts[:, 0], pts[:, 1], pts[:, 2], s=1.0,
                       c=[plt.cm.hsv(qp.fid / 8.0)[:3]], alpha=0.35)
        ax.set_xlim(0, 1); ax.set_ylim(0, 1); ax.set_zlim(0, 1)
        ax.view_init(elev=elev, azim=azim)
        ax.set_title(f"48 Coons-Newton quads, color = face (elev {elev}, azim {azim})")
        ax.set_xlabel("x"); ax.set_ylabel("y"); ax.set_zlabel("z")
    fig.tight_layout()
    fig.savefig(OUT / "surface_all_quads.png", dpi=100)
    plt.close(fig)

    # --- plot 5: worst quad cell maps ----------------------------------
    worst = sorted(all_quads, key=lambda q: q.min_scaled_jac)[:6]
    fig, axes = plt.subplots(2, 3, figsize=(15, 8))
    for ax, qp in zip(axes.flat, worst, strict=True):
        im = ax.imshow(qp.cells_scaled_jac.T, origin="lower", cmap="viridis")
        ax.set_title(f"quad {qp.qid} (face {qp.fid}, k={qp.k}): min {qp.min_scaled_jac:.3f}")
        fig.colorbar(im, ax=ax, fraction=0.046, pad=0.04)
    fig.suptitle("Six lowest-quality quads: scaled Jacobian per cell")
    fig.tight_layout()
    fig.savefig(OUT / "worst_quads.png", dpi=110)
    plt.close(fig)

    return 0


if __name__ == "__main__":
    sys.exit(main())
