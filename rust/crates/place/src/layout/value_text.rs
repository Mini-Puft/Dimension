//! The lettering of a dimension: value, tolerance, second unit, and the frames that hang under it.

use dimension_geom::num::round_nd;
use dimension_sheet::drawing::item_id;
use dimension_sheet::style::{Standard, Style, ToleranceText, Units, fmt_angle, fmt_length, tolerance_fragments};
use dimension_sheet::textblock::{Align, BlockStyle, Fragment, Line, TextBlock, plain_lines};
use dimension_sheet::value::{Fault, filled, float, int, text};
use dimension_sheet::{Map, Result};
use serde_json::json;

use super::{Attempt, Layout};
use crate::callout::{count_of, counted};
use crate::gdt::gdt_frame_lines;
use crate::item::{given, group, kind, list, on, said, word};
use crate::pen::{Pen, text_line};

/// The lines of a dimension text, not yet set.
pub(super) struct ValueText {
    pub lines: Vec<Line>,
    pub h: f64,
    pub boxed: bool,
}

impl ValueText {
    pub fn set(&self, pen: &Pen, align: Align) -> TextBlock {
        pen.block(&self.lines, self.h, BlockStyle { align, boxed: self.boxed, ..Default::default() })
    }
}

/// What is dimensioned.
#[derive(Clone, Copy)]
pub(super) enum Measured {
    Length(f64),
    Angle(f64),
}

/// Decimal places asked for by the item.
pub(super) fn decimals(item: &Map) -> Result<Option<u32>> {
    Ok(given(item, "decimals").map(int).transpose()?.map(|n| n.max(0) as u32))
}

fn entry(tol: &Map, key: &str) -> Result<f64> {
    Ok(float(tol.get(key).ok_or_else(|| Fault::Missing(key.into()))?)?)
}

impl Layout {
    /// `prefix` is the symbol before the value, such as the diameter sign.
    pub(super) fn dim_block(&self, item: &Map, measured: Measured, prefix: &str) -> Attempt<ValueText> {
        let style = self.style();
        let h = self.pen().height(item)?;
        let own_prefix = said(item, "prefix").unwrap_or_default();
        let count = count_of(item)?.filter(|&n| n > 1).map(|n| counted(n, style)).unwrap_or_default();
        let lead = format!("{count}{own_prefix}{prefix}");
        let suffix = said(item, "suffix").unwrap_or_default();
        let tol = group(item, "tolerance").filter(|t| !t.is_empty());
        let places = decimals(item)?;
        let spaces = filled(item, "spaces").map(int).transpose()?;
        let mut lines = match (measured, spaces) {
            (Measured::Length(mm), Some(n)) if !on(item, "text") => {
                // Equal spaces: count, pitch and the total, "5X 18 (=90)" (ISO: "5 x 18 (= 90)").
                let pitch = fmt_length(mm / n as f64, style, places, None);
                let total = fmt_length(mm, style, places, None);
                let body = if style.standard == Standard::Iso { format!("{n} x {pitch} (= {total})") } else { format!("{n}X {pitch} (={total})") };
                vec![text_line(format!("{own_prefix}{body}{suffix}"))]
            }
            // A full radius is indicated, not dimensioned: the lead already ends in R.
            // The width of the slots it closes may stand over it: "6X .125 WIDE".
            (Measured::Length(mm), _) if on(item, "full_radius") && filled(item, "slots").is_some() => {
                let slots = filled(item, "slots").map(int).transpose()?.unwrap_or(1);
                let many = if slots > 1 { counted(slots, style) } else { String::new() };
                vec![text_line(format!("{many}{} WIDE", fmt_length(2.0 * mm, style, places, None))), text_line(lead + &suffix)]
            }
            _ if on(item, "full_radius") => vec![text_line(lead + &suffix)],
            _ if on(item, "text") => {
                let mm = if let Measured::Length(mm) = measured { mm } else { 0.0 };
                plain_lines(&word(item, "text", "").replace("<>", &fmt_length(mm, style, places, None)))
            }
            (Measured::Angle(degrees), _) => vec![Line::Text(angle_fragments(degrees, tol, &lead, &suffix, places, style)?)],
            (Measured::Length(mm), _) => {
                let refused = item.get("dual").is_some_and(|d| d == false);
                let dual = (style.dual || on(item, "dual")) && !refused;
                // For information in both units: one pair of parentheses round the two.
                let both = dual && tol.is_some_and(|t| word(t, "type", "") == "reference");
                let (tol, lead) = if both { (None, format!("({lead}")) } else { (tol, lead) };
                let mut line = tolerance_fragments(mm, style, tol, ToleranceText { prefix: &lead, suffix: &suffix, decimals: places }, &self.pen().fits)?;
                if dual {
                    let mut other = self.other_unit(mm, tol)?;
                    let limits = tol.is_some_and(|t| word(t, "type", "") == "limits");
                    if let (true, Some(Fragment::Stack { upper, lower, .. }), [Fragment::Stack { upper: high, lower: low, .. }]) = (limits, line.last_mut(), &mut other[..]) {
                        // Two sizes one over the other, each with its own brackets.
                        upper.push_str(&format!(" [{high}]"));
                        lower.push_str(&format!(" [{low}]"));
                    } else {
                        line.push(Fragment::text(" ["));
                        line.append(&mut other);
                        line.push(Fragment::text(if both { "])" } else { "]" }));
                    }
                }
                vec![Line::Text(line)]
            }
        };
        lines.extend(list(item, "lines").iter().map(|extra| text_line(text(extra))));
        lines.extend(self.frames_on(item_id(item)));
        // A frame below a basic dimension: keep it simple, box omitted.
        let boxed = lines.len() == 1 && tol.is_some_and(|t| word(t, "type", "") == "basic");
        Ok(ValueText { lines, h, boxed })
    }

