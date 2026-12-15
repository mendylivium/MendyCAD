//! How a part looks: appearances, decals, and the scene around it.

use crate::document::{BodyMark, FaceRef, FeatureId};
use crate::import::Blob;
use crate::DVec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Pattern {
    Brushed,
    Wood,
    Carbon,
    Checker,
    Knurl,
    Fabric,
    Concrete,
    Marble,
    Leather,
    Cast,
    Mesh,
    Stripes,
    /// A cosmetic thread: rings a pitch apart, along a round face.
    Thread,
}

impl Pattern {
    pub const ALL: [(Pattern, &'static str); 13] = [
        (Pattern::Brushed, "Brushed"),
        (Pattern::Wood, "Wood grain"),
        (Pattern::Carbon, "Carbon fiber"),
        (Pattern::Checker, "Checker"),
        (Pattern::Knurl, "Knurled"),
        (Pattern::Fabric, "Fabric"),
        (Pattern::Concrete, "Concrete"),
        (Pattern::Marble, "Marble"),
        (Pattern::Leather, "Leather"),
        (Pattern::Cast, "Cast"),
        (Pattern::Mesh, "Perforated"),
        (Pattern::Stripes, "Stripes"),
        (Pattern::Thread, "Thread"),
    ];
    pub fn name(self) -> &'static str {
        Pattern::ALL.iter().find(|p| p.0 == self).map_or("", |p| p.1)
    }
}

