"""Hand a Fusion component to Dimension: its STEP file plus what STEP does not carry.

Run inside Fusion, through the Fusion connection or as a script:

    import sys; sys.path.insert(0, r"D:\\Projects\\Dimension\\integrations\\fusion")
    import importlib, dimension_export; importlib.reload(dimension_export)
    print(dimension_export.export(r"D:\\Projects\\MyPart"))                    # the active component
    print(dimension_export.export(r"D:\\Projects\\MyPart", "Bearing pedestal")) # a component by name

It writes ``<name>.step`` and ``<name>.dimension.json`` into the folder and returns their paths. Dimension's
``import_model(path=...)`` then reads both: the title block is filled in and every thread is tied to its hole.
Nothing in the Fusion design is changed. Lengths are written in millimetres.
"""

import json
import os
import re

import adsk.core
import adsk.fusion

CM = 10.0  # Fusion's internal centimetres to millimetres


def _xyz(p):
    return [round(p.x * CM, 5), round(p.y * CM, 5), round(p.z * CM, 5)]


def _dir(v):
    return [round(v.x, 6), round(v.y, 6), round(v.z, 6)]


def _safe(name):
    return re.sub(r'[<>:"/\\\\|?*]+', "_", name).strip() or "part"


def _threads(component):
    rows = []
    for feature in component.features.threadFeatures:
        try:
            info = feature.threadInfo
            # The faces the feature made; its input faces can only be read with the timeline rolled back.
            for face in feature.faces:
                geo = face.geometry
                if geo.surfaceType != adsk.core.SurfaceTypes.CylinderSurfaceType:
                    continue
                row = {"designation": info.threadDesignation, "class": info.threadClass, "internal": bool(info.isInternal), "point": _xyz(geo.origin), "direction": _dir(geo.axis), "diameter": round(geo.radius * 2 * CM, 4)}
                if not feature.isFullLength:
                    try:
                        row["depth"] = round(feature.threadLength.value * CM, 4)
                    except Exception:
                        pass
                rows.append(row)
        except Exception as error:  # one odd thread must not lose the rest
            rows.append({"skipped": str(error)})
    for hole in component.features.holeFeatures:
        try:
            info = getattr(hole, "threadInfo", None) if getattr(hole, "isTapped", False) or getattr(hole, "holeTapType", None) not in (None, 0) else None
            if info is None:
                continue
            for face in hole.sideFaces:
                geo = face.geometry
                if geo.surfaceType != adsk.core.SurfaceTypes.CylinderSurfaceType:
                    continue
                rows.append({"designation": info.threadDesignation, "class": info.threadClass, "internal": True, "point": _xyz(geo.origin), "direction": _dir(geo.axis), "diameter": round(geo.radius * 2 * CM, 4)})
                break
        except Exception:
            continue
    return [r for r in rows if "designation" in r]


def _parameters(design, component):
    rows = []
    try:
        for p in design.userParameters:
            rows.append({"name": p.name, "expression": p.expression, "unit": p.unit, "comment": p.comment})
    except Exception:
        pass
    return rows


def _fits(parameters, component):
    """A user parameter whose comment names a fit ("fit H7", "H7/g6") hands that fit over with its diameter."""
    rows = []
    for p in parameters:
        m = re.search(r"\\b([A-Za-z]{1,2}\\d{1,2})(?:\\s*/\\s*([A-Za-z]{1,2}\\d{1,2}))?\\b", p.get("comment") or "")
        if m and "fit" in (p.get("comment") or "").lower():
            p["fit"] = m.group(0)
    return rows


def export(folder, component_name=None, general_tolerance=None, notes=None, datums=None, finishes=None, fits=None):
    """Write <name>.step and <name>.dimension.json into ``folder``. Returns {"step": ..., "details": ...}.

    ``datums``, ``finishes`` and ``fits`` are passed through as given (lists in the form the hand-over file
    documents) for what the design itself cannot say; threads, material, mass, names and parameters are read
    from the design.
    """
    app = adsk.core.Application.get()
    design = adsk.fusion.Design.cast(app.activeProduct)
    if design is None:
        raise RuntimeError("Open a Fusion design first.")
    component = design.activeComponent
    if component_name:
        found = [c for c in design.allComponents if c.name == component_name]
        if not found:
            raise RuntimeError("No component named %r. Components: %s" % (component_name, ", ".join(c.name for c in design.allComponents)))
        component = found[0]
    if component.bRepBodies.count == 0 and component.allOccurrences.count == 0:
        raise RuntimeError("The component %r holds no bodies: open the design that has the part, or name the component." % component.name)
    os.makedirs(folder, exist_ok=True)
    name = _safe(component.name)
    step = os.path.join(folder, name + ".step")
    manager = design.exportManager
    manager.execute(manager.createSTEPExportOptions(step, component))

    details = {"schema": "dimension-handoff/1", "source": "Fusion " + app.version, "name": component.name, "units": "inch" if design.unitsManager.defaultLengthUnits in ("in", "ft") else "mm"}
    if component.partNumber:
        details["part_number"] = component.partNumber
    if component.description:
        details["description"] = component.description
    try:
        material = component.material or (component.bRepBodies.item(0).material if component.bRepBodies.count else None)
        if material is not None:
            details["material"] = material.name
    except Exception:
        pass
    try:
        details["mass_kg"] = round(component.getPhysicalProperties(adsk.fusion.CalculationAccuracy.MediumCalculationAccuracy).mass, 5)
    except Exception:
        pass
    threads = _threads(component)
    for sub in component.allOccurrences:
        try:
            threads += _threads(sub.component) if sub.transform.isEqualTo(adsk.core.Matrix3D.create()) else []
        except Exception:
            pass
    details["threads"] = threads
    parameters = _parameters(design, component)
    _fits(parameters, component)
    details["parameters"] = parameters
    if general_tolerance:
        details["general_tolerance"] = general_tolerance
    for key, value in (("notes", notes), ("datums", datums), ("finishes", finishes), ("fits", fits)):
        if value:
            details[key] = value
    companion = os.path.join(folder, name + ".dimension.json")
    with open(companion, "w", encoding="utf-8") as handle:
        json.dump(details, handle, ensure_ascii=False, indent=1)
    return {"step": step, "details": companion, "threads": len(threads), "material": details.get("material"), "mass_kg": details.get("mass_kg")}
