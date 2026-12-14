# Mendy CAD: how to model with these tools

Read this once per chat before building anything more than one simple shape. It gives you the command shapes, so you rarely need describe_command.

## Workflow

1. **Look.** Call `get_state`. If the document has features, build into it, or ask before `new_document`, which needs `discard_changes` when there are unsaved changes.
2. **Plan as numbers.** Before the first call, write down:
   - the global variables (sizes the user may change)
   - where the part sits (centre it on the origin, so mirrors and patterns can use the standard planes)
   - every feature, with the world point [x, y, z] you will use for each edge or face pick
   - the volume you expect
3. **Build in stages.** Use one `batch` per stage, and give `expect: {volume_mm3}` so the result is checked. Typical stages:
   1. variables and the base body
   2. fillets, chamfers and shell
   3. holes, cuts and patterns

   A batch is all-or-nothing: on failure the reply names the step, and nothing is kept. Fix that step and send the batch again.
4. **Check.** `ok: true` alone proves nothing. A cut that leaves the volume unchanged has missed; that is reported as an error. Use `mass_properties`, or the `expect` of a batch. Look with `render_view` only when the look matters.
5. **Fix, don't rebuild.** To change a feature, use `edit_feature`, `set_dimension` or `set_equations`. Use `undo` to take back the last change.

## Axes and planes

Units are millimetres and degrees. Each plane maps the sketch's (x, y) to world directions:

| plane | sketch x | sketch y | normal |
|---|---|---|---|
| front | +X | +Y | +Z |
| top | +X | **-Z** | +Y |
| right | **-Z** | +Y | +X |

- **Growth direction.** Bosses grow along the normal; cuts go against it. `reverse` turns either round, and `start_offset` starts this far along the normal.
- **Flat faces.** A face facing the same way as a standard plane sketches with that plane's axes. A face facing the opposite way has its sketch x reversed. The sketch origin is the world origin projected onto the face.
- **Planes.** `plane` is `"front"`, `"top"`, `"right"`, `{"face": [x,y,z]}` or a plane feature's name.

## Picking faces and edges: by a point

Give a point on the edge or face, `[x, y, z]`, worked out from your own numbers. Indices change with every change of the model, so avoid them.

- An edge pick snaps to the nearest edge; use the edge's middle. A corner, where edges meet, is refused.
- A face pick snaps to the nearest face; use a point inside it. A point on the border of two faces is refused.
- A point farther than 5 % of the model's size from anything is refused.
- These all take points: `fillet`, `chamfer` and `shell` (`edges`/`faces`), `{"face": ...}` planes, the `{"edge"|"face": ...}` directions and axes of patterns, mates, motors, and `add_feature` (`face`, `faces`, `edge`, `edges`).
- `list_faces` and `list_edges` are there when you need to look. They accept `body`, `kind` and `component` (and `face` for edges) to keep the answer small.

## Global variables and expressions (designs the user can change)

`set_equations {"globals":[{"name":"L","value":"80"}]}` makes variables. Any number argument may then be an expression:

- `"L"`, `"L/2 - 6"`, `"2*T + 1"`, or with units: `"1 in"`, `"30 deg"`.
- Names of variables and dimensions may be bare or in double quotes.
- The dimension the argument makes is linked to the expression and follows it. The reply lists what was `linked`.
- A plain number never follows a variable.

Linked arguments:
- extrude `depth`, `depth2`, `draft_deg`, `thin`, `start_offset`
- revolve `angle_deg`
- fillet `radius`, chamfer `distance`, shell `thickness`
- hole `diameter`, `depth`, `head_diameter`, `head_depth`, `head_angle_deg`
- pattern `spacing`, `count`, `spacing2`, `count2`, `angle_deg`
- reference_plane `offset`
- sketch entities:
  - rectangle `width`, `height`
  - circle `diameter`
  - slot `width`
  - the coordinates of points: circle and arc `center`, rectangle `center`/`corner`, line and slot `from`/`to`, point `at`. These become dimensions from the origin.
- box and cylinder: all their numbers

`set_equations` also changes and removes variables, and drives existing dimensions (`"dimensions":[{"name":"D1@Sketch1","equation":"L/2"}]`). `list_equations` shows the table.

A table with errors is refused and nothing changes. Check that the design follows its variables: change one with `set_equations`, then compare the volume with your number.

## Shapes without a sketch

These still make an editable sketch and extrusion.

- `box {"center":[x,y,z] | "corner":[x,y,z], "size":[sx,sy,sz], "cut":false}`
- `cylinder {"base":[x,y,z], "axis":"z", "diameter":d, "height":h, "cut":false}`. `base` is the centre of its bottom; the cylinder stands along +axis.
- `hole {"position":[x,y,z] | "positions":[[x,y,z],...], "diameter":d}`. The position(s) lie on one flat face, or on faces of one plane, where the hole starts.
  - `size: "M6"` instead of `diameter` sizes it as the Hole Wizard does (clearance, or with `tapped: true` the tap drill). A tapped hole's callout on a drawing reads `M6 - 6H`; `thread_depth` (blind holes) defaults to twice the size.
  - `depth` defaults to through all.
  - `kind` is `simple`, `counterbore` (with `head_diameter`, `head_depth`) or `countersink` (with `head_diameter`, `head_angle_deg`).