/// A picture that repeats every `size` mm.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Texture {
    pub pattern: Pattern,
    pub size: f64,
    pub angle: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Appearance {
    pub name: String,
    pub color: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
    pub transparency: f32,
    #[serde(default)]
    pub glow: f32,
    #[serde(default)]
    pub texture: Option<Texture>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Target {
    Face(FaceRef),
    Body(BodyMark),
    /// Every face the feature made, as it is rebuilt.
    Feature(FeatureId),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Paint {
    pub on: Target,
    pub look: Appearance,
}

/// A picture on a face, as PNG.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Decal {
    pub id: u32,
    pub name: String,
    pub image: Blob,
    pub face: FaceRef,
    /// Its middle, on the face.
    pub at: DVec3,
    pub width: f64,
    pub height: f64,
    pub angle: f64,
    pub flip: bool,
    pub opacity: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Backdrop {
    /// That of the preferences.
    User,
    Plain,
    Gradient,
    Image,
}

/// Light, reflections and background.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    pub back: Backdrop,
    pub top: [f32; 3],
    pub bottom: [f32; 3],
    /// What is reflected: above, around and below.
    pub sky: [f32; 3],
    pub horizon: [f32; 3],
    pub ground: [f32; 3],
    /// Bright panels: direction, size (cosine), brightness.
    pub lamps: Vec<([f32; 3], f32, f32)>,
    pub ambient: f32,
    pub sun: f32,
    pub floor_shadow: bool,
    #[serde(default)]
    pub image: Option<Blob>,
}

impl Default for Scene {
    fn default() -> Self {
        scenes().remove(0).1.remove(0)
    }
}

fn scene(name: &str, back: Backdrop, top: [f32; 3], bottom: [f32; 3], env: [[f32; 3]; 3], lamps: &[([f32; 3], f32, f32)], ambient: f32, sun: f32, floor: bool) -> Scene {
    Scene { name: name.into(), back, top, bottom, sky: env[0], horizon: env[1], ground: env[2], lamps: lamps.to_vec(), ambient, sun, floor_shadow: floor, image: None }
}

/// The scenes there are, in groups.
pub fn scenes() -> Vec<(&'static str, Vec<Scene>)> {
    use Backdrop::*;
    const DAY: [[f32; 3]; 3] = [[0.95, 0.98, 1.05], [1.0, 1.0, 1.0], [0.55, 0.55, 0.57]];
    const SOFT: &[([f32; 3], f32, f32)] = &[([0.5, 0.75, 0.45], 0.92, 2.2), ([-0.8, 0.35, 0.3], 0.95, 1.3)];
    const THREE: &[([f32; 3], f32, f32)] = &[([0.6, 0.6, 0.6], 0.95, 4.0), ([-0.8, 0.3, 0.5], 0.96, 2.2), ([0.1, 0.5, -0.9], 0.95, 2.6)];
    vec![
        ("Basic Scenes", vec![
            scene("Default", User, [0.74, 0.80, 0.88], [0.97, 0.98, 0.99], DAY, SOFT, 1.0, 1.0, false),
            scene("Plain White", Plain, [1.0; 3], [1.0; 3], DAY, SOFT, 1.0, 1.0, false),
            scene("3 Point Faded", Gradient, [0.86, 0.87, 0.90], [1.0; 3], DAY, THREE, 0.95, 1.0, true),
            scene("3 Point Blue", Gradient, [0.35, 0.50, 0.72], [0.80, 0.88, 0.96], [[0.8, 0.9, 1.1], [0.95, 1.0, 1.1], [0.4, 0.45, 0.55]], THREE, 0.95, 1.0, true),
            scene("Ambient Only", Gradient, [0.80, 0.82, 0.84], [0.97, 0.97, 0.97], [[1.0; 3], [1.0; 3], [1.0; 3]], &[], 1.7, 0.15, false),
            scene("Backdrop - Grey with Overhead Light", Gradient, [0.50, 0.51, 0.53], [0.78, 0.78, 0.79], [[0.5, 0.5, 0.52], [0.6, 0.6, 0.61], [0.3, 0.3, 0.3]], &[([0.0, 1.0, 0.1], 0.80, 4.0)], 0.75, 1.1, true),
        ]),
        ("Studio Scenes", vec![
            scene("Light Box", Plain, [0.98, 0.98, 0.98], [0.98, 0.98, 0.98], [[1.3; 3], [1.1; 3], [0.9; 3]], &[([0.0, 1.0, 0.0], 0.7, 2.0), ([0.9, 0.3, 0.3], 0.85, 1.8), ([-0.9, 0.3, 0.3], 0.85, 1.8)], 1.25, 0.7, true),
            scene("Reflective Floor Black", Gradient, [0.02, 0.02, 0.03], [0.16, 0.16, 0.18], [[0.30; 3], [0.42, 0.42, 0.45], [0.06; 3]], &[([0.6, 0.7, 0.4], 0.93, 8.0), ([-0.9, 0.2, 0.2], 0.95, 5.0), ([0.2, 0.3, -0.9], 0.93, 6.0)], 1.3, 1.5, true),
            scene("Strip Lighting", Gradient, [0.30, 0.31, 0.34], [0.62, 0.63, 0.66], [[0.35; 3], [0.5; 3], [0.22; 3]], &[([0.8, 0.5, 0.3], 0.97, 9.0), ([-0.8, 0.5, 0.3], 0.97, 9.0), ([0.0, 0.9, -0.4], 0.96, 7.0)], 0.7, 0.9, true),
            scene("Warm Kitchen", Gradient, [0.80, 0.66, 0.50], [0.97, 0.92, 0.84], [[1.1, 0.95, 0.75], [1.0, 0.85, 0.65], [0.5, 0.38, 0.28]], SOFT, 0.95, 1.0, true),
        ]),
        ("Presentation Scenes", vec![
            scene("Rooftop", Gradient, [0.35, 0.58, 0.88], [0.86, 0.92, 0.97], [[0.45, 0.68, 1.15], [1.0, 1.0, 1.0], [0.45, 0.44, 0.42]], &[([0.5, 0.75, 0.45], 0.985, 14.0)], 0.9, 1.3, true),
            scene("Courtyard", Gradient, [0.62, 0.75, 0.82], [0.80, 0.84, 0.74], [[0.8, 0.95, 1.05], [0.9, 0.95, 0.85], [0.35, 0.45, 0.28]], SOFT, 0.95, 1.05, true),
            scene("Sunset", Gradient, [0.28, 0.28, 0.52], [0.98, 0.66, 0.42], [[0.4, 0.4, 0.75], [1.5, 0.85, 0.5], [0.25, 0.18, 0.2]], &[([0.9, 0.15, 0.3], 0.97, 9.0)], 0.75, 1.0, true),
            scene("Night", Gradient, [0.02, 0.03, 0.07], [0.10, 0.12, 0.20], [[0.22, 0.26, 0.42], [0.30, 0.35, 0.52], [0.05; 3]], &[([0.4, 0.8, 0.4], 0.96, 7.0)], 1.0, 1.0, true),
        ]),
    ]
}

fn look(name: &str, color: [f32; 3], metallic: f32, roughness: f32) -> Appearance {
    Appearance { name: name.into(), color, metallic, roughness, transparency: 0.0, glow: 0.0, texture: None }
}

impl Appearance {
    fn with(mut self, pattern: Pattern, size: f64) -> Appearance {
        self.texture = Some(Texture { pattern, size, angle: 0.0 });
        self
    }
    fn clear(mut self, t: f32) -> Appearance {
        self.transparency = t;
        self
    }
    fn lit(mut self, g: f32) -> Appearance {
        self.glow = g;
        self
    }

    /// Plain, in a color.
    pub fn plain(color: [f32; 3]) -> Appearance {
        look("color", color, 0.0, 0.45)
    }

    /// Values that make sense.
    pub fn sound(mut self) -> Appearance {
        for v in self.color.iter_mut().chain([&mut self.metallic, &mut self.roughness, &mut self.transparency, &mut self.glow]) {
            *v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.5 };
        }
        if let Some(t) = &mut self.texture {
            t.size = if t.size.is_finite() { t.size.clamp(0.01, 1e5) } else { 20.0 };
            t.angle = if t.angle.is_finite() { t.angle } else { 0.0 };
        }
        self
    }
}

