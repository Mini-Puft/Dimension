//! Linear dimensions as DIMENSION entities.
//!
//! Such an entity names the measured points and a block that shows it; programs that do not draw dimensions
//! themselves show the block. The block is laid out as ezdxf does it, which writes the Python version's files.

use super::tags::{Handles, Tags};
use super::{BY_LAYER, DIMENSION, MODEL_SPACE, coded, plain};
use crate::numbers::repr;
use crate::scene::{DimensionStyle, Frag, LinearDimension, Pt};

/// The oblique stroke at the ends of the dimension line, a block of the template, and its handle.
const TICK: (&str, &str) = ("_ARCHTICK", "74");

/// The dimension blocks: their entries in the block table and their contents.
#[derive(Default)]
pub struct Blocks {
    pub records: Tags,
    pub contents: Tags,
    count: usize,
}

/// A DXF dimension entity can only show the plain form. Anything it would lose or move is written as drawn instead:
/// the box of a basic dimension, a not-to-scale underline, an origin circle, or text the layout moved off the middle
/// of the dimension line.
pub fn shows_as_drawn(dim: &LinearDimension, style: &DimensionStyle) -> bool {
    !(dim.boxed || dim.arrows != 2 || dim.thick)
        && !(style.text_above() && (dim.text_inside == Some(false) || dim.text_shift))
        && dim.frags.iter().all(|frag| match frag {
            Frag::Text { text } => plain(text),
            Frag::Stacked { upper, lower, .. } => plain(upper) && plain(lower),
        })
}

/// The DIMENSION entry of the dimension style table.
pub fn style_entry(out: &mut Tags, handle: &str, text_style: &str, style: &DimensionStyle) {
    let above = i32::from(style.text_above());
    out.table_entry("DIMSTYLE", handle, "4", "AcDbDimStyleTableRecord", DIMENSION).int(70, 0);
    // Overall scale, arrow length, offset and overshoot of extension lines, text height, scale of lengths, text gap.
    out.real(40, 1.0).real(41, style.arrow_len).real(42, style.ext_gap).real(43, 3.75).real(44, style.ext_over);
    out.real(45, 0.0).real(46, 0.0).real(47, 0.0).real(48, 0.0).real(49, 2.5);
    out.real(140, style.text_h).real(141, 2.5).real(142, 0.0).real(143, 0.03937007874).real(144, 1.0);
    out.real(145, 0.0).real(146, 0.5).real(147, style.text_gap).real(148, 0.0);
    // Text upright (73, 74) or along the line, in the line or above it (77).
    out.int(69, 0).int(70, 0).int(71, 0).int(72, 0).int(73, 1 - above).int(74, 1 - above).int(75, 0).int(76, 0).int(77, above).int(78, 12).int(79, 3);
    out.int(170, 0).int(171, 3).int(172, 1).int(173, 0).int(174, 0).int(175, 0);
    out.int(176, BY_LAYER).int(177, BY_LAYER).int(178, BY_LAYER).int(179, 2);
    for (code, value) in [(271, 2), (272, 2), (273, 2), (274, 3), (275, 0), (276, 0), (277, 2), (278, 46), (279, 2), (280, 0), (281, 0), (282, 0), (283, 0), (284, 8), (285, 0), (286, 0), (288, 1), (289, 3), (290, 0)] {
        out.int(code, value);
    }
    out.text(340, text_style).text(342, TICK.1).int(371, -2).int(372, -2);
}

/// Model millimetres per sheet millimetre, so the DIMENSION entity measures the true size.
fn factor(dim: &LinearDimension) -> f64 {
    let (s, c) = dim.angle.to_radians().sin_cos();
    let run = ((dim.p2[0] - dim.p1[0]) * c + (dim.p2[1] - dim.p1[1]) * s).abs();
    // A size of zero counts as not known.
    if run > 1e-9 { dim.value.filter(|&v| v != 0.0).unwrap_or(run) / run } else { 1.0 }
}

