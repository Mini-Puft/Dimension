//! Blocks of annotation text: several lines, stacked tolerances and feature control frames.
//!
//! A block is laid out in its own frame (x right, y up, origin at the lower left corner) and then placed on the sheet
//! with an anchor point and a rotation. It keeps the lettering it was measured with and is drawn in the same.

use std::sync::Arc;

use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_geom::num::{self, round0};

use crate::font::{Contour, Lettering, stroke_width};

/// A piece of a line of text.
#[derive(Debug, Clone, PartialEq)]
pub enum Fragment {
    Text(String),
    /// Two rows, each `scale` times the text height.
    Stack { upper: String, lower: String, scale: f64 },
    /// Room for a drawn symbol: so many mm wide, reaching so many mm above the top of the lettering. The line spacing
    /// opens for it; nothing is lettered.
    Space { width: f64, above: f64 },
}

impl Fragment {
    pub fn text(s: impl Into<String>) -> Self {
        Fragment::Text(s.into())
    }
}

/// How a frame hangs together with the rows above and below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Merge {
    #[default]
    None,
    /// Rows of a composite frame, which share the cell of the symbol.
    Top,
    Middle,
    Bottom,
    /// A datum feature symbol hanging from the frame above: triangle, stem, boxed letter.
    Hang,
}

impl Merge {
    fn joins_next(self) -> bool {
        matches!(self, Merge::Top | Merge::Middle)
    }
}

/// ISO 1101 plane and feature indicators, drawn against the right end of a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Indicator {
    Intersection,
    Orientation,
    Direction,
    Collection,
}

impl Indicator {
    pub fn word(self) -> &'static str {
        match self {
            Indicator::Intersection => "intersection",
            Indicator::Orientation => "orientation",
            Indicator::Direction => "direction",
            Indicator::Collection => "collection",
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        [Indicator::Intersection, Indicator::Orientation, Indicator::Direction, Indicator::Collection].into_iter().find(|i| i.word() == word)
    }

    /// Room before its box and after it, in text heights.
    fn room(self) -> (f64, f64) {
        match self {
            Indicator::Intersection => (0.7, 0.0),
            Indicator::Orientation => (0.7, 0.7),
            Indicator::Direction => (2.2, 0.0),
            Indicator::Collection => (1.3, 0.0),
        }
    }
}

/// The cells of a feature control frame: symbol, tolerance, datums.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FrameLine {
    pub cells: Vec<String>,
    pub merge: Merge,
    pub indicators: Vec<(Indicator, Vec<String>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Text(Vec<Fragment>),
    Frame(FrameLine),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

impl Align {
    /// Anything but `center` and `right` is left.
    pub fn from_word(word: &str) -> Self {
        match word {
            "center" => Align::Center,
            "right" => Align::Right,
            _ => Align::Left,
        }
    }
}

/// Named points of a block: its corners and sides, and the ends of its first and last row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockAnchor {
    Center,
    Left,
    Right,
    Bottom,
    Top,
    BottomLeft,
    TopLeft,
    FirstLeft,
    FirstRight,
    LastLeft,
    LastRight,
}

impl BlockAnchor {
    pub const ALL: [(&'static str, BlockAnchor); 11] = [
        ("center", BlockAnchor::Center),
        ("left", BlockAnchor::Left),
        ("right", BlockAnchor::Right),
        ("bottom", BlockAnchor::Bottom),
        ("top", BlockAnchor::Top),
        ("bottom_left", BlockAnchor::BottomLeft),
        ("top_left", BlockAnchor::TopLeft),
        ("first_left", BlockAnchor::FirstLeft),
        ("first_right", BlockAnchor::FirstRight),
        ("last_left", BlockAnchor::LastLeft),
        ("last_right", BlockAnchor::LastRight),
    ];

    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.iter().find(|(w, _)| *w == word).map(|(_, a)| *a)
    }
}

/// Tabs as spaces up to the next multiple of four, as Python's `expandtabs(4)`.
fn expand_tabs(text: &str) -> String {
    let (mut out, mut column) = (String::with_capacity(text.len()), 0);
    for c in text.chars() {
        match c {
            '\t' => {
                let room = 4 - column % 4;
                out.extend(std::iter::repeat_n(' ', room));
                column += room;
            }
            '\n' => {
                out.push(c);
                column = 0;
            }
            _ => {
                out.push(c);
                column += 1;
            }
        }
    }
    out
}

