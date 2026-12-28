# Interop matrix

**Baseline 2026-12-28 (P1-24 / [D-033](decisions/D-033-interop-matrix-baseline.md)).**
The guide's §18.7 real definition of STEP validity: open the same files in a
commercial CAD system and another free viewer, record what arrives, any
diagnostics or healing, and whether a simple-block Boolean cut succeeds.

Tools on the Windows 10 Pro 19045 host:

- **Commercial CAD:** SOLIDWORKS Premium 2021 SP5.1 (`29.5.1.0001`), GUI
  import with Import Diagnostics and SolidWorks API read-back of solid/sheet
  body counts, volume and area.
- **Free viewer:** FreeCAD 26.3.0 on Windows and the pinned official Linux
  x86_64 26.3.0 AppImage (SHA-256
  `e2028091b1e4168ce75f62f49e9a6694932f7865911a712efed1368ee96c39b2`,
  D-031) under WSL Ubuntu 24.04.3, using dev-only
  [`tools/freecad/interop_probe.py`](https://github.com/fictionalDetective/tpms-workbench/blob/main/tools/freecad/interop_probe.py)
  for headless import, shape check and the block cut.

## Files checked

The same local files were opened in both systems. These are the current
pipeline outputs from the P1-22/P1-23 generators (Windows bytes; see P1-23 for
the small platform-specific byte difference while topology and volumes agree):

| File | Source | Bytes | SHA-256 |
| --- | --- | ---: | --- |
| `curved-ap242.step` | synthetic curved solid, AP242 | 7,729 | `8bbd0b96128ee906d1a180f0a3b4d58e6ab47da7246465be438deacc23af3735` |
| `curved-ap214.step` | synthetic curved solid, AP214 | 7,694 | `edd1bd4eb72698058c7d128f0cd8113b772dc6b90d14eeaaf4a9550ce58a8fbd` |
| `gyroid-sheet.step` | real gyroid sheet cell, phase `[0, 2π]^3`, level 0, thickness 0.5 | 1,009,777 | `440a87bde77db4830817d939c31aa9422d6c35d10ee5d5c439f19cbd96611a65` |
| `schwarz-p-sheet.step` | real Schwarz P sheet cell, same parameters | 272,907 | `3c5bcd745deaa44457684037a2475b5a35079441c22ca3812f89f5f5dfedc67d` |

The probe cuts the same vertical prism from both systems: `x = -1..4 mm`,
`y = -1..4 mm` through the full Z extent (all four fixtures lie within
`z = 0..12 mm`). In SOLIDWORKS this is a rectangle on the Front Plane cut
Through All in both directions (`Cut-Extrude1`); in FreeCAD it is
`shape.cut(box spanning z = -5..20 mm)` in `interop_probe.py`. Values are in
millimetres/cubic millimetres as declared by the STEP files (the phase cells
are numerically `2π mm` across because the writer emits phase coordinates with
millimetre units).

## Import results

| File | Tool | Opens | Solid bodies | Sheet bodies | Volume (mm³) | Area (mm²) | Diagnostics / check |
| --- | --- | --- | ---: | ---: | ---: | ---: | --- |
| `curved-ap242.step` | SOLIDWORKS 2021 SP5.1 | yes | 1 | 0 | 1049.9993433 | 603.5120308 | Import Diagnostics: `No faulty faces or gaps remain in the geometry` (faulty faces `[0]`, gaps `[0]`); no healing |
| `curved-ap242.step` | FreeCAD 26.3.0 | yes | 1 | 0 | 1050.0 | 603.5156713 | top-level `Solid`, valid, closed, `check(True)` clean (Windows and Linux) |
| `curved-ap214.step` | SOLIDWORKS 2021 SP5.1 | yes | 1 | 0 | 1049.9993433 | 603.5120308 | Import Diagnostics: `No faulty faces or gaps remain in the geometry` (faulty faces `[0]`, gaps `[0]`); no healing |
| `curved-ap214.step` | FreeCAD 26.3.0 | yes | 1 | 0 | 1050.0 | 603.5156713 | top-level `Solid`, valid, closed, `check(True)` clean (Windows and Linux) |
| `gyroid-sheet.step` | SOLIDWORKS 2021 SP5.1 | yes | **3** | 0 | 80.2777705 | 297.5612731 | Import Diagnostics: `No faulty faces or gaps remain in the geometry` (faulty faces `[0]`, gaps `[0]`); no healing |
| `gyroid-sheet.step` | FreeCAD 26.3.0 | yes | **3** | 0 | 80.2778851 | 297.5628887 | top-level `Compound` of 3 solids (3 shells), all valid, closed, `check(True)` clean (Windows and Linux) |
| `schwarz-p-sheet.step` | SOLIDWORKS 2021 SP5.1 | yes | 1 | 0 | 70.6952776 | 230.7794971 | Import Diagnostics: `No faulty faces or gaps remain in the geometry` (faulty faces `[0]`, gaps `[0]`); no healing |
| `schwarz-p-sheet.step` | FreeCAD 26.3.0 | yes | 1 | 0 | 70.6948930 | 230.7784820 | top-level `Solid`, valid, closed, `check(True)` clean (Windows and Linux) |

In SOLIDWORKS, each STEP open prompted `Do you wish to run Import Diagnostics
on this part?`; **Yes** was answered and every file reported the green
`No faulty faces or gaps remain in the geometry` result. No healing operation
was needed or done. Both kernels agree on import volume to better than
`0.00055 %` and on surface area to better than `0.00061 %`:

| File | SOLIDWORKS − FreeCAD volume (mm³) | Relative | SOLIDWORKS − FreeCAD area (mm²) | Relative |
| --- | ---: | ---: | ---: | ---: |
| `curved-ap242.step` / `curved-ap214.step` | -0.0006567 | -0.0000625 % | -0.0036404 | -0.0006032 % |
| `gyroid-sheet.step` | -0.0001146 | -0.0001428 % | -0.0016156 | -0.0005429 % |
| `schwarz-p-sheet.step` | +0.0003846 | +0.0005440 % | +0.0010151 | +0.0004399 % |

## Boolean cut results

Every file in both systems accepted the block cut and remained a valid, closed
shape/bodies:

| File | SOLIDWORKS 2021 SP5.1 | FreeCAD 26.3.0 | Difference |
| --- | --- | --- | --- |
| `curved-ap242.step` | `Cut-Extrude1` succeeds; 1 solid body; 883.8041516 mm³ | cut succeeds; `Compound` of 1 valid closed solid; 883.8048000 mm³ | -0.0006484 mm³ (-0.000073 %) |
| `curved-ap214.step` | `Cut-Extrude1` succeeds; 1 solid body; 883.8041516 mm³ | cut succeeds; `Compound` of 1 valid closed solid; 883.8048000 mm³ | -0.0006484 mm³ (-0.000073 %) |
| `gyroid-sheet.step` | `Cut-Extrude1` succeeds; **2** solid bodies; 47.3182940 mm³ | cut succeeds; `Compound` of 2 valid closed solids; 47.3159790 mm³ | +0.0023149 mm³ (+0.004893 %) |
| `schwarz-p-sheet.step` | `Cut-Extrude1` succeeds; 1 solid body; 44.9714751 mm³ | cut succeeds; `Compound` of 1 valid closed solid; 44.9712307 mm³ | +0.0002444 mm³ (+0.000543 %) |

For gyroid, the cut removes the small corner pocket at the origin and leaves
two valid closed solids (the main shell and the opposite corner pocket). For
Schwarz P and both synthetic curved solids, the cut leaves one valid solid.

## Finding: gyroid is not yet a single solid

The real gyroid cell opens as **three valid closed solid bodies** (one main
shell plus two corner pockets) in both SOLIDWORKS and FreeCAD, not as a single
solid. The synthetic curved solid and the Schwarz P cell each open as one
solid body in both tools. Therefore:

- P1-24 (matrix committed with results and screenshots) is satisfied.
- Guide §18.9 exit criterion 2 — single valid solid in FreeCAD and a
  commercial CAD system with no healing — is satisfied by the synthetic
  curved solid and Schwarz P, but **remains open** for gyroid until a specimen
  or topology decision resolves the P1-18 corner pockets. This matrix does not
  waive it.

## Screenshots

Captured at 1920×1080 (JPEG quality 88); the full evidence set is in
[`docs/interop/`](https://github.com/fictionalDetective/tpms-workbench/tree/main/docs/interop).

### Synthetic curved solid — AP242

| SOLIDWORKS import + Import Diagnostics | SOLIDWORKS Boolean cut | FreeCAD import |
| --- | --- | --- |
| ![SOLIDWORKS AP242 import](interop/solidworks-curved-ap242-import.jpg) | ![SOLIDWORKS AP242 cut](interop/solidworks-curved-ap242-cut.jpg) | ![FreeCAD AP242 import](interop/freecad-curved-ap242-import.jpg) |

### Synthetic curved solid — AP214

| SOLIDWORKS import + Import Diagnostics | SOLIDWORKS Boolean cut | FreeCAD import |
| --- | --- | --- |
| ![SOLIDWORKS AP214 import](interop/solidworks-curved-ap214-import.jpg) | ![SOLIDWORKS AP214 cut](interop/solidworks-curved-ap214-cut.jpg) | ![FreeCAD AP214 import](interop/freecad-curved-ap214-import.jpg) |

### Gyroid sheet cell

| SOLIDWORKS import + Import Diagnostics | SOLIDWORKS Boolean cut | FreeCAD import |
| --- | --- | --- |
| ![SOLIDWORKS gyroid import](interop/solidworks-gyroid-import.jpg) | ![SOLIDWORKS gyroid cut](interop/solidworks-gyroid-cut.jpg) | ![FreeCAD gyroid import](interop/freecad-gyroid-import.jpg) |

### Schwarz P sheet cell

| SOLIDWORKS import + Import Diagnostics | SOLIDWORKS Boolean cut | FreeCAD import |
| --- | --- | --- |
| ![SOLIDWORKS Schwarz P import](interop/solidworks-schwarz-p-import.jpg) | ![SOLIDWORKS Schwarz P cut](interop/solidworks-schwarz-p-cut.jpg) | ![FreeCAD Schwarz P import](interop/freecad-schwarz-p-import.jpg) |

## Reproduce the FreeCAD side

From the repository root, with the fixture generators already run (P1-23):

```text
freecadcmd tools/freecad/interop_probe.py -- --file target/freecad-validation/curved-ap242.step --cut
freecadcmd tools/freecad/interop_probe.py -- --file target/freecad-validation/curved-ap214.step --cut
freecadcmd tools/freecad/interop_probe.py -- --file target/freecad-volume/gyroid-sheet.step --cut
freecadcmd tools/freecad/interop_probe.py -- --file target/freecad-volume/schwarz-p-sheet.step --cut
```

Each prints one `FREECAD_INTEROP` JSON record and a summary line, exiting 0
only when the import and cut shapes are valid, closed, positive-volume solids
or solid compounds with clean shape checks. The SOLIDWORKS side is manual
(commercial licence, host-local): open each file in the GUI, answer **Yes** to
Import Diagnostics, then use a Front Plane rectangle `x = -1..4 mm`,
`y = -1..4 mm` with Through All (both directions) for the cut.