fn text_of(dim: &LinearDimension) -> String {
    let parts = dim.frags.iter().map(|frag| match frag {
        Frag::Text { text } => coded(text),
        Frag::Stacked { upper, lower, scale } => format!("\\H{scale:.2}x;\\S{}^{};\\H{:.4}x;", coded(upper), coded(lower), 1.0 / scale),
    });
    parts.collect()
}

/// The text as shown: the entity's own text, in which `<>` or nothing at all stands for the measured size.
fn shown(text: &str, measured: f64) -> String {
    let size = || {
        let fixed = format!("{measured:.2}");
        let short = fixed.trim_end_matches('0').trim_end_matches('.');
        if short == "-0" { "0".to_owned() } else { short.strip_prefix("0.").map_or(short.to_owned(), |rest| format!(".{rest}")) }
    };
    match text {
        "" => size(),
        " " => String::new(),
        _ if text.contains("<>") => text.replacen("<>", &size(), 1),
        _ => text.to_owned(),
    }
}

fn add(a: Pt, b: Pt, times: f64) -> Pt {
    [a[0] + b[0] * times, a[1] + b[1] * times]
}

fn length(a: Pt, b: Pt) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Where the line through `p` at this direction meets the line through `q` at right angles to it.
fn foot(p: Pt, along: Pt, q: Pt) -> Pt {
    // Upright and level lines keep their coordinate exactly.
    if along[1].abs() <= 1e-12 {
        [q[0], p[1]]
    } else if along[0].abs() <= 1e-12 {
        [p[0], q[1]]
    } else {
        add(p, along, (q[0] - p[0]) * along[0] + (q[1] - p[1]) * along[1])
    }
}

