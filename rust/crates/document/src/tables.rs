//! Tables: free ones, the parts list, and the hole and outline tables that follow the model.

use dimension_geom::features::Hole;
use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::{order, round_nd, sum};
use dimension_geom::project::EntKind;
use dimension_geom::vec::dot;
use dimension_place::{ViewRT, drawable_area, hole_callout_lines};
use dimension_sheet::style::{Style, Units, fmt_length};
use dimension_sheet::textblock::{BlockStyle, Fragment, Line, TextBlock, wrap_text};
use dimension_sheet::value::{Fault, int, text, truthy};
use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::anchors::entity;
use crate::models::{Reattached, Status};
use crate::signature::{match_signature, signature_of};
use crate::values::{group, is_set, kind, map, number, word};
use crate::{DraftError, Document, Map, Result, Shown, refuse};

/// How a table is drawn.
#[derive(Debug, Clone, Default)]
pub struct TableLook<'a> {
    pub title: Option<&'a str>,
    pub height: Option<f64>,
    pub col_widths: Vec<f64>,
    /// full, rows or outline
    pub grid: Option<&'a str>,
    pub align: Vec<String>,
    /// Lists of `[row, first column, number of columns]`.
    pub spans: Option<&'a Value>,
    pub header_rows: Option<i64>,
}

/// What a table made from the model measures from, and where it stands.
#[derive(Debug, Clone)]
pub struct Origin {
    /// The table's top left corner; without it the program finds a place.
    pub at: Option<Pt>,
    pub x: Value,
    pub y: Value,
    /// A heading of one's own.
    pub title: Option<String>,
}

impl Default for Origin {
    fn default() -> Self {
        Origin { at: None, x: json!("left"), y: json!("bottom"), title: None }
    }
}

impl Origin {
    fn heading(&self, what: &str, view: &str) -> String {
        match self.title.as_ref().filter(|t| !t.is_empty()) {
            Some(title) => title.clone(),
            None => format!("{what} (VIEW {view}, FROM {} / {})", text(&self.x).to_uppercase(), text(&self.y).to_uppercase()),
        }
    }
}

const FOLLOWS: &str = "The table follows the model: it is rebuilt when the model is re-imported, the view moves or its scale changes, or the units change.";
/// Without the letters that read as figures.
const LETTERS: &[u8] = b"ABCDEFGHJKLMNPRSTUVWXYZ";

/// True for a table and the tags made with it: the id itself, or the id followed by an underscore.
pub(crate) fn owned(item: &Map, table: &str) -> bool {
    word(item, "id").strip_prefix(table).is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
}

/// A table that is made from the model.
pub(crate) fn live(item: &Map) -> Option<&Map> {
    item.get("live").and_then(Value::as_object)
}

/// How a hole is written in the size column. Holes of one wording are one group.
fn size_text(hole: &Hole, view: &ViewRT, pen: &dimension_place::Pen) -> Result<String> {
    let far_side = dot(hole.direction, view.camera.eye) > 0.0 && (!hole.through || hole.cbore.is_some() || hole.csk.is_some());
    let lines = hole_callout_lines(hole, &map! {"count": 1, "bolt_circle": false, "far_side": far_side}, pen, None)?;
    let written = |fragment: &Fragment| match fragment {
        Fragment::Text(text) => text.clone(),
        Fragment::Stack { upper, lower, .. } => format!("{upper}/{lower}"),
        Fragment::Space { .. } => String::new(),
    };
    let line = |line: &Line| match line {
        Line::Text(fragments) => fragments.iter().map(written).collect(),
        Line::Frame(frame) => frame.cells.concat(),
    };
    Ok(lines.iter().map(line).collect::<Vec<String>>().join(" "))
}

