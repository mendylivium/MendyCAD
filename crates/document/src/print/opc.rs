//! OrcaSlicer's preset caches (`system/<vendor>.opc`, OrcaSlicer 2.5 and
//! later): the makers' presets packed in one file per vendor, where older
//! versions kept a folder of JSON files.
//!
//! The layout is OrcaSlicer's `PresetCacheFormat.cpp` (cache version 2): a
//! 20-byte header (magic "ZCRO", version, body size, CRC-32 of the body), then
//! a cereal binary body, little-endian, every length a u64:
//!
//! - the cache version (u32), the vendor's name and its profile version;
//! - a dictionary: the option keys, the type of each (u16, Slic3r's
//!   `ConfigOptionType`), and the names of enum values;
//! - the vendor profiles (printer models), skipped here;
//! - the process, filament and machine presets as their JSON files state
//!   them: name, path, the options of their own (u16 key index and value),
//!   the preset they inherit, the presets they include, a description,
//!   `instantiation`, setting and filament ids, old names;
//! - the count of errors met when it was made.
//!
//! The values come back as OrcaSlicer writes them in JSON: text, or a list
//! of texts for a vector option.

use std::path::Path;

use serde_json::{Map, Value};

use super::presets::Kind;

/// One preset of a cache, as its JSON file would read: its own values with
/// `inherits`, `includes` and `instantiation` among them.
#[derive(Debug)]
pub struct Entry {
    pub kind: Kind,
    pub name: String,
    pub values: Map<String, Value>,
}

/// What a cache holds.
#[derive(Debug)]
pub struct Cache {
    pub vendor: String,
    pub version: String,
    pub entries: Vec<Entry>,
}

const MAGIC: u32 = 0x4F52_435A;
const VERSION: u32 = 2;
const VECTOR: u16 = 0x4000;

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.b.len()).ok_or("the cache ends too soon")?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    /// A count, checked against what is left (each item takes a byte at least).
    fn len(&mut self) -> Result<usize, String> {
        let n = self.u64()?;
        if n > (self.b.len() - self.at) as u64 {
            return Err("a length in the cache is past its end".into());
        }
        Ok(n as usize)
    }

    fn text(&mut self) -> Result<String, String> {
        let n = self.len()?;
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }

    fn texts(&mut self) -> Result<Vec<String>, String> {
        (0..self.len()?).map(|_| self.text()).collect()
    }
}

/// A number as OrcaSlicer writes it: no ".0" on a whole one.
fn num(v: f64) -> String {
    format!("{v}")
}

fn s(v: String) -> Value {
    Value::String(v)
}

/// One value of a scalar type.
fn scalar(r: &mut Reader, t: u16) -> Result<String, String> {
    Ok(match t {
        1 => num(r.f64()?),
        2 => r.i32()?.to_string(),
        3 => r.text()?,
        4 => format!("{}%", num(r.f64()?)),
        5 => {
            let v = r.f64()?;
            let percent = r.u8()? != 0;
            format!("{}{}", num(v), if percent { "%" } else { "" })
        }
        6 => format!("{}x{}", num(r.f64()?), num(r.f64()?)),
        7 => format!("{}x{}x{}", num(r.f64()?), num(r.f64()?), num(r.f64()?)),
        8 => if r.u8()? != 0 { "1" } else { "0" }.to_string(),
        _ => return Err(format!("an option of type {t} the reader does not know")),
    })
}

