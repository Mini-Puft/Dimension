//! Review mark-up: the marks a person makes on a finished drawing, and the notes that go with them.
//!
//! A mark is a box or circle dragged over something, or a click on an item, with a note saying what should change.
//! Marks are kept in the drawing file itself and are never part of the drawing proper: no export shows them unless it is
//! asked to, and the rule check does not see them. Everything here is plain geometry and data, so it can be tested
//! without a window.

mod shape;
mod tags;
mod taking;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use dimension_geom::geom2d::{self as g, Box2, Pt};
use dimension_sheet::value::{Fault, float, int, text, truthy};
use serde_json::{Value, json};

use crate::values::{given, map};
use crate::{DraftError, Map, Result};

pub use shape::{CIRCLE_POINTS, CLICK_MM, Handle, LEAST_MM, Shape, drag_rule, is_click};
pub use tags::{Boxes, TAG_R, TAG_SLACK, TagRow, draw_marks, mark_at, place_tags, tag_at};
pub use taking::{Drawn, Extent, items_taken, layout_boxes, layout_extents, view_under, views_taken, where_in_view};

/// A word of the drawing file for each member, and back.
macro_rules! file_words {
    ($name:ident { $($member:ident = $word:literal),+ }) => {
        impl $name {
            pub const ALL: [Self; [$($word),+].len()] = [$(Self::$member),+];

            /// As the drawing file has it.
            pub fn key(self) -> &'static str {
                match self { $(Self::$member => $word),+ }
            }

            pub fn from_key(key: &str) -> Option<Self> {
                Self::ALL.into_iter().find(|one| one.key() == key)
            }
        }
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Status {
    /// To be done.
    #[default]
    Open,
    /// The agent asked something back.
    Question,
    Done,
}
file_words!(Status { Open = "open", Question = "question", Done = "done" });

impl Status {
    pub fn colour(self) -> [u8; 3] {
        match self {
            Status::Open => [208, 32, 32],
            Status::Question => [214, 132, 0],
            Status::Done => [30, 140, 66],
        }
    }

    /// As a person reads it.
    pub fn word(self) -> &'static str {
        match self {
            Status::Open => "Open",
            Status::Question => "Question",
            Status::Done => "Done",
        }
    }
}

/// How a dragged shape takes its items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Rule {
    /// Only what lies entirely inside.
    #[default]
    Window,
    /// Everything it touches.
    Crossing,
}
file_words!(Rule { Window = "window", Crossing = "crossing" });

impl Rule {
    pub fn words(self) -> &'static str {
        match self {
            Rule::Window => "inside only",
            Rule::Crossing => "everything touched",
        }
    }

    #[must_use]
    pub fn other(self) -> Self {
        match self {
            Rule::Window => Rule::Crossing,
            Rule::Crossing => Rule::Window,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A dragged shape that took one or more items.
    Box,
    Circle,
    /// Items clicked one by one.
    Items,
    /// A shape that took no item: a place on the paper or on a view.
    #[default]
    Area,
    /// A freehand outline from an earlier version of the program: shown as it was drawn, not resizable.
    Loop,
}
file_words!(Kind { Box = "box", Circle = "circle", Items = "items", Area = "area", Loop = "loop" });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    User,
    Ai,
}
file_words!(Who { User = "user", Ai = "ai" });

impl FromStr for Who {
    type Err = DraftError;
    fn from_str(word: &str) -> Result<Self> {
        Who::from_key(word).ok_or_else(|| DraftError::new("An entry is by 'user' or 'ai'."))
    }
}

/// One thing said about a mark after it was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub who: Who,
    pub text: String,
    pub time: String,
}

impl Entry {
    /// Said now.
    pub fn new(who: Who, said: &str) -> Entry {
        Entry { who, text: said.trim().into(), time: now() }
    }
}

/// The time as marks carry it.
pub fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

/// One mark. In the drawing file it is a group of values: see [`Mark::to_map`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    /// 1, 2, 3 ... never used twice in one drawing; 0 while the mark is being made.
    pub number: u32,
    pub sheet: String,
    pub kind: Kind,
    /// The dragged box or circle, with the rule by which it takes items.
    pub shape: Option<(Shape, Rule)>,
    /// The freehand outline of an old mark, which has no shape.
    pub freehand: Option<Vec<Pt>>,
    /// What the shape or the clicked items cover.
    pub bounds: Option<Box2>,
    /// The dimensions, callouts, notes, tables and views it refers to.
    pub items: Vec<String>,
    pub view: Option<String>,
    /// What the person wrote.
    pub note: String,
    pub status: Status,
    pub thread: Vec<Entry>,
}

