//! The wording of hole callouts.

use std::sync::LazyLock;

use dimension_geom::body::FaceKind;
use dimension_geom::features::{Hole, HoleStep, Pattern};
use dimension_geom::num::{order, round_nd, round0};
use dimension_sheet::style::{DecimalMarker, Standard, Style, ToleranceText, Units, fmt_angle, fmt_length, tolerance_fragments};
use dimension_sheet::textblock::{Fragment, Line};
use dimension_sheet::value::{int, text, truthy};
use dimension_sheet::{Map, Result};
use regex::{Captures, Regex};

use crate::item::{group, list, number, on, said};
use crate::pen::{Pen, text_line};

/// How often the item says its feature occurs; None when it does not say.
pub(crate) fn count_of(item: &Map) -> Result<Option<i64>> {
    Ok(dimension_sheet::value::filled(item, "count").map(int).transpose()?)
}

/// How often a feature occurs, as this standard letters it: `4X ` for ASME, `4x ` for ISO.
pub(crate) fn counted(count: i64, style: &Style) -> String {
    if style.standard == Standard::Iso { format!("{count}x ") } else { format!("{count}X ") }
}

/// Words typed by hand with their counts and threads lettered like those the program writes.
pub(crate) fn house_words(text: &str, style: &Style) -> String {
    static COUNT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^(\d+)\s?[xX×]\s?([⌀RM□S]|\d+(?:[.,]\d+)? ?[xX×] ?\d+°)").expect("fixed pattern"));
    let sign = if style.standard == Standard::Iso { "x" } else { "X" };
    thread_name(&COUNT.replace_all(text, format!("${{1}}{sign} ${{2}}").as_str()), style)
}

/// The lines that call out a hole: size, depth, enlargements, countersink, and where the holes of a pattern sit.
pub fn hole_callout_lines(hole: &Hole, item: &Map, pen: &Pen, pattern: Option<&Pattern>) -> Result<Vec<Line>> {
    let style = &pen.style;
    let count = count_of(item)?;
    let lead = count.filter(|&n| n > 1).map(|n| counted(n, style)).unwrap_or_default();
    let thread = said(item, "thread");
    let thread_depth = number(item, "thread_depth")?;
    let shows_drill = on(item, "show_drill");
    let mut first = match &thread {
        Some(thread) => vec![Fragment::text(format!("{lead}{}", thread_name(thread, style)))],
        None => tolerance_fragments(hole.diameter, style, group(item, "tolerance"), ToleranceText { prefix: &format!("{lead}⌀"), ..Default::default() }, &pen.fits)?,
    };
    if let Some(said) = said(item, "depth_text") {
        first.push(Fragment::text(format!(" {said}")));
    } else if hole.through {
        // Threaded part way through a through hole, or not.
        let part_way = thread_depth.filter(|&d| thread.is_some() && d < hole.length - 1e-6);
        first.push(Fragment::text(part_way.map_or(" THRU".into(), |d| format!(" ↧ {}", depth_text(d, style)))));
    } else if let Some(depth) = hole.depth {
        let depth = thread_depth.filter(|_| thread.is_some()).unwrap_or(depth);
        first.push(Fragment::text(format!(" ↧ {}", depth_text(depth, style))));
    }
    if thread.is_some() && group(item, "tolerance").is_some_and(|t| t.get("type").is_some_and(|k| k == "reference")) {
        first.insert(0, Fragment::text("("));
        first.push(Fragment::text(")"));
    }
    let mut lines = Vec::new();
    // A tapped port whose tap drill is the wider mouth of a narrower drilling (a gallery behind a threaded port): the
    // model shows the tap drill as an enlargement. It is lettered as the tap drill, and the narrower hole as the drilling
    // that carries on, not as "tap drill" and "counterbore" the wrong way round.
    let tap = thread.as_deref().and_then(tap_drill_mm).filter(|&t| t != 0.0);
    let port = hole.cbore.as_ref().filter(|c| tap.is_some_and(|tap| (c.diameter - tap).abs() <= 0.06 * tap + 0.1 && hole.diameter < tap - 0.3));
    if let Some(mouth) = port {
        let deep = depth_text(mouth.depth, style);
        if shows_drill {
            lines.push(text_line(format!("⌀{} TAP DRILL ↧ {deep}", size_text(mouth.diameter, style))));
        }
        let on_to = if hole.through { "THRU".into() } else { format!("↧ {}", depth_text(hole.depth.unwrap_or(hole.length), style)) };
        lines.push(text_line(format!("⌀{} {on_to}", size_text(hole.diameter, style))));
        if thread_depth.is_none() && first.len() > 1 {
            first.pop();
            first.push(Fragment::text(format!(" ↧ {deep}")));
        }
    } else if thread.is_some() && shows_drill {
        let deep = hole.depth.filter(|_| !hole.through).map(|d| format!(" ↧ {}", depth_text(d, style))).unwrap_or_default();
        lines.push(text_line(format!("⌀{} TAP DRILL{deep}", size_text(hole.diameter, style))));
    }
    lines.insert(0, Line::Text(first));
    enlargements(hole, item, style, port.is_some(), &mut lines);
    if on(item, "far_side") {
        lines.push(text_line("FAR SIDE"));
    }
    let extras: Vec<String> = list(item, "lines").iter().map(text).collect();
    let told = extras.iter().any(|e| e.to_uppercase().contains("BC") || e.to_uppercase().contains("PCD"));
    let wanted = !told && item.get("bolt_circle").is_none_or(truthy);
    let whole = pattern.filter(|p| wanted && count.is_some_and(|n| n != 0 && n == p.count as i64));
    if let Some((pattern, circle_mm)) = whole.and_then(|p| Some((p, p.bolt_circle.filter(|&d| d != 0.0)?))) {
        // The whole pattern is called out: say where the holes sit. Measured from the model: a circle that is not a round
        // figure (70.7107 through four holes in a square) is lettered to the usual places.
        let inch = style.units == Units::Inch;
        let circle = if inch { circle_mm / 25.4 } else { circle_mm };
        let places = ((circle - round_nd(circle, 3)).abs() >= 1e-9).then_some(if inch { 3 } else { 2 });
        lines.push(text_line(format!("{}ON ⌀{} BC", if pattern.equally_spaced { "EQ SP " } else { "" }, fmt_length(circle_mm, style, places, None))));
    }
    lines.extend(extras.into_iter().map(text_line));
    Ok(lines)
}

