//! File > Export > GLB: the model as it is shown, with its colors and
//! appearances, for web pages. Patterns and decals are not written.

use crate::state::Cad;
use mendy_document::gltf::{Body, Look, glb};
use mendy_document::looks::Appearance;
use std::collections::HashMap;

fn linear(c: [f32; 3]) -> [f32; 3] {
    c.map(|c| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) })
}

fn look_of(a: &Appearance) -> Look {
    let name = if a.name.trim().is_empty() { "Color" } else { a.name.trim() };
    // As in the view: glass is never quite gone.
    Look { name: name.into(), color: linear(a.color), alpha: 1.0 - a.transparency.clamp(0.0, 1.0) * 0.95, metallic: a.metallic, roughness: a.roughness.max(0.03), glow: a.glow }
}

/// What can be seen of the model, or these bodies of it.
pub fn write(cad: &Cad, only: Option<&[usize]>) -> Result<Vec<u8>, String> {
    let out = &cad.out;
    let m = &out.mesh;
    let mut looks: Vec<Look> = vec![];
    let mut number = |l: Look| looks.iter().position(|x| *x == l).unwrap_or_else(|| {
        looks.push(l);
        looks.len() - 1
    });
    let own: Vec<Look> = cad.looks.list.iter().map(look_of).collect();
    let part = Appearance { color: cad.doc.color, ..cad.doc.look.clone().unwrap_or_else(|| crate::looks::plain(cad.doc.color)) };
    let (part, plain) = (look_of(&part), look_of(&crate::looks::plain([0.5; 3])));
    // The look of each triangle's face, looked up once for each kind.
    let mut listed: HashMap<usize, usize> = HashMap::new();
    let mut tinted: HashMap<[u32; 3], usize> = HashMap::new();
    // A component of one body needs no group round it.
    let mut count: HashMap<u32, usize> = HashMap::new();
    out.labels.iter().for_each(|l| *count.entry(l.comp).or_default() += 1);
    let several = |i: usize| out.labels.get(i).filter(|l| count.get(&l.comp).is_some_and(|n| *n > 1)).map(|l| (l.comp, l.name.clone()));
    let mut bodies: Vec<Body> = (0..out.bodies.len()).map(|i| Body { name: cad.body_name(i), of: several(i), ..Default::default() }).collect();
    let mut at: HashMap<(usize, u32), u32> = HashMap::new();
    let mut last = usize::MAX;
    for (k, t) in m.indices.chunks_exact(3).enumerate() {
        let f = m.tri_face.get(k).copied().unwrap_or(usize::MAX);
        let Some(info) = out.faces.get(f) else { continue };
        let i = info.solid;
        if match only { Some(o) => !o.contains(&i), None => cad.body_hidden(i) } {
            continue;
        }
        let Some(b) = bodies.get_mut(i) else { continue };
        let look = match cad.looks.face.get(f).copied().filter(|n| *n > 0) {
            Some(n) => {
                let n = n as usize - 1;
                *listed.entry(n).or_insert_with(|| number(own.get(n).unwrap_or(&part).clone()))
            }
            // Plain: the part's color, or in an assembly each part's own.
            None => match cad.tint.get(k) {
                Some(c) if cad.in_assembly() => *tinted.entry([c[0], c[1], c[2]].map(f32::to_bits)).or_insert_with(|| number(Look { color: [c[0], c[1], c[2]], ..plain.clone() })),
                _ => *listed.entry(usize::MAX).or_insert_with(|| number(part.clone())),
            },
        };
        // The triangles of a body follow each other.
        if last != i {
            at.clear();
            last = i;
        }
        let corners = [t[0], t[1], t[2]].map(|c| {
            *at.entry((i, c)).or_insert_with(|| {
                b.points.push(m.positions[c as usize]);
                b.normals.push(m.normals.get(c as usize).copied().unwrap_or([0.0, 1.0, 0.0]));
                b.points.len() as u32 - 1
            })
        });
        match b.parts.iter_mut().find(|p| p.0 == look) {
            Some(p) => p.1.extend(corners),
            None => b.parts.push((look, corners.to_vec())),
        }
    }
    let name = if cad.doc.name.trim().is_empty() { "Mendy CAD model" } else { cad.doc.name.as_str() };
    glb(name, &bodies, &looks, env!("CARGO_PKG_VERSION"))
}
