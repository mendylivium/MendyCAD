//! Studies made, run and read by AI programs.

use super::{Found, fresh, new_study, num, open_study, poll, run, studies, studies_mut, study};
use crate::state::Cad;
use mendy_document::simulation::{FINISHES, Fatigue, Dropped, Item, StudyKind, Touching, Toward, Way, What, Wind};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, String>;

pub const ARGS: &str = r#"{"study":{"type":"string","description":"Name of a study to change and run again; without it a new one is made"},"kind":{"type":"string","enum":["static","frequency","buckling","thermal","drop","airflow","topology"],"description":"drop: it falls on a hard floor (drop); airflow: a wind tunnel (wind); topology: the same fixtures and loads as static, with less material (keep)"},"fixtures":{"type":"array","description":"What holds the part. type: fixed, roller (flat faces that slide), hinge (round faces that turn), cylinder (round faces; radial, around, axial: booleans, what is held), moved (x, y, z in mm; those left out are free)","items":{"type":"object","properties":{"type":{"type":"string","enum":["fixed","roller","hinge","cylinder","moved"]},"faces":{"type":"array","description":"Points [x,y,z] on the faces, or their indexes"},"radial":{"type":"boolean"},"around":{"type":"boolean"},"axial":{"type":"boolean"},"x":{"type":"number"},"y":{"type":"number"},"z":{"type":"number"}},"required":["type","faces"]}},"loads":{"type":"array","description":"type and value: force (N), pressure (MPa, into the face), torque (N m, round faces), bearing (N, round faces), gravity (times that of the earth), centrifugal (rpm, about a round face), warm (the whole part, deg C); in a thermal study temperature (deg C), power (W), flux (W/m2), convection (W/m2K, with around in deg C), radiation (emissivity, with around). direction: normal (into the face), x, y, z, -x, -y or -z","items":{"type":"object","properties":{"type":{"type":"string","enum":["force","pressure","torque","bearing","gravity","centrifugal","warm","temperature","power","flux","convection","radiation"]},"value":{"type":"number"},"faces":{"type":"array"},"direction":{"type":"string"},"per_face":{"type":"boolean"},"reverse":{"type":"boolean"},"around":{"type":"number"}},"required":["type","value"]}},"element_size":{"type":"number","description":"mm; chosen when left out"},"fineness":{"type":"number","description":"1 usual, 2 twice as fine"},"touching":{"type":"string","enum":["bonded","contact","free"],"description":"Bodies that touch act as one (bonded), press and rub (contact, static only), or do not feel each other"},"friction":{"type":"number","description":"For contact; 0.2 when left out"},"bolts":{"type":"array","description":"static only: each joins the holes of bodies on one axis","items":{"type":"object","properties":{"faces":{"type":"array","description":"The round faces of the first and the last hole"},"diameter":{"type":"number"},"preload":{"type":"number","description":"N; 70 % of what grade 8.8 bears when left out"}},"required":["faces","diameter"]}},"drop":{"type":"object","description":"height in mm or speed in m/s at the floor, and direction: which way it falls, -y when left out","properties":{"height":{"type":"number"},"speed":{"type":"number"},"direction":{"type":"string"}}},"wind":{"type":"object","description":"speed in m/s, direction: where it blows to, x when left out; water instead of air","properties":{"speed":{"type":"number"},"direction":{"type":"string"},"water":{"type":"boolean"}}},"keep":{"type":"number","description":"topology: percent of the material to keep, 50 when left out"},"thinnest":{"type":"number","description":"topology: mm"},"alike_across":{"type":"array","items":{"type":"string","enum":["x","y","z"]},"description":"topology: axes across which both halves stay alike"},"kept_faces":{"type":"array","description":"topology: points on faces that stay besides those held and pushed"},"save_stl":{"type":"string","description":"topology, with study alone: path to write the lighter shape to, once it is done"},"modes":{"type":"integer"},"fatigue":{"type":"string","enum":["none","repeated","reversed"],"description":"static only: loads that come and go, or go to and fro; gives the life in cycles"},"finish":{"type":"string","enum":["polished","ground","machined","hot-rolled","as forged"]}}"#;

