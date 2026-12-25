//! The picture of every tool: thin dark strokes for the part, one accent colour for the dimension or annotation.

use super::pad::Colour::{Amber, Blue, Green, Ink, Paper, Red, Rgb};
use super::pad::{Pad, PathBuilder, Template, rounded, turn};

/// An open folder.
pub fn open(p: &mut Pad) {
    p.part(1.6);
    p.poly([(3.0, 26.0), (3.0, 7.0), (11.0, 7.0), (14.0, 11.0), (26.0, 11.0), (26.0, 26.0)]);
    p.pen(Blue, 1.6);
    p.brush(Paper);
    p.poly([(3.0, 26.0), (8.0, 16.0), (30.0, 16.0), (25.0, 26.0)]);
}

/// An arrow bringing a solid model in.
pub fn import(p: &mut Pad) {
    p.part(1.6);
    p.poly([(19.0, 9.0), (28.0, 14.0), (28.0, 24.0), (19.0, 29.0), (10.0, 24.0), (10.0, 14.0)]);
    p.line([(10.0, 14.0), (19.0, 19.0), (28.0, 14.0)]);
    p.line([(19.0, 19.0), (19.0, 29.0)]);
    p.dim(2.4);
    p.line([(3.0, 3.0), (10.0, 8.5)]);
    p.arrow((14.0, 11.5), (1.0, 0.78), 7.5);
}

/// A diskette.
pub fn save(p: &mut Pad) {
    p.part(1.6);
    p.poly([(4.0, 4.0), (23.0, 4.0), (28.0, 9.0), (28.0, 28.0), (4.0, 28.0)]);
    p.rect(10.0, 4.0, 10.0, 7.0);
    p.no_pen();
    p.brush(Ink);
    p.rect(16.0, 5.5, 2.4, 4.0);
    p.dim(1.6);
    p.rect(8.5, 16.0, 15.0, 12.0);
    p.line([(11.5, 20.0), (20.5, 20.0)]);
    p.line([(11.5, 24.0), (20.5, 24.0)]);
}

/// A page with an arrow leaving it.
pub fn export(p: &mut Pad) {
    p.part(1.6);
    p.line([(22.0, 13.0), (22.0, 9.0), (16.0, 3.0), (4.0, 3.0), (4.0, 29.0), (22.0, 29.0), (22.0, 23.0)]);
    p.line([(16.0, 3.0), (16.0, 9.0), (22.0, 9.0)]);
    p.dim(2.4);
    p.line([(11.0, 18.0), (24.0, 18.0)]);
    p.arrow((30.5, 18.0), (1.0, 0.0), 8.0);
}

pub fn undo(p: &mut Pad) {
    p.part(2.2);
    p.arc((16.0, 17.0), 9.0, 150.0, -220.0);
    p.no_pen();
    p.brush(Ink);
    p.poly([(3.0, 10.0), (12.0, 8.0), (9.0, 17.0)]);
}

pub fn redo(p: &mut Pad) {
    p.part(2.2);
    p.arc((16.0, 17.0), 9.0, 30.0, 220.0);
    p.no_pen();
    p.brush(Ink);
    p.poly([(29.0, 10.0), (20.0, 8.0), (23.0, 17.0)]);
}

/// A waste bin with a red cross on it.
pub fn delete(p: &mut Pad) {
    p.part(1.6);
    p.line([(5.0, 8.0), (27.0, 8.0)]);
    p.line([(12.0, 8.0), (12.0, 4.0), (20.0, 4.0), (20.0, 8.0)]);
    p.line([(7.0, 8.0), (9.0, 29.0), (23.0, 29.0), (25.0, 8.0)]);
    p.pen(Red, 2.4);
    p.line([(12.0, 14.0), (20.0, 24.0)]);
    p.line([(20.0, 14.0), (12.0, 24.0)]);
}

/// A dimension value with its upper and lower limits.
pub fn tolerance(p: &mut Pad) {
    p.text([0.0, 7.0, 17.0, 18.0], "25", 10.0, Ink);
    p.text([17.0, 2.0, 15.0, 13.0], "+.1", 7.0, Blue);
    p.text([17.0, 16.0, 15.0, 13.0], "-.1", 7.0, Blue);
}

/// A sheet with a tick over it.
pub fn check(p: &mut Pad) {
    p.part(1.5);
    p.rect(3.0, 5.0, 22.0, 24.0);
    p.line([(7.0, 11.0), (15.0, 11.0)]);
    p.line([(7.0, 16.0), (12.0, 16.0)]);
    p.pen(Green, 3.2);
    p.line([(11.0, 19.0), (17.0, 26.0), (30.0, 6.0)]);
}

/// Corner brackets around the sheet.
pub fn fit(p: &mut Pad) {
    p.part(2.0);
    for (cx, cy, sx, sy) in [(4.0, 4.0, 1.0, 1.0), (28.0, 4.0, -1.0, 1.0), (4.0, 28.0, 1.0, -1.0), (28.0, 28.0, -1.0, -1.0)] {
        p.line([(cx + 7.0 * sx, cy), (cx, cy), (cx, cy + 7.0 * sy)]);
    }
    p.dim(1.4);
    p.rect(10.0, 11.0, 12.0, 10.0);
}

/// A stack of drawings.
pub fn menu_file(p: &mut Pad) {
    p.part(1.5);
    p.line([(9.0, 8.0), (9.0, 3.0), (21.0, 3.0), (27.0, 9.0), (27.0, 24.0), (23.0, 24.0)]);
    p.brush(Paper);
    p.poly([(5.0, 8.0), (17.0, 8.0), (23.0, 14.0), (23.0, 29.0), (5.0, 29.0)]);
    p.line([(17.0, 8.0), (17.0, 14.0), (23.0, 14.0)]);
    p.dim(1.5);
    p.line([(9.0, 19.0), (19.0, 19.0)]);
    p.line([(9.0, 24.0), (19.0, 24.0)]);
}

/// An eye.
pub fn menu_look(p: &mut Pad) {
    p.part(1.8);
    let mut path = PathBuilder::new();
    path.move_to(2.0, 16.0);
    path.quad_to(16.0, 0.0, 30.0, 16.0);
    path.quad_to(16.0, 32.0, 2.0, 16.0);
    p.path(path.clone());
    p.no_pen();
    p.brush(Blue);
    p.circle((16.0, 16.0), 5.2);
    p.brush(Paper);
    p.circle((17.8, 14.2), 1.6);
}

/// A sheet with its border and title block.
pub fn menu_sheet(p: &mut Pad) {
    p.part(1.6);
    p.rect(2.0, 5.0, 28.0, 22.0);
    p.square_pen(Ink, 1.0);
    p.rect(5.0, 8.0, 22.0, 16.0);
    p.dim(1.5);
    p.rect(15.0, 17.0, 12.0, 7.0);
    p.line([(15.0, 20.5), (27.0, 20.5)]);
    p.line([(21.0, 17.0), (21.0, 20.5)]);
}

/// Front, top and side views in projection.
pub fn menu_views(p: &mut Pad) {
    p.part(1.7);
    p.rect(3.0, 14.0, 15.0, 14.0);
    p.rect(3.0, 3.0, 15.0, 7.0);
    p.rect(22.0, 14.0, 7.0, 14.0);
    p.dim(1.5);
    p.circle((10.5, 21.0), 3.6);
    p.dashed(Blue, 1.1);
    p.line([(8.0, 3.0), (8.0, 10.0)]);
    p.line([(13.0, 3.0), (13.0, 10.0)]);
    p.line([(22.0, 18.5), (29.0, 18.5)]);
    p.line([(22.0, 23.5), (29.0, 23.5)]);
}

/// A stepped part with a chain of two dimensions and the overall dimension under it.
pub fn menu_dimensions(p: &mut Pad) {
    p.part(1.8);
    p.poly([(4.0, 11.0), (4.0, 2.0), (28.0, 2.0), (28.0, 7.0), (16.0, 7.0), (16.0, 11.0)]);
    p.dim(1.1);
    p.line([(4.0, 14.0), (4.0, 30.0)]);
    p.line([(28.0, 10.0), (28.0, 30.0)]);
    p.line([(16.0, 14.0), (16.0, 21.0)]);
    p.line([(4.0, 18.5), (28.0, 18.5)]);
    p.line([(4.0, 27.0), (28.0, 27.0)]);
    for (tip, d) in [((4.0, 18.5), -1.0), ((16.0, 18.5), 1.0), ((16.0, 18.5), -1.0), ((28.0, 18.5), 1.0), ((4.0, 27.0), -1.0), ((28.0, 27.0), 1.0)] {
        p.arrow(tip, (d, 0.0), 3.6);
    }
}

/// A feature control frame.
pub fn menu_notes(p: &mut Pad) {
    p.dim(1.5);
    p.rect(2.0, 9.0, 28.0, 13.0);
    p.line([(12.0, 9.0), (12.0, 22.0)]);
    p.line([(22.0, 9.0), (22.0, 22.0)]);
    p.circle((7.0, 15.5), 2.6);
    p.line([(7.0, 11.0), (7.0, 20.0)]);
    p.line([(2.8, 15.5), (11.2, 15.5)]);
    p.text([12.0, 9.0, 10.0, 13.0], ".1", 7.0, Ink);
    p.text([22.0, 9.0, 8.0, 13.0], "A", 8.0, Ink);
}

