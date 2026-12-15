---
name: mendy-editing
description: Use when changing, fixing or extending a part that already exists in Mendy CAD: new sizes, a feature that fails or is wrong, a feature added in the middle, sizes that should follow variables, versions of a part (configurations), or what the user has selected.
---

# Changing a part in Mendy CAD

An existing part carries the intent of whoever built it. Change the feature that holds the size, keep the rest, and check that what depends on it still builds.

## Find out first

1. `get_state`: the features in order with their errors, the bodies, the bounding box, the selection, and whether the user is busy. Sketches show `fully defined`, `under defined` or `over defined`.
2. `list_equations`: the global variables and the dimensions they drive. A size that comes from a variable is changed there, not in the feature.
3. `get_feature {"name": ...}`: every parameter of one feature, as `edit_feature` takes them. For a sketch: its points, entities and relations, with their numbers.
4. `list_dimensions`: every dimension, like `D1@Sketch1`, with its value.
5. When the user says "this" or "the selected", read the `[Selected in Mendy CAD now: ...]` line at the end of a reply, or `user_selection` in `get_state`.

Do not guess the structure from the picture: read it.

## Change in the right place

| The user wants | Do |
|---|---|
| a size that is a variable to change | `set_equations {"globals": [{"name": "L", "value": "120"}]}` |
| a sketch dimension to change | `set_dimension {"name": "D1@Sketch1", "value": 25}` |
| a size to follow a variable from now on | `set_equations {"dimensions": [{"name": "D1@Sketch1", "equation": "L/2"}]}` |
| a feature parameter to change (depth, radius, count, end condition) | `edit_feature {"name": ..., "changes": {...}}` with only the keys that change |
| a feature left out for now | `suppress_feature {"name": ..., "suppressed": true}` |
| a feature gone for good | `delete_feature`: it takes what depends on it too; say so first |
| a clearer name | `rename_feature` |
| versions of the same part (short and long, M6 and M8) | `set_configurations`, with the variables or dimensions that differ as columns |
| the last change taken back | `undo` (and `redo`) |

`edit_feature` merges what you give into what `get_feature` shows: `{"Fillet": {"radius": 3}}` changes the radius and keeps the edges. A feature cannot become one of another kind; delete it and make the new one.

## A feature that fails

- Read its error in `get_state`. A failing feature does not stop the rest: the features after it are built without it, which may hide the cause.
- **A missing face or edge.** The model changed under a feature that picked it. Give the pick again, as a point on the model as it is now: `edit_feature` with the new `edges` or `faces`.
- **A sketch that does not close.** `check_sketch`, then `repair_sketch` for gaps and overlaps.
- **An over defined sketch.** `get_feature` on it, and remove the relation or dimension that fights another.
- **A cut that removes nothing.** It goes the wrong way: `edit_feature` with `reverse: true`.
- **A wall too thin for a shell or a fillet too big for its edge.** Make the number smaller, or round fewer edges.

## Keep the user's work safe

- A failed command changes nothing, and every change can be undone by the user with Ctrl+Z.
- Do not save, export or open over files the user did not ask you to change. `new_document` and `open_document` need `discard_changes` when there are unsaved changes: ask before giving it.
- A command fails while the user is in a sketch or a command (`user_is_busy`). Ask them to finish or cancel it.

## Check after every change

Compare with the number you work out, not with "it built". The `expect` of a `batch` does this in the same call. Then look at the features after the one you changed: they must still build (`get_state` shows no errors).

## Worked example

On the plate of the `mendy-modeling` reference (variables `L`, `W`, `T`, `inset`, features `Plate`, `Corners`, `HolePoint`, `Hole`, `Holes`): make it 8 mm thick with 8 mm corners, and leave out three of the four holes for now.

```json
{"commands":[
 {"command":"set_equations","params":{"globals":[{"name":"T","value":"8"}]}},
 {"command":"edit_feature","params":{"name":"Corners","changes":{"Fillet":{"radius":8}}}},
 {"command":"suppress_feature","params":{"name":"Holes","suppressed":true}}
],"expect":{"volume_mm3":31408.32}}
```

**The volume worked out:**
- Plate: `L*W*T - 4*r²*(1 - π/4)*T` = 31560.5 mm³, with T = 8 and r = 8.
- One hole is left (the pattern is suppressed, its seed stays): `π*1.7²*(T - 3.3) + π*3.25²*3.3` = 152.2 mm³.
- Total: 31408.32 mm³. With the pattern back (`"suppressed": false`), four holes: 30951.79 mm³.
