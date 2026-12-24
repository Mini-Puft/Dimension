//! Where two curves cross in the view.

use crate::form::Form;
use crate::path::*;
use crate::roots::{crossings, polynomial, wave, wave2};
use crate::scene::Piece;
use crate::vec::*;

/// Curves closer than this in the view, in millimetres, run on top of one another.
pub const NEAR: f64 = 1e-6;
/// Stretches this short count as running on top of one another sooner.
const SHORT: f64 = 1e-2;
/// Slack at the ends, so that a curve that just touches another one still counts.
const END: f64 = 1e-7;

/// Calls `found` with the parameters on both pieces wherever `q` crosses `p`, and where `q` begins or ends on `p`.
pub fn meets(p: &Piece, q: &Piece, found: &mut impl FnMut(f64, f64)) {
    match (&p.look, &q.look) {
        (Look::Free, _) | (_, Look::Free) => {
            let near = NEAR + p.loose + q.loose;
            for a in &p.chords {
                for b in &q.chords {
                    chords_meet([&p.path, &q.path], [a, b], near, 0, found);
                }
            }
        }
        (Look::Straight { a, b, .. }, Look::Straight { a: c, b: d, .. }) => {
            let (d1, d2, off) = (sub2(*b, *a), sub2(*d, *c), sub2(*c, *a));
            let (l1, l2) = (norm2(d1), norm2(d2));
            let den = cross2(d1, d2);
            // Two lines lie on top of one another when both ends of the shorter one lie on the longer one.
            let on = if l1 >= l2 { [*c, *d].iter().all(|&e| cross2(d1, sub2(e, *a)).abs() < NEAR * l1) } else { [*a, *b].iter().all(|&e| cross2(d2, sub2(e, *c)).abs() < NEAR * l2) };
            if on {
                for (e, tq) in [(*c, q.t[0]), (*d, q.t[1])] {
                    let k = dot2(sub2(e, *a), d1) / (l1 * l1);
                    if k > 0.0 && k < 1.0 {
                        found(on_line(p, k), tq);
                    }
                }
            } else if den != 0.0 {
                let (k1, k2) = (cross2(off, d2) / den, cross2(off, d1) / den);
                if (k1 * l1 > -END && (k1 - 1.0) * l1 < END) && (k2 * l2 > -END && (k2 - 1.0) * l2 < END) {
                    found(on_line(p, k1), on_line(q, k2));
                }
            }
        }
        (Look::Straight { a, b, .. }, Look::Round { c, a: qa, b: qb }) => {
            let d = sub2(*b, *a);
            for tq in line_round(*a, d, *c, *qa, *qb, q.t) {
                let k = dot2(sub2(round_at(*c, *qa, *qb, tq), *a), d) / dot2(d, d);
                if (0.0..=1.0).contains(&k) {
                    found(on_line(p, k), tq);
                }
            }
        }
        (Look::Round { c, a: pa, b: pb }, Look::Straight { a, b, .. }) => {
            let d = sub2(*b, *a);
            let l = norm2(d);
            for tp in line_round(*a, d, *c, *pa, *pb, p.t) {
                let k = dot2(sub2(round_at(*c, *pa, *pb, tp), *a), d) / (l * l);
                if k * l > -END && (k - 1.0) * l < END {
                    found(tp, on_line(q, k));
                }
            }
        }
        (Look::Round { c: pc, a: pa, b: pb }, Look::Round { c: qc, a: qa, b: qb }) => {
            // Seen from where the second one is a circle of radius 1, points of the first satisfy x² + y² = 1.
            let area = cross2(*qa, *qb);
            let into = |w: V2| [cross2(w, *qb) / area, cross2(*qa, w) / area];
            let (o, x, y) = (into(sub2(*pc, *qc)), into(*pa), into(*pb));
            let f = [
                dot2(o, o) - 1.0 + (dot2(x, x) + dot2(y, y)) / 2.0,
                2.0 * dot2(o, x),
                2.0 * dot2(o, y),
                (dot2(x, x) - dot2(y, y)) / 2.0,
                dot2(x, y),
            ];
            let size = norm2(*qa).max(norm2(*qb));
            if f.iter().all(|k| k.abs() * size < 4.0 * NEAR) {
                let area = cross2(*pa, *pb);
                for tq in q.t {
                    let w = sub2(round_at(*qc, *qa, *qb, tq), *pc);
                    let t = (cross2(*pa, w) / area).atan2(cross2(w, *pb) / area);
                    if let Some(t) = within(t, p.t, 0.0) {
                        found(t, tq);
                    }
                }
                return;
            }
            for t in wave2(f) {
                let Some(tp) = within(t, p.t, 1e-9) else { continue };
                let (s, k) = tp.sin_cos();
                let at = [o[0] + x[0] * k + y[0] * s, o[1] + x[1] * k + y[1] * s];
                if let Some(tq) = within(at[1].atan2(at[0]), q.t, 1e-7) {
                    found(tp, tq);
                }
            }
        }
    }
}

