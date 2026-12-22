---
name: mendy-printing
description: Use when a Mendy CAD part or assembly is meant for 3D printing (FDM): designing it to print well, checking walls, fits and overhangs, and exporting STL or 3MF for the user's slicer.
---

# 3D printing from Mendy CAD

A part prints well when it was designed for the layers it is made of. Decide how it will lie on the bed while modelling it. Mendy CAD does not slice: the model goes to the user's slicer.

## Design for printing (FDM, 0.4 mm nozzle)

- **Lay it flat.** The largest flat face goes down; plan the part so it has one. Holes and bosses that stand up print round; holes lying on their side print slightly egg-shaped.
- **Overhangs** up to about 45° from upright print without support. Use a chamfer instead of a fillet on downward edges, and a teardrop or a flat top on horizontal holes.
- **Walls** at least 0.8 mm (two lines), better 1.2 mm or more. Thin ribs under 0.8 mm may not print.
- **Fits.** Printed holes come out about 0.1 to 0.2 mm small: model a hole for a 3 mm pin at 3.2 mm, and leave 0.2 to 0.3 mm between parts that slide.
- **Screws.** Holes for self-tapping screws at the screw's core diameter; heat-set inserts at the insert maker's size; or a hexagonal pocket for a nut.
- **Bridges** up to about 20 mm span print without support.
- **Text** at least 0.6 mm deep or raised, and letters at least 5 mm tall.
- **Strength** is lowest across the layers: lay a part that is pulled along one direction so the layers run along it.

Write these as checks (`mendy-checking`): minimum wall, hole sizes with their allowance, the flat face that goes down.

## Export

- `export {"path": ".../Part.3mf"}` (or `.stl`) writes the model for any slicer. In an assembly the components are written as they are placed.

## To the slicer

The user opens it with Post Process > 3D Printing (right-click the model, or Tools), which asks for Bambu Studio, OrcaSlicer, Prusa EasyPrint or another slicer they choose. The whole part, only the bodies or components selected, or the assembly without its screws and bought parts can be sent. The pieces stay as they are to each other, what is up in the model is up on the printer, and the slicer can split them. Printer, filament, supports and colors are chosen there.

## Report

Say how it should lie on the bed, whether supports are needed, the settings that matter (walls, infill, layer height) with the reason, and which design checks passed. Print time and filament come from the slicer: do not guess them.

```text
Plate, flat face down, no supports. 3 walls, since the M3 holes take the load.
Walls 1.6 mm, holes 3.2 mm for M3 (0.2 mm allowance). Saved as Plate.3mf.
```