/// A pencil.
pub fn menu_edit(p: &mut Pad) {
    p.part(1.6);
    p.poly([(22.0, 3.0), (29.0, 10.0), (12.0, 27.0), (4.0, 28.0), (5.0, 20.0)]);
    p.line([(18.5, 6.5), (25.5, 13.5)]);
    p.line([(5.0, 20.0), (12.0, 27.0)]);
    p.no_pen();
    p.brush(Blue);
    p.poly([(4.0, 28.0), (4.6, 23.4), (8.6, 27.4)]);
    p.dim(1.3);
    p.line([(16.0, 29.0), (29.0, 29.0)]);
}

/// Four tiles, one of them filled: everything else there is.
pub fn menu_other(p: &mut Pad) {
    p.part(1.6);
    for (x, y) in [(5.0, 5.0), (18.0, 5.0), (5.0, 18.0)] {
        p.path(rounded(x, y, 9.0, 9.0, 2.0));
    }
    p.dim(1.6);
    p.brush(Blue);
    p.path(rounded(18.0, 18.0, 9.0, 9.0, 2.0));
}

/// The mouse pointer.
pub fn select(p: &mut Pad) {
    p.pen(Ink, 1.3);
    p.brush(Paper);
    p.poly([(8.0, 3.0), (8.0, 25.0), (13.0, 20.0), (17.0, 28.5), (20.5, 27.0), (16.5, 19.0), (24.0, 19.0)]);
}

/// An edge with its length under it.
pub fn dimension(p: &mut Pad) {
    p.part(2.0);
    p.line([(4.0, 13.0), (4.0, 4.0), (28.0, 4.0), (28.0, 13.0)]);
    p.dim(1.3);
    p.line([(4.0, 16.0), (4.0, 29.0)]);
    p.line([(28.0, 16.0), (28.0, 29.0)]);
    p.line([(4.0, 25.5), (28.0, 25.5)]);
    p.arrow((4.0, 25.5), (-1.0, 0.0), 5.0);
    p.arrow((28.0, 25.5), (1.0, 0.0), 5.0);
    p.text([8.0, 10.0, 16.0, 13.0], "25", 8.0, Blue);
}

/// Two holes with the distance between their centres.
pub fn linear(p: &mut Pad) {
    p.part(1.6);
    p.circle((7.0, 8.0), 4.5);
    p.circle((25.0, 8.0), 4.5);
    p.dim(1.3);
    p.line([(7.0, 8.0), (7.0, 29.0)]);
    p.line([(25.0, 8.0), (25.0, 29.0)]);
    p.line([(7.0, 25.0), (25.0, 25.0)]);
    p.arrow((7.0, 25.0), (-1.0, 0.0), 5.0);
    p.arrow((25.0, 25.0), (1.0, 0.0), 5.0);
}

/// A circle with a dimension line through its centre and the diameter sign.
pub fn diameter(p: &mut Pad) {
    p.part(2.0);
    p.circle((13.0, 19.0), 10.0);
    p.dim(1.3);
    p.line([(5.9, 26.1), (20.1, 11.9)]);
    p.arrow((20.1, 11.9), (1.0, -1.0), 5.0);
    p.arrow((5.9, 26.1), (-1.0, 1.0), 5.0);
    p.dim(1.6);
    p.circle((25.5, 7.0), 4.0);
    p.line([(21.5, 12.0), (29.5, 2.0)]);
}

/// A rounded corner with a leader from its centre and the letter R.
pub fn radius(p: &mut Pad) {
    p.part(2.0);
    p.line([(3.0, 5.0), (15.0, 5.0)]);
    p.arc((15.0, 17.0), 12.0, 90.0, -90.0);
    p.line([(27.0, 17.0), (27.0, 29.0)]);
    p.dim(1.3);
    p.line([(15.0, 17.0), (23.5, 8.5)]);
    p.arrow((23.5, 8.5), (1.0, -1.0), 5.0);
    p.no_pen();
    p.brush(Blue);
    p.circle((15.0, 17.0), 1.4);
    p.text([1.0, 17.0, 13.0, 13.0], "R", 10.0, Blue);
}

/// An arc, and above it a dimension arc with arrowheads between two extension lines, under the arc sign.
pub fn arclength(p: &mut Pad) {
    p.part(2.2);
    p.arc((16.0, 36.0), 14.0, 35.0, 110.0);
    p.dim(1.1);
    p.line([(4.5, 25.0), (4.5, 9.0)]);
    p.line([(27.5, 25.0), (27.5, 9.0)]);
    p.dim(1.4);
    p.arc((16.0, 36.0), 24.0, 67.0, 46.0);
    p.arrow((27.5, 14.9), (0.88, 0.48), 5.4);
    p.arrow((4.5, 14.9), (-0.88, 0.48), 5.4);
    p.dim(1.7);
    p.arc((16.0, 9.5), 5.5, 25.0, 130.0);
}

/// Two edges that meet, with the angle arc between them.
pub fn angle(p: &mut Pad) {
    p.part(2.0);
    p.line([(29.0, 27.0), (4.0, 27.0), (24.0, 5.0)]);
    p.dim(1.3);
    p.arc((4.0, 27.0), 17.0, 0.0, 47.7);
    p.arrow((21.0, 27.0), (0.0, 1.0), 4.6);
    p.arrow((15.4, 14.4), (-0.74, -0.67), 4.6);
    p.dim(1.5);
    p.circle((26.5, 13.0), 2.6);
}

/// A hole with a leader to its count and size.
pub fn hole(p: &mut Pad) {
    p.part(2.0);
    p.circle((9.0, 22.0), 6.5);
    p.square_pen(Ink, 1.0);
    p.line([(9.0, 13.5), (9.0, 30.5)]);
    p.line([(0.5, 22.0), (17.5, 22.0)]);
    p.dim(1.3);
    p.line([(13.6, 17.4), (19.0, 11.0), (31.0, 11.0)]);
    p.arrow((13.6, 17.4), (-0.64, 0.76), 5.0);
    p.text([18.0, 0.0, 14.0, 10.0], "4X", 7.0, Blue);
}

/// A circle with its centre mark and centrelines.
pub fn centermarks(p: &mut Pad) {
    p.part(2.0);
    p.circle((16.0, 16.0), 8.5);
    p.dim(1.3);
    for (a, b) in [((16.0, 1.5), (16.0, 11.0)), ((16.0, 13.5), (16.0, 18.5)), ((16.0, 21.0), (16.0, 30.5)), ((1.5, 16.0), (11.0, 16.0)), ((13.5, 16.0), (18.5, 16.0)), ((21.0, 16.0), (30.5, 16.0))] {
        p.line([a, b]);
    }
}

/// Text on a line.
pub fn note(p: &mut Pad) {
    p.text([0.0, 2.0, 32.0, 22.0], "Abc", 12.0, Ink);
    p.dim(1.5);
    p.line([(4.0, 27.0), (28.0, 27.0)]);
}

/// Text with an arrow pointing at an edge.
pub fn leader(p: &mut Pad) {
    p.part(2.0);
    p.line([(2.0, 29.0), (15.0, 29.0)]);
    p.dim(1.3);
    p.line([(7.5, 28.0), (15.0, 13.0), (19.0, 13.0)]);
    p.arrow((7.5, 28.0), (-0.45, 0.89), 5.0);
    p.text([18.0, 5.0, 14.0, 15.0], "Ab", 9.0, Ink);
}

/// A boxed letter standing on a filled triangle on an edge.
pub fn datum(p: &mut Pad) {
    p.part(2.0);
    p.line([(3.0, 29.0), (29.0, 29.0)]);
    p.no_pen();
    p.brush(Blue);
    p.poly([(16.0, 28.5), (11.5, 22.0), (20.5, 22.0)]);
    p.dim(1.4);
    p.line([(16.0, 22.0), (16.0, 16.0)]);
    p.rect(9.0, 2.5, 14.0, 13.5);
    p.text([9.0, 2.5, 14.0, 13.5], "A", 9.0, Blue);
}

/// The divided circle of a datum target, with a leader to a cross on the part.
pub fn target(p: &mut Pad) {
    p.dim(1.4);
    p.circle((12.0, 12.0), 9.5);
    p.line([(2.5, 12.0), (21.5, 12.0)]);
    p.line([(18.8, 18.8), (26.0, 26.0)]);
    p.text([4.0, 11.5, 16.0, 10.0], "A1", 6.0, Blue);
    p.part(1.8);
    p.line([(22.5, 22.5), (29.5, 29.5)]);
    p.line([(22.5, 29.5), (29.5, 22.5)]);
}

/// The surface texture tick with its bar and a roughness value.
pub fn finish(p: &mut Pad) {
    p.part(2.0);
    p.line([(2.0, 29.0), (30.0, 29.0)]);
    p.dim(1.7);
    p.line([(7.0, 17.0), (13.0, 28.5), (24.0, 6.0), (31.0, 6.0)]);
    p.line([(7.0, 17.0), (19.0, 17.0)]);
    p.text([2.0, 4.0, 16.0, 10.0], "0.8", 7.0, Blue);
}