/// The library of appearances, in groups.
pub fn library() -> Vec<(&'static str, Vec<Appearance>)> {
    use Pattern::*;
    vec![
        ("Plastic", vec![
            look("white high gloss plastic", [0.93, 0.93, 0.92], 0.0, 0.12),
            look("black high gloss plastic", [0.03, 0.03, 0.035], 0.0, 0.12),
            look("red high gloss plastic", [0.75, 0.05, 0.05], 0.0, 0.14),
            look("blue high gloss plastic", [0.06, 0.18, 0.65], 0.0, 0.14),
            look("green high gloss plastic", [0.06, 0.45, 0.14], 0.0, 0.14),
            look("yellow high gloss plastic", [0.95, 0.75, 0.05], 0.0, 0.14),
            look("orange high gloss plastic", [0.95, 0.40, 0.03], 0.0, 0.14),
            look("grey medium gloss plastic", [0.50, 0.51, 0.53], 0.0, 0.4),
            look("black low gloss plastic", [0.06, 0.06, 0.065], 0.0, 0.75),
            look("ivory low gloss plastic", [0.88, 0.85, 0.74], 0.0, 0.7),
            look("clear plastic", [0.92, 0.96, 1.0], 0.0, 0.08).clear(0.72),
            look("translucent red plastic", [0.85, 0.05, 0.05], 0.0, 0.1).clear(0.5),
        ]),
        ("Metal", vec![
            look("polished steel", [0.78, 0.79, 0.80], 1.0, 0.14),
            look("brushed steel", [0.72, 0.73, 0.74], 0.95, 0.36).with(Brushed, 20.0),
            look("cast iron", [0.22, 0.22, 0.23], 0.7, 0.75).with(Cast, 12.0),
            look("galvanized steel", [0.66, 0.68, 0.70], 0.85, 0.5),
            look("polished aluminum", [0.91, 0.92, 0.93], 1.0, 0.16),
            look("brushed aluminum", [0.86, 0.87, 0.88], 0.95, 0.38).with(Brushed, 20.0),
            look("anodized black aluminum", [0.06, 0.06, 0.07], 0.75, 0.4),
            look("anodized red aluminum", [0.60, 0.05, 0.06], 0.85, 0.32),
            look("anodized blue aluminum", [0.05, 0.18, 0.62], 0.85, 0.32),
            look("chrome", [0.95, 0.95, 0.96], 1.0, 0.04),
            look("polished brass", [0.90, 0.74, 0.38], 1.0, 0.16),
            look("brushed brass", [0.84, 0.69, 0.36], 0.95, 0.38).with(Brushed, 20.0),
            look("polished copper", [0.93, 0.60, 0.45], 1.0, 0.16),
            look("bronze", [0.62, 0.45, 0.25], 1.0, 0.3),
            look("gold", [1.0, 0.80, 0.34], 1.0, 0.12),
            look("titanium", [0.60, 0.58, 0.56], 1.0, 0.32),
            look("knurled steel", [0.60, 0.61, 0.62], 0.9, 0.4).with(Knurl, 4.0),
            look("perforated steel", [0.62, 0.63, 0.65], 0.85, 0.4).with(Mesh, 8.0),
        ]),
        ("Painted", vec![
            look("car paint red", [0.55, 0.01, 0.02], 0.35, 0.12),
            look("car paint blue", [0.02, 0.08, 0.42], 0.4, 0.12),
            look("car paint silver", [0.68, 0.69, 0.71], 0.7, 0.2),
            look("car paint black", [0.01, 0.01, 0.012], 0.3, 0.08),
            look("powder coat white", [0.88, 0.88, 0.87], 0.0, 0.6),
            look("powder coat black", [0.05, 0.05, 0.05], 0.0, 0.65),
            look("powder coat grey", [0.36, 0.37, 0.39], 0.0, 0.62),
        ]),
        ("Rubber", vec![
            look("matte rubber", [0.05, 0.05, 0.05], 0.0, 0.92),
            look("gloss rubber", [0.04, 0.04, 0.045], 0.0, 0.4),
            look("red rubber", [0.55, 0.07, 0.06], 0.0, 0.85),
            look("silicone", [0.85, 0.88, 0.90], 0.0, 0.5).clear(0.35),
        ]),
        ("Glass", vec![
            look("clear glass", [0.94, 0.98, 1.0], 0.0, 0.03).clear(0.82),
            look("green glass", [0.55, 0.85, 0.65], 0.0, 0.04).clear(0.65),
            look("blue glass", [0.45, 0.65, 0.95], 0.0, 0.04).clear(0.65),
            look("smoked glass", [0.12, 0.12, 0.13], 0.0, 0.05).clear(0.5),
            look("frosted glass", [0.90, 0.94, 0.96], 0.0, 0.7).clear(0.45),
            look("mirror", [0.97, 0.97, 0.98], 1.0, 0.0),
        ]),
        ("Organic", vec![
            look("oak", [0.76, 0.58, 0.37], 0.0, 0.5).with(Wood, 60.0),
            look("walnut", [0.36, 0.23, 0.14], 0.0, 0.48).with(Wood, 60.0),
            look("pine", [0.87, 0.72, 0.50], 0.0, 0.55).with(Wood, 70.0),
            look("cherry", [0.55, 0.27, 0.15], 0.0, 0.42).with(Wood, 60.0),
            look("brown leather", [0.36, 0.20, 0.11], 0.0, 0.6).with(Leather, 25.0),
            look("black leather", [0.06, 0.055, 0.05], 0.0, 0.5).with(Leather, 25.0),
        ]),
        ("Stone", vec![
            look("concrete", [0.62, 0.61, 0.59], 0.0, 0.95).with(Concrete, 80.0),
            look("white marble", [0.92, 0.91, 0.89], 0.0, 0.12).with(Marble, 120.0),
            look("green marble", [0.18, 0.36, 0.28], 0.0, 0.12).with(Marble, 120.0),
            look("black granite", [0.10, 0.10, 0.11], 0.0, 0.15).with(Concrete, 30.0),
        ]),
        ("Fabric", vec![
            look("blue cotton", [0.20, 0.30, 0.55], 0.0, 0.95).with(Fabric, 8.0),
            look("grey cotton", [0.55, 0.55, 0.56], 0.0, 0.95).with(Fabric, 8.0),
            look("red cotton", [0.62, 0.12, 0.12], 0.0, 0.95).with(Fabric, 8.0),
        ]),
        ("Miscellaneous", vec![
            look("carbon fiber", [0.16, 0.16, 0.17], 0.2, 0.2).with(Carbon, 12.0),
            look("checker", [0.85, 0.85, 0.85], 0.0, 0.4).with(Checker, 20.0),
            look("safety stripes", [0.95, 0.75, 0.05], 0.0, 0.5).with(Stripes, 30.0),
            look("LED white", [1.0, 1.0, 1.0], 0.0, 0.4).lit(1.0),
            look("LED red", [1.0, 0.08, 0.05], 0.0, 0.4).lit(1.0),
            look("LED green", [0.1, 1.0, 0.2], 0.0, 0.4).lit(1.0),
            look("LED blue", [0.1, 0.3, 1.0], 0.0, 0.4).lit(1.0),
        ]),
    ]
}

