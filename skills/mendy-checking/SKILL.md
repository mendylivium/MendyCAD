---
name: mendy-checking
description: Use together with mendy-modeling, mendy-editing or mendy-assembly in Mendy CAD, whenever a part or assembly is built or changed: decide the checks with their numbers before building, then prove each one with measure, mass_properties, list_faces and check_interference before saying it is done.
---

# Checking a design in Mendy CAD

A command that answers `ok: true` only says it ran. The part is right when every number the request implies has been measured and matches. Decide those numbers before the first build call, and report each one at the end.

## Before building: write the checks

For each, the value you expect and the command that measures it:

| Check | Expected, for example | Command |
|---|---|---|
| volume | 23335.15 mm³ | `expect` of the `batch`, or `mass_properties` |
| overall size | 80 x 50 x 6 mm | `mass_properties` (`bounding_box`) |
| a critical dimension | thickness 6 mm, slot 8.2 mm wide | `measure` between two faces |
| hole size | M6 clearance: 6.4 to 6.6 mm | `measure` of the hole's face (`diameter`) |
| hole count and places | 4 holes, 64 x 34 mm apart | `list_faces {"kind": "cylinder", "radius": 1.7}`, `measure` (`axis_distance`) |
| wall thickness | at least 2 mm | `measure` between the inside and outside faces |
| angles | 90° between the flange and the base | `measure` (`angle_deg`) |
| fit and clearance | no overlap; 0.5 mm gap | `check_interference`, `measure` (`distance`) |
| parts placed | each component where the plan puts it | `get_state` (`components`, `fully_defined`) |
| mass | only against a weight budget, with a material set | `mass_properties` |
| follows its variables | the volume for another `L` | `set_equations`, then `mass_properties` |

Pick checks the request actually implies. A bracket for an M6 screw needs the hole size; a box for a battery needs the inside size; a pulley needs its bore and its diameter.

## measure

`measure {"a": ..., "b": ...}` takes `{"face": [x, y, z]}`, `{"edge": [x, y, z]}` (points on them, or indexes) or `{"point": [x, y, z]}`.

- **One face or edge** (`a` only): its kind, area or length, center, normal of a flat face, and the `diameter` and axis of a round one.
- **Two of them:**
  - `distance`: the smallest distance between them (0 when they touch)
  - `normal_distance`: between parallel flat faces or straight edges, measured square to them
  - `angle_deg`: between flat faces or straight edges that are not parallel
  - `axis_distance`: between the axes of two parallel round faces (hole spacing)
  - `center_distance` and `delta` [dX, dY, dZ]: between the centers of circles, or between points

`measure` only reads, so it may go into a `batch` with the build: the reply then holds each step's numbers.

## Stop and look when

- the volume or the bounding box is not the one you worked out
- `get_state` shows an error on any feature, even one you did not touch
- a sketch is `over defined`
- a hole count, a distance or an angle differs from the plan by more than its tolerance
- `check_interference` lists an overlap you did not intend (screws in tapped holes are listed apart, under `fasteners`); its `center` and `box` say where it is, which tells which feature to look at

Find the cause (`get_feature`, `measure`, `render_view`), fix that feature, and measure again. Do not report the part as done while a check fails: say which check fails and by how much.

## Never

- Reuse a face or edge index after the model changed: indexes are renumbered by every change. Use points, or list again.
- Take a picture as proof of a size: `render_view` shows the look, `measure` gives the number.
- Leave a variable changed after testing it: set it back to the user's value.

## Does it follow its variables?

For each variable the user may change:

1. Work out the volume, or the dimension that depends on it, for a second value, often the smallest and the largest the user may want.
2. `set_equations` with that value, then `mass_properties` or `measure`, and `get_state` for errors.
3. Set it back.

A feature that fails at a value the user may use (a hole that leaves the part, a fillet too big for a thin wall) is a finding: report it, and suggest a limit or an equation that keeps it in range.

## Worked example

On the plate of the `mendy-modeling` reference (80 x 50 x 6 mm, four holes 3.4 mm with counterbores, 8 mm in from the corners), every check in one batch:

```json
{"commands":[
 {"command":"measure","params":{"a":{"face":[-30.3,-17,1]}}},
 {"command":"measure","params":{"a":{"face":[-30.3,-17,1]},"b":{"face":[33.7,-17,1]}}},
 {"command":"measure","params":{"a":{"face":[0,0,6]},"b":{"face":[0,0,0]}}},
 {"command":"list_faces","params":{"kind":"cylinder","radius":1.7}},
 {"command":"mass_properties","params":{}}
]}
```

**Expected:**
- the hole: `diameter` 3.4 mm
- two holes along X: `axis_distance` 64 mm (`L - 2*inset`)
- the plate: `normal_distance` 6 mm (`T`)
- four faces of radius 1.7: four holes
- `bounding_box` from [-40, -25, 0] to [40, 25, 6], volume 23335.15 mm³