/// A welding symbol: arrow, reference line, fillet triangle and tail.
pub fn weld(p: &mut Pad) {
    p.part(1.8);
    p.line([(2.0, 30.0), (13.0, 30.0)]);
    p.line([(7.0, 30.0), (7.0, 22.0)]);
    p.dim(1.4);
    p.line([(7.6, 28.6), (13.0, 13.0), (27.0, 13.0)]);
    p.arrow((7.6, 28.6), (-0.33, 0.94), 5.0);
    p.line([(31.0, 8.5), (27.0, 13.0), (31.0, 17.5)]);
    p.brush(Blue);
    p.poly([(16.0, 13.0), (16.0, 22.0), (24.0, 13.0)]);
}

/// A circled item number on a leader.
pub fn balloon(p: &mut Pad) {
    p.dim(1.5);
    p.circle((20.0, 11.0), 9.0);
    p.line([(13.8, 17.6), (5.0, 27.5)]);
    p.no_pen();
    p.brush(Blue);
    p.circle((4.5, 28.0), 2.2);
    p.text([11.0, 2.0, 18.0, 18.0], "1", 11.0, Blue);
}

/// A view with a gear on its corner.
pub fn viewset(p: &mut Pad) {
    p.part(1.6);
    p.line([(15.0, 22.0), (3.0, 22.0), (3.0, 4.0), (23.0, 4.0), (23.0, 14.0)]);
    p.dashed(Ink, 1.0);
    p.line([(3.0, 10.0), (23.0, 10.0)]);
    let c = (22.5, 22.5);
    p.flat_pen(Blue, 2.6);
    for ang in (0..360).step_by(45) {
        let (sa, ca) = turn(ang);
        p.line([(c.0 + 5.0 * ca, c.1 + 5.0 * sa), (c.0 + 8.2 * ca, c.1 + 8.2 * sa)]);
    }
    p.square_pen(Blue, 2.4);
    p.no_brush();
    p.circle(c, 4.6);
}

/// A small circled region and the same region enlarged, with its letter.
pub fn detail(p: &mut Pad) {
    p.part(1.6);
    p.line([(2.0, 29.0), (2.0, 20.0), (13.0, 20.0)]);
    p.square_pen(Blue, 1.2);
    p.no_brush();
    p.circle((5.5, 22.5), 4.2);
    p.dashed(Blue, 1.1);
    p.line([(3.2, 19.0), (10.5, 6.5)]);
    p.line([(9.0, 25.0), (22.5, 21.6)]);
    p.square_pen(Blue, 1.6);
    p.brush(Paper);
    p.circle((20.0, 12.0), 10.0);
    p.part(2.0);
    p.line([(14.0, 17.0), (14.0, 9.0), (26.0, 9.0)]);
    p.text([15.0, 10.0, 13.0, 12.0], "A", 8.0, Blue);
}

/// A part with a cutting-plane line through it and arrows showing the viewing direction.
pub fn section(p: &mut Pad) {
    p.part(1.6);
    p.rect(3.0, 9.0, 17.0, 14.0);
    p.square_pen(Ink, 1.0);
    for (a, b) in [((3.0, 15.0), (9.0, 9.0)), ((3.0, 21.0), (11.0, 13.0)), ((7.0, 23.0), (11.0, 19.0))] {
        p.line([a, b]);
    }
    p.dash_dotted(Blue, 1.5);
    p.line([(13.0, 6.0), (13.0, 26.0)]);
    p.flat_pen(Blue, 2.6);
    p.line([(13.0, 1.5), (13.0, 6.0)]);
    p.line([(13.0, 26.0), (13.0, 30.5)]);
    p.dim(1.6);
    p.line([(13.0, 3.0), (21.0, 3.0)]);
    p.line([(13.0, 29.0), (21.0, 29.0)]);
    p.arrow((25.0, 3.0), (1.0, 0.0), 6.0);
    p.arrow((25.0, 29.0), (1.0, 0.0), 6.0);
    p.text([21.0, 9.0, 11.0, 14.0], "A", 9.0, Blue);
}

/// A fresh page with a plus.
pub fn new_drawing(p: &mut Pad) {
    p.page(4.0, 3.0, 18.0, 26.0, 6.0);
    p.plus(23.5, 23.5, 5.5);
}

/// A model with arrows going round it: read it again.
pub fn reimport_model(p: &mut Pad) {
    p.cube(16.0, 16.0, 7.5);
    p.dim(1.8);
    p.arc((16.0, 16.0), 13.0, 20.0, 140.0);
    p.arc((16.0, 16.0), 13.0, 200.0, 140.0);
    p.arrow((2.6, 13.5), (-0.2, 1.0), 6.5);
    p.arrow((29.4, 18.5), (0.2, -1.0), 6.5);
}

/// Diskettes one behind another: a set of drawings saved together.
pub fn save_set(p: &mut Pad) {
    p.part(1.5);
    p.line([(10.0, 5.0), (10.0, 2.0), (25.0, 2.0), (30.0, 7.0), (30.0, 23.0), (27.0, 23.0)]);
    p.line([(6.0, 9.0), (6.0, 5.5), (22.0, 5.5), (27.0, 10.5), (27.0, 26.5), (24.0, 26.5)]);
    p.brush(Paper);
    p.poly([(2.0, 9.0), (19.0, 9.0), (24.0, 14.0), (24.0, 30.0), (2.0, 30.0)]);
    p.rect(7.0, 9.0, 9.0, 6.0);
    p.dim(1.6);
    p.rect(6.0, 20.0, 14.0, 10.0);
    p.line([(9.0, 23.5), (17.0, 23.5)]);
    p.line([(9.0, 26.8), (17.0, 26.8)]);
}

/// Several pages leaving as one.
pub fn export_set(p: &mut Pad) {
    p.part(1.5);
    p.line([(7.0, 6.0), (7.0, 2.0), (17.0, 2.0), (22.0, 7.0), (22.0, 12.0)]);
    p.line([(17.0, 2.0), (17.0, 7.0), (22.0, 7.0)]);
    p.line([(18.0, 15.0), (18.0, 12.0), (12.0, 6.0), (2.0, 6.0), (2.0, 30.0), (18.0, 30.0), (18.0, 25.0)]);
    p.line([(12.0, 6.0), (12.0, 12.0), (18.0, 12.0)]);
    p.dim(2.4);
    p.line([(9.0, 20.0), (24.0, 20.0)]);
    p.arrow((30.5, 20.0), (1.0, 0.0), 8.0);
}

/// A model with its overall size marked.
pub fn describe_model(p: &mut Pad) {
    p.cube(13.0, 13.0, 10.0);
    p.dim(1.3);
    p.line([(4.0, 22.0), (4.0, 30.0)]);
    p.line([(13.0, 26.0), (13.0, 30.0)]);
    p.line([(4.0, 28.0), (13.0, 28.0)]);
    p.arrow((4.0, 28.0), (-1.0, 0.0), 3.6);
    p.arrow((13.0, 28.0), (1.0, 0.0), 3.6);
    p.line([(25.0, 8.0), (31.0, 8.0)]);
    p.line([(25.0, 19.0), (31.0, 19.0)]);
    p.line([(28.5, 8.0), (28.5, 19.0)]);
    p.arrow((28.5, 8.0), (0.0, -1.0), 3.6);
    p.arrow((28.5, 19.0), (0.0, 1.0), 3.6);
}

/// The letter i in a circle.
pub fn get_status(p: &mut Pad) {
    p.part(1.8);
    p.circle((16.0, 16.0), 12.5);
    p.pen(Blue, 3.2);
    p.line([(16.0, 15.0), (16.0, 23.0)]);
    p.line([(16.0, 9.0), (16.0, 9.2)]);
}

/// A list whose bullets are an edge, a circle and an arc.
pub fn list_features(p: &mut Pad) {
    p.dim(1.7);
    p.line([(3.0, 9.0), (10.0, 4.0)]);
    p.circle((6.5, 16.0), 3.4);
    p.arc((3.5, 29.0), 6.5, 0.0, 90.0);
    p.rows(15.0, 29.0, &[6.5, 16.0, 25.5], Ink, 1.5);
}

/// A list with round bullets.
pub fn list_items(p: &mut Pad) {
    p.no_pen();
    p.brush(Blue);
    for yy in [7.0, 16.0, 25.0] {
        p.circle((5.5, yy), 2.4);
    }
    p.rows(12.0, 29.0, &[7.0, 16.0, 25.0], Ink, 1.8);
}

/// Three holes: two have their size, one is still missing it.
pub fn check_coverage(p: &mut Pad) {
    p.part(1.6);
    for cx in [6.0, 16.0, 26.0] {
        p.circle((cx, 8.0), 3.8);
    }
    p.pen(Green, 2.4);
    p.line([(2.5, 22.0), (5.0, 25.5), (9.5, 18.0)]);
    p.line([(12.5, 22.0), (15.0, 25.5), (19.5, 18.0)]);
    p.cross((23.0, 18.5), (29.0, 25.5), 2.4);
}

/// An open book.
pub fn get_guide(p: &mut Pad) {
    p.part(1.6);
    p.line([(16.0, 8.0), (16.0, 28.0)]);
    let mut path = PathBuilder::new();
    path.move_to(16.0, 8.0);
    path.quad_to(9.0, 3.0, 2.0, 6.0);
    path.line_to(2.0, 26.0);
    path.quad_to(9.0, 23.0, 16.0, 28.0);
    path.quad_to(23.0, 23.0, 30.0, 26.0);
    path.line_to(30.0, 6.0);
    path.quad_to(23.0, 3.0, 16.0, 8.0);
    p.path(path.clone());
    p.rows(5.5, 12.5, &[11.0, 15.5, 20.0], Blue, 1.4);
    p.rows(19.5, 26.5, &[11.0, 15.5, 20.0], Blue, 1.4);
}

