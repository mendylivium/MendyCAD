---
name: mendy-simulation
description: Use when the user asks in Mendy CAD whether a part is strong enough, how much it bends, what load it takes, where it would break, at what speed it vibrates, whether it buckles, how warm it gets, whether it survives a fall, how much drag it has in the wind, or how to make it lighter: run a study with simulate, check it against a hand calculation, and report it honestly.
---

# Simulation in Mendy CAD

`simulate` divides the open part or assembly into small tetrahedra and solves how it bends, rings, buckles, warms or takes a fall; for wind it fills the air around it with cells. The answer is only as good as what you say holds the part and what pushes on it.

## Before running

1. **Material.** The part needs one: `set_appearance {"material": "6061 Aluminum"}`. Ask when the user did not say.
2. **Loads as numbers.** 1 kg weighs 9.81 N. State what you assumed when the user gave only words ("a person stands on it": 1000 N, and more when jumping).
3. **What holds it, as it really is held.** `fixed` on the faces that are bolted or welded; `hinge` on a hole with a pin; `roller` on a flat face that only rests. Holding too much makes the part look stronger than it is.
4. **An estimate by hand.** Bending `σ = 6 F L / (b h²)`, pull `σ = F / A`, end deflection `F L³ / (3 E I)`. A study that is far from it is wrong until explained.

Faces are points on them, as for `measure`; do not reuse indexes after the model changed.

## Example: a bar held at one end

100 mm long, 20 wide, 10 high, 100 N down at its end. By hand: `6 · 100 · 100 / (20 · 10²) = 30 MPa` where it is held, and it bends about 0.095 mm.

```json
{"commands": [
  {"command": "box", "params": {"size": [100, 20, 10], "center": [50, 0, 0]}},
  {"command": "set_appearance", "params": {"material": "Plain Carbon Steel"}},
  {"command": "simulate", "params": {"kind": "static",
    "fixtures": [{"type": "fixed", "faces": [[0, 0, 0]]}],
    "loads": [{"type": "force", "value": 100, "direction": "-z", "faces": [[100, 0, 0]]}]}}
]}
```

It answers with `result` in words, `highest_stress` with places, and `stress_error_percent`. When it answers `running`, call `simulation_results` until it is done. To change a study, call `simulate` with its name in `study` and only what is different.

## Other kinds

- **`drop`**: it falls on a hard floor. `"drop": {"height": 1000, "direction": "-y"}` (mm), or `"speed"` in m/s at the floor. No fixtures or loads. The direction says which side hits first: try a face, an edge and a corner, as the corner is often the worst. A real floor gives a little, so the real stress is lower.
- **`airflow`**: `"wind": {"speed": 20, "direction": "x"}` (m/s; `"water": true` for water). Needs no material. Gives the force and the drag coefficient; by hand `F = ½ ρ v² Cd A` with ρ = 1.2 kg/m³ and Cd about 1.05 for a cube and 1.1 to 1.3 for a plate across the wind. It is good for comparing two shapes; expect 10 to 20 % off, more for smooth round shapes in fast air.
- **`topology`**: the fixtures and loads of a static study and `"keep": 50` (percent). Faces that are held or pushed stay; name others in `kept_faces`, such as holes for screws. `"alike_across": ["y"]` keeps both sides the same, `thinnest` forbids thin ribs. `save_stl` writes the shape. It is a guide: model the part after it, then run a static study of that.

## Assemblies

`simulate` in an open assembly takes all its components. `"touching"`: `bonded` (as if welded, the usual), `contact` (they press on each other and slide with `friction`; static only and slower) or `free`. Bolts: `"bolts": [{"faces": [first hole, last hole], "diameter": 8}]`; with bolts use `contact`, or the joint looks stiffer than it is. Something must hold each component: a fixture, a bond, or a bolt.

For things that move, fall or are driven by motors use `motion_analysis` and `run_motion` instead: they give motor torque, mate forces and contact force over time, which can then be the loads of a study here.

## Reading the result

- **Factor of safety** is how many times the loads it takes before it yields. Below 1 it fails. Usual aims: 1.5 to 2 for loads that are well known, 3 or more when people depend on it or the loads are guessed.
- **Stress at a sharp inside corner or at the edge of a fixed face** grows without end as the mesh gets finer: it is not real. Look at the next highest places, or give the corner its fillet.
- **`stress_error_percent` above about 10:** run again with `"fineness": 2` and compare. When the highest stress changes by less than 5 %, the mesh is fine enough.
- **Loads that come and go** break parts far below yield: add `"fatigue": "repeated"` (on and off) or `"reversed"` (a turning shaft, something that shakes) with the `finish` of the surface; the answer then has the life in cycles.
- **Long and thin parts that are pushed:** run `buckling` too. **Parts near motors:** run `frequency`, and keep the first frequency at least 1.3 times above the motor's speed (rpm / 60).

## Report

Say the loads and fixtures you assumed, the highest stress and where, the factor of safety, how far it bends, and what you did not study. Say that it is a guide for design, not a certificate: anything that lives depend on needs a test and an engineer.