impl Document {
    pub fn add_table(&mut self, sheet: Option<&str>, rows: &Value, at: Pt, look: &TableLook) -> Result<Map> {
        let sheet = self.drawing.sheet(sheet)?.id.clone();
        let Some(rows) = cells(rows).filter(|rows| !rows.is_empty() && rows.iter().all(|r| !r.is_empty())) else {
            refuse!("rows is a list of rows, each a list of cell texts; the first row is the heading.");
        };
        let grid = look.grid.unwrap_or("full");
        if !["full", "rows", "outline"].contains(&grid) {
            refuse!("grid must be 'full', 'rows' or 'outline'.");
        }
        let mut item = map! {"type": "table", "rows": rows, "x": at[0], "y": at[1], "grid": grid};
        let mut put = |key: &str, value: Value| {
            if truthy(&value) {
                item.insert(key.into(), value);
            }
        };
        put("title", json!(look.title));
        put("height", json!(look.height));
        put("col_widths", json!(look.col_widths));
        put("align", json!(look.align));
        if let Some(spans) = look.spans {
            let Some(spans) = whole_spans(spans) else {
                refuse!("spans is a list of [row, first column, number of columns], counted from 0. Example: [[0, 1, 3]] makes the second cell of the first row cover three columns.");
            };
            put("spans", json!(spans));
        }
        put("header_rows", json!(look.header_rows));
        let made = self.add_item(&sheet, "n", item)?;
        self.settle_notes()?;
        Ok(made)
    }

    /// A parts list standing on the title block, as wide as it. Without rows it is filled in from the assembly file.
    pub fn add_parts_list(&mut self, sheet: Option<&str>, rows: Option<&Value>, columns: &[String]) -> Result<Map> {
        let id = self.drawing.sheet(sheet)?.id.clone();
        let columns = if columns.is_empty() { ["ITEM", "PART NO", "DESCRIPTION", "QTY", "MATERIAL"].map(String::from).to_vec() } else { columns.to_vec() };
        let rows = match rows.filter(|r| truthy(r)) {
            Some(rows) => match cells(rows) {
                Some(rows) => rows,
                None => refuse!("rows is a list of rows, one per part, each a list of texts in the order of the columns."),
            },
            None => self.rows_from_model()?,
        };
        if rows.iter().any(|r| r.len() > columns.len()) {
            refuse!("A row has more cells than there are columns ({}).", columns.join(", "));
        }
        let (_, title) = drawable_area(&self.drawing, self.drawing.sheet(Some(&id))?)?;
        let width = title[2] - title[0];
        let usual = columns.len() == 5;
        let shares = if usual { vec![0.09, 0.22, 0.37, 0.08, 0.24] } else { vec![1.0 / columns.len() as f64; columns.len()] };
        let align = if usual { vec!["center", "left", "left", "center", "left"] } else { vec!["left"; columns.len()] };
        let h = self.drawing.style.text_h.min(2.5);
        // Long entries wrap inside their column instead of running over the next one.
        let pen = self.kit.pen(&self.drawing.style);
        let wrapped = |row: Vec<String>| row.iter().zip(&shares).map(|(cell, share)| wrap_text(cell, h, (width * share - 2.4).max(6.0), &pen.lettering)).collect::<Vec<_>>();
        let table: Vec<Vec<String>> = std::iter::once(columns).chain(rows.into_iter().map(wrapped)).collect();
        let lines: usize = table.iter().map(|row| row.iter().map(|c| c.matches('\n').count() + 1).max().unwrap_or(1)).sum();
        let tall = lines as f64 * 2.4 * h;
        let y = if self.drawing.template.placement.word().starts_with("top") { title[1] } else { title[3] + tall };
        self.snapshot();
        let items = &mut self.drawing.sheet_mut(Some(&id))?.items;
        items.retain(|i| word(i, "id") != "parts_list");
        items.push(map! {
            "id": "parts_list", "type": "table", "rows": table, "x": round_nd(title[0], 3), "y": round_nd(y, 3), "grid": "full", "height": h,
            "col_widths": shares.iter().map(|k| round_nd(width * k, 3)).collect::<Vec<_>>(), "align": align
        });
        self.changed();
        let made = self.confirm(&id, &["parts_list".into()])?.swap_remove(0);
        self.settle_notes()?;
        Ok(made)
    }

    /// One row per part name, with its quantity.
    fn rows_from_model(&self) -> Result<Vec<Vec<String>>> {
        let parts = self.need_model()?.parts();
        if parts.is_empty() {
            refuse!("This model file names no parts (it is a single part, or not a STEP assembly). Give rows instead.");
        }
        let row = |(n, part): (usize, &dimension_geom::model::Part)| {
            // "PMP-101 Shaft" is a number and a description; "Housing and case bolts" is all one name. A plain name
            // ("Base plate") is a description; the part number is left for the person to fill in.
            let split = part.name.split_once(' ').filter(|(number, rest)| !rest.is_empty() && number.chars().any(char::is_numeric));
            let (number, name) = split.unwrap_or(("", &part.name));
            vec![(n + 1).to_string(), number.into(), name.to_uppercase(), part.quantity.to_string(), String::new()]
        };
        Ok(parts.iter().enumerate().map(row).collect())
    }

