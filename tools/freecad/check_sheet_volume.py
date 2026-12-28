# SPDX-License-Identifier: Apache-2.0
"""Compare FreeCAD's sheet-cell volume with an independent grid integral.

Dev-only, never shipped. Run through FreeCAD's command-line Python from the
repository root:

    freecadcmd tools/freecad/check_sheet_volume.py -- \\
        --preset gyroid --file target/freecad-volume/gyroid-sheet.step
    freecadcmd tools/freecad/check_sheet_volume.py -- \\
        --preset schwarz-p --file target/freecad-volume/schwarz-p-sheet.step
    freecadcmd tools/freecad/check_sheet_volume.py -- \\
        --preset gyroid --file target/freecad-cli/gyroid.step --cell-size 10

The geometry region is the periodic phase-cell sheet
``abs(f(X, Y, Z) - level) <= thickness`` on ``[0, 2*pi]^3``, or the physical
cell ``[0, L]^3`` in millimetres when ``--cell-size L`` is given. Its volume
is computed directly from the preset formula by midpoint sampling on a dense
``samples^3`` grid (default 300 per axis), independently of the Rust tracing,
fitting, B-rep and STEP code. With ``--cell-size L`` the phase-grid volume is
multiplied by ``(L / (2*pi))^3``; the default unset value keeps the phase cell.
The FreeCAD volume is the sum of the closed positive-volume solids read from
the STEP file. The check fails if the STEP shape or any solid is invalid, open,
or reports a shape-check error, or if the relative volume difference exceeds
``tolerance-percent`` (default 1 percent).

On success one sorted JSON ``FREECAD_VOLUME`` record and a pass/fail summary
are printed. The process exits nonzero on any failure. Unhandled Python
exceptions exit 0 under freecadcmd, so every error is caught and turned into a
controlled exit code, and output is flushed before ``sys.exit`` because
FreeCAD bypasses Python's normal shutdown flush.
"""

import argparse
import json
import math
import sys
from pathlib import Path

import numpy as np
import Part

PHASE_CELL = 2.0 * math.pi
PRESET_NAMES = ("gyroid", "schwarz-p")


def clean_check(shape, label, failures):
    """Run FreeCAD's shape check and record a failure instead of raising."""
    try:
        result = shape.check(True)
    except Exception as exc:  # FreeCAD raises when the check finds a problem.
        failures.append(f"{label} shape check raised {type(exc).__name__}: {exc}")
        return False
    if result is None or result is True or (
        isinstance(result, (list, tuple)) and not result
    ):
        return True
    failures.append(f"{label} shape check reported: {result!r}")
    return False


def measure_step(path_text):
    """Read a STEP file and return FreeCAD's metrics and failure list."""
    path = Path(path_text)
    failures = []
    record = {"file": path_text, "ok": False}
    if not path.is_file():
        record["failures"] = [f"file not found: {path_text}"]
        return record

    shape = Part.Shape()
    try:
        shape.read(str(path))
    except Exception as exc:
        record["failures"] = [f"read failed: {type(exc).__name__}: {exc}"]
        return record

    shape_type = shape.ShapeType
    if shape_type not in ("Solid", "Compound"):
        failures.append(f"expected top-level Solid or Compound, got {shape_type}")
    valid = bool(shape.isValid())
    if not valid:
        failures.append("shape is not valid")
    closed = bool(shape.isClosed())
    if not closed:
        failures.append("shape is not closed")
    clean_check(shape, "top-level", failures)

    solids = list(shape.Solids)
    if not solids:
        failures.append("shape contains no solids")
    component_volumes = []
    for index, solid in enumerate(solids):
        label = f"solid {index}"
        if solid.ShapeType != "Solid":
            failures.append(f"{label} is {solid.ShapeType}, not Solid")
        if not bool(solid.isValid()):
            failures.append(f"{label} is not valid")
        if not bool(solid.isClosed()):
            failures.append(f"{label} is not closed")
        volume = float(solid.Volume)
        if not math.isfinite(volume) or volume <= 0.0:
            failures.append(f"{label} volume must be positive and finite, got {volume!r}")
        component_volumes.append(volume)
        clean_check(solid, label, failures)

    if not math.isfinite(float(shape.Volume)):
        failures.append(f"shape volume is not finite: {shape.Volume!r}")
    freecad_volume = math.fsum(component_volumes)
    record.update(
        {
            "shape_type": shape_type,
            "valid": valid,
            "closed": closed,
            "solids": len(solids),
            "shells": len(shape.Shells),
            "faces": len(shape.Faces),
            "edges": len(shape.Edges),
            "vertices": len(shape.Vertexes),
            "freecad_volume": freecad_volume,
            "freecad_shape_volume": float(shape.Volume),
            "solid_volumes": component_volumes,
        }
    )
    record["_failures"] = failures
    return record