/// Free text as lines. Windows line ends and tabs have no glyph: they become plain line breaks and spaces.
pub fn plain_lines(text: &str) -> Vec<Line> {
    expand_tabs(&crate::data::plain_ends(text)).split('\n').map(|part| Line::Text(vec![Fragment::text(part)])).collect()
}

/// Breaks long lines at spaces so none is wider than `max_width` mm. A numbered line ("3. DEBURR ...") continues under
/// its own text, not under its number.
pub fn wrap_text(text: &str, height: f64, max_width: f64, lettering: &Lettering) -> String {
    let width = |s: &str| lettering.text_width(s, height);
    let column = text.split('\n').filter_map(number_of).map(width).fold(0.0, f64::max);
    let mut out = Vec::new();
    for line in text.split('\n') {
        // The text of a numbered line starts where the widest number of the list lets it.
        let (head, body, start) = match number_of(line) {
            Some(number) => (format!("{number} "), &line[number.len() + 1..], column + width(" ")),
            None => (String::new(), line, 0.0),
        };
        if start + width(body) <= max_width {
            out.push(line.to_string());
            continue;
        }
        let indent = " ".repeat(spaces_to(start, width(" ")));
        let mut current = String::new();
        let mut lead = head;
        for word in words_of(body) {
            let trial = if current.is_empty() { word.to_string() } else { format!("{current} {word}") };
            if !current.is_empty() && start + width(&trial) > max_width {
                out.push(lead + &current);
                lead = indent.clone();
                current = word.to_string();
            } else {
                current = trial;
            }
        }
        out.push(lead + &current);
    }
    out.join("\n")
}

/// Words before a number or a letter that name one thing together with it: `Ra 3.2`, `ASME Y14.5`, `DETAIL B`.
const HOLDS_NEXT: [&str; 15] = ["RA", "RZ", "ASME", "ISO", "DIN", "EN", "ANSI", "SHEET", "SCALE", "DETAIL", "SECTION", "VIEW", "DATUM", "NOTE", "REV"];

/// The pieces a line may be broken between.
fn words_of(body: &str) -> Vec<&str> {
    let (mut pieces, mut from, mut at) = (Vec::new(), 0, 0);
    let mut words = body.split(' ').peekable();
    while let Some(word) = words.next() {
        at += word.len();
        let short = |next: &str| next.chars().any(|c| c.is_ascii_digit()) || next.trim_end_matches([',', '.', ';', ':']).chars().count() == 1;
        let held = words.peek().is_some_and(|next| short(next)) && HOLDS_NEXT.contains(&word.trim_start_matches('(').to_uppercase().as_str());
        if !held {
            pieces.push(&body[from..at]);
            from = at + 1;
        }
        at += 1;
    }
    pieces
}

