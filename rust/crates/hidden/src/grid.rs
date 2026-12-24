//! Finds quickly which boxes in the view lie round a place.

use crate::vec::V2;

pub struct Grid {
    lo: V2,
    cell: f64,
    size: [usize; 2],
    cells: Vec<Vec<u32>>,
}

impl Grid {
    /// `boxes` are the lowest and highest corners; empty ones are left out.
    pub fn new(boxes: &[[V2; 2]]) -> Grid {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for b in boxes {
            for k in 0..2 {
                lo[k] = lo[k].min(b[0][k]);
                hi[k] = hi[k].max(b[1][k]);
            }
        }
        if !lo[0].is_finite() || !hi[0].is_finite() || !lo[1].is_finite() || !hi[1].is_finite() {
            return Grid { lo: [0.0; 2], cell: 1.0, size: [0, 0], cells: Vec::new() };
        }
        let across = (boxes.len() as f64 * 2.0).sqrt().clamp(1.0, 512.0);
        let cell = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / across).max(1e-9);
        let size = [0, 1].map(|k| ((hi[k] - lo[k]) / cell) as usize + 1);
        let mut made = Grid { lo, cell, size, cells: vec![Vec::new(); size[0] * size[1]] };
        for (i, b) in boxes.iter().enumerate() {
            if b[0][0] <= b[1][0] {
                let [x, y] = made.range(*b);
                for j in y[0]..=y[1] {
                    for k in x[0]..=x[1] {
                        made.cells[j * size[0] + k].push(i as u32);
                    }
                }
            }
        }
        made
    }

    fn range(&self, b: [V2; 2]) -> [[usize; 2]; 2] {
        [0, 1].map(|k| b.map(|p| (((p[k] - self.lo[k]) / self.cell).max(0.0) as usize).min(self.size[k] - 1)))
    }

    /// The boxes that may hold the point.
    pub fn at(&self, p: V2) -> &[u32] {
        let far = |k: usize| p[k] < self.lo[k] - self.cell || p[k] > self.lo[k] + self.cell * (self.size[k] as f64 + 1.0);
        if self.cells.is_empty() || far(0) || far(1) {
            return &[];
        }
        let [x, y] = self.range([p, p]);
        &self.cells[y[0] * self.size[0] + x[0]]
    }

    /// The boxes that may meet this one, each once, in rising order.
    pub fn meeting(&self, b: [V2; 2], out: &mut Vec<u32>) {
        out.clear();
        if self.cells.is_empty() {
            return;
        }
        let [x, y] = self.range(b);
        for j in y[0]..=y[1] {
            for k in x[0]..=x[1] {
                out.extend(&self.cells[j * self.size[0] + k]);
            }
        }
        if y[0] != y[1] || x[0] != x[1] {
            out.sort_unstable();
            out.dedup();
        }
    }
}