def numerical_volume(preset, level, thickness, samples):
    """Integrate ``abs(f - level) <= thickness`` by midpoint grid sampling."""
    step = PHASE_CELL / samples
    coords = (np.arange(samples, dtype=np.float64) + 0.5) * step
    grid_x, grid_y = np.meshgrid(coords, coords, indexing="ij")
    sin_x = np.sin(grid_x)
    cos_x = np.cos(grid_x)
    sin_y = np.sin(grid_y)
    cos_y = np.cos(grid_y)
    count = 0
    if preset == "gyroid":
        for z in coords:
            values = (
                sin_x * cos_y
                + sin_y * math.cos(z)
                + math.sin(z) * cos_x
            )
            count += int(np.count_nonzero(np.abs(values - level) <= thickness))
    elif preset == "schwarz-p":
        base = cos_x + cos_y
        for z in coords:
            values = base + math.cos(z)
            count += int(np.count_nonzero(np.abs(values - level) <= thickness))
    else:
        raise ValueError(f"unsupported preset: {preset}")
    return count * step**3


def parse_args(argv):
    parser = argparse.ArgumentParser(
        prog="check_sheet_volume.py",
        description="Compare a FreeCAD STEP sheet volume with a grid integral.",
    )
    parser.add_argument("--preset", required=True, choices=PRESET_NAMES)
    parser.add_argument("--file", required=True, dest="path")
    parser.add_argument("--level", type=float, default=0.0)
    parser.add_argument("--thickness", type=float, default=0.5)
    parser.add_argument("--cell-size", type=float, default=None)
    parser.add_argument("--samples", type=int, default=300)
    parser.add_argument("--tolerance-percent", type=float, default=1.0)
    return parser.parse_args(argv)


def volume_scale_for_cell_size(cell_size):
    """Return ``(L / (2*pi))^3`` for a physical cell, else 1 for phase units."""
    if cell_size is None:
        return 1.0
    if not math.isfinite(cell_size) or cell_size <= 0.0:
        return None
    try:
        scale = (cell_size / PHASE_CELL) ** 3
    except OverflowError:
        return None
    if not math.isfinite(scale) or scale <= 0.0:
        return None
    return scale