/// Books on a shelf.
pub fn list_standards(p: &mut Pad) {
    p.part(1.6);
    p.rect(3.0, 6.0, 6.0, 21.0);
    p.rect(9.0, 10.0, 5.0, 17.0);
    p.poly([(17.5, 8.5), (23.0, 6.5), (29.5, 25.0), (24.0, 27.0)]);
    p.line([(1.0, 29.5), (31.0, 29.5)]);
    p.dim(1.6);
    p.line([(4.5, 11.0), (7.5, 11.0)]);
    p.line([(10.3, 15.0), (12.7, 15.0)]);
    p.line([(20.0, 12.5), (23.2, 11.3)]);
    p.no_pen();
    p.brush(Blue);
    p.rect(3.8, 20.0, 4.4, 3.2);
}

/// Books on a shelf and room for one more.
pub fn add_standard(p: &mut Pad) {
    p.part(1.6);
    p.rect(3.0, 6.0, 6.0, 21.0);
    p.rect(9.0, 10.0, 5.0, 17.0);
    p.line([(1.0, 29.5), (31.0, 29.5)]);
    p.no_pen();
    p.brush(Blue);
    p.rect(3.8, 20.0, 4.4, 3.2);
    p.plus(23.5, 17.0, 6.0);
}

/// A closed book under a magnifying glass.
pub fn search_standards(p: &mut Pad) {
    p.part(1.6);
    p.path(rounded(3.0, 2.0, 19.0, 25.0, 2.0));
    p.line([(7.5, 2.0), (7.5, 27.0)]);
    p.rows(11.0, 18.0, &[7.5], Ink, 1.6);
    p.lens(18.0, 18.0, 6.5);
}

/// A page of text under its heading.
pub fn read_standard(p: &mut Pad) {
    p.page(5.0, 3.0, 22.0, 26.0, 0.0);
    p.rows(9.0, 19.0, &[8.5], Blue, 2.4);
    p.rows(9.0, 23.0, &[14.0, 18.0, 22.0], Ink, 1.3);
    p.rows(9.0, 17.0, &[26.0], Ink, 1.3);
}

/// A page with a figure on it.
pub fn show_standard_page(p: &mut Pad) {
    p.page(5.0, 3.0, 22.0, 26.0, 0.0);
    p.dim(1.5);
    p.rect(9.0, 7.0, 14.0, 12.0);
    p.line([(10.5, 17.5), (14.5, 11.5), (17.5, 15.0), (19.5, 13.0), (21.5, 17.5)]);
    p.rows(9.0, 23.0, &[23.0, 26.2], Ink, 1.3);
}

/// Dimensions end to end, summed into one.
pub fn tolerance_stack(p: &mut Pad) {
    p.dim(1.3);
    for xx in [3.0, 12.0, 21.0, 29.0] {
        p.line([(xx, 3.0), (xx, 12.0)]);
    }
    p.line([(3.0, 8.0), (29.0, 8.0)]);
    for (tip, d) in [((3.0, 8.0), -1.0), ((12.0, 8.0), 1.0), ((12.0, 8.0), -1.0), ((21.0, 8.0), 1.0), ((21.0, 8.0), -1.0), ((29.0, 8.0), 1.0)] {
        p.arrow(tip, (d, 0.0), 3.2);
    }
    p.pen(Ink, 2.0);
    p.polyline([(13.0, 17.0), (4.0, 17.0), (9.5, 23.0), (4.0, 29.5), (13.0, 29.5)]);
    p.pen(Blue, 2.0);
    p.line([(19.0, 21.0), (27.0, 21.0)]);
    p.line([(23.0, 17.0), (23.0, 25.0)]);
    p.line([(19.0, 29.0), (27.0, 29.0)]);
}

/// The tolerance zones of a hole and a shaft either side of the zero line, with a fit class.
pub fn lookup_fit(p: &mut Pad) {
    p.text([1.0, 1.0, 14.0, 10.0], "H7", 7.5, Ink);
    p.part(1.4);
    p.line([(1.0, 20.0), (31.0, 20.0)]);
    p.dim(1.5);
    p.rect(16.0, 9.0, 9.0, 11.0);
    p.brush(Blue);
    p.rect(5.0, 23.0, 9.0, 6.0);
}

/// A rule under a magnifying glass.
pub fn find_rule(p: &mut Pad) {
    p.ruler(3.0);
    p.lens(13.0, 19.0, 6.5);
}

/// A rule and the links that hang from it.
pub fn get_rule(p: &mut Pad) {
    p.ruler(20.0);
    p.dim(2.0);
    p.path(rounded(4.0, 5.0, 14.0, 8.0, 4.0));
    p.path(rounded(14.0, 5.0, 14.0, 8.0, 4.0));
}

/// A rule and, above it, a small drawing that follows it.
pub fn show_rule_example(p: &mut Pad) {
    p.ruler(22.0);
    p.part(1.6);
    p.rect(7.0, 2.0, 18.0, 8.0);
    p.dim(1.2);
    p.line([(7.0, 12.0), (7.0, 19.0)]);
    p.line([(25.0, 12.0), (25.0, 19.0)]);
    p.line([(7.0, 16.5), (25.0, 16.5)]);
    p.arrow((7.0, 16.5), (-1.0, 0.0), 4.0);
    p.arrow((25.0, 16.5), (1.0, 0.0), 4.0);
}

/// A list whose bullets are small pictures.
pub fn list_figures(p: &mut Pad) {
    p.dim(1.3);
    for yy in [3.0, 12.5, 22.0] {
        p.rect(2.5, yy, 9.0, 7.0);
        p.line([(3.5, yy + 6.0), (6.5, yy + 2.5), (8.5, yy + 4.5), (10.5, yy + 3.0)]);
    }
    p.rows(16.0, 29.0, &[6.5, 16.0, 25.5], Ink, 1.5);
}

/// One picture in a frame with its caption line underneath.
pub fn show_figure(p: &mut Pad) {
    p.dim(1.5);
    p.rect(4.0, 3.0, 24.0, 19.0);
    p.pen(Blue, 1.7);
    p.ellipse_in(9.0, 7.0, 9.0, 9.0);
    p.line([(18.0, 16.0), (24.0, 10.0)]);
    p.dim(1.3);
    p.line([(8.0, 27.0), (24.0, 27.0)]);
}

/// A title block being re-laid: the block outline with its cells, and a turning arrow.
pub fn set_title_design(p: &mut Pad) {
    p.dim(1.5);
    p.rect(3.0, 14.0, 26.0, 14.0);
    p.line([(3.0, 21.0), (29.0, 21.0)]);
    p.line([(14.0, 14.0), (14.0, 28.0)]);
    p.line([(22.0, 21.0), (22.0, 28.0)]);
    p.pen(Blue, 1.8);
    p.arc_in([9.0, 2.0, 14.0, 10.0], 20.0, 250.0);
    p.line([(21.0, 2.5), (23.5, 6.0), (19.5, 7.0)]);
}

/// A part passed across with a tag: the model and the label that came with it.
pub fn handoff_details(p: &mut Pad) {
    p.dim(1.5);
    p.rect(3.0, 9.0, 12.0, 12.0);
    p.pen(Blue, 1.8);
    p.line([(16.0, 15.0), (22.0, 15.0)]);
    p.line([(19.5, 12.5), (22.0, 15.0), (19.5, 17.5)]);
    p.rect(23.0, 8.0, 6.0, 14.0);
    p.dim(1.1);
    p.line([(24.5, 12.0), (27.5, 12.0)]);
    p.line([(24.5, 15.0), (27.5, 15.0)]);
    p.line([(24.5, 18.0), (27.5, 18.0)]);
}

pub fn save_template(p: &mut Pad) {
    p.template_sheet(Template::Save);
}

pub fn list_templates(p: &mut Pad) {
    p.template_sheet(Template::List);
}

pub fn delete_template(p: &mut Pad) {
    p.template_sheet(Template::Delete);
}

/// A red box dragged from corner to corner over a dimension, with its grab handles.
pub fn mark_box(p: &mut Pad) {
    p.dim(1.4);
    p.line([(9.0, 17.0), (21.0, 17.0)]);
    p.text([9.0, 8.0, 12.0, 8.0], "25", 6.0, Blue);
    p.square_pen(Red, 2.2);
    p.tint(Red);
    p.rect(5.0, 6.0, 20.0, 17.0);
    p.grab([(5.0, 6.0), (25.0, 6.0), (5.0, 23.0), (25.0, 23.0)]);
    p.pointer(22.0, 20.0, 0.42);
}

/// A red circle dragged out from its centre, with a handle on the rim.
pub fn mark_circle(p: &mut Pad) {
    p.square_pen(Red, 2.2);
    p.tint(Red);
    p.circle((15.0, 16.0), 11.5);
    p.pen(Ink, 1.3);
    p.line([(12.0, 16.0), (18.0, 16.0)]);
    p.line([(15.0, 13.0), (15.0, 19.0)]);
    p.dashed(Ink, 1.0);
    p.line([(15.0, 16.0), (23.1, 7.9)]);
    p.grab([(23.1, 7.9), (3.5, 16.0), (15.0, 27.5)]);
}

