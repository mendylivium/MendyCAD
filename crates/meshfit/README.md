# mendy-meshfit

Convert Mesh's fitting: a closed triangle mesh is painted into face groups, each
group is fitted a plane, cylinder, cone, sphere or torus, and the part is given
back as faces on those surfaces with the edges and vertices where they meet.
Faces no primitive holds stay planar facets. Math only: building the solid from
it is the kernel's job (`mendy-kernel`, `Kernel::reconstruct_mesh`).

## Where it comes from

The `.rs` files are those of `untessellator-core` from
[untessellator-rs](https://github.com/romanjumper/untessellator-rs), tag
`v0.4.0` (commit `5934bc113e3aa29a8eee5e523dbc34c1843d6c3d`), as mirrored in
SolidCraft (`crates/feature-mesh-fit/src/untessellator`); upstream's `lib.rs` is
`lib.rs` here. untessellator-rs is a Rust port of the
[Untessellator](https://github.com/h0witzer/Untessellator) studio's geometry,
by Derek Van Allen and the Untessellator contributors and CNCKitchen (Stefan
Elitz). Both are MIT: `LICENSE-MIT` and `LICENSE-UNTESSELLATOR` keep their
notices. Upstream's `parallel` feature (rayon) is left off: it runs on one thread.