fn way(a: &Value, usual: (Toward, bool)) -> Result<(Toward, bool)> {
    let turn = a["reverse"] == true;
    let (t, r) = match a["direction"].as_str() {
        None => usual,
        Some(d) => match d.to_lowercase().as_str() {
            "normal" => (Toward::Normal, false),
            "x" | "+x" => (Toward::X, false),
            "y" | "+y" => (Toward::Y, false),
            "z" | "+z" => (Toward::Z, false),
            "-x" => (Toward::X, true),
            "-y" => (Toward::Y, true),
            "-z" => (Toward::Z, true),
            _ => return Err(format!("direction is normal, x, y, z, -x, -y or -z; not {d}.")),
        },
    };
    Ok((t, r != turn))
}

fn what(a: &Value) -> Result<What> {
    let kind = a["type"].as_str().ok_or("Each fixture and load needs a type.")?;
    let n = |k: &str| a[k].as_f64();
    let value = || n("value").filter(|x| x.is_finite()).ok_or_else(|| format!("{kind} needs a value."));
    let around = n("around").unwrap_or(25.0);
    let (toward, reverse) = way(a, (if kind == "bearing" || kind == "gravity" { Toward::Y } else { Toward::Normal }, kind == "bearing"))?;
    Ok(match kind {
        "fixed" => What::Fixed,
        "roller" => What::Roller,
        "hinge" => What::Hinge,
        "cylinder" => What::Cylinder([a["radial"] != false, a["around"] == true, a["axial"] == true]),
        "moved" => What::Moved([n("x"), n("y"), n("z")]),
        "force" => What::Force { newtons: value()?, toward, reverse, each: a["per_face"] == true },
        "pressure" => What::Pressure { mpa: value()?, reverse },
        "torque" => What::Torque { nm: value()?, reverse },
        "bearing" => What::Bearing { newtons: value()?, toward, reverse },
        // The study's gravity pulls against its direction; here it is said
        // which way it pulls.
        "gravity" => What::Gravity { times: value()?, toward, reverse: a["direction"].is_string() != reverse },
        "centrifugal" => What::Centrifugal { rpm: value()? },
        "warm" => What::Heated { celsius: value()? },
        "temperature" => What::Temperature { celsius: value()? },
        "power" => What::HeatPower { watts: value()? },
        "flux" => What::HeatFlux { w_m2: value()? },
        "convection" => What::Convection { w_m2k: value()?, air: around },
        "radiation" => What::Radiation { emissivity: value()?, around },
        _ => return Err(format!("There is no {kind}.")),
    })
}

