//! Printer, filament and process presets, in OrcaSlicer's own JSON form:
//! the generic ones Mendy carries, those of an installed OrcaSlicer (with
//! `inherits` flattened here), and the user's own.

use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Machine,
    Process,
    Filament,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Machine, Kind::Filament, Kind::Process];

    /// Orca's `type` and folder name.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Machine => "machine",
            Kind::Process => "process",
            Kind::Filament => "filament",
        }
    }

    pub fn of(key: &str) -> Option<Kind> {
        match key {
            "machine" | "printer" => Some(Kind::Machine),
            "process" | "print" => Some(Kind::Process),
            "filament" => Some(Kind::Filament),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Kind::Machine => "Printer",
            Kind::Process => "Process",
            Kind::Filament => "Filament",
        }
    }
}

/// Where a preset came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    /// Carried by Mendy.
    Mendy,
    /// A printer maker's, from an installed OrcaSlicer.
    System,
    /// Made by the user in OrcaSlicer.
    OrcaUser,
    /// Made by the user in Mendy.
    Own,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub kind: Kind,
    pub name: String,
    /// The printer maker, or "Generic".
    pub vendor: String,
    pub origin: Origin,
    /// Every setting, flattened: no `inherits` left to follow.
    pub values: Map<String, Value>,
    /// Where it was read from, if from a file.
    pub file: Option<PathBuf>,
}

