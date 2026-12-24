//! Recognise the machined features of a solid from its exact faces.
//!
//! Holes (with counterbore or spotface, countersink, depth, drill point, keyway), hole patterns (bolt circles, also
//! with unequal angles, and rectangular grids), outside diameters (also ones cut by flats or spline teeth), splines,
//! fillets and rounds, chamfers (flat and turned), straight and curved slots, sheet-metal bends, tapers, spherical
//! surfaces, rectangular cutouts and pockets, and sloping flat faces. Thread sizes are only hinted from the tap-drill
//! diameter, because a STEP file from Fusion carries no thread data.

mod find;
mod holes;
mod outside;

use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};

use crate::body::{Body, FaceKind, round4};
use crate::num::round_nd;
use crate::vec::Vec3;

/// A metric coarse thread: its pitch, tap drill and normal clearance hole.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetricThread {
    pub size: &'static str,
    pub pitch: f64,
    pub tap_drill: f64,
    pub clearance: f64,
}

const fn metric(size: &'static str, pitch: f64, tap_drill: f64, clearance: f64) -> MetricThread {
    MetricThread { size, pitch, tap_drill, clearance }
}

pub const METRIC_COARSE: [MetricThread; 14] = [
    metric("M1.6", 0.35, 1.25, 1.8),
    metric("M2", 0.4, 1.6, 2.4),
    metric("M2.5", 0.45, 2.05, 2.9),
    metric("M3", 0.5, 2.5, 3.4),
    metric("M4", 0.7, 3.3, 4.5),
    metric("M5", 0.8, 4.2, 5.5),
    metric("M6", 1.0, 5.0, 6.6),
    metric("M8", 1.25, 6.8, 9.0),
    metric("M10", 1.5, 8.5, 11.0),
    metric("M12", 1.75, 10.2, 13.5),
    metric("M14", 2.0, 12.0, 15.5),
    metric("M16", 2.0, 14.0, 17.5),
    metric("M20", 2.5, 17.5, 22.0),
    metric("M24", 3.0, 21.0, 26.0),
];

