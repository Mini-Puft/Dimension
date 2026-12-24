//! Review marks on the open drawing: making them, answering them, and saying what they are about.

use std::collections::BTreeSet;

use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_geom::num::round_nd;
use dimension_sheet::value::{int, quoted};
use indexmap::{IndexMap, IndexSet};
use serde_json::{Value, json};

use crate::marks::{Drawn, Entry, Kind, Mark, Rule, Shape, Status, Who, items_taken, layout_boxes, layout_extents, view_under, views_taken, where_in_view};
use crate::values::{corners, kind, map, point, word, words};
use crate::{DraftError, Document, Map, Result, refuse};

/// What to change of a mark, or to add to what was said about it.
#[derive(Debug, Clone, Default)]
pub struct MarkEdit<'a> {
    pub note: Option<&'a str>,
    /// open, question or done
    pub status: Option<&'a str>,
    pub say: Option<(Who, &'a str)>,
}

fn by_id(boxes: &IndexMap<String, Box2>) -> impl Iterator<Item = (&str, Box2)> {
    boxes.iter().map(|(id, b)| (id.as_str(), *b))
}

impl Document {
    /// The review marks of the drawing.
    pub fn marks(&self) -> Result<Vec<Mark>> {
        self.drawing.markups.iter().map(Mark::read).collect()
    }

    pub fn mark(&self, number: impl Into<Value>) -> Result<Mark> {
        Mark::read(&self.drawing.markups[self.drawing.locate_markup(&number.into())?])
    }

    /// Where everything on a sheet is drawn, in sheet mm.
    pub fn boxes(&mut self, sheet: Option<&str>) -> Result<Drawn> {
        Ok(layout_boxes(&*self.layout(sheet)?))
    }

    /// The view that clicked or taken items belong to; when they do not agree, the one the mark lies on.
    fn view_of(&self, sheet: &str, items: &[String], bounds: Box2, views: &IndexMap<String, Box2>) -> Result<Option<String>> {
        let sheet = self.drawing.sheet(Some(sheet))?;
        let of = |id: &String| if views.contains_key(id) { Some(id.clone()) } else { sheet.item(id)?.get("view")?.as_str().map(String::from) };
        let on: BTreeSet<String> = items.iter().filter_map(of).collect();
        Ok(if on.len() == 1 { on.into_iter().next() } else { view_under(bounds, by_id(views)).map(String::from) })
    }

    /// What a box or a circle dragged on a sheet marks, by its rule. Either way a view it holds whole is taken too. A
    /// shape that takes nothing marks a place on the view it lies on, or on the paper. Nothing is stored yet.
    pub fn mark_for_shape(&mut self, sheet: Option<&str>, rule: Rule, shape: Shape) -> Result<Mark> {
        let sheet = self.drawing.sheet(sheet)?.id.clone();
        let layout = self.layout(Some(&sheet))?;
        let views = layout_boxes(&layout).views;
        let extents = layout_extents(&layout);
        let taken = items_taken(&shape, extents.iter().map(|(id, e)| (id.as_str(), e)), rule);
        // What a view draws for itself (its label, a cutting line, a detail circle: 'V5.label' ...) is not an item of
        // the drawing. Taking one of those says which view is meant, no more.
        let on = self.drawing.sheet(Some(&sheet))?;
        let mut items: Vec<String> = taken.iter().filter(|id| on.item(id).is_some()).cloned().collect();
        items.extend(views_taken(&shape, by_id(&views)));
        let mut view = self.view_of(&sheet, &items, shape.bounds(), &views)?;
        if items.is_empty() {
            let owner = |id: &String| id.split('.').next().filter(|v| views.contains_key(*v)).map(String::from);
            view = taken.iter().find_map(owner).or(view);
        }
        let kind = if items.is_empty() { Kind::Area } else { shape.kind() };
        Ok(Mark { sheet, kind, shape: Some((shape, rule)), bounds: Some(shape.bounds()), items, view, ..Mark::default() })
    }

    /// The rule by its word in a file or a tool call.
    pub fn mark_rule(word: &str) -> Result<Rule> {
        Rule::from_key(word).ok_or_else(|| DraftError(format!("The rule is 'window' (inside only) or 'crossing' (everything touched); not {}.", quoted(word))))
    }