/// Every value written as text: arrays by their first element.
pub fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.first().map(text_of).unwrap_or_default(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// A number from Orca's text, "20%" and "0.4" alike.
pub fn number_of(s: &str) -> Option<f64> {
    s.trim().trim_end_matches('%').trim_end_matches("mm").trim().parse().ok()
}

impl Preset {
    pub fn new(kind: Kind, name: &str, vendor: &str, values: &[(&str, Value)]) -> Preset {
        let mut map = Map::new();
        for (k, v) in values {
            map.insert(k.to_string(), v.clone());
        }
        Preset { kind, name: name.into(), vendor: vendor.into(), origin: Origin::Mendy, values: map, file: None }
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.values.get(key).map(text_of)
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        self.get(key).and_then(|s| number_of(&s))
    }

    /// Sets a value from text, keeping its form: every element of an array.
    pub fn set(&mut self, key: &str, value: &str) {
        set_in(&mut self.values, key, value);
    }

    /// The printers it is meant for, if it names them (none: any printer).
    pub fn compatible_printers(&self) -> Vec<String> {
        match self.values.get("compatible_printers") {
            Some(Value::Array(a)) => a.iter().map(text_of).filter(|s| !s.is_empty()).collect(),
            Some(Value::String(s)) if !s.is_empty() => s.split(';').map(|s| s.trim().trim_matches('"').to_string()).collect(),
            _ => vec![],
        }
    }

    /// Whether this filament or process may go with a printer.
    pub fn fits(&self, machine: &Preset) -> bool {
        if self.kind == Kind::Machine {
            return true;
        }
        let list = self.compatible_printers();
        if !list.is_empty() {
            return list.iter().any(|n| *n == machine.name || machine.get("inherits").is_some_and(|i| *n == i));
        }
        // System presets without a list belong to their maker's printers;
        // OrcaSlicer's own filament library to every printer.
        self.origin != Origin::System || machine.vendor == self.vendor || self.vendor == LIBRARY
    }

    /// The id a Bambu Lab AMS gives this filament ("GFA00"): its
    /// filament_id, or (as OrcaSlicer 2.5 gives its own filament ids) the
    /// one in its setting id ("GFSA00_04" is GFA00's).
    pub fn bambu_filament_id(&self) -> Option<String> {
        if let Some(id) = self.get("filament_id").filter(|i| i.starts_with("GF") && i.len() == 5) {
            return Some(id);
        }
        let s = self.get("setting_id")?;
        let code = s.strip_prefix("GFS")?.get(..3)?;
        Some(format!("GF{code}"))
    }

    /// Who made it, as shown over the presets in a list.
    pub fn maker(&self) -> String {
        match self.vendor.as_str() {
            "BBL" => "Bambu Lab".into(),
            "Custom" => "Custom printers".into(),
            LIBRARY => "OrcaSlicer filaments".into(),
            v => v.into(),
        }
    }

    /// Bed size and its corner, mm: (width, depth, height) and the origin
    /// of the printable area.
    pub fn bed(&self) -> ([f64; 3], [f64; 2]) {
        let mut lo = [f64::MAX; 2];
        let mut hi = [f64::MIN; 2];
        if let Some(Value::Array(a)) = self.values.get("printable_area") {
            for p in a {
                let s = text_of(p);
                if let Some((x, y)) = s.split_once('x') {
                    if let (Some(x), Some(y)) = (number_of(x), number_of(y)) {
                        lo = [lo[0].min(x), lo[1].min(y)];
                        hi = [hi[0].max(x), hi[1].max(y)];
                    }
                }
            }
        }
        if lo[0] > hi[0] {
            (lo, hi) = ([0.0; 2], [220.0, 220.0]);
        }
        let h = self.number("printable_height").unwrap_or(250.0);
        ([hi[0] - lo[0], hi[1] - lo[1], h], lo)
    }

    /// The JSON to hand OrcaSlicer: standalone, with the changes made.
    pub fn to_json(&self, changes: &BTreeMap<String, String>) -> String {
        let mut v = self.values.clone();
        for key in ["inherits", "includes", "compatible_printers", "compatible_printers_condition", "compatible_prints", "compatible_prints_condition", "base_id", "setting_id", "instantiation", "filament_id", "is_custom_defined", "renamed_from"] {
            v.remove(key);
        }
        for (k, val) in changes {
            if crate::print::settings::find(k).is_none_or(|s| s.kind == self.kind) {
                set_in(&mut v, k, val);
            }
        }
        v.insert("type".into(), Value::String(self.kind.key().into()));
        v.insert("from".into(), Value::String("User".into()));
        v.insert("name".into(), Value::String(self.name.clone()));
        v.insert("version".into(), Value::String("2.5.0.0".into()));
        if self.kind == Kind::Machine {
            v.entry("printer_technology").or_insert(Value::String("FFF".into()));
            v.insert("printer_settings_id".into(), Value::String(self.name.clone()));
        }
        if self.kind == Kind::Process {
            v.insert("print_settings_id".into(), Value::String(self.name.clone()));
        }
        if self.kind == Kind::Filament {
            v.insert("filament_settings_id".into(), Value::Array(vec![Value::String(self.name.clone())]));
        }
        serde_json::to_string_pretty(&Value::Object(v)).unwrap_or_default()
    }
}

fn set_in(map: &mut Map<String, Value>, key: &str, value: &str) {
    let kind = crate::print::settings::find(key).map(|s| s.array);
    match map.get_mut(key) {
        // A list of points ("0x0,220x0,..."), as Orca writes them in text.
        Some(Value::Array(a)) if value.contains(',') => {
            *a = value.split(',').map(|s| Value::String(s.trim().into())).collect();
        }
        Some(Value::Array(a)) if !a.is_empty() => {
            for e in a.iter_mut() {
                *e = Value::String(value.into());
            }
        }
        Some(slot) => *slot = Value::String(value.into()),
        None => {
            let v = Value::String(value.into());
            map.insert(key.into(), if kind == Some(true) { Value::Array(vec![v]) } else { v });
        }
    }
}

fn s(v: &str) -> Value {
    Value::String(v.into())
}

fn a(v: &str) -> Value {
    Value::Array(vec![Value::String(v.into())])
}

fn area(w: f64, d: f64) -> Value {
    Value::Array(vec![s("0x0"), s(&format!("{w}x0")), s(&format!("{w}x{d}")), s(&format!("0x{d}"))])
}

const START: &str = "G90 ; absolute positions\nM83 ; relative extrusion\nM140 S[bed_temperature_initial_layer_single]\nM104 S[nozzle_temperature_initial_layer]\nG28 ; home\nM190 S[bed_temperature_initial_layer_single]\nM109 S[nozzle_temperature_initial_layer]\nG92 E0\nG1 Z2 F3000\nG1 X5 Y20 Z0.3 F5000\nG1 X5 Y200 E15 F1500 ; prime line\nG1 X5.4 Y200 F5000\nG1 X5.4 Y20 E15 F1500\nG92 E0\nG1 Z2 F3000";
const END: &str = "G91\nG1 E-2 F2700\nG1 Z10 F600\nG90\nG1 X0 Y{print_bed_max[1]*0.85} F6000\nM106 S0\nM104 S0\nM140 S0\nM84 X Y E";

/// The presets Mendy carries, so printing works without a slicer's own.
pub fn builtin() -> Vec<Preset> {
    let mut out = vec![];
    for (name, w, d, h, flavor) in [
        ("Generic 220 mm (Marlin)", 220.0, 220.0, 250.0, "marlin2"),
        ("Generic 256 mm (Klipper)", 256.0, 256.0, 256.0, "klipper"),
        ("Generic 300 mm (Marlin)", 300.0, 300.0, 400.0, "marlin2"),
        ("Generic 350 mm (Klipper)", 350.0, 350.0, 350.0, "klipper"),
    ] {
        let fast = flavor == "klipper";
        out.push(Preset::new(
            Kind::Machine,
            name,
            "Generic",
            &[
                ("printer_technology", s("FFF")),
                ("gcode_flavor", s(flavor)),
                ("printable_area", area(w, d)),
                ("printable_height", s(&h.to_string())),
                ("nozzle_diameter", a("0.4")),
                ("printer_variant", s("0.4")),
                ("retraction_length", a(if fast { "0.8" } else { "5" })),
                ("retraction_speed", a(if fast { "40" } else { "45" })),
                ("deretraction_speed", a(if fast { "40" } else { "45" })),
                ("z_hop", a("0.4")),
                ("default_acceleration", a(if fast { "5000" } else { "1000" })),
                ("machine_max_acceleration_x", a(if fast { "10000" } else { "1000" })),
                ("machine_max_acceleration_y", a(if fast { "10000" } else { "1000" })),
                ("machine_max_speed_x", a(if fast { "500" } else { "300" })),
                ("machine_max_speed_y", a(if fast { "500" } else { "300" })),
                ("machine_start_gcode", s(START)),
                ("machine_end_gcode", s(END)),
                ("before_layer_change_gcode", s(";BEFORE_LAYER_CHANGE\n;[layer_z]\nG92 E0")),
                ("layer_change_gcode", s(";AFTER_LAYER_CHANGE\n;[layer_z]")),
                // One nozzle: other filaments are put in by hand when asked.
                ("single_extruder_multi_material", s("1")),
                ("change_filament_gcode", s("M600")),
            ],
        ));
    }
    for (layer, speed) in [(0.08f64, 0.6f64), (0.12, 0.8), (0.16, 0.9), (0.20, 1.0), (0.24, 1.0), (0.28, 1.0)] {
        let label = match layer {
            l if l < 0.1 => "Extra Fine",
            l if l < 0.14 => "Fine",
            l if l < 0.18 => "Optimal",
            l if l < 0.22 => "Standard",
            l if l < 0.26 => "Draft",
            _ => "Extra Draft",
        };
        let v = |base: f64| format!("{}", (base * speed).round());
        out.push(Preset::new(
            Kind::Process,
            &format!("{layer:.2}mm {label} @Generic"),
            "Generic",
            &[
                ("layer_height", s(&format!("{layer}"))),
                ("initial_layer_print_height", s("0.2")),
                ("wall_loops", s("2")),
                ("top_shell_layers", s(&format!("{}", (0.8 / layer).ceil()))),
                ("bottom_shell_layers", s(&format!("{}", (0.6 / layer).ceil().max(3.0)))),
                ("sparse_infill_density", s("15%")),
                ("sparse_infill_pattern", s("grid")),
                ("seam_position", s("aligned")),
                ("initial_layer_speed", a("30")),
                ("outer_wall_speed", a(&v(120.0))),
                ("inner_wall_speed", a(&v(180.0))),
                ("sparse_infill_speed", a(&v(200.0))),
                ("internal_solid_infill_speed", a(&v(180.0))),
                ("top_surface_speed", a(&v(100.0))),
                ("travel_speed", a("250")),
                ("enable_support", s("0")),
                ("support_type", s("normal(auto)")),
                ("brim_type", s("auto_brim")),
                ("skirt_loops", s("1")),
                ("curr_bed_type", s("Textured PEI Plate")),
            ],
        ));
    }
    for (name, nozzle, first, bed, density, cost, flow, fan, kind) in [
        ("Generic PLA", 210, 215, 60, 1.24, 20.0, 15.0, 100, "PLA"),
        ("Generic PETG", 240, 245, 75, 1.27, 25.0, 10.0, 40, "PETG"),
        ("Generic ABS", 250, 255, 100, 1.04, 22.0, 12.0, 20, "ABS"),
        ("Generic ASA", 255, 260, 100, 1.07, 28.0, 12.0, 30, "ASA"),
        ("Generic TPU", 225, 225, 45, 1.21, 35.0, 3.6, 100, "TPU"),
        ("Generic PA", 270, 275, 90, 1.14, 45.0, 8.0, 0, "PA"),
    ] {
        let t = |n: i32| a(&n.to_string());
        out.push(Preset::new(
            Kind::Filament,
            name,
            "Generic",
            &[
                ("filament_type", a(kind)),
                ("filament_diameter", a("1.75")),
                ("nozzle_temperature", t(nozzle)),
                ("nozzle_temperature_initial_layer", t(first)),
                ("hot_plate_temp", t(bed)),
                ("hot_plate_temp_initial_layer", t(bed)),
                ("textured_plate_temp", t(bed)),
                ("textured_plate_temp_initial_layer", t(bed)),
                ("cool_plate_temp", t(bed.min(60))),
                ("cool_plate_temp_initial_layer", t(bed.min(60))),
                ("eng_plate_temp", t(bed)),
                ("eng_plate_temp_initial_layer", t(bed)),
                ("filament_density", a(&density.to_string())),
                ("filament_cost", a(&cost.to_string())),
                ("filament_max_volumetric_speed", a(&flow.to_string())),
                ("fan_min_speed", t(fan * 3 / 5)),
                ("fan_max_speed", t(fan)),
                ("close_fan_the_first_x_layers", a("1")),
                ("slow_down_layer_time", a(if kind == "PLA" { "8" } else { "4" })),
                ("filament_flow_ratio", a("0.98")),
            ],
        ));
    }
    out
}

/// OrcaSlicer's filament library, made for every printer.
const LIBRARY: &str = "OrcaFilamentLibrary";

/// The folders an installed OrcaSlicer keeps its presets in.
pub fn orca_dirs() -> Vec<PathBuf> {
    let mut out = vec![];
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if let Some(app) = std::env::var_os("APPDATA") {
        out.push(PathBuf::from(app).join("OrcaSlicer"));
    }
    if let Some(h) = &home {
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| h.join(".config"));
        out.push(config.join("OrcaSlicer"));
        for id in ["io.github.softfever.OrcaSlicer", "com.orcaslicer.OrcaSlicer", "io.github.orcaslicer.OrcaSlicer"] {
            out.push(h.join(".var/app").join(id).join("config/OrcaSlicer"));
        }
        out.push(h.join("Library/Application Support/OrcaSlicer"));
    }
    out.retain(|d| d.is_dir());
    out
}