/// A dimension clicked with the pointer: its number ringed in red.
pub fn mark_item(p: &mut Pad) {
    p.dim(1.4);
    p.line([(3.0, 22.0), (29.0, 22.0)]);
    p.line([(3.0, 17.0), (3.0, 27.0)]);
    p.line([(29.0, 17.0), (29.0, 27.0)]);
    p.arrow((3.0, 22.0), (-1.0, 0.0), 4.5);
    p.arrow((29.0, 22.0), (1.0, 0.0), 4.5);
    let path = rounded(6.5, 4.0, 19.0, 13.0, 4.0);
    p.square_pen(Red, 2.0);
    p.tint(Red);
    p.path(path.clone());
    p.text([6.5, 4.0, 19.0, 13.0], "25", 7.0, Blue);
    p.pointer(19.0, 12.0, 0.66);
}

/// The panel of notes: a framed list with a title bar and a numbered tag on each row.
pub fn review_notes(p: &mut Pad) {
    p.part(1.5);
    p.rect(4.0, 3.0, 24.0, 26.0);
    p.no_pen();
    p.brush(Ink);
    p.rect(4.0, 3.0, 24.0, 5.0);
    for (yy, color) in [(13.0, Red), (19.0, Amber), (25.0, Green)] {
        p.no_pen();
        p.brush(color);
        p.circle((9.0, yy), 2.3);
        p.pen(Ink, 1.3);
        p.line([(14.0, yy), (24.0, yy)]);
    }
}

/// A sheet with a red mark on it and a numbered tag.
pub fn menu_review(p: &mut Pad) {
    p.dim(1.5);
    p.rect(3.0, 5.0, 24.0, 23.0);
    p.line([(7.0, 11.0), (17.0, 11.0)]);
    p.line([(7.0, 22.0), (22.0, 22.0)]);
    p.red_box(6.0, 13.0, 14.0, 7.0, 1.8, Red);
    p.no_pen();
    p.brush(Red);
    p.circle((25.5, 8.0), 5.2);
    p.text([20.3, 2.8, 10.4, 10.4], "1", 8.0, Paper);
}

/// A window with the drawing in it, and an eye looking at it.
pub fn open_for_review(p: &mut Pad) {
    p.part(1.5);
    p.rect(3.0, 4.0, 26.0, 20.0);
    p.no_pen();
    p.brush(Ink);
    p.rect(3.0, 4.0, 26.0, 4.5);
    let mut eye = PathBuilder::new();
    eye.move_to(8.0, 16.5);
    eye.quad_to(16.0, 8.5, 24.0, 16.5);
    eye.quad_to(16.0, 24.5, 8.0, 16.5);
    p.pen(Red, 1.8);
    p.brush(Paper);
    p.path(eye.clone());
    p.no_pen();
    p.brush(Red);
    p.circle((16.0, 16.5), 2.6);
    p.part(1.6);
    p.line([(11.0, 29.0), (21.0, 29.0)]);
}

/// Three numbered tags, red, amber and green, each with its line of note.
pub fn list_markups(p: &mut Pad) {
    for (yy, color) in [(7.0, Red), (16.0, Amber), (25.0, Green)] {
        p.no_pen();
        p.brush(color);
        p.circle((7.0, yy), 3.6);
        p.pen(Ink, 1.6);
        p.line([(14.0, yy), (28.0, yy)]);
    }
}

/// A speech bubble with a tick in it: answered and done.
pub fn reply_markup(p: &mut Pad) {
    p.bubble(Green);
    p.pen(Green, 2.6);
    p.line([(10.0, 13.0), (14.5, 17.5), (22.0, 8.5)]);
}

/// A round thought bubble with a question mark, its tail to the right.
pub fn ask_markup(p: &mut Pad) {
    p.pen(Amber, 1.9);
    p.brush(Paper);
    p.ellipse((15.0, 13.0), 12.0, 10.5);
    p.brush(Amber);
    p.circle((25.5, 25.0), 2.4);
    p.circle((29.5, 29.5), 1.3);
    p.text([3.0, 2.5, 24.0, 21.0], "?", 15.0, Amber);
}

/// A mark struck out.
pub fn delete_markup(p: &mut Pad) {
    p.red_box(4.0, 8.0, 20.0, 15.0, 1.8, Rgb([150, 150, 150]));
    p.pen(Red, 2.8);
    p.line([(17.0, 17.0), (29.0, 29.0)]);
    p.line([(29.0, 17.0), (17.0, 29.0)]);
}

/// Done marks swept off the sheet: green ticked tags and a broom stroke.
pub fn clear_markups(p: &mut Pad) {
    p.dim(1.4);
    p.rect(3.0, 3.0, 19.0, 24.0);
    for yy in [9.0, 19.0] {
        p.no_pen();
        p.brush(Green);
        p.circle((10.0, yy), 4.2);
        p.pen(Paper, 1.5);
        p.line([(7.8, yy), (9.6, yy + 1.8), (12.4, yy - 1.8)]);
    }
    p.pen(Ink, 2.0);
    p.line([(30.0, 6.0), (22.0, 22.0)]);
    p.pen(Ink, 1.3);
    for dx in [-4.0, -1.5, 1.0, 3.5] {
        p.line([(22.0, 22.0), (20.0 + dx, 29.5)]);
    }
}

/// A list with a tick against each line.
pub fn list_rules(p: &mut Pad) {
    p.pen(Blue, 1.9);
    for yy in [7.0, 16.0, 25.0] {
        p.line([(2.5, yy), (5.0, yy + 2.8), (9.5, yy - 3.5)]);
    }
    p.rows(14.0, 29.0, &[7.0, 16.0, 25.0], Ink, 1.8);
}

/// A picture of the sheet in a frame.
pub fn render_preview(p: &mut Pad) {
    p.part(1.6);
    p.rect(2.0, 5.0, 28.0, 22.0);
    p.dim(1.5);
    p.line([(5.0, 23.5), (12.0, 14.0), (17.0, 20.0), (21.0, 16.0), (27.0, 23.5)]);
    p.circle((23.0, 10.5), 2.2);
}

/// A page with a seal on it.
pub fn set_standard(p: &mut Pad) {
    p.page(4.0, 3.0, 19.0, 26.0, 6.0);
    p.rows(8.0, 15.0, &[11.0, 15.5], Ink, 1.3);
    p.no_pen();
    p.brush(Blue);
    p.poly([(18.5, 23.0), (17.0, 31.0), (21.0, 28.5)]);
    p.poly([(25.5, 23.0), (27.0, 31.0), (23.0, 28.5)]);
    p.square_pen(Blue, 1.8);
    p.brush(Paper);
    p.circle((22.0, 20.0), 5.6);
    p.no_pen();
    p.brush(Blue);
    p.circle((22.0, 20.0), 2.2);
}

/// A sheet with a plus.
pub fn add_sheet(p: &mut Pad) {
    p.part(1.6);
    p.rect(2.0, 6.0, 25.0, 19.0);
    p.square_pen(Ink, 1.0);
    p.rect(4.5, 8.5, 20.0, 14.0);
    p.plus(25.0, 23.5, 5.5);
}

/// A sheet with its width and height marked by arrows.
pub fn set_sheet_size(p: &mut Pad) {
    p.part(1.6);
    p.rect(2.0, 10.0, 20.0, 15.0);
    p.dim(1.6);
    p.line([(5.0, 4.5), (19.0, 4.5)]);
    p.arrow((2.0, 4.5), (-1.0, 0.0), 5.0);
    p.arrow((22.0, 4.5), (1.0, 0.0), 5.0);
    p.line([(27.5, 13.0), (27.5, 22.0)]);
    p.arrow((27.5, 10.0), (0.0, -1.0), 5.0);
    p.arrow((27.5, 25.0), (0.0, 1.0), 5.0);
}

/// A sheet crossed out.
pub fn delete_sheet(p: &mut Pad) {
    p.part(1.6);
    p.rect(2.0, 6.0, 28.0, 20.0);
    p.square_pen(Ink, 1.0);
    p.rect(4.5, 8.5, 23.0, 15.0);
    p.cross((9.0, 9.5), (23.0, 22.5), 3.0);
}

/// The title block in the corner of the sheet, with its boxes filled in.
pub fn set_title_block(p: &mut Pad) {
    p.part(1.6);
    p.line([(1.5, 30.0), (30.0, 30.0), (30.0, 2.0)]);
    p.dim(1.5);
    p.grid(4.0, 11.0, 26.0, 19.0, &[17.0], &[17.5, 24.0]);
    p.rows(7.0, 14.0, &[14.3, 20.8], Ink, 1.4);
    p.rows(20.0, 27.0, &[14.3], Ink, 1.4);
    p.rows(7.0, 26.0, &[27.0], Ink, 2.0);
}

/// The revision triangle with its letter, and a plus.
pub fn add_revision(p: &mut Pad) {
    p.part(1.7);
    p.poly([(2.0, 28.0), (13.0, 7.0), (24.0, 28.0)]);
    p.text([7.0, 15.0, 12.0, 12.0], "A", 7.5, Ink);
    p.plus(25.5, 8.0, 5.0);
}

