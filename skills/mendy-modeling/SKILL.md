---
name: mendy-modeling
description: Use when building a new part in Mendy CAD (a plate, bracket, enclosure, flange, shaft, knob or any other solid) through its MCP tools such as batch, execute, box, extrude and fillet, or when a Mendy CAD session spends many tool calls or tokens.
---

# Modeling a part in Mendy CAD

Work the part out as numbers, build it in a few `batch` calls, and let each batch check itself with `expect`. A clean part takes three or four batches. The command shapes, plane axes, picking rules and traps are in `reference.md` next to this file; read it before the first build, so you do not need to explore the command list.

## Before the first call

1. In Mendy CAD's chat or any MCP client, call `skill {"name": "mendy-modeling"}`: it returns this file and `reference.md`. Elsewhere, read `reference.md`.
2. Call `get_state`. If the document already has features, build into it, or ask before `new_document`: that throws away unsaved work unless the user agrees (`discard_changes`).
3. When the user says "this", "these" or "the selected", use what they have selected. Every reply ends with `[Selected in Mendy CAD now: ...]` while something is selected, with the faces and edges in the form the tools take.
4. Write the plan down:
   - the global variables: every size the user may want to change
   - where the part sits: centred on the origin, so that mirrors and patterns can use the standard planes
   - every feature, in order, with the world point [x, y, z] you will use for each face or edge pick
   - the volume and the bounding box you expect

## Design intent

Build the part the way it will be changed later, not only the way it looks now.

- **Base feature first.** Start from the profile that says most about the part, on the standard plane it lies in: the outline of a plate on Top, the section of a shaft on Front for a revolve.
- **Sizes as variables.** A size the user may change is a global variable, and every feature that depends on it uses an expression (`"L/2 - inset"`). A plain number never follows a variable.
- **Fully defined sketches.** A sketch made by `create_sketch` gets its dimensions from the numbers you give. A sketch drawn freely, with `polyline` or `spline`, needs `add_relations` until `get_state` shows it `fully defined`.
- **Feature order.** Bosses, then cuts, then fillets and chamfers, then shell, then patterns and mirrors of what is finished. Round outside edges before shelling; round the opening after.
- **Symmetry.** Mirror and pattern what repeats instead of drawing it again, so a change to one copy changes all of them.
- **Names.** Give every feature a `name` that says what it is (`Base`, `Boss`, `MountHoles`). The user reads them in the tree.

## Build

- **Stages.** One `batch` per stage, each with `expect {"volume_mm3": ...}`:
  1. variables, the base feature and the bosses
  2. fillets, chamfers and shell
  3. holes, cuts and patterns
- **A failed batch changes nothing.** The reply names the step and the reason. Fix that step and send the whole batch again.
- **The volume does not match.** The steps ran and the model is kept. Compare with your plan, then fix the feature (`edit_feature`) or `undo`. Do not send the batch again, or the features are made twice.
- **Risky steps alone.** A boolean between curved faces that touch, a shell of a lofted body, or anything you have not done before goes in a batch of its own, so that a failure does not take the rest with it.
- **Names in the same batch.** A later step may use the `name` an earlier step gave, so there is no need to stop and read names back.

## Check

`ok: true` alone proves nothing. Before saying the part is done, check it against your numbers:

- the volume (the `expect` of each batch)
- the size, with `mass_properties` (bounding box) or `measure`
- the critical dimensions: hole diameters and positions, wall thickness, distances between faces, with `measure`
- that it follows its variables: change one with `set_equations`, compare the volume with the one you work out, and set it back

The `mendy-checking` skill lists the checks and the commands for each. Look at the part with `render_view` when its look matters or the user asks to see it.

## When something fails

The table of errors at the end of `reference.md` says what each one means. The usual causes:

- a pick point that is not on the model as it is now: work it out again from your numbers
- a cut going the wrong way: cuts go against the plane's normal unless `reverse`
- a sketch on the Top plane with the wrong sign: its sketch y is world -Z
- the user is in the middle of a sketch or a command: ask them to finish it

Change what failed; do not start the part again.