fn json_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    v.sort();
    v
}

struct Raw {
    kind: Kind,
    vendor: String,
    origin: Origin,
    values: Map<String, Value>,
    file: PathBuf,
}

fn raw(file: &Path, kind: Kind, vendor: &str, origin: Origin) -> Option<(String, Raw)> {
    let text = std::fs::read_to_string(file).ok()?;
    let Value::Object(values) = serde_json::from_str::<Value>(&text).ok()? else { return None };
    let name = values.get("name").map(text_of).unwrap_or_else(|| file.file_stem().unwrap_or_default().to_string_lossy().into_owned());
    Some((name, Raw { kind, vendor: vendor.into(), origin, values, file: file.to_path_buf() }))
}

/// Every preset of an OrcaSlicer folder, flattened: the makers' under
/// `system/` and the user's under `user/`. Templates (`instantiation` false)
/// are followed but not listed.
pub fn read_orca(dir: &Path) -> Vec<Preset> {
    let mut all: Vec<(String, Raw)> = vec![];
    let entries: Vec<_> = std::fs::read_dir(dir.join("system")).into_iter().flatten().flatten().map(|e| e.path()).collect();
    // OrcaSlicer 2.5 and later: one packed cache a vendor (unless its folder
    // of JSON files is there too, as an older version left it).
    for cache in entries.iter().filter(|p| p.extension().is_some_and(|e| e == "opc")) {
        let stem = cache.file_stem().unwrap_or_default();
        if entries.iter().any(|p| p.is_dir() && p.file_name() == Some(stem)) {
            continue;
        }
        let Ok(c) = super::opc::read(cache) else { continue };
        let vendor = stem.to_string_lossy().into_owned();
        all.extend(c.entries.into_iter().map(|e| (e.name, Raw { kind: e.kind, vendor: vendor.clone(), origin: Origin::System, values: e.values, file: cache.clone() })));
    }
    for vendor in std::fs::read_dir(dir.join("system")).into_iter().flatten().flatten() {
        if !vendor.path().is_dir() {
            continue;
        }
        let name = vendor.file_name().to_string_lossy().into_owned();
        for kind in Kind::ALL {
            all.extend(json_files(&vendor.path().join(kind.key())).iter().filter_map(|f| raw(f, kind, &name, Origin::System)));
        }
    }
    for user in std::fs::read_dir(dir.join("user")).into_iter().flatten().flatten() {
        for kind in Kind::ALL {
            all.extend(json_files(&user.path().join(kind.key())).iter().filter_map(|f| raw(f, kind, "User", Origin::OrcaUser)));
        }
    }
    flatten(all)
}

