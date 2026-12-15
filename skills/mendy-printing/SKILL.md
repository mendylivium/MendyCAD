---
name: mendy-printing
description: Use when a Mendy CAD part or assembly is meant for 3D printing (FDM): designing it to print well, exporting STL or 3MF, and slicing it with OrcaSlicer for print time, filament and G-code.
---

# 3D printing from Mendy CAD

A part prints well when it was designed for the layers it is made of. Decide how it will lie on the bed while modelling it, then slice it to check time, filament and supports.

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

## Slice

`slice_for_printing` slices the part as it lies on the plate of Post Process > 3D Printing (laid out if there is no plate yet), with OrcaSlicer installed on the computer.

1. `slice_for_printing {"list_presets": true}`: the printer, filament and process presets there are. Use the user's printer; ask when there are several.
2. `slice_for_printing {"printer": ..., "filament": ..., "process": ..., "settings": {...}}`: the print time, filament used and layers. `path` writes the G-code too.
3. `settings` takes OrcaSlicer's keys, with values as text:

| key | example |
|---|---|
| `layer_height` | `"0.2"` |
| `sparse_infill_density` | `"20%"` |
| `wall_loops` | `"3"` |
| `enable_support` | `"1"` |
| `support_type` | `"tree(auto)"` |
| `brim_type` | `"no_brim"` |
| `nozzle_temperature` | `"215"` |

An unknown key is an error, so nothing is sliced with a setting that was ignored.

## Several colors

- Give faces, features or bodies their own appearance (`set_appearance`); each color becomes a filament on the plate.
- An assembly is printed whole: each component keeps its color. Hardware (screws, nuts) is left out.
- The slicer adds a color change between layers when the colors are stacked, or a filament change per line when they lie side by side; the time grows with every change.

## Report

Say how it lies on the bed, the print time, the filament in grams or metres, whether supports are needed, and which design checks passed.

```text
Plate, flat face down: 1 h 12 min, 14.3 g PLA, no supports.
Walls 1.6 mm, holes 3.2 mm for M3 (0.2 mm allowance).
```
