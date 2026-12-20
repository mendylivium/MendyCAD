# mendy-brep

A solid modelling kernel in plain Rust: exact boundary representation, without
C++ and without `unsafe`. It is being written for
[Mendy CAD](https://github.com/mendylivium/MendyCAD), on Windows, Linux and in
the browser, and still being worked on.

A solid is its exact faces, edges and vertices. A hole is a cylinder, not a
ring of triangles; triangles are only made to show or print it.

## What it does

| | |
|---|---|
| Surfaces and curves | Plane, cylinder, cone, sphere, torus, NURBS; line, circle, ellipse, spline, helix |
| Making solids | Extrude, revolve, sweep (also along a helix), loft (also to a point), from triangles |
| Booleans | Union, cut, intersection of any number of solids, of closed and open bodies |
| Edges | Fillets of constant or changing radius, chamfers by distances or angle |
| Faces | Shell, offset, draft, remove and heal, split, freeform |
| Surfaces | Extruded, revolved, swept, lofted, filled, ruled and offset sheets; trim, extend, knit, thicken |
| Bending | Bend, twist, taper, stretch, deform, wrap onto a cylinder or cone |
| Measuring | Volume, area, center and moments; distance, nearest point, inside or outside |
| Meshes | Closed triangle meshes with normals and the face each triangle is of; STL |
| Files | STEP in and out, binary BREP in, its own compact form in and out |

Lengths are in millimetres and angles in radians.

## Use it

```toml
[dependencies]
mendy-brep = { git = "https://github.com/mendylivium/mendy-brep" }
```

```rust
use mendy_brep::{DVec3, Solid};

let block = Solid::cube(DVec3::ZERO, DVec3::new(40.0, 20.0, 10.0));
let hole = Solid::cylinder(4.0, DVec3::Z * 10.0).translate(DVec3::new(20.0, 10.0, 0.0));
let part = (block - hole).build()?;

let upright = part.iter_edge().filter(|e| (e.start_point().z - e.end_point().z).abs() > 9.0);
let part = part.fillet_edges(3.0, upright)?;
Solid::write_step([&part], &mut std::fs::File::create("part.step")?)?;
```

[`examples/bracket.rs`](examples/bracket.rs) is a whole part:

```bash
cargo run --release --example bracket
```

Faces and edges have an `id()`. After an operation, `iter_history()` tells which
new face came from which old one.

Every operation gives a new solid or an error; nothing is changed in place. The
names of the public functions are those of
[cadrum](https://github.com/lzpel/cadrum), so a program written for it needs few
changes.

In the browser (`wasm32-unknown-unknown`) it runs on one thread and needs a
stack of 8 MB: `-C link-arg=-zstack-size=8388608`.

## Tests

```bash
cargo test --release
```

They compare volumes and areas with formulas, check that every mesh closes, and
work through made-up booleans, fillets, shells and drafts.

## Known limits

- A fillet can fail where it leaves a sliver at a corner with tangent edges.
- A fillet on 60 to 80 edges at once takes a few seconds.
- The interface is young and can still change.

Found a solid that comes out wrong? An issue with a STEP file of it, and what
was done to it, is the best help.

## Where it is developed

In the repository of Mendy CAD, under `crates/brep`; this repository has the
same source on its own.

## License

[GNU General Public License v3.0](LICENSE.txt)