Use these for plates, blocks, bosses, standoffs, pins and holes. Sketch when the profile is anything else.

## Sketches

`create_sketch {"plane":..., "entities":[...]}` draws everything in one call. Ends that meet are joined. A closed contour inside another is a hole in it.

| type | arguments |
|---|---|
| `line` | `from`, `to`; `construction: true` makes a centerline (to revolve about) |
| `polyline` | `points`, `closed` |
| `rectangle` | `center` or `corner` (lower left), `width`, `height`; a centre rectangle keeps its centre |
| `circle` | `center`, `diameter` |
| `arc` | `center`, `start`, `end`; it runs counterclockwise from start to end |
| `slot` | `from`, `to` (the arc centres), `width` |
| `polygon` | `center`, `diameter` across the corners, `sides` |
| `spline` | `points`, `closed` |
| `point` | `at` |
| `text` | `text`, `at`, `height`, `font`, `align`, `angle_deg`, `along` |

- **Reply.** It gives `created` (the sketch's name) and `drawn`: per entity its `entities` and `points` numbers.
- **Relations.** `add_relations` takes those numbers, written as `"p4"`, `"e2"` or `"origin"`. Angles are in degrees.
- **Example.** `{"Distance":{"a":"origin","b":"p4","value":20,"orient":"Horizontal"}}`.

## Features

- **Naming.** Every command that makes a feature takes `name`; name each one.
- `extrude {"sketch", "depth", "cut", "end":"blind"|"through_all"|"mid_plane", "reverse", "depth2", "thin", "start_offset", "merge"}`
- `revolve {"sketch", "angle_deg":360, "cut"}`. It turns about the sketch's first centerline; `cut: true` is a revolved cut (a groove).
- `fillet {"edges":[[x,y,z]], "radius"}`. One point takes the whole tangent chain.
- `chamfer {"edges":[[x,y,z]], "distance"}`
- `shell {"thickness", "faces":[[x,y,z]]}`. The faces are removed. A free-form loft (a car body) may be refused or take minutes; make such a loft thin instead (below) and cut the opening.
  - Fillet outside edges before shelling.
  - Round the rim of the opening after shelling.
- `linear_pattern {"features":[names], "direction":"x"|{"edge":[x,y,z]}, "spacing", "count"}`, plus `direction2`, `spacing2`, `count2`. The count includes the original.
- `circular_pattern {"features":[names], "axis":"z"|{"face":[x,y,z] on a cylinder}, "count", "angle_deg":360}`
- `mirror {"features":[names], "plane"}`
- `reference_plane {"base", "offset"}`
- **Loft** (`add_feature {"kind":{"Loft":{"sketches":[...], "cut":false, "ruled":false, "more":{...}}}}`): profiles in order, each one closed contour; the first or last may be a sketch of one point. `more` takes:
  - `guides`: sketches of curves the surface follows between the profiles (a roofline, a fender crest); each should pass through every profile. They shape what lies between profiles, so fewer profiles are needed.
  - `centerline`: a curve the middles of the sections follow.
  - `start` / `end`: `{"kind":"NormalToProfile","length":1}` leaves the profile square to its plane (a rounded tip at a point profile).
  - `thin`: `{"thickness":1, "cap_ends":true}` makes a wall instead of a solid, closed at the first and last profile; `outward: true` puts it outside. Use it for bodies and covers, then cut the opening.
- **Other features.** Many more (sweep, loft, helix, wrap, thread, sheet metal, surfaces and others) are made with `add_feature`. `list_commands {"filter": word}` finds them, and `describe_command {"commands":["feature:Wrap"]}` gives a working example to change.

## Assemblies: hardware (screws, nuts, washers, pins, bearings)

- **One piece.** `insert_hardware {"kind":"socket head cap screw", "hole":[x,y,z]}` puts standard ISO hardware into a hole.
  - `hole` is a point on the face around the hole, on the side it goes in from.
  - The piece is sized for the hole: clearance, tapped, or a bearing's bore.
  - Its length comes from the material: into a blind hole as long as fits, through a stack with room for a nut.
  - It is mated (concentric and coincident) and sits in counterbores and countersinks.
  - Options: `size`, `length`, `top_washer`, `nut`, `bottom_washer`.
- **Every hole at once.** `smart_fasteners {"top_washer":"plain washer","nut":"hex nut","bottom_washer":"plain washer"}` fills every free round hole.
  - Countersinks get countersunk screws; counterbores and blind holes get socket head cap screws; plain through holes get hex screws.
- **Inch.** `"standard":"ansi"` takes ANSI inch sizes (ASME B18.3, B18.2.1, B18.2.2, B18.22.1): `size` like `"1/4-20"` or `"#10-24"`, pins `"1/4"`, bearings `"R8"`. `length` stays in mm, or is written `"1.25 in"`. Left out, the size is whichever fits the hole best.
- **Kinds:**
  - socket head cap screw (ISO 4762)
  - button head screw (ISO 7380)
  - countersunk screw (ISO 10642)
  - hex bolt (ISO 4014)
  - hex screw (ISO 4017)
  - set screw (ISO 4026)
  - hex nut (ISO 4032)
  - nylon lock nut (ISO 10511)
  - plain washer (ISO 7089)
  - large washer (ISO 7093)
  - dowel pin (ISO 8734)
  - deep groove ball bearing (608, 6201...)

## Drawings

`make_drawing` (paper A4 to A0) puts the standard views of the part or assembly on a sheet; `dimensions: true` adds the part's dimensions, `bill_of_materials: true` a table and balloons for an assembly. Then build the sheets like a draftsman:

- `drawing_sheet {new: true, name, paper, scale: [1, 5], title_block: {title, number, material, drawn}}` adds a sheet and makes it the one in front; `clear: true` empties it.
- `drawing_view {kind, at: [x, y]}`: `at` is the middle of the view on the paper, in mm from the lower left corner (A3 is 420 x 297, A2 594 x 420, A1 841 x 594). Model views: front, top, right, left, back, bottom, isometric, exploded.
- A section: `{kind: "section", parent: "Drawing View1", through: [x, y, z], cut: "vertical", at}` cuts the model along a line of the parent through that point, seen from the side `at` is on.
- A detail: `{kind: "detail", parent, center: [x, y, z], radius, at}`, twice the parent's scale unless `scale`.
- `drawing_note {text, at, size}` for notes. The reply of each names the view; give those names as `parent`.

Leave room: the title block takes the lower right corner (about 180 x 60 mm), tables and balloons go round the views.

## Worked example: a plate with four counterbored holes that follows its variables

One batch, in an empty part:

```json
{"commands":[
 {"command":"set_equations","params":{"globals":[{"name":"L","value":"80"},{"name":"W","value":"50"},{"name":"T","value":"6"},{"name":"inset","value":"8"}]}},
 {"command":"box","params":{"center":[0,0,"T/2"],"size":["L","W","T"],"name":"Plate"}},
 {"command":"fillet","params":{"edges":[[40,25,3],[-40,25,3],[40,-25,3],[-40,-25,3]],"radius":5,"name":"Corners"}},
 {"command":"create_sketch","params":{"plane":{"face":[0,0,6]},"entities":[{"type":"point","at":["-(L/2 - inset)","-(W/2 - inset)"]}],"name":"HolePoint"}},
 {"command":"hole","params":{"sketch":"HolePoint","diameter":3.4,"kind":"counterbore","head_diameter":6.5,"head_depth":3.3,"name":"Hole"}},
 {"command":"linear_pattern","params":{"features":["Hole"],"direction":"x","spacing":"L - 2*inset","count":2,"direction2":"y","spacing2":"W - 2*inset","count2":2,"name":"Holes"}}
],"expect":{"volume_mm3":23335.15}}
```

**How the expected volume is worked out:**
- Plate: `L*W*T - 4*r²*(1 - π/4)*T`, with r = 5.
- Each hole: `π*1.7²*(T - 3.3) + π*3.25²*3.3`.
- Total: 23335.15 mm³.

After `set_equations {"globals":[{"name":"L","value":"120"}]}` the volume is 35335.15 mm³, and the holes stay 8 mm from the corners.

## Traps

- **Top plane.** Its sketch y is world -Z: a point at world z = 10 is sketch y = -10.
- **Missed cuts.** A cut that removes nothing is an error. Check which way it goes: cuts go against the plane's normal unless `reverse`.
- **Shell order.** Shell after the outside fillets. Shelling bodies with lofted or swept faces can fail.
- **Revolve axis.** It needs a construction line in its sketch, and the profile must stay on one side of it.
- **Concave corners.** Chamfers of concave corners between two curves can fail. A fillet works there.
- **The user's work.** A command fails while the user is in a sketch or a command. Ask them to finish it.

## Errors and what to do

| Error | Do |
|---|---|
| `... has no argument X. Its arguments: ...` | Use one of the names listed. |
| `The argument X is missing. ... takes: {...}` | Give it, as the schema shows. |
| `No edge is near [..]: the nearest is N mm away` | Work the point out again: the middle of the edge, on the model as it is now. |
| `... is where edges i and j meet` | Give a point along the edge, not its end. |
| `'X' is not a number, and as an expression: ...` | Make the variable first with `set_equations`, or check its name. |
| `Step n (cmd) failed: ...` | Nothing was kept. Fix step n and send the whole batch again. |
| `The steps ran, but the volume is ...` | The model is kept. Look at what differs from your plan, then fix or `undo`. |
| `The user is in the middle of a sketch or a command.` | Ask the user to finish or cancel it. |
