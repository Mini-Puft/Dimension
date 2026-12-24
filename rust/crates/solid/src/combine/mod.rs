//! Cutting and joining solids.

mod arrange;
mod loops;
mod meet;
mod near;
mod select;
mod split;
#[cfg(test)]
mod tests;
mod tidy;
mod tools;
mod trace;

use std::borrow::Cow;

use crate::math::Placement;
use crate::topology::*;
use crate::track::HALVINGS;
use crate::{Result, SolidError};
use select::{Operation, select};

impl Shape {
    /// Whether the way of some edge over its face could not be followed. To cut along it would take for ever.
    fn has_a_wild_border(&self) -> bool {
        self.faces.iter().flat_map(|f| f.wires.iter().flat_map(|w| &w.coedges)).any(|c| {
            let edge = &self.edges[c.edge];
            c.track.bulge.len() > HALVINGS && edge.curve.as_ref().is_some_and(|curve| c.track.bulge.len() > curve.stops(edge.range).len() + HALVINGS / 2)
        })
    }

    /// What is left of the shape outside of `tool`.
    pub fn cut(&self, tool: &Shape) -> Result<Shape> {
        self.combined(tool, Operation::Cut)
    }

    /// What the shape and `tool` have in common.
    pub fn common(&self, tool: &Shape) -> Result<Shape> {
        self.combined(tool, Operation::Common)
    }

    /// Joined.
    pub fn fuse(&self, other: &Shape) -> Result<Shape> {
        self.combined(other, Operation::Fuse)
    }

    fn combined(&self, other: &Shape, operation: Operation) -> Result<Shape> {
        if operation == Operation::Fuse {
            return self.fused(other);
        }
        // Solid by solid: parts of an assembly may touch each other, which is none of the tool's business.
        let count = self.solid_count();
        if count == 1 {
            return pair(self, other, operation);
        }
        let parts: Result<Vec<Shape>> = (0..count).filter_map(|k| self.solid(k)).map(|solid| pair(&solid, other, operation)).collect();
        Ok(Shape::compound(&parts?))
    }

    /// Solids of the one shape are joined to those of the other that they overlap or touch along a face. Parts of one
    /// assembly stay apart, however closely they lie together.
    fn fused(&self, other: &Shape) -> Result<Shape> {
        let split = |s: &Shape| -> Vec<Shape> { (0..s.solid_count()).filter_map(|k| s.solid(k)).collect() };
        let mut parts = split(self);
        let count = parts.len();
        parts.extend(split(other));
        let boxes: Vec<[f64; 6]> = parts.iter().map(Shape::bbox).collect();
        let near = |a: &[f64; 6], b: &[f64; 6]| (0..3).all(|k| a[k] <= b[k + 3] + 1e-3 && b[k] <= a[k + 3] + 1e-3);
        // Pairs that become one solid, each found once.
        let mut joined: Vec<(usize, usize, Shape)> = Vec::new();
        for a in 0..count {
            for b in (count..parts.len()).filter(|&b| near(&boxes[a], &boxes[b])) {
                let both = pair(&parts[a], &parts[b], Operation::Fuse)?;
                if both.solid_count() == 1 {
                    joined.push((a, b, both));
                }
            }
        }
        let mut made = Vec::new();
        let mut taken = vec![false; parts.len()];
        for first in 0..parts.len() {
            if taken[first] {
                continue;
            }
            taken[first] = true;
            let mut group = vec![first];
            let mut grown: Option<Shape> = None;
            while let Some((a, b, both)) = joined.iter().find(|(a, b, _)| group.contains(a) != group.contains(b)) {
                let new = if group.contains(a) { *b } else { *a };
                grown = Some(match grown {
                    None => both.clone(),
                    Some(solid) => pair(&solid, &parts[new], Operation::Fuse)?,
                });
                taken[new] = true;
                group.push(new);
            }
            made.push(grown.unwrap_or_else(|| parts[first].clone()));
        }
        Ok(tidy::tidy(&Shape::compound(&made)))
    }
}

/// The shape with every face looking out of the material by itself. In files a shell may use a face turned over, and two
/// shells may use the same one from both sides; then each gets its own.
fn upright(shape: &Shape) -> Cow<'_, Shape> {
    let turned = |s: &Shell| s.faces.iter().any(|u| u.flipped);
    if !shape.shells.iter().any(turned) {
        return Cow::Borrowed(shape);
    }
    let mut made = shape.clone();
    let mut looks: Vec<Option<bool>> = vec![None; made.faces.len()];
    for shell in &mut made.shells {
        for u in &mut shell.faces {
            if looks[u.face].is_some_and(|look| look != u.flipped) {
                made.faces.push(shape.faces[u.face].clone());
                looks.push(None);
                u.face = made.faces.len() - 1;
            }
            if looks[u.face].is_none() {
                looks[u.face] = Some(u.flipped);
                made.faces[u.face].reversed ^= u.flipped;
            }
            u.flipped = false;
        }
    }
    Cow::Owned(made)
}

/// Cuts or joins two shapes of which each is free of contact within itself.
fn pair(a: &Shape, b: &Shape, operation: Operation) -> Result<Shape> {
    let (a, b) = (&*upright(a), &*upright(b));
    if a.has_a_wild_border() || b.has_a_wild_border() {
        return Err(SolidError("the solids could not be combined: the border of a face is damaged".into()));
    }
    let mut both = a.clone();
    let second = [a.faces.len(), a.edges.len()];
    both.append(b);
    let found = select(&both, second, [a, b], operation).map_err(|e| SolidError(format!("the solids could not be combined: {e}")))?;
    if found.untouched {
        return Ok(a.clone());
    }
    let mut made = found.net;
    // Faces that are turned over belong to one shell of the result only.
    for c in found.shells.iter().flatten().filter(|c| c.flipped) {
        made.faces[c.sheet].reversed ^= true;
    }
    made.shells = found.shells.iter().map(|s| Shell { faces: s.iter().map(|c| FaceUse { face: c.sheet, flipped: false }).collect() }).collect();
    made.solids = found.solids.into_iter().map(|shells| Solid { shells }).collect();
    let items: Vec<(Item, usize)> = (0..made.solids.len()).map(|s| (Item::Solid(s), 0)).collect();
    Ok(Shape::gather(&made, &items, &[Placement::IDENTITY]))
}