/// The number of a mark as a file has it.
pub(crate) fn number(mark: &Map) -> u32 {
    mark.get("number").and_then(|n| int(n).ok()).and_then(|n| u32::try_from(n).ok()).unwrap_or(0)
}

fn numbers(values: &Value) -> std::result::Result<Vec<f64>, Fault> {
    values.as_array().ok_or(Fault::Shape)?.iter().map(float).collect()
}

macro_rules! damaged {
    ($($message:tt)*) => {
        return Err(Fault::Said(format!($($message)*)))
    };
}

impl Mark {
    /// One mark as read from a file, put into shape.
    pub fn read(data: &Map) -> Result<Mark> {
        Ok(Mark::parse(data)?)
    }

    fn parse(data: &Map) -> std::result::Result<Mark, Fault> {
        let has = |key: &str| data.get(key).filter(|v| !v.is_null());
        let word = |key: &str| data.get(key).and_then(given).map(text);
        let number = int(data.get("number").ok_or_else(|| Fault::Missing("number".into()))?)?;
        let kind = word("kind").map_or(Some(Kind::Area), |k| Kind::from_key(&k));
        let status = word("status").map_or(Some(Status::Open), |s| Status::from_key(&s));
        let (Ok(number), Some(kind), Some(status)) = (u32::try_from(number.max(0)), kind, status) else {
            damaged!("review mark {number} has an unknown kind or status");
        };
        if number < 1 {
            damaged!("review mark {number} has an unknown kind or status");
        }
        let shape = if matches!(kind, Kind::Box | Kind::Circle) || has("corners").is_some() || has("radius").is_some() {
            // A dragged box or circle: its own geometry, and the rule by which it takes items.
            let Ok(shape) = Shape::read(data.get("corners"), data.get("centre"), data.get("radius")) else {
                damaged!("review mark {number} is a box without corners or a circle without centre and radius");
            };
            let Some(rule) = word("rule").map_or(Some(Rule::Window), |r| Rule::from_key(&r)) else {
                damaged!("review mark {number} has an unknown rule");
            };
            Some((shape, rule))
        } else {
            None
        };
        // The outline is always the one the geometry gives; only an old freehand mark has one of its own.
        let freehand = match has("loop").filter(|_| shape.is_none()) {
            Some(Value::Array(points)) => {
                let read = |p: &Value| Ok::<_, Fault>([float(p.get(0).ok_or(Fault::Shape)?)?, float(p.get(1).ok_or(Fault::Shape)?)?]);
                Some(points.iter().map(read).collect::<std::result::Result<Vec<Pt>, Fault>>()?).filter(|l| l.len() >= 3)
            }
            Some(_) => return Err(Fault::Shape),
            None => None,
        };
        let bounds = match (shape, has("box")) {
            (Some((shape, _)), _) => Some(shape.bounds()),
            (None, Some(b)) => match Box2::try_from(numbers(b)?) {
                Ok(b) => Some(b),
                Err(_) => damaged!("review mark {number} has a box that is not four numbers"),
            },
            (None, None) => freehand.as_ref().map(|l| g::box_of(l).map(shape::cent)),
        };
        let list = |key: &str| data.get(key).and_then(Value::as_array).into_iter().flatten();
        let entry = |row: &Value| {
            let said = |key: &str| row.get(key).and_then(given).map(text).unwrap_or_default();
            Entry { who: Who::from_key(&said("who")).unwrap_or(Who::User), text: said("text"), time: said("time") }
        };
        Ok(Mark {
            number,
            sheet: word("sheet").unwrap_or_default(),
            kind,
            shape,
            freehand,
            bounds,
            items: list("items").map(text).collect(),
            view: word("view"),
            note: word("note").unwrap_or_default(),
            status,
            thread: list("thread").map(entry).collect(),
        })
    }

    /// The mark as the drawing file has it, its entries in the file's order.
    pub fn to_map(&self) -> Map {
        let mut out = map! {"number": self.number, "sheet": self.sheet, "kind": self.kind.key()};
        if let Some((shape, rule)) = &self.shape {
            out.insert("rule".into(), json!(rule.key()));
            match shape {
                Shape::Box(corners) => {
                    out.insert("corners".into(), json!(corners));
                }
                Shape::Circle { centre, radius } => {
                    out.insert("centre".into(), json!(centre));
                    out.insert("radius".into(), json!(radius));
                }
            }
        }
        let thread: Vec<Map> = self.thread.iter().map(|e| map! {"who": e.who.key(), "text": e.text, "time": e.time}).collect();
        out.extend(map! {
            "loop": self.outline(), "box": self.bounds, "items": self.items, "view": self.view, "note": self.note, "status": self.status.key(), "thread": thread
        });
        out
    }

