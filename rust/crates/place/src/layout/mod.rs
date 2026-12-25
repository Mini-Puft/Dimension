//! The placement engine: turns stored annotations into lines, arrows and text on the sheet.
//!
//! Placement knows the part. Dimension lines go outside the view outline, extension lines start at the feature, stacked
//! dimensions are ordered so nothing crosses, leaders get a horizontal shoulder and a sensible angle, radial leaders run
//! through the arc centre and land on the arc, and text is kept clear of part lines, other annotations and neighbouring
//! views.

mod anchor;
mod angular;
mod apart;
mod clear_start;
mod conflicts;
mod fixed;
mod give_way;
mod leader;
mod leader_item;
mod linear;
mod linear_shape;
mod marks;
mod ordinate;
mod surface;
mod symbol;
mod table;
mod threads;
mod value_text;

use std::collections::HashMap;
use std::sync::Arc;

use dimension_geom::geom2d::{self as g, Box2, Pt, SegGrid};
use dimension_geom::model::Model;
use dimension_geom::num;
use dimension_sheet::drawing::{Drawing, Sheet, item_id};
use dimension_sheet::placed::{Placed, Role, Unresolved};
use dimension_sheet::style::Style;
use dimension_sheet::value::{Fault, text, truthy};
use dimension_sheet::{Error, Map, Result};
use indexmap::IndexMap;

pub use apart::{Near, Pair, stands_on};
pub use conflicts::SegCheck;
pub use fixed::Axis;
pub use give_way::longest_leader;
pub use leader_item::Way;
pub use surface::EdgeFrame;
pub use threads::{Shows, Tapped, shows_thread};

use crate::arrange::drawable_area;
use crate::item::{given, group, kind, on, said};
use crate::pen::{Pen, Resources};
use crate::view::ViewRT;
use linear::Stacked;

const LINEAR_TYPES: [&str; 2] = ["linear", "ordinate"];
const LEADER_TYPES: [&str; 10] = ["envelope", "diameter", "radius", "hole_callout", "leader_note", "chamfer", "thread", "datum_target", "weld", "balloon"];
const FIXED_TYPES: [&str; 7] = ["centermark", "centerline", "bolt_circle", "chain_line", "symmetry", "drf", "level"];

/// Why an item cannot be placed.
#[derive(Debug, Clone, PartialEq)]
pub enum PlaceError {
    /// Its feature is not in its view: the item is left out of the drawing and named among the problems.
    Unresolved(String),
    /// Something in the item cannot be used at all.
    Other(Error),
}

impl std::fmt::Display for PlaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlaceError::Unresolved(why) => f.write_str(why),
            PlaceError::Other(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for PlaceError {}

impl From<Unresolved> for PlaceError {
    fn from(e: Unresolved) -> Self {
        PlaceError::Unresolved(e.0)
    }
}

impl From<Error> for PlaceError {
    fn from(e: Error) -> Self {
        PlaceError::Other(e)
    }
}

impl From<Fault> for PlaceError {
    fn from(e: Fault) -> Self {
        PlaceError::Other(e.into())
    }
}

impl From<PlaceError> for Error {
    fn from(e: PlaceError) -> Self {
        match e {
            PlaceError::Unresolved(why) => Error(why),
            PlaceError::Other(e) => e,
        }
    }
}

pub(crate) type Attempt<T> = std::result::Result<T, PlaceError>;

fn unresolved<T>(why: impl Into<String>) -> Attempt<T> {
    Err(PlaceError::Unresolved(why.into()))
}

/// What came of trying: None when the feature cannot be found. Anything else that is wrong is passed on.
fn resolved<T>(tried: Attempt<T>) -> Result<Option<T>> {
    match tried {
        Ok(found) => Ok(Some(found)),
        Err(PlaceError::Unresolved(_)) => Ok(None),
        Err(PlaceError::Other(e)) => Err(e),
    }
}

/// Something that could not be drawn, said to the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The view or item.
    pub id: String,
    pub message: String,
}

