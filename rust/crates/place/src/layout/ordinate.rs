//! Ordinate dimensions: a row of values on extension lines from one origin.

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::order;
use dimension_sheet::Result;
use dimension_sheet::drawing::item_id;
use dimension_sheet::placed::{Placed, Role};
use dimension_sheet::style::fmt_length;
use dimension_sheet::textblock::BlockAnchor;
use serde_json::json;

use super::Layout;
use super::linear::Prep;
use super::value_text::decimals;
use crate::item::{group, word};

impl Layout {
    pub(super) fn ordinate_texts(&self, prep: &Prep) -> Result<Vec<String>> {
        let rt = &self.views[&prep.view];
        let pts = if prep.pts.is_empty() { &prep.rough } else { &prep.pts };
        let places = decimals(&prep.item)?;
        Ok(pts.iter().map(|&p| fmt_length(rt.true_distance(pts[0], p, prep.d), self.style(), places, places.map(|_| true))).collect())
    }

    /// The row of values passes through `through`.
    pub(super) fn build_ordinate(&self, prep: &Prep, through: Pt) -> Result<Placed> {
        struct Row {
            p: Pt,
            foot: Pt,
            t: f64,
            label: String,
        }
        let style = self.style();
        let rt = &self.views[&prep.view];
        let d = prep.d;
        let normal = g::perp(d);
        let ahead = g::dot(g::sub(through, g::box_center(rt.bbox())), normal) > 0.0;
        let outward = g::mul(normal, if ahead { 1.0 } else { -1.0 });
        let upright_text = d[0].abs() > d[1].abs();
        // Basic ordinates are boxed like any basic dimension.
        let basic = group(&prep.item, "tolerance").is_some_and(|t| word(t, "type", "") == "basic");
        let row = |(&p, label): (&Pt, String)| {
            let foot = g::add(p, g::mul(normal, g::dot(g::sub(through, p), normal)));
            Row { p, foot, t: g::dot(foot, d), label }
        };
        let mut rows: Vec<Row> = prep.pts.iter().zip(self.ordinate_texts(prep)?).map(row).collect();
        rows.sort_by(|a, b| order(&a.t, &b.t));
        let mut at: Vec<f64> = rows.iter().map(|r| r.t).collect();
        // Values, boxed or not, keep clear of each other by more than half a letter.
        let letters = self.pen.line("0", style.text_h);
        let high = if basic { self.pen.boxed_line("0", style.text_h).height } else { letters.height };
        spread(&mut at, high + 0.28 * style.text_h + 0.85 * style.text_h);

        let mut placed = Placed::new(item_id(&prep.item), "ordinate", Some(&rt.id));
        for (r, &t) in rows.iter().zip(&at) {
            let end = g::add(r.foot, g::mul(d, t - r.t));
            let out = |from: Pt, by: f64| g::add(from, g::mul(outward, by));
            let u = if g::dist(r.foot, r.p) > 1e-9 { g::unit(g::sub(r.foot, r.p)) } else { outward };
            let start = if g::dist(r.foot, r.p) > 1e-9 { self.extension_start(&rt.id, r.p, r.foot) } else { style.ext_gap };
            let mut line = vec![g::add(r.p, g::mul(u, start))];
            if (t - r.t).abs() >= 1e-6 {
                line.extend([out(r.foot, -6.0), out(end, -2.5)]); // a jog to where its label found room
            }
            line.push(out(end, 1.0));
            placed.lines.push((line, Role::Ext));
            let block = if basic { self.pen.boxed_line(r.label.as_str(), style.text_h) } else { self.pen.line(r.label.as_str(), style.text_h) };
            let (forward, rot) = if upright_text { (outward[1] > 0.0, 90.0) } else { (outward[0] > 0.0, 0.0) };
            let anchor = if forward { BlockAnchor::Left } else { BlockAnchor::Right };
            placed.texts.push(block.place(out(end, 1.0 + style.text_gap), anchor, rot));
        }
        placed.info.insert("values".into(), json!(rows.iter().map(|r| &r.label).collect::<Vec<_>>()));
        Ok(placed)
    }
}

/// Spreads labels that would touch, keeping their order.
fn spread(at: &mut [f64], need: f64) {
    for _ in 0..60 {
        let mut moved = false;
        for i in 1..at.len() {
            let short = need - (at[i] - at[i - 1]);
            if short > 1e-6 {
                at[i - 1] -= short / 2.0;
                at[i] += short / 2.0;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
}