/// `3.` or `12)`: digits, then a point or a bracket.
fn is_number(word: &str) -> bool {
    let digits = word.trim_end_matches(['.', ')']);
    digits.len() < word.len() && !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// The number a line of a list begins with, when some text follows it.
fn number_of(line: &str) -> Option<&str> {
    line.split_once(' ').filter(|(first, rest)| !rest.is_empty() && is_number(first)).map(|(first, _)| first)
}

/// The spaces that come nearest to so many mm.
fn spaces_to(room: f64, space: f64) -> usize {
    round0(room / space.max(1e-6)).max(0.0) as usize
}

/// How far each line of a text is moved to the right so that its numbered lines line up: the points under each other,
/// and all of the text, continued lines too, from one edge on. `lines` are lettered with `width`; the second figure is
/// the same for the plain font that programs reading a PDF or DXF file set the text in.
fn list_shifts(lines: &[&str], height: f64, width: impl Fn(&str) -> f64) -> Vec<(f64, f64)> {
    let plain = |s: &str| plain_width(s) * height;
    let widest = |width: &dyn Fn(&str) -> f64| lines.iter().filter_map(|line| number_of(line)).map(width).fold(0.0, f64::max);
    let (column, plain_column) = (widest(&width), widest(&plain));
    let mut in_list = false;
    let shift = |line: &&str| {
        if let Some(number) = number_of(line) {
            in_list = true;
            return (column - width(number), plain_column - plain(number));
        }
        let body = line.trim_start_matches(' ');
        in_list &= body.is_empty() || body.len() < line.len();
        if !in_list || body.is_empty() {
            return (0.0, 0.0);
        }
        // A line set in further than the text of its number keeps the rest of its spaces.
        let spaces = line.len() - body.len();
        let own = &line[..spaces.min(spaces_to(column + width(" "), width(" ")))];
        (column + width(" ") - width(own), plain_column + plain(" ") - plain(own))
    };
    lines.iter().map(shift).collect()
}

/// Width of a number or of spaces in Arial and Helvetica, in heights of their capitals.
fn plain_width(text: &str) -> f64 {
    let em = |c: char| match c {
        '0'..='9' => 0.556,
        ')' => 0.333,
        _ => 0.278,
    };
    num::sum(text.chars().map(em)) / 0.716
}

#[derive(Debug, Clone, PartialEq)]
pub struct IndicatorCells {
    pub kind: Indicator,
    pub cells: Vec<String>,
    pub cell_widths: Vec<f64>,
    /// Room before the box and after it.
    pub lead: f64,
    pub tail: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RowKind {
    Text {
        fragments: Vec<Fragment>,
    },
    Frame {
        cells: Vec<String>,
        cell_widths: Vec<f64>,
        /// Width of the frame itself, without its indicators.
        frame_width: f64,
        merge: Merge,
        indicators: Vec<IndicatorCells>,
    },
}

/// One line of a block, laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub kind: RowKind,
    pub width: f64,
    pub height: f64,
    /// Room opened for a drawn symbol above the lettering.
    pub above: f64,
    pub x: f64,
    /// Where the row starts when it is set in a plain font, as text to search or to edit in another program.
    pub plain_x: f64,
    pub top: f64,
    pub bottom: f64,
    /// Middle of the lettering.
    pub mid: f64,
}

impl Row {
    fn merge(&self) -> Merge {
        match self.kind {
            RowKind::Frame { merge, .. } => merge,
            RowKind::Text { .. } => Merge::None,
        }
    }

    fn is_frame(&self) -> bool {
        matches!(self.kind, RowKind::Frame { .. })
    }
}

/// How the lines of a block are set.
#[derive(Debug, Clone, Copy)]
pub struct BlockStyle {
    pub align: Align,
    pub boxed: bool,
    /// Between rows, in text heights.
    pub line_gap: f64,
}

impl Default for BlockStyle {
    fn default() -> Self {
        BlockStyle { align: Align::Left, boxed: false, line_gap: 0.6 }
    }
}

#[derive(Debug, Clone)]
pub struct TextBlock {
    /// Text height.
    pub h: f64,
    pub boxed: bool,
    pub width: f64,
    pub height: f64,
    pub rows: Arc<Vec<Row>>,
    /// What a spacer stands for.
    label: Option<String>,
    lettering: Lettering,
}

fn cell_widths(cells: &[String], height: f64, lettering: &Lettering) -> Vec<f64> {
    cells.iter().map(|c| (2.0 * height).max(lettering.text_width(c, height) + 1.0 * height)).collect()
}

fn lay_out_line(line: &Line, height: f64, lettering: &Lettering) -> Row {
    let row = |kind, width, height, above| Row { kind, width, height, above, x: 0.0, plain_x: 0.0, top: 0.0, bottom: 0.0, mid: 0.0 };
    match line {
        Line::Frame(frame) => {
            let widths = cell_widths(&frame.cells, height, lettering);
            let frame_width = num::sum(widths.iter().copied());
            let mut width = frame_width;
            let mut indicators = Vec::new();
            for (kind, cells) in &frame.indicators {
                let (lead, tail) = (kind.room().0 * height, kind.room().1 * height);
                let own = cell_widths(cells, height, lettering);
                width += lead + num::sum(own.iter().copied()) + tail;
                indicators.push(IndicatorCells { kind: *kind, cells: cells.clone(), cell_widths: own, lead, tail });
            }
            // A hanging datum: triangle on the frame, a short stem, then the boxed letter.
            let tall = if frame.merge == Merge::Hang { 3.6 } else { 2.0 } * height;
            row(RowKind::Frame { cells: frame.cells.clone(), cell_widths: widths, frame_width, merge: frame.merge, indicators }, width, tall, 0.0)
        }
        Line::Text(fragments) => {
            let (mut width, mut tall, mut above) = (0.0, height, 0.0f64);
            for fragment in fragments {
                match fragment {
                    Fragment::Space { width: w, above: a } => {
                        width += w;
                        above = above.max(*a);
                    }
                    Fragment::Text(s) => width += lettering.text_width(s, height),
                    Fragment::Stack { upper, lower, scale } => {
                        width += lettering.text_width(upper, height * scale).max(lettering.text_width(lower, height * scale));
                        tall = tall.max(2.0 * scale * height + 0.35 * scale * height);
                    }
                }
            }
            let lettered = fragments.iter().filter(|f| !matches!(f, Fragment::Space { .. })).cloned().collect();
            row(RowKind::Text { fragments: lettered }, width, tall + above, above)
        }
    }
}

impl TextBlock {
    pub fn new(lines: &[Line], height: f64, style: BlockStyle, lettering: &Lettering) -> Self {
        let mut rows: Vec<Row> = lines.iter().map(|line| lay_out_line(line, height, lettering)).collect();
        let pad = if style.boxed { 0.55 * height } else { 0.0 };
        let first_words = |line: &'_ Line| match line {
            Line::Text(fragments) => match fragments.first() {
                Some(Fragment::Text(s)) => s.clone(),
                _ => String::new(),
            },
            Line::Frame(_) => String::new(),
        };
        let shifts = if style.align == Align::Left {
            let words: Vec<String> = lines.iter().map(first_words).collect();
            list_shifts(&words.iter().map(String::as_str).collect::<Vec<_>>(), height, |s| lettering.text_width(s, height))
        } else {
            vec![(0.0, 0.0); rows.len()]
        };
        let inner = rows.iter().zip(&shifts).map(|(r, (shift, _))| shift + r.width).fold(0.0, f64::max);
        let gap = style.line_gap * height;
        // The rows of a composite frame share their first cell and touch each other; so does a datum with its frame.
        let hangs = |n: usize| n > 0 && rows[n].merge() == Merge::Hang && rows[n - 1].is_frame();
        let joined = rows.iter().filter(|r| r.merge().joins_next()).count() + (0..rows.len()).filter(|n| hangs(*n)).count();
        let gaps = rows.len().saturating_sub(1).saturating_sub(joined);
        let total = num::sum(rows.iter().map(|r| r.height)) + gap * gaps as f64;
        let mut block = TextBlock { h: height, boxed: style.boxed, width: inner + 2.0 * pad, height: total + 2.0 * pad, rows: Arc::default(), label: None, lettering: lettering.clone() };
        let mut y = block.height - pad;
        for n in 0..rows.len() {
            let next_hangs = rows.get(n + 1).is_some_and(|r| r.merge() == Merge::Hang);
            let row = &mut rows[n];
            row.top = y;
            row.bottom = y - row.height;
            row.mid = y - row.height / 2.0 - row.above / 2.0; // the lettering keeps to the bottom of a row opened for a symbol
            row.x = match style.align {
                Align::Left => pad + shifts[n].0,
                Align::Center => pad + (inner - row.width) / 2.0,
                Align::Right => pad + inner - row.width,
            };
            row.plain_x = row.x - shifts[n].0 + shifts[n].1;
            let touching = row.merge().joins_next() || (row.is_frame() && next_hangs);
            y -= row.height + if touching { 0.0 } else { gap };
        }
        block.rows = Arc::new(rows);
        block
    }

    /// A rectangle kept free for a drawn symbol, without any lettering. `label` is what it reads as.
    pub fn spacer(width: f64, height: f64, text_height: f64, label: &str, lettering: &Lettering) -> Self {
        let row = Row { kind: RowKind::Text { fragments: vec![] }, width, height, above: 0.0, x: 0.0, plain_x: 0.0, top: height, bottom: 0.0, mid: 0.0 };
        TextBlock { h: text_height, boxed: false, width, height, rows: Arc::new(vec![row]), label: Some(label.into()), lettering: lettering.clone() }
    }

    /// What the block says, one line for each row.
    pub fn text(&self) -> String {
        if let Some(label) = &self.label {
            return label.clone();
        }
        let row = |row: &Row| match &row.kind {
            RowKind::Frame { cells, indicators, .. } => {
                let ends = indicators.iter().map(|i| {
                    let what = if i.kind == Indicator::Direction { "feature" } else { "plane" };
                    format!(" {} {what} |{}|", i.kind.word(), i.cells.join("|"))
                });
                format!("|{}|{}", cells.join("|"), ends.collect::<String>())
            }
            RowKind::Text { fragments } => fragments
                .iter()
                .map(|f| match f {
                    Fragment::Text(s) => s.clone(),
                    Fragment::Stack { upper, lower, .. } => format!("{upper}/{lower}"),
                    Fragment::Space { .. } => String::new(),
                })
                .collect(),
        };
        self.rows.iter().map(row).collect::<Vec<_>>().join("\n")
    }

    /// A named point of the block in its own frame. A block without rows has only its outline to go by.
    pub fn anchor(&self, name: BlockAnchor) -> Pt {
        let (w, h) = (self.width, self.height);
        let left = |row: Option<&Row>| row.map_or([0.0, h / 2.0], |r| [if self.boxed { 0.0 } else { r.x }, r.mid]);
        let right = |row: Option<&Row>| row.map_or([w, h / 2.0], |r| [if self.boxed { w } else { r.x + r.width }, r.mid]);
        match name {
            BlockAnchor::Center => [w / 2.0, h / 2.0],
            BlockAnchor::Left => [0.0, h / 2.0],
            BlockAnchor::Right => [w, h / 2.0],
            BlockAnchor::Bottom => [w / 2.0, 0.0],
            BlockAnchor::Top => [w / 2.0, h],
            BlockAnchor::BottomLeft => [0.0, 0.0],
            BlockAnchor::TopLeft => [0.0, h],
            BlockAnchor::FirstLeft => left(self.rows.first()),
            BlockAnchor::FirstRight => right(self.rows.first()),
            BlockAnchor::LastLeft => left(self.last_lettered()),
            BlockAnchor::LastRight => right(self.last_lettered()),
        }
    }

    /// The last row a leader may start from: not a datum symbol that hangs under the lettering.
    fn last_lettered(&self) -> Option<&Row> {
        self.rows.iter().rev().find(|r| !matches!(r.kind, RowKind::Frame { merge: Merge::Hang, .. })).or(self.rows.last())
    }

    /// The block on the sheet, with its anchor at `point`, turned by so many degrees.
    pub fn place(self, point: Pt, anchor: BlockAnchor, rotation: f64) -> PlacedText {
        let offset = g::rotate(self.anchor(anchor), rotation, [0.0, 0.0]);
        PlacedText { block: self, origin: g::sub(point, offset), rotation, layer: "DIM".into() }
    }
}

