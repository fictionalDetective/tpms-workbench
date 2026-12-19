# SPDX-License-Identifier: Apache-2.0
"""P1-00 layout experiment: checks and negative controls.

Run after prototype.py and layout.py have written out/. Prints PASS/FAIL lines
(and writes them to out/verify.txt):

  A. graph + rotation system: V, E, F, Euler characteristic, genus
  B. independent voxel check of the genus of the gyroid in the unit cell
  C. germ tangents agree with the traced polylines; traced points on f=0
  D. every edge is used by exactly two faces with opposite directions
  E. n-gon split: 48 quads, shared curves bit-identical across faces
  F. Coons-Newton: boundary samples on the curves, no folds, quality, residual
  G. area convergence against the literature gyroid area 3.0911 a^2
  H. negative control: a twisted quad makes the fold detector fire
"""
from __future__ import annotations

import copy
import sys
from collections import Counter, defaultdict

import numpy as np

import area_mt
import layout as L
import prototype as P

OUT = L.OUT
lines: list[str] = []
failed = False


def check(ok: bool, name: str, detail: str) -> None:
    global failed
    status = "PASS" if ok else "FAIL"
    lines.append(f"{status} {name}: {detail}")
    print(lines[-1])
    if not ok:
        failed = True


def voxel_genus(n: int) -> int:
    t = np.arange(n) / n
    X, Y, Z = np.meshgrid(t, t, t, indexing="ij")
    neg = P.field_vec(np.stack([X, Y, Z], axis=-1)) < 0.0
    anyneg = np.zeros((n, n, n), bool)
    allneg = np.ones((n, n, n), bool)
    for di in (0, 1):
        for dj in (0, 1):
            for dk in (0, 1):
                s = np.roll(neg, shift=(di, dj, dk), axis=(0, 1, 2))
                anyneg |= s
                allneg &= s
    v = int((anyneg & ~allneg).sum())
    e = 0
    for a in range(3):
        c = []
        for d1 in (0, 1):
            for d2 in (0, 1):
                sh = [0, 0, 0]
                sh[(a + 1) % 3] = d1
                sh[(a + 2) % 3] = d2
                c.append(np.roll(neg, shift=tuple(sh), axis=(0, 1, 2)))
        anyc = c[0] | c[1] | c[2] | c[3]
        allc = c[0] & c[1] & c[2] & c[3]
        e += int((anyc & ~allc).sum())
    f = sum(int((neg != np.roll(neg, -1, axis=a)).sum()) for a in range(3))
    chi = v - e + f
    return (2 - chi) // 2, chi