    /// Makes every hole table and outline table afresh from the model as it is now, as part of the change under way.
    pub fn refresh_tables(&mut self) -> Result<Vec<Reattached>> {
        let quiet = std::mem::replace(&mut self.one_step, true);
        let mut report = vec![];
        let sheets: Vec<String> = self.drawing.sheets.iter().map(|s| s.id.clone()).collect();
        for sheet in sheets {
            let tables: Vec<Map> = self.drawing.sheet(Some(&sheet))?.items.iter().filter(|i| kind(i) == "table" && live(i).is_some()).cloned().collect();
            for table in tables {
                let id = word(&table, "id").to_owned();
                match self.refresh_table(&sheet, &table) {
                    Ok(()) => report.push(Reattached::new(&id, "table", Status::Rebuilt, None)),
                    Err(why) => {
                        // The table stays as it was, marked so that the check reports it.
                        if let Some(item) = self.item_mut(&sheet, &id) {
                            item.insert("lost".into(), json!(true));
                            item.insert("lost_reason".into(), json!(why.0));
                        }
                        report.push(Reattached::new(&id, "table", Status::Lost, Some(why.0)));
                    }
                }
            }
        }
        self.one_step = quiet;
        Ok(report)
    }

    fn refresh_table(&mut self, sheet: &str, table: &Map) -> Result<()> {
        let nothing = Map::new();
        let made = live(table).unwrap_or(&nothing);
        let need = |key: &str| made.get(key).map(text).ok_or_else(|| DraftError::from(Fault::Missing(key.into())));
        let view_id = need("view")?;
        let view = self.view(&view_id)?;
        let side = |key: &str, usual: &str| made.get(key).cloned().unwrap_or(json!(usual));
        let origin = Origin {
            at: Some([number(table, "x")?, number(table, "y")?]),
            x: side("origin_x", "left"),
            y: side("origin_y", "bottom"),
            title: made.get("title").filter(|t| !t.is_null()).map(text),
        };
        if need("kind")? == "holes" {
            let decimals = made.get("decimals").filter(|d| !d.is_null()).map(int).transpose()?;
            self.add_hole_table(&view_id, &origin, decimals)?;
            return Ok(());
        }
        let feature = need("feature")?;
        let found = if view.entity(&feature).is_some() && !is_set(made, "sig") {
            feature
        } else {
            let sig = made.get("sig").cloned().ok_or_else(|| Fault::Missing("sig".into()))?;
            match match_signature(&view, &group(sig))? {
                Some(found) => found.id,
                None => refuse!("the outline {feature} is no longer in the model"),
            }
        };
        let id = word(table, "id");
        if format!("ot_{view_id}_{found}") != id {
            self.drawing.sheet_mut(Some(sheet))?.items.retain(|i| !owned(i, id));
        }
        let stations = made.get("stations").map_or(Ok(8), int)?;
        self.add_outline_table(&view_id, &found, stations, &origin)?;
        Ok(())
    }

    /// Where a table measures from, in true view coordinates.
    fn origin(&self, view: &Shown, origin: &Origin) -> Result<Pt> {
        // A broken view is drawn shortened; the table states true positions.
        let place = |spec: &Value| Ok::<_, DraftError>(view.geom.whole().true_point(view.from_sheet(self.locate(view, spec)?)));
        Ok([place(&origin.x)?[0], place(&origin.y)?[1]])
    }

