//! Notes on the sheet, and the general notes, which the program finds a free place for.

use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_place::{drawable_area, revision_box};
use dimension_sheet::drawing::Sheet;
use dimension_sheet::textblock::{BlockStyle, TextBlock, plain_lines, wrap_text};
use serde_json::json;

use crate::values::{is_set, map, number, word};
use crate::{Document, Map, Result, refuse};

/// How a note stands on the sheet, beyond its place.
#[derive(Debug, Clone, Default)]
pub struct NoteLook<'a> {
    pub height: Option<f64>,
    /// The point of the note that x and y give; its top left corner when left out.
    pub anchor: Option<&'a str>,
    pub boxed: bool,
    /// The widest a line may be before it wraps.
    pub max_width: Option<f64>,
}

const ANCHORS: [&str; 7] = ["top_left", "bottom_left", "center", "left", "right", "top", "bottom"];

/// The id the general notes have on every sheet.
pub(crate) const GENERAL: &str = "notes";

/// The sheet in squares of 1 mm, as a summed-area table: how many squares of any box are taken is four look-ups.
struct Taken {
    /// Squares across and up.
    nx: usize,
    ny: usize,
    sums: Vec<i32>,
}

impl Taken {
    fn at(&self, x: usize, y: usize) -> i32 {
        self.sums[y * (self.nx + 1) + x]
    }

    /// The taken squares between two corners.
    fn within(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> i32 {
        self.at(x1, y1) - self.at(x1, y0) - self.at(x0, y1) + self.at(x0, y0)
    }

    fn touches(&self, b: Box2) -> bool {
        let square = |c: f64, most: usize| (c.max(0.0) as usize).min(most);
        let (x0, y0) = (square(b[0].floor(), self.nx), square(b[1].floor(), self.ny));
        let (x1, y1) = (square(b[2].ceil(), self.nx), square(b[3].ceil(), self.ny));
        self.within(x0, y0, x1, y1) > 0
    }
}

/// Squares being marked as taken.
struct Squares {
    nx: usize,
    ny: usize,
    taken: Vec<bool>,
}

impl Squares {
    /// Sets the squares from one corner up to, and not including, the other.
    fn set(&mut self, from: [f64; 2], to: [f64; 2], taken: bool) {
        let index = |c: f64, most: usize| (c.max(0.0) as usize).min(most);
        let (x0, x1) = (index(from[0], self.nx), index(to[0], self.nx));
        for y in index(from[1], self.ny)..index(to[1], self.ny) {
            if x0 < x1 {
                self.taken[y * self.nx + x0..y * self.nx + x1].fill(taken);
            }
        }
    }

    fn fill(&mut self, b: Box2, pad: f64) {
        self.set([(b[0] - pad).floor(), (b[1] - pad).floor()], [(b[2] + pad).ceil() + 1.0, (b[3] + pad).ceil() + 1.0], true);
    }

    fn sum(self) -> Taken {
        let wide = self.nx + 1;
        let mut sums = vec![0; wide * (self.ny + 1)];
        for y in 0..self.ny {
            let mut row = 0;
            for x in 0..self.nx {
                row += i32::from(self.taken[y * self.nx + x]);
                sums[(y + 1) * wide + x + 1] = sums[y * wide + x + 1] + row;
            }
        }
        Taken { nx: self.nx, ny: self.ny, sums }
    }
}

/// A place for the general notes: their top left corner and the width they wrap at.
struct Spot {
    x: f64,
    y: f64,
    width: f64,
}

impl Document {
    /// Free text on the sheet.
    pub fn add_note(&mut self, sheet: Option<&str>, note: &str, x: f64, y: f64, look: &NoteLook) -> Result<Map> {
        let sheet = self.drawing.sheet(sheet)?.id.clone();
        let item = note_item(note, x, y, look)?;
        self.add_item(&sheet, "n", item)
    }