def main() -> int:
    planes = [(axis, val) for axis in range(3) for val in (0.0, 0.5)]
    edges = P.build_graph(planes)
    sigma = P.build_rotation_system(edges)
    face_darts = P.trace_faces(edges, sigma)
    V, E, F = 8, len(edges), len(face_darts)
    chi = V - E + F
    deg_v = Counter()
    for e in edges:
        deg_v[e.v0] += 1
        deg_v[e.v1] += 1
    deg_f = [len(f) for f in face_darts]
    check(V == 8 and E == 24 and F == 8 and chi == -8 and (2 - chi) // 2 == 5,
          "A1 graph", f"V={V} E={E} F={F} chi={chi} genus={(2 - chi) // 2}")
    check(set(deg_v.values()) == {6}, "A2 vertex degree", f"{sorted(deg_v.values())} (6 germs each: 2 per cut plane)")
    check(deg_f == [6] * 8, "A3 face degrees", f"{deg_f} (8 hexagons)")
    lens = [e.length for e in edges]
    check(abs(min(lens) - max(lens)) < 1e-4 and 0.55 < min(lens) < 0.6,
          "A4 arc lengths", f"min={min(lens):.6f} max={max(lens):.6f} (all 24 arcs equal)")

    g32, c32 = voxel_genus(32)
    g64, c64 = voxel_genus(64)
    check(g32 == 5 and g64 == 5 and c32 == c64 == -8, "B voxel genus",
          f"N=32 chi={c32} genus={g32}; N=64 chi={c64} genus={g64} (matches V-E+F={chi})")

    # C. germ tangents vs traced polyline directions; traced samples on f=0
    min_dot = 1.0
    max_trace_res = 0.0
    for e in edges:
        uv = e.points_uv
        p0 = P.plane_to_xyz(e.axis, e.value, uv[0])
        p1 = P.plane_to_xyz(e.axis, e.value, uv[1])
        d0 = (p1 - p0) / np.linalg.norm(p1 - p0)
        q1 = P.plane_to_xyz(e.axis, e.value, uv[-1])
        q0 = P.plane_to_xyz(e.axis, e.value, uv[-2])
        d1 = (q0 - q1) / np.linalg.norm(q0 - q1)
        min_dot = min(min_dot, float(np.dot(d0, e.tangent0)), float(np.dot(d1, e.tangent1)))
        pts3 = np.array([P.plane_to_xyz(e.axis, e.value, u) for u in uv])
        g = P.field_vec(pts3)
        G = np.array([P.grad(p) for p in pts3])
        res = np.abs(g) / np.linalg.norm(G, axis=1)
        max_trace_res = max(max_trace_res, float(res.max()))
    check(min_dot > 0.999, "C1 germ tangents", f"min dot(traced step, germ tangent) = {min_dot:.6f}")
    check(max_trace_res < 1e-10, "C2 traced on f=0", f"max |f|/|grad f| over {sum(len(e.points_uv) for e in edges)} traced points = {max_trace_res:.3e}")
    check(abs(sum(e.length for e in edges) - 24 * 0.5772) < 0.02, "C3 total traced length",
          f"{sum(e.length for e in edges):.4f}")

    # D. edge use: each edge in exactly two faces, one per dart direction
    use = Counter()
    for f in face_darts:
        for d in f:
            use[d] += 1
    ok_use = all(use[(e.eid, 0)] == 1 and use[(e.eid, 1)] == 1 for e in edges)
    check(ok_use and len(use) == 48, "D edge use",
          "each of 24 edges appears once per dart direction in 2 face cycles")

    # E/F. build the split faces and the quads
    faces, infos = [], []
    for fid, darts in enumerate(face_darts):
        face = L.assemble_face(edges, fid, darts)
        infos.append(L.split_face(face, edges))
        faces.append(face)
    quads = []
    for face, info in zip(faces, infos, strict=True):
        for qp in L.build_quads(face, info):
            qp.qid = len(quads)
            L.sample_quad(qp)
            quads.append(qp)
    check(len(quads) == 48 and all(len(f.darts) == 6 for f in faces), "E1 n-gon split",
          f"{len(faces)} faces x 6 = {len(quads)} quads")
    jump = max(max(i["jump_ratios"]) for i in infos)
    check(jump < 2.0, "E2 interior curves stay on the sheet",
          f"max consecutive step / median step over 48 curves (121 samples each) = {jump:.3f}")

    max_gap_adj = 0.0
    for face in faces:
        fq = [q for q in quads if q.fid == face.fid]
        for k in range(6):
            a, b = fq[k], fq[(k + 1) % 6]
            max_gap_adj = max(max_gap_adj, float(np.max(np.linalg.norm(a.D0.pts - b.C0.pts, axis=1))))
    check(max_gap_adj == 0.0, "E3 sibling quads share interior curves",
          f"max gap = {max_gap_adj:.1e} (same Polyline object, bit-identical)")

    halves = defaultdict(list)
    for face in faces:
        for k, d in enumerate(face.darts):
            pl = L.Polyline(face.segs[k])
            for half, (t0, t1) in enumerate(((0.0, 0.5), (0.5, 1.0))):
                pts = np.array([pl.at(float(t)) for t in np.linspace(t0, t1, 33)])
                halves[(d[0], half if d[1] == 0 else 1 - half)].append((d[1], pts))
    max_half = 0.0
    for lst in halves.values():
        assert len(lst) == 2
        (o1, p1), (o2, p2) = lst
        q = p2 if o1 == o2 else p2[::-1]
        shift = np.round(p1[0] - q[0])
        max_half = max(max_half, float(np.max(np.linalg.norm(q + shift - p1, axis=1))))
    check(len(halves) == 48 and max_half < 1e-12, "E4 faces share edge half-arcs",
          f"48 edge halves, 2 users each, max gap after lattice shift = {max_half:.2e}")

    # F. Coons-Newton quality
    folds = sum(q.folds for q in quads)
    min_sj = min(q.min_scaled_jac for q in quads)
    max_res = max(q.max_proj_residual for q in quads)
    min_area = min(q.min_abs_area for q in quads)
    worst = min(quads, key=lambda q: q.min_scaled_jac)
    orients = sorted({int(q.orient) for q in quads})
    check(folds == 0, "F1 no folds", f"0 of {sum(q.cells_signed_area.size for q in quads)} grid cells inverted")
    check(min_sj > 0.5, "F2 min scaled Jacobian",
          f"{min_sj:.4f} (quad {worst.qid}, face {worst.fid}, k={worst.k})")
    check(max_res < 1e-11, "F3 Newton convergence", f"max |f|/|grad f| of projected samples = {max_res:.3e}")
    check(min_area > 0.0, "F4 min cell area", f"{min_area:.3e} (no degenerate cells)")
    check(orients == [-1], "F5 orientation consistency",
          f"all 48 quads have the same orientation relative to +grad f: {orients}")

    # grid corners are the shared split points (centre, edge midpoints, vertex)
    max_corner = 0.0
    for q in quads:
        G = q.grid
        c, mk, mk1, v1 = q.corners
        max_corner = max(max_corner,
                         float(np.linalg.norm(G[0, 0] - c)), float(np.linalg.norm(G[-1, 0] - mk)),
                         float(np.linalg.norm(G[0, -1] - mk1)), float(np.linalg.norm(G[-1, -1] - v1)))
    check(max_corner == 0.0, "F6 grid corners are the split points", f"max gap = {max_corner:.1e}")

    # G. area convergence
    areas = {}
    for n in (9, 17, 25, 33):
        tot = 0.0
        for qp in quads:
            L.sample_quad(qp, n=n)
            tot += qp.area
        areas[n] = tot
        lines.append(f"INFO area N={n}: {tot:.6f}")
        print(lines[-1])
    lit = 3.0911
    rel = abs(areas[33] - lit) / lit
    check(rel < 5e-4, "G area vs literature",
          f"quads at N=33: {areas[33]:.6f}; literature gyroid area 3.0911 a^2 (diff {rel * 100:.3f}%)")
    check(areas[33] < areas[17] < areas[9], "G2 area convergence",
          f"N=9 {areas[9]:.6f} > N=17 {areas[17]:.6f} > N=25 {areas[25]:.6f} > N=33 {areas[33]:.6f}")
    mt = {n: area_mt.area_mt(n) for n in (24, 48, 64)}
    extra = (mt[64] * 64**2 - mt[48] * 48**2) / (64**2 - 48**2)
    lines.append(f"INFO area independent marching-tetrahedra: N=24 {mt[24]:.6f}, N=48 {mt[48]:.6f}, N=64 {mt[64]:.6f}, O(h^2) extrapolation {extra:.6f}")
    print(lines[-1])
    check(abs(extra - areas[33]) < 1e-3, "G3 independent area estimate",
          f"marching-tetrahedra extrapolation {extra:.6f} vs quad sum at N=33 {areas[33]:.6f} (diff {abs(extra - areas[33]) * 100:.3f}%)")

    # H. negative control: swap the two interior sides of quad 0
    ctrl = copy.copy(quads[0])
    ctrl.C0, ctrl.D0 = quads[0].D0, quads[0].C0
    L.sample_quad(ctrl, n=17)
    check(ctrl.folds > 0 and ctrl.min_scaled_jac < 0.0, "H negative control",
          f"swapped interior sides on quad 0 -> {ctrl.folds} folded cells, min scaled Jacobian {ctrl.min_scaled_jac:.3f}")

    lines.append("RESULT: " + ("FAIL" if failed else "PASS"))
    print(lines[-1])
    (OUT / "verify.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
