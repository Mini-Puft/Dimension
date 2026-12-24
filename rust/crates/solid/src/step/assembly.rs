//! Which solids a STEP file shows, and where: products, assemblies, related and mapped representations.

use rustc_hash::{FxHashMap, FxHashSet};

use super::exchange::{Exchange, Id, Value};
use super::geometry::{Geometry, Units};
use crate::math::{Frame, Placement};

/// A representation item to show, the units it is written in, and the number of its placement.
#[derive(Debug, Clone, Copy)]
pub struct Shown {
    pub item: Id,
    pub units: Units,
    pub placement: usize,
}

#[derive(Debug)]
pub struct Plan {
    pub shown: Vec<Shown>,
    /// The first one is always "not moved"; all others belong to one use of one part.
    pub placements: Vec<Placement>,
}

/// One use of a product in another one.
struct Use {
    child: Id,
    placement: Placement,
}

struct Walk<'a> {
    file: &'a Exchange,
    plan: Plan,
    /// Representations of each product definition.
    shapes: FxHashMap<Id, Vec<Id>>,
    uses: FxHashMap<Id, Vec<Use>>,
    /// Representations that stand for the same thing.
    same: FxHashMap<Id, Vec<Id>>,
    /// Representations placed in others without a product use.
    inside: FxHashMap<Id, Vec<(Id, Placement)>>,
}

/// Assemblies nested deeper than this refer to themselves.
const DEEPEST: usize = 64;

pub fn plan(file: &Exchange) -> Plan {
    let mut walk = Walk {
        file,
        plan: Plan { shown: Vec::new(), placements: vec![Placement::IDENTITY] },
        shapes: FxHashMap::default(),
        uses: FxHashMap::default(),
        same: FxHashMap::default(),
        inside: FxHashMap::default(),
    };
    let products = walk.read_structure();
    let children: FxHashSet<Id> = walk.uses.values().flatten().map(|u| u.child).collect();
    for product in products {
        if !children.contains(&product) {
            walk.product(product, 0, 0);
        }
    }
    if walk.plan.shown.is_empty() {
        walk.loose_representations();
    }
    if walk.plan.shown.is_empty() {
        // Not even that: take every solid there is.
        for (item, record) in file.iter() {
            if ["MANIFOLD_SOLID_BREP", "BREP_WITH_VOIDS", "FACETED_BREP", "SHELL_BASED_SURFACE_MODEL"].iter().any(|k| record.is(k)) {
                walk.plan.shown.push(Shown { item, units: Units::PLAIN, placement: 0 });
            }
        }
    }
    walk.plan
}

fn reference(v: &[Value], i: usize) -> Option<Id> {
    v.get(i)?.reference()
}