    /// The numbered notes of a sheet; no lines take them off. The program finds the place unless one is given, or a
    /// person has put them somewhere already.
    pub fn set_general_notes(&mut self, sheet: Option<&str>, lines: &[String], at: Option<Pt>, max_width: Option<f64>) -> Result<Map> {
        let sheet = self.drawing.sheet(sheet)?;
        let id = sheet.id.clone();
        if lines.is_empty() {
            self.snapshot();
            self.drawing.sheet_mut(Some(&id))?.items.retain(|i| word(i, "id") != GENERAL);
            self.changed();
            return Ok(map! {"id": GENERAL, "removed": true});
        }
        let note = lines.iter().enumerate().fold("NOTES:".to_owned(), |all, (n, line)| format!("{all}\n{}. {line}", n + 1));
        let (border, title) = drawable_area(&self.drawing, sheet)?;
        // Where the person put the notes they stay, however long they get.
        let kept = sheet.item(GENERAL).filter(|old| at.is_none() && !is_set(old, "auto"));
        let was_kept = kept.is_some();
        let mut at = kept.map_or(Ok(at), |old| Ok::<_, crate::DraftError>(Some([number(old, "x")?, number(old, "y")?])))?;
        let given = max_width.filter(|w| *w != 0.0);
        // Long notes wrap before they reach the title block or the border: as wide as they may be without standing on it.
        let clear = |[x, y]: Pt, width: f64| {
            let block = self.notes_block(&note, width);
            let own = [x, y - block.height, x + block.width, y];
            g::box_inside(own, border, 0.0) && !g::box_overlap(own, title, 1.0)
        };
        let widths = |x: f64| [border[2] - x - 6.0, title[0] - x - 6.0].map(|w| given.unwrap_or(w.max(40.0)));
        let mut width = at.and_then(|at| widths(at[0]).into_iter().find(|w| clear(at, *w)));
        if was_kept && width.is_none() {
            at = None; // they have grown too long for the place they had
        }
        let x = at.map_or(border[0] + 8.0, |at| at[0]);
        let beside_title = x < title[0] && at.is_none_or(|at| at[1] < title[3] + 60.0);
        let width = *width.get_or_insert(given.unwrap_or(((if beside_title { title[0] } else { border[2] }) - x - 6.0).max(40.0)));
        let spot = match at {
            Some([x, y]) => Spot { x, y, width },
            None => match self.notes_spot(&id, &note, width)? {
                Some(spot) => spot,
                None => {
                    let block = self.notes_block(&note, width);
                    if block.height > border[3] - border[1] - 16.0 {
                        refuse!("These notes are too long to fit on the sheet. Shorten them, use fewer, or put them on a sheet of their own (add_sheet).");
                    }
                    // No free place: at the left, clear of the title block, above it or, where it stands at the top, under it.
                    let under = title[1] + title[3] > border[1] + border[3];
                    let beside = title[0] >= x + block.width || title[2] <= x;
                    let y = if beside { border[1] + 8.0 + block.height } else if under { title[1] - 8.0 } else { title[3] + 8.0 + block.height };
                    Spot { x, y: y.min(border[3] - 4.0), width }
                }
            },
        };
        let mut item = note_item(&note, spot.x, spot.y, &NoteLook { max_width: Some(spot.width), ..NoteLook::default() })?;
        item.insert("id".into(), json!(GENERAL));
        self.snapshot();
        let items = &mut self.drawing.sheet_mut(Some(&id))?.items;
        items.retain(|i| word(i, "id") != GENERAL);
        items.push(item);
        self.changed();
        let made = self.confirm(&id, &[GENERAL.into()])?.swap_remove(0);
        if at.is_none()
            && let Some(item) = self.item_mut(&id, GENERAL)
        {
            // Placed by the program: found a new place again when the notes change.
            item.insert("auto".into(), json!(true));
        }
        Ok(made)
    }

    pub(crate) fn notes_height(&self, note: &str, width: f64) -> f64 {
        self.notes_block(note, width).height
    }

    fn notes_block(&self, note: &str, width: f64) -> TextBlock {
        let pen = self.kit.pen(&self.drawing.style);
        let h = self.drawing.style.text_h;
        TextBlock::new(&plain_lines(&wrap_text(note, h, width, &pen.lettering)), h, BlockStyle::default(), &pen.lettering)
    }