    /// The feature control frames that hang under an item.
    pub(super) fn frames_on(&self, id: &str) -> Vec<Line> {
        let hangs = |other: &&Map| kind(other) == "gdt" && other.get("on").and_then(|v| v.as_str()) == Some(id);
        self.sheet.items.iter().filter(hangs).flat_map(gdt_frame_lines).collect()
    }

    /// The same dimension in the other unit, tolerance and all.
    fn other_unit(&self, mm: f64, tol: Option<&Map>) -> Result<Vec<Fragment>> {
        let style = self.style();
        let (units, k) = if style.units == Units::Inch { (Units::Mm, 25.4) } else { (Units::Inch, 1.0 / 25.4) };
        let other = Style { decimal_marker: style.decimal_marker, ..Style::preset(style.standard, units) };
        let places = style.dual_decimals.unwrap_or(if units == Units::Mm { 2 } else { 3 });
        let converted = match tol.map(|t| (t, word(t, "type", ""))) {
            Some((t, kind)) => {
                let entry = |key: &str| entry(t, key).map(|v| round_nd(v * k, places as i32));
                match kind.as_str() {
                    "symmetric" => json!({"type": kind, "value": entry("value")?}),
                    "deviation" => json!({"type": kind, "upper": entry("upper")?, "lower": entry("lower")?}),
                    "limits" => json!({"type": kind, "high": entry("high")?, "low": entry("low")?}),
                    _ => json!(null),
                }
            }
            None => json!(null),
        };
        tolerance_fragments(mm, &other, converted.as_object(), ToleranceText { decimals: Some(places), ..Default::default() }, &self.pen().fits)
    }
}

fn angle_fragments(degrees: f64, tol: Option<&Map>, lead: &str, suffix: &str, places: Option<u32>, style: &Style) -> Result<Vec<Fragment>> {
    let body = fmt_angle(degrees, style, places);
    let plain = |v: f64| fmt_angle(v, style, None);
    let whole = |body: String| Ok(vec![Fragment::text(format!("{lead}{body}{suffix}"))]);
    let Some(tol) = tol else { return whole(body) };
    match word(tol, "type", "").as_str() {
        "symmetric" => whole(format!("{body} ±{}", plain(entry(tol, "value")?))),
        "reference" => whole(format!("({body})")),
        kind @ ("min" | "max") => whole(format!("{body} {}", kind.to_uppercase())),
        "deviation" => {
            let signed = |key: &str| -> Result<String> {
                let v = tol.get(key).map_or(Ok(0.0), float)?;
                let sign = if v > 0.0 { "+" } else if v < 0.0 { "-" } else { "" };
                Ok(format!("{sign}{}", plain(v.abs())))
            };
            let stack = Fragment::Stack { upper: signed("upper")?, lower: signed("lower")?, scale: style.tolerance_scale };
            Ok(vec![Fragment::text(format!("{lead}{body} ")), stack, Fragment::text(suffix)])
        }
        "limits" => {
            let stack = Fragment::Stack { upper: plain(entry(tol, "high")?), lower: plain(entry(tol, "low")?), scale: 1.0 };
            Ok(vec![Fragment::text(lead), stack, Fragment::text(suffix)])
        }
        _ => whole(body),
    }
}