fn round_at(c: V2, a: V2, b: V2, t: f64) -> V2 {
    let (s, k) = t.sin_cos();
    [c[0] + a[0] * k + b[0] * s, c[1] + a[1] * k + b[1] * s]
}

fn line_round(o: V2, d: V2, c: V2, a: V2, b: V2, range: [f64; 2]) -> Vec<f64> {
    wave(cross2(d, a), cross2(d, b), cross2(d, sub2(o, c)), range, 1e-9)
}

/// The parameter of a straight-looking piece at a share of its way.
fn on_line(p: &Piece, k: f64) -> f64 {
    let Look::Straight { a, b, wave } = &p.look else { return p.t[0] };
    match wave {
        None => p.t[0] + (p.t[1] - p.t[0]) * k,
        Some((c, reach, half)) => {
            let at = along2(*a, sub2(*b, *a), k);
            half.at(dot2(sub2(at, *c), *reach) / dot2(*reach, *reach)).clamp(p.t[0], p.t[1])
        }
    }
}

/// Follows two short stretches down until they cross once, miss each other or run on top of one another.
fn chords_meet(paths: [&Path; 2], c: [&Chord; 2], near: f64, depth: usize, found: &mut impl FnMut(f64, f64)) {
    let [a, b] = c;
    let ends = [a, b].map(|c| [flat(c.p[0]), flat(c.p[1])]);
    let slack = a.bulge + b.bulge + END;
    for k in 0..2 {
        let [r, s] = ends.map(|e| [e[0][k].min(e[1][k]), e[0][k].max(e[1][k])]);
        if r[0] > s[1] + slack || s[0] > r[1] + slack {
            return;
        }
    }
    let (da, db) = (sub2(ends[0][1], ends[0][0]), sub2(ends[1][1], ends[1][0]));
    let (la, lb) = (norm2(da), norm2(db));
    let off = |o: V2, d: V2, l: f64, p: V2| cross2(d, sub2(p, o)) / l.max(1e-300);
    let apart = |o: V2, d: V2, l: f64, e: [V2; 2], by: f64| {
        let [x, y] = e.map(|p| off(o, d, l, p));
        x.min(y) > by || x.max(y) < -by
    };
    if (la > slack && apart(ends[0][0], da, la, ends[1], slack)) || (lb > slack && apart(ends[1][0], db, lb, ends[0], slack)) {
        return;
    }
    // Steep enough against each other for a single crossing, which Newton's method finds.
    let sine = cross2(da, db).abs() / (la * lb).max(1e-300);
    if sine > 8.0 * (a.bulge / la.max(1e-300) + b.bulge / lb.max(1e-300)) && sine > 1e-6 {
        let den = cross2(da, db);
        let gap = sub2(ends[1][0], ends[0][0]);
        let mut t = [a.t[0] + (a.t[1] - a.t[0]) * cross2(gap, db) / den, b.t[0] + (b.t[1] - b.t[0]) * cross2(gap, da) / den];
        for _ in 0..12 {
            let ((p, dp), (q, dq)) = (paths[0].d1(t[0]), paths[1].d1(t[1]));
            let r = sub2(flat(q), flat(p));
            let den = cross2(flat(dp), flat(dq));
            if den == 0.0 {
                break;
            }
            let step = [cross2(r, flat(dq)) / den, cross2(r, flat(dp)) / den];
            for k in 0..2 {
                let w = c[k].t[1] - c[k].t[0];
                t[k] = (t[k] + step[k]).clamp(c[k].t[0] - 0.1 * w, c[k].t[1] + 0.1 * w);
            }
            if norm2(r) < 1e-12 {
                break;
            }
        }
        let fits = |k: usize, l: f64| {
            let w = c[k].t[1] - c[k].t[0];
            let slack = w * (END / l.max(END)).min(1.0);
            t[k] > c[k].t[0] - slack && t[k] < c[k].t[1] + slack
        };
        if fits(0, la) && fits(1, lb) {
            found(t[0], t[1]);
        }
        return;
    }
    // One goes on from where the other ends, as with curves that lie on top of one another: they meet there only.
    if a.bulge < 0.1 * la && b.bulge < 0.1 * lb {
        for (i, j) in [(0, 1), (1, 0), (0, 0), (1, 1)] {
            let (p, q) = (ends[0][i], ends[1][j]);
            if dist2(p, q) < near && dot2(sub2(ends[0][1 - i], p), sub2(ends[1][1 - j], q)) < -0.5 * la * lb {
                found(a.t[i], b.t[j]);
                return;
            }
        }
    }
    // On top of one another? Curves that run a hair apart would be halved without end: on short stretches a wider
    // margin does, as it only cuts them once too often there, and a cut that changes nothing is taken out again.
    let first = near;
    let near = if la.max(lb) < SHORT { 10.0 * near } else { near };
    let on = |i: usize, j: usize| {
        [0.0, 0.3, 0.7, 1.0].iter().all(|k| {
            let t = c[i].t[0] + (c[i].t[1] - c[i].t[0]) * k;
            away(paths[j], c[j], flat(paths[i].at(t))) < near
        })
    };
    if (la <= lb && on(0, 1)) || (lb <= la && on(1, 0)) || depth > 18 || la.max(lb) < near {
        let middle = |c: &Chord| (c.t[0] + c.t[1]) / 2.0;
        for (e, tq) in [(ends[1][0], b.t[0]), (ends[1][1], b.t[1])] {
            let k = dot2(sub2(e, ends[0][0]), da) / (la * la).max(1e-300);
            if k > 0.0 && k < 1.0 {
                found(a.t[0] + (a.t[1] - a.t[0]) * k, tq);
            }
        }
        found(a.t[0], middle(b));
        found(a.t[1], middle(b));
        return;
    }
    let split = |path: &Path, c: &Chord| {
        let m = (c.t[0] + c.t[1]) / 2.0;
        let p = path.at(m);
        [chord(path, (c.t[0], c.p[0]), (m, p)), chord(path, (m, p), (c.t[1], c.p[1]))]
    };
    if (a.bulge >= b.bulge && a.bulge > 0.0) || (b.bulge == 0.0 && la >= lb) {
        for half in split(paths[0], a) {
            chords_meet(paths, [&half, b], first, depth + 1, found);
        }
    } else {
        for half in split(paths[1], b) {
            chords_meet(paths, [a, &half], first, depth + 1, found);
        }
    }
}