pub fn find(name: &str) -> Option<Appearance> {
    let n = name.trim().to_lowercase();
    library().into_iter().flat_map(|g| g.1).find(|a| a.name.to_lowercase() == n)
}

/// Points along each side of a texture.
pub const SIDE: usize = 256;

fn hash(x: i64, y: i64, seed: u64) -> f32 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ seed.wrapping_mul(0x1656_67B1_9E37_79F9);
    h = (h ^ (h >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    ((h ^ (h >> 32)) & 0xffff) as f32 / 65535.0
}

/// Smooth noise that repeats after `nx`, `ny` cells.
fn noise(u: f32, v: f32, nx: i64, ny: i64, seed: u64) -> f32 {
    let (x, y) = (u * nx as f32, v * ny as f32);
    let (i, j) = (x.floor() as i64, y.floor() as i64);
    let (a, b) = (x - x.floor(), y - y.floor());
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let at = |i: i64, j: i64| hash(i.rem_euclid(nx), j.rem_euclid(ny), seed);
    let (p, q) = (at(i, j) + (at(i + 1, j) - at(i, j)) * s(a), at(i, j + 1) + (at(i + 1, j + 1) - at(i, j + 1)) * s(a));
    p + (q - p) * s(b)
}

fn clouds(u: f32, v: f32, n: i64, seed: u64) -> f32 {
    (0..4).map(|o| noise(u, v, n << o, n << o, seed + o as u64) / (2 << o) as f32).sum::<f32>() / 0.9375
}

/// Brightness of a pattern at a place from 0 to 1; its edges fit together.
pub fn shade(p: Pattern, u: f32, v: f32) -> f32 {
    use std::f32::consts::TAU;
    let wave = |x: f32| 0.5 + 0.5 * (x * TAU).sin();
    match p {
        Pattern::Brushed => 0.80 + 0.14 * noise(u, v, 3, 200, 1) + 0.06 * noise(u, v, 9, 256, 2),
        Pattern::Wood => {
            let bend = 0.10 * noise(u, v, 2, 4, 3) + 0.02 * noise(u, v, 4, 16, 4);
            let ring = wave((v + bend) * 7.0);
            0.62 + 0.26 * ring + 0.12 * noise(u, v, 4, 128, 5)
        }
        Pattern::Carbon => {
            let (x, y) = ((u * 8.0).floor() as i64, (v * 8.0).floor() as i64);
            let (a, b) = ((u * 8.0).fract(), (v * 8.0).fract());
            let along = (x + y).rem_euclid(4) < 2;
            let t = if along { a } else { b };
            let body = 0.35 + 0.65 * (t * std::f32::consts::PI).sin();
            body * (0.88 + 0.12 * wave(if along { v * 64.0 } else { u * 64.0 }))
        }
        Pattern::Checker => if ((u * 2.0).floor() + (v * 2.0).floor()) as i64 % 2 == 0 { 1.0 } else { 0.18 },
        Pattern::Knurl => 0.45 + 0.55 * (wave((u + v) * 4.0) * wave((u - v) * 4.0)).sqrt(),
        Pattern::Fabric => {
            let over = ((u * 8.0).floor() + (v * 8.0).floor()) as i64 % 2 == 0;
            let t = if over { (v * 8.0).fract() } else { (u * 8.0).fract() };
            0.6 + 0.34 * (t * std::f32::consts::PI).sin() + 0.06 * noise(u, v, 64, 64, 6)
        }
        Pattern::Concrete => 0.72 + 0.28 * (0.6 * clouds(u, v, 4, 7) + 0.4 * noise(u, v, 128, 128, 8)),
        Pattern::Marble => {
            let t = clouds(u, v, 3, 9);
            let vein = ((u + v) * 3.0 + t * 2.6).fract() * 2.0 - 1.0;
            1.0 - 0.42 * (1.0 - vein.abs()).powi(7) - 0.06 * t
        }
        Pattern::Leather => {
            // The nearest of scattered points, and how near the next one is.
            let n = 14.0;
            let (x, y) = (u * n, v * n);
            let (mut one, mut two) = (9.0f32, 9.0f32);
            for i in -1..=1 {
                for j in -1..=1 {
                    let (cx, cy) = (x.floor() as i64 + i, y.floor() as i64 + j);
                    let (wx, wy) = (cx.rem_euclid(n as i64), cy.rem_euclid(n as i64));
                    let d = ((cx as f32 + hash(wx, wy, 10) - x).powi(2) + (cy as f32 + hash(wx, wy, 11) - y).powi(2)).sqrt();
                    if d < one {
                        two = one;
                        one = d;
                    } else if d < two {
                        two = d;
                    }
                }
            }
            0.55 + 0.45 * ((two - one) * 4.0).min(1.0)
        }
        Pattern::Cast => 0.7 + 0.3 * (0.5 * noise(u, v, 48, 48, 12) + 0.5 * noise(u, v, 110, 110, 13)),
        Pattern::Mesh => {
            let (a, b) = (((u * 2.0).fract() - 0.5), ((v * 2.0).fract() - 0.5));
            let d = (a * a + b * b).sqrt();
            if d < 0.27 { 0.06 } else if d < 0.31 { 0.5 } else { 1.0 }
        }
        Pattern::Stripes => if ((u + v) * 2.0).rem_euclid(1.0) < 0.5 { 1.0 } else { 0.05 },
        // Crests bright, roots dark, one pitch per tile.
        Pattern::Thread => {
            let t = (v.rem_euclid(1.0) - 0.5).abs() * 2.0;
            0.3 + 0.7 * (1.0 - t).powf(0.7)
        }
    }
}

/// The picture of a pattern with all its smaller versions, as RGBA.
pub fn tile(p: Pattern) -> (Vec<u8>, u32) {
    let mut level: Vec<f32> = (0..SIDE * SIDE).map(|i| shade(p, ((i % SIDE) as f32 + 0.5) / SIDE as f32, ((i / SIDE) as f32 + 0.5) / SIDE as f32).clamp(0.0, 1.0)).collect();
    let (mut out, mut n, mut levels) = (vec![], SIDE, 0);
    loop {
        out.extend(level.iter().flat_map(|v| {
            let b = (v * 255.0).round() as u8;
            [b, b, b, 255]
        }));
        levels += 1;
        if n == 1 {
            return (out, levels);
        }
        n /= 2;
        level = (0..n * n).map(|i| {
            let (x, y) = (i % n * 2, i / n * 2);
            (level[y * 2 * n + x] + level[y * 2 * n + x + 1] + level[(y + 1) * 2 * n + x] + level[(y + 1) * 2 * n + x + 1]) / 4.0
        }).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_repeat() {
        for (p, name) in Pattern::ALL {
            let (t, n) = tile(p);
            assert_eq!((n, t.len()), (9, 4 * (SIDE * SIDE * 4 - 1) / 3), "{name}");
            // They differ from place to place, and go on over their edges.
            let v: Vec<f32> = (0..4000).map(|i| shade(p, (i % 63) as f32 / 63.0, (i / 63) as f32 / 63.0)).collect();
            let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
            assert!(hi - lo > 0.05 && lo >= -0.01 && hi <= 1.01, "{name} {lo} {hi}");
            if !matches!(p, Pattern::Checker | Pattern::Mesh | Pattern::Stripes | Pattern::Carbon | Pattern::Fabric) {
                for i in 0..50 {
                    let k = i as f32 / 50.0;
                    let (a, b) = (shade(p, 0.0, k) - shade(p, 0.99999, k), shade(p, k, 0.0) - shade(p, k, 0.99999));
                    assert!(a.abs() < 0.12 && b.abs() < 0.12, "{name} {k}: {a} {b}");
                }
            }
        }
    }

    #[test]
    fn libraries() {
        let mut names: Vec<String> = library().into_iter().flat_map(|g| g.1).map(|a| a.name).collect();
        let n = names.len();
        assert!(n > 60 && find("Polished Brass").is_some() && find("nothing").is_none());
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n);
        for a in library().into_iter().flat_map(|g| g.1) {
            assert!(a.clone().sound() == a, "{}", a.name);
            assert_eq!(serde_json::from_str::<Appearance>(&serde_json::to_string(&a).unwrap()).unwrap(), a);
        }
        assert!(scenes().iter().map(|g| g.1.len()).sum::<usize>() >= 12);
        assert_eq!(Scene::default().name, "Default");
    }
}
