//! Read a STEP or IGES file into a Model: the solid, its features, and cached views.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use dimension_shape::{FileKind, Shape, limit};
use indexmap::{IndexMap, IndexSet};
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::body::Body;
use crate::error::{Error, Result};
use crate::features::{FeatureSet, recognise};
use crate::num::{key_nd, round_nd};
use crate::progress;
use crate::project::{Break, Camera, Cut, CutFace, ExactHelper, Leaves, Step, Swing, ViewGeom, ViewOptions, Window, kernel, left_out_note, section_body};
use crate::vec::Vec3;

/// Above these sizes the exact hidden-line method takes too long, so the fast one is used.
pub use dimension_shape::{FAST_BODIES, FAST_FACES};
/// Above these sizes feature recognition is skipped unless asked for.
pub const FEATURE_BODIES: usize = 60;
pub const FEATURE_FACES: usize = 40000;
/// How long a file may take to be read, the recognition of features and the volume of a part to be worked out. Whoever
/// is waiting has long given up by then; the largest models at hand take a small part of it.
#[derive(Clone, Copy)]
struct Limits {
    read: Duration,
    features: Duration,
    volume: Duration,
}

const LIMITS: Limits = Limits { read: Duration::from_secs(300), features: Duration::from_secs(120), volume: Duration::from_secs(30) };

fn limits() -> Limits {
    #[cfg(test)]
    if let Some(limits) = tests::SHORT.get() {
        return limits;
    }
    LIMITS
}

/// How the lines of the views are worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Projection {
    /// By the size of the model.
    #[default]
    Auto,
    Exact,
    Fast,
}

impl std::str::FromStr for Projection {
    type Err = Error;
    fn from_str(s: &str) -> Result<Projection> {
        match s {
            "auto" => Ok(Projection::Auto),
            "exact" => Ok(Projection::Exact),
            "fast" => Ok(Projection::Fast),
            _ => Err(Error::new("projection is 'auto', 'exact' or 'fast'.")),
        }
    }
}

/// Whether holes, diameters and other features are recognised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Recognise {
    /// By the size of the model.
    #[default]
    Auto,
    On,
    Off,
}

impl std::str::FromStr for Recognise {
    type Err = Error;
    fn from_str(s: &str) -> Result<Recognise> {
        match s {
            "auto" => Ok(Recognise::Auto),
            "on" => Ok(Recognise::On),
            "off" => Ok(Recognise::Off),
            _ => Err(Error::new("features is 'auto', 'on' or 'off'.")),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LoadOptions {
    pub projection: Projection,
    pub features: Recognise,
    /// How to start the helper process that gives the exact method a time limit on big parts.
    pub helper: Option<ExactHelper>,
}

/// A name of a part of an assembly and how many of it there are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Part {
    pub name: String,
    pub quantity: usize,
}

/// A material written in the file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Material {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density_kg_m3: Option<f64>,
    /// Of a file that holds a single part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mass_kg: Option<f64>,
}

/// A cut to show as a section view.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionSpec<'a> {
    pub label: &'a str,
    pub cut: Cut,
    pub aligned: Option<Swing>,
    pub breaks: &'a [Break],
}

/// A cut body, its view, the cut faces in view coordinates, and its features.
pub struct Section {
    pub body: Arc<Body>,
    pub geom: Arc<ViewGeom>,
    pub loops: Vec<CutFace>,
    pub features: FeatureSet,
}

pub struct Model {
    pub path: Option<PathBuf>,
    pub file_kind: FileKind,
    pub options: LoadOptions,
    pub digest: String,
    pub body: Arc<Body>,
    /// Views are drawn from a mesh: many bodies, very many faces, or asked for.
    pub fast: bool,
    pub features_skipped: bool,
    pub features: FeatureSet,
    pub load_seconds: f64,
    /// Things worth telling whoever is drawing, such as a view that fell back to the fast method.
    notes: Mutex<IndexSet<String>>,
    /// What is missing in a section, by its letter, as it was last cut.
    missing: Mutex<BTreeMap<String, String>>,
    views: Mutex<HashMap<String, Arc<ViewGeom>>>,
    cuts: Mutex<HashMap<String, Arc<Section>>>,
    /// For tests: cuts in place of the geometry kernel, and may fail where it would not.
    pub knife: Option<Box<Cutter>>,
}

