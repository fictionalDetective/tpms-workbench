# SPDX-License-Identifier: Apache-2.0
"""Report FreeCAD import shape metrics and an optional block Boolean cut.

Dev-only, never shipped. Run through FreeCAD's command-line Python from the
repository root:

    freecadcmd tools/freecad/interop_probe.py -- \
        --file target/freecad-volume/schwarz-p-sheet.step --cut

The script reads a STEP file, reports the top-level shape type, validity,
closedness, component counts, volume, surface area and shape-check result, and
optionally subtracts a simple axis-aligned block spanning ``x -1..4``,
``y -1..4``, ``z -5..20`` in model millimetres, matching the SOLIDWORKS
Boolean-cut probe. It emits one sorted JSON ``FREECAD_INTEROP`` record and a
summary, exiting nonzero on any read, shape, cut or validation failure.
Unhandled Python exceptions exit 0 under freecadcmd, so every error is caught
and output is flushed before ``sys.exit``.
"""

import argparse
import json
import math
import sys
from pathlib import Path

import FreeCAD
import Part

CUT_MIN = (-1.0, -1.0, -5.0)
CUT_MAX = (4.0, 4.0, 20.0)


def clean_check(shape, label, failures):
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


def summarize_shape(shape, label, failures):
    shape_type = shape.ShapeType
    valid = bool(shape.isValid())
    closed = bool(shape.isClosed())
    if not valid:
        failures.append(f"{label} is not valid")
    if not closed:
        failures.append(f"{label} is not closed")
    clean_check(shape, label, failures)

    solids = list(shape.Solids)
    component_volumes = []
    for index, solid in enumerate(solids):
        solid_label = f"{label} solid {index}"
        if solid.ShapeType != "Solid":
            failures.append(f"{solid_label} is {solid.ShapeType}, not Solid")
        if not bool(solid.isValid()):
            failures.append(f"{solid_label} is not valid")
        if not bool(solid.isClosed()):
            failures.append(f"{solid_label} is not closed")
        volume = float(solid.Volume)
        if not math.isfinite(volume) or volume <= 0.0:
            failures.append(
                f"{solid_label} volume must be positive and finite, got {volume!r}"
            )
        component_volumes.append(volume)
        clean_check(solid, solid_label, failures)

    volume = math.fsum(component_volumes)
    area = float(shape.Area)
    if not math.isfinite(volume) or volume < 0.0:
        failures.append(f"{label} volume is not finite and non-negative: {volume!r}")
    if not math.isfinite(area) or area < 0.0:
        failures.append(f"{label} area is not finite and non-negative: {area!r}")
    return {
        f"{label}_shape_type": shape_type,
        f"{label}_valid": valid,
        f"{label}_closed": closed,
        f"{label}_solids": len(solids),
        f"{label}_shells": len(shape.Shells),
        f"{label}_faces": len(shape.Faces),
        f"{label}_edges": len(shape.Edges),
        f"{label}_vertices": len(shape.Vertexes),
        f"{label}_volume": volume,
        f"{label}_shape_volume": float(shape.Volume),
        f"{label}_area": area,
        f"{label}_solid_volumes": component_volumes,
    }


def cut_block(shape):
    box = Part.makeBox(
        CUT_MAX[0] - CUT_MIN[0],
        CUT_MAX[1] - CUT_MIN[1],
        CUT_MAX[2] - CUT_MIN[2],
        FreeCAD.Vector(*CUT_MIN),
    )
    return shape.cut(box)


def parse_args(argv):
    parser = argparse.ArgumentParser(
        prog="interop_probe.py",
        description="Report FreeCAD STEP import metrics and optional block cut.",
    )
    parser.add_argument("--file", required=True, dest="path")
    parser.add_argument("--cut", action="store_true")
    return parser.parse_args(argv)


def emit(record):
    print(
        "FREECAD_INTEROP "
        + json.dumps(record, sort_keys=True, separators=(",", ":"))
    )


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
    record = {
        "file": args.path,
        "cut_requested": bool(args.cut),
        "cut_min_mm": list(CUT_MIN),
        "cut_max_mm": list(CUT_MAX),
        "ok": False,
        "failures": failures,
    }
    path = Path(args.path)
    if not path.is_file():
        failures.append(f"file not found: {args.path}")
        emit(record)
        finish(record)
        return 1

    shape = Part.Shape()
    try:
        shape.read(str(path))
    except Exception as exc:
        failures.append(f"read failed: {type(exc).__name__}: {exc}")
        emit(record)
        finish(record)
        return 1

    record.update(summarize_shape(shape, "import", failures))
    if args.cut:
        try:
            cut_shape = cut_block(shape)
        except Exception as exc:
            failures.append(f"cut failed: {type(exc).__name__}: {exc}")
        else:
            record.update(summarize_shape(cut_shape, "cut", failures))

    record["ok"] = not failures
    emit(record)
    finish(record)
    return 0 if record["ok"] else 1


def finish(record):
    if record["ok"]:
        message = (
            f"freecad interop: PASS {record['file']}: "
            f"import {record.get('import_shape_type')} "
            f"{record.get('import_solids')} solid(s) "
            f"volume {record.get('import_volume')}"
        )
        if record.get("cut_requested"):
            message += (
                f"; cut {record.get('cut_shape_type')} "
                f"{record.get('cut_solids')} solid(s) "
                f"volume {record.get('cut_volume')}"
            )
        print(message)
    else:
        print(
            "freecad interop: FAIL "
            + str(record["file"])
            + ": "
            + "; ".join(record["failures"])
        )


try:
    EXIT_CODE = run(sys.argv)
except SystemExit as exc:
    EXIT_CODE = exc.code if isinstance(exc.code, int) and exc.code else 1
except Exception as exc:  # freecadcmd exits 0 on unhandled exceptions.
    print(f"freecad interop: ERROR {type(exc).__name__}: {exc}", file=sys.stderr)
    EXIT_CODE = 1
# FreeCAD bypasses Python's normal shutdown flush; sys.exit would drop buffered
# output when stdout is redirected to a CI or evidence log.
sys.stdout.flush()
sys.stderr.flush()
sys.exit(EXIT_CODE)