#[derive(Debug, Clone)]
pub struct PlacedText {
    pub block: TextBlock,
    pub origin: Pt,
    pub rotation: f64,
    pub layer: String,
}

/// What a placed block draws, in sheet coordinates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockShapes {
    /// Glyphs, each a list of closed contours.
    pub fills: Vec<Vec<Contour>>,
    /// Lines of symbols, with their width.
    pub strokes: Vec<(Contour, f64)>,
    /// Thin frame lines.
    pub lines: Vec<Contour>,
}

impl PlacedText {
    /// A point of the block's own frame on the sheet.
    pub fn at(&self, local: Pt) -> Pt {
        g::add(self.origin, g::rotate(local, self.rotation, [0.0, 0.0]))
    }

    pub fn point(&self, name: BlockAnchor) -> Pt {
        self.at(self.block.anchor(name))
    }

    /// The room the lettering takes, grown by so many mm.
    pub fn polygon(&self, grow: f64) -> [Pt; 4] {
        let b = &self.block;
        let d = 0.08 * b.h + grow;
        let low = -d - 0.12 * b.h;
        [[-d, low], [b.width + d, low], [b.width + d, b.height + d], [-d, b.height + d]].map(|p| self.at(p))
    }

    pub fn bounds(&self, grow: f64) -> Box2 {
        g::box_of(&self.polygon(grow))
    }