/// Unified inch threads: tap drill diameter in inches (the usual number, letter or fraction drill).
pub const UNIFIED: [(&str, f64); 13] = [
    ("#4-40 UNC", 0.0890),
    ("#6-32 UNC", 0.1065),
    ("#8-32 UNC", 0.1360),
    ("#10-24 UNC", 0.1495),
    ("#10-32 UNF", 0.1590),
    ("1/4-20 UNC", 0.2010),
    ("1/4-28 UNF", 0.2130),
    ("5/16-18 UNC", 0.2570),
    ("5/16-24 UNF", 0.2720),
    ("3/8-16 UNC", 0.3125),
    ("3/8-24 UNF", 0.3320),
    ("1/2-13 UNC", 0.4219),
    ("1/2-20 UNF", 0.4531),
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Counterbore {
    pub diameter: f64,
    pub depth: f64,
    /// Shallow, cut only to clean up the seat of a bolt head or washer. Written as `"kind": "spotface"`.
    #[serde(rename = "kind", serialize_with = "spotface_name", skip_serializing_if = "is_false")]
    pub spotface: bool,
}

fn spotface_name<S: Serializer>(_: &bool, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str("spotface")
}

fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Countersink {
    pub diameter: f64,
    pub angle: f64,
}

/// The keyway of a keyed bore.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Keyway {
    pub width: f64,
    pub depth: f64,
    pub bore_plus_keyway: f64,
    pub direction: Vec3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Bottom {
    Flat,
    Cone,
}

/// One stretch of a hole, measured from its entry.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HoleStep {
    /// Cylinder or cone.
    pub kind: FaceKind,
    pub from: f64,
    pub to: f64,
    pub d0: f64,
    pub d1: f64,
    /// The hole crosses another hole or a chamber just before this stretch.
    #[serde(skip_serializing_if = "is_false")]
    pub after_gap: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hole {
    pub id: String,
    pub diameter: f64,
    pub through: bool,
    /// Full-diameter depth of a blind hole.
    pub depth: Option<f64>,
    /// Axis point where the hole opens.
    pub entry: Vec3,
    /// From the entry into the part.
    pub direction: Vec3,
    /// Entry to far end along the axis.
    pub length: f64,
    pub cbore: Option<Counterbore>,
    pub csk: Option<Countersink>,
    /// Small chamfer on the rim.
    pub edge_break: Option<f64>,
    pub bottom: Option<Bottom>,
    pub steps: Vec<HoleStep>,
    pub faces: Vec<String>,
    pub thread_hint: Option<String>,
    pub clearance_hint: Option<String>,
    pub pattern: Option<String>,
    pub keyway: Option<Keyway>,
}

impl Hole {
    pub fn signature(&self) -> Value {
        json!({"kind": "hole", "entry": round4(self.entry), "direction": round4(self.direction), "diameter": round_nd(self.diameter, 4)})
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PatternKind {
    Single,
    Circular,
    Rectangular,
    Group,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pattern {
    pub id: String,
    pub holes: Vec<String>,
    pub count: usize,
    pub kind: PatternKind,
    pub bolt_circle: Option<f64>,
    pub center: Option<Vec3>,
    pub equally_spaced: bool,
    /// Circular, not equally spaced: where each hole sits on the circle, degrees.
    pub angles: Option<Vec<f64>>,
    pub angles_between: Option<Vec<f64>>,
    /// What the angles are measured from.
    pub angle_reference: Option<String>,
    /// Rectangular: holes along `directions[0]` and along `directions[1]`.
    pub columns: Option<usize>,
    pub rows: Option<usize>,
    /// Rectangular: spacing along `directions[0]` and along `directions[1]`.
    pub pitch: Option<[f64; 2]>,
    pub directions: Option<[Vec3; 2]>,
}

/// Flats cut into a diameter (spanner flats).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Flats {
    pub count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub across: Option<f64>,
    /// Distances from the axis, when the flats have no one size across.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub from_axis: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OutsideDiameter {
    pub id: String,
    pub diameter: f64,
    pub a0: Vec3,
    pub a1: Vec3,
    pub length: f64,
    pub axis: Vec3,
    pub faces: Vec<String>,
    /// The diameter is not a full round: the number of separate arcs left of it.
    pub pieces: Option<usize>,
    pub flats: Option<Flats>,
    /// "over the 6 teeth of SPL1" or "root of SPL1"
    pub spline: Option<String>,
}

impl OutsideDiameter {
    pub fn signature(&self) -> Value {
        json!({"kind": "od", "a0": round4(self.a0), "a1": round4(self.a1), "diameter": round_nd(self.diameter, 4)})
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fillet {
    pub id: String,
    pub radius: f64,
    pub concave: bool,
    pub count: usize,
    pub faces: Vec<String>,
    /// Always "fillet"; bends are listed as such.
    pub kind: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChamferKind {
    Flat,
    Turned,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Chamfer {
    pub id: String,
    pub size: f64,
    pub size2: f64,
    /// Degrees, measured from the first leg.
    pub angle: f64,
    pub kind: ChamferKind,
    pub faces: Vec<String>,
    pub count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SlotKind {
    Slot,
    /// Curved about a centre.
    #[serde(rename = "arc slot")]
    ArcSlot,
    /// Cut into the outside of a turned part.
    Keyseat,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Slot {
    pub id: String,
    pub width: f64,
    pub length: f64,
    pub center: Vec3,
    /// Direction the slot is cut along.
    pub axis: Vec3,
    pub long_dir: Vec3,
    pub faces: Vec<String>,
    pub kind: SlotKind,
    /// Keyseat: from the outside diameter down to its floor.
    pub depth: Option<f64>,
    /// Keyseat: from the floor to the far side of the shaft (the dimension Y14.5 4.5.17 asks for).
    pub over_shaft: Option<f64>,
    /// Arc slot: radius of its centre line (length is then the arc length on that line).
    pub radius: Option<f64>,
    /// Arc slot: degrees between its two end centres.
    pub angle: Option<f64>,
    /// Arc slot: a point on the axis it curves about.
    pub arc_center: Option<Vec3>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Taper {
    pub id: String,
    pub d0: f64,
    pub d1: f64,
    pub length: f64,
    pub included_angle: f64,
    pub faces: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bend {
    pub id: String,
    pub inside_radius: f64,
    pub thickness: f64,
    pub angle: f64,
    pub faces: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sphere {
    pub id: String,
    pub diameter: f64,
    pub radius: f64,
    pub center: Vec3,
    /// A spherical seat or chamber, not a ball.
    pub concave: bool,
    /// "S⌀32" for most of a ball, "SR30" for a cap of one.
    pub callout: String,
    pub faces: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Spline {
    pub id: String,
    pub teeth: usize,
    pub diameter_over_teeth: f64,
    pub root_diameter: f64,
    pub length: f64,
    pub axis: Vec3,
    /// Straight parallel-sided teeth only.
    pub tooth_width: Option<f64>,
    /// The two outside diameters it is made of.
    pub diameters: [String; 2],
    pub faces: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cutout {
    pub id: String,
    /// The two sides of the rectangle and the direction each is measured along.
    pub size: [f64; 2],
    pub directions: [Vec3; 2],
    pub center: Vec3,
    /// The direction it is cut along.
    pub axis: Vec3,
    pub through: bool,
    /// A pocket: down to its floor.
    pub depth: Option<f64>,
    pub corner_radius: Option<f64>,
    pub faces: Vec<String>,
}

/// How the edge view of a sloping face lies, seen along one main direction: its angle to the other two.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EdgeView {
    /// X, Y or Z.
    pub seen_along: &'static str,
    /// The face is seen edge-on from there.
    pub edge_view: bool,
    #[serde(rename = "to_X", skip_serializing_if = "Option::is_none")]
    pub to_x: Option<f64>,
    #[serde(rename = "to_Y", skip_serializing_if = "Option::is_none")]
    pub to_y: Option<f64>,
    #[serde(rename = "to_Z", skip_serializing_if = "Option::is_none")]
    pub to_z: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slope: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InclinedFace {
    pub id: String,
    pub normal: Vec3,
    pub count: usize,
    pub area: f64,
    pub angles: Vec<EdgeView>,
    /// "1:50" when it is nearly square to a main direction.
    pub slope: Option<String>,
    /// Holes drilled square to it.
    pub holes: Vec<String>,
    pub faces: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct FeatureSet {
    pub holes: Vec<Hole>,
    pub patterns: Vec<Pattern>,
    pub diameters: Vec<OutsideDiameter>,
    pub fillets: Vec<Fillet>,
    pub chamfers: Vec<Chamfer>,
    pub slots: Vec<Slot>,
    pub tapers: Vec<Taper>,
    pub bends: Vec<Bend>,
    pub spheres: Vec<Sphere>,
    pub splines: Vec<Spline>,
    pub inclined: Vec<InclinedFace>,
    pub cutouts: Vec<Cutout>,
    pub turned_axis: Option<Vec3>,
    /// The axis most round faces share, even when the part is not purely turned.
    pub main_axis: Option<Vec3>,
    pub sheet_thickness: Option<f64>,
}

/// Any one feature.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Feature<'a> {
    Hole(&'a Hole),
    Pattern(&'a Pattern),
    Diameter(&'a OutsideDiameter),
    Fillet(&'a Fillet),
    Chamfer(&'a Chamfer),
    Slot(&'a Slot),
    Taper(&'a Taper),
    Bend(&'a Bend),
    Sphere(&'a Sphere),
    Spline(&'a Spline),
    Inclined(&'a InclinedFace),
    Cutout(&'a Cutout),
}

impl FeatureSet {
    pub fn hole(&self, id: &str) -> Option<&Hole> {
        self.holes.iter().find(|h| h.id == id)
    }

    pub fn pattern(&self, id: &str) -> Option<&Pattern> {
        self.patterns.iter().find(|p| p.id == id)
    }

    pub fn find(&self, id: &str) -> Option<Feature<'_>> {
        macro_rules! first_of {
            ($($group:ident => $kind:ident),*) => {
                None$(.or_else(|| self.$group.iter().find(|item| item.id == id).map(Feature::$kind)))*
            };
        }
        first_of!(holes => Hole, patterns => Pattern, diameters => Diameter, fillets => Fillet, chamfers => Chamfer, slots => Slot,
            tapers => Taper, bends => Bend, spheres => Sphere, splines => Spline, inclined => Inclined, cutouts => Cutout)
    }

    /// The features as the AI reads them: rounded, without what does not apply.
    pub fn summary(&self) -> Value {
        fn rows<T: Serialize>(items: &[T], leave_out: &[&str]) -> Value {
            items.iter().map(|item| clean(item, leave_out)).collect()
        }
        let holes: Vec<Value> = self
            .holes
            .iter()
            .map(|hole| {
                let mut row = clean(hole, &[]);
                if let (Some(c), Some(fields)) = (hole.cbore.as_ref().filter(|c| c.spotface), row.as_object_mut()) {
                    // The same cut as a counterbore, named for what it is: a shallow clean-up for a bolt head or washer.
                    fields.shift_remove("cbore");
                    fields.insert("spotface".into(), json!({"diameter": c.diameter, "depth": c.depth}));
                }
                row
            })
            .collect();
        let patterns: Vec<Value> = self
            .patterns
            .iter()
            .map(|p| {
                let mut row = clean(p, &[]);
                row["use"] = json!(p.advice());
                row
            })
            .collect();
        json!({
            "holes": holes,
            "hole_patterns": patterns,
            "outside_diameters": rows(&self.diameters, &[]),
            "fillets": rows(&self.fillets, &[]),
            "chamfers": rows(&self.chamfers, &[]),
            "slots": rows(&self.slots, &[]),
            "tapers": rows(&self.tapers, &[]),
            "bends": rows(&self.bends, &[]),
            "spheres": rows(&self.spheres, &[]),
            "splines": rows(&self.splines, &["faces"]),
            "inclined_faces": rows(&self.inclined, &[]),
            "cutouts": rows(&self.cutouts, &["faces"]),
            "turned_axis": self.turned_axis.map(round4),
            "sheet_thickness": self.sheet_thickness,
        })
    }
}

impl Pattern {
    /// Which tools dimension it.
    fn advice(&self) -> &'static str {
        match self.kind {
            PatternKind::Circular if self.equally_spaced => "add_bolt_circle, then add_hole_callout",
            PatternKind::Circular => "add_bolt_circle, then add_hole_callout; the holes are not equally spaced, so give the angles (add_angular_dimension)",
            PatternKind::Rectangular => {
                "add_hole_callout with the count; locate one hole and give the two pitches (these holes are on a rectangular grid, so there is no bolt circle to draw)"
            }
            _ => "add_hole_callout (these holes are not on one circle, so there is no bolt circle to draw)",
        }
    }
}

/// A record without its empty, false and zero fields (`through` is always told), its numbers and points to four decimals.
fn clean(item: &impl Serialize, leave_out: &[&str]) -> Value {
    let Ok(Value::Object(fields)) = serde_json::to_value(item) else { return Value::Null };
    let round = |v: Value| match v.as_f64() {
        Some(x) if v.is_f64() => json!(round_nd(x, 4)),
        _ => v,
    };
    let told = |v: &Value| match v {
        Value::Null | Value::Bool(false) => false,
        Value::Array(list) => !list.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.0),
        _ => true,
    };
    let kept = fields.into_iter().filter(|(name, v)| !leave_out.contains(&name.as_str()) && (name == "through" || told(v)));
    let rounded = kept.map(|(name, v)| match v {
        Value::Array(list) if list.iter().all(Value::is_number) => (name, list.into_iter().map(round).collect()),
        other => (name, round(other)),
    });
    Value::Object(rounded.collect::<Map<_, _>>())
}

pub fn recognise(body: &Body) -> FeatureSet {
    find::recognise(body)
}
