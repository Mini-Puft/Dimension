//! The outline of a polyline drawn with a pen: round joins, round or flat ends, dashes.

use std::f64::consts::PI;

use crate::scene::Pt;

/// How far an arc's chords may stray from it, in pixels.
const FLATNESS: f64 = 0.02;

/// The closed outlines a pen of this width leaves along the points, to be filled by the non-zero rule.
pub fn outline(pts: &[Pt], width: f64, round_ends: bool) -> Vec<Vec<Pt>> {
    let mut line: Vec<Pt> = Vec::with_capacity(pts.len());
    for &p in pts {
        if line.last() != Some(&p) {
            line.push(p);
        }
    }
    let radius = width / 2.0;
    match line[..] {
        [] => Vec::new(),
        // A line of no length shows as a dot with round ends, and not at all with flat ones.
        [p] if round_ends => vec![arc(p, radius, 0.0, 2.0 * PI).collect()],
        [_] => Vec::new(),
        _ => {
            let mut out = Vec::with_capacity(line.len() * 2 + 32);
            side(&line, radius, round_ends, &mut out);
            line.reverse();
            side(&line, radius, round_ends, &mut out);
            vec![out]
        }
    }
}

/// Goes along one side of the line, then around its far end.
fn side(line: &[Pt], radius: f64, round_end: bool, out: &mut Vec<Pt>) {
    let mut last = None;
    for pair in line.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let angle = (b[1] - a[1]).atan2(b[0] - a[0]);
        let (s, c) = angle.sin_cos();
        let off = [s * radius, -c * radius];
        if let Some(before) = last {
            let turn = wrap(angle - before);
            if turn > 0.0 {
                out.extend(arc(a, radius, before - PI / 2.0, turn));
            } else {
                // The inside of a bend: through the corner itself, so that short pieces leave no holes.
                out.push(a);
            }
        }
        out.push([a[0] + off[0], a[1] + off[1]]);
        out.push([b[0] + off[0], b[1] + off[1]]);
        last = Some(angle);
    }
    if let (true, Some(angle), Some(&end)) = (round_end, last, line.last()) {
        out.extend(arc(end, radius, angle - PI / 2.0, PI));
    }
}

/// An angle between -180 and 180 degrees.
fn wrap(angle: f64) -> f64 {
    let turn = angle.rem_euclid(2.0 * PI);
    if turn > PI { turn - 2.0 * PI } else { turn }
}

fn arc(center: Pt, radius: f64, from: f64, sweep: f64) -> impl Iterator<Item = Pt> {
    let step = 2.0 * (1.0 - FLATNESS / radius.max(2.0 * FLATNESS)).acos();
    let count = (sweep.abs() / step).ceil().max(1.0) as usize;
    (0..=count).map(move |n| {
        let (s, c) = (from + sweep * n as f64 / count as f64).sin_cos();
        [center[0] + c * radius, center[1] + s * radius]
    })
}

/// Cuts a polyline into the drawn parts of a dash pattern (line, gap, line, gap, ...), which runs on around corners.
pub fn dashes(pts: &[Pt], pattern: &[f64]) -> Vec<Vec<Pt>> {
    let mut out = Vec::new();
    if pattern.iter().sum::<f64>() <= 0.0 {
        return vec![pts.to_vec()];
    }
    let mut lengths = pattern.iter().copied().cycle();
    let (mut left, mut drawn) = (lengths.next().unwrap_or(f64::MAX), true);
    let mut piece: Vec<Pt> = pts.first().copied().into_iter().collect();
    for pair in pts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        let mut at = 0.0;
        while length - at > left {
            at += left;
            let t = at / length;
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            if drawn {
                piece.push(p);
                out.push(std::mem::take(&mut piece));
            } else {
                piece = vec![p];
            }
            drawn = !drawn;
            left = lengths.next().unwrap_or(f64::MAX);
        }
        left -= length - at;
        if drawn {
            piece.push(b);
        }
    }
    if drawn && piece.len() > 1 {
        out.push(piece);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(contours: &[Vec<Pt>]) -> f64 {
        contours.iter().map(|c| c.iter().zip(c.iter().cycle().skip(1)).map(|(p, q)| p[0] * q[1] - q[0] * p[1]).sum::<f64>() / 2.0).sum()
    }

    #[test]
    fn a_straight_line_covers_length_times_width() {
        assert!((area(&outline(&[[0.0, 0.0], [10.0, 0.0]], 2.0, false)) - 20.0).abs() < 1e-9);
        let round = area(&outline(&[[0.0, 0.0], [10.0, 0.0]], 2.0, true));
        assert!((round - 20.0 - PI).abs() < 0.1, "{round}");
    }

    #[test]
    fn dashes_run_on_around_a_corner() {
        let cut = dashes(&[[0.0, 0.0], [4.0, 0.0], [4.0, 10.0]], &[3.0, 1.5]);
        assert_eq!(cut[0], [[0.0, 0.0], [3.0, 0.0]]);
        assert_eq!(cut[1], [[4.0, 0.5], [4.0, 3.5]]);
        assert_eq!(cut.len(), 4);
    }
}
