//! G-code read back for the preview: every move of the nozzle, the kind of
//! line it lays (from OrcaSlicer's `;TYPE:` notes), and its layers.

/// The kind of line a move lays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Feature {
    OuterWall,
    InnerWall,
    OverhangWall,
    SparseInfill,
    SolidInfill,
    TopSurface,
    BottomSurface,
    Bridge,
    Gap,
    Ironing,
    Support,
    SupportInterface,
    Skirt,
    Brim,
    PrimeTower,
    Custom,
    /// Moving without laying anything.
    Travel,
}

impl Feature {
    pub const ALL: [Feature; 17] = [
        Feature::OuterWall,
        Feature::InnerWall,
        Feature::OverhangWall,
        Feature::SparseInfill,
        Feature::SolidInfill,
        Feature::TopSurface,
        Feature::BottomSurface,
        Feature::Bridge,
        Feature::Gap,
        Feature::Ironing,
        Feature::Support,
        Feature::SupportInterface,
        Feature::Skirt,
        Feature::Brim,
        Feature::PrimeTower,
        Feature::Custom,
        Feature::Travel,
    ];

    /// From the text after `;TYPE:`.
    pub fn of(name: &str) -> Feature {
        let n = name.trim().to_ascii_lowercase();
        match n.as_str() {
            "outer wall" | "external perimeter" | "perimeter external" => Feature::OuterWall,
            "inner wall" | "perimeter" => Feature::InnerWall,
            "overhang wall" | "overhang perimeter" => Feature::OverhangWall,
            "sparse infill" | "internal infill" | "infill" => Feature::SparseInfill,
            "internal solid infill" | "solid infill" => Feature::SolidInfill,
            "top surface" | "top solid infill" => Feature::TopSurface,
            "bottom surface" | "bottom solid infill" => Feature::BottomSurface,
            "bridge" | "internal bridge" | "bridge infill" => Feature::Bridge,
            "gap infill" | "gap fill" => Feature::Gap,
            "ironing" => Feature::Ironing,
            "support" | "support material" => Feature::Support,
            "support interface" | "support material interface" | "support transition" => Feature::SupportInterface,
            "skirt" | "skirt/brim" => Feature::Skirt,
            "brim" => Feature::Brim,
            "prime tower" | "wipe tower" => Feature::PrimeTower,
            _ => Feature::Custom,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Feature::OuterWall => "Outer wall",
            Feature::InnerWall => "Inner wall",
            Feature::OverhangWall => "Overhang wall",
            Feature::SparseInfill => "Sparse infill",
            Feature::SolidInfill => "Internal solid infill",
            Feature::TopSurface => "Top surface",
            Feature::BottomSurface => "Bottom surface",
            Feature::Bridge => "Bridge",
            Feature::Gap => "Gap infill",
            Feature::Ironing => "Ironing",
            Feature::Support => "Support",
            Feature::SupportInterface => "Support interface",
            Feature::Skirt => "Skirt",
            Feature::Brim => "Brim",
            Feature::PrimeTower => "Prime tower",
            Feature::Custom => "Custom",
            Feature::Travel => "Travel",
        }
    }

    /// Its color in the preview (sRGB).
    pub fn color(self) -> [f32; 3] {
        let c = |r: u8, g: u8, b: u8| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0];
        match self {
            Feature::OuterWall => c(255, 128, 0),
            Feature::InnerWall => c(255, 230, 77),
            Feature::OverhangWall => c(25, 75, 255),
            Feature::SparseInfill => c(176, 48, 41),
            Feature::SolidInfill => c(150, 84, 204),
            Feature::TopSurface => c(240, 64, 64),
            Feature::BottomSurface => c(102, 92, 199),
            Feature::Bridge => c(76, 153, 204),
            Feature::Gap => c(255, 255, 255),
            Feature::Ironing => c(255, 140, 105),
            Feature::Support => c(0, 255, 0),
            Feature::SupportInterface => c(0, 140, 0),
            Feature::Skirt => c(0, 135, 110),
            Feature::Brim => c(0, 110, 90),
            Feature::PrimeTower => c(179, 179, 179),
            Feature::Custom => c(94, 209, 148),
            Feature::Travel => c(56, 72, 155),
        }
    }
}

/// One straight move of the nozzle, in the bed's axes (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub feature: Feature,
    /// Width and height of the line laid, mm.
    pub width: f32,
    pub height: f32,
    /// mm/s.
    pub speed: f32,
    /// Part cooling fan, 0 to 1.
    pub fan: f32,
    /// Nozzle, °C.
    pub temp: f32,
    /// The filament (tool) laying it: 0 is the first.
    pub tool: u8,
}