pub type Cutter = dyn Fn(Leaves, &Shape, &Shape) -> Option<Shape> + Send + Sync;

fn locked<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Text that is equal for equal numbers; both zeros are one.
fn exact(numbers: impl IntoIterator<Item = f64>) -> String {
    numbers.into_iter().fold(String::new(), |mut text, x| {
        let _ = write!(text, "{:x},", (x + 0.0).to_bits());
        text
    })
}

fn rounded(numbers: Vec3, digits: i32) -> [i64; 3] {
    numbers.map(|x| key_nd(x, digits))
}

fn breaks_key(breaks: &[Break]) -> String {
    exact(breaks.iter().flat_map(|b| [b.axis as f64, b.from, b.to, b.gap]))
}

impl Model {
    pub fn new(shape: Shape, path: Option<&Path>, file_kind: FileKind, options: LoadOptions) -> Result<Model> {
        let started = Instant::now();
        let mut notes = IndexSet::new();
        let digest = path.filter(|p| p.is_file()).map(file_digest).transpose()?.unwrap_or_default();
        progress::report("Reading the faces and edges of the model");
        let body = in_time(path, || Body::new(shape, ""))?;
        let (bodies, faces) = (body.solids, body.faces.len());
        let fast = match options.projection {
            Projection::Auto => faces > FAST_FACES || bodies > FAST_BODIES,
            choice => choice == Projection::Fast,
        };
        let mut features_skipped = match options.features {
            Recognise::Auto => bodies > FEATURE_BODIES || faces > FEATURE_FACES,
            choice => choice == Recognise::Off,
        };
        let features = if features_skipped {
            FeatureSet::default()
        } else {
            progress::report(&format!("Recognising holes, diameters and other features on {} bod{} ({faces} faces)", bodies.max(1), if bodies <= 1 { "y" } else { "ies" }));
            limit::within(limits().features, || recognise(&body)).unwrap_or_else(|| {
                features_skipped = true;
                notes.insert(format!("Recognising holes, diameters and other features took longer than {} s and was given up. Dimensions can still be put on edges.", limits().features.as_secs()));
                FeatureSet::default()
            })
        };
        Ok(Model {
            path: path.map(Path::to_path_buf),
            file_kind,
            options,
            digest,
            body: Arc::new(body),
            fast,
            features_skipped,
            features,
            load_seconds: round_nd(started.elapsed().as_secs_f64(), 1),
            notes: Mutex::new(notes),
            missing: Mutex::default(),
            views: Mutex::default(),
            cuts: Mutex::default(),
            knife: None,
        })
    }

    /// The text of the STEP file the model was read from.
    fn step_source(&self) -> Option<String> {
        let path = self.path.as_ref().filter(|p| self.file_kind == FileKind::Step && p.is_file())?;
        Some(String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned())
    }

    /// Part names and quantities from the STEP file's assembly structure (empty for a single part).
    pub fn parts(&self) -> Vec<Part> {
        self.step_source().map(|text| parts_in(&text)).unwrap_or_default()
    }

    /// Material names and densities written in the STEP file (many CAD programs export them), with the mass of a single part.
    pub fn materials(&self) -> Vec<Material> {
        let Some(text) = self.step_source() else { return Vec::new() };
        let (names, density) = materials_in(&text);
        let mut out: Vec<Material> = names.into_iter().map(|name| Material { name, density_kg_m3: None, mass_kg: None }).collect();
        if let ([only], Some(density), 1) = (&mut out[..], density, self.body.solids) {
            only.density_kg_m3 = Some(round_nd(density, 3)); // as CAD programs write it
            only.mass_kg = self.mass(density);
        }
        out
    }

    fn mass(&self, density: f64) -> Option<f64> {
        let volume = limit::within(limits().volume, || self.body.shape.volume());
        if volume.is_none() {
            locked(&self.notes).insert("Working out the volume of the part took too long and was given up. The mass is missing.".into());
        }
        volume.map(|volume| round_nd(volume * 1e-9 * density, 4))
    }

