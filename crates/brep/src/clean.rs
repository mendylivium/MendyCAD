//! Faces that go on in one surface made into one, and edges that go on in
//! one curve.

use crate::boolean::divided_by;
use crate::curve::Curve;
use crate::math::*;
use crate::surf::Surf;
use crate::topo::*;
use glam::DVec3;
use crate::hash::{HashMap, HashSet};
use std::sync::Arc;

fn find(r: &mut [usize], mut i: usize) -> usize {
    while r[i] != i {
        r[i] = r[r[i]];
        i = r[i];
    }
    i
}

fn look(f: &F) -> Vec<DVec3> {
    let t = f.trim();
    let mut p = t.inside.clone();
    if let Surf::Plane { .. } = f.s {
        p = f.cos().take(12).map(|c| c.from().p).collect();
    }
    let k = p.len() / 12 + 1;
    p.into_iter().step_by(k).collect()
}

/// Can two faces that share an edge be one?
pub fn one(f: &F, g: &F) -> bool {
    if Arc::ptr_eq(f, g) {
        return true;
    }
    let mut at = look(f);
    if let (Surf::Sheet(a), Surf::Sheet(b)) = (&f.s, &g.s) {
        // Different pieces of spline meet smoothly at most.
        return a == b && f.flip == g.flip;
    }
    if matches!(f.s, Surf::Sheet(_)) || matches!(g.s, Surf::Sheet(_)) {
        return false;
    }
    at.extend(look(g));
    f.s.same(&g.s, &at).is_some_and(|s| s == (f.flip == g.flip))
}

/// The body with fewer faces and edges, and which of them came from which.
pub fn clean(b: &Body) -> (Body, Vec<[u64; 2]>) {
    clean_if(b, &|_, _| true)
}