/// The moves of one layer: `moves[start..end]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub z: f32,
    pub height: f32,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Toolpath {
    pub moves: Vec<Move>,
    pub layers: Vec<Layer>,
}

impl Toolpath {
    /// The filaments laying the part in each layer, as bits (1 << tool);
    /// moves without filament and the prime tower are left out.
    pub fn layer_tools(&self) -> Vec<u32> {
        self.layers
            .iter()
            .map(|l| self.moves[l.start.min(self.moves.len())..l.end.min(self.moves.len())].iter().filter(|m| m.feature != Feature::Travel && m.feature != Feature::PrimeTower).fold(0u32, |b, m| b | 1u32.checked_shl(m.tool as u32).unwrap_or(0)))
            .collect()
    }

    /// Which features are in it, in the order of the legend.
    pub fn features(&self) -> Vec<Feature> {
        let mut seen = [false; Feature::ALL.len()];
        for m in &self.moves {
            seen[m.feature as usize] = true;
        }
        Feature::ALL.into_iter().filter(|f| seen[*f as usize]).collect()
    }

    /// Lowest and highest of a value over the lines laid (not travel).
    pub fn range(&self, f: impl Fn(&Move) -> f32) -> (f32, f32) {
        self.moves.iter().filter(|m| m.feature != Feature::Travel).map(f).fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)))
    }
}