def run(argv):
    if len(argv) >= 2 and Path(argv[1]).name == Path(__file__).name:
        script_args = argv[2:]
    else:
        script_args = argv[1:]
    if script_args and script_args[0] == "--":
        script_args = script_args[1:]
    try:
        args = parse_args(script_args)
    except SystemExit as exc:
        return exc.code if isinstance(exc.code, int) and exc.code else 2

    failures = []
    if not math.isfinite(args.level):
        failures.append(f"level must be finite, got {args.level!r}")
    if not math.isfinite(args.thickness) or args.thickness <= 0.0:
        failures.append(f"thickness must be positive and finite, got {args.thickness!r}")
    if args.samples < 2 or args.samples > 2000:
        failures.append(f"samples must be in 2..=2000, got {args.samples}")
    if not math.isfinite(args.tolerance_percent) or args.tolerance_percent < 0.0:
        failures.append(
            f"tolerance-percent must be non-negative and finite, got {args.tolerance_percent!r}"
        )
    volume_scale = volume_scale_for_cell_size(args.cell_size)
    if volume_scale is None:
        failures.append(
            f"cell-size must be positive and finite in the supported range, got {args.cell_size!r}"
        )

    if args.cell_size is None:
        cell_label = "[0, 2*pi]^3 phase coordinates"
    else:
        cell_label = f"[0, {args.cell_size}]^3 millimetres"
    record = {
        "file": args.path,
        "preset": args.preset,
        "level": args.level,
        "thickness": args.thickness,
        "cell_size_mm": args.cell_size,
        "samples": args.samples,
        "tolerance_percent": args.tolerance_percent,
        "cell": cell_label,
        "volume_scale": volume_scale,
        "ok": False,
        "failures": failures,
    }
    if failures:
        emit(record)
        return finish([record])

    shape_record = measure_step(args.path)
    shape_failures = shape_record.pop("_failures", shape_record.get("failures", []))
    record.update(shape_record)
    failures.extend(shape_failures)

    numeric = None
    if not failures:
        try:
            phase_volume = numerical_volume(
                args.preset, args.level, args.thickness, args.samples
            )
            numeric = phase_volume * volume_scale
            record["phase_volume_numerical"] = phase_volume
        except Exception as exc:
            failures.append(f"numerical volume failed: {type(exc).__name__}: {exc}")
    freecad_volume = record.get("freecad_volume")
    if numeric is not None and freecad_volume is not None:
        if not math.isfinite(numeric) or numeric <= 0.0:
            failures.append(f"numerical volume must be positive and finite, got {numeric!r}")
        else:
            difference_percent = abs(freecad_volume - numeric) / numeric * 100.0
            record["numerical_volume"] = numeric
            record["difference_percent"] = difference_percent
            if difference_percent > args.tolerance_percent:
                failures.append(
                    "FreeCAD volume differs from the numerical volume by "
                    f"{difference_percent:.6f} percent, above the "
                    f"{args.tolerance_percent:.6f} percent tolerance"
                )
    record["failures"] = failures
    record["ok"] = not failures
    emit(record)
    return finish([record])


def emit(record):
    print(
        "FREECAD_VOLUME "
        + json.dumps(record, sort_keys=True, separators=(",", ":"))
    )


def finish(records):
    failed = [record for record in records if not record["ok"]]
    if failed:
        for record in failed:
            print(
                "FREECAD_VOLUME_FAIL "
                + str(record["file"])
                + ": "
                + "; ".join(record["failures"])
            )
        print(f"freecad volume: FAIL ({len(failed)} of {len(records)} checks failed)")
        return 1
    record = records[0]
    print(
        "freecad volume: PASS "
        f"({record['preset']} {record['file']}: FreeCAD "
        f"{record['freecad_volume']:.9f}, numerical "
        f"{record['numerical_volume']:.9f}, difference "
        f"{record['difference_percent']:.6f} percent within "
        f"{record['tolerance_percent']:.6f} percent)"
    )
    return 0


try:
    EXIT_CODE = run(sys.argv)
except SystemExit as exc:
    EXIT_CODE = exc.code if isinstance(exc.code, int) and exc.code else 1
except Exception as exc:  # freecadcmd exits 0 on unhandled exceptions.
    print(f"freecad volume: ERROR {type(exc).__name__}: {exc}", file=sys.stderr)
    EXIT_CODE = 1
# FreeCAD bypasses Python's normal shutdown flush; sys.exit would drop buffered
# output when stdout is redirected to a CI log.
sys.stdout.flush()
sys.stderr.flush()
sys.exit(EXIT_CODE)
