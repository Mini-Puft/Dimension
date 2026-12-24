//! The bodies that sections cut with.

use super::arrange::SAME;
use crate::curve::Curve;
use crate::math::*;
use crate::surface::Surface;
use crate::topology::*;
use crate::track::Track;
use crate::{Result, SolidError};

/// Corners are numbered x + 2 y + 4 z. Each edge runs along a direction from its first corner.
const EDGES: [[usize; 2]; 12] = [[0, 4], [4, 6], [2, 6], [0, 2], [1, 5], [5, 7], [3, 7], [1, 3], [0, 1], [4, 5], [2, 3], [6, 7]];
/// Direction of the normal of each face, whether it looks against it, a corner on it, and its edges in counting order.
const FACES: [(usize, bool, usize, [usize; 4]); 6] =
    [(0, true, 0, [0, 1, 2, 3]), (0, false, 1, [4, 5, 6, 7]), (1, true, 0, [8, 4, 9, 0]), (1, false, 2, [10, 6, 11, 2]), (2, true, 0, [3, 10, 7, 8]), (2, false, 4, [1, 11, 5, 9])];

impl Shape {
    /// A box from `origin`: `size[0]` along `x`, `size[1]` along `z` cross `x`, `size[2]` along `z`.
    pub fn block(origin: Vec3, z: Vec3, x: Vec3, size: Vec3) -> Result<Shape> {
        if unit(z).is_none() || unit(x).is_none() || size.iter().any(|s| s.is_nan() || *s <= SAME) {
            return Err(SolidError("a block needs three sizes above zero and two directions".into()));
        }
        let f = Frame::new(origin, z, Some(x));
        let dirs = [f.x, f.y, f.z];
        let corner = |c: usize| f.point(std::array::from_fn(|k| if c >> k & 1 == 1 { size[k] } else { 0.0 }));
        let mut made = Shape { vertices: (0..8).map(corner).collect(), ..Shape::default() };
        for ends in EDGES {
            let axis = (ends[0] ^ ends[1]).trailing_zeros() as usize;
            made.edges.push(Edge { curve: Some(Curve::Line { origin: corner(ends[0]), dir: dirs[axis] }), range: [0.0, size[axis]], ends });
        }
        for (axis, reversed, at, edges) in FACES {
            let frame = Frame { o: corner(at), x: dirs[(axis + 1) % 3], y: dirs[(axis + 2) % 3], z: dirs[axis] };
            let surface = Surface::Plane { frame };
            // Edges are counted against the walk with the face on the left.
            let mut coedges = Vec::new();
            for k in (0..4).rev() {
                let (e, before) = (edges[k], edges[(k + 1) % 4]);
                let edge = &made.edges[e];
                let starts = EDGES[before].contains(&edge.ends[0]);
                coedges.push(Coedge { edge: e, reversed: !starts, track: Track::trace(&surface, edge.curve.as_ref().expect("lines"), edge.range) });
            }
            made.faces.push(Face { surface, reversed, wires: vec![Wire { coedges, listing: Some(vec![3, 2, 1, 0]) }], range: Remembered::default() });
        }
        made.shells.push(Shell { faces: (0..6).map(|face| FaceUse { face, flipped: false }).collect() });
        made.solids.push(Solid { shells: vec![0] });
        made.items.push(Item::Solid(0));
        Ok(made)
    }

    /// Everything on one side of the plane through `point`: the side `direction` points to when `towards`, else the
    /// other. It is a block that reaches `reach` to all sides of the point, so it serves for parts smaller than that.
    pub fn half_space(point: Vec3, direction: Vec3, reach: f64, towards: bool) -> Result<Shape> {
        let f = Frame::new(point, direction, None);
        let origin = f.point([-reach, -reach, if towards { 0.0 } else { -reach }]);
        let mut made = Shape::block(origin, f.z, f.x, [2.0 * reach, 2.0 * reach, reach])?;
        // The face in the plane is measured from the point asked for.
        let face = &mut made.faces[if towards { 4 } else { 5 }];
        face.surface = Surface::Plane { frame: f };
        for c in face.wires.iter_mut().flat_map(|w| &mut w.coedges) {
            let edge = &made.edges[c.edge];
            c.track = Track::trace(&face.surface, edge.curve.as_ref().expect("lines"), edge.range);
        }
        Ok(made)
    }
}