    /// Resizes or moves a box or circle mark: its items are found again by the mark's own rule.
    pub fn reshape_mark(&mut self, number: impl Into<Value>, shape: Shape) -> Result<Mark> {
        let mark = self.mark(number)?;
        let Some((was, rule)) = mark.shape else { refuse!("Review mark {} is not a box or a circle, so it cannot be resized.", mark.number) };
        let found = self.mark_for_shape(Some(&mark.sheet), rule, shape)?;
        if was.kind() != shape.kind() {
            refuse!("A box stays a box and a circle a circle: give corners for a box, centre and radius for a circle.");
        }
        self.snapshot();
        let changed = Mark { number: mark.number, note: mark.note, status: mark.status, thread: mark.thread, ..found };
        self.keep(&changed)?;
        self.reshaped_marks.insert(changed.number);
        Ok(changed)
    }

    /// Writes a mark back in its place in the drawing. The drawing itself, and so its layout, stays as it is.
    fn keep(&mut self, mark: &Mark) -> Result<()> {
        let at = self.drawing.locate_markup(&json!(mark.number))?;
        self.drawing.markups[at] = mark.to_map();
        self.dirty = true;
        Ok(())
    }

    /// A mark on items that were clicked one by one. `at` is where a view was clicked, when the mark is about a spot on a
    /// view and not about one annotation.
    pub fn mark_for_items(&mut self, sheet: Option<&str>, items: &[String], at: Option<Pt>) -> Result<Mark> {
        let sheet = self.drawing.sheet(sheet)?.id.clone();
        let drawn = self.boxes(Some(&sheet))?;
        let of_item = |id: &String| drawn.shown.get(id).filter(|_| !drawn.views.contains_key(id)).copied();
        let known: Vec<String> = items.iter().filter(|id| of_item(id).is_some() || drawn.views.contains_key(*id)).cloned().collect::<IndexSet<_>>().into_iter().collect();
        let Some(first) = known.first() else { refuse!("Nothing with that id is drawn on this sheet.") };
        let around = known.iter().filter_map(of_item).reduce(g::box_union);
        let bounds = match (around, at) {
            (Some(around), _) => around,
            (None, Some([x, y])) => [x - 4.0, y - 4.0, x + 4.0, y + 4.0],
            (None, None) => drawn.views[first],
        };
        let bounds = bounds.map(|c| round_nd(c, 2));
        let view = self.view_of(&sheet, &known, bounds, &drawn.views)?;
        Ok(Mark { sheet, kind: Kind::Items, bounds: Some(bounds), items: known, view, ..Mark::default() })
    }

    /// Stores a mark with its note and gives it its number.
    pub fn add_mark(&mut self, mark: Mark, note: &str) -> Result<Mark> {
        let note = note.trim();
        if note.is_empty() {
            refuse!("A review mark needs a note saying what should change.");
        }
        self.drawing.sheet(Some(mark.sheet.as_str()).filter(|s| !s.is_empty()))?;
        self.snapshot();
        let last = self.drawing.counters.get("markup").and_then(|n| int(n).ok()).and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
        let number = self.marks()?.iter().map(|m| m.number).fold(last, u32::max) + 1;
        self.drawing.counters.insert("markup".into(), json!(number));
        let made = Mark { number, note: note.into(), status: Status::Open, thread: vec![], ..mark };
        self.drawing.markups.push(made.to_map());
        self.dirty = true;
        Ok(made)
    }

    /// Changes a mark's note or status, or adds to what was said about it.
    pub fn edit_mark(&mut self, number: impl Into<Value>, edit: &MarkEdit) -> Result<Mark> {
        let mut mark = self.mark(number)?;
        let status = match edit.status.map(|s| Status::from_key(s).ok_or(s)).transpose() {
            Ok(status) => status,
            Err(other) => refuse!("A review mark is {}; not {}.", Status::ALL.map(Status::key).join(", "), quoted(other)),
        };
        if edit.say.is_some_and(|(_, said)| said.trim().is_empty()) {
            refuse!("Say something: the text is empty.");
        }
        if edit.note.is_some_and(|note| note.trim().is_empty()) {
            refuse!("A review mark needs a note. Delete the mark to take it away.");
        }
        self.snapshot();
        if let Some(note) = edit.note {
            mark.note = note.trim().into();
        }
        if let Some((who, said)) = edit.say {
            mark.thread.push(Entry::new(who, said));
        }
        mark.status = status.unwrap_or(mark.status);
        self.keep(&mark)?;
        Ok(mark)
    }