/// Presets saved by Mendy in a folder: one JSON each, of any kind.
pub fn read_own(dir: &Path) -> Vec<Preset> {
    let mut out = vec![];
    for f in json_files(dir) {
        let Some((name, r)) = raw(&f, Kind::Machine, "User", Origin::Own) else { continue };
        let Some(kind) = r.values.get("type").map(text_of).and_then(|t| Kind::of(&t)) else { continue };
        out.push((name, Raw { kind, ..r }));
    }
    flatten(out)
}

fn flatten(all: Vec<(String, Raw)>) -> Vec<Preset> {
    let index: BTreeMap<(Kind, &str), &Raw> = all.iter().map(|(n, r)| ((r.kind, n.as_str()), r)).collect();
    let mut out = vec![];
    for (name, r) in &all {
        if r.values.get("instantiation").map(text_of).is_some_and(|i| i == "false") {
            continue;
        }
        let mut chain = vec![*index.get(&(r.kind, name.as_str())).unwrap_or(&r)];
        while let Some(parent) = chain.last().unwrap().values.get("inherits").map(text_of).filter(|p| !p.is_empty()) {
            match index.get(&(r.kind, parent.as_str())) {
                Some(p) if chain.len() < 16 && !chain.iter().any(|c| std::ptr::eq(*c, *p)) => chain.push(p),
                _ => break,
            }
        }
        let mut values = Map::new();
        for c in chain.iter().rev() {
            // What a preset includes lies under its own values.
            for inc in c.values.get("includes").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| v.as_str()) {
                if let Some(i) = index.get(&(r.kind, inc)) {
                    for (k, v) in &i.values {
                        if !matches!(k.as_str(), "name" | "inherits" | "instantiation" | "includes") {
                            values.insert(k.clone(), v.clone());
                        }
                    }
                }
            }
            for (k, v) in &c.values {
                values.insert(k.clone(), v.clone());
            }
        }
        // The maker of a user's preset is that of the nearest it was made
        // from (not of the base all makers share).
        let vendor = chain.iter().find(|c| c.origin == Origin::System).map(|c| c.vendor.clone()).unwrap_or_else(|| r.vendor.clone());
        out.push(Preset { kind: r.kind, name: name.clone(), vendor, origin: r.origin, values, file: Some(r.file.clone()) });
    }
    out
}