    pub fn is_assembly(&self) -> bool {
        self.body.solids > 1
    }

    pub fn notes(&self) -> Vec<String> {
        locked(&self.notes).iter().cloned().collect()
    }

    /// The letters of sections in which bodies are missing, each with what to say about it.
    pub fn incomplete_sections(&self) -> BTreeMap<String, String> {
        locked(&self.missing).clone()
    }

    pub fn info(&self) -> Value {
        let features = match (self.features_skipped, self.is_assembly()) {
            (true, true) => "skipped (large assembly; pass features='on' to import_model to recognise holes and so on)",
            (true, false) => "not recognised (turned off at import)",
            (false, _) => "recognised",
        };
        let mut out = json!({
            "bodies": self.body.solids,
            "faces": self.body.faces.len(),
            "edges": self.body.edges.len(),
            "projection": if self.fast { "fast (lines from a fine mesh; used for assemblies and very detailed parts)" } else { "exact" },
            "features": features,
        });
        let (notes, parts, materials) = (self.notes(), self.parts(), self.materials());
        if !notes.is_empty() {
            out["notes"] = json!(notes);
        }
        if !parts.is_empty() {
            out["parts"] = json!(parts);
        }
        if !materials.is_empty() {
            out["materials_in_file"] = json!(materials);
        }
        out
    }

    /// xmin, ymin, zmin, xmax, ymax, zmax
    pub fn bbox(&self) -> [f64; 6] {
        self.body.bbox
    }

    /// The model seen by a camera. Kept, so asking again costs nothing.
    pub fn view(&self, camera: Camera, tangent_edges: bool, center: Option<Vec3>, breaks: &[Break]) -> Result<Arc<ViewGeom>> {
        let key = format!("{:?} {tangent_edges} {:?} {}", camera.key(), center.map(|c| rounded(c, 5)), breaks_key(breaks));
        if let Some(view) = locked(&self.views).get(&key) {
            return Ok(view.clone());
        }
        progress::report(&format!("Working out the visible and hidden lines of a view ({} method)", if self.fast { "fast" } else { "exact" }));
        let options = ViewOptions { tangent_edges, center, fast: self.fast, breaks, helper: self.options.helper.as_ref() };
        let view = Arc::new(ViewGeom::new(self.body.clone(), camera, &options)?);
        if let Some(note) = &view.note {
            locked(&self.notes).insert(note.clone());
        }
        locked(&self.views).insert(key, view.clone());
        Ok(view)
    }

    /// The model cut and seen by a camera. Kept, so asking again costs nothing.
    pub fn section(&self, spec: &SectionSpec, camera: Camera) -> Result<Arc<Section>> {
        let section = self.cut_section(spec, camera)?;
        // Also when it was cut before: after an undo it is the older one that counts again.
        match left_out_note(section.body.left_out, &spec.cut, spec.label) {
            Some(note) => locked(&self.missing).insert(spec.label.to_owned(), note),
            None => locked(&self.missing).remove(spec.label),
        };
        Ok(section)
    }

