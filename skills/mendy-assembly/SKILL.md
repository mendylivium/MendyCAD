---
name: mendy-assembly
description: Use when putting parts together in a Mendy CAD assembly (.mcasm), with components, mates, screws, nuts, washers, pins and bearings, and when making it move with motors, springs and motion keys.
---

# Assemblies in Mendy CAD

An assembly places saved parts (components) and holds them with mates. Plan which part is fixed, how each other part is held, and which motion is left free, before inserting anything.

## Plan

1. **The parts.** Each part is a saved `.mcpart` file. Build and save them first (`mendy-modeling`), in one folder: the folder of the open document, or one the user names. Ask before writing anywhere else.
2. **The fixed part.** The first component inserted is fixed. Make it the frame, base or housing, placed with its origin where the assembly's origin should be.
3. **The mates of each other part.** A part is held when nothing is left free but the motion it should have:
   - a pin in a hole: `concentric`, plus a `coincident` of a shoulder or end face
   - a plate on a plate: `coincident` faces, plus two more mates (two `concentric` holes, or planes)
   - a wheel on an axle that turns: `concentric` and `coincident`, turning left free
   - a ball joint: `concentric` between a ball (sphere face) on one part and a round socket (a sphere cut) in the other; it turns every way
4. **The checks.** Where each component ends up, which are `fully_defined`, and no overlaps (`mendy-checking`).

## Components

- `new_document {"kind": "assembly"}`, then `insert_component {"path": ..., "position": [x, y, z], "rotation_deg": [rx, ry, rz]}`. The second copy of a part is `Name<2>`.
- Many copies of one part: all of them in one call, `insert_component {"path": ..., "positions": [[x, y, z], {"position": [x, y, z], "rotation_deg": [0, 90, 0]}, ...]}`. Evenly spaced ones are a pattern: `component_pattern {"components": ["Post<1>"], "kind": "linear", "direction": "x", "spacing": 1800, "count": 118}`, or `"kind": "circular"` with an `axis`, or `"kind": "follow"` with a pattern or a sketch of a part. The copies follow the original.
- A color for each component: `set_appearance {"components": ["Pipe<3>", "Pipe<4>"], "color": [0.2, 0.5, 0.9]}`. It covers the colors of the part there and leaves the part itself as it is.
- A plan under it all: `insert_component {"path": "<folder>/Site.dxf"}` lays the lines and texts of a DXF on the floor, fixed at the origin. Points of routes snap to its lines; `move_component` with `hidden` hides it.
- Groups with a name, as "Sector 1": `component_group {"name": "Sector 1", "components": ["Route1", "Pump<1>"]}` (a route stands for all it made). `hidden`, `isolate` and `color` are for the whole group, and a drawing can show it alone.
- Look closely with `render_view {"components": ["Valve<1>"]}`, a `box`, or `from` any side; `alone` leaves out what is in the way.
- Insert a part near where it goes: mates move it the shortest way, so a good start avoids flipped results.
- `move_component` places, turns, fixes or frees a component (`fixed`), hides it (`hidden`) or shows it see-through (`transparent`). Its mates are kept and may move it on.
- `get_state` lists the components with their `position`, `fixed` and `fully_defined`, and the mates with their errors.
- A subassembly is inserted like a part (`.mcasm`); `flexible: true` lets its own components move in this assembly.
- `delete_component` takes its mates with it.

## Layout sketches

With an assembly in front, `create_sketch` draws a sketch of the assembly itself: the plan of where things go, such as the centre lines of a frame or the axes of a linkage. Its plane is `"front"`, `"top"`, `"right"`, a `face`, or `{"component": "Base<1>", "plane": "top"}`. Mate components to its lines, circles and points, and `set_dimension` on the sketch then moves them all. `add_relations`, `get_feature`, `list_dimensions`, `rename_feature` and `delete_feature` work on it too. A sketch on a face stays where the face was; it does not follow the component.

## Mates

`add_mate {"kind": ..., "a": ..., "b": ...}`. References are points on the components as they are now:

