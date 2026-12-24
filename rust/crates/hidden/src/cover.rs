//! Whether something lies between a point and the viewer.

use crate::grid::Grid;
use crate::meet::NEAR;
use crate::path::Pass;
use crate::scene::{Piece, Scene, Sheet};
use crate::vec::*;

/// A sheet has to lie this far in front, in millimetres, to hide something: faces that touch do not hide the lines
/// where they touch.
pub const FRONT: f64 = 1e-5;
/// Beyond this many times the looseness a depth is real, however steep the face.
const STEEP: f64 = 100.0;

pub struct Cover<'s, 'a> {
    scene: &'s Scene<'a>,
    grid: Grid,
}

impl<'s, 'a> Cover<'s, 'a> {
    pub fn new(scene: &'s Scene<'a>) -> Cover<'s, 'a> {
        let boxes: Vec<[V2; 2]> = scene.sheets.iter().map(|s| [s.lo.map(|x| x - 1e-4), s.hi.map(|x| x + 1e-4)]).collect();
        Cover { scene, grid: Grid::new(&boxes) }
    }

    /// Whether the point `t` of a piece is hidden.
    pub fn hides(&self, piece: &Piece, t: f64) -> bool {
        let (p, way) = piece.path.d1(t);
        let length = norm2(flat(way)).max(1e-300);
        let across = [-way[1] / length, way[0] / length];
        self.grid.at(flat(p)).iter().any(|&s| {
            let sheet = &self.scene.sheets[s as usize];
            sheet.top > p[2] + FRONT && self.covers(s as usize, sheet, piece, p, across)
        })
    }

    fn covers(&self, id: usize, sheet: &Sheet, piece: &Piece, p: V3, across: V2) -> bool {
        let own = piece.sheets.contains(&id);
        let single = sheet.form.single();
        // A sheet with one layer cannot hide its own border.
        if own && single {
            return false;
        }
        let place = flat(p);
        let near = NEAR + piece.loose;
        let front = p[2] + FRONT + piece.loose;
        let mut slack = 0.0;
        let (count, q) = match self.layers(sheet, place, near) {
            Ok(n) => (n, place),
            Err(loose) => {
                slack = piece.loose + loose;
                // On the border: what the sheet covers next to it, on either side, it covers here as well. Of its own
                // layers only those count that go on beyond the border.
                let step = 4.0 * near + 2.0 * self.loose(sheet);
                let sides = [1.0, -1.0].map(|k| along2(place, across, k * step)).map(|q| (self.layers(sheet, q, 0.0).unwrap_or_default(), q));
                if (sides[0].0.abs() > sides[1].0.abs()) != own { sides[0] } else { sides[1] }
            }
        };
        if count == 0 {
            return false;
        }
        // Next to a border that lies off its faces, a face is in doubt by as much. Seen at a steep angle that is a far
        // greater depth, so it is measured square to the face.
        let touches = |z: f64, uv: Option<V2>| {
            slack > FRONT && z < p[2] + STEEP * slack && {
                let (surface, at) = (&self.scene.model.shape.faces[sheet.face].surface, self.scene.view.back(p));
                dist(surface.point(surface.invert(at, uv)), at) <= slack
            }
        };
        if single {
            // The step aside is only for the border: on a steep sheet it would change the depth by more than itself.
            return sheet.form.depth(place, sheet.side).or_else(|| sheet.form.depth(q, sheet.side)).is_some_and(|z| z > front && !touches(z, None));
        }
        let view = &self.scene.view;
        let model = self.scene.model;
        let depths = |q: V2| -> Vec<(f64, Option<V2>)> {
            match &sheet.net {
                Some(net) => net.layers(q, sheet.side).into_iter().map(|(z, uv)| (z, Some(uv))).collect(),
                None => sheet.form.depths(q, sheet.side).into_iter().map(|z| (z, None)).collect(),
            }
        };
        let mut deep = depths(q);
        if q != place {
            let there = depths(place);
            if there.len() == deep.len() {
                deep.iter_mut().zip(there).for_each(|(d, t)| d.0 = t.0);
            }
        }
        let sure = deep.len() <= count.unsigned_abs() as usize;
        deep.into_iter().filter(|d| d.0 > front).any(|(z, uv)| {
            let there = || uv.unwrap_or_else(|| model.shape.faces[sheet.face].surface.invert(view.back([q[0], q[1], z]), None));
            (sure || model.holds(sheet.face, there())) && !touches(z, uv)
        })
    }

    fn loose(&self, sheet: &Sheet) -> f64 {
        sheet.border.iter().map(|b| self.scene.pieces[b.0].loose).fold(0.0, f64::max)
    }

    /// How many layers of a sheet lie at a place in the view; on its border, how far that is in doubt.
    fn layers(&self, sheet: &Sheet, q: V2, near: f64) -> Result<i32, f64> {
        if (0..2).any(|k| q[k] < sheet.lo[k] - near || q[k] > sheet.hi[k] + near) {
            return Ok(0);
        }
        let mut count = 0;
        for &(p, a, left) in &sheet.border {
            let piece = &self.scene.pieces[p];
            match piece.arcs[a].pass(&piece.path, q, if near > 0.0 { near + piece.loose } else { 0.0 }) {
                Pass::On => return Err(piece.loose),
                Pass::Through(up) => count += if up == left { 1 } else { -1 },
                Pass::Beside => {}
            }
        }
        Ok(count)
    }
}