/// Make or change a study, and run it.
pub fn simulate(cad: &mut Cad, a: &Value) -> Result<Value> {
    let kind = match a["kind"].as_str() {
        None => None,
        Some("static") => Some(StudyKind::Static),
        Some("frequency") => Some(StudyKind::Frequency),
        Some("buckling") => Some(StudyKind::Buckling),
        Some("thermal") => Some(StudyKind::Thermal),
        Some("drop") => Some(StudyKind::Drop),
        Some("airflow") => Some(StudyKind::Airflow),
        Some("topology") => Some(StudyKind::Topology),
        Some(k) => return Err(format!("There is no {k} study.")),
    };
    // All of it is read before anything is changed.
    let mut lists = [None, None, None];
    for (n, key) in ["fixtures", "loads", "bolts"].into_iter().enumerate() {
        let Some(l) = a[key].as_array() else { continue };
        let mut out = vec![];
        for x in l {
            let w = if n == 2 {
                let d = x["diameter"].as_f64().filter(|d| *d > 0.0).ok_or("A bolt needs a diameter.")?;
                What::Bolt { diameter: d, newtons: x["preload"].as_f64().unwrap_or(super::tight(d)) }
            } else {
                what(x)?
            };
            if n < 2 && w.holds() != (n == 0) {
                return Err(format!("{} does not belong in {key}.", w.name()));
            }
            let mut i = Item { name: String::new(), what: w, faces: vec![], comps: vec![], suppressed: false };
            if !w.everywhere() {
                for f in x["faces"].as_array().filter(|f| !f.is_empty()).ok_or_else(|| format!("{} needs faces.", w.name()))? {
                    super::toggle(cad, &mut i, crate::mcp::pick_face(cad, f)?);
                }
            }
            super::check(cad, &i).map_err(|e| format!("{}: {e}", w.name()))?;
            out.push(i);
        }
        lists[n] = Some(out);
    }
    let six = |x: &Value, usual: Way| -> Result<Way> {
        let (toward, reverse) = way(x, (usual.toward, usual.reverse))?;
        if toward == Toward::Normal { Err("direction is x, y, z, -x, -y or -z here.".into()) } else { Ok(Way { toward, reverse }) }
    };
    let falls = six(&a["drop"], Dropped::default().way)?;
    let blows = six(&a["wind"], Wind::default().way)?;
    let mut kept = None;
    if let Some(l) = a["kept_faces"].as_array() {
        let mut i = Item { name: String::new(), what: What::Kept, faces: vec![], comps: vec![], suppressed: false };
        for f in l {
            super::toggle(cad, &mut i, crate::mcp::pick_face(cad, f)?);
        }
        kept = Some(i);
    }
    if let Some(p) = a["save_stl"].as_str() {
        let Some(Found::Light(d, _)) = cad.sim.outcome.as_deref().map(|o| &o.found) else { return Err("Run a topology study first.".into()) };
        crate::platform::write_atomic(std::path::Path::new(p), &super::more::stl(&d.triangles)).map_err(|e| format!("Could not save: {e}"))?;
        return Ok(json!({ "saved": p, "triangles": d.triangles.len() }));
    }
    match a["study"].as_str() {
        Some(n) => {
            let i = studies(cad).iter().position(|s| s.name.eq_ignore_ascii_case(n)).ok_or_else(|| format!("There is no study {n}."))?;
            open_study(cad, Some(i));
            cad.checkpoint();
        }
        None => new_study(cad, kind.unwrap_or_default()),
    }
    let i = cad.sim.open.ok_or("No study is open.")?;
    let s = &mut studies_mut(cad)[i];
    if let Some(k) = kind {
        s.kind = k;
    }
    for (n, l) in lists.into_iter().enumerate() {
        let Some(l) = l else { continue };
        s.items.retain(|i| if i.what.holds() { n != 0 } else if i.what.keeps() { true } else if i.what.joins() { n != 2 } else { n != 1 });
        for mut x in l {
            x.name = s.fresh_name(&x.what);
            s.items.push(x);
        }
    }
    if let Some(mut k) = kept {
        s.items.retain(|i| !i.what.keeps());
        if !k.faces.is_empty() {
            k.name = s.fresh_name(&k.what);
            s.items.push(k);
        }
    }
    if a["drop"].is_object() {
        s.drop.way = falls;
        if let Some(h) = a["drop"]["height"].as_f64() {
            (s.drop.height, s.drop.by_speed) = (h.max(0.0), false);
        }
        if let Some(v) = a["drop"]["speed"].as_f64() {
            (s.drop.speed, s.drop.by_speed) = (v.max(0.0), true);
        }
    }
    if a["wind"].is_object() {
        s.air = Wind { speed: a["wind"]["speed"].as_f64().unwrap_or(s.air.speed), way: blows, water: a["wind"]["water"] == true };
    }
    if let Some(k) = a["keep"].as_f64() {
        s.lighter.keep = (k / 100.0).clamp(0.05, 0.95);
    }
    if let Some(t) = a["thinnest"].as_f64() {
        s.lighter.thick = t.max(0.0);
    }
    if let Some(l) = a["alike_across"].as_array() {
        s.lighter.alike = ["x", "y", "z"].map(|k| l.iter().any(|x| x == k));
    }
    if let Some(x) = a["element_size"].as_f64().filter(|x| *x > 0.0) {
        s.size = Some(x);
    }
    if let Some(x) = a["fineness"].as_f64() {
        (s.fine, s.size) = (x.clamp(0.25, 4.0), None);
    }
    if let Some(t) = a["touching"].as_str() {
        s.touching = match t { "free" => Touching::Free, "contact" => Touching::Contact, _ => Touching::Bonded };
    }
    if let Some(f) = a["friction"].as_f64() {
        s.friction = f.clamp(0.0, 5.0);
    }
    if let Some(f) = a["fatigue"].as_str() {
        let finish = a["finish"].as_str().and_then(|n| FINISHES.iter().position(|f| f.0.eq_ignore_ascii_case(n)));
        s.fatigue = (f != "none").then(|| Fatigue { reversed: f == "reversed", finish: finish.or(s.fatigue.map(|f| f.finish)).unwrap_or(2) });
    }
    if let Some(n) = a["modes"].as_u64() {
        s.modes = (n as usize).clamp(1, 30);
    }
    run(cad, false);
    results(cad, 6.0)
}

