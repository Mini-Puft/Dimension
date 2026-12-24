//! Reads IGES files (version 5.3 and before, fixed form) into the shapes of `dimension-solid`.
//!
//! Written from the IGES 5.3 specification. The entities are read into a small model of faces and edges, which is
//! handed on as STEP text: so everything after reading is the same for both kinds of files. OpenCascade was only
//! watched from outside, for the order in which things are numbered.

mod curve;
mod faces;
mod file;
mod geometry;
mod maths;
mod model;
mod sew;
mod spline;
mod step;
mod surface;

use dimension_solid::{Place, Shape, SolidError};

use crate::model::{Item, Model};

pub type Result<T> = std::result::Result<T, SolidError>;

/// What becomes of faces that no shell of the file holds together.
///
/// The files of most older programs are nothing but trimmed surfaces. As written, each of them is a face of its own with
/// its own copy of every edge: so OpenCascade reads them, and the numbers of faces and edges are the same as there.
/// Joined, faces share their edges and those that close are solids, with a volume and an inside, but fewer edges, which
/// therefore have other numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LooseFaces {
    AsWritten,
    Joined,
}

/// Why a text gave no shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    Unreadable,
    NoSolid,
}

/// The shape of an IGES file with its faces as written, and what of the file could not be read, in plain words.
pub fn read(path: &std::path::Path) -> Result<(Shape, Vec<String>)> {
    read_as(path, LooseFaces::AsWritten)
}

/// The same with a choice about faces that nothing holds together.
pub fn read_as(path: &std::path::Path, loose: LooseFaces) -> Result<(Shape, Vec<String>)> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let text = std::fs::read(path).map_err(|_| Failure::Unreadable);
    text.and_then(|t| shape_in(&t, loose)).map_err(|e| {
        SolidError(match e {
            Failure::Unreadable => format!("{name} could not be read as IGES. Export it again from the CAD system."),
            Failure::NoSolid => format!("{name} contains no solid."),
        })
    })
}

/// The same for a text in memory.
pub fn parse(text: &[u8], loose: LooseFaces) -> Result<(Shape, Vec<String>)> {
    shape_in(text, loose).map_err(|e| {
        SolidError(match e {
            Failure::Unreadable => "The text is not a whole IGES file.".into(),
            Failure::NoSolid => "The file contains no solid.".into(),
        })
    })
}

/// The STEP text of an IGES text, for looking into what was read.
#[doc(hidden)]
pub fn as_step(text: &[u8], loose: LooseFaces) -> Option<String> {
    built(text, loose).ok().map(|b| step::write(&b.model))
}

/// The faces and edges of a file, how many solids the file itself holds, and what could not be read.
fn model_in(text: &[u8], loose: LooseFaces) -> std::result::Result<(Model, usize, Vec<String>), Failure> {
    let file = file::File::parse(text).map_err(|e| match e {
        file::Broken::Empty => Failure::NoSolid,
        file::Broken::CutShort | file::Broken::OtherForm => Failure::Unreadable,
    })?;
    let mut builder = faces::Builder::new(&file);
    builder.read();
    let given = builder.model.items.iter().filter(|i| matches!(i, Item::Solid(_))).count();
    if loose == LooseFaces::Joined {
        sew::join(&mut builder.model, builder.near);
    }
    Ok((builder.model, given, builder.notes))
}

struct Built {
    model: Model,
    shape: Shape,
    notes: Vec<String>,
}

fn shape_in(text: &[u8], loose: LooseFaces) -> std::result::Result<(Shape, Vec<String>), Failure> {
    built(text, loose).map(|b| (b.shape, b.notes))
}

fn built(text: &[u8], loose: LooseFaces) -> std::result::Result<Built, Failure> {
    let (mut model, given, mut notes) = model_in(text, loose)?;
    if model.items.is_empty() {
        return Err(Failure::NoSolid);
    }
    let build = |model: &Model| Shape::parse_step(step::write(model).as_bytes()).map_err(|_| Failure::NoSolid);
    let (mut shape, mut more) = build(&model)?;
    if loose == LooseFaces::Joined && set_right(&mut model, given, &shape) {
        (shape, more) = build(&model)?;
    }
    let lost = more.iter().filter(|n| n.starts_with("Face")).count();
    if lost > 0 {
        // The numbers in these notes are those of the text in between, which nobody sees.
        notes.push(format!("{lost} faces with damaged borders could not be built and are missing."));
    }
    Ok(Built { model, shape, notes })
}

/// Nothing in loose faces tells inside from outside. Joined to solids, those that came out inside out are turned over,
/// and one that lies within another is a hollow of it. The first solids are those `given` in the file, which are right as
/// they are. Says whether there was anything to do.
fn set_right(model: &mut Model, given: usize, shape: &Shape) -> bool {
    let mut made: Vec<usize> = (0..model.items.len()).filter(|&i| matches!(model.items[i], Item::Solid(_))).collect();
    if made.len() != shape.solid_count() {
        return false;
    }
    made.drain(..given);
    let mut changed = false;
    let mut round: Vec<Vec<usize>> = vec![Vec::new(); made.len()];
    let solids: Vec<Option<Shape>> = (given..given + made.len()).map(|k| shape.solid(k)).collect();
    for (k, solid) in solids.iter().enumerate() {
        let Some(solid) = solid else { continue };
        if let Item::Solid(shells) = &mut model.items[made[k]]
            && shells.len() == 1
            && is_inside_out(solid)
        {
            shells[0].iter_mut().for_each(|u| u.flipped = !u.flipped);
            changed = true;
        }
        let own = solid.bbox();
        for (o, other) in solids.iter().enumerate().filter(|&(o, _)| o != k) {
            let Some(other) = other else { continue };
            let room = other.bbox();
            let fits = (0..3).all(|i| room[i] < own[i] && own[i + 3] < room[i + 3]);
            if fits && first_corner(model, made[k]).is_some_and(|p| other.classifier().place(p, 1e-6) == Place::Inside) {
                round[k].push(o);
            }
        }
    }
    // A hollow lies in an odd number of others; it belongs to the one of them that lies deepest.
    for k in 0..made.len() {
        let Some(&holder) = round[k].iter().max_by_key(|&&o| round[o].len()).filter(|_| round[k].len() % 2 == 1) else { continue };
        let Item::Solid(hollow) = std::mem::replace(&mut model.items[made[k]], Item::Shell(Vec::new())) else { continue };
        if let Item::Solid(shells) = &mut model.items[made[holder]] {
            shells.extend(hollow);
            changed = true;
        }
    }
    model.items.retain(|item| !matches!(item, Item::Shell(faces) if faces.is_empty()));
    changed
}

/// Told from a mesh: the exact volume can take minutes on free-form faces, and only its sign is wanted.
fn is_inside_out(solid: &Shape) -> bool {
    let b = solid.bbox();
    let size = maths::dist([b[0], b[1], b[2]], [b[3], b[4], b[5]]);
    solid.mesh(size * 1e-3, 0.3).volume() < 0.0
}

fn first_corner(model: &Model, item: usize) -> Option<maths::V3> {
    let Item::Solid(shells) = &model.items[item] else { return None };
    let face = &model.faces[shells.first()?.first()?.face];
    let corner = face.loops.iter().flat_map(|l| &l.steps).next().map(|s| model.vertices[model.edges[s.edge].ends[0]]);
    Some(corner.unwrap_or_else(|| face.surface.point([0.0, 0.0])))
}