    /// The same without the room that is left above the first row for a drawn symbol.
    pub fn lettering(&self) -> [Pt; 4] {
        let room = self.block.rows.first().map_or(0.0, |row| row.above);
        let [a, b, c, d] = self.polygon(0.0);
        let down = g::mul(g::unit(g::sub(a, d)), room);
        [a, b, g::add(c, down), g::add(d, down)]
    }

    /// Whether a line runs through one of the rows, each taken only as wide as its own lettering.
    pub fn row_hit(&self, a: Pt, b: Pt, grow: f64) -> bool {
        self.block.rows.iter().any(|row| {
            let (low, high) = (row.top.min(row.bottom) - grow, row.top.max(row.bottom) + grow);
            let (left, right) = (row.x - grow, row.x + row.width + grow);
            g::seg_poly_hit(a, b, &[[left, low], [right, low], [right, high], [left, high]].map(|p| self.at(p)))
        })
    }

    pub fn center(&self) -> Pt {
        self.at([self.block.width / 2.0, self.block.height / 2.0])
    }

    pub fn shapes(&self) -> BlockShapes {
        let mut pen = Pen { text: self, out: BlockShapes::default() };
        for (n, row) in self.block.rows.iter().enumerate() {
            match &row.kind {
                RowKind::Text { fragments } => pen.text_row(row, fragments),
                RowKind::Frame { cells, cell_widths, merge: Merge::Hang, .. } => pen.hanging_datum(row, cells, cell_widths),
                RowKind::Frame { .. } => pen.frame(n, row),
            }
        }
        if self.block.boxed {
            pen.rectangle(0.0, 0.0, self.block.width, self.block.height);
        }
        pen.out
    }
}

