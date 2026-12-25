//! The largest empty area of a sheet: what makes a sheet look as if everything had slid to one side.

use dimension_geom::geom2d::{self as g, Box2};

use crate::Layout;

/// Edge of the squares the sheet is looked at in, in mm.
const SQUARE: f64 = 5.0;

/// How much of the sheet inside its border the largest empty rectangle takes, from 0 to 1.
pub fn emptiest(layout: &Layout, revisions: Option<Box2>) -> f64 {
    let border = layout.border;
    let [across, up] = [0, 1].map(|k| (((border[k + 2] - border[k]) / SQUARE).floor() as usize).max(1));
    let mut taken = vec![false; across * up];
    let mut fill = |b: Box2| {
        let at = |v: f64, k: usize, most: usize| (((v - border[k]) / SQUARE).floor().max(0.0) as usize).min(most - 1);
        for y in at(b[1], 1, up)..=at(b[3], 1, up) {
            for x in at(b[0], 0, across)..=at(b[2], 0, across) {
                taken[y * across + x] = true;
            }
        }
    };
    layout.views.values().map(|v| v.bbox()).chain([layout.title]).chain(revisions).for_each(&mut fill);
    for placed in &layout.placed {
        placed.texts.iter().for_each(|t| fill(t.bounds(0.0)));
        if placed.kind == "table" || placed.id == "parts_list" {
            placed.bounds().into_iter().for_each(&mut fill);
        }
        for (a, b, _) in placed.segments(None) {
            let steps = (g::dist(a, b) / SQUARE).ceil().max(1.0) as usize;
            (0..=steps).map(|n| g::lerp(a, b, n as f64 / steps as f64)).for_each(|p| fill([p[0], p[1], p[0], p[1]]));
        }
    }
    largest(&taken, across) as f64 / (across * up) as f64
}

/// The most squares a rectangle without a taken one has.
fn largest(taken: &[bool], across: usize) -> usize {
    let mut heights = vec![0usize; across];
    let mut most = 0;
    for row in taken.chunks(across) {
        for (height, full) in heights.iter_mut().zip(row) {
            *height = if *full { 0 } else { *height + 1 };
        }
        // For each column the widest stretch that is at least as high.
        for (x, &height) in heights.iter().enumerate().filter(|(_, h)| **h > 0) {
            let left = heights[..x].iter().rev().take_while(|h| **h >= height).count();
            let right = heights[x + 1..].iter().take_while(|h| **h >= height).count();
            most = most.max(height * (left + right + 1));
        }
    }
    most
}

#[cfg(test)]
mod tests {
    use super::largest;

    #[test]
    fn the_largest_empty_rectangle_is_found() {
        let row = |text: &str| text.chars().map(|c| c == '#').collect::<Vec<_>>();
        let grid = ["..#..", "..#..", ".....", "#...."].map(row).concat();
        assert_eq!(largest(&grid, 5), 8);
        assert_eq!(largest(&row("####"), 2), 0);
    }
}