    fn cut_section(&self, spec: &SectionSpec, camera: Camera) -> Result<Arc<Section>> {
        let SectionSpec { label, cut, aligned, breaks } = spec;
        let key = format!(
            "{label:?} {:?} {:?} {:?} {:?} {} {} {} {} {}",
            rounded(cut.point, 5),
            rounded(cut.normal, 6),
            camera.key(),
            cut.side.map(|s| rounded(s, 6)),
            exact(cut.window.iter().flat_map(|Window { right: r, u, v }| [r[0], r[1], r[2], *u, *v])),
            exact(cut.steps.iter().flat_map(|Step { point: p, lo, hi }| [p[0], p[1], p[2], *lo, *hi])),
            exact(cut.along.into_iter().flatten()),
            exact(aligned.iter().flat_map(|s| s.axis.into_iter().chain(s.keep).chain([s.angle]).chain(s.arm.into_iter().flatten()))),
            breaks_key(breaks),
        );
        if let Some(section) = locked(&self.cuts).get(&key) {
            return Ok(section.clone());
        }
        progress::report(&format!("Cutting section {label}"));
        let prefix = format!("{label}:");
        let (body, loops3) = match &self.knife {
            Some(knife) => section_body(&self.body, cut, aligned.as_ref(), &prefix, &**knife)?,
            None => section_body(&self.body, cut, aligned.as_ref(), &prefix, &kernel)?,
        };
        let body = Arc::new(body);
        // Drawn about the whole part's centre so the section lines up with its parent view.
        let options = ViewOptions {
            tangent_edges: false,
            center: Some(self.body.center()),
            fast: self.fast && body.faces.len() > FAST_FACES,
            breaks,
            helper: self.options.helper.as_ref(),
        };
        let geom = Arc::new(ViewGeom::new(body.clone(), camera, &options)?);
        let loops = loops3.iter().map(|rings| rings.iter().map(|ring| ring.iter().map(|&p| geom.project(p)).collect()).collect()).collect();
        let features = limit::within(limits().features, || recognise(&body)).unwrap_or_default();
        let section = Arc::new(Section { body, geom, loops, features });
        locked(&self.cuts).insert(key, section.clone());
        Ok(section)
    }
}

fn pattern(text: &str) -> Regex {
    // The patterns are fixed below and covered by the tests.
    Regex::new(text).expect("valid pattern")
}

/// A STEP string: anything between apostrophes, an apostrophe inside it doubled.
const QUOTED: &str = r"'((?:[^']|'')*)'";
const UNNAMED: &str = r"'(?:[^']|'')*'";

/// A STEP string as people read it: doubled apostrophes and the \X\, \X2\ and \X4\ escapes for non-ASCII characters undone.
pub fn step_text(raw: &str) -> String {
    static WIDE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\\X2\\((?:[0-9A-Fa-f]{4})+)\\X0\\"));
    static WIDER: LazyLock<Regex> = LazyLock::new(|| pattern(r"\\X4\\((?:[0-9A-Fa-f]{8})+)\\X0\\"));
    static BYTE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\\X\\([0-9A-Fa-f]{2})"));
    static SHIFTED: LazyLock<Regex> = LazyLock::new(|| pattern(r"\\S\\(.)"));
    let codes = |hex: &str, size: usize| -> Vec<u32> { (0..hex.len() / size).filter_map(|i| u32::from_str_radix(&hex[i * size..(i + 1) * size], 16).ok()).collect() };
    let letter = |code: u32| char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER);
    let text = raw.replace("''", "'");
    let text = WIDE.replace_all(&text, |m: &Captures| String::from_utf16_lossy(&codes(&m[1], 4).into_iter().map(|c| c as u16).collect::<Vec<_>>()));
    let text = WIDER.replace_all(&text, |m: &Captures| codes(&m[1], 8).into_iter().map(letter).collect::<String>());
    let text = BYTE.replace_all(&text, |m: &Captures| codes(&m[1], 2).into_iter().map(letter).collect::<String>());
    let text = SHIFTED.replace_all(&text, |m: &Captures| m[1].chars().map(|c| letter(c as u32 + 128)).collect::<String>());
    text.replace(r"\\", r"\")
}