/// Which view a part line belongs to.
#[derive(Debug, Clone, PartialEq)]
pub struct PartTag {
    pub view: Arc<str>,
    /// Not a visible edge of the part: a hidden line, or a line of another part drawn over the view.
    pub hidden: bool,
}

/// Which item an annotation line belongs to, and what it is.
#[derive(Debug, Clone, PartialEq)]
pub struct AnnTag {
    pub item: Arc<str>,
    pub role: Role,
}

/// The room a placed text takes.
struct TextZone {
    item: Arc<str>,
    kind: String,
    outline: [Pt; 4],
    /// The lettering itself, with nothing round it.
    bare: [Pt; 4],
    bounds: Box2,
}

/// Everything on one sheet, placed.
pub struct Layout {
    /// The sheet as it was when this was worked out.
    pub sheet: Arc<Sheet>,
    pub border: Box2,
    pub title: Box2,
    pub views: IndexMap<String, ViewRT>,
    pub placed: Vec<Placed>,
    pub problems: Vec<Problem>,
    /// The drawn lines of all views.
    pub part: SegGrid<PartTag>,
    /// The lines of everything placed so far.
    pub ann: SegGrid<AnnTag>,
    texts: Vec<TextZone>,
    /// Each dimension the program stacked beside a view.
    stacked: IndexMap<String, Stacked>,
    /// The holes that a callout says are tapped.
    pub tapped: Vec<Tapped>,
    /// What stands under the name of a view that is repeated, or repeats another: where the rest of its dimensions are.
    referred: HashMap<String, String>,
    /// Leaders look through every direction and length, not only the usual ones.
    thorough: bool,
    pen: Pen,
}

impl Layout {
    pub fn new(drawing: &Drawing, sheet: &Sheet, model: Option<&Arc<Model>>, resources: &Resources) -> Result<Layout> {
        let (border, title) = drawable_area(drawing, sheet)?;
        let mut layout = Layout {
            sheet: Arc::new(sheet.clone()),
            border,
            title,
            views: IndexMap::new(),
            placed: Vec::new(),
            problems: Vec::new(),
            thorough: false,
            part: SegGrid::new(6.0),
            ann: SegGrid::new(6.0),
            texts: Vec::new(),
            stacked: IndexMap::new(),
            tapped: model.map_or_else(Vec::new, |model| threads::tapped_holes(drawing, model)),
            referred: marks::referred(drawing, sheet),
            pen: Pen::new(&drawing.style, resources),
        };
        if let Some(model) = model {
            for view in &sheet.views {
                match ViewRT::new(drawing, sheet, view, model) {
                    Ok(rt) => layout.add_view(rt),
                    // A view that cannot be built must not hide the others.
                    Err(e) => layout.problems.push(Problem { id: view.id.clone(), message: format!("View {} could not be drawn: {e}", view.id) }),
                }
            }
        }
        layout.run()?;
        Ok(layout)
    }

    fn add_view(&mut self, rt: ViewRT) {
        let name: Arc<str> = rt.id.as_str().into();
        let drawn = rt.lines();
        for (lines, hidden) in [(&drawn.visible, false), (&drawn.hidden, true)] {
            for line in lines {
                self.part.add_polyline(line, PartTag { view: name.clone(), hidden });
            }
        }
        for line in rt.overlay_lines().iter().flat_map(|o| &o.lines) {
            self.part.add_polyline(line, PartTag { view: name.clone(), hidden: true });
        }
        self.views.insert(rt.id.clone(), rt);
    }

    pub fn style(&self) -> &Style {
        &self.pen.style
    }

    pub fn pen(&self) -> &Pen {
        &self.pen
    }

    /// A placed item by its id.
    pub fn find(&self, id: &str) -> Option<&Placed> {
        self.placed.iter().find(|p| p.id == id)
    }

