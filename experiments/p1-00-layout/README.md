# P1-00 - layout experiment (throwaway prototype)

Not product code and not part of the cargo workspace or the gate. This directory holds
the Python 3.13 / NumPy / Matplotlib prototype for the Phase 1 layout spike
(guide §18.1, §18.4, §18.8 P1-00). The result, evidence and decision are recorded in:

- `docs/reports/P1-00-layout-experiment.md` (report and figures)
- `docs/decisions/D-004-patch-layout.md` (decision: patch layout strategy)

## Files

| File | Role |
| --- | --- |
| `explore.py` | first look: zero contours on the cut planes, intersections on grid lines |
| `prototype.py` | field/gradient, plane tracer, arc graph, rotation system, face cycles |
| `layout.py` | n-gon split, interior curves, Coons-Newton sampling, fold/Jacobian checks, plots |
| `verify.py` | independent checks A-H, negative control; writes `out/verify.txt` |
| `area_mt.py` | independent marching-tetrahedra area of the level set |
| `genus_check.py` | voxel genus sweep N = 24...96 |

## Reproduce

Needs Python 3.13 with NumPy and Matplotlib (no SciPy):

```powershell
cd experiments/p1-00-layout
python prototype.py
python layout.py
python verify.py
python area_mt.py
```

`out/verify.txt` must end with `RESULT: PASS`. Binary plots are git-ignored here; the
committed copies live in `docs/reports/p1-00/`.

## Limits

One gyroid unit cell (`L = 1`, `c = 0`, periodic torus), no caps, thickness offsets,
other presets or symmetry variants; boundaries are resampled polylines, not fitted
B-splines. The Rust implementation is P1-01 onward.
