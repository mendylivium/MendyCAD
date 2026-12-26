//! One tetrahedron with ten nodes: its shape functions and their slopes.

use glam::{DMat3, DVec3};

const A: f64 = 0.585_410_196_624_968_5;
const B: f64 = 0.138_196_601_125_010_5;
/// The four points at which it is measured, by the last three of the four
/// shares of its corners. Each counts a quarter.
pub const GAUSS: [[f64; 3]; 4] = [[B, B, B], [A, B, B], [B, A, B], [B, B, A]];
/// Its corners and middles, to see that it is nowhere inside out.
pub const CHECK: [[f64; 3]; 10] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.5, 0.0, 0.0], [0.5, 0.5, 0.0], [0.0, 0.5, 0.0], [0.0, 0.0, 0.5], [0.5, 0.0, 0.5], [0.0, 0.5, 0.5]];

pub fn shape([x, y, z]: [f64; 3]) -> [f64; 10] {
    let l = [1.0 - x - y - z, x, y, z];
    std::array::from_fn(|i| if i < 4 { l[i] * (2.0 * l[i] - 1.0) } else { let (a, b) = crate::mesh::SIDES[i - 4]; 4.0 * l[a] * l[b] })
}

fn slopes([x, y, z]: [f64; 3]) -> [DVec3; 10] {
    let l = [1.0 - x - y - z, x, y, z];
    let g = [DVec3::NEG_ONE, DVec3::X, DVec3::Y, DVec3::Z];
    std::array::from_fn(|i| if i < 4 { g[i] * (4.0 * l[i] - 1.0) } else { let (a, b) = crate::mesh::SIDES[i - 4]; 4.0 * (g[a] * l[b] + g[b] * l[a]) })
}

/// How much larger it is there (six times the volume), and the slopes of the
/// shape functions in space.
pub fn turn(x: &[DVec3; 10], at: [f64; 3]) -> (f64, [DVec3; 10]) {
    let s = slopes(at);
    let mut j = DMat3::ZERO;
    for (x, s) in x.iter().zip(&s) {
        j += DMat3::from_cols(*x * s.x, *x * s.y, *x * s.z);
    }
    let det = j.determinant();
    let t = if det != 0.0 { j.inverse().transpose() } else { DMat3::ZERO };
    (det, s.map(|s| t * s))
}

/// Seven points of a triangle and what each counts.
pub const TRIANGLE: [([f64; 2], f64); 7] = {
    const A1: f64 = 0.470_142_064_105_115_1;
    const B1: f64 = 0.059_715_871_789_769_8;
    const A2: f64 = 0.101_286_507_323_456_3;
    const B2: f64 = 0.797_426_985_353_087_3;
    const W1: f64 = 0.132_394_152_788_506_2;
    const W2: f64 = 0.125_939_180_544_827_2;
    [([1.0 / 3.0, 1.0 / 3.0], 0.225), ([A1, A1], W1), ([B1, A1], W1), ([A1, B1], W1), ([A2, A2], W2), ([B2, A2], W2), ([A2, B2], W2)]
};

/// A triangle with six nodes there: the shares of its nodes, and the area
/// times two as an arrow square to it.
pub fn side(x: &[DVec3; 6], [u, v]: [f64; 2]) -> ([f64; 6], DVec3) {
    let l = [1.0 - u - v, u, v];
    let n = [l[0] * (2.0 * l[0] - 1.0), l[1] * (2.0 * l[1] - 1.0), l[2] * (2.0 * l[2] - 1.0), 4.0 * l[0] * l[1], 4.0 * l[1] * l[2], 4.0 * l[0] * l[2]];
    let du = [1.0 - 4.0 * l[0], 4.0 * l[1] - 1.0, 0.0, 4.0 * (l[0] - l[1]), 4.0 * l[2], -4.0 * l[2]];
    let dv = [1.0 - 4.0 * l[0], 0.0, 4.0 * l[2] - 1.0, -4.0 * l[1], 4.0 * l[1], 4.0 * (l[0] - l[2])];
    let (mut a, mut b) = (DVec3::ZERO, DVec3::ZERO);
    for i in 0..6 {
        a += x[i] * du[i];
        b += x[i] * dv[i];
    }
    (n, a.cross(b))
}
