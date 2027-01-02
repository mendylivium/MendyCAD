---
name: mendy-drawings
description: Use when making a 2D drawing (.mcdrw) of a Mendy CAD part or assembly: sheets, standard, section and detail views, dimensions, notes, the title block, a bill of materials, and PDF or DXF export.
---

# Drawings in Mendy CAD

A drawing tells someone else how to make the part. Choose views that show every feature once, clearly, and put each dimension where the shape it sizes is seen best.

## Make it

1. Finish and check the model first (`mendy-checking`): a drawing shows the model as it is, and follows it when it changes.
2. `make_drawing {"paper": "A3", "dimensions": true}` makes the drawing with the standard views of the part or assembly, and puts in the part's dimensions. Call it again later to go back to the drawing there is.
   - `dimension_views`: only these views get dimensions.
   - `bill_of_materials: true` (assemblies): a table of item, part number, description and quantity, with balloons.
3. The reply's `drawing` lists the sheets and views with their names, scales and places. Use those names as `parent`.
4. Look at the sheet with `render_view` (it shows the sheet while a drawing is in front), and fix what is crowded or missing.
5. `export {"path": ".../Part.pdf"}` or `.dxf` writes the sheet in front. `back_to_model` returns to the part.

## Sheets

- `drawing_sheet {"paper": "A3", "scale": [1, 2], "title_block": {"title": ..., "number": ..., "material": ..., "drawn": ...}}` changes the sheet in front. `"language": "fr-FR"` puts the title block, the headers of tables and the hole callouts of all sheets in that language (a new drawing has the language of the program).
- `drawing_sheet {"format": "/path/ours.mcfmt"}` puts a saved title block on the sheet, with its logo; the title, number and other fields of this drawing stay. The user makes one with Edit Sheet Format, Picture, and File, Save Sheet Format. New sheets take the title block of the first sheet, so do this first.
- `drawing_sheet {"new": true, "name": "Sheet2", "paper": "A2"}` adds a sheet and puts it in front; `clear: true` takes its views away.
- Paper sizes in mm: A4 297 x 210, A3 420 x 297, A2 594 x 420, A1 841 x 594, A0 1189 x 841.
- The title block takes the lower right corner, about 180 x 60 mm. Tables and balloons need room round the views.

## Views

`drawing_view {"kind": ..., "at": [x, y]}`: `at` is the middle of the view on the paper, in mm from its lower left corner.

- **Model views:** `front`, `top`, `right`, `left`, `back`, `bottom`, `isometric`, `exploded` (`explode`: how far apart).
- **Section:** `{"kind": "section", "parent": "Drawing View1", "through": [x, y, z], "cut": "vertical", "at": [x, y]}` cuts the model along a line of the parent through that model point, seen from the side `at` is on. It stays in line with its parent unless `aligned: false`.
- **Detail:** `{"kind": "detail", "parent": ..., "center": [x, y, z], "radius": r, "at": [x, y]}`, twice the parent's scale unless `scale`.
- `scale` [paper, model] for one view; `style`: `hidden_removed`, `hidden_visible`, `wireframe`, `shaded_edges`, `shaded`.
- **Pipes and groups (assemblies):** `only` "Drain" or "Route1" shows one group or route alone; `labels` ["size", "length", "slope", "flow"] writes along each pipe, and follows it; `plan: true` draws the DXF plan of the assembly under it. `{"change": "Drawing View1", "labels": [...]}` changes a view that is there.
- `drawing_group_sheets {"names": ["Route1", "Drain"]}` makes a sheet for each, for those who put it together: an isometric view, the cut length on each pipe, the fittings numbered, and their own table. Without `names`: every route.
- `drawing_note {"text": ..., "at": [x, y], "size": 3.5}` for notes: material, finish, general tolerances, "break sharp edges".
- `drawing_table {"rows": [["Mark", "Qty"], ["B1", 4]], "at": [x, y]}` for a table of your own rows (a schedule, a list of cuts), its upper left corner at `at`; with `max_rows` a longer table goes on in further columns beside it, and `drawing_table {"max_rows": 40}` alone splits the Bill of Materials of the sheet in front so; `drawing_line {"points": [[x, y], ...], "style": "thin"}` for plain lines, as of a diagram.

## Good drawings

- **The front view** is the one that shows the most of the part's shape; the others are projected from it.
- **Only the views needed.** A plate needs its face and one edge view; a turned part one view along its axis and a section.
- **Insides by section.** Holes with counterbores, grooves and walls are shown cut open, not with hidden lines.
- **Small features by detail.** A groove or thread runout gets a detail view at a larger scale.
- **Each dimension once,** in the view where its shape is seen true size. Hole callouts come from the hole's own data (`M6 - 6H` for a tapped hole).
- **Scale** so the views fill about two thirds of the sheet, at a standard ratio: 1:1, 1:2, 1:5, 2:1.
- **The title block filled in:** title, drawing number, material and who drew it.

## Worked example

On the plate of the `mendy-modeling` reference (80 x 50 x 6 mm, four counterbored holes), an A3 drawing with dimensions, a section through one hole, a note, and a PDF:

```json
{"commands":[
 {"command":"make_drawing","params":{"paper":"A3","dimensions":true}},
 {"command":"drawing_view","params":{"kind":"section","parent":"Drawing View1","through":[-32,-17,3],"cut":"vertical","at":[300,150]}},
 {"command":"drawing_sheet","params":{"title_block":{"title":"Plate","number":"P-001","material":"6061 aluminium"}}},
 {"command":"drawing_note","params":{"text":"Break all sharp edges.","at":[30,40],"size":3.5}},
 {"command":"export","params":{"path":"<folder>/Plate.pdf"}}
]}
```

**Expected:** the reply of `make_drawing` lists the standard views with dimensions added, the section shows the counterbore 3.3 mm deep, and `<folder>/Plate.pdf` is written.