/// The revision triangle struck through.
pub fn remove_revision(p: &mut Pad) {
    p.part(1.7);
    p.poly([(5.0, 28.0), (16.0, 5.0), (27.0, 28.0)]);
    p.text([10.0, 14.0, 12.0, 12.0], "A", 7.5, Ink);
    p.pen(Red, 2.8);
    p.line([(3.0, 9.0), (29.0, 25.0)]);
}

/// Front, top and right views, tied together by projection lines.
pub fn add_standard_views(p: &mut Pad) {
    p.part(1.7);
    p.poly([(3.0, 29.0), (3.0, 18.0), (9.0, 18.0), (9.0, 23.0), (16.0, 23.0), (16.0, 29.0)]);
    p.rect(3.0, 3.0, 13.0, 8.0);
    p.rect(22.0, 18.0, 8.0, 11.0);
    p.dashed(Blue, 1.2);
    p.line([(3.0, 11.0), (3.0, 18.0)]);
    p.line([(16.0, 11.0), (16.0, 23.0)]);
    p.line([(9.0, 18.0), (22.0, 18.0)]);
    p.line([(16.0, 29.0), (22.0, 29.0)]);
}

/// One view, and a plus.
pub fn add_view(p: &mut Pad) {
    p.part(1.7);
    p.rect(3.0, 4.0, 21.0, 19.0);
    p.circle((11.5, 13.5), 4.2);
    p.plus(24.5, 23.5, 5.5);
}

/// A section whose middle rib is left without section lining.
pub fn set_unhatched(p: &mut Pad) {
    p.part(1.6);
    p.rect(2.0, 6.0, 28.0, 20.0);
    p.square_pen(Ink, 1.0);
    for (a, b) in [((2.0, 14.0), (10.0, 6.0)), ((2.0, 22.0), (11.0, 13.0)), ((6.0, 26.0), (11.0, 21.0)), ((21.0, 15.0), (30.0, 6.0)), ((21.0, 23.0), (30.0, 14.0)), ((26.0, 26.0), (30.0, 22.0))] {
        p.line([a, b]);
    }
    p.dim(1.8);
    p.brush(Paper);
    p.rect(11.0, 6.0, 10.0, 20.0);
}

/// A view with a window broken out of it, hatched inside an irregular break line.
pub fn add_broken_out_section(p: &mut Pad) {
    p.part(1.6);
    p.rect(2.0, 5.0, 28.0, 22.0);
    let mut path = PathBuilder::new();
    path.move_to(30.0, 12.0);
    path.cubic_to(24.0, 9.0, 22.0, 15.0, 17.0, 13.0);
    path.cubic_to(11.0, 11.0, 12.0, 20.0, 15.0, 22.0);
    path.cubic_to(17.0, 24.0, 15.0, 26.0, 17.0, 27.0);
    path.line_to(30.0, 27.0);
    path.close();
    p.clip(path.clone());
    p.square_pen(Ink, 1.0);
    for k in (0..40_u8).step_by(5).map(f32::from) {
        p.line([(8.0 + k, 30.0), (22.0 + k, 8.0)]);
    }
    p.no_clip();
    p.dim(1.7);
    p.path(path.clone());
}

/// A long part with its middle left out between two break lines.
pub fn break_view(p: &mut Pad) {
    p.part(1.8);
    p.line([(11.0, 10.0), (2.0, 10.0), (2.0, 22.0), (11.0, 22.0)]);
    p.line([(21.0, 10.0), (30.0, 10.0), (30.0, 22.0), (21.0, 22.0)]);
    p.dim(1.6);
    for x in [11.0, 21.0] {
        let mut path = PathBuilder::new();
        path.move_to(x, 6.0);
        path.cubic_to(x + 4.0, 11.0, x - 4.0, 15.0, x, 16.0);
        path.cubic_to(x + 4.0, 17.0, x - 4.0, 21.0, x, 26.0);
        p.path(path.clone());
    }
}

/// A part with a sloping face and the view projected square to it.
pub fn add_auxiliary_view(p: &mut Pad) {
    p.part(1.8);
    p.poly([(2.0, 29.0), (2.0, 17.0), (8.0, 17.0), (17.0, 29.0)]);
    p.dashed(Blue, 1.0);
    p.line([(8.0, 17.0), (13.4, 12.5)]);
    p.line([(17.0, 29.0), (22.4, 24.5)]);
    p.dim(1.7);
    p.poly([(13.4, 12.5), (22.4, 24.5), (28.6, 19.4), (19.6, 7.4)]);
    p.circle((21.0, 16.0), 2.4);
}

/// A view with arrows pointing out of it in four directions.
pub fn move_view(p: &mut Pad) {
    p.part(1.7);
    p.rect(10.0, 10.0, 12.0, 12.0);
    p.dim(1.8);
    for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        p.line([(16.0 + 8.5 * dx, 16.0 + 8.5 * dy), (16.0 + 11.0 * dx, 16.0 + 11.0 * dy)]);
        p.arrow((16.0 + 15.5 * dx, 16.0 + 15.5 * dy), (dx, dy), 5.5);
    }
}

/// Three views with even gaps on a sheet, a dimension across each gap.
pub fn space_views(p: &mut Pad) {
    p.part(1.6);
    p.rect(2.0, 4.0, 28.0, 24.0);
    p.rect(8.0, 11.0, 5.0, 10.0);
    p.rect(19.0, 11.0, 5.0, 10.0);
    p.dim(1.8);
    for (from, to) in [(2.0, 8.0), (13.0, 19.0), (24.0, 30.0)] {
        p.line([(from, 16.0), (to, 16.0)]);
    }
}

/// A view and its copy beside it, of the same size, with a dimension of its own under each.
pub fn repeat_view(p: &mut Pad) {
    p.part(1.8);
    p.rect(2.0, 6.0, 11.0, 13.0);
    p.rect(19.0, 6.0, 11.0, 13.0);
    p.dim(1.6);
    p.line([(2.0, 25.0), (13.0, 25.0)]);
    p.line([(19.0, 25.0), (30.0, 25.0)]);
    p.line([(13.5, 12.5), (18.5, 12.5)]);
}

/// A broom, and the lines it leaves straight.
pub fn tidy_drawing(p: &mut Pad) {
    p.part(1.8);
    p.line([(27.0, 3.0), (17.0, 14.0)]);
    p.poly([(13.0, 11.5), (20.0, 18.0), (13.5, 28.0), (3.0, 18.5)]);
    p.dim(1.6);
    p.line([(13.6, 18.0), (8.4, 23.4)]);
    p.line([(20.0, 28.0), (30.0, 28.0)]);
    p.line([(23.0, 22.5), (30.0, 22.5)]);
}

/// A part with its dimensions shared out evenly to all four sides.
pub fn lay_out_drawing(p: &mut Pad) {
    p.part(1.8);
    p.rect(10.0, 10.0, 12.0, 12.0);
    p.dim(1.6);
    p.line([(10.0, 4.0), (22.0, 4.0)]);
    p.line([(10.0, 28.0), (22.0, 28.0)]);
    p.line([(4.0, 10.0), (4.0, 22.0)]);
    p.line([(28.0, 10.0), (28.0, 22.0)]);
}

/// A part and, over it, a neighbouring part in phantom line.
pub fn add_overlay(p: &mut Pad) {
    p.part(1.8);
    p.rect(2.0, 12.0, 17.0, 17.0);
    p.phantom();
    p.rect(12.0, 3.0, 18.0, 17.0);
}

/// The phantom-line part crossed out.
pub fn remove_overlay(p: &mut Pad) {
    p.part(1.8);
    p.rect(13.0, 2.0, 17.0, 15.0);
    p.phantom();
    p.rect(2.0, 11.0, 19.0, 18.0);
    p.cross((6.0, 15.5), (15.0, 24.5), 2.6);
}

/// A view crossed out.
pub fn delete_view(p: &mut Pad) {
    p.part(1.7);
    p.rect(4.0, 4.0, 24.0, 24.0);
    p.circle((16.0, 16.0), 6.0);
    p.cross((7.0, 7.0), (25.0, 25.0), 3.0);
}

/// Two dimensions stacked from one common edge.
pub fn add_baseline_dimensions(p: &mut Pad) {
    p.part(1.8);
    p.line([(4.0, 8.0), (4.0, 2.0), (15.0, 2.0), (15.0, 5.0), (27.0, 5.0), (27.0, 8.0)]);
    p.dim(1.1);
    p.line([(4.0, 11.0), (4.0, 30.0)]);
    p.line([(15.0, 8.0), (15.0, 19.5)]);
    p.line([(27.0, 11.0), (27.0, 30.0)]);
    for (yy, xx) in [(16.0, 15.0), (26.0, 27.0)] {
        p.line([(4.0, yy), (xx, yy)]);
        p.arrow((4.0, yy), (-1.0, 0.0), 4.0);
        p.arrow((xx, yy), (1.0, 0.0), 4.0);
    }
}

/// Dimensions end to end in one line.
pub fn add_chain_dimensions(p: &mut Pad) {
    p.part(1.6);
    for cx in [4.5, 13.0, 21.0, 27.5] {
        p.circle((cx, 6.0), 2.8);
    }
    p.dim(1.1);
    for cx in [4.5, 13.0, 21.0, 27.5] {
        p.line([(cx, 6.0), (cx, 26.0)]);
    }
    p.line([(4.5, 22.0), (27.5, 22.0)]);
    for (a, b) in [(4.5, 13.0), (13.0, 21.0), (21.0, 27.5)] {
        p.arrow((a, 22.0), (-1.0, 0.0), 3.0);
        p.arrow((b, 22.0), (1.0, 0.0), 3.0);
    }
}

