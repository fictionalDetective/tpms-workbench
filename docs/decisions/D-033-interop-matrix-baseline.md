# D-033: Interop matrix baseline and gyroid multi-body finding

- **Status:** accepted (2026-12-28, under the user's `go` instruction to
  continue through the deferred items)
- **Date:** 2026-12-28
- **Deciders:** project maintainer
- **Guide:** §18.7 manual checks; §18.8 P1-24; §18.9 exit criterion 2 and 6
- **Related:** D-008, D-027, D-031, D-032, P1-18, P1-22, P1-23, P1-24, P1-25

## Context

P1-22 and P1-23 validate STEP exports in FreeCAD only. The guide's real
definition of STEP validity is the manual interop matrix: open the same files
in at least one commercial CAD system and one other free viewer, recording
whether they open, whether they arrive as solids or only surfaces, any healing
messages, and whether a Boolean cut with a simple block succeeds. P1-24's done
criterion is a committed matrix with results and screenshots.

The current pipeline produces four representative files: the synthetic curved
solid in AP242 and AP214, and the real gyroid and Schwarz P phase-cell sheets
from P1-23. The gyroid cell is known from P1-18/D-027 to have three closed
components in one cell (one main shell and two corner pockets); Schwarz P has
one.

## Decision

Establish the **P1-24 interop matrix baseline** in `docs/interop-matrix.md`:

- **Tools** - commercial CAD: local **SOLIDWORKS Premium 2021 SP5.1**
  (`29.5.1.0001`) on Windows 10 Pro 19045, driven through the GUI and the
  SolidWorks API for deterministic body/volume metrics; free viewer/editor:
  **FreeCAD 26.3.0** on Windows and the pinned official Linux x86_64 AppImage
  (D-031 hash) under WSL Ubuntu 24.04.3.
- **Files** - the same files are used in both tools: `curved-ap242.step`
  (7,729 bytes, SHA-256 `8bbd0b96...`), `curved-ap214.step` (7,694 bytes,
  `edd1bd4e...`), `gyroid-sheet.step` (1,009,777 bytes, `440a87bd...`),
  `schwarz-p-sheet.step` (272,907 bytes, `3c5bcd74...`) from the P1-22/P1-23
  generators on this host.
- **Probe** - each import is recorded as top-level/solid body counts, volumes
  and areas. The Boolean probe subtracts the same vertical block
  `x = -1..4 mm`, `y = -1..4 mm` through the full Z extent of each part (all
  fixtures lie within `z = 0..12 mm`; SOLIDWORKS: rectangle on Front Plane,
  Through All both directions, `Cut-Extrude1`; FreeCAD: `shape.cut(box spanning
  z = -5..20 mm)` via the dev-only `tools/freecad/interop_probe.py`).
  Volume and area values are recorded in millimetres and cubic millimetres; the
  phase cells are numerically 2π mm because the STEP writer declares
  millimetres on phase coordinates.
- **Screenshots** - committed under `docs/interop/` for SOLIDWORKS import
  diagnostics and Boolean-cut results and for FreeCAD imports; links live in
  the matrix.
- **No exit-criterion waiver** - the matrix records what the tools actually
  show. The gyroid cell opens as **three valid closed solid bodies**, not one,
  in both SOLIDWORKS and FreeCAD, and its Boolean cut leaves two valid solids.
  Phase 1 exit criterion 2 ("single valid solid ... with no healing needed")
  therefore remains open for a future gyroid specimen/cell decision (for
  example a different thickness or level, or a documented multi-body
  specimen); this decision does not claim that criterion is met. Schwarz P and
  the synthetic curved solid do import as one solid body with no healing.

## Consequences

- P1-24 is satisfied by a committed, repeatable manual matrix with results and
  screenshots; no CI job is added for commercial CAD because SOLIDWORKS
  licensing and GUI automation are host-local.
- The FreeCAD side gets a small dev-only probe script, `interop_probe.py`,
  which records headless metrics and the block cut on both Windows and Linux
  FreeCAD 26.3.0; it is not part of the Rust test gate.
- Future releases grow `docs/interop-matrix.md`; P1-25's CLI should expose the
  gyroid specimen parameters so the single-solid open item can be resolved in
  the exit-criteria specimen rather than silently waived.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Treat FreeCAD alone as the matrix | The guide explicitly asks for a commercial CAD system plus another free viewer; FreeCAD CI already exists (P1-22/P1-23). |
| Use eDrawings/Blender as the free viewer | FreeCAD 26.3 already provides an independent kernel and headless measurement, and screenshots show the same files; adding another viewer would not change the matrix finding. |
| Report gyroid as one solid because the three volumes sum | Both kernels expose three solid bodies; reporting one solid would hide the topology and falsely claim exit criterion 2. |
| Require a Boolean union to make gyroid one solid before committing the matrix | The corners are separate closed components and the guide's probe is a simple-block cut; fixing gyroid topology is a geometry/specimen task, not part of the manual interop matrix. |