/// Every preset at hand: Mendy's, an installed OrcaSlicer's, and the user's own.
#[derive(Clone, Debug, Default)]
pub struct Library {
    pub presets: Vec<Preset>,
}

impl Library {
    pub fn load(own: Option<&Path>) -> Library {
        let mut presets = builtin();
        for d in orca_dirs() {
            presets.extend(read_orca(&d));
        }
        if let Some(d) = own {
            presets.extend(read_own(d));
        }
        Library { presets }
    }

    pub fn of(&self, kind: Kind) -> impl Iterator<Item = &Preset> {
        self.presets.iter().filter(move |p| p.kind == kind)
    }

    /// The filament preset for what a Bambu Lab printer says is loaded: its
    /// filament id ("GFA00", Bambu PLA Basic) for this printer, else the
    /// generic one of its type ("PLA", "PETG-CF"), else any of that type.
    pub fn filament_for(&self, machine: &Preset, id: &str, kind: &str) -> Option<&Preset> {
        let fitting: Vec<&Preset> = self.of(Kind::Filament).filter(|p| p.fits(machine)).collect();
        // Of several, the printer maker's own first (made for this printer).
        fn best<'a>(v: Vec<&'a Preset>, machine: &Preset) -> Option<&'a Preset> {
            v.iter().find(|p| p.vendor == machine.vendor && p.origin == Origin::System).or_else(|| v.first()).copied()
        }
        let id = id.trim();
        if !id.is_empty() {
            if let Some(p) = best(fitting.iter().copied().filter(|p| p.bambu_filament_id().as_deref() == Some(id)).collect(), machine) {
                return Some(p);
            }
        }
        let kind = kind.trim().to_uppercase();
        if kind.is_empty() {
            return None;
        }
        let of_kind = |p: &&Preset| p.get("filament_type").is_some_and(|t| t.to_uppercase() == kind);
        let generic: Vec<&Preset> = fitting.iter().copied().filter(of_kind).filter(|p| p.name.starts_with("Generic ")).collect();
        best(generic, machine).or_else(|| best(fitting.iter().copied().filter(of_kind).collect(), machine))
    }

    /// By name; the user's own first, then the latest read.
    pub fn find(&self, kind: Kind, name: &str) -> Option<&Preset> {
        self.presets.iter().rev().find(|p| p.kind == kind && p.name == name)
    }

    /// The named one, or the first of its kind that fits the printer.
    pub fn pick(&self, kind: Kind, name: &str, machine: Option<&Preset>) -> Option<&Preset> {
        self.find(kind, name).or_else(|| self.of(kind).find(|p| machine.is_none_or(|m| p.fits(m))))
    }

    /// Saves a user preset as standalone JSON in a folder; it replaces one
    /// of the same name and kind.
    pub fn save(&mut self, dir: &Path, mut p: Preset, changes: &BTreeMap<String, String>) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let safe: String = p.name.chars().map(|c| if c.is_alphanumeric() || " -_.@()".contains(c) { c } else { '_' }).collect();
        let file = dir.join(format!("{}_{}.json", p.kind.key(), safe));
        let mut values = serde_json::from_str::<Map<String, Value>>(&p.to_json(changes)).unwrap_or_default();
        values.insert("inherits".into(), Value::String(String::new()));
        std::fs::write(&file, serde_json::to_string_pretty(&values).unwrap_or_default())?;
        values.remove("inherits");
        (p.values, p.origin, p.vendor, p.file) = (values, Origin::Own, "User".into(), Some(file));
        self.presets.retain(|q| !(q.kind == p.kind && q.name == p.name && q.origin == Origin::Own));
        self.presets.push(p);
        Ok(())
    }

    /// Deletes a user preset made in Mendy.
    pub fn delete(&mut self, kind: Kind, name: &str) {
        self.presets.retain(|p| {
            let gone = p.kind == kind && p.name == name && p.origin == Origin::Own;
            if gone {
                if let Some(f) = &p.file {
                    let _ = std::fs::remove_file(f);
                }
            }
            !gone
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_presets_have_what_a_slice_needs() {
        let all = builtin();
        let m = all.iter().find(|p| p.kind == Kind::Machine).unwrap();
        assert_eq!(m.bed(), ([220.0, 220.0, 250.0], [0.0, 0.0]));
        let f = all.iter().find(|p| p.name == "Generic PLA").unwrap();
        assert_eq!(f.number("nozzle_temperature"), Some(210.0));
        assert_eq!(f.number("filament_max_volumetric_speed"), Some(15.0));
        assert!(all.iter().filter(|p| p.kind == Kind::Process).count() >= 6);
        assert!(all.iter().all(|p| p.fits(m)));
    }

    #[test]
    fn json_for_the_slicer_stands_alone() {
        let all = builtin();
        let f = all.iter().find(|p| p.name == "Generic PETG").unwrap();
        let changes = BTreeMap::from([("nozzle_temperature".to_string(), "245".to_string()), ("layer_height".to_string(), "0.3".to_string())]);
        let v: Value = serde_json::from_str(&f.to_json(&changes)).unwrap();
        assert_eq!(v["from"], "User");
        assert_eq!(v["type"], "filament");
        assert_eq!(v["nozzle_temperature"], serde_json::json!(["245"]));
        // A process setting stays out of a filament.
        assert!(v.get("layer_height").is_none());
        assert!(v.get("inherits").is_none());
    }

    #[test]
    fn inherits_are_flattened() {
        let dir = std::env::temp_dir().join(format!("mendy-orca-{}", std::process::id()));
        let sys = dir.join("system/Acme");
        std::fs::create_dir_all(sys.join("machine")).unwrap();
        std::fs::create_dir_all(dir.join("user/default/machine")).unwrap();
        let w = |p: PathBuf, v: Value| std::fs::write(p, v.to_string()).unwrap();
        w(sys.join("machine/fdm_common.json"), serde_json::json!({"name":"fdm_common","instantiation":"false","printable_height":"200","nozzle_diameter":["0.4"],"gcode_flavor":"marlin"}));
        w(sys.join("machine/Acme One 0.4 nozzle.json"), serde_json::json!({"name":"Acme One 0.4 nozzle","inherits":"fdm_common","instantiation":"true","printable_area":["0x0","180x0","180x180","0x180"]}));
        w(dir.join("user/default/machine/Mine.json"), serde_json::json!({"name":"Mine","inherits":"Acme One 0.4 nozzle","printable_height":"210"}));
        let all = read_orca(&dir);
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(all.len(), 2, "{:?}", all.iter().map(|p| &p.name).collect::<Vec<_>>());
        let mine = all.iter().find(|p| p.name == "Mine").unwrap();
        assert_eq!(mine.bed(), ([180.0, 180.0, 210.0], [0.0, 0.0]));
        assert_eq!(mine.get("gcode_flavor").as_deref(), Some("marlin"));
        assert_eq!(mine.vendor, "Acme");
        assert_eq!(mine.origin, Origin::OrcaUser);
    }

    #[test]
    fn own_presets_are_saved_and_read_again() {
        let dir = std::env::temp_dir().join(format!("mendy-own-{}", std::process::id()));
        let mut lib = Library { presets: builtin() };
        let mut p = lib.find(Kind::Process, "0.20mm Standard @Generic").unwrap().clone();
        p.name = "My strong".into();
        lib.save(&dir, p, &BTreeMap::from([("wall_loops".to_string(), "4".to_string())])).unwrap();
        let back = read_own(&dir);
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].kind, Kind::Process);
        assert_eq!(back[0].number("wall_loops"), Some(4.0));
        assert_eq!(lib.find(Kind::Process, "My strong").unwrap().origin, Origin::Own);
    }
}

