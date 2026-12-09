//! The settings shown in the 3D Printing workspace, by OrcaSlicer's keys,
//! in its tabs: what each is, how it is edited, and a word on it.

use super::presets::Kind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Quality,
    Strength,
    Speed,
    Support,
    Others,
    Filament,
    Printer,
}

impl Tab {
    /// The tabs of the process, beside the plate.
    pub const PROCESS: [Tab; 5] = [Tab::Quality, Tab::Strength, Tab::Speed, Tab::Support, Tab::Others];

    pub fn name(self) -> &'static str {
        match self {
            Tab::Quality => "Quality",
            Tab::Strength => "Strength",
            Tab::Speed => "Speed",
            Tab::Support => "Support",
            Tab::Others => "Others",
            Tab::Filament => "Filament",
            Tab::Printer => "Printer",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ui {
    /// A number with its unit, within bounds.
    Number { unit: &'static str, min: f64, max: f64 },
    /// A whole number.
    Count { min: i64, max: i64 },
    /// A share, written "15%".
    Percent,
    Bool,
    /// One of Orca's values, with what is shown for it.
    Choice(&'static [(&'static str, &'static str)]),
    /// G-code, many lines.
    Code,
    /// The bed, from `printable_area`.
    Bed,
}

#[derive(Clone, Copy, Debug)]
pub struct Setting {
    pub key: &'static str,
    pub kind: Kind,
    pub tab: Tab,
    pub group: &'static str,
    pub label: &'static str,
    pub ui: Ui,
    /// Shown only with Advanced on.
    pub advanced: bool,
    /// Orca keeps it as a list (one per extruder).
    pub array: bool,
    pub tip: &'static str,
}

const fn n(unit: &'static str, min: f64, max: f64) -> Ui {
    Ui::Number { unit, min, max }
}

const fn c(min: i64, max: i64) -> Ui {
    Ui::Count { min, max }
}

#[allow(clippy::too_many_arguments)]
const fn set(key: &'static str, kind: Kind, tab: Tab, group: &'static str, label: &'static str, ui: Ui, advanced: bool, array: bool, tip: &'static str) -> Setting {
    Setting { key, kind, tab, group, label, ui, advanced, array, tip }
}

const P: Kind = Kind::Process;
const F: Kind = Kind::Filament;
const M: Kind = Kind::Machine;

const SEAMS: &[(&str, &str)] = &[("aligned", "Aligned"), ("nearest", "Nearest"), ("back", "Back"), ("random", "Random")];
const IRONING: &[(&str, &str)] = &[("no ironing", "No ironing"), ("top", "Top surfaces"), ("topmost", "Topmost surface"), ("solid", "All solid layers")];
const WALLS: &[(&str, &str)] = &[("arachne", "Arachne"), ("classic", "Classic")];
const SURFACES: &[(&str, &str)] = &[
    ("monotonic", "Monotonic"),
    ("monotonicline", "Monotonic line"),
    ("zig-zag", "Rectilinear"),
    ("alignedrectilinear", "Aligned rectilinear"),
    ("concentric", "Concentric"),
    ("hilbertcurve", "Hilbert curve"),
    ("archimedeanchords", "Archimedean chords"),
    ("octagramspiral", "Octagram spiral"),
];
const INFILL: &[(&str, &str)] = &[
    ("grid", "Grid"),
    ("zig-zag", "Rectilinear"),
    ("alignedrectilinear", "Aligned rectilinear"),
    ("line", "Line"),
    ("cubic", "Cubic"),
    ("triangles", "Triangles"),
    ("tri-hexagon", "Tri-hexagon"),
    ("gyroid", "Gyroid"),
    ("honeycomb", "Honeycomb"),
    ("3dhoneycomb", "3D honeycomb"),
    ("adaptivecubic", "Adaptive cubic"),
    ("supportcubic", "Support cubic"),
    ("lightning", "Lightning"),
    ("crosshatch", "Cross hatch"),
    ("concentric", "Concentric"),
];
const SUPPORT: &[(&str, &str)] = &[("normal(auto)", "Normal (auto)"), ("tree(auto)", "Tree (auto)"), ("normal(manual)", "Normal (manual)"), ("tree(manual)", "Tree (manual)")];
const STYLES: &[(&str, &str)] = &[("default", "Default"), ("grid", "Grid"), ("snug", "Snug"), ("organic", "Organic"), ("tree_slim", "Tree slim"), ("tree_strong", "Tree strong"), ("tree_hybrid", "Tree hybrid")];
const BRIMS: &[(&str, &str)] = &[("auto_brim", "Auto"), ("no_brim", "No brim"), ("outer_only", "Outer only"), ("inner_only", "Inner only"), ("outer_and_inner", "Outer and inner"), ("brim_ears", "Mouse ears")];
const SEQUENCE: &[(&str, &str)] = &[("by layer", "By layer"), ("by object", "By object")];
const PLATES: &[(&str, &str)] = &[("Textured PEI Plate", "Textured PEI plate"), ("High Temp Plate", "Smooth PEI / high temp plate"), ("Cool Plate", "Cool plate"), ("Engineering Plate", "Engineering plate")];
const FLAVORS: &[(&str, &str)] = &[("marlin2", "Marlin 2"), ("marlin", "Marlin (legacy)"), ("klipper", "Klipper"), ("reprapfirmware", "RepRapFirmware"), ("repetier", "Repetier"), ("smoothie", "Smoothie")];
const FUZZY: &[(&str, &str)] = &[("none", "None"), ("external", "Outer walls"), ("all", "All walls")];

pub const ALL: &[Setting] = &[
    // Quality
    set("layer_height", P, Tab::Quality, "Layer height", "Layer height", n("mm", 0.04, 1.0), false, false, "Height of every layer but the first. Thinner is finer and slower."),
    set("initial_layer_print_height", P, Tab::Quality, "Layer height", "First layer height", n("mm", 0.05, 1.0), false, false, "A thicker first layer sticks to an uneven bed better."),
    set("line_width", P, Tab::Quality, "Line width", "Default", n("mm", 0.1, 2.0), true, false, "Width of the lines laid, where no other width is set."),
    set("outer_wall_line_width", P, Tab::Quality, "Line width", "Outer wall", n("mm", 0.1, 2.0), true, false, ""),
    set("sparse_infill_line_width", P, Tab::Quality, "Line width", "Sparse infill", n("mm", 0.1, 2.0), true, false, ""),
    set("seam_position", P, Tab::Quality, "Seam", "Seam position", Ui::Choice(SEAMS), false, false, "Where each wall loop starts and ends; Aligned puts the seams in one line."),
    set("wall_generator", P, Tab::Quality, "Wall generator", "Wall generator", Ui::Choice(WALLS), true, false, "Arachne varies the line width to fill thin parts."),
    set("ironing_type", P, Tab::Quality, "Ironing", "Ironing type", Ui::Choice(IRONING), false, false, "Goes over top surfaces again with the hot nozzle to smooth them."),
    set("elefant_foot_compensation", P, Tab::Quality, "Precision", "Elephant foot compensation", n("mm", 0.0, 2.0), true, false, "Shrinks the first layer so it does not bulge out."),
    set("xy_hole_compensation", P, Tab::Quality, "Precision", "X-Y hole compensation", n("mm", -2.0, 2.0), true, false, "Grows holes (positive) or shrinks them."),
    set("xy_contour_compensation", P, Tab::Quality, "Precision", "X-Y contour compensation", n("mm", -2.0, 2.0), true, false, "Grows outer edges (positive) or shrinks them."),
    set("fuzzy_skin", P, Tab::Quality, "Fuzzy skin", "Fuzzy skin", Ui::Choice(FUZZY), true, false, "A rough, grippy finish on the walls."),
    // Strength
    set("wall_loops", P, Tab::Strength, "Walls", "Wall loops", c(0, 50), false, false, "How many lines make each wall. More walls are stronger."),
    set("top_shell_layers", P, Tab::Strength, "Top/bottom shells", "Top shell layers", c(0, 100), false, false, ""),
    set("bottom_shell_layers", P, Tab::Strength, "Top/bottom shells", "Bottom shell layers", c(0, 100), false, false, ""),
    set("top_surface_pattern", P, Tab::Strength, "Top/bottom shells", "Top surface pattern", Ui::Choice(SURFACES), false, false, ""),
    set("bottom_surface_pattern", P, Tab::Strength, "Top/bottom shells", "Bottom surface pattern", Ui::Choice(SURFACES), true, false, ""),
    set("sparse_infill_density", P, Tab::Strength, "Sparse infill", "Sparse infill density", Ui::Percent, false, false, "How much of the inside is filled. 15% is light; 40% and over is strong."),
    set("sparse_infill_pattern", P, Tab::Strength, "Sparse infill", "Sparse infill pattern", Ui::Choice(INFILL), false, false, "Gyroid and cubic are strong every way; grid is quick."),
    set("infill_direction", P, Tab::Strength, "Sparse infill", "Infill direction", n("°", 0.0, 360.0), true, false, ""),
    // Speed
    set("initial_layer_speed", P, Tab::Speed, "First layer", "First layer", n("mm/s", 1.0, 500.0), false, true, "Slow, so the first layer sticks."),
    set("outer_wall_speed", P, Tab::Speed, "Other layers", "Outer wall", n("mm/s", 1.0, 1000.0), false, true, ""),
    set("inner_wall_speed", P, Tab::Speed, "Other layers", "Inner wall", n("mm/s", 1.0, 1000.0), false, true, ""),
    set("sparse_infill_speed", P, Tab::Speed, "Other layers", "Sparse infill", n("mm/s", 1.0, 1000.0), false, true, ""),
    set("internal_solid_infill_speed", P, Tab::Speed, "Other layers", "Internal solid infill", n("mm/s", 1.0, 1000.0), false, true, ""),
    set("top_surface_speed", P, Tab::Speed, "Other layers", "Top surface", n("mm/s", 1.0, 1000.0), false, true, ""),
    set("travel_speed", P, Tab::Speed, "Travel", "Travel", n("mm/s", 1.0, 1500.0), false, true, ""),
    // Support
    set("enable_support", P, Tab::Support, "Support", "Enable support", Ui::Bool, false, false, "Holds up overhangs while they are printed."),
    set("support_type", P, Tab::Support, "Support", "Type", Ui::Choice(SUPPORT), false, false, "Tree support touches the part in fewer places."),
    set("support_style", P, Tab::Support, "Support", "Style", Ui::Choice(STYLES), true, false, ""),
    set("support_threshold_angle", P, Tab::Support, "Support", "Threshold angle", n("°", 0.0, 90.0), false, false, "Overhangs flatter than this (from level) get support."),
    set("support_on_build_plate_only", P, Tab::Support, "Support", "On build plate only", Ui::Bool, false, false, "No support standing on the part itself."),
    set("tree_support_branch_angle", P, Tab::Support, "Tree support", "Branch angle", n("°", 0.0, 60.0), true, false, ""),
    set("raft_layers", P, Tab::Support, "Raft", "Raft layers", c(0, 100), true, false, "Layers printed under the part, for a bed that does not hold."),
    set("brim_type", P, Tab::Others, "Bed adhesion", "Brim type", Ui::Choice(BRIMS), false, false, "A brim is a flat ring around the first layer that keeps corners down."),
    set("brim_width", P, Tab::Others, "Bed adhesion", "Brim width", n("mm", 0.0, 100.0), false, false, ""),
    set("skirt_loops", P, Tab::Others, "Bed adhesion", "Skirt loops", c(0, 20), false, false, "Lines around the part, apart from it, that prime the nozzle."),
    set("skirt_distance", P, Tab::Others, "Bed adhesion", "Skirt distance", n("mm", 0.0, 100.0), true, false, ""),
    set("curr_bed_type", P, Tab::Others, "Bed", "Bed type", Ui::Choice(PLATES), false, false, "Picks which of the filament's bed temperatures is used."),
    set("enable_prime_tower", P, Tab::Others, "Prime tower", "Prime tower", Ui::Bool, false, false, "With more than one filament: a tower beside the parts where the nozzle is cleaned after each change of filament."),
    set("prime_tower_width", P, Tab::Others, "Prime tower", "Width", n("mm", 2.0, 300.0), false, false, ""),
    set("prime_volume", P, Tab::Others, "Prime tower", "Prime volume", n("mm³", 0.0, 1000.0), true, false, "Filament laid on the tower at each change."),
    set("prime_tower_brim_width", P, Tab::Others, "Prime tower", "Brim width", n("mm", 0.0, 100.0), true, false, ""),
    set("flush_into_infill", P, Tab::Others, "Prime tower", "Flush into infill", Ui::Bool, true, false, "The old color is pushed out into the parts' infill, which is not seen, to waste less."),
    set("flush_into_objects", P, Tab::Others, "Prime tower", "Flush into objects", Ui::Bool, true, false, "The old color is pushed out into whole parts set aside for it."),
    set("print_sequence", P, Tab::Others, "Special mode", "Print sequence", Ui::Choice(SEQUENCE), true, false, "By object prints each part whole, one after another."),
    set("spiral_mode", P, Tab::Others, "Special mode", "Spiral vase", Ui::Bool, false, false, "One wall in a rising spiral, with no top: for vases."),
    // Filament
    set("nozzle_temperature_initial_layer", F, Tab::Filament, "Temperature", "Nozzle, first layer", n("°C", 0.0, 500.0), false, true, ""),
    set("nozzle_temperature", F, Tab::Filament, "Temperature", "Nozzle, other layers", n("°C", 0.0, 500.0), false, true, ""),
    set("textured_plate_temp_initial_layer", F, Tab::Filament, "Bed temperature", "Textured PEI, first layer", n("°C", 0.0, 150.0), false, true, ""),
    set("textured_plate_temp", F, Tab::Filament, "Bed temperature", "Textured PEI", n("°C", 0.0, 150.0), false, true, ""),
    set("hot_plate_temp_initial_layer", F, Tab::Filament, "Bed temperature", "Smooth PEI, first layer", n("°C", 0.0, 150.0), true, true, ""),
    set("hot_plate_temp", F, Tab::Filament, "Bed temperature", "Smooth PEI", n("°C", 0.0, 150.0), true, true, ""),
    set("cool_plate_temp", F, Tab::Filament, "Bed temperature", "Cool plate", n("°C", 0.0, 150.0), true, true, ""),
    set("eng_plate_temp", F, Tab::Filament, "Bed temperature", "Engineering plate", n("°C", 0.0, 150.0), true, true, ""),
    set("fan_min_speed", F, Tab::Filament, "Cooling", "Fan, least", n("%", 0.0, 100.0), false, true, ""),
    set("fan_max_speed", F, Tab::Filament, "Cooling", "Fan, most", n("%", 0.0, 100.0), false, true, ""),
    set("close_fan_the_first_x_layers", F, Tab::Filament, "Cooling", "No fan for the first", c(0, 100), true, true, "Layers"),
    set("slow_down_layer_time", F, Tab::Filament, "Cooling", "Slow down for layers under", n("s", 0.0, 100.0), true, true, ""),
    set("filament_max_volumetric_speed", F, Tab::Filament, "Flow", "Max volumetric speed", n("mm³/s", 0.5, 100.0), false, true, "How much plastic the hot end can melt; it caps every speed."),
    set("filament_flow_ratio", F, Tab::Filament, "Flow", "Flow ratio", n("", 0.5, 1.5), true, true, ""),
    set("filament_diameter", F, Tab::Filament, "Filament", "Diameter", n("mm", 1.0, 3.0), true, true, ""),
    set("filament_density", F, Tab::Filament, "Filament", "Density", n("g/cm³", 0.5, 5.0), false, true, "For the weight in the statistics."),
    set("filament_cost", F, Tab::Filament, "Filament", "Price", n("per kg", 0.0, 100000.0), false, true, "For the cost in the statistics."),
    // Printer
    set("printable_area", M, Tab::Printer, "Bed", "Bed size", Ui::Bed, false, false, "Width and depth of what the nozzle can reach."),
    set("printable_height", M, Tab::Printer, "Bed", "Max height", n("mm", 1.0, 2000.0), false, false, ""),
    set("nozzle_diameter", M, Tab::Printer, "Extruder", "Nozzle diameter", n("mm", 0.1, 2.0), false, true, ""),
    set("gcode_flavor", M, Tab::Printer, "Firmware", "G-code flavor", Ui::Choice(FLAVORS), false, false, ""),
    set("retraction_length", M, Tab::Printer, "Retraction", "Length", n("mm", 0.0, 20.0), false, true, "About 0.5-1 mm for a direct drive, 4-6 mm for a Bowden tube."),
    set("retraction_speed", M, Tab::Printer, "Retraction", "Speed", n("mm/s", 1.0, 200.0), true, true, ""),
    set("z_hop", M, Tab::Printer, "Retraction", "Z hop", n("mm", 0.0, 5.0), true, true, ""),
    set("default_acceleration", M, Tab::Printer, "Motion", "Acceleration", n("mm/s²", 1.0, 100000.0), true, true, ""),
    set("machine_start_gcode", M, Tab::Printer, "G-code", "Start G-code", Ui::Code, true, false, ""),
    set("machine_end_gcode", M, Tab::Printer, "G-code", "End G-code", Ui::Code, true, false, ""),
];

pub fn find(key: &str) -> Option<&'static Setting> {
    ALL.iter().find(|s| s.key == key)
}

pub fn of_tab(tab: Tab, advanced: bool) -> impl Iterator<Item = &'static Setting> {
    ALL.iter().filter(move |s| s.tab == tab && (advanced || !s.advanced))
}

/// Settings whose label, group or key holds the words looked for.
pub fn search(text: &str) -> Vec<&'static Setting> {
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return vec![];
    }
    ALL.iter()
        .filter(|s| {
            let hay = format!("{} {} {} {}", s.label, s.group, s.key, s.tab.name()).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect()
}

/// What a value is shown as: the label of a choice, else the value itself.
pub fn shown(s: &Setting, value: &str) -> String {
    match s.ui {
        Ui::Choice(list) => list.iter().find(|(k, _)| *k == value).map(|(_, l)| l.to_string()).unwrap_or_else(|| value.to_string()),
        Ui::Bool => if value == "1" || value == "true" { "Yes" } else { "No" }.into(),
        _ => value.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_listed_once_and_searchable() {
        for (i, s) in ALL.iter().enumerate() {
            assert!(ALL[i + 1..].iter().all(|t| t.key != s.key), "{} twice", s.key);
        }
        assert!(search("infill pattern").iter().any(|s| s.key == "sparse_infill_pattern"));
        assert!(search("brim").len() >= 2);
        assert!(of_tab(Tab::Quality, false).count() < of_tab(Tab::Quality, true).count());
        assert_eq!(shown(find("support_type").unwrap(), "tree(auto)"), "Tree (auto)");
    }
}