/// Part names and quantities from the assembly structure of a STEP file.
///
/// A component that holds two or more others is a sub-assembly and is opened up, its parts counted through; a
/// component that only wraps one bought-in model is listed itself, under its own name.
pub fn parts_in(text: &str) -> Vec<Part> {
    static SPACE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\s+"));
    static USE: LazyLock<Regex> = LazyLock::new(|| pattern(&format!(r"NEXT_ASSEMBLY_USAGE_OCCURRENCE ?\( ?{QUOTED} ?, ?{QUOTED} ?, ?(?:\$|{QUOTED}) ?, ?#(\d+) ?, ?#(\d+)")));
    static PRODUCT: LazyLock<Regex> = LazyLock::new(|| pattern(&format!(r"#(\d+) ?= ?PRODUCT ?\( ?{QUOTED} ?, ?{QUOTED}")));
    static FORMATION: LazyLock<Regex> = LazyLock::new(|| pattern(&format!(r"#(\d+) ?= ?PRODUCT_DEFINITION_FORMATION\w* ?\( ?{UNNAMED} ?, ?(?:\$|{UNNAMED}) ?, ?#(\d+)")));
    static DEFINITION: LazyLock<Regex> = LazyLock::new(|| pattern(&format!(r"#(\d+) ?= ?PRODUCT_DEFINITION ?\( ?{UNNAMED} ?, ?(?:\$|{UNNAMED}) ?, ?#(\d+)")));
    static COPY: LazyLock<Regex> = LazyLock::new(|| pattern(r":\d+$"));

    let text = SPACE.replace_all(text, " ");
    let group = |m: &Captures, n: usize| m.get(n).map(|g| g.as_str().to_string()).unwrap_or_default();
    // Name of the member, the assembly it is in, the definition it is one of.
    let uses: Vec<(String, String, String)> = USE.captures_iter(&text).map(|m| (group(&m, 2), group(&m, 4), group(&m, 5))).collect();
    if uses.iter().all(|(name, _, _)| name.trim().is_empty()) {
        return Vec::new(); // no assembly, or one whose members carry no names
    }
    let link = |r: &Regex| -> HashMap<String, String> { r.captures_iter(&text).map(|m| (group(&m, 1), group(&m, 2))).collect() };
    let product: HashMap<String, String> = PRODUCT.captures_iter(&text).map(|m| (group(&m, 1), if m[3].is_empty() { group(&m, 2) } else { group(&m, 3) })).collect();
    let (formation, definition) = (link(&FORMATION), link(&DEFINITION));
    let name_of = |id: &str, fallback: &str| -> String {
        // The name the assembly gives this member; the product's own name where the member has none.
        let own = || definition.get(id).and_then(|f| formation.get(f)).and_then(|p| product.get(p)).map_or("", String::as_str);
        let found = if fallback.trim().is_empty() { own() } else { fallback.trim() };
        if found.starts_with("Open CASCADE STEP translator") {
            return String::new(); // a name the file writer made up for an unnamed body
        }
        COPY.replace(&step_text(found), "").trim().to_string()
    };
    let mut children: IndexMap<&str, Vec<(&str, &str)>> = IndexMap::new();
    for (name, parent, child) in &uses {
        children.entry(parent).or_default().push((child, name));
    }
    let used: HashSet<&str> = uses.iter().map(|u| u.2.as_str()).collect();
    let mut counts: IndexMap<String, usize> = IndexMap::new();
    for (_, members) in children.iter().filter(|(id, _)| !used.contains(*id)) {
        // Depth first, in the order of the file; the depth limit guards against a file that contains itself.
        let mut open: Vec<(&str, &str, usize)> = members.iter().rev().map(|&(child, name)| (child, name, 0)).collect();
        while let Some((id, name, depth)) = open.pop() {
            match children.get(id) {
                Some(kids) if kids.len() >= 2 && depth < 20 => open.extend(kids.iter().rev().map(|&(child, name)| (child, name, depth + 1))),
                _ => {
                    let label = name_of(id, name);
                    if !label.is_empty() {
                        *counts.entry(label).or_default() += 1;
                    }
                }
            }
        }
    }
    counts.into_iter().map(|(name, quantity)| Part { name, quantity }).collect()
}

/// The material names in a STEP file, and the density (kg per cubic metre) when it gives only one.
fn materials_in(text: &str) -> (Vec<String>, Option<f64>) {
    static MATERIAL: LazyLock<Regex> = LazyLock::new(|| pattern(r"REPRESENTATION\s*\(\s*'material name'\s*,\s*\(\s*#(\d+)"));
    static DENSITY: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"MEASURE_REPRESENTATION_ITEM\s*\(\s*'density measure'\s*,\s*POSITIVE_RATIO_MEASURE\s*\(\s*([0-9.Ee+-]+)\s*\)"));
    let mut names: IndexSet<String> = IndexSet::new();
    for rep in MATERIAL.captures_iter(text) {
        let item = pattern(&format!(r"#{}\s*=\s*DESCRIPTIVE_REPRESENTATION_ITEM\s*\(\s*{QUOTED}", &rep[1]));
        if let Some(found) = item.captures(text) {
            names.insert(step_text(&found[1]).trim().to_string());
        }
    }
    names.shift_remove("");
    let densities: Vec<f64> = DENSITY.captures_iter(text).filter_map(|m| m[1].parse().ok()).collect();
    let one = densities.windows(2).all(|w| key_nd(w[0], 6) == key_nd(w[1], 6));
    (names.into_iter().collect(), densities.first().copied().filter(|_| one))
}