/// How far a point lies from a short stretch of a curve in the view.
fn away(path: &Path, c: &Chord, p: V2) -> f64 {
    let d = sub2(flat(c.p[1]), flat(c.p[0]));
    let mut t = c.t[0] + (c.t[1] - c.t[0]) * (dot2(sub2(p, flat(c.p[0])), d) / dot2(d, d).max(1e-300)).clamp(0.0, 1.0);
    for _ in 0..4 {
        let (q, s) = path.d1(t);
        let s = flat(s);
        t = (t + dot2(sub2(p, flat(q)), s) / dot2(s, s).max(1e-300)).clamp(c.t[0], c.t[1]);
    }
    dist2(flat(path.at(t)), p)
}

/// Where a piece goes through a surface.
pub fn pierces(p: &Piece, form: &Form, found: &mut impl FnMut(f64)) {
    // Every plane and quadric is the zero of a function of degree two.
    let level = |x: V3| match *form {
        Form::Plane { o, n } => dot(sub(x, o), n),
        Form::Cylinder { o, z, r } => {
            let w = sub(x, o);
            dot(w, w) - dot(w, z).powi(2) - r * r
        }
        Form::Sphere { o, r } => {
            let w = sub(x, o);
            dot(w, w) - r * r
        }
        Form::Cone { apex, z, angle } => {
            let w = sub(x, apex);
            dot(w, w) * angle.cos().powi(2) - dot(w, z).powi(2)
        }
        Form::Torus { o, z, major, minor, .. } => {
            let w = sub(x, o);
            let h = dot(w, z);
            ((dot(w, w) - h * h).max(0.0).sqrt() - major).hypot(h) - minor
        }
        Form::Free => 1.0,
    };
    let exact = form.single();
    match &p.path {
        Path::Line { o, d } if exact => {
            let [t0, t1] = p.t;
            let at = |k: f64| level(along(*o, *d, t0 + (t1 - t0) * k));
            let (a, m, b) = (at(0.0), at(0.5), at(1.0));
            polynomial(&[a, 4.0 * m - 3.0 * a - b, 2.0 * (a + b) - 4.0 * m], 0.0, 1.0).into_iter().for_each(|k| found(t0 + (t1 - t0) * k));
        }
        Path::Round { c, a, b } if exact => {
            let (o, pa, ma, pb, mb) = (level(*c), level(add(*c, *a)), level(sub(*c, *a)), level(add(*c, *b)), level(sub(*c, *b)));
            let (aa, bb) = ((pa + ma) / 2.0 - o, (pb + mb) / 2.0 - o);
            let ab = (level(add(add(*c, *a), *b)) - pa - pb + o) / 2.0;
            for t in wave2([o + (aa + bb) / 2.0, (pa - ma) / 2.0, (pb - mb) / 2.0, (aa - bb) / 2.0, ab]) {
                if let Some(t) = within(t, p.t, 0.0) {
                    found(t);
                }
            }
        }
        _ => {
            let stops: Vec<f64> = p.path.stops(p.t).windows(2).flat_map(|w| (0..6).map(|k| w[0] + (w[1] - w[0]) * k as f64 / 6.0).collect::<Vec<_>>()).chain([p.t[1]]).collect();
            crossings(&stops, |t| level(p.path.at(t))).into_iter().for_each(found);
        }
    }
}
