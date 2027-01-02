# SPDX-License-Identifier: Apache-2.0
"""Validate P2-00 STEP shells with headless FreeCAD (dev-only, never shipped).

Run from the repository root through FreeCAD's command-line Python:

    freecadcmd experiments/p2-00-thickness/freecad_check.py -- \
        experiments/p2-00-thickness/out/verify-a/const.step \
        experiments/p2-00-thickness/out/verify-a/linear.step

Each file is read with the raw STEP reader and is never healed, fixed, sewn,
fused or split. The script reports the top-level shape, every solid, every
shape check result, volumes and areas, and exits nonzero if any solid is
invalid, open or fails `check(True)`. Unhandled Python exceptions exit 0 under
freecadcmd, so every error is caught and turned into a controlled exit code
and output is flushed before exit.
"""

import json
import math
import sys
from pathlib import Path

import Part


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


def inspect_file(path_text):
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
    valid = bool(shape.isValid())
    closed = bool(shape.isClosed())
    if not valid:
        failures.append("top-level shape is not valid")
    if not closed:
        failures.append("top-level shape is not closed")
    clean_check(shape, "top-level", failures)

    solids = list(shape.Solids)
    if not solids:
        failures.append("shape contains no solids")
    solid_records = []
    for index, solid in enumerate(solids):
        label = f"solid {index}"
        solid_type = solid.ShapeType
        solid_valid = bool(solid.isValid())
        solid_closed = bool(solid.isClosed())
        if solid_type != "Solid":
            failures.append(f"{label} is {solid_type}, not Solid")
        if not solid_valid:
            failures.append(f"{label} is not valid")
        if not solid_closed:
            failures.append(f"{label} is not closed")
        volume = float(solid.Volume)
        if not math.isfinite(volume) or volume <= 0.0:
            failures.append(f"{label} volume must be positive and finite, got {volume!r}")
        clean_check(solid, label, failures)
        solid_records.append(
            {
                "type": solid_type,
                "valid": solid_valid,
                "closed": solid_closed,
                "volume": volume,
                "area": float(solid.Area),
                "shells": len(solid.Shells),
                "faces": len(solid.Faces),
                "edges": len(solid.Edges),
                "vertices": len(solid.Vertexes),
            }
        )

    total_volume = math.fsum(item["volume"] for item in solid_records)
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
            "shape_volume": float(shape.Volume),
            "total_solid_volume": total_volume,
            "area": float(shape.Area),
            "solid_details": solid_records,
            "healing": "none",
            "failures": failures,
            "ok": not failures,
        }
    )
    return record


def main(argv):
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    files = [item for item in argv if not item.startswith("-")]
    if not files:
        print("FREECAD_P2_00_ERROR no STEP files given")
        return 2
    all_ok = True
    for path in files:
        record = inspect_file(path)
        print("FREECAD_P2_00 " + json.dumps(record, sort_keys=True, separators=(",", ":")))
        if not record["ok"]:
            all_ok = False
            for failure in record.get("failures", []):
                print(f"FREECAD_P2_00_FAIL {path}: {failure}")
    sys.stdout.flush()
    return 0 if all_ok else 1


try:
    EXIT_CODE = main(sys.argv[1:])
except SystemExit:
    raise
except Exception as exc:  # freecadcmd exits 0 on unhandled exceptions.
    print(f"FREECAD_P2_00_ERROR {type(exc).__name__}: {exc}")
    EXIT_CODE = 3
sys.stdout.flush()
sys.stderr.flush()
sys.exit(EXIT_CODE)