    // ------------------------------------------------------------------ driver
    fn run(&mut self) -> Result<()> {
        let sheet = self.sheet.clone();
        let items = &sheet.items;
        if let Some(model) = self.views.values().next().map(|rt| rt.model().clone()) {
            self.tapped.extend(self.threads_in_notes(&model));
        }
        self.view_marks()?;
        for kinds in [&["note", "table"][..], &FIXED_TYPES] {
            // Centre marks first, then lines of symmetry, then centre lines: each leaves out what is covered already.
            let turn = |item: &Map| ["centermark", "symmetry"].iter().position(|k| *k == kind(item)).unwrap_or(2);
            for now in 0..3 {
                for item in items.iter().filter(|i| kinds.contains(&kind(i)) && turn(i) == now) {
                    self.safely(item, Layout::place_fixed)?;
                }
            }
        }
        self.place_linear_all(items.iter().filter(|i| LINEAR_TYPES.contains(&kind(i))))?;
        // What the person placed by hand stays where it was put, so it goes down first: everything the program places
        // itself then keeps clear of it (a callout added earlier is not put where a later, hand-placed one stands).
        for by_hand in [true, false] {
            for item in items.iter().filter(|i| kind(i) == "angular" && on(i, "radius") == by_hand) {
                self.safely(item, |l, i| l.place_angular(i).map(Some))?;
            }
            for item in items.iter().filter(|i| placed_by_hand(i) == by_hand && goes_on_leader(i)) {
                self.safely(item, |l, i| l.place_leader_item(i).map(Some))?;
                if !by_hand {
                    self.make_room(item)?;
                    self.dimension_gives_way(item)?;
                }
            }
        }
        for item in items.iter().filter(|i| stands_on_its_own(i)) {
            self.safely(item, |l, i| l.place_symbol(i).map(Some))?;
            if !placed_by_hand(item) {
                self.make_room(item)?; // a symbol that had to go on a leader
                if kind(item) == "finish" {
                    self.finish_off_the_part(item)?; // ... and found no clean one: onto an extension line
                }
            }
        }
        self.settle_angles()?;
        self.settle_notes()?;
        self.settle_letters();
        self.names();
        // As the items stand in the file; what belongs to the views comes first.
        self.placed.sort_by_cached_key(|p| items.iter().rposition(|i| item_id(i) == p.id).map_or(0, |n| n + 1));
        Ok(())
    }

    fn safely(&mut self, item: &Map, place: impl FnOnce(&Layout, &Map) -> Attempt<Option<Placed>>) -> Result<()> {
        let tried = if on(item, "lost") {
            unresolved(said(item, "lost_reason").unwrap_or("its feature is no longer in the model".into()))
        } else if let Some(view) = said(item, "view").filter(|v| !self.views.contains_key(v)) {
            unresolved(format!("view {view} does not exist"))
        } else {
            place(self, item)
        };
        match tried {
            Ok(Some(placed)) => self.register(placed),
            Ok(None) => {}
            Err(PlaceError::Unresolved(why)) => self.not_drawn(item, &why),
            Err(PlaceError::Other(e)) => return Err(e),
        }
        Ok(())
    }

    fn not_drawn(&mut self, item: &Map, why: &str) {
        let id = item_id(item);
        self.problems.push(Problem { id: id.into(), message: format!("{id} is not drawn: {why}.") });
    }

    /// Places a callout or symbol the way its kind asks for.
    fn place_attached(&self, item: &Map) -> Attempt<Placed> {
        if goes_on_leader(item) { self.place_leader_item(item) } else { self.place_symbol(item) }
    }