    /// Defines an irregular outline by a table of points along it (ASME Y14.5, 4.5.7): numbered stations with X and Y.
    pub fn add_outline_table(&mut self, view_id: &str, feature: &str, stations: i64, origin: &Origin) -> Result<Map> {
        if !(2..=60).contains(&stations) {
            refuse!("stations is the number of points along the curve, from 2 to 60.");
        }
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let Some(ent) = entity(&view, &self.canonical(&view, feature.split('.').next().unwrap_or(feature))?) else {
            refuse!("{feature} is not a feature of view {view_id}. list_features lists them.");
        };
        let from = self.origin(&view, origin)?;
        let poly = match (ent.kind, ent.center, ent.radius) {
            (EntKind::Line, ..) => vec![ent.p0, ent.p1],
            (EntKind::Arc | EntKind::Circle, Some(center), Some(radius)) => g::arc_points(center, radius, ent.a0, ent.a1, 0.5),
            _ => ent.polyline(),
        };
        let total = g::polyline_length(&poly);
        let points: Vec<Pt> = (0..stations).map(|k| point_along(&poly, total * k as f64 / (stations - 1) as f64)).collect();
        let style = self.drawing.style.clone();
        let places = Some(if style.units == Units::Mm { 2 } else { 3 });
        let mut rows = vec![["STATION", "X", "Y"].map(String::from)];
        for (n, p) in points.iter().enumerate() {
            let p = g::sub(view.geom.whole().true_point(*p), from);
            rows.push([(n + 1).to_string(), fmt_length(p[0], &style, places, None), fmt_length(p[1], &style, places, None)]);
        }
        let (border, _) = drawable_area(&self.drawing, self.drawing.sheet(Some(&sheet))?)?;
        // Room for a heading of two lines over the table.
        let at = origin.at.unwrap_or([border[0] + 8.0, border[3] - 8.0 - 4.5 * style.text_h]);
        let id = format!("ot_{view_id}_{}", ent.id);
        let mut made_from = map! {"kind": "outline", "view": view_id, "feature": ent.id, "sig": signature_of(&view, &ent.id), "stations": stations, "origin_x": origin.x, "origin_y": origin.y};
        if let Some(title) = origin.title.as_ref().filter(|t| !t.is_empty()) {
            made_from.insert("title".into(), json!(title));
        }
        let title = origin.heading(&format!("OUTLINE {}", ent.id), view_id);
        self.snapshot();
        let items = &mut self.drawing.sheet_mut(Some(&sheet))?.items;
        items.retain(|i| !owned(i, &id));
        items.push(map! {"id": id, "type": "table", "rows": rows, "x": at[0], "y": at[1], "grid": "full", "title": title, "align": ["center", "right", "right"], "live": made_from});
        let small = style.text_h * 0.8;
        let on_sheet: Vec<Pt> = points.iter().map(|p| view.to_sheet(*p)).collect();
        for (n, &q) in on_sheet.iter().enumerate() {
            // Each number stands off the outline on the side away from the material.
            let (before, after) = (on_sheet[n.saturating_sub(1)], on_sheet[(n + 1).min(on_sheet.len() - 1)]);
            let tangent = if g::dist(after, before) > 1e-9 { g::unit(g::sub(after, before)) } else { [1.0, 0.0] };
            let mut away = g::perp(tangent);
            if view.on_material(g::add(q, away)) && !view.on_material(g::sub(q, away)) {
                away = g::mul(away, -1.0);
            }
            let spot = g::add(q, g::mul(away, 2.6 + small / 2.0));
            items.push(map! {"id": format!("{id}_{}", n + 1), "type": "note", "text": (n + 1).to_string(), "x": round_nd(spot[0], 3), "y": round_nd(spot[1], 3), "height": small, "anchor": "center"});
        }
        self.changed();
        self.settle_notes()?;
        Ok(map! {"id": id, "stations": points.len(), "note": FOLLOWS})
    }