/// Draws the rows of a block, given in its own frame, onto the sheet.
struct Pen<'t> {
    text: &'t PlacedText,
    out: BlockShapes,
}

impl Pen<'_> {
    fn line(&mut self, points: &[Pt]) {
        self.out.lines.push(points.iter().map(|p| self.text.at(*p)).collect());
    }

    fn fill(&mut self, points: &[Pt]) {
        self.out.fills.push(vec![points.iter().map(|p| self.text.at(*p)).collect()]);
    }

    fn rectangle(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.line(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]);
    }

    fn width(&self, text: &str, height: f64) -> f64 {
        self.text.block.lettering.text_width(text, height)
    }

    /// Letters a text from `x` on; returns how far it runs.
    fn letter(&mut self, text: &str, x: f64, baseline: f64, height: f64) -> f64 {
        let shapes = self.text.block.lettering.text_shapes(text, height);
        let place = |c: &Contour| -> Contour { c.iter().map(|p| self.text.at([x + p[0], baseline + p[1]])).collect() };
        self.out.fills.extend(shapes.fills.iter().map(|glyph| glyph.iter().map(place).collect::<Vec<_>>()));
        self.out.strokes.extend(shapes.strokes.iter().map(|s| (place(s), stroke_width(height))));
        shapes.width
    }

    fn text_row(&mut self, row: &Row, fragments: &[Fragment]) {
        let h = self.text.block.h;
        let mut x = row.x;
        for fragment in fragments {
            match fragment {
                Fragment::Text(s) => x += self.letter(s, x, row.mid - h / 2.0, h),
                Fragment::Stack { upper, lower, scale } => {
                    let small = h * scale;
                    let gap = 0.35 * small;
                    let (wu, wl) = (self.width(upper, small), self.width(lower, small));
                    let w = wu.max(wl);
                    self.letter(upper, x + w - wu, row.mid + gap / 2.0, small);
                    self.letter(lower, x + w - wl, row.mid - gap / 2.0 - small, small);
                    x += w;
                }
                Fragment::Space { .. } => {}
            }
        }
    }

    /// Datum feature symbol attached to the frame above: triangle, stem, boxed letter.
    fn hanging_datum(&mut self, row: &Row, cells: &[String], widths: &[f64]) {
        let (Some(letter), Some(cw)) = (cells.first(), widths.first().copied()) else { return };
        let h = self.text.block.h;
        let mid = row.x + cw;
        let tri = 0.9 * h;
        self.fill(&[[mid - tri * 0.58, row.top], [mid + tri * 0.58, row.top], [mid, row.top - tri]]);
        let box_top = row.bottom + 2.0 * h;
        self.line(&[[mid, row.top - tri], [mid, box_top]]);
        self.rectangle(mid - cw / 2.0, row.bottom, mid + cw / 2.0, box_top);
        let tw = self.width(letter, h);
        self.letter(letter, mid - tw / 2.0, row.bottom + h / 2.0, h);
    }

    fn frame(&mut self, n: usize, row: &Row) {
        let RowKind::Frame { cells, cell_widths, frame_width, merge, indicators } = &row.kind else { return };
        let h = self.text.block.h;
        let (x, y0, y1) = (row.x, row.bottom, row.top);
        let right = x + frame_width;
        let after_first = x + cell_widths.first().copied().unwrap_or(0.0);
        match merge {
            Merge::Middle => {
                // Open above and below the shared symbol cell.
                self.line(&[[x, y0], [x, y1]]);
                self.line(&[[after_first, y1], [right, y1], [right, y0], [after_first, y0]]);
            }
            // Open under the shared symbol cell.
            Merge::Top => self.line(&[[after_first, y0], [right, y0], [right, y1], [x, y1], [x, y0]]),
            Merge::Bottom => self.line(&[[x, y1], [x, y0], [right, y0], [right, y1], [after_first, y1]]),
            Merge::None | Merge::Hang => self.rectangle(x, y0, right, y1),
        }
        let mut cx = x;
        for (i, (cell, cw)) in cells.iter().zip(cell_widths).enumerate() {
            if cx > x {
                self.line(&[[cx, y0], [cx, y1]]);
            }
            let left = cx + (cw - self.width(cell, h)) / 2.0;
            match (i, merge) {
                (0, Merge::Bottom | Merge::Middle) => {} // the symbol is drawn once, by the upper row
                (0, Merge::Top) => {
                    let below = self.text.block.rows[n + 1..].iter().filter(|r| matches!(r.merge(), Merge::Middle | Merge::Bottom)).count();
                    self.letter(cell, left, y1 - (1 + below) as f64 * row.height / 2.0 - h / 2.0, h);
                }
                _ => {
                    self.letter(cell, left, row.mid - h / 2.0, h);
                }
            }
            cx += cw;
        }
        for indicator in indicators {
            cx = self.indicator(indicator, cx, row);
        }
    }

    /// One indicator from `cx` on; returns where it ends.
    fn indicator(&mut self, ind: &IndicatorCells, cx: f64, row: &Row) -> f64 {
        let h = self.text.block.h;
        let (y0, y1, ym) = (row.bottom, row.top, row.mid);
        let bx = cx + ind.lead;
        let end = bx + num::sum(ind.cell_widths.iter().copied());
        match ind.kind {
            Indicator::Intersection | Indicator::Orientation => self.line(&[[bx, y1], [cx, ym], [bx, y0]]),
            Indicator::Direction => {
                let (tip, a) = (cx + 0.15 * h, 1.0 * h);
                self.line(&[[tip, ym], [bx, ym]]);
                self.fill(&[[tip, ym], [tip + a, ym + a * 0.17], [tip + a, ym - a * 0.17]]);
            }
            Indicator::Collection => {
                // A circle touching the box.
                let r = ind.lead / 2.0;
                let ring: Vec<Pt> = (0..=24).map(|i| f64::from(i * 15).to_radians()).map(|t| [cx + r + r * t.cos(), ym + r * t.sin()]).collect();
                self.line(&ring);
            }
        }
        self.rectangle(bx, y0, end, y1);
        if ind.tail > 0.0 {
            self.line(&[[end, y1], [end + ind.tail, ym], [end, y0]]);
        }
        let mut ix = bx;
        for (m, (cell, cw)) in ind.cells.iter().zip(&ind.cell_widths).enumerate() {
            if m > 0 {
                self.line(&[[ix, y0], [ix, y1]]);
            }
            self.letter(cell, ix + (cw - self.width(cell, h)) / 2.0, ym - h / 2.0, h);
            ix += cw;
        }
        end + ind.tail
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DataFolder;
    use crate::font::{Face, Fonts};

    fn lettering() -> Lettering {
        Fonts::load(&DataFolder::find().unwrap()).unwrap().lettering(Face::Gothic)
    }

    #[test]
    fn windows_line_ends_and_tabs_have_no_glyph() {
        let words = |line: &Line| match line {
            Line::Text(f) => f.clone(),
            Line::Frame(_) => vec![],
        };
        let lines: Vec<_> = plain_lines("A\r\nB\tC\rD").iter().flat_map(words).collect();
        assert_eq!(lines, [Fragment::text("A"), Fragment::text("B   C"), Fragment::text("D")]);
    }

    #[test]
    fn a_numbered_line_continues_under_its_own_text() {
        let l = lettering();
        let wrapped = wrap_text("3. DEBURR ALL EDGES AND CORNERS", 3.0, 40.0, &l);
        let rows: Vec<&str> = wrapped.split('\n').collect();
        assert!(rows.len() > 1 && rows[0].starts_with("3. ") && rows[1].starts_with("  "));
        assert!(TextBlock::new(&plain_lines(&wrapped), 3.0, BlockStyle::default(), &l).width <= 40.0);
        assert_eq!(wrap_text("SHORT", 3.0, 40.0, &l), "SHORT");
    }

    #[test]
    fn a_numbered_list_lines_up_on_its_points() {
        let list = "NOTES:\n1. BREAK SHARP EDGES 0.3 MAX\n2. FINISH ALL MACHINED FACES\n9. PART\n10. TOLERANCES UNLESS STATED\n11. MARK";
        for face in [Face::Gothic, Face::Iso] {
            let l = Fonts::load(&DataFolder::find().unwrap()).unwrap().lettering(face);
            let width = |s: &str| l.text_width(s, 3.0);
            let wrapped = wrap_text(list, 3.0, 45.0, &l);
            let block = TextBlock::new(&plain_lines(&wrapped), 3.0, BlockStyle::default(), &l);
            assert!(block.width <= 45.0 && wrapped.lines().count() > 6, "{wrapped}");
            assert_eq!((block.rows[0].x, block.rows[0].plain_x), (0.0, 0.0));
            let point = width("10.").max(width("11."));
            for (line, row) in wrapped.lines().zip(block.rows.iter()).skip(1) {
                let (lead, start) = match number_of(line) {
                    Some(number) => (width(number), point),
                    None => (width(&line[..line.len() - line.trim_start().len()]), point + width(" ")),
                };
                assert!((row.x + lead - start).abs() < 1e-9, "{line}");
                let lead = plain_width(number_of(line).unwrap_or(&line[..line.len() - line.trim_start().len()])) * 3.0;
                let start = plain_width(if number_of(line).is_some() { "10." } else { "10. " }) * 3.0;
                assert!((row.plain_x + lead - start).abs() < 1e-9, "{line}");
            }
        }
    }

    #[test]
    fn only_lists_are_moved() {
        let l = lettering();
        let shifts = |text: &str| -> Vec<f64> { TextBlock::new(&plain_lines(text), 3.0, BlockStyle::default(), &l).rows.iter().map(|r| r.x).collect() };
        assert_eq!(shifts("8X 6.6 THRU\n1.5 DEEP\n  SET IN"), [0.0, 0.0, 0.0]);
        // A line after the list that is not set in stands at the edge again; one set in further stays further in.
        let text_at = l.text_width("1. ", 3.0);
        let mixed = shifts("1. FIRST\n            DEEPER\nPLAIN\n  SET IN");
        assert!(mixed[0] == 0.0 && mixed[2] == 0.0 && mixed[3] == 0.0);
        assert!(mixed[1] + l.text_width(&" ".repeat(12), 3.0) > text_at + l.text_width("  ", 3.0));
    }

    #[test]
    fn rows_of_a_composite_frame_touch() {
        let frame = |merge| Line::Frame(FrameLine { cells: vec!["⌖".into(), "0.1".into(), "A".into()], merge, indicators: vec![] });
        let block = TextBlock::new(&[frame(Merge::Top), frame(Merge::Bottom)], 3.0, BlockStyle::default(), &lettering());
        assert_eq!((block.height, block.rows[0].bottom), (12.0, block.rows[1].top));
        assert_eq!(block.text(), "|⌖|0.1|A|\n|⌖|0.1|A|");
        let apart = TextBlock::new(&[frame(Merge::None), frame(Merge::None)], 3.0, BlockStyle::default(), &lettering());
        assert!((apart.height - 13.8).abs() < 1e-12);
    }

    #[test]
    fn an_anchor_stays_where_it_is_put() {
        let l = lettering();
        for (_, anchor) in BlockAnchor::ALL {
            let block = TextBlock::new(&plain_lines("A\nLONGER"), 3.0, BlockStyle { boxed: true, ..Default::default() }, &l);
            let p = block.place([50.0, 20.0], anchor, 30.0).point(anchor);
            assert!(g::dist(p, [50.0, 20.0]) < 1e-9);
        }
    }

    #[test]
    fn a_spacer_letters_nothing() {
        let block = TextBlock::spacer(10.0, 6.0, 3.0, "weld", &lettering());
        assert_eq!(block.text(), "weld");
        assert_eq!(block.place([0.0, 0.0], BlockAnchor::Center, 0.0).shapes(), BlockShapes::default());
    }
}