/// Counterbores, spotfaces, counterdrills, the countersink, and larger bores behind the mouth.
fn enlargements(hole: &Hole, item: &Map, style: &Style, port: bool, lines: &mut Vec<Line>) {
    let main = hole.diameter;
    let cylinders = || hole.steps.iter().filter(|s| s.kind == FaceKind::Cylinder);
    let first_main = cylinders().find(|s| (s.d0 - main).abs() < 1e-6);
    let mouth_end = first_main.map_or(1e9, |s| s.from) + 1e-6;
    let mut wide: Vec<&HoleStep> = cylinders().filter(|s| s.d0 > main + 1e-6 && s.to <= mouth_end).collect();
    let drilled = |s: &HoleStep| hole.steps.iter().any(|next| next.kind == FaceKind::Cone && (next.from - s.to).abs() < 1e-6 && next.d1 < next.d0);
    if wide.len() > 1 || wide.iter().any(|s| drilled(s)) {
        // Several enlargements: each on its own line, smallest first, depths from the surface.
        wide.sort_by(|a, b| order(&a.d0, &b.d0));
        for s in wide {
            let mark = if drilled(s) { "" } else { "⌴" }; // a counterdrill has a conical bottom and no symbol
            lines.push(text_line(format!("{mark}⌀{} ↧ {}", size_text(s.d0, style), depth_text(s.to, style))));
        }
    } else if let Some(cbore) = hole.cbore.as_ref().filter(|_| !port) {
        // A shallow cut recognised as a spotface is lettered as one unless the callout says otherwise.
        let size = size_text(cbore.diameter, style);
        let spotface = item.get("spotface").map_or(cbore.spotface, truthy);
        lines.push(text_line(if spotface { format!("⌴SF ⌀{size}") } else { format!("⌴ ⌀{size} ↧ {}", depth_text(cbore.depth, style)) }));
    }
    if let Some(csk) = &hole.csk {
        // Measured from the model, so rounded to the drawing's usual places: 8.998 at 89.97 degrees reads 9 X 90.
        let (digits, places) = if style.units == Units::Mm { (2, 2) } else { (4, 3) };
        lines.push(text_line(format!("⌵ ⌀{} X {}", fmt_length(round_nd(csk.diameter, digits), style, Some(places), None), fmt_angle(round_nd(csk.angle, 1), style, None))));
    }
    // A larger bore behind the mouth (the hole opens into a wider one): say so, with where it starts and ends.
    if let Some(first_main) = first_main {
        for s in cylinders().filter(|s| s.d0 > main + 1e-6 && s.from >= first_main.to - 1e-6) {
            let mm = |v| fmt_length(v, style, None, None);
            lines.push(text_line(format!("⌀{} FROM {} TO {} DEEP", mm(s.d0), mm(s.from), mm(s.to))));
        }
    }
}