/// Every move of a G-code text.
pub fn read(text: &str) -> Toolpath {
    let mut out = Toolpath::default();
    let (mut pos, mut e) = ([0.0f32; 3], 0.0f32);
    let (mut absolute, mut absolute_e) = (true, true);
    let (mut feature, mut width, mut height, mut feed, mut fan, mut temp) = (Feature::Custom, 0.45f32, 0.2f32, 1800.0f32, 0.0f32, 0.0f32);
    let mut tool = 0u8;
    let mut layer: Option<Layer> = None;
    let mut pending_z: Option<f32> = None;
    // A layer begun by a line laid before any ;LAYER_CHANGE (a prime line):
    // the first marked layer takes it in.
    let mut auto = false;
    let close = |out: &mut Toolpath, layer: &mut Option<Layer>| {
        if let Some(mut l) = layer.take() {
            l.end = out.moves.len();
            if l.end > l.start {
                out.layers.push(l);
            }
        }
    };
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(c) = line.strip_prefix(';') {
            let c = c.trim_start();
            // Bambu Lab printers get notes of other names: FEATURE, LINE_WIDTH,
            // LAYER_HEIGHT, CHANGE_LAYER and Z_HEIGHT.
            if let Some(t) = c.strip_prefix("TYPE:").or_else(|| c.strip_prefix("FEATURE:")) {
                feature = Feature::of(t);
            } else if let Some(v) = c.strip_prefix("WIDTH:").or_else(|| c.strip_prefix("LINE_WIDTH:")) {
                width = v.trim().parse().unwrap_or(width);
            } else if let Some(v) = c.strip_prefix("HEIGHT:").or_else(|| c.strip_prefix("LAYER_HEIGHT:")) {
                height = v.trim().parse().unwrap_or(height);
            } else if c.starts_with("LAYER_CHANGE") || c.starts_with("CHANGE_LAYER") {
                let start = match (&layer, auto) {
                    (Some(l), true) => l.start,
                    _ => {
                        close(&mut out, &mut layer);
                        out.moves.len()
                    }
                };
                auto = false;
                layer = Some(Layer { z: pos[2], height, start, end: 0 });
                pending_z = None;
            } else if let Some(v) = c.strip_prefix("Z:").or_else(|| c.strip_prefix("Z_HEIGHT:")) {
                if let (Some(l), Ok(z)) = (layer.as_mut(), v.trim().parse::<f32>()) {
                    l.z = z;
                    pending_z = Some(z);
                }
            }
            continue;
        }
        let code = line.split(';').next().unwrap_or("").trim();
        if code.is_empty() {
            continue;
        }
        let mut words = code.split_ascii_whitespace();
        let Some(cmd) = words.next() else { continue };
        let arg = |c: char| code.split_ascii_whitespace().skip(1).find(|w| w.starts_with(c) || w.starts_with(c.to_ascii_lowercase())).and_then(|w| w[1..].parse::<f32>().ok());
        match cmd.to_ascii_uppercase().as_str() {
            "G0" | "G1" | "G2" | "G3" => {
                if let Some(f) = arg('F') {
                    feed = f;
                }
                let mut to = pos;
                for (k, c) in ['X', 'Y', 'Z'].into_iter().enumerate() {
                    if let Some(v) = arg(c) {
                        to[k] = if absolute { v } else { pos[k] + v };
                    }
                }
                let de = match arg('E') {
                    Some(v) if absolute_e => {
                        let d = v - e;
                        e = v;
                        d
                    }
                    Some(v) => v,
                    None => 0.0,
                };
                let laying = de > 1e-6 && (to[0] != pos[0] || to[1] != pos[1]);
                let kind = if laying { feature } else { Feature::Travel };
                let mut points = vec![to];
                // Arcs: in short straight pieces.
                if cmd.ends_with('2') || cmd.ends_with('3') {
                    if let (Some(i), Some(j)) = (arg('I'), arg('J')) {
                        let c = [pos[0] + i, pos[1] + j];
                        let r = (i * i + j * j).sqrt();
                        let a0 = (pos[1] - c[1]).atan2(pos[0] - c[0]);
                        let mut a1 = (to[1] - c[1]).atan2(to[0] - c[0]);
                        let cw = cmd.ends_with('2');
                        if cw && a1 >= a0 {
                            a1 -= std::f32::consts::TAU;
                        }
                        if !cw && a1 <= a0 {
                            a1 += std::f32::consts::TAU;
                        }
                        let n = (((a1 - a0).abs() * r / 0.5).ceil() as usize).clamp(2, 64);
                        points = (1..=n)
                            .map(|k| {
                                let t = k as f32 / n as f32;
                                let a = a0 + (a1 - a0) * t;
                                [c[0] + r * a.cos(), c[1] + r * a.sin(), pos[2] + (to[2] - pos[2]) * t]
                            })
                            .collect();
                        if let Some(last) = points.last_mut() {
                            *last = to;
                        }
                    }
                }
                if layer.is_none() && laying {
                    auto = true;
                    layer = Some(Layer { z: to[2], height, start: out.moves.len(), end: 0 });
                }
                if let (Some(l), true) = (layer.as_mut(), pending_z.is_none() && laying) {
                    // Without ;Z: notes the height of the first line laid is the layer's.
                    if l.start == out.moves.len() || l.z < to[2] {
                        l.z = to[2];
                    }
                }
                let mut from = pos;
                for p in points {
                    if p != from {
                        out.moves.push(Move { from, to: p, feature: kind, width, height, speed: feed / 60.0, fan, temp, tool });
                    }
                    from = p;
                }
                pos = to;
            }
            "G90" => (absolute, absolute_e) = (true, true),
            "G91" => (absolute, absolute_e) = (false, false),
            "M82" => absolute_e = true,
            "M83" => absolute_e = false,
            "G92" => {
                if let Some(v) = arg('E') {
                    e = v;
                }
                for (k, c) in ['X', 'Y', 'Z'].into_iter().enumerate() {
                    if let Some(v) = arg(c) {
                        pos[k] = v;
                    }
                }
            }
            "G28" => {
                pos = [0.0; 3];
            }
            "M106" => fan = (arg('S').unwrap_or(255.0) / 255.0).clamp(0.0, 1.0),
            "M107" => fan = 0.0,
            // A change of filament; Bambu's T255 and T1000 are not ones.
            t if t.len() > 1 && t.starts_with('T') && t[1..].bytes().all(|b| b.is_ascii_digit()) => {
                if let Ok(n) = t[1..].parse::<u32>() {
                    if (n as usize) < super::MAX_FILAMENTS {
                        tool = n as u8;
                    }
                }
            }
            "M104" | "M109" => {
                if let Some(s) = arg('S') {
                    temp = s;
                }
            }
            _ => {}
        }
    }
    close(&mut out, &mut layer);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO_LAYERS: &str = "\
;TYPE:Custom
G28
G90
M83
M104 S210
;LAYER_CHANGE
;Z:0.2
;HEIGHT:0.2
G1 Z0.2 F600
G1 X10 Y10 F9000
;TYPE:Outer wall
;WIDTH:0.45
M106 S255
G1 X20 Y10 E0.5 F1800
G1 X20 Y20 E0.5
G1 E-0.8 F2400
G1 X30 Y30 F9000 ; travel
;TYPE:Sparse infill
G1 X40 Y30 E0.4
;LAYER_CHANGE
;Z:0.4
;HEIGHT:0.2
G1 Z0.4
G2 X50 Y30 I5 J0 E0.6
";

    #[test]
    fn moves_are_read_with_their_kind_and_layer() {
        let t = read(TWO_LAYERS);
        assert_eq!(t.layers.len(), 2, "{:?}", t.layers);
        assert_eq!((t.layers[0].z, t.layers[1].z), (0.2, 0.4));
        let laid: Vec<&Move> = t.moves.iter().filter(|m| m.feature != Feature::Travel).collect();
        assert_eq!(laid[0].feature, Feature::OuterWall);
        assert_eq!((laid[0].from, laid[0].to), ([10.0, 10.0, 0.2], [20.0, 10.0, 0.2]));
        assert_eq!(laid[0].speed, 30.0);
        assert_eq!((laid[0].fan, laid[0].temp), (1.0, 210.0));
        assert!(t.moves.iter().any(|m| m.feature == Feature::Travel && m.to == [30.0, 30.0, 0.2]));
        assert_eq!(laid[2].feature, Feature::SparseInfill);
        // The arc: a half circle in short lines from (40, 30) to (50, 30).
        let arc: Vec<&Move> = t.moves[t.layers[1].start..t.layers[1].end].iter().filter(|m| m.feature != Feature::Travel).collect();
        assert!(arc.len() > 5);
        assert_eq!(arc.last().unwrap().to, [50.0, 30.0, 0.4]);
        assert!(arc.iter().all(|m| ((m.to[0] - 45.0).hypot(m.to[1] - 30.0) - 5.0).abs() < 1e-3));
        assert_eq!(t.features(), vec![Feature::OuterWall, Feature::SparseInfill, Feature::Travel]);
    }

    #[test]
    fn bambu_notes_are_read() {
        let t = read("; CHANGE_LAYER\n; Z_HEIGHT: 0.2\n; LAYER_HEIGHT: 0.2\n; FEATURE: Outer wall\n; LINE_WIDTH: 0.42\nG1 X0 Y0 Z0.2\nG1 X10 Y0 E1\n; CHANGE_LAYER\n; Z_HEIGHT: 0.4\n; LAYER_HEIGHT: 0.2\n; FEATURE: Sparse infill\nG1 Z0.4\nG1 X10 Y10 E2\n");
        assert_eq!(t.layers.len(), 2);
        assert_eq!((t.layers[0].z, t.layers[1].z), (0.2, 0.4));
        let laid: Vec<_> = t.moves.iter().filter(|m| m.feature != Feature::Travel).collect();
        assert_eq!((laid[0].feature, laid[0].width, laid[1].feature), (Feature::OuterWall, 0.42, Feature::SparseInfill));
    }

    #[test]
    fn filament_changes_are_followed() {
        let t = read(";LAYER_CHANGE\n;Z:0.2\nG1 X0 Y0 E0\nG1 X10 Y0 E1\nT1\nG1 X10 Y10 E2\nT255\nT1000\nG1 X0 Y10 E3\nT0\nG1 X0 Y0 E4\n");
        let tools: Vec<u8> = t.moves.iter().map(|m| m.tool).collect();
        assert_eq!(tools, vec![0, 1, 1, 0]);
        assert_eq!(t.layer_tools(), [0b11]);
        let two = read(";LAYER_CHANGE\n;Z:0.2\nG1 X0 Y0 E0\nG1 X10 Y0 E1\n;LAYER_CHANGE\n;Z:0.4\nT2\nG1 X10 Y10 E2\n");
        assert_eq!(two.layer_tools(), [0b1, 0b100]);
    }

    #[test]
    fn names_of_orca_and_prusa_are_known() {
        assert_eq!(Feature::of("Outer wall"), Feature::OuterWall);
        assert_eq!(Feature::of("External perimeter"), Feature::OuterWall);
        assert_eq!(Feature::of("Internal solid infill"), Feature::SolidInfill);
        assert_eq!(Feature::of("Support interface"), Feature::SupportInterface);
        assert_eq!(Feature::of("Something new"), Feature::Custom);
    }

    #[test]
    #[ignore]
    fn read_a_real_file() {
        // MENDY_GCODE=plate_1.gcode cargo test -p mendy-document read_a_real_file -- --ignored --nocapture
        let text = std::fs::read_to_string(std::env::var("MENDY_GCODE").unwrap()).unwrap();
        let t = std::time::Instant::now();
        let p = read(&text);
        eprintln!("{} moves, {} layers, {:?}", p.moves.len(), p.layers.len(), t.elapsed());
        eprintln!("{:?}", p.features());
    }
}