/// What the study that is open found; waits a little for one that runs.
pub fn results(cad: &mut Cad, wait: f64) -> Result<Value> {
    let begin = bevy::platform::time::Instant::now();
    poll(cad);
    while cad.sim.busy() && begin.elapsed().as_secs_f64() < wait {
        std::thread::sleep(std::time::Duration::from_millis(20));
        poll(cad);
    }
    if let Some((what, part)) = cad.sim.progress() {
        return Ok(json!({ "running": what, "part_done": (part * 100.0).round() / 100.0, "next": "Call simulation_results until it is done." }));
    }
    if let Some(e) = &cad.sim.error {
        return Err(e.clone());
    }
    let (Some(s), Some(o)) = (study(cad), &cad.sim.outcome) else { return Err("No study has been run yet: use simulate.".into()) };
    let mut v = json!({ "study": s.name, "kind": s.kind.name(), "up_to_date": fresh(cad), "result": o.says, "notes": o.notes, "note": "A guide for design, not a certificate." });
    let short = |x: f64| num(x).parse::<f64>().unwrap_or(x);
    match &o.found {
        Found::Air(_, b) => {
            v["force_n"] = json!([short(b.force.x), short(b.force.y), short(b.force.z)]);
            v["drag_coefficient"] = short(b.drag).into();
            v["front_area_mm2"] = short(b.area).into();
        }
        Found::Static(a) | Found::Drop(a, _) => {
            // The five highest places, apart from each other.
            let far = cad.model_extent() as f64 * 0.1;
            let mut all: Vec<_> = a.stress.iter().enumerate().flat_map(|(b, s)| s.iter().enumerate().map(move |(i, s)| (mendy_fea::mises(s), b, i))).collect();
            all.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut top: Vec<(f64, usize, mendy_document::DVec3)> = vec![];
            for (x, b, i) in all {
                let p = o.meshes[b].1.nodes[i];
                if top.len() == 5 {
                    break;
                }
                if top.iter().all(|t| t.2.distance(p) > far) {
                    top.push((x, b, p));
                }
            }
            v["highest_stress"] = top.iter().map(|(x, b, p)| json!({ "von_mises_mpa": short(*x), "at": [short(p.x), short(p.y), short(p.z)], "body": cad.body_name(o.meshes[*b].0) })).collect();
            v["yield_mpa"] = o.mats.iter().map(|m| m.yields).collect();
            if s.kind == StudyKind::Static {
                v["stress_error_percent"] = (a.error * 100.0).round().into();
            }
        }
        Found::Modes(m) => v[if s.kind == StudyKind::Buckling { "load_factors" } else { "frequencies_hz" }] = m.iter().map(|m| short(m.value)).collect(),
        _ => {}
    }
    Ok(v)
}