    /// Where something already is on the sheet: a view, the title block, a table, the text, a line or an arrow of any
    /// dimension, callout or symbol, each with a little clearance, and everything outside the border. The general
    /// notes themselves do not count.
    fn taken(&mut self, sheet: &str) -> Result<Taken> {
        let layout = self.layout(Some(sheet))?;
        let sheet = self.drawing.sheet(Some(sheet))?;
        let (border, title) = drawable_area(&self.drawing, sheet)?;
        let [nx, ny] = <[f64; 2]>::from(sheet.spec.size_mm()?).map(|side| side.ceil() as usize + 1);
        let mut grid = Squares { nx, ny, taken: vec![true; nx * ny] };
        grid.set([(border[0] + 1.0).ceil(), (border[1] + 1.0).ceil()], [(border[2] - 1.0).trunc(), (border[3] - 1.0).trunc()], false);
        for b in layout.views.values().map(|v| v.bbox()).chain([title]).chain(revision_box(&self.drawing, sheet)?) {
            grid.fill(b, 3.0);
        }
        for placed in layout.placed.iter().filter(|p| p.id != GENERAL) {
            if placed.kind == "table" || placed.id == "parts_list" {
                if let Some(b) = placed.bounds() {
                    grid.fill(b, 3.0);
                }
                continue;
            }
            for text in &placed.texts {
                grid.fill(g::box_of(&text.polygon(0.0)), (2.0 * self.drawing.style.text_h - 2.0).max(2.0)); // (2 mm are in the size of the notes)
            }
            let dot = |[x, y]: Pt| [x, y, x, y];
            for (a, b, _) in placed.segments(None) {
                let steps = (g::dist(a, b) as usize).max(1);
                for k in 0..=steps {
                    grid.fill(dot(g::lerp(a, b, k as f64 / steps as f64)), 2.0);
                }
            }
            for (tip, _) in &placed.arrows {
                grid.fill(dot(*tip), 2.0);
            }
        }
        Ok(grid.sum())
    }

    /// A free place for the general notes, or None when the sheet has none.
    ///
    /// Of the free places the one nearest a usual corner is taken (bottom left, top left, beside or over the title
    /// block); the notes are wrapped narrower only when they fit nowhere at full width.
    fn notes_spot(&mut self, sheet: &str, note: &str, width: f64) -> Result<Option<Spot>> {
        let taken = self.taken(sheet)?;
        let (border, title) = drawable_area(&self.drawing, self.drawing.sheet(Some(sheet))?)?;
        let span = border[2] - border[0] - 16.0;
        let mut tried = vec![];
        let block_width = title[2] - title[0] - 6.0;
        let caps = [width.min(span), span.min(120.0), span.min(100.0), span.min(90.0), span.min(80.0), block_width, span.min(70.0), span.min(60.0)];
        for width in caps.map(|cap| cap.max(40.0)) {
            let block = self.notes_block(note, width);
            let size = [block.width, block.height].map(|side| (side + 4.0).ceil() as usize);
            let [bw, bh] = size;
            if tried.contains(&size) || bw >= taken.nx || bh >= taken.ny {
                continue;
            }
            tried.push(size);
            // Every lower left corner (whole mm) at which a box of this size covers nothing that is taken.
            let corners = (0..=taken.ny - bh).flat_map(|y| (0..=taken.nx - bw).map(move |x| (x, y)));
            let free: Vec<Pt> = corners.filter(|&(x, y)| taken.within(x, y, x + bw, y + bh) == 0).map(|(x, y)| [x as f64, y as f64]).collect();
            if free.is_empty() {
                continue;
            }
            let lefts = [border[0] + 8.0, border[2] - 8.0 - block.width, title[0] + 2.0];
            let tops = [border[1] + 8.0 + block.height, border[3] - 8.0, title[3] + 8.0 + block.height, title[1] - 8.0];
            let wanted = lefts.iter().flat_map(|left| tops.iter().map(move |top| [left - 2.0, top - block.height - 2.0]));
            let mut best: Option<(f64, Pt)> = None;
            for (rank, want) in wanted.enumerate() {
                let far = |p: &Pt| (p[0] - want[0]).hypot(p[1] - want[1]);
                let Some(near) = dimension_geom::num::min_by(free.iter().copied(), far) else { continue };
                let score = far(&near) + 0.01 * rank as f64;
                if best.is_none_or(|(least, _)| score < least - 1e-9) {
                    best = Some((score, near));
                }
            }
            return Ok(best.map(|(_, [x, y])| Spot { x: x + 2.0, y: y + 2.0 + block.height, width }));
        }
        Ok(None)
    }

    /// Where general notes of this text find room: left, top and the width they wrap at.
    pub(crate) fn notes_place(&mut self, sheet: &str, note: &str) -> Result<Option<[f64; 3]>> {
        let (border, title) = drawable_area(&self.drawing, self.drawing.sheet(Some(sheet))?)?;
        let x = border[0] + 8.0;
        let room = (if x < title[0] { title[0] } else { border[2] }) - x - 6.0;
        Ok(self.notes_spot(sheet, note, room.max(40.0))?.map(|spot| [spot.x, spot.y, spot.width]))
    }