/// The first sixteen digits of the file's SHA-256.
pub fn file_digest(path: &Path) -> Result<String> {
    let failed = |e: std::io::Error| Error::new(format!("{} could not be read: {e}", path.display()));
    let mut digest = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path).map_err(failed)?, &mut digest).map_err(failed)?;
    Ok(digest.finalize().iter().take(8).fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    }))
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// STEP or IGES by the ending of the name.
fn file_kind(path: &Path) -> Option<FileKind> {
    match path.extension()?.to_str()?.to_lowercase().as_str() {
        "step" | "stp" => Some(FileKind::Step),
        "iges" | "igs" => Some(FileKind::Iges),
        _ => None,
    }
}

/// The shape in a file, what kind of file it is, and what of it could not be read.
pub fn read_shape(path: &Path) -> Result<(Shape, FileKind, Vec<String>)> {
    if !path.is_file() {
        return Err(Error::new(format!("Model file not found: {}. Give the full path to a .step or .iges file.", path.display())));
    }
    let Some(kind) = file_kind(path) else {
        let ending = path.extension().map_or("this file".to_string(), |e| format!(".{}", e.to_string_lossy()));
        return Err(Error::new(format!("Cannot import {ending}. Dimension reads STEP (.step, .stp) and IGES (.iges, .igs). Export the part from Fusion as STEP.")));
    };
    let (shape, notes) = in_time(Some(path), || Ok(dimension_shape::read(path, kind)?))?;
    Ok((shape, kind, notes))
}

/// Reads a model, or gives it up after a while with a message.
fn in_time<T>(path: Option<&Path>, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let time = limits().read;
    limit::within(time, work).unwrap_or_else(|| {
        let name = path.map_or("The model".into(), file_name);
        Err(Error::new(format!("{name} took longer than {} minutes to read and was given up. Export it again from the CAD system, with fewer parts or less detail.", time.as_secs() / 60)))
    })
}

/// The full path without links, written the usual way.
fn resolved(path: &Path) -> PathBuf {
    let full = path.canonicalize().or_else(|_| std::path::absolute(path)).unwrap_or_else(|_| path.to_path_buf());
    // Windows puts a prefix before a resolved path that other programs do not understand.
    let Some(text) = full.to_str() else { return full };
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{share}"))
    } else {
        PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(text))
    }
}

pub fn load_model(path: &Path, options: LoadOptions) -> Result<Model> {
    progress::report(&format!("Reading {}", file_name(path)));
    let (shape, kind, notes) = read_shape(path)?;
    let model = Model::new(shape, Some(&resolved(path)), kind, options)?;
    locked(&model.notes).extend(notes);
    if model.body.faces.is_empty() {
        return Err(Error::new(format!("{} contains no faces. Export a solid body, not a sketch or mesh.", file_name(path))));
    }
    Ok(model)
}

/// Where a second model is drawn: turned by `angle` degrees about `axis` through the origin, then moved by `offset`;
/// `count` copies, each `pitch` from the one before.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Placement {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<Vec3>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis: Option<Vec3>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pitch: Option<Vec3>,
}

