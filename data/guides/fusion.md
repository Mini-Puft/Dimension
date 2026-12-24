# From Fusion to Dimension

A STEP file brings the shape of a part and nothing else. The thread in a tapped hole, the material's proper
name, the part number, the mass and the fits the designer has in mind stay behind in Fusion unless they are
handed over beside the model. Dimension reads such a hand-over by itself.

## The short way

1. In Fusion (through the Fusion connection, or as a script) run the exporter that ships with Dimension,
   `integrations/fusion/dimension_export.py`:

       import sys; sys.path.insert(0, r"C:\Program Files\Dimension\integrations\fusion")
       import importlib, dimension_export; importlib.reload(dimension_export)
       print(dimension_export.export(r"D:\Projects\MyPart"))                      # the active component
       print(dimension_export.export(r"D:\Projects\MyPart", "Bearing pedestal"))   # a component by name

   It writes `<name>.step` and `<name>.dimension.json` into the folder and changes nothing in the design.
2. In Dimension: `import_model(path='D:/Projects/MyPart/<name>.step')`. The result has a `handed_over` entry:
   the title block is filled in (title, drawing number, material, mass) and each thread is tied to its hole.
3. `handoff_details()` lists everything that came across, each with the tool call that puts it on the drawing.
   `add_thread_callout(view=..., hole='H3')` then needs no thread typed in.

## What comes across by itself

- Component name, part number and description; the material's name; the mass.
- Every thread made with Fusion's Thread or tapped Hole feature: designation, class, internal or external,
  length, and where it is, so it finds its hole in the STEP model.
- The design's user parameters with their comments, for reference.

## What the exporter is told, because the design cannot say it

Pass these to `export(...)` when you know them; they are written into the hand-over as given:

- `fits=[{"fit": "H7", "diameter": 47.0, "point": [x, y, z], "direction": [dx, dy, dz]}]`
- `datums=[{"letter": "A", "point": [x, y, z], "normal": [nx, ny, nz], "note": "mounting face"}]`
- `finishes=[{"ra": "1.6", "point": [x, y, z], "note": "bore"}]`
- `general_tolerance="ISO 2768-mK"`, `notes=["BREAK SHARP EDGES 0.3 MAX"]`

Lengths are millimetres and points are in the model's own coordinates, as in the STEP file.

## Without Fusion

Any program, or a person, can write the hand-over file: it is plain JSON named like the model with
`.dimension.json` in place of `.step`, starting `{"schema": "dimension-handoff/1", ...}`. The module
`dimension/handoff.py` documents every key. A file that cannot be read is reported as `handoff_problem` and
the model is imported without it.

## Why not a direct link

Two connections cannot call each other: the assistant calls Fusion, then Dimension. The exchange through a
folder is that hand-off, made in two calls with no clicks, and the files stay behind as a record of exactly
what was drawn.