    pub fn delete_mark(&mut self, number: impl Into<Value>) -> Result<u32> {
        let number = self.mark(number)?.number;
        self.snapshot();
        self.drop_marks(&[number]);
        Ok(number)
    }

    /// Takes off the marks of one status (done, open or question), or all of them.
    pub fn clear_marks(&mut self, status: &str) -> Result<Vec<u32>> {
        let wanted = Status::from_key(status);
        if wanted.is_none() && status != "all" {
            refuse!("Clear the marks that are 'done' (the default), 'open', 'question', or 'all'.");
        }
        let gone: Vec<u32> = self.marks()?.iter().filter(|m| wanted.is_none_or(|s| m.status == s)).map(|m| m.number).collect();
        if !gone.is_empty() {
            self.snapshot();
            self.drop_marks(&gone);
        }
        Ok(gone)
    }

    fn drop_marks(&mut self, gone: &[u32]) {
        self.drawing.markups.retain(|m| !gone.contains(&crate::marks::number(m)));
        self.dropped_marks.extend(gone);
        self.dirty = true;
    }

    /// A mark as the agent needs it: the note, what was said, the items as they are now, and where it is.
    pub fn describe_mark(&mut self, mark: &Mark) -> Result<Map> {
        let stored = mark.to_map();
        let mut out = map! {
            "number": mark.number, "status": mark.status.key(), "note": mark.note, "thread": stored["thread"], "sheet": mark.sheet, "kind": mark.kind.key(),
            "view": mark.view, "shape": mark.drawn_as()
        };
        if let Some((shape, rule)) = &mark.shape {
            let took = match rule {
                Rule::Window => "took only the items lying entirely inside it",
                Rule::Crossing => "took every item it touches",
            };
            let none = if mark.items.is_empty() { "; it took none, so it marks a place" } else { "" };
            out.insert("rule".into(), json!(format!("{}: the {} {took}{none}", rule.key(), shape.word())));
            if let Shape::Circle { radius, .. } = shape {
                out.insert("radius".into(), json!(round_nd(*radius, 1)));
            }
        }
        let drawn = self.drawing.sheet(Some(&mark.sheet)).map(|s| s.id.clone()).map_err(DraftError::from).and_then(|id| Ok((self.boxes(Some(&id))?, id)));
        let Ok((drawn, sheet)) = drawn else {
            out.insert("items".into(), json!(mark.items.iter().map(|i| json!({"id": i, "gone": true})).collect::<Vec<_>>()));
            out.insert("problem".into(), json!(format!("Sheet {} is no longer in the drawing.", mark.sheet)));
            return Ok(out);
        };
        let mut rows = vec![];
        for id in &mark.items {
            let on = self.drawing.sheet(Some(&sheet))?;
            if let (Some(bounds), Some(view)) = (drawn.views.get(id), on.view(id)) {
                let kind = if view.kind == "standard" { "" } else { &view.kind };
                rows.push(map! {"id": id, "kind": "view", "text": words([kind, &view.direction, "view", &view.label]), "box": corners(*bounds, 1)});
            } else if on.item(id).is_some() {
                let seen = self.describe_item(&sheet, id)?;
                let mut row = map! {"id": id, "kind": kind(&seen), "text": word(&seen, "text")};
                for key in ["view", "box"] {
                    if let Some(value) = seen.get(key).filter(|v| !v.is_null()) {
                        row.insert(key.into(), value.clone());
                    }
                }
                rows.push(row);
            } else {
                rows.push(map! {"id": id, "gone": true});
            }
        }
        out.insert("items".into(), json!(rows));
        let outlines = mark.outlines(&drawn.shown);
        let bounds = if outlines.is_empty() { mark.bounds.unwrap_or_default() } else { g::box_of(outlines.iter().flatten()) };
        let center = g::box_center(bounds);
        out.insert("box".into(), corners(bounds, 1));
        out.insert("centre".into(), point(center, 1));
        if let Some(view) = self.layout(Some(&sheet))?.views.get(mark.view.as_deref().unwrap_or("")) {
            let [u, v] = view.from_sheet(center);
            out.insert("in_view".into(), json!({"view": mark.view, "where": where_in_view(center, view.bbox()), "point": format!("@{u:.2},{v:.2}")}));
        }
        Ok(out)
    }
}