#[cfg(test)]
mod orca {
    use super::*;

    /// MENDY_OUT=/some/dir cargo test -p mendy-document write_generic_json -- --ignored
    #[test]
    #[ignore]
    fn write_generic_json() {
        let dir = PathBuf::from(std::env::var("MENDY_OUT").unwrap());
        let all = builtin();
        for (file, name) in [("m.json", "Generic 220 mm (Marlin)"), ("p.json", "0.20mm Standard @Generic"), ("f.json", "Generic PLA")] {
            let p = all.iter().find(|p| p.name == name).unwrap();
            std::fs::write(dir.join(file), p.to_json(&BTreeMap::new())).unwrap();
        }
    }

    #[test]
    fn a_loaded_filament_finds_its_preset() {
        let p = |kind: Kind, name: &str, vendor: &str, origin: Origin, v: serde_json::Value| Preset { kind, name: name.into(), vendor: vendor.into(), origin, values: v.as_object().unwrap().clone(), file: None };
        let p1s = p(Kind::Machine, "Bambu Lab P1S 0.4 nozzle", "BBL", Origin::System, serde_json::json!({}));
        let lib = Library {
            presets: vec![
                p(Kind::Filament, "Bambu PLA Basic @BBL X1C", "BBL", Origin::System, serde_json::json!({"filament_id": "GFA00", "filament_type": ["PLA"], "compatible_printers": ["Bambu Lab X1 Carbon 0.4 nozzle"]})),
                p(Kind::Filament, "Bambu PLA Basic @BBL P1S", "BBL", Origin::System, serde_json::json!({"filament_id": "OFoiVqVM", "setting_id": "GFSA00_05", "filament_type": ["PLA"], "compatible_printers": ["Bambu Lab P1S 0.4 nozzle"]})),
                p(Kind::Filament, "Generic PETG @BBL P1S", "BBL", Origin::System, serde_json::json!({"filament_id": "GFG99", "filament_type": ["PETG"], "compatible_printers": ["Bambu Lab P1S 0.4 nozzle"]})),
                p(Kind::Filament, "Generic PLA", "Generic", Origin::Mendy, serde_json::json!({"filament_type": ["PLA"]})),
            ],
        };
        assert_eq!(lib.filament_for(&p1s, "GFA00", "PLA").unwrap().name, "Bambu PLA Basic @BBL P1S");
        // A maker's filament not known here: the generic one of its type.
        assert_eq!(lib.filament_for(&p1s, "GFL04", "PETG").unwrap().name, "Generic PETG @BBL P1S");
        assert_eq!(lib.filament_for(&p1s, "", "pla").unwrap().name, "Generic PLA");
        assert!(lib.filament_for(&p1s, "", "").is_none());
    }