    /// Tags every hole seen as a circle in a view and lists their positions and sizes in a table.
    pub fn add_hole_table(&mut self, view_id: &str, origin: &Origin, decimals: Option<i64>) -> Result<Map> {
        let sheet = self.drawing.find_view(view_id)?.0.id.clone();
        let view = self.view(view_id)?;
        let style = self.drawing.style.clone();
        let pen = self.kit.pen(&style);
        // (a size in a column of decimals is a decimal too: ⌀1.000, not ⌀1)
        let decimal = self.kit.pen(&Style { fraction: 0, ..style.clone() });
        // (and in inches with as many places as the positions beside it, unless it has more: ⌀.5156)
        let level = self.kit.pen(&Style { fraction: 0, decimals: decimals.map(|d| d as u32).filter(|_| style.units == Units::Inch).or(style.decimals), ..style.clone() });
        let round = |hole: &Hole| decimals.is_some_and(|d| (hole.diameter / 25.4 - round_nd(hole.diameter / 25.4, d as i32)).abs() < 1e-6);
        let from = self.origin(&view, origin)?;
        let mut groups: IndexMap<String, Vec<&Hole>> = IndexMap::new();
        for hole in view.features().holes.iter().filter(|h| (dot(h.direction, view.camera.eye).abs() - 1.0).abs() < 1e-6) {
            groups.entry(size_text(hole, &view, if round(hole) { &level } else { &decimal })?).or_default().push(hole);
        }
        if groups.is_empty() {
            refuse!("View {view_id} shows no holes as circles. Use the view that looks along the holes.");
        }
        groups.sort_by(|size, a, other, b| order(&a[0].diameter, &b[0].diameter).then_with(|| size.cmp(other)));
        let mut rows = vec![["HOLE", "X", "Y", "SIZE"].map(String::from)];
        let mut tags = vec![];
        let shown = |value: f64| fmt_length(value, &style, decimals.map(|d| d as u32), decimals.map(|_| true));
        for (n, (size, holes)) in groups.iter_mut().enumerate() {
            let place = |h: &&Hole| view.geom.whole().project(h.entry).map(|c| round_nd(c, 3));
            holes.sort_by(|a, b| order(&place(a), &place(b)));
            for (k, hole) in holes.iter().enumerate() {
                let tag = format!("{}{}", LETTERS[n % LETTERS.len()] as char, k + 1);
                let center = view.geom.whole().project(hole.entry);
                let p = g::sub(view.geom.whole().true_point(center), from);
                rows.push([tag.clone(), shown(p[0]), shown(p[1]), if k == 0 { size.clone() } else { "\"".into() }]);
                let mouths = [hole.cbore.as_ref().map(|c| c.diameter), hole.csk.as_ref().map(|c| c.diameter)];
                let widest = mouths.into_iter().flatten().fold(hole.diameter, f64::max);
                tags.push((tag, view.to_sheet(center), widest / 2.0 * view.scale));
            }
        }
        let (border, title_block) = drawable_area(&self.drawing, self.drawing.sheet(Some(&sheet))?)?;
        let at = origin.at.unwrap_or([border[0] + 8.0, border[3] - 8.0]);
        let id = format!("ht_{view_id}");
        let mut made_from = map! {"kind": "holes", "view": view_id, "origin_x": origin.x, "origin_y": origin.y};
        if let Some(decimals) = decimals {
            made_from.insert("decimals".into(), json!(decimals));
        }
        if let Some(title) = origin.title.as_ref().filter(|t| !t.is_empty()) {
            made_from.insert("title".into(), json!(title));
        }
        self.snapshot();
        let items = &mut self.drawing.sheet_mut(Some(&sheet))?.items;
        items.retain(|i| !owned(i, &id));
        items.push(map! {"id": id, "type": "table", "rows": rows, "x": at[0], "y": at[1], "grid": "full", "title": origin.heading("HOLE TABLE", view_id), "align": ["center", "right", "right", "left"], "live": made_from});
        let small = style.text_h * 0.8;
        for (tag, center, radius) in &tags {
            let block = TextBlock::new(&[Line::Text(vec![Fragment::text(tag.as_str())])], small, BlockStyle::default(), &pen.lettering);
            // Beside the hole on a diagonal, wherever the tag touches no part line; up to the right when it does everywhere.
            let spots = [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]].map(|[sx, sy]| {
                let reach = radius * 0.72 + 1.0;
                [center[0] + sx * reach - if sx < 0.0 { block.width } else { 0.0 }, center[1] + sy * reach + if sy > 0.0 { block.height } else { 0.0 }]
            });
            let clear = |[x, y]: &Pt| view.layout().part.poly_hits(&g::box_poly([x - 0.4, y - block.height - 0.4, x + block.width + 0.4, y + 0.4])).is_empty();
            let spot = spots.iter().find(|s| clear(s)).unwrap_or(&spots[0]);
            items.push(map! {"id": format!("{id}_{tag}"), "type": "note", "text": tag, "x": round_nd(spot[0], 3), "y": round_nd(spot[1], 3), "height": small, "anchor": "top_left"});
        }
        self.changed();
        self.stand_hole_table(&sheet, &id, origin.at.is_none(), border, title_block)?;
        self.settle_notes()?;
        Ok(map! {"id": id, "holes": tags.len(), "groups": groups.len(), "note": format!("Positions are measured in this view from the chosen origin. {FOLLOWS}")})
    }

    fn stand_hole_table(&mut self, sheet: &str, id: &str, free: bool, border: g::Box2, title_block: g::Box2) -> Result<()> {
        let layout = self.layout(Some(sheet))?;
        let Some(own) = layout.find(id).and_then(|p| p.bounds()) else { return Ok(()) };
        let Some(top) = self.drawing.sheet(Some(sheet))?.item(id).map(|t| number(t, "y")).transpose()? else { return Ok(()) };
        let stand = |doc: &mut Document, x: Option<f64>, y: f64| {
            if let Some(table) = doc.item_mut(sheet, id) {
                if let Some(x) = x {
                    table.insert("x".into(), json!(round_nd(x, 3)));
                }
                table.insert("y".into(), json!(round_nd(y, 3)));
            }
            doc.changed();
        };
        if !free {
            // Placed by x and y, which give the table's top edge: a heading that would stand over the border takes the
            // table down with it.
            if own[3] > border[3] - 1.0 {
                stand(self, None, top - (own[3] - border[3] + 2.0));
            }
            return Ok(());
        }
        // A place of its own: clear of the views, the title block and what is already lettered.
        let (wide, tall) = (own[2] - own[0], own[3] - own[1]);
        let head = (own[3] - top).max(0.0); // the heading stands above the table's top edge
        stand(self, None, border[3] - 8.0 - head); // on the sheet with its heading, whatever else follows
        let others = layout.placed.iter().filter(|p| !p.id.starts_with(id) && p.kind != "view_label").filter_map(|p| p.bounds());
        let taken: Vec<g::Box2> = layout.views.values().map(|v| v.bbox()).chain([title_block]).chain(others).collect();
        let (left, right, top, low) = (border[0] + 8.0, border[2] - 8.0 - wide, border[3] - 8.0, border[1] + 8.0 + tall);
        let corners = [[left, top], [right, top], [left, low], [right, title_block[3] + 8.0 + tall]];
        let between = (0..=6).rev().flat_map(|j| (0..7).map(move |i| [left + (right - left) * f64::from(i) / 6.0, low + (top - low) * f64::from(j) / 6.0]));
        let clear = |[x, y]: &Pt| {
            let trial = [x - 2.0, y - tall - 2.0, x + wide + 2.0, y + 2.0];
            g::box_inside(trial, border, 2.0) && !taken.iter().any(|t| g::box_overlap(trial, *t, 3.0))
        };
        if let Some([x, y]) = corners.into_iter().chain(between).find(clear) {
            stand(self, Some(x), y - head);
        }
        Ok(())
    }
}

