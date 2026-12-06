//! What the AI gives a command, made ready before the command runs: names
//! it often uses for an argument are taken for the right one, an unknown
//! argument is an error that lists the real ones, and a number may be an
//! expression of global variables and dimensions (`"W/2 - 6"`), which the
//! dimension it makes then follows (it is linked in the Equations).

use mendy_document::equation::DimKey;
use mendy_document::{FeatureId, FeatureKind};
use serde_json::{Map, Value, json};

use crate::state::Cad;

type Result<T> = std::result::Result<T, String>;

/// Arguments after [`prepare`], and the expressions that were in them, by
/// JSON pointer (`/depth`, `/entities/0/width`).
pub struct Prepared {
    pub args: Value,
    pub exprs: Vec<(String, String)>,
}

/// Other names for an argument: (given, meant).
const ALIASES: &[(&str, &str)] = &[
    ("type", "kind"),
    ("kind", "type"),
    ("distance", "depth"),
    ("height", "depth"),
    ("length", "depth"),
    ("angle", "angle_deg"),
    ("angle2", "angle2_deg"),
    ("draft", "draft_deg"),
    ("instances", "count"),
    ("number", "count"),
    ("profile", "sketch"),
    ("r", "radius"),
    ("d", "diameter"),
    ("thick", "thickness"),
    ("wall", "thickness"),
    ("dir", "direction"),
    ("discard", "discard_changes"),
    ("file", "path"),
];

/// Takes the names the AI may use for those the command has, and refuses
/// arguments it does not know.
fn rename(tool: &str, props: &Map<String, Value>, a: &mut Map<String, Value>) -> Result<()> {
    let given: Vec<String> = a.keys().cloned().collect();
    for k in given {
        if props.contains_key(&k) || k == "name" {
            continue;
        }
        let v = a.remove(&k).unwrap_or(Value::Null);
        let want = |m: &str| props.contains_key(m) && !a.contains_key(m);
        // A radius for a diameter, and the other way round.
        if (k == "radius" || k == "r") && want("diameter") {
            a.insert("diameter".into(), scale(&v, 2.0));
            continue;
        }
        if (k == "diameter" || k == "d") && want("radius") {
            a.insert("radius".into(), scale(&v, 0.5));
            continue;
        }
        // One edge or face for a list of them.
        if (k == "edge" || k == "face") && want(&format!("{k}s")) {
            a.insert(format!("{k}s"), json!([v]));
            continue;
        }
        if let Some((_, m)) = ALIASES.iter().find(|(g, m)| *g == k && want(m)) {
            a.insert((*m).into(), v);
            continue;
        }
        let mut list: Vec<String> = props.iter().map(|(n, s)| s["description"].as_str().map_or(n.clone(), |d| format!("{n} ({d})"))).collect();
        list.sort();
        return Err(format!("{tool} has no argument {k}. Its arguments: {}.", list.join("; ")));
    }
    Ok(())
}

fn scale(v: &Value, k: f64) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64().unwrap_or(0.0) * k),
        Value::String(s) => json!(format!("({s}) * {k}")),
        o => o.clone(),
    }
}

/// Names of global variables and dimensions, quoted where the AI left them
/// bare; units after a number taken off (mm, deg) or worked in (in).
pub fn normalize(cad: &Cad, src: &str) -> String {
    let mut s = src.trim().trim_start_matches('=').trim().to_string();
    for (unit, k) in [("mm", None), ("deg", None), ("°", None), ("in", Some(25.4)), ("inch", Some(25.4))] {
        if let Some(rest) = s.strip_suffix(unit) {
            // "W mm" or "12mm", but not a name that ends so ("Rim").
            let before = rest.chars().last();
            if before.is_some_and(|c| c.is_ascii_digit() || c == ' ' || c == ')' || c == '.') {
                s = match k {
                    Some(k) => format!("({}) * {k}", rest.trim()),
                    None => rest.trim().to_string(),
                };
                break;
            }
        }
    }
    let mut names: Vec<String> = cad.doc.globals.iter().map(|g| g.name.trim().to_string()).chain(cad.doc.dims().into_iter().map(|d| d.name)).filter(|n| !n.is_empty()).collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for n in names {
        s = quote(&s, &n);
    }
    s
}

