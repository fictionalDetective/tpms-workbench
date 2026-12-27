# SPDX-License-Identifier: Apache-2.0
"""Validate exported STEP solids with headless FreeCAD. Dev-only, never shipped.

Run through FreeCAD's command-line Python from the repository root:
    freecadcmd tools/freecad/validate_step.py -- FILE [FILE ...]
    freecadcmd tools/freecad/validate_step.py -- --self-test

The `--` separator stops FreeCAD from parsing our arguments as FreeCAD options.
Each file must read as exactly one top-level Solid that is valid, closed, has
positive finite volume and passes FreeCAD's shape check. The process exits
nonzero on any failure. Unhandled Python exceptions exit 0 under freecadcmd,
so every error is caught and turned into a controlled sys.exit code.
"""

import json
import math
import shutil
import sys
import tempfile
from pathlib import Path

import Part


def validate_shape(shape):
    """Return ``(metrics, failures)`` for one FreeCAD shape."""
    failures = []
    if shape.ShapeType != "Solid":
        failures.append(f"expected top-level Solid, got {shape.ShapeType}")
    solids = len(shape.Solids)
    if solids != 1:
        failures.append(f"expected exactly 1 solid, got {solids}")
    valid = bool(shape.isValid())
    if not valid:
        failures.append("shape is not valid")
    closed = bool(shape.isClosed())
    if not closed:
        failures.append("shape is not closed")
    volume = float(shape.Volume)
    if not math.isfinite(volume) or volume <= 0.0:
        failures.append(f"volume must be positive and finite, got {volume!r}")
    check_ok = False
    try:
        check_result = shape.check(True)
    except Exception as exc:  # FreeCAD may raise instead of returning a diagnostic.
        failures.append(f"shape check raised {type(exc).__name__}: {exc}")
    else:
        check_ok = (
            check_result is None
            or check_result is True
            or (isinstance(check_result, (list, tuple)) and not check_result)
        )
        if not check_ok:
            failures.append(f"shape check reported: {check_result!r}")
    metrics = {
        "shape_type": shape.ShapeType,
        "valid": valid,
        "closed": closed,
        "solids": solids,
        "shells": len(shape.Shells),
        "faces": len(shape.Faces),
        "edges": len(shape.Edges),
        "vertices": len(shape.Vertexes),
        "volume": volume,
        "area": float(shape.Area),
        "check_ok": check_ok,
    }
    return metrics, failures


def validate_file(path_text):
    """Read and validate one STEP file, returning a JSON-serializable record."""
    path = Path(path_text)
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
    metrics, failures = validate_shape(shape)
    record.update(metrics)
    record["failures"] = failures
    record["ok"] = not failures
    return record


def emit(record):
    print(
        "FREECAD_VALIDATION "
        + json.dumps(record, sort_keys=True, separators=(",", ":"))
    )


def self_test():
    """Check that a valid box passes and an invalid solid is rejected."""
    failures = []
    box = Part.makeBox(10.0, 10.0, 10.0)
    _, box_failures = validate_shape(box)
    if box_failures:
        failures.append("valid box was rejected: " + "; ".join(box_failures))

    open_shell = Part.makeShell(box.Faces[:-1])
    invalid_solid = Part.makeSolid(open_shell)
    _, invalid_failures = validate_shape(invalid_solid)
    if not invalid_failures:
        failures.append("invalid solid was accepted")

    temp_dir = tempfile.mkdtemp(prefix="tpms-freecad-selftest-")
    try:
        invalid_path = Path(temp_dir) / "invalid.step"
        try:
            invalid_solid.exportStep(str(invalid_path))
        except Exception as exc:
            failures.append(
                f"could not export invalid fixture: {type(exc).__name__}: {exc}"
            )
        else:
            record = validate_file(str(invalid_path))
            emit(record)
            if record["ok"]:
                failures.append("invalid STEP file was accepted")
            elif not record.get("failures"):
                failures.append("invalid STEP file had no diagnostic")
    finally:
        shutil.rmtree(temp_dir, ignore_errors=True)

    if failures:
        for failure in failures:
            print("SELFTEST_FAIL " + failure)
        return 1
    print(
        "SELFTEST_PASS "
        + "valid box accepted; invalid solid rejected: "
        + "; ".join(invalid_failures)
    )
    return 0


def run(argv):
    """Dispatch CLI arguments passed after the script path."""
    # freecadcmd's argv is [freecadcmd, script.py, *script_args].
    if len(argv) >= 2 and Path(argv[1]).name == Path(__file__).name:
        args = argv[2:]
    else:
        args = argv[1:]
    if args and args[0] == "--":
        args = args[1:]
    if not args:
        print(
            "usage: freecadcmd tools/freecad/validate_step.py -- "
            "FILE [FILE ...] | -- --self-test",
            file=sys.stderr,
        )
        return 2
    if args in (["--self-test"], ["self-test"]):
        return self_test()

    records = [validate_file(arg) for arg in args]
    for record in records:
        emit(record)
    failed = [record for record in records if not record["ok"]]
    if failed:
        for record in failed:
            print(
                "FREECAD_VALIDATION_FAIL "
                + record["file"]
                + ": "
                + "; ".join(record["failures"])
            )
        print(
            f"freecad validation: FAIL ({len(failed)} of {len(records)} files invalid)"
        )
        return 1
    print(f"freecad validation: PASS ({len(records)} files valid)")
    return 0


try:
    EXIT_CODE = run(sys.argv)
except SystemExit:
    raise
except Exception as exc:  # freecadcmd exits 0 on unhandled exceptions.
    print(f"freecad validation: ERROR {type(exc).__name__}: {exc}", file=sys.stderr)
    EXIT_CODE = 1
# FreeCAD bypasses Python's normal shutdown flush; sys.exit would drop buffered
# output when stdout is redirected to a CI log.
sys.stdout.flush()
sys.stderr.flush()
sys.exit(EXIT_CODE)