/// The texts of a list of rows; None when it is something else.
fn cells(rows: &Value) -> Option<Vec<Vec<String>>> {
    rows.as_array()?.iter().map(|row| Some(row.as_array()?.iter().map(text).collect())).collect()
}

fn whole_spans(spans: &Value) -> Option<Vec<[i64; 3]>> {
    let one = |span: &Value| Some([int(span.get(0)?).ok()?, int(span.get(1)?).ok()?, int(span.get(2)?).ok()?]);
    spans.as_array()?.iter().map(one).collect()
}

/// The point so far along a polyline.
fn point_along(poly: &[Pt], want: f64) -> Pt {
    let mut run = 0.0;
    for pair in poly.windows(2) {
        let step = g::dist(pair[0], pair[1]);
        if run + step >= want - 1e-9 && step > 0.0 {
            return g::lerp(pair[0], pair[1], ((want - run) / step).clamp(0.0, 1.0));
        }
        run += step;
    }
    poly[poly.len() - 1]
}

/// The widths of a table's columns made to fill another width.
pub(crate) fn fit_columns(table: &mut Map, width: f64) -> Result<()> {
    let widths: Vec<f64> = match table.get("col_widths") {
        Some(Value::Array(widths)) => widths.iter().map(dimension_sheet::value::float).collect::<std::result::Result<_, _>>()?,
        _ => return Ok(()),
    };
    let total = sum(widths.iter().copied());
    if total > 1e-6 {
        table.insert("col_widths".into(), json!(widths.iter().map(|w| round_nd(w * (width / total), 3)).collect::<Vec<_>>()));
    }
    Ok(())
}