/// One option's value, by the type the dictionary gives it.
fn value(r: &mut Reader, t: u16, enums: &[String]) -> Result<Value, String> {
    // Enums: a u32 count, then each value's index in the names (0: a number follows).
    if t == 9 || t == 9 + VECTOR {
        let n = r.u32()? as usize;
        if n > r.b.len() - r.at {
            return Err("a length in the cache is past its end".into());
        }
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let i = r.u16()? as usize;
            out.push(if i == 0 { r.i32()?.to_string() } else { enums.get(i).cloned().ok_or("an enum value past the end of the dictionary")? });
        }
        return Ok(if t == 9 { s(out.into_iter().next().unwrap_or_default()) } else { Value::Array(out.into_iter().map(s).collect()) });
    }
    // Groups: lists of lists of points or of whole numbers.
    if t == 10 + VECTOR || t == 11 + VECTOR {
        let mut out = vec![];
        for _ in 0..r.len()? {
            let mut parts = vec![];
            for _ in 0..r.len()? {
                parts.push(if t == 10 + VECTOR { format!("{}x{}", num(r.f64()?), num(r.f64()?)) } else { r.i32()?.to_string() });
            }
            out.push(s(parts.join(",")));
        }
        return Ok(Value::Array(out));
    }
    if t & VECTOR != 0 {
        let one = t & !VECTOR;
        return Ok(Value::Array((0..r.len()?).map(|_| scalar(r, one).map(s)).collect::<Result<_, _>>()?));
    }
    Ok(s(scalar(r, t)?))
}

/// The printer models of the vendor profiles: read past.
fn skip_vendors(r: &mut Reader) -> Result<(), String> {
    for _ in 0..r.len()? {
        r.text()?; // the map's key
        for _ in 0..5 {
            r.text()?; // name, id, version, update and change-log addresses
        }
        for _ in 0..r.len()? {
            for _ in 0..3 {
                r.text()?; // id, name, model id
            }
            r.u8()?; // technology
            r.text()?; // family
            for _ in 0..3 {
                r.texts()?; // variants, default materials, bed types not supported
            }
            for _ in 0..9 {
                r.text()?; // bed model and textures, hot end
            }
        }
        r.texts()?; // default filaments
        r.texts()?; // default resin materials
    }
    Ok(())
}

/// Reads a cache whole. Errors name what is wrong; a cache of another
/// format version is one of them.
pub fn read(path: &Path) -> Result<Cache, String> {
    let all = std::fs::read(path).map_err(|e| e.to_string())?;
    parse(&all)
}

pub fn parse(all: &[u8]) -> Result<Cache, String> {
    if all.len() < 20 {
        return Err("not a preset cache".into());
    }
    let word = |i: usize| u32::from_le_bytes(all[i..i + 4].try_into().unwrap());
    let size = u64::from_le_bytes(all[8..16].try_into().unwrap());
    if word(0) != MAGIC || size != (all.len() - 20) as u64 {
        return Err("not a preset cache".into());
    }
    let body = &all[20..];
    if crc32(body) != word(16) {
        return Err("the cache is damaged (its CRC does not hold)".into());
    }
    let r = &mut Reader { b: body, at: 0 };
    let version = r.u32()?;
    if version != VERSION {
        return Err(format!("a preset cache of version {version}, not {VERSION}"));
    }
    let vendor = r.text()?;
    let profile_version = r.text()?;
    let keys = r.texts()?;
    let types: Vec<u16> = (0..r.len()?).map(|_| r.u16()).collect::<Result<_, _>>()?;
    let enums = r.texts()?;
    if keys.len() != types.len() {
        return Err("the cache's dictionary is not whole".into());
    }
    skip_vendors(r)?;
    let mut entries = vec![];
    for kind in [Kind::Process, Kind::Filament, Kind::Machine] {
        for _ in 0..r.u32()? {
            let name = r.text()?;
            let _sub_path = r.text()?;
            let mut values = Map::new();
            for _ in 0..r.u32()? {
                let i = r.u16()? as usize;
                let (Some(key), Some(t)) = (keys.get(i), types.get(i)) else { return Err("an option past the end of the dictionary".into()) };
                let v = value(r, *t, &enums)?;
                values.insert(key.clone(), v);
            }
            let inherits = r.text()?;
            let includes = r.texts()?;
            let _description = r.text()?;
            let instantiation = r.text()?;
            let setting_id = r.text()?;
            let filament_id = r.text()?;
            let _renamed = r.texts()?;
            values.insert("name".into(), s(name.clone()));
            if !inherits.is_empty() {
                values.insert("inherits".into(), s(inherits));
            }
            if !includes.is_empty() {
                values.insert("includes".into(), Value::Array(includes.into_iter().map(s).collect()));
            }
            if !instantiation.is_empty() {
                values.insert("instantiation".into(), s(instantiation));
            }
            if !setting_id.is_empty() {
                values.insert("setting_id".into(), s(setting_id));
            }
            // The preset's own filament_id ("GFA00", as a Bambu AMS names
            // it) is among its settings; the entry's is OrcaSlicer's.
            if !filament_id.is_empty() && !values.contains_key("filament_id") {
                values.insert("filament_id".into(), s(filament_id));
            }
            entries.push(Entry { kind, name, values });
        }
    }
    r.u64()?; // errors when it was made
    if r.at != body.len() {
        return Err("the cache has more in it than this reader knows".into());
    }
    Ok(Cache { vendor, version: profile_version, entries })
}