- `{"face": [x, y, z]}` or `{"edge": [x, y, z]}` (or an index from `list_faces`/`list_edges`, which give `component` too)
- `{"component": "Pin<1>", "plane": "front"}`: a standard plane of a component
- `{"plane": "front"}`: a standard plane of the assembly
- `{"component": "Pin<1>", "coordinate_system": "Joint"}`: a coordinate system made in the part (`add_feature` with `CoordSys`: `origin`, `x`, `z`). `coincident` of two of them brings the origins and all axes together, and the component is fully defined with one mate; `align: false` turns it over. Give parts one where they join, and they are put together without looking for faces.

- `{"sketch": "Sketch1", "entity": "e0"}` or `{"sketch": "Sketch1", "point": "p1"}`: a line, circle or point of a sketch of the assembly itself (below)

| kind | holds | notes |
|---|---|---|
| `coincident` | faces, planes, edges, points together | without `align`, the nearer way is taken; `flip` turns it |
| `concentric` | two round faces or circular edges on one axis | `lock_rotation: true` stops turning about it |
| `distance` | faces a `value` mm apart | |
| `angle` | faces at `value` degrees | |
| `parallel`, `perpendicular`, `tangent`, `lock` | as named | `lock` holds two components fast together |
| `width` | the middle of `b`/`d` midway between `a`/`c` | a tab centred in a slot |
| `hinge` | `concentric` `a`/`b` and `coincident` `c`/`d` in one mate | |
| `slot` | a pin `b` between the two sides `a`, `c` of a slot | |
| `gear` | turns `b` as `a` turns, by `ratio` [teeth of a, teeth of b] | `flip`: the same way (a belt, an internal gear) |
| `rack pinion` | a straight edge `a` of the rack, the pinion's round face `b` | `value`: pitch diameter |
| `screw` | turning with moving along the axis | `value`: mm per turn |
| `cam` | a follower's face `b` riding on the cam's side face `a` | |

After a mate, the moved component sits elsewhere: work the points of the next mate out where it will be, or read `get_state` and `list_faces {"component": ...}`.

## Hardware: screws, nuts, washers, pins, bearings

- **One piece.** `insert_hardware {"kind": "socket head cap screw", "hole": [x, y, z]}` puts standard ISO hardware into a hole.
  - `hole` is a point on the face around the hole, on the side it goes in from.
  - The piece is sized for the hole: clearance, tapped, or a bearing's bore.
  - Its length comes from the material: into a blind hole as long as fits, through a stack with room for a nut.
  - It is mated (concentric and coincident) and sits in counterbores and countersinks.
  - Options: `size`, `length`, `top_washer`, `nut`, `bottom_washer`.
- **Every hole at once.** `smart_fasteners {"top_washer": "plain washer", "nut": "hex nut", "bottom_washer": "plain washer"}` fills every free round hole.
  - Countersinks get countersunk screws; counterbores and blind holes get socket head cap screws; plain through holes get hex screws.
- **Inch.** `"standard": "ansi"` takes ANSI inch sizes: `size` like `"1/4-20"` or `"#10-24"`, pins `"1/4"`, bearings `"R8"`. `length` stays in mm, or is written `"1.25 in"`. Left out, the size is whichever fits the hole best.
- **Other standards.** `"standard"` can also be `"ansi metric"`, `"as"`, `"bsi"`, `"din"`, `"gb"`, `"is"`, `"jis"` or `"ks"`: metric sizes named by that standard (DIN 912, JIS B 1176, GB/T 70.1...). DIN, JIS and KS hex heads and nuts are 17 and 19 mm across flats at M10 and M12. AS, IS and KS have only some kinds (cap screws, hex bolts and screws, nuts, washers).
- **Kinds:** socket head cap screw (ISO 4762), button head screw (ISO 7380), countersunk screw (ISO 10642), hex bolt (ISO 4014), hex screw (ISO 4017), set screw (ISO 4026), hex nut (ISO 4032), nylon lock nut (ISO 10511), plain washer (ISO 7089), large washer (ISO 7093), dowel pin (ISO 8734), deep groove ball bearing (608, 6201...).

Make the holes with `hole {"size": "M6"}` in the parts (clearance, or `tapped: true`), so the hardware fits them. `check_interference` lists screws in tapped holes apart, under `fasteners`: those are not faults.

## Motion