/// `name` in double quotes wherever it stands bare in `s`.
fn quote(s: &str, name: &str) -> String {
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '@';
    let mut out = String::new();
    let mut quoted = false;
    let mut i = 0;
    let chars: Vec<char> = s.chars().collect();
    let n: Vec<char> = name.chars().collect();
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            quoted = !quoted;
        }
        let fits = !quoted && chars.len() - i >= n.len() && chars[i..i + n.len()].iter().zip(&n).all(|(a, b)| a.eq_ignore_ascii_case(b));
        let alone = fits && (i == 0 || !word(chars[i - 1])) && chars.get(i + n.len()).is_none_or(|c| !word(*c));
        if alone {
            out.push('"');
            out.push_str(name);
            out.push('"');
            i += n.len();
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// The value of a number written as text: a number, or an expression.
/// Returns it, and the expression if it names a variable or dimension.
pub fn value(cad: &Cad, src: &str) -> Result<(f64, Option<String>)> {
    let e = normalize(cad, src);
    if let Ok(v) = e.parse::<f64>() {
        return Ok((v, None));
    }
    let v = cad.doc.eval_number(&e).map_err(|err| {
        let names: Vec<&str> = cad.doc.globals.iter().map(|g| g.name.as_str()).collect();
        let known = if names.is_empty() { "There are no global variables yet: make them with set_equations.".to_string() } else { format!("Global variables: {}.", names.join(", ")) };
        format!("'{src}' is not a number, and as an expression: {err} {known}")
    })?;
    Ok((v, e.contains('"').then_some(e)))
}

/// Works out the expressions in places of the schema that take numbers.
fn numbers(cad: &Cad, v: &mut Value, schema: &Value, at: String, out: &mut Vec<(String, String)>) -> Result<()> {
    let ty = schema["type"].as_str().unwrap_or_default();
    match v {
        Value::String(s) if ty == "number" || ty == "integer" => {
            let (x, e) = value(cad, s).map_err(|e| format!("{}: {e}", at.trim_start_matches('/')))?;
            *v = if ty == "integer" { json!(x.round() as i64) } else { json!(x) };
            if let Some(e) = e {
                out.push((at, e));
            }
        }
        Value::Array(l) if !schema["items"].is_null() => {
            for (i, x) in l.iter_mut().enumerate() {
                numbers(cad, x, &schema["items"], format!("{at}/{i}"), out)?;
            }
        }
        Value::Object(m) if schema["properties"].is_object() => {
            for (k, x) in m.iter_mut() {
                numbers(cad, x, &schema["properties"][k.as_str()], format!("{at}/{k}"), out)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn prepare(cad: &Cad, tool: &str, schema: &str, a: &Value) -> Result<Prepared> {
    let props: Map<String, Value> = serde_json::from_str(schema).unwrap_or_default();
    let mut args = match a {
        Value::Object(m) => m.clone(),
        Value::Null => Map::new(),
        _ => return Err(format!("The arguments of {tool} are an object.")),
    };
    rename(tool, &props, &mut args)?;
    let mut v = Value::Object(args);
    let mut exprs = vec![];
    let whole = json!({ "properties": props });
    numbers(cad, &mut v, &whole, String::new(), &mut exprs)?;
    Ok(Prepared { args: v, exprs })
}

/// The dimension a command's argument makes, by its index in the feature.
fn index_of(tool: &str, at: &str) -> Option<usize> {
    Some(match (tool, at) {
        ("extrude", "/depth") => 1,
        ("extrude", "/depth2") => 2,
        ("extrude", "/draft_deg") => 3,
        ("extrude", "/thin") => 4,
        ("extrude", "/start_offset") => 5,
        ("revolve", "/angle_deg") => 1,
        ("fillet", "/radius") => 1,
        ("chamfer", "/distance") => 1,
        ("shell", "/thickness") => 1,
        ("hole", "/diameter") => 1,
        ("hole", "/depth") => 2,
        ("hole", "/head_diameter") => 3,
        ("hole", "/head_depth") => 4,
        ("hole", "/head_angle_deg") => 6,
        ("linear_pattern", "/spacing") => 1,
        ("linear_pattern", "/count") => 2,
        ("linear_pattern", "/spacing2") => 3,
        ("linear_pattern", "/count2") => 4,
        ("circular_pattern", "/angle_deg") => 1,
        ("circular_pattern", "/count") => 2,
        ("reference_plane", "/offset") => 1,
        _ => return None,
    })
}

/// Links the dimensions a command made to the expressions it was given, and
/// names the feature if it was given a name. Returns what was linked.
pub fn link(cad: &mut Cad, tool: &str, p: &Prepared, reply: &Value) -> Result<Vec<Value>> {
    let Some(id) = reply["id"].as_u64().map(|i| FeatureId(i as u32)) else { return Ok(vec![]) };
    if let Some(name) = p.args["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) {
        if cad.doc.features.iter().any(|f| f.name.eq_ignore_ascii_case(name) && f.id != id) {
            return Err(format!("The name {name} is taken: give another one."));
        }
        cad.doc.rename_feature(id, name);
    }
    let sketch = matches!(cad.doc.get(id).map(|f| &f.kind), Some(FeatureKind::Sketch { .. }));
    let mut made = vec![];
    for (at, expr) in &p.exprs {
        let index = if sketch {
            // The sketch says which constraint each argument made.
            let mut parts = at.trim_start_matches('/').splitn(3, '/');
            let (Some("entities"), Some(i), Some(field)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let Some(c) = reply["drawn"][i.parse::<usize>().unwrap_or(usize::MAX)]["dims"][field].as_u64() else { continue };
            let Some(s) = cad.doc.sketch(id) else { continue };
            let Some(n) = mendy_document::equation::dim_number(s, c as usize) else { continue };
            n
        } else {
            let Some(n) = index_of(tool, at) else { continue };
            n
        };
        let item = |at: &str| at.trim_start_matches('/').split('/').nth(1).and_then(|i| i.parse::<usize>().ok()).unwrap_or(usize::MAX);
        let field = at.trim_start_matches('/').splitn(3, '/').nth(2).unwrap_or_default();
        let halved = sketch && reply["drawn"][item(at)]["halved"].as_array().is_some_and(|h| h.iter().any(|x| x == field));
        let expr = match (sketch, at.rsplit('/').next()) {
            // Places: a distance from the origin, on the side it is drawn.
            (true, Some("0" | "1")) => format!("abs({expr})"),
            _ if halved => format!("({expr}) / 2"),
            _ => expr.clone(),
        };
        cad.doc.set_link(DimKey { feature: id, index }, &expr);
        made.push(json!({ "dimension": format!("D{index}@{}", cad.feature_name(id)), "equation": expr }));
    }
    if !made.is_empty() {
        cad.eq_errors = cad.doc.apply_equations();
    }
    Ok(made)
}