/// The same, but only for pairs of faces that may be one.
pub fn clean_if(b: &Body, may: &dyn Fn(&F, &F) -> bool) -> (Body, Vec<[u64; 2]>) {
    let n = b.faces.len();
    let uses = b.uses();
    let mut root: Vec<usize> = (0..n).collect();
    let mut keys: Vec<(&*const Edg, &Vec<(usize, usize, usize)>)> = uses.iter().collect();
    keys.sort_by_key(|k| k.1[0]);
    let mut slit: HashSet<*const Edg> = HashSet::default();
    for (e, u) in &keys {
        if u.len() != 2 || b.co(u[0]).fwd == b.co(u[1]).fwd {
            continue;
        }
        let (i, j) = (u[0].0, u[1].0);
        if i == j {
            slit.insert(**e);
            continue;
        }
        if find(&mut root, i) != find(&mut root, j) && may(&b.faces[i], &b.faces[j]) && one(&b.faces[i], &b.faces[j]) {
            let (x, y) = (find(&mut root, i), find(&mut root, j));
            root[x.max(y)] = x.min(y);
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::default();
    for i in 0..n {
        groups.entry(find(&mut root, i)).or_default().push(i);
    }
    let mut from = vec![];
    let mut faces: Vec<F> = vec![];
    for i in 0..n {
        let Some(g) = groups.get(&i) else { continue };
        let f = &b.faces[i];
        let within = |c: &Co| {
            let u = &uses[&Arc::as_ptr(&c.e)];
            u.len() == 2 && b.co(u[0]).fwd != b.co(u[1]).fwd && g.contains(&u[0].0) && g.contains(&u[1].0)
        };
        if g.len() == 1 && !f.cos().any(|c| slit.contains(&Arc::as_ptr(&c.e))) {
            from.push([f.id, f.id]);
            faces.push(f.clone());
            continue;
        }
        let rim: Loop = g.iter().flat_map(|k| b.faces[*k].cos()).filter(|c| !within(c)).cloned().collect();
        let made = if rim.is_empty() { vec![face(f.s.clone(), f.flip, vec![])] } else { divided_by(f, &[rim], &[]) };
        for m in made {
            from.extend(g.iter().map(|k| [m.id, b.faces[*k].id]));
            faces.push(m);
        }
    }
    let b = Body::new(faces);
    let mut b = b;
    for bits in [false, true] {
        let (c, renamed) = edges(&b, bits);
        b = c;
        for f in &mut from {
            if let Some(k) = renamed.get(&f[0]) {
                f[0] = *k;
            }
        }
    }
    (b, from)
}

/// Do two edges go on in one curve?
fn goes_on(a: &Edg, b: &Edg, at: DVec3) -> bool {
    match (&a.c, &b.c) {
        (Curve::Line { d, .. }, Curve::Line { d: e, .. }) => {
            // Both run away from the point, or their far ends would not fit a line.
            let far = |x: &Edg| if x.v[0].p.distance(at) > x.v[1].p.distance(at) { x.v[0].p } else { x.v[1].p };
            let (p, q) = (far(a), far(b));
            d.cross(*e).length() < 1e-6 && (p - at).dot(q - at) < 0.0 && {
                let l = (q - p).normalize();
                ((at - p) - l * (at - p).dot(l)).length() < TOL
            }
        }
        (Curve::Circle { f, r }, Curve::Circle { f: g, r: q }) => (r - q).abs() < TOL && f.o.distance(g.o) < TOL && f.z.cross(g.z).length() < 1e-6,
        (Curve::Ellipse { f, a: p, b: q }, Curve::Ellipse { f: g, a: s, b: t }) => (p - s).abs() < TOL && (q - t).abs() < TOL && f.o.distance(g.o) < TOL && f.z.cross(g.z).length() < 1e-6 && f.x.cross(g.x).length() < 1e-6,
        (Curve::Spline(s), Curve::Spline(t)) => s == t && ((a.b - b.a).abs() < 1e-12 || (a.a - b.b).abs() < 1e-12),
        _ => false,
    }
}

/// Is it one line or arc that lies in bits, each a curve of its own? (Where two
/// faces lie in each other but for the last digits, they part and meet all
/// along, and leave their common edge so.)
fn bits_of_one(run: &[(usize, bool)], es: &[E], v0: &V, v1: &V) -> Option<E> {
    if Arc::ptr_eq(v0, v1) {
        return None;
    }
    let on = |i: usize, d: bool, t: f64| es[i].c.p(es[i].a + (es[i].b - es[i].a) * if d { t } else { 1.0 - t });
    let p: Vec<DVec3> = run.iter().flat_map(|&(i, d)| [0.0, 0.25, 0.5, 0.75].map(|t| on(i, d, t))).collect();
    let l = line_edge(v0, v1);
    if p.iter().all(|p| l.near(*p).1 < TOL) {
        return Some(l);
    }
    let whole = run.iter().map(|x| es[x.0].length()).sum::<f64>();
    let (mut at, mut mid) = (0.0, None);
    for &(i, d) in run {
        let n = es[i].length();
        if at + n >= whole * 0.5 {
            mid = Some(on(i, d, ((whole * 0.5 - at) / n).clamp(0.0, 1.0)));
            break;
        }
        at += n;
    }
    let (f, r) = crate::moved::circle(v0.p, mid?, v1.p)?;
    let e = edge(Curve::Circle { f, r }, 0.0, f.angle(v1.p).rem_euclid(TAU), v0.clone(), v1.clone());
    ((e.length() - whole).abs() < 1e-3 * whole + TOL && p.iter().all(|p| e.near(*p).1 < ON)).then_some(e)
}

/// `bits`: only what is to go through `bits_of_one`.
pub(crate) fn edges(b: &Body, bits: bool) -> (Body, HashMap<u64, u64>) {
    // The edges at each point; only those between the same faces join.
    let es = b.edges();
    if bits && es.iter().filter(|e| e.length() < 0.02).count() < 2 {
        return (b.clone(), HashMap::default());
    }
    let mut at: HashMap<*const Vert, Vec<usize>> = HashMap::default();
    for (i, e) in es.iter().enumerate() {
        at.entry(Arc::as_ptr(&e.v[0])).or_default().push(i);
        if !e.closed() {
            at.entry(Arc::as_ptr(&e.v[1])).or_default().push(i);
        }
    }
    let uses = b.uses();
    let faces_of = |e: &E| {
        let mut v: Vec<usize> = uses[&Arc::as_ptr(e)].iter().map(|u| u.0).collect();
        v.sort();
        v
    };
    let mut joins: HashMap<*const Vert, (usize, usize)> = HashMap::default();
    for (v, l) in &at {
        if let [i, j] = l[..] {
            let (e, f) = (&es[i], &es[j]);
            if (if bits { smooth(e, f, *v) } else { goes_on(e, f, end_point(e, *v)) }) && faces_of(e) == faces_of(f) {
                joins.insert(*v, (i, j));
            }
        }
    }
    if joins.is_empty() {
        return (b.clone(), HashMap::default());
    }
    // Chains of edges, each one way along the first.
    let mut done: HashSet<usize> = HashSet::default();
    let mut new: HashMap<*const Edg, Option<(E, bool)>> = HashMap::default();
    for s in 0..es.len() {
        if done.contains(&s) || es[s].closed() || !es[s].v.iter().any(|v| joins.contains_key(&Arc::as_ptr(v))) {
            continue;
        }
        let mut run: Vec<(usize, bool)> = vec![(s, true)];
        done.insert(s);
        for forward in [true, false] {
            loop {
                let (i, d) = if forward { *run.last().unwrap() } else { run[0] };
                let v = &es[i].v[(d == forward) as usize];
                let Some(j) = joins.get(&Arc::as_ptr(v)) else { break };
                let k = if j.0 == i { j.1 } else { j.0 };
                if !done.insert(k) {
                    break;
                }
                let d = if forward { Arc::ptr_eq(&es[k].v[0], v) } else { Arc::ptr_eq(&es[k].v[1], v) };
                if forward { run.push((k, d)) } else { run.insert(0, (k, d)) }
            }
        }
        if run.len() < if bits { 4 } else { 2 } {
            continue;
        }
        let first = &es[run[0].0];
        let v0 = first.v[!run[0].1 as usize].clone();
        let last = run[run.len() - 1];
        let v1 = es[last.0].v[last.1 as usize].clone();
        let e = match &first.c {
            _ if bits => match bits_of_one(&run, &es, &v0, &v1) {
                Some(e) => e,
                None => continue,
            },
            Curve::Line { .. } => line_edge(&v0, &v1),
            Curve::Circle { .. } | Curve::Ellipse { .. } => {
                let whole: f64 = run.iter().map(|(i, _)| es[*i].b - es[*i].a).sum();
                // The edge runs as its first piece's curve does.
                if run[0].1 {
                    edge(first.c.clone(), first.a, first.a + whole, v0, v1)
                } else {
                    edge(first.c.clone(), first.b - whole, first.b, v1, v0)
                }
            }
            Curve::Spline(_) => {
                let a = run.iter().map(|(i, _)| es[*i].a).fold(f64::INFINITY, f64::min);
                let z = run.iter().map(|(i, _)| es[*i].b).fold(f64::NEG_INFINITY, f64::max);
                if run[0].1 { edge(first.c.clone(), a, z, v0, v1) } else { edge(first.c.clone(), a, z, v1, v0) }
            }
            _ => continue,
        };
        let along = bits || run[0].1 || matches!(first.c, Curve::Line { .. });
        for (n, (i, d)) in run.iter().enumerate() {
            new.insert(Arc::as_ptr(&es[*i]), (n == 0).then(|| (e.clone(), *d == along)));
        }
    }
    let mut renamed = HashMap::default();
    let faces = b
        .faces
        .iter()
        .map(|f| {
            if !f.cos().any(|c| new.contains_key(&Arc::as_ptr(&c.e))) {
                return f.clone();
            }
            let loops = f
                .loops
                .iter()
                .map(|l| {
                    l.iter()
                        .filter_map(|c| match new.get(&Arc::as_ptr(&c.e)) {
                            None => Some(c.clone()),
                            Some(None) => None,
                            Some(Some((e, same))) => Some(Co { e: e.clone(), fwd: c.fwd == *same }),
                        })
                        .collect()
                })
                .collect();
            let n = face(f.s.clone(), f.flip, loops);
            renamed.insert(f.id, n.id);
            n
        })
        .collect();
    (Body::new(faces), renamed)
}

/// Do two edges, one of them tiny, go on in each other there?
fn smooth(e: &E, f: &E, v: *const Vert) -> bool {
    let away = |g: &E| if Arc::as_ptr(&g.v[0]) == v { g.c.tangent(g.a) } else { -g.c.tangent(g.b) };
    e.length().min(f.length()) < 0.02 && away(e).normalize_or_zero().dot(away(f).normalize_or_zero()) < -0.9
}

/// The point of an edge's end that is this vertex.
fn end_point(e: &E, v: *const Vert) -> DVec3 {
    if Arc::as_ptr(&e.v[0]) == v { e.v[0].p } else { e.v[1].p }
}