A motion study moves the components the mates leave free. As an animation, the usual, it is kinematic: positions and speeds follow the motors and keys; springs do not push. With `motion_analysis` it reckons with forces (below).

- `add_motor {"kind": "rotary" | "linear", "on": {"face": [x, y, z]}, "profile": "constant", "value": 60}`: RPM or mm/s. Profiles: `constant`, `distance` (`value` degrees or mm over `duration`), `oscillating` (`value` to either side, `hz`), `table` (`points` [[seconds, degrees or mm], ...]).
- `add_spring {"a": ..., "b": ...}` draws a coil spring between two components; `run_motion` gives its length and force. `color: [r, g, b]` (0 to 1) paints it; steel if left out. A circular edge holds an end at its centre: pick the edge of a spring seat.
- `add_motion_key {"time": 2, "mate": "Distance1", "value": 40}` sets a distance or angle mate, or a component's `position`, at a time.
- `run_motion {"duration": 4, "times": [0, 1, 2]}` calculates the study and gives where the components are at those times. Check them against the motion you planned: a gear ratio, a stroke, a stop.

### With gravity and forces

`motion_analysis {"down": "-y"}` makes the study in front a motion analysis: components weigh what their materials say (give every part one first), gravity pulls, springs push, and components that no mate joins stop each other. Components without mates fall freely. Use it for "what motor do I need", "does it tip over", "how fast does it close", "how hard does it hit".

- Which way is down: look at the model first. `friction`, `bounce` (0 to 1), `"gravity": 0` for none.
- `add_force {"kind": "force" | "torque", "on": {"face": [x, y, z]}, "value": 50}` in N or N m, from `start` to `end` seconds; `keep_direction` when it does not turn with the component.
- `add_spring` takes `stiffness` and `damping`; without damping it swings for ever.
- `run_motion` then also returns `analysis`: motor torque and power, mate forces, contact force and speeds, with the most, when that was, and the value at each of the `times`.
- Check it by hand: a level arm needs `mass x 9.81 x distance` of torque, a thing at rest presses with its weight. The forces can be the loads of a study (`mendy-simulation`).

## Worked example: a pin in a plate

Two parts and an assembly, in three batches. `<folder>` is the folder you save into.

The plate, 60 x 40 x 6 mm with a 6.4 mm hole in the middle:

```json
{"commands":[
 {"command":"new_document","params":{"kind":"part"}},
 {"command":"box","params":{"center":[0,0,3],"size":[60,40,6],"name":"Plate"}},
 {"command":"hole","params":{"position":[0,0,6],"diameter":6.4,"name":"PinHole"}},
 {"command":"save_document","params":{"path":"<folder>/Plate.mcpart"}}
],"expect":{"volume_mm3":14206.98}}
```

The pin, 6 mm across and 20 mm long, standing on the origin:

```json
{"commands":[
 {"command":"new_document","params":{"kind":"part"}},
 {"command":"cylinder","params":{"base":[0,0,0],"axis":"z","diameter":6,"height":20,"name":"Pin"}},
 {"command":"save_document","params":{"path":"<folder>/Pin.mcpart"}}
],"expect":{"volume_mm3":565.49}}
```

The assembly: the plate fixed at the origin, the pin inserted beside it, put in the hole, and its top made flush with the plate's top:

```json
{"commands":[
 {"command":"new_document","params":{"kind":"assembly"}},
 {"command":"insert_component","params":{"path":"<folder>/Plate.mcpart"}},
 {"command":"insert_component","params":{"path":"<folder>/Pin.mcpart","position":[50,0,0]}},
 {"command":"add_mate","params":{"kind":"concentric","a":{"face":[3.2,0,3]},"b":{"face":[53,0,10]},"lock_rotation":true}},
 {"command":"add_mate","params":{"kind":"coincident","a":{"face":[20,15,6]},"b":{"face":[1,1,20]}}},
 {"command":"get_state","params":{}},
 {"command":"check_interference","params":{}}
]}
```

- The first mate moves the pin into the hole: from then on its top face is at [0, 0, 20], so the second mate picks it at [1, 1, 20].
- **Expected:** `Pin<1>` at position [0, 0, -14] (its top at z = 6), both components `fully_defined`, and no interference: the pin is 6 mm in a 6.4 mm hole.