    /// The outline that was drawn; None for a mark on clicked items.
    pub fn outline(&self) -> Option<Vec<Pt>> {
        self.shape.map(|(shape, _)| shape.outline()).or_else(|| self.freehand.clone())
    }

    /// How the mark was made, in one word: box, circle, loop (freehand, earlier versions) or items.
    pub fn drawn_as(&self) -> &'static str {
        match (&self.shape, &self.freehand) {
            (Some((shape, _)), _) => shape.word(),
            (None, Some(_)) => "loop",
            (None, None) => "items",
        }
    }

    /// The first line of the note that says something, cut to a length.
    pub fn first_line(&self, limit: usize) -> String {
        let line = self.note.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
        if line.chars().count() <= limit {
            return line.to_owned();
        }
        let cut: String = line.chars().take(limit.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    }

    /// The latest thing one side said on the mark, or nothing.
    pub fn last_from(&self, who: Who) -> &str {
        self.thread.iter().rev().find(|e| e.who == who).map_or("", |e| &e.text)
    }
}

/// One mark of a drawing file, put into shape; what is wrong with it is said as for the rest of the file.
pub(crate) fn clean(mark: &Map) -> std::result::Result<Map, String> {
    Mark::parse(mark).map(|mark| mark.to_map()).map_err(|fault| fault.sentence())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub open: usize,
    pub question: usize,
    pub done: usize,
}

pub fn counts<'a>(marks: impl IntoIterator<Item = &'a Mark>) -> Counts {
    let mut out = Counts::default();
    for mark in marks {
        match mark.status {
            Status::Open => out.open += 1,
            Status::Question => out.question += 1,
            Status::Done => out.done += 1,
        }
    }
    out
}

/// The s of more than one.
pub fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// One line for a status bar or a tool result, or nothing when there is nothing to say.
pub fn summary<'a>(marks: impl IntoIterator<Item = &'a Mark>) -> String {
    let n = counts(marks);
    let open = (n.open > 0).then(|| format!("{} review note{} open", n.open, plural(n.open)));
    let question = (n.question > 0).then(|| format!("{} awaiting an answer", n.question));
    let done = (n.done > 0).then(|| format!("{} done", n.done));
    [open, question, done].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// Brings together two copies of a drawing's marks that were changed apart: `mine` (this session, which replied to marks)
/// and `theirs` (the file on disk, where the person added marks or answers).
///
/// A mark that was resized or moved in the file is taken as the file has it, unless this session resized it itself
/// (`reshaped_here`: those numbers). Returns the marks, and the numbers that came from, or were changed by, the file.
pub fn merge(mine: &[Mark], theirs: &[Mark], reshaped_here: &BTreeSet<u32>) -> (Vec<Mark>, Vec<u32>) {
    let place = |m: &Mark| (m.kind, m.shape, m.freehand.clone(), m.bounds, m.items.clone(), m.view.clone());
    let mut out: BTreeMap<u32, Mark> = mine.iter().map(|m| (m.number, m.clone())).collect();
    let mut touched = vec![];
    for other in theirs {
        let Some(own) = out.get_mut(&other.number) else {
            out.insert(other.number, other.clone());
            touched.push(other.number);
            continue;
        };
        let before = own.clone();
        if !reshaped_here.contains(&other.number) {
            (own.kind, own.shape, own.freehand, own.bounds, own.items, own.view) = place(other);
        }
        own.note.clone_from(&other.note);
        let fresh: Vec<Entry> = other.thread.iter().filter(|e| !own.thread.contains(e)).cloned().collect();
        if !fresh.is_empty() {
            own.thread.extend(fresh.iter().cloned());
            own.thread.sort_by(|a, b| a.time.cmp(&b.time));
            // Whoever spoke last decides: the person's word makes the mark open again; the agent's reply or question
            // brings the status the agent gave it.
            if let Some(last) = own.thread.last().filter(|last| fresh.contains(last)) {
                own.status = if last.who == Who::User { Status::Open } else { other.status };
            }
        }
        if *own != before {
            touched.push(other.number);
        }
    }
    (out.into_values().collect(), touched)
}

/// The value of an entry that holds something.
fn filled(value: Option<&Value>) -> Option<&Value> {
    value.filter(|v| truthy(v))
}