    /// Places in the corners of the sheet and beside the title block where general notes could stand if the views made room
    /// for them: left, top and the width they wrap at.
    pub(crate) fn notes_corners(&self, sheet: &str, note: &str) -> Result<Vec<[f64; 3]>> {
        let on = self.drawing.sheet(Some(sheet))?;
        let ((border, title), revisions) = (drawable_area(&self.drawing, on)?, revision_box(&self.drawing, on)?);
        let mut found: Vec<[f64; 3]> = vec![];
        for width in [border[2] - border[0] - 16.0, 160.0, 120.0, 90.0, 70.0] {
            let block = self.notes_block(note, width.min(border[2] - border[0] - 16.0));
            let (w, h) = (block.width, block.height);
            let lefts = [border[0] + 8.0, title[2] + 8.0, title[0] - 8.0 - w, title[0] + 2.0, border[2] - 8.0 - w];
            let under = revisions.map_or(border[3], |r| r[1]) - 8.0;
            let tops = [title[1] - 8.0, title[3] + 8.0 + h, border[3] - 8.0, under, border[1] + 8.0 + h];
            for (x, y) in lefts.iter().flat_map(|x| tops.iter().map(move |y| (*x, *y))) {
                let own = [x, y - h, x + w, y];
                let new = !found.iter().any(|f| (f[0] - x).abs() < 1.0 && (f[1] - y).abs() < 1.0);
                if new && g::box_inside(own, border, 2.0) && ![Some(title), revisions].into_iter().flatten().any(|b| g::box_overlap(own, b, 2.0)) {
                    found.push([x, y, width]);
                }
            }
        }
        Ok(found)
    }

    /// After a table, a parts list or a revision line was added: general notes the program placed itself (not the
    /// person) move to a free place again when the new thing landed on them.
    pub(crate) fn settle_notes(&mut self) -> Result<()> {
        let sheets: Vec<String> = self.drawing.sheets.iter().map(|s| s.id.clone()).collect();
        for id in sheets {
            let sheet = self.drawing.sheet(Some(&id))?;
            let Some(note) = sheet.item(GENERAL).filter(|i| is_set(i, "auto")).map(|i| word(i, "text").to_owned()) else { continue };
            let (border, title) = drawable_area(&self.drawing, sheet)?;
            let Some(own) = self.layout(Some(&id))?.find(GENERAL).and_then(|p| p.bounds()) else { continue };
            if !self.taken(&id)?.touches(own) {
                continue;
            }
            let x = border[0] + 8.0;
            let room = (if x < title[0] { title[0] } else { border[2] }) - x - 6.0;
            if let Some(spot) = self.notes_spot(&id, &note, room.max(40.0))? {
                if let Some(item) = self.item_mut(&id, GENERAL) {
                    for (key, value) in [("x", spot.x), ("y", spot.y), ("max_width", spot.width)] {
                        item.insert(key.into(), json!(value));
                    }
                }
                self.forget_layout(&id);
            }
        }
        Ok(())
    }

    pub(crate) fn item_mut(&mut self, sheet: &str, id: &str) -> Option<&mut Map> {
        let sheet: &mut Sheet = self.drawing.sheet_mut(Some(sheet)).ok()?;
        sheet.items.iter_mut().find(|i| word(i, "id") == id)
    }
}

fn note_item(note: &str, x: f64, y: f64, look: &NoteLook) -> Result<Map> {
    let anchor = look.anchor.unwrap_or("top_left");
    if !ANCHORS.contains(&anchor) {
        refuse!("anchor must be one of: top_left, bottom_left, center, left, right, top, bottom.");
    }
    let mut item = map! {"type": "note", "text": note, "x": x, "y": y, "anchor": anchor};
    if let Some(height) = look.height.filter(|h| *h != 0.0) {
        item.insert("height".into(), json!(height));
    }
    if look.boxed {
        item.insert("box".into(), json!(true));
    }
    if let Some(width) = look.max_width.filter(|w| *w != 0.0) {
        if width < 15.0 {
            refuse!("max_width is the widest a line may be in mm before it wraps; at least 15.");
        }
        item.insert("max_width".into(), json!(width));
    }
    Ok(item)
}