/// A second model drawn over a view. Loaded once and kept; features are not recognised.
pub fn overlay_model(path: &Path, placement: Option<&Placement>) -> Result<Arc<Model>> {
    type Key = (PathBuf, Option<SystemTime>, String);
    static LOADED: LazyLock<Mutex<HashMap<Key, Arc<Model>>>> = LazyLock::new(Mutex::default);
    let placement = placement.filter(|p| **p != Placement::default());
    let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let key = (resolved(path), changed, format!("{placement:?}"));
    if let Some(model) = locked(&LOADED).get(&key) {
        return Ok(model.clone());
    }
    let model = match placement {
        None => load_model(path, LoadOptions { features: Recognise::Off, ..Default::default() })?,
        Some(p) => {
            let base = overlay_model(path, None)?;
            let (offset, pitch) = (p.offset.unwrap_or_default(), p.pitch.unwrap_or_default());
            let axis = p.axis.unwrap_or([0.0, 0.0, 1.0]);
            let angle = p.angle.unwrap_or(0.0).to_radians();
            let copy = |k: i64| base.body.shape.moved([0.0; 3], axis, angle, std::array::from_fn(|i| offset[i] + k as f64 * pitch[i]));
            let copies: Vec<Shape> = (0..p.count.unwrap_or(1).max(1)).map(copy).collect::<std::result::Result<_, _>>()?;
            let options = LoadOptions { features: Recognise::Off, ..Default::default() };
            Model::new(Shape::compound(&copies)?, Some(path), file_kind(path).unwrap_or(FileKind::Step), options)?
        }
    };
    Ok(locked(&LOADED).entry(key).or_insert(Arc::new(model)).clone())
}

/// The model together with others that stand in it, as one body: each hides what lies behind it. Kept like the others.
pub fn together(model: &Model, others: &[Arc<Model>]) -> Result<Arc<Model>> {
    static MADE: LazyLock<Mutex<HashMap<Vec<usize>, Arc<Model>>>> = LazyLock::new(Mutex::default);
    // (a body in use keeps its address, and what is kept here holds on to its own shape)
    let key: Vec<usize> = [&model.body].into_iter().chain(others.iter().map(|o| &o.body)).map(|b| Arc::as_ptr(b) as usize).collect();
    if let Some(made) = locked(&MADE).get(&key) {
        return Ok(made.clone());
    }
    let shapes: Vec<Shape> = [&model.body].into_iter().chain(others.iter().map(|o| &o.body)).map(|b| b.shape.clone()).collect();
    let options = LoadOptions { features: Recognise::Off, ..model.options.clone() };
    let made = Arc::new(Model::new(Shape::compound(&shapes)?, None, model.file_kind, options)?);
    let mut kept = locked(&MADE);
    if kept.len() >= 8 {
        kept.clear();
    }
    Ok(kept.entry(key).or_insert(made).clone())
}