/// A measured hole or drill size. On an inch drawing a size that is a 64th of an inch (a fractional drill: 33/64 =
/// .515625) keeps four places, .5156, as the sizes that are exact to four places do; it is not rounded to the three
/// places of an odd measurement (.516 is no drill).
fn size_text(diameter_mm: f64, style: &Style) -> String {
    let value = round_nd(diameter_mm, if style.units == Units::Mm { 3 } else { 5 });
    let mut places = None;
    if style.units == Units::Inch && style.fraction == 0 && style.decimals.is_none() {
        let inches = diameter_mm / 25.4;
        // (a model made in mm carries such a size rounded: 13.0962 mm for .5156, which is 33/64 to four places)
        let sixty_fourth = (inches - round0(inches * 64.0) / 64.0).abs() < 5e-5;
        let four_place = (inches - round_nd(inches, 4)).abs() < 4e-6;
        if (sixty_fourth || four_place) && (round_nd(inches, 3) - inches).abs() > 2e-5 {
            places = Some(4);
        }
    }
    fmt_length(value, style, places, None)
}

/// A measured depth: rounded, and on an inch drawing to three places like the sizes beside it (.250, not .25).
fn depth_text(depth_mm: f64, style: &Style) -> String {
    let value = round_nd(depth_mm, if style.units == Units::Mm { 3 } else { 5 });
    if style.units == Units::Inch && style.fraction == 0 { fmt_length(value, style, Some(3), Some(true)) } else { fmt_length(value, style, None, None) }
}

/// Pitch of the coarse metric threads by diameter.
const COARSE: [(f64, f64); 16] =
    [(1.6, 0.35), (2.0, 0.4), (2.5, 0.45), (3.0, 0.5), (4.0, 0.7), (5.0, 0.8), (6.0, 1.0), (8.0, 1.25), (10.0, 1.5), (12.0, 1.75), (14.0, 2.0), (16.0, 2.0), (20.0, 2.5), (24.0, 3.0), (30.0, 3.5), (36.0, 4.0)];

/// A thread as this standard letters it. ASME puts a capital X between size and pitch, like everywhere else (M6 X 1).
pub(crate) fn thread_name(thread: &str, style: &Style) -> String {
    static PITCH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^((?:\d+[xX] )?M\s*\d+(?:[.,]\d+)?)\s*[xX×]\s*(\d)").expect("fixed pattern"));
    static SIZE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bM\s?\d+(?:[.,]\d+)?(?:\s*[xX×]\s*\d+(?:[.,]\d+)?)?").expect("fixed pattern"));
    // The decimals of a metric thread are written like all others on the drawing.
    let marker = if style.decimal_marker == DecimalMarker::Comma { "," } else { "." };
    let thread = SIZE.replace_all(thread, |m: &Captures| m[0].replace([',', '.'], marker));
    if style.standard == Standard::Iso { thread.into_owned() } else { PITCH.replace(thread.trim(), "$1 X $2").into_owned() }
}

fn tap_drill_mm(thread: &str) -> Option<f64> {
    thread_size(thread).map(|(_, tap)| tap)
}

/// Major diameter and tap drill for a thread designation, metric (M8x1.25, M6) or unified (3/4-16 UNF, #10-24, 1/4-20 UNC).
pub(crate) fn thread_size(thread: &str) -> Option<(f64, f64)> {
    static METRIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^M\s*(\d+(?:[.,]\d+)?)(?:\s*[xX×]\s*(\d+(?:[.,]\d+)?))?").expect("fixed pattern"));
    static UNIFIED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(#\d+|\d+\s+\d+/\d+|\d+/\d+|\d+(?:\.\d+)?)\s*-\s*(\d+)").expect("fixed pattern"));
    let thread = thread.trim();
    if let Some(m) = METRIC.captures(thread) {
        let part = |n: usize| m.get(n).and_then(|p| p.as_str().replace(',', ".").parse::<f64>().ok());
        let major = part(1)?;
        let pitch = part(2).or_else(|| COARSE.iter().find(|(d, _)| *d == major).map(|(_, pitch)| *pitch))?;
        return (pitch != 0.0).then_some((major, major - pitch));
    }
    let m = UNIFIED.captures(thread)?;
    let (size, per_inch) = (&m[1], m[2].parse::<f64>().ok().filter(|&n| n != 0.0)?);
    let ratio = |text: &str| -> Option<f64> {
        let (over, under) = text.split_once('/')?;
        Some(over.parse::<f64>().ok()? / under.parse::<f64>().ok()?)
    };
    let major = if let Some(number) = size.strip_prefix('#') {
        0.060 + 0.013 * number.parse::<f64>().ok()?
    } else if let Some((whole, part)) = size.split_once(char::is_whitespace) {
        whole.parse::<f64>().ok()? + ratio(part.trim())?
    } else if size.contains('/') {
        ratio(size)?
    } else {
        size.parse().ok()?
    };
    Some((major * 25.4, (major - 1.0 / per_inch) * 25.4))
}