/// CRC-32 (IEEE), as boost's crc_32_type.
fn crc32(b: &[u8]) -> u32 {
    let mut c = !0u32;
    for &x in b {
        c ^= x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

/// A small cache made by hand, as OrcaSlicer writes one (for tests).
#[cfg(test)]
pub fn tests_sample() -> Vec<u8> {
    tests::sample()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small cache made by hand, as OrcaSlicer writes one.
    pub fn sample() -> Vec<u8> {
        let mut b = vec![];
        let u64 = |b: &mut Vec<u8>, v: u64| b.extend(v.to_le_bytes());
        let text = |b: &mut Vec<u8>, t: &str| {
            b.extend((t.len() as u64).to_le_bytes());
            b.extend(t.as_bytes());
        };
        b.extend(2u32.to_le_bytes());
        text(&mut b, "Acme");
        text(&mut b, "1.0.0.1");
        // Keys and their types.
        let keys = [("layer_height", 1u16), ("nozzle_diameter", 1 + VECTOR), ("gcode_flavor", 9), ("printable_area", 6 + VECTOR), ("sparse_infill_density", 4), ("filament_colour", 3 + VECTOR)];
        u64(&mut b, keys.len() as u64);
        for (k, _) in keys {
            text(&mut b, k);
        }
        u64(&mut b, keys.len() as u64);
        for (_, t) in keys {
            b.extend(t.to_le_bytes());
        }
        u64(&mut b, 2);
        text(&mut b, "");
        text(&mut b, "klipper");
        // One vendor profile with one model.
        u64(&mut b, 1);
        for t in ["Acme", "Acme", "Acme 3D", "1.0.0.1", "", ""] {
            text(&mut b, t);
        }
        u64(&mut b, 1);
        for t in ["A1", "Acme One", "a1"] {
            text(&mut b, t);
        }
        b.push(0);
        text(&mut b, "Acme");
        u64(&mut b, 1);
        text(&mut b, "0.4");
        u64(&mut b, 0);
        u64(&mut b, 0);
        for _ in 0..9 {
            text(&mut b, "");
        }
        u64(&mut b, 0);
        u64(&mut b, 0);
        let entry = |b: &mut Vec<u8>, name: &str, opts: &dyn Fn(&mut Vec<u8>), inherits: &str, inst: &str| {
            text(b, name);
            text(b, &format!("x/{name}.json"));
            opts(b);
            text(b, inherits);
            b.extend(0u64.to_le_bytes());
            text(b, "");
            text(b, inst);
            text(b, "");
            text(b, "");
            b.extend(0u64.to_le_bytes());
        };
        // Process: one, with a layer height and a density.
        b.extend(1u32.to_le_bytes());
        entry(
            &mut b,
            "0.20mm @Acme",
            &|b| {
                b.extend(2u32.to_le_bytes());
                b.extend(0u16.to_le_bytes());
                b.extend(0.2f64.to_le_bytes());
                b.extend(4u16.to_le_bytes());
                b.extend(15.0f64.to_le_bytes());
            },
            "",
            "true",
        );
        // Filament: one, with a color.
        b.extend(1u32.to_le_bytes());
        entry(
            &mut b,
            "Acme PLA",
            &|b| {
                b.extend(1u32.to_le_bytes());
                b.extend(5u16.to_le_bytes());
                b.extend(1u64.to_le_bytes());
                b.extend(7u64.to_le_bytes());
                b.extend(b"#FF0000");
            },
            "",
            "true",
        );
        // Machines: a base and one made from it.
        b.extend(2u32.to_le_bytes());
        entry(
            &mut b,
            "acme_common",
            &|b| {
                b.extend(2u32.to_le_bytes());
                b.extend(1u16.to_le_bytes());
                b.extend(1u64.to_le_bytes());
                b.extend(0.4f64.to_le_bytes());
                b.extend(2u16.to_le_bytes());
                b.extend(1u32.to_le_bytes());
                b.extend(1u16.to_le_bytes());
            },
            "",
            "false",
        );
        entry(
            &mut b,
            "Acme One 0.4 nozzle",
            &|b| {
                b.extend(1u32.to_le_bytes());
                b.extend(3u16.to_le_bytes());
                b.extend(2u64.to_le_bytes());
                for v in [0.0f64, 0.0, 250.0, 210.0] {
                    b.extend(v.to_le_bytes());
                }
            },
            "acme_common",
            "true",
        );
        u64(&mut b, 0);
        let mut all = vec![];
        all.extend(MAGIC.to_le_bytes());
        all.extend(VERSION.to_le_bytes());
        all.extend((b.len() as u64).to_le_bytes());
        all.extend(crc32(&b).to_le_bytes());
        all.extend(b);
        all
    }

    #[test]
    fn a_cache_is_read_as_its_json_would_be() {
        let c = parse(&sample()).unwrap();
        assert_eq!((c.vendor.as_str(), c.version.as_str(), c.entries.len()), ("Acme", "1.0.0.1", 4));
        let p = &c.entries[0];
        assert_eq!((p.kind, p.values["layer_height"].as_str(), p.values["sparse_infill_density"].as_str()), (Kind::Process, Some("0.2"), Some("15%")));
        assert_eq!(c.entries[1].values["filament_colour"], serde_json::json!(["#FF0000"]));
        let base = &c.entries[2];
        assert_eq!((base.values["gcode_flavor"].as_str(), base.values["instantiation"].as_str()), (Some("klipper"), Some("false")));
        assert_eq!(base.values["nozzle_diameter"], serde_json::json!(["0.4"]));
        let m = &c.entries[3];
        assert_eq!(m.values["printable_area"], serde_json::json!(["0x0", "250x210"]));
        assert_eq!(m.values["inherits"].as_str(), Some("acme_common"));
    }

    #[test]
    fn a_damaged_cache_is_refused() {
        let mut b = sample();
        let n = b.len();
        b[n - 30] ^= 1;
        assert!(parse(&b).unwrap_err().contains("CRC"));
        assert!(parse(b"ZCRO").is_err());
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    /// OrcaSlicer's own caches, where it is installed (cargo test -- --ignored).
    #[test]
    #[ignore]
    fn read_installed_caches() {
        for d in super::super::presets::orca_dirs() {
            for f in std::fs::read_dir(d.join("system")).into_iter().flatten().flatten() {
                if f.path().extension().is_some_and(|e| e == "opc") {
                    let c = read(&f.path()).unwrap();
                    println!("{} {} {}", c.vendor, c.version, c.entries.len());
                }
            }
        }
    }
}
