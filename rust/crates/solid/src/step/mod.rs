//! Reading of STEP files (ISO 10303-21, the application protocols 203, 214 and 242).

mod assembly;
pub mod exchange;
mod geometry;
mod solids;

use rustc_hash::FxHashMap;

use crate::topology::{Item, Shape};

/// Why no shape came out of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    NotStep,
    NoSolid,
}

/// The shape a STEP text describes, and notes on what of it could not be read.
pub fn parse(text: &[u8]) -> Result<(Shape, Vec<String>), Failure> {
    let file = exchange::Exchange::parse(text).ok_or(Failure::NotStep)?;
    let plan = assembly::plan(&file);
    let mut solids = solids::Solids::new(&file);
    let mut known: FxHashMap<exchange::Id, Vec<Item>> = FxHashMap::default();
    let mut items: Vec<(Item, usize)> = Vec::new();
    for shown in &plan.shown {
        let found = known.entry(shown.item).or_insert_with(|| solids.items(shown.item, shown.units));
        items.extend(found.iter().map(|&i| (i, shown.placement)));
    }
    // A shell both named on its own and part of a solid, or an item shown twice at one place, is still one thing.
    let mut seen = rustc_hash::FxHashSet::default();
    items.retain(|i| seen.insert(*i));
    let mut shape = Shape::gather(&solids.builder.shape, &items, &plan.placements);
    shape.turn_hollows();
    if shape.faces.is_empty() { Err(Failure::NoSolid) } else { Ok((shape, solids.notes)) }
}
