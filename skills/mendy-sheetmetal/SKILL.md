---
name: mendy-sheetmetal
description: Use when building or changing a sheet metal part in Mendy CAD (brackets, covers, chassis, enclosures bent from one sheet): base flange, edge flanges and hems, miter flanges, sketched bends, jogs, forms, converting a shelled solid, and the flat pattern as DXF.
---

# Sheet metal in Mendy CAD

A sheet metal part is one sheet of one thickness, cut flat and bent. Every feature keeps that: plan the part as a base and the flanges bent from its edges, with one thickness, one bend radius and one K-factor, so the flat pattern comes out right.

## Plan

- **The sheet:** thickness, inside bend radius (often equal to the thickness) and K-factor (0.5 if the user has no bend table; 0.3 to 0.45 for tight bends in steel).
- **The base:** the largest flat face, or the profile seen along the bends.
- **The flanges:** for each, the edge it starts from (a point on the edge, from your numbers), its length, angle and which side the material goes.
- **The checks:** the bounding box when bent, and the size of the flat pattern.

## Features

All are made with `add_feature`. `describe_command {"commands": ["feature:EdgeFlange"]}` gives a full example of any of them. Edges and faces are points on them, sketches their names.

- **Base flange or tab**, from a sketch:
  `{"Extra": {"SheetBase": {"sketch": "Outline", "thickness": 2, "radius": 2, "k": 0.5, "depth": 10, "mid_plane": false, "reverse": false}}}`
  - A closed contour makes a flat tab, grown along the sketch plane's normal.
  - An open profile (an L, a U) makes a bent sheet `depth` long.
- **Edge flange or hem** along straight edges of the sheet:
  `{"Extra": {"EdgeFlange": {"edges": [[x, y, z]], "length": 25, "angle_deg": 90, "radius": null, "place": "MaterialInside", "start": 0, "end": 0, "reverse": false}}}`
  - `radius: null` takes the sheet's. `angle_deg: 180` makes a hem.
  - `place`: `MaterialInside` (its outside where the edge was, so the outer size stays), `MaterialOutside`, `BendOutside`.
  - `start`, `end`: set the flange back from the ends of the edge. `miter`: neighbouring flanges meet along a miter, this far apart. `relief: true` cuts reliefs beside a bend shorter than its edge.
- **Miter flange** (`MiterFlange`): a profile of lines and arcs carried along edges that meet, mitered at the corners:
  `{"Extra": {"MiterFlange": {"sketch": "Lip profile", "edges": [[x, y, z], [x, y, z]], "radius": null, "place": "MaterialInside", "gap": 0.5, "start": 0, "end": 0, "relief": true}}}`
  - Draw the profile on a plane square to the first edge, from the corner of the sheet. Sharp corners get the bend radius, arcs keep their own.
  - The line is the face of the sheet it begins on: from the lower edge going up it is the outside of the wall, so its length is the full height.
  - `start` and `end` keep the two ends of the run free, not the mitered corners.
- **Swept flange** (`SweptFlange`): an open profile of lines carried along straight edges, a bend at each corner.
- **Sketched bend** (`SketchedBend`): a bend along a line drawn on a flat face.
- **Jog** (`Jog`): two bends that set part of the sheet off by `offset`.
- **Form** (`Form`): louvers, dimples, beads, or a forming tool part, at the points of a sketch.
- **Closed corner** (`ClosedCorner`): flanges that meet at a corner are run on to close the gap.
- **Gusset** (`SheetGusset`): a gusset pressed over a bend to stiffen it, hollow behind; `faces` are points on the flat faces of its two sides, `how` its place, depth (or `d1`, `d2`), width and rounds. Put it after Fold; Unfold does not work on a sheet with one, the flat pattern does.
- **Unfold / Fold** (`Unfold`, `Fold`): to cut across a bend, put `Unfold` first (`bends`: points on round faces of bends, empty for all; `fixed`: a point on the flat face that stays), then the cut, then `Fold`.
- **Bend allowance** (`SheetBase.allow`): `"KFactor"` (with `k`), `{"Allowance": mm}` or `{"Deduction": mm}` for each bend.
- **From a solid** (`ConvertSheet`): a shelled box (one wall thickness) becomes sheet metal; sharp corners become bends, the others are ripped.

## Flat pattern

- `export {"path": ".../Part.dxf"}` of a sheet metal part writes its flat pattern: the outline, and the bend lines on their own layer.
- Check the flat size against your own: the length of each flange plus the bend allowance, `angle × (radius + k × thickness)` per bend (angle in radians).

## Good sheet metal

- **Flanges at least** about four times the thickness long, or the brake cannot hold them.
- **Holes away from bends:** at least two thicknesses plus the radius from a bend, or they stretch.
- **One radius everywhere,** so one tool bends the whole part.
- **Reliefs** where a bend ends inside the sheet, so it does not tear.

## Worked example: a channel

A 100 x 60 mm base, 2 mm thick, with a 25 mm flange up along each short side. On the Top plane the sheet grows along +Y.

```json
{"commands":[
 {"command":"new_document","params":{"kind":"part"}},
 {"command":"create_sketch","params":{"plane":"top","entities":[{"type":"rectangle","center":[0,0],"width":100,"height":60}],"name":"Outline"}},
 {"command":"add_feature","params":{"kind":{"Extra":{"SheetBase":{"sketch":"Outline","thickness":2,"radius":2,"k":0.5,"depth":10,"mid_plane":false,"reverse":false}}},"name":"Base"}},
 {"command":"add_feature","params":{"kind":{"Extra":{"EdgeFlange":{"edges":[[50,2,0],[-50,2,0]],"length":25,"angle_deg":90,"radius":null,"place":"MaterialInside","start":0,"end":0,"reverse":false}}},"name":"Sides"}},
 {"command":"mass_properties","params":{}},
 {"command":"export","params":{"path":"<folder>/Channel.dxf"}}
]}
```

**Expected:** the `bounding_box` from [-50, 0, -30] to [50, 25, 30] (the flanges keep the outer size, `MaterialInside`), and `<folder>/Channel.dxf` holds the flat pattern with two bend lines.