/// Plain numbers at the ends of extension lines, measured from zero.
pub fn add_ordinate_dimensions(p: &mut Pad) {
    p.part(1.7);
    p.line([(4.0, 3.0), (4.0, 12.0), (30.0, 12.0)]);
    p.circle((14.0, 6.0), 2.6);
    p.circle((25.0, 6.0), 2.6);
    p.dim(1.2);
    p.line([(4.0, 15.0), (4.0, 21.0)]);
    p.line([(14.0, 6.0), (14.0, 21.0)]);
    p.line([(25.0, 6.0), (25.0, 21.0)]);
    p.text([1.0, 22.0, 6.0, 9.0], "0", 6.0, Blue);
    p.text([9.0, 22.0, 10.0, 9.0], "12", 6.0, Blue);
    p.text([20.0, 22.0, 10.0, 9.0], "25", 6.0, Blue);
}

/// A toothed ring and the circle that just encloses it.
pub fn add_envelope_diameter(p: &mut Pad) {
    p.part(1.6);
    p.circle((14.0, 18.0), 6.0);
    p.flat_pen(Ink, 3.0);
    for ang in (0..360).step_by(45) {
        let (sa, ca) = turn(ang);
        p.line([(14.0 + 6.0 * ca, 18.0 + 6.0 * sa), (14.0 + 9.5 * ca, 18.0 + 9.5 * sa)]);
    }
    p.dashed(Blue, 1.3);
    p.circle((14.0, 18.0), 12.0);
    p.dim(1.6);
    p.circle((26.5, 6.0), 3.6);
    p.line([(23.0, 10.5), (30.0, 1.5)]);
}

/// A tapered part with the taper sign and its ratio.
pub fn add_taper_callout(p: &mut Pad) {
    p.part(1.8);
    p.poly([(3.0, 16.0), (29.0, 20.0), (29.0, 26.0), (3.0, 30.0)]);
    p.dash_dotted(Ink, 1.0);
    p.line([(0.5, 23.0), (31.5, 23.0)]);
    p.dim(1.5);
    p.poly([(3.0, 3.0), (3.0, 12.0), (14.0, 7.5)]);
    p.line([(1.0, 7.5), (17.0, 7.5)]);
    p.text([18.0, 3.0, 14.0, 9.0], "1:5", 6.0, Blue);
}

/// A tapped hole (the thread shown as a three-quarter circle) with a leader to its size.
pub fn add_thread_callout(p: &mut Pad) {
    p.part(1.8);
    p.circle((10.0, 21.0), 5.2);
    p.square_pen(Ink, 1.1);
    p.arc((10.0, 21.0), 8.6, 100.0, 270.0);
    p.dim(1.3);
    p.line([(16.0, 14.2), (20.0, 10.0), (31.0, 10.0)]);
    p.arrow((16.0, 14.2), (-0.69, 0.72), 5.0);
    p.text([18.0, 0.0, 14.0, 9.0], "M8", 6.5, Blue);
}

/// A chamfered corner with a leader to its angle.
pub fn add_chamfer_callout(p: &mut Pad) {
    p.part(2.0);
    p.line([(3.0, 30.0), (3.0, 14.0), (12.0, 5.0), (30.0, 5.0)]);
    p.dim(1.3);
    p.line([(8.5, 10.5), (17.0, 23.0), (29.0, 23.0)]);
    p.arrow((8.5, 10.5), (-0.56, -0.83), 5.0);
    p.text([16.0, 12.0, 11.0, 10.0], "45", 6.5, Blue);
    p.dim(1.2);
    p.circle((29.0, 13.5), 1.5);
}

/// Numbered points along a curved outline, and the table of their positions.
pub fn add_outline_table(p: &mut Pad) {
    p.part(1.8);
    let mut path = PathBuilder::new();
    path.move_to(2.0, 13.0);
    path.cubic_to(10.0, 0.0, 20.0, 14.0, 30.0, 3.0);
    p.path(path.clone());
    p.no_pen();
    p.brush(Blue);
    for q in [(5.2, 8.9), (16.0, 7.6), (26.8, 6.1)] {
        p.circle(q, 2.1);
    }
    p.dim(1.2);
    p.grid(3.0, 16.0, 26.0, 13.0, &[11.5, 20.5], &[20.3, 24.6]);
}

/// Tagged holes and the table of their positions and sizes.
pub fn add_hole_table(p: &mut Pad) {
    p.part(1.6);
    p.circle((7.0, 7.0), 4.0);
    p.circle((22.0, 7.0), 4.0);
    p.dim(1.2);
    p.line([(10.0, 4.2), (13.0, 1.5), (16.0, 1.5)]);
    p.line([(25.0, 4.2), (28.0, 1.5), (31.0, 1.5)]);
    p.brush(Blue);
    p.rect(3.0, 15.0, 26.0, 4.5);
    p.no_brush();
    p.grid(3.0, 15.0, 26.0, 14.0, &[11.5, 20.5], &[19.5, 24.2]);
}

/// A table with its heading row.
pub fn add_table(p: &mut Pad) {
    p.no_pen();
    p.brush(Blue);
    p.rect(3.0, 5.0, 26.0, 6.0);
    p.part(1.5);
    p.grid(3.0, 5.0, 26.0, 22.0, &[11.7, 20.3], &[11.0, 16.3, 21.6]);
}

/// Numbered notes.
pub fn set_general_notes(p: &mut Pad) {
    for (n, yy) in [("1", 3.0), ("2", 12.5), ("3", 22.0)] {
        p.text([2.0, yy, 6.0, 7.0], n, 6.5, Blue);
    }
    p.rows(12.0, 29.0, &[6.5, 16.0, 25.5], Ink, 1.8);
}

/// A geometric tolerance frame standing on a surface.
pub fn add_gdt_frame(p: &mut Pad) {
    p.part(1.8);
    p.line([(2.0, 29.5), (30.0, 29.5)]);
    p.dim(1.5);
    p.grid(2.0, 3.0, 28.0, 12.0, &[12.0, 22.0], &[]);
    p.circle((7.0, 9.0), 2.6);
    p.line([(7.0, 4.5), (7.0, 13.5)]);
    p.line([(2.8, 9.0), (11.2, 9.0)]);
    p.line([(7.0, 15.0), (7.0, 24.0)]);
    p.arrow((7.0, 29.0), (0.0, 1.0), 5.5);
    p.text([12.0, 3.0, 10.0, 12.0], ".1", 6.5, Ink);
    p.text([22.0, 3.0, 8.0, 12.0], "A", 7.0, Ink);
}

/// A parts list standing on the title block: item numbers and their descriptions.
pub fn add_parts_list(p: &mut Pad) {
    p.part(1.8);
    p.rect(3.0, 24.0, 26.0, 6.0);
    p.dim(1.2);
    p.grid(3.0, 3.0, 26.0, 21.0, &[10.5], &[10.0, 17.0]);
    for (n, yy) in [("3", 3.0), ("2", 10.0), ("1", 17.0)] {
        p.text([3.0, yy, 7.5, 7.0], n, 4.6, Ink);
    }
    p.rows(13.5, 25.5, &[6.5, 13.5, 20.5], Ink, 1.4);
}

/// A line of symmetry with two short strokes across each end.
pub fn add_symmetry_marks(p: &mut Pad) {
    p.part(1.8);
    p.poly([(4.0, 23.0), (9.0, 9.0), (23.0, 9.0), (28.0, 23.0)]);
    p.dash_dotted(Blue, 1.3);
    p.line([(16.0, 1.0), (16.0, 31.0)]);
    p.dim(1.6);
    for yy in [3.0, 5.8, 26.2, 29.0] {
        p.line([(12.0, yy), (20.0, yy)]);
    }
}

/// X and Y axes as arrows from a point, with Z toward the viewer.
pub fn add_axis_symbol(p: &mut Pad) {
    p.dim(1.7);
    p.line([(8.0, 24.0), (24.0, 24.0)]);
    p.line([(8.0, 24.0), (8.0, 8.0)]);
    p.arrow((29.0, 24.0), (1.0, 0.0), 5.5);
    p.arrow((8.0, 3.0), (0.0, -1.0), 5.5);
    p.part(1.4);
    p.brush(Paper);
    p.circle((8.0, 24.0), 3.6);
    p.brush(Ink);
    p.circle((8.0, 24.0), 0.9);
    p.text([21.0, 12.0, 8.0, 9.0], "X", 6.0, Ink);
    p.text([12.0, 3.0, 8.0, 9.0], "Y", 6.0, Ink);
}

/// The level mark: an open arrowhead on a surface, with its height on the line above.
pub fn add_level(p: &mut Pad) {
    p.part(1.8);
    p.line([(2.0, 27.0), (30.0, 27.0)]);
    p.square_pen(Ink, 1.0);
    for xx in [5.0, 10.0, 15.0, 20.0, 25.0] {
        p.line([(xx, 31.0), (xx + 3.0, 27.5)]);
    }
    p.dim(1.6);
    p.line([(5.0, 17.0), (10.0, 26.2), (15.0, 17.0)]);
    p.line([(10.0, 17.0), (10.0, 14.0), (30.0, 14.0)]);
    p.text([12.0, 3.0, 18.0, 9.0], "+25", 6.0, Blue);
}

