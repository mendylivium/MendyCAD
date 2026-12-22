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

/// The way the curve through `points` runs at each of them (per unit of
/// length along the chords), as `sample` draws it.
pub fn derivatives(points: &[DVec2], closed: bool) -> Vec<DVec2> {
    let n = points.len();
    if n < 2 || points.windows(2).any(|w| w[0].distance(w[1]) <= 1e-7) {
        return vec![DVec2::ZERO; n];
    }
    let closed = closed && n >= 3;
    let lead = if closed { n * (1 + 12 / n) } else { 0 };
    let q: Vec<DVec2> = if closed { (0..2 * lead + n + 1).map(|i| points[i % n]).collect() } else { points.to_vec() };
    let mut t = vec![0.0];
    for w in q.windows(2) {
        t.push(t[t.len() - 1] + w[0].distance(w[1]));
    }
    let m = second_derivatives(&t, &q);
    let at = |j: usize| -> DVec2 {
        if j + 1 < q.len() {
            let h = t[j + 1] - t[j];
            (q[j + 1] - q[j]) / h - (m[j] * 2.0 + m[j + 1]) * (h / 6.0)
        } else {
            let h = t[j] - t[j - 1];
            (q[j] - q[j - 1]) / h + (m[j - 1] + m[j] * 2.0) * (h / 6.0)
        }
    };
    (0..n).map(|i| at(lead + i)).collect()
}

/// As `sample`, with the tangent at some points set by hand (SolidWorks'
/// spline handles): each piece between two points is a cubic with the
/// tangents at its ends, the handle's where there is one, else the curve's.
/// `before`: how much stronger the pull is before a point than after it.
pub fn sample_with(points: &[DVec2], closed: bool, handles: &[Option<DVec2>], before: &[f64]) -> Vec<DVec2> {
    let n = points.len();
    if handles.len() != n || handles.iter().all(|h| h.is_none()) || n < 2 {
        return sample(points, closed);
    }
    let closed = closed && n >= 3;
    let d = derivatives(points, closed);
    let tan: Vec<DVec2> = (0..n).map(|i| handles[i].unwrap_or(d[i])).collect();
    let pull = |i: usize| if handles[i].is_some() { before.get(i).copied().unwrap_or(1.0) } else { 1.0 };
    let spans = if closed { n } else { n - 1 };
    let mut out = vec![];
    for i in 0..spans {
        let j = (i + 1) % n;
        let (a, b) = (points[i], points[j]);
        let h = a.distance(b);
        for k in 0..STEPS {
            let u = k as f64 / STEPS as f64;
            let (u2, u3) = (u * u, u * u * u);
            out.push(a * (2.0 * u3 - 3.0 * u2 + 1.0) + tan[i] * (h * (u3 - 2.0 * u2 + u)) + b * (-2.0 * u3 + 3.0 * u2) + tan[j] * (pull(j) * h * (u3 - u2)));
        }
    }
    if !closed {
        out.push(points[n - 1]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_set_the_tangent() {
        let p = [DVec2::new(0., 0.), DVec2::new(10., 5.), DVec2::new(20., -5.), DVec2::new(30., 0.)];
        // Without handles, the same curve; the derivatives follow it.
        assert_eq!(sample_with(&p, false, &[None; 4], &[]), sample(&p, false));
        let s = sample(&p, false);
        let d = derivatives(&p, false);
        let k = STEPS;
        let along = (s[k + 1] - s[k - 1]).normalize();
        assert!(along.dot(d[1].normalize()) > 0.999, "{along} {}", d[1]);
        // A handle straight up at the second point: the curve leaves it upward.
        let h = [None, Some(DVec2::new(0.0, 2.0)), None, None];
        let s = sample_with(&p, false, &h, &[]);
        assert!(s[k].distance(p[1]) < 1e-9);
        assert!((s[k + 1] - s[k]).normalize().dot(DVec2::Y) > 0.95, "{}", s[k + 1] - s[k]);
        assert!(s.last().unwrap().distance(p[3]) < 1e-9);
        // Pulled three times as strongly before the point: only what comes
        // before it changes, and it still goes through it the same way.
        let w = sample_with(&p, false, &h, &[1.0, 3.0]);
        assert!(w[k..] == s[k..] && w[k - 3].distance(s[k - 3]) > 0.1);
        assert!((w[k] - w[k - 1]).normalize().dot(DVec2::Y) > 0.95, "{}", w[k] - w[k - 1]);
        // Closed too.
        let c = sample_with(&p, true, &h, &[]);
        assert_eq!(c.len(), 4 * STEPS);
    }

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