    #[test]
    fn makers_presets_are_read_from_their_cache() {
        let dir = std::env::temp_dir().join(format!("mendy-opc-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("system")).unwrap();
        std::fs::write(dir.join("system/Acme.opc"), crate::print::opc::tests_sample()).unwrap();
        let all = read_orca(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        let m = all.iter().find(|p| p.name == "Acme One 0.4 nozzle").unwrap();
        assert_eq!((m.kind, m.vendor.as_str(), m.origin), (Kind::Machine, "Acme", Origin::System));
        // Flattened: the base's flavor and nozzle, its own bed.
        assert_eq!((m.get("gcode_flavor").as_deref(), m.number("nozzle_diameter")), (Some("klipper"), Some(0.4)));
        assert_eq!(m.get("printable_area").as_deref(), Some("0x0"));
        assert!(!all.iter().any(|p| p.name == "acme_common"));
        assert!(all.iter().any(|p| p.name == "Acme PLA" && p.kind == Kind::Filament));
    }

    /// An OrcaSlicer folder named by MENDY_ORCA_DIR, with Bambu Lab's cache
    /// in it (cargo test -- --ignored bambu).
    #[test]
    #[ignore]
    fn bambu_presets_from_a_real_cache() {
        let Some(dir) = std::env::var_os("MENDY_ORCA_DIR") else { return };
        let t = std::time::Instant::now();
        let all = read_orca(Path::new(&dir));
        println!("{} presets in {:?}", all.len(), t.elapsed());
        let m = all.iter().find(|p| p.kind == Kind::Machine && p.name == "Bambu Lab P1S 0.4 nozzle").expect("the P1S");
        println!("P1S: area {:?} height {:?} flavor {:?} semm {:?}", m.get("printable_area"), m.get("printable_height"), m.get("gcode_flavor"), m.get("single_extruder_multi_material"));
        assert_eq!(m.values["printable_area"], serde_json::json!(["0x0", "256x0", "256x256", "0x256"]));
        let f: Vec<&str> = all.iter().filter(|p| p.kind == Kind::Filament && p.fits(m)).map(|p| p.name.as_str()).collect();
        println!("{} filaments fit, e.g. {:?}", f.len(), &f[..f.len().min(5)]);
        assert!(f.contains(&"Bambu PLA Basic @BBL P1S 0.4 nozzle") || f.iter().any(|n| n.starts_with("Bambu PLA Basic")));
        let p: Vec<&str> = all.iter().filter(|p| p.kind == Kind::Process && p.fits(m)).map(|p| p.name.as_str()).collect();
        println!("{} processes fit, e.g. {:?}", p.len(), &p[..p.len().min(5)]);
        assert!(!p.is_empty());
        let lib = Library { presets: all.clone() };
        for key in ["default_filament_profile", "default_print_profile"] {
            let want = m.get(key).unwrap_or_default();
            let kind = if key.contains("filament") { Kind::Filament } else { Kind::Process };
            let found = lib.find(kind, &want);
            println!("{key}: {want:?} found {} fits {:?} origin {:?}", found.is_some(), found.map(|f| f.fits(m)), found.map(|f| f.origin));
            assert!(found.is_some_and(|f| f.fits(m)), "{key}");
        }
        // What an AMS says it holds.
        for (id, kind) in [("GFA00", "PLA"), ("GFG00", "PETG"), ("GFL99", "PLA"), ("GFB99", "ABS"), ("", "TPU")] {
            let f = lib.filament_for(m, id, kind);
            println!("{id} {kind}: {:?}", f.map(|f| &f.name));
            assert!(f.is_some(), "{id} {kind}");
        }
        assert!(lib.filament_for(m, "GFA00", "PLA").unwrap().name.starts_with("Bambu PLA Basic"));
    }
}