/// Writes the entity and the block that shows it.
pub fn write(dim: &LinearDimension, style: &DimensionStyle, handles: &mut Handles, blocks: &mut Blocks, entities: &mut Tags) {
    let (s, c) = dim.angle.to_radians().sin_cos();
    let along = [c, s];
    let (start, end) = (foot(dim.line, along, dim.p1), foot(dim.line, along, dim.p2));
    let run = length(start, end);
    let direction = if run > 0.0 { [(end[0] - start[0]) / run, (end[1] - start[1]) / run] } else { along };
    let factor = factor(dim);
    let text = text_of(dim);
    let label = shown(&text, run * factor);
    // ezdxf reckons every character, control codes included, as wide as it is high.
    let wide = label.chars().count() as f64 * style.text_h;
    let (center, rotation) = if style.text_above() {
        // Text that does not fit between the extension lines goes above their ends.
        let lift = if wide > run { style.ext_over + style.text_gap + style.text_h / 2.0 } else { style.text_h / 2.0 + style.text_gap };
        (add([(start[0] + end[0]) / 2.0, (start[1] + end[1]) / 2.0], [-direction[1], direction[0]], lift), dim.angle)
    } else {
        (dim.center, 0.0)
    };

    let entity = handles.next();
    let record = handles.next();
    let (begin, finish) = (handles.next(), handles.next());
    blocks.count += 1;
    let name = format!("*D{}", blocks.count);
    let out = &mut blocks.contents;
    blocks.records.table_entry("BLOCK_RECORD", &record, "9", "AcDbBlockTableRecord", &name);
    blocks.records.text(340, "0").int(70, 0).int(280, 1).int(281, 0);
    out.entity("BLOCK", &begin, &record, "0").text(100, "AcDbBlockBegin").text(2, &name).int(70, 1).point(10, [0.0, 0.0]).text(3, &name).text(1, "");

    let line = |a: Pt, b: Pt, handles: &mut Handles, out: &mut Tags| {
        out.entity("LINE", &handles.next(), &record, "0").text(100, "AcDbLine").point(10, a).point(11, b);
    };
    for (from, to) in [(dim.p1, start), (dim.p2, end)] {
        let far = length(from, to);
        let way = if far > 0.0 { [(to[0] - from[0]) / far, (to[1] - from[1]) / far] } else { [-s, c] };
        line(add(from, way, style.ext_gap), add(to, way, style.ext_over), handles, out);
    }
    // Arrowheads turn outwards when there is no room for them between the extension lines.
    let outwards = 2.0 * style.arrow_len + style.text_gap > run;
    for (at, turn) in [(start, if outwards { 0.0 } else { 180.0 }), (end, if outwards { 180.0 } else { 0.0 })] {
        out.entity("INSERT", &handles.next(), &record, "DIM").text(100, "AcDbBlockReference").text(2, TICK.0).point(10, at);
        out.real(41, style.arrow_len).real(42, style.arrow_len);
        if dim.angle + turn != 0.0 {
            out.real(50, dim.angle + turn);
        }
        handles.skip();
    }
    // The dimension line, open where the text stands in it.
    let gap = if label.is_empty() { None } else { text_gap(start, end, center, [wide, style.text_h + 1.5 * style.text_gap], rotation) };
    match gap {
        None => line(start, end, handles, out),
        Some((from, to)) => {
            let (near, far) = (add(start, direction, from * run), add(start, direction, to * run));
            if from > 0.0 && to < 1.0 {
                line(start, near, handles, out);
                line(far, end, handles, out);
            } else if from > 0.0 {
                line(near, start, handles, out); // the text covers the end: drawn from the text outwards
            } else if to < 1.0 {
                line(far, end, handles, out);
            }
        }
    }
    if !label.is_empty() {
        out.entity("MTEXT", &handles.next(), &record, "DIM").text(100, "AcDbMText").point(10, center).real(40, style.text_h).int(71, 5);
        mtext(&label, out);
        out.text(7, DIMENSION);
        if rotation != 0.0 {
            out.real(50, rotation);
        }
    }
    for p in [start, dim.p1, dim.p2] {
        out.entity("POINT", &handles.next(), &record, "Defpoints").text(100, "AcDbPoint").point(10, p);
    }
    out.entity("ENDBLK", &finish, &record, "0").text(100, "AcDbBlockEnd");

    entities.entity("DIMENSION", &entity, MODEL_SPACE, "DIM").text(100, "AcDbDimension").int(280, 0).text(2, &name).text(3, DIMENSION);
    // 32: a block of its own; 128: the text stands where it was put.
    entities.point(10, start);
    if !label.is_empty() {
        entities.point(11, center);
    }
    entities.int(70, if style.text_above() { 32 } else { 160 }).int(71, 5).some_text(1, (!text.is_empty()).then_some(&text));
    entities.text(100, "AcDbAlignedDimension").point(13, dim.p1).point(14, dim.p2).real(50, dim.angle).text(100, "AcDbRotatedDimension");
    // What this dimension has different from the style: the scale of its length, and that its text may stand free.
    entities.text(1001, "ACAD").text(1000, "DSTYLE").text(1002, "{").int(1070, 144).text(1040, &repr(factor));
    if !style.text_above() {
        entities.int(1070, 279).int(1070, 2);
    }
    entities.text(1002, "}");
}

/// Text of more than 250 characters is written in pieces.
fn mtext(text: &str, out: &mut Tags) {
    let chars: Vec<char> = text.chars().collect();
    let mut pieces = chars.chunks(250).map(String::from_iter).peekable();
    while let Some(piece) = pieces.next() {
        out.text(if pieces.peek().is_some() { 3 } else { 1 }, &piece);
    }
}

/// The part of the line from `a` to `b` that lies in the text's box, as fractions of its length.
fn text_gap(a: Pt, b: Pt, center: Pt, size: [f64; 2], rotation: f64) -> Option<(f64, f64)> {
    let (s, c) = rotation.to_radians().sin_cos();
    let local = |p: Pt| {
        let (x, y) = (p[0] - center[0], p[1] - center[1]);
        [x * c + y * s, y * c - x * s]
    };
    let (p, q) = (local(a), local(b));
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for axis in 0..2 {
        let half = size[axis] / 2.0;
        let step = q[axis] - p[axis];
        if step.abs() <= 1e-12 {
            if p[axis].abs() > half {
                return None;
            }
        } else {
            let (t0, t1) = ((-half - p[axis]) / step, (half - p[axis]) / step);
            from = from.max(t0.min(t1));
            to = to.min(t0.max(t1));
        }
    }
    (from < to).then_some((from, to))
}