/// A thick chain line standing above a hole, with the circled P of a projected zone.
pub fn add_projected_zone(p: &mut Pad) {
    p.part(1.8);
    p.line([(1.0, 23.0), (5.0, 23.0), (5.0, 31.0)]);
    p.line([(15.0, 31.0), (15.0, 23.0), (19.0, 23.0)]);
    p.dash_dotted(Ink, 1.0);
    p.line([(10.0, 1.0), (10.0, 31.0)]);
    p.thick_chain();
    p.line([(5.0, 4.0), (5.0, 22.5)]);
    p.dim(1.6);
    p.circle((23.5, 11.0), 7.0);
    p.text([19.0, 5.5, 9.5, 11.0], "P", 8.0, Blue);
}

/// A thick chain line beside part of a surface, with its length.
pub fn add_chain_line(p: &mut Pad) {
    p.part(1.8);
    p.line([(2.0, 31.0), (2.0, 23.0), (30.0, 23.0), (30.0, 31.0)]);
    p.thick_chain();
    p.line([(7.0, 18.5), (25.2, 18.5)]);
    p.dim(1.1);
    p.line([(7.0, 15.0), (7.0, 3.0)]);
    p.line([(25.0, 15.0), (25.0, 3.0)]);
    p.line([(7.0, 7.0), (25.0, 7.0)]);
    p.arrow((7.0, 7.0), (-1.0, 0.0), 4.2);
    p.arrow((25.0, 7.0), (1.0, 0.0), 4.2);
}

/// Holes in a ring, with the centreline circle through them.
pub fn add_bolt_circle(p: &mut Pad) {
    p.dash_dotted(Blue, 1.3);
    p.no_brush();
    p.circle((16.0, 16.0), 10.5);
    p.dim(1.2);
    p.line([(13.0, 16.0), (19.0, 16.0)]);
    p.line([(16.0, 13.0), (16.0, 19.0)]);
    p.part(1.6);
    p.brush(Paper);
    for ang in (0..360).step_by(60) {
        let (sa, ca) = turn(ang);
        p.circle((16.0 + 10.5 * ca, 16.0 + 10.5 * sa), 3.3);
    }
}

/// A dimension line moved further out: where it was, the arrow, and where it is now.
pub fn move_item(p: &mut Pad) {
    p.part(1.8);
    p.line([(5.0, 3.0), (27.0, 3.0)]);
    p.dashed(Blue, 1.2);
    p.line([(5.0, 11.0), (27.0, 11.0)]);
    p.dim(1.1);
    p.line([(5.0, 6.0), (5.0, 30.0)]);
    p.line([(27.0, 6.0), (27.0, 30.0)]);
    p.dim(1.4);
    p.line([(5.0, 26.5), (27.0, 26.5)]);
    p.arrow((5.0, 26.5), (-1.0, 0.0), 4.6);
    p.arrow((27.0, 26.5), (1.0, 0.0), 4.6);
    p.flat_pen(Ink, 2.2);
    p.line([(16.0, 13.0), (16.0, 19.0)]);
    p.arrow_in(Ink, (16.0, 24.5), (0.0, 1.0), 6.0);
}

/// A dimension's text with the typing cursor after it.
pub fn edit_item(p: &mut Pad) {
    p.text([1.0, 7.0, 20.0, 18.0], "25", 11.5, Ink);
    p.dim(1.8);
    p.line([(25.5, 5.0), (25.5, 27.0)]);
    p.line([(22.5, 4.0), (25.5, 5.5), (28.5, 4.0)]);
    p.line([(22.5, 28.0), (25.5, 26.5), (28.5, 28.0)]);
}

/// Every picture, by the name the toolbar asks for.
/// Draws one icon.
type Drawing = fn(&mut Pad);

pub const ICONS: &[(&str, Drawing)] = &[
    ("open", open),
    ("import", import),
    ("save", save),
    ("export", export),
    ("undo", undo),
    ("redo", redo),
    ("delete", delete),
    ("tolerance", tolerance),
    ("check", check),
    ("fit", fit),
    ("menu_file", menu_file),
    ("menu_look", menu_look),
    ("menu_sheet", menu_sheet),
    ("menu_views", menu_views),
    ("menu_dimensions", menu_dimensions),
    ("menu_notes_and_symbols", menu_notes),
    ("menu_edit", menu_edit),
    ("menu_other", menu_other),
    ("menu_review", menu_review),
    ("mark_box", mark_box),
    ("mark_circle", mark_circle),
    ("mark_item", mark_item),
    ("review_notes", review_notes),
    ("open_for_review", open_for_review),
    ("list_markups", list_markups),
    ("reply_markup", reply_markup),
    ("ask_markup", ask_markup),
    ("delete_markup", delete_markup),
    ("clear_markups", clear_markups),
    ("select", select),
    ("dimension", dimension),
    ("linear", linear),
    ("diameter", diameter),
    ("radius", radius),
    ("arclength", arclength),
    ("angle", angle),
    ("hole", hole),
    ("centermarks", centermarks),
    ("note", note),
    ("leader", leader),
    ("datum", datum),
    ("target", target),
    ("finish", finish),
    ("weld", weld),
    ("balloon", balloon),
    ("viewset", viewset),
    ("detail", detail),
    ("section", section),
    ("new_drawing", new_drawing),
    ("reimport_model", reimport_model),
    ("save_set", save_set),
    ("export_set", export_set),
    ("describe_model", describe_model),
    ("get_status", get_status),
    ("list_features", list_features),
    ("list_items", list_items),
    ("check_coverage", check_coverage),
    ("get_guide", get_guide),
    ("list_standards", list_standards),
    ("add_standard", add_standard),
    ("search_standards", search_standards),
    ("read_standard", read_standard),
    ("show_standard_page", show_standard_page),
    ("tolerance_stack", tolerance_stack),
    ("lookup_fit", lookup_fit),
    ("find_rule", find_rule),
    ("get_rule", get_rule),
    ("show_rule_example", show_rule_example),
    ("list_figures", list_figures),
    ("show_figure", show_figure),
    ("save_template", save_template),
    ("list_templates", list_templates),
    ("delete_template", delete_template),
    ("handoff_details", handoff_details),
    ("set_title_design", set_title_design),
    ("list_rules", list_rules),
    ("render_preview", render_preview),
    ("set_standard", set_standard),
    ("add_sheet", add_sheet),
    ("set_sheet_size", set_sheet_size),
    ("delete_sheet", delete_sheet),
    ("set_title_block", set_title_block),
    ("add_revision", add_revision),
    ("remove_revision", remove_revision),
    ("add_standard_views", add_standard_views),
    ("add_view", add_view),
    ("set_unhatched", set_unhatched),
    ("add_broken_out_section", add_broken_out_section),
    ("break_view", break_view),
    ("add_auxiliary_view", add_auxiliary_view),
    ("move_view", move_view),
    ("space_views", space_views),
    ("repeat_view", repeat_view),
    ("tidy_drawing", tidy_drawing),
    ("lay_out_drawing", lay_out_drawing),
    ("add_overlay", add_overlay),
    ("remove_overlay", remove_overlay),
    ("delete_view", delete_view),
    ("add_baseline_dimensions", add_baseline_dimensions),
    ("add_chain_dimensions", add_chain_dimensions),
    ("add_ordinate_dimensions", add_ordinate_dimensions),
    ("add_envelope_diameter", add_envelope_diameter),
    ("add_taper_callout", add_taper_callout),
    ("add_thread_callout", add_thread_callout),
    ("add_chamfer_callout", add_chamfer_callout),
    ("add_outline_table", add_outline_table),
    ("add_hole_table", add_hole_table),
    ("add_table", add_table),
    ("set_general_notes", set_general_notes),
    ("add_gdt_frame", add_gdt_frame),
    ("add_parts_list", add_parts_list),
    ("add_symmetry_marks", add_symmetry_marks),
    ("add_axis_symbol", add_axis_symbol),
    ("add_level", add_level),
    ("add_projected_zone", add_projected_zone),
    ("add_chain_line", add_chain_line),
    ("add_bolt_circle", add_bolt_circle),
    ("move_item", move_item),
    ("edit_item", edit_item),
];

/// Menu entries that are the very same tool as a toolbar button show the button's picture.
pub const SAME_AS: &[(&str, &str)] = &[
    ("open_drawing", "open"),
    ("import_model", "import"),
    ("save_drawing", "save"),
    ("export_drawing", "export"),
    ("check_drawing", "check"),
    ("delete_item", "delete"),
    ("set_tolerance", "tolerance"),
    ("add_linear_dimension", "linear"),
    ("add_diameter_dimension", "diameter"),
    ("add_radius_dimension", "radius"),
    ("add_arc_length_dimension", "arclength"),
    ("add_angular_dimension", "angle"),
    ("add_hole_callout", "hole"),
    ("add_center_marks", "centermarks"),
    ("add_note", "note"),
    ("add_leader_note", "leader"),
    ("add_datum", "datum"),
    ("add_datum_target", "target"),
    ("add_surface_finish", "finish"),
    ("add_weld_symbol", "weld"),
    ("add_balloon", "balloon"),
    ("set_view", "viewset"),
    ("add_detail_view", "detail"),
    ("add_section_view", "section"),
];