/// For tests; the program itself writes no models.
#[cfg(feature = "occt")]
pub fn write_step(shape: &Shape, path: &Path) -> Result<()> {
    Ok(shape.write_step(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::standard_camera;

    thread_local! {
        /// Limits in place of the usual ones, for this test.
        pub(super) static SHORT: std::cell::Cell<Option<Limits>> = const { std::cell::Cell::new(None) };
    }

    /// Reads a made-up part that takes a few hundredths of a second, with these limits.
    #[cfg(not(feature = "occt"))]
    fn coil_within(limits: Limits) -> Result<Model> {
        SHORT.set(Some(limits));
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../solid/tests/data/coil.step");
        let (shape, kind, _) = read_shape(&path)?;
        Model::new(shape, Some(&path), kind, LoadOptions::default())
    }

    // OpenCascade does not look at the clock.
    #[cfg(not(feature = "occt"))]
    #[test]
    fn work_that_takes_too_long_is_given_up_with_a_message() {
        let none = Duration::ZERO;
        let why = coil_within(Limits { read: none, ..LIMITS }).err().unwrap().0;
        assert!(why.starts_with("coil.step took longer than") && why.contains("Export it again"), "{why}");
        let model = coil_within(Limits { features: none, ..LIMITS }).unwrap();
        assert!(model.features_skipped);
        assert!(model.notes()[0].starts_with("Recognising holes, diameters and other features took longer"), "{:?}", model.notes());
        // Without limits that short nothing is missing.
        let model = coil_within(LIMITS).unwrap();
        assert!(!model.features_skipped && model.notes().is_empty());
        assert!((model.mass(7850.0).unwrap() - 0.0211).abs() < 1e-3, "{:?}", model.mass(7850.0));
        SHORT.set(Some(Limits { volume: none, ..LIMITS }));
        assert_eq!(model.mass(7850.0), None);
        assert!(model.notes()[0].starts_with("Working out the volume"));
    }

    #[test]
    fn step_strings_are_read() {
        assert_eq!(step_text("O''Ring"), "O'Ring");
        assert_eq!(step_text(r"Geh\X2\00E4\X0\use \X\B0 \S\D"), "Geh\u{e4}use \u{b0} \u{c4}");
        assert_eq!(step_text(r"\X4\0001F600\X0\ a\\b"), "\u{1F600} a\\b");
    }

    const ASSEMBLY: &str = "#1=PRODUCT('p1','Frame','',(#9));#2=PRODUCT('p2','','',(#9));#3=PRODUCT('p3','Bolt:7','',(#9));
        #11=PRODUCT_DEFINITION_FORMATION('','',#1);#12=PRODUCT_DEFINITION_FORMATION_WITH_SPECIFIED_SOURCE('',$,#2,.MADE.);#13=PRODUCT_DEFINITION_FORMATION('','',#3);
        #21=PRODUCT_DEFINITION('design','',#11,#8);#22=PRODUCT_DEFINITION('design','',#12,#8);#23=PRODUCT_DEFINITION('design','',#13,#8);
        #31=NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','Plate:1','',#21,#22,$);
        #32=NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','','',#21,#23,$);
        #33=NEXT_ASSEMBLY_USAGE_OCCURRENCE ( '3', 'Plate:2',
           $, #21, #22, $);";

    #[test]
    fn parts_are_counted_by_name() {
        let part = |name: &str, quantity| Part { name: name.into(), quantity };
        assert_eq!(parts_in(ASSEMBLY), [part("Plate", 2), part("Bolt", 1)]);
        assert!(parts_in("#1=PRODUCT('p1','Frame','',(#9));").is_empty());
    }

    #[test]
    fn a_material_and_its_density() {
        let text = "#5=REPRESENTATION('material name',(#6),#7);#6=DESCRIPTIVE_REPRESENTATION_ITEM('Steel, mild','Steel, mild');
            #8=MEASURE_REPRESENTATION_ITEM('density measure',POSITIVE_RATIO_MEASURE(7850.),#9);";
        assert_eq!(materials_in(text), (vec!["Steel, mild".to_string()], Some(7850.0)));
    }

    // From test_import_errors_say_what_to_do in tests/test_core.py.
    #[test]
    fn import_errors_say_what_to_do() {
        let missing = read_shape(Path::new("nowhere/part.step")).err().unwrap().0;
        assert!(missing.contains("not found") && missing.contains("full path"));
        let folder = std::env::temp_dir().join(format!("dimension-model-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (other, bad) = (folder.join("part.stl"), folder.join("bad.step"));
        std::fs::write(&other, "x").unwrap();
        std::fs::write(&bad, "not a step file").unwrap();
        assert!(read_shape(&other).err().unwrap().0.starts_with("Cannot import .stl. Dimension reads STEP"));
        assert_eq!(read_shape(&bad).err().unwrap().0, "bad.step could not be read as STEP. Export it again from the CAD system.");
        std::fs::remove_dir_all(&folder).unwrap();
        assert!("quick".parse::<Projection>().is_err());
    }

    #[test]
    fn views_and_sections_are_kept() {
        let shape = Shape::block([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [30.0, 20.0, 10.0]).unwrap();
        let model = Model::new(shape, None, FileKind::Step, LoadOptions::default()).unwrap();
        let camera = standard_camera("front", "-Y", "+Z").unwrap();
        assert!(Arc::ptr_eq(&model.view(camera, false, None, &[]).unwrap(), &model.view(camera, false, None, &[]).unwrap()));
        let cut = Cut { point: [15.0, 10.0, 5.0], normal: [0.0, -1.0, 0.0], ..Default::default() };
        let spec = SectionSpec { label: "A", cut, aligned: None, breaks: &[] };
        let section = model.section(&spec, camera).unwrap();
        assert!(Arc::ptr_eq(&section, &model.section(&spec, camera).unwrap()));
        assert_eq!(section.loops.len(), 1);
        assert_eq!(model.info()["features"], "recognised");
        assert!(model.parts().is_empty() && model.materials().is_empty());
    }
}
