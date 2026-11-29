//! Interpolating cubic splines for sketches.

use glam::DVec2;

/// Segments drawn between two spline points.
const STEPS: usize = 12;

/// Second derivatives of the natural cubic spline through `p` at `t`.
fn second_derivatives(t: &[f64], p: &[DVec2]) -> Vec<DVec2> {
    let n = p.len();
    let mut m = vec![DVec2::ZERO; n];
    if n < 3 {
        return m;
    }
    let mut c = vec![0.0; n];
    for i in 1..n - 1 {
        let (h0, h1) = (t[i] - t[i - 1], t[i + 1] - t[i]);
        let rhs = ((p[i + 1] - p[i]) / h1 - (p[i] - p[i - 1]) / h0) * 6.0;
        let den = 2.0 * (h0 + h1) - h0 * c[i - 1];
        c[i] = h1 / den;
        m[i] = (rhs - m[i - 1] * h0) / den;
    }
    for i in (1..n - 1).rev() {
        m[i] = m[i] - m[i + 1] * c[i];
    }
    m
}

/// Dense points on the curve through `points`. A closed curve does not
/// repeat its first point at the end.
pub fn sample(points: &[DVec2], closed: bool) -> Vec<DVec2> {
    let mut p: Vec<DVec2> = vec![];
    for q in points {
        if p.last().is_none_or(|l| l.distance(*q) > 1e-7) {
            p.push(*q);
        }
    }
    if closed && p.len() > 1 && p[0].distance(p[p.len() - 1]) <= 1e-7 {
        p.pop();
    }
    if p.len() < 2 {
        return p;
    }
    let closed = closed && p.len() >= 3;
    // A closed curve is solved as a long open one wrapped around, of which
    // only the middle turn is used: the loose ends have no effect there.
    let n = p.len();
    let lead = if closed { n * (1 + 12 / n) } else { 0 };
    let q: Vec<DVec2> = if closed { (0..2 * lead + n + 1).map(|i| p[i % n]).collect() } else { p };
    let mut t = vec![0.0];
    for w in q.windows(2) {
        t.push(t[t.len() - 1] + w[0].distance(w[1]));
    }
    let m = second_derivatives(&t, &q);
    let spans = if closed { lead..lead + n } else { 0..q.len() - 1 };
    let last = q[spans.end];
    let mut out = vec![];
    for i in spans {
        let h = t[i + 1] - t[i];
        for k in 0..STEPS {
            let b = k as f64 / STEPS as f64;
            let a = 1.0 - b;
            out.push(q[i] * a + q[i + 1] * b + (m[i] * (a * a * a - a) + m[i + 1] * (b * b * b - b)) * (h * h / 6.0));
        }
    }
    if !closed {
        out.push(last);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes_through_its_points() {
        let p = [DVec2::new(0., 0.), DVec2::new(10., 5.), DVec2::new(20., -5.), DVec2::new(30., 0.)];
        let s = sample(&p, false);
        assert_eq!(s.len(), 3 * STEPS + 1);
        for (i, q) in p.iter().enumerate() {
            assert!(s[i * STEPS].distance(*q) < 1e-9);
        }
    }

    #[test]
    fn closed_curve_is_round() {
        let p: Vec<DVec2> = (0..8).map(|i| DVec2::from_angle(i as f64 * std::f64::consts::FRAC_PI_4) * 10.0).collect();
        let s = sample(&p, true);
        assert_eq!(s.len(), 8 * STEPS);
        assert!(s.iter().all(|q| (q.length() - 10.0).abs() < 0.05));
    }

    #[test]
    fn two_points_are_straight() {
        assert!(sample(&[DVec2::ZERO, DVec2::X], false).iter().all(|q| q.y == 0.0));
    }
}