    /// Adds what was placed, so that whatever comes later keeps clear of it.
    fn register(&mut self, mut placed: Placed) {
        let sheet = self.sheet.clone();
        let item = sheet.item(&placed.id);
        if let (Some(first), Some(item)) = (placed.texts.first(), item)
            && on(item, "not_to_scale")
        {
            // A heavy line under the value: this dimension is not drawn to scale.
            let drop = -0.3 * first.block.h;
            let line = vec![first.at([0.0, drop]), first.at([first.block.width, drop])];
            placed.lines.push((line, Role::Thick));
        }
        if let Some(item) = item.filter(|i| placed.kind == "linear" && !placed.arrows.is_empty() && on(i, "origin")) {
            self.mark_origin(&mut placed, item);
        }
        let name: Arc<str> = placed.id.as_str().into();
        for (line, role) in &placed.lines {
            self.ann.add_polyline(line, AnnTag { item: name.clone(), role: *role });
        }
        for t in &placed.texts {
            let outline = t.polygon(0.6);
            self.texts.push(TextZone { item: name.clone(), kind: placed.kind.clone(), outline, bare: t.polygon(0.0), bounds: g::box_of(&outline) });
        }
        self.placed.push(placed);
    }

    /// Dimension origin: a small circle replaces the arrowhead at the end measured from.
    fn mark_origin(&self, placed: &mut Placed, item: &Map) {
        let Some(rt) = self.view_named(placed.view.as_deref()) else { return };
        let Ok(start) = self.item_anchor(rt, item, "a", None) else { return };
        let d = g::unit(placed.arrows[0].1);
        if let Some(i) = num::min_by(0..placed.arrows.len(), |&i| g::dot(g::sub(placed.arrows[i].0, start), d).abs()) {
            let (tip, _) = placed.arrows.remove(i);
            placed.lines.push((g::arc_points(tip, 0.9, 0.0, 360.0, 30.0), Role::Dim));
        }
    }

    /// Takes an item out again and hands it back.
    fn unregister(&mut self, id: &str) -> Option<Placed> {
        self.ann.remove(|tag| *tag.item == *id);
        self.texts.retain(|t| *t.item != *id);
        let at = self.placed.iter().position(|p| p.id == id)?;
        Some(self.placed.remove(at))
    }

    /// The view an item belongs to.
    fn view_of(&self, item: &Map) -> Attempt<&ViewRT> {
        match self.views.get(&said(item, "view").unwrap_or_default()) {
            Some(rt) => Ok(rt),
            None => unresolved(format!("view {} does not exist", item.get("view").map_or("None".into(), text))),
        }
    }

    /// The view something placed belongs to.
    fn view_named(&self, name: Option<&str>) -> Option<&ViewRT> {
        self.views.get(name.unwrap_or(""))
    }
}

/// The person has given the angle and the length of its leader.
fn placed_by_hand(item: &Map) -> bool {
    given(item, "angle").is_some() && given(item, "length").is_some()
}

fn goes_on_leader(item: &Map) -> bool {
    let kind = kind(item);
    let leader = item.get("leader").map_or(kind == "gdt", truthy);
    LEADER_TYPES.contains(&kind) || (matches!(kind, "gdt" | "finish" | "datum") && on(item, "target") && leader)
}

/// A symbol that stands on a surface, hangs from a dimension or stands free.
fn stands_on_its_own(item: &Map) -> bool {
    match kind(item) {
        "datum" => !(on(item, "leader") && on(item, "target")),
        "finish" => !on(item, "leader"),
        "gdt" => !on(item, "target") && !on(item, "on"),
        _ => false,
    }
}

/// The target of an item, when it names a feature and leaves the place on it to the program. A tolerance frame or a texture
/// symbol is for a surface: at the end of its line, a corner, it would not say which of two surfaces it means.
fn whole_feature(item: &Map) -> Option<&Map> {
    let corner = |at: &str| matches!(kind(item), "gdt" | "finish") && ["start", "end"].contains(&at);
    group(item, "target").filter(|target| target.contains_key("ref") && (anchor::place_word(target) == "auto" || corner(anchor::place_word(target))))
}