impl Walk<'_> {
    /// Fills the tables; returns the product definitions that have a shape or parts, in file order.
    fn read_structure(&mut self) -> Vec<Id> {
        let file = self.file;
        // What a "product definition shape" is the shape of: a product, or one use of a product.
        let mut owner: FxHashMap<Id, Id> = FxHashMap::default();
        for (id, r) in file.all("PRODUCT_DEFINITION_SHAPE") {
            if let Some(of) = reference(&r.parts[0].1, 2) {
                owner.insert(id, of);
            }
        }
        for (_, r) in file.all("SHAPE_DEFINITION_REPRESENTATION") {
            let v = &r.parts[0].1;
            if let (Some(product), Some(shape)) = (reference(v, 0).and_then(|d| owner.get(&d)), reference(v, 1)) {
                self.shapes.entry(*product).or_default().push(shape);
            }
        }
        let mut placed: FxHashMap<Id, Id> = FxHashMap::default();
        let mut used_up: FxHashSet<Id> = FxHashSet::default();
        for (_, r) in file.all("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION") {
            let v = &r.parts[0].1;
            if let (Some(relation), Some(of)) = (reference(v, 0), reference(v, 1).and_then(|d| owner.get(&d))) {
                placed.insert(*of, relation);
                used_up.insert(relation);
            }
        }
        for (id, r) in file.all("NEXT_ASSEMBLY_USAGE_OCCURRENCE") {
            let v = &r.parts[0].1;
            let (Some(parent), Some(child)) = (reference(v, 3), reference(v, 4)) else { continue };
            let placement = placed.get(&id).and_then(|&relation| self.relation(relation, self.shapes.get(&child)));
            self.uses.entry(parent).or_default().push(Use { child, placement: placement.unwrap_or(Placement::IDENTITY) });
        }
        for (id, r) in file.iter() {
            let Some((a, b)) = related(file, id) else { continue };
            if used_up.contains(&id) {
                continue;
            }
            if r.is("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION") {
                if let Some(p) = self.relation(id, None) {
                    self.inside.entry(b).or_default().push((a, p));
                }
            } else {
                self.same.entry(a).or_default().push(b);
                self.same.entry(b).or_default().push(a);
            }
        }
        let with_shape = |id: &Id| self.shapes.contains_key(id) || self.uses.contains_key(id);
        file.iter().map(|(id, _)| id).filter(with_shape).collect()
    }

    /// The placement a relationship describes, from the representation of the part into that of the whole.
    fn relation(&self, id: Id, child: Option<&Vec<Id>>) -> Option<Placement> {
        let (first, second) = related(self.file, id)?;
        let transformation = reference(self.file.get(id)?.part("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION")?, 0)?;
        let v = self.file.get(transformation)?.part("ITEM_DEFINED_TRANSFORMATION");
        let Some(v) = v else {
            let (to, scale) = self.geometry(second).target(transformation)?;
            return Some(Placement::between(&Frame::WORLD, &to, scale));
        };
        let from = self.geometry(first).frame(reference(v, 2)?)?;
        let to = self.geometry(second).frame(reference(v, 3)?)?;
        // Some writers name the whole first.
        let turned_round = child.is_some_and(|c| c.contains(&second) && !c.contains(&first));
        Some(if turned_round { Placement::between(&to, &from, 1.0) } else { Placement::between(&from, &to, 1.0) })
    }

    fn geometry(&self, representation: Id) -> Geometry<'_> {
        let context = self.file.get(representation).and_then(|r| reference(&r.parts[0].1, 2));
        Geometry { file: self.file, units: context.map_or(Units::PLAIN, |c| Units::of_context(self.file, c)) }
    }

    fn place(&mut self, within: usize, by: &Placement) -> usize {
        let made = self.plan.placements[within].after(by);
        if made.is_identity() {
            return 0;
        }
        self.plan.placements.push(made);
        self.plan.placements.len() - 1
    }

    fn product(&mut self, id: Id, placement: usize, depth: usize) {
        let mut seen = FxHashSet::default();
        for shape in self.shapes.get(&id).cloned().unwrap_or_default() {
            self.representation(shape, placement, &mut seen, depth);
        }
        if depth < DEEPEST {
            for k in 0..self.uses.get(&id).map_or(0, Vec::len) {
                let Use { child, placement: by } = self.uses[&id][k];
                let at = self.place(placement, &by);
                self.product(child, at, depth + 1);
            }
        }
    }

    fn representation(&mut self, id: Id, placement: usize, seen: &mut FxHashSet<Id>, depth: usize) {
        if !seen.insert(id) || depth > DEEPEST {
            return;
        }
        let units = self.geometry(id).units;
        let items: Vec<Id> = self.file.get(id).and_then(|r| r.parts[0].1.get(1)).map(|v| v.references().collect()).unwrap_or_default();
        for item in items {
            let Some(record) = self.file.get(item) else { continue };
            if let Some(v) = record.part("MAPPED_ITEM") {
                if let Some((inner, by)) = self.mapped(v, id) {
                    let at = self.place(placement, &by);
                    self.representation(inner, at, &mut FxHashSet::default(), depth + 1);
                }
            } else {
                self.plan.shown.push(Shown { item, units, placement });
            }
        }
        for other in self.same.get(&id).cloned().unwrap_or_default() {
            self.representation(other, placement, seen, depth);
        }
        for (inner, by) in self.inside.get(&id).cloned().unwrap_or_default() {
            let at = self.place(placement, &by);
            self.representation(inner, at, &mut FxHashSet::default(), depth + 1);
        }
    }

    /// The representation a mapped item repeats, and the way from its origin to the target.
    fn mapped(&self, v: &[Value], within: Id) -> Option<(Id, Placement)> {
        let map = self.file.get(reference(v, 1)?)?.part("REPRESENTATION_MAP")?;
        let inner = reference(map, 1)?;
        let from = self.geometry(inner).frame(reference(map, 0)?).unwrap_or(Frame::WORLD);
        let (to, scale) = self.geometry(within).target(reference(v, 2)?)?;
        Some((inner, Placement::between(&from, &to, scale)))
    }

    /// Shape representations of files without products, except those that only serve others.
    fn loose_representations(&mut self) {
        let file = self.file;
        let mapped: FxHashSet<Id> = file.all("REPRESENTATION_MAP").filter_map(|(_, r)| reference(&r.parts[0].1, 1)).collect();
        let inner: FxHashSet<Id> = self.inside.values().flatten().map(|i| i.0).collect();
        let mut seen = FxHashSet::default();
        for (id, r) in file.iter() {
            if r.keyword().ends_with("SHAPE_REPRESENTATION") && r.parts[0].1.len() == 3 && !mapped.contains(&id) && !inner.contains(&id) {
                self.representation(id, 0, &mut seen, 0);
            }
        }
    }
}

/// The two representations of a relationship between representations.
fn related(file: &Exchange, id: Id) -> Option<(Id, Id)> {
    let r = file.get(id)?;
    let v = r.part("REPRESENTATION_RELATIONSHIP").or_else(|| (r.parts.len() == 1).then(|| r.part("SHAPE_REPRESENTATION_RELATIONSHIP")).flatten())?;
    Some((reference(v, 2)?, reference(v, 3)?))
}
