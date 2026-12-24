//! The rules for marks, from the Python version's tests/test_markup.py: the part that needs no drawing.

use std::collections::{BTreeSet, HashMap};

use dimension_geom::geom2d::{self as g, Box2, Pt, dist};
use serde_json::{Value, json};

use super::*;

fn mark(of: Value) -> Mark {
    try_mark(of).unwrap()
}

fn try_mark(of: Value) -> Result<Mark> {
    let mut whole = json!({"number": 1, "sheet": "S1", "note": "x"});
    for (key, value) in of.as_object().unwrap() {
        whole[key] = value.clone();
    }
    Mark::read(whole.as_object().unwrap())
}

#[test]
fn a_drag_is_a_box_or_a_circle_with_a_rule() {
    // Left to right is a window, right to left is crossing; Alt gives the other one.
    assert_eq!(drag_rule(false, [10.0, 10.0], [40.0, 30.0], false), Rule::Window);
    assert_eq!(drag_rule(false, [10.0, 30.0], [40.0, 10.0], false), Rule::Window);
    assert_eq!(drag_rule(false, [40.0, 10.0], [10.0, 30.0], false), Rule::Crossing);
    assert_eq!(drag_rule(false, [10.0, 10.0], [40.0, 30.0], true), Rule::Crossing);
    assert_eq!(drag_rule(false, [40.0, 10.0], [10.0, 30.0], true), Rule::Window);
    // A circle has no direction.
    assert_eq!(drag_rule(true, [40.0, 10.0], [10.0, 30.0], false), Rule::Window);
    assert_eq!(drag_rule(true, [10.0, 10.0], [40.0, 30.0], true), Rule::Crossing);
    assert_eq!(Rule::ALL.map(Rule::words), ["inside only", "everything touched"]);
    assert!(is_click([10.0, 10.0], [11.5, 11.0], CLICK_MM) && !is_click([10.0, 10.0], [13.0, 13.0], CLICK_MM));
    assert!(!is_click([0.0, 0.0], [1.0, 1.0], 0.5), "zoomed far in, a small drag is still a drag");

    let boxed = Shape::boxed([40.0, 30.0], [10.0, 12.5]);
    assert_eq!(boxed, Shape::Box([[10.0, 12.5], [40.0, 30.0]]));
    assert!(boxed.contains([10.0, 12.5]) && boxed.contains([25.0, 20.0]) && !boxed.contains([9.9, 20.0]));
    let circle = Shape::circle([100.0, 80.0], 20.0);
    assert_eq!(circle.bounds(), [80.0, 60.0, 120.0, 100.0]);
    assert_eq!(circle.outline().len(), 48);
    assert!(circle.outline().iter().all(|p| (dist(*p, [100.0, 80.0]) - 20.0).abs() < 0.02));
    assert!(circle.contains([120.0, 80.0]) && !circle.contains([115.0, 95.0]));
}

/// A dimension line 50 long with an extension line at each end, its number in a small box above the middle.
fn extents() -> Vec<(&'static str, Extent)> {
    let dimension = Extent {
        segments: vec![([10.0, 10.0], [60.0, 10.0]), ([10.0, 4.0], [10.0, 12.0]), ([60.0, 4.0], [60.0, 12.0])],
        outlines: vec![vec![[30.0, 11.0], [40.0, 11.0], [40.0, 15.0], [30.0, 15.0]]],
    };
    let far = Extent { segments: vec![([200.0, 200.0], [210.0, 200.0])], outlines: vec![vec![[200.0, 201.0], [210.0, 201.0], [210.0, 205.0], [200.0, 205.0]]] };
    vec![("dim", dimension), ("small", Extent { segments: vec![([32.0, 20.0], [38.0, 20.0])], outlines: vec![] }), ("far", far), ("nothing", Extent::default())]
}

#[test]
fn window_takes_what_lies_inside_and_crossing_what_is_touched() {
    let extents = extents();
    let taken = |shape: Shape, rule| items_taken(&shape, extents.iter().map(|(id, e)| (*id, e)), rule);
    let boxed = |a: Pt, b: Pt| Shape::boxed(a, b);
    let whole = boxed([8.0, 2.0], [62.0, 22.0]);
    assert_eq!(taken(whole, Rule::Window), ["dim", "small"]);
    assert_eq!(taken(whole, Rule::Crossing), ["dim", "small"]);
    // Round the number only: the lines of the dimension run out of the box.
    let number = boxed([28.0, 10.5], [42.0, 16.0]);
    assert!(taken(number, Rule::Window).is_empty(), "the real extent counts, not just the lettering");
    assert_eq!(taken(number, Rule::Crossing), ["dim"]);
    // Across an extension line only.
    assert_eq!(taken(boxed([8.0, 5.0], [12.0, 7.0]), Rule::Crossing), ["dim"]);
    assert!(taken(boxed([8.0, 5.0], [12.0, 7.0]), Rule::Window).is_empty());
    assert_eq!(taken(boxed([33.0, 12.0], [36.0, 14.0]), Rule::Crossing), ["dim"], "inside the lettering");
    assert!(taken(boxed([70.0, 30.0], [90.0, 40.0]), Rule::Crossing).is_empty());
    // A line that passes through without ending in it.
    assert!(taken(boxed([20.0, 8.0], [24.0, 9.5]), Rule::Crossing).is_empty());
    assert_eq!(taken(boxed([20.0, 8.0], [24.0, 10.5]), Rule::Crossing), ["dim"]);

    let circle = |x, y, r| Shape::circle([x, y], r);
    assert_eq!(taken(circle(35.0, 12.0, 30.0), Rule::Window), ["dim", "small"]);
    assert_eq!(taken(circle(35.0, 13.0, 8.0), Rule::Window), ["small"], "the number is inside, the dimension is not");
    assert_eq!(taken(circle(35.0, 13.0, 8.0), Rule::Crossing), ["dim", "small"]);
    assert_eq!(taken(circle(35.0, 13.0, 1.0), Rule::Crossing), ["dim"], "a circle inside the lettering");
    assert!(taken(circle(20.0, 13.0, 2.9), Rule::Crossing).is_empty());
    assert_eq!(taken(circle(20.0, 13.0, 3.1), Rule::Crossing), ["dim"]);
    assert_eq!(taken(circle(56.0, 16.0, 7.3), Rule::Crossing), ["dim"], "the rim reaches the corner of an extension line");
}

#[test]
fn a_view_is_taken_only_whole() {
    let views: [(&str, Box2); 2] = [("V1", [0.0, 0.0, 40.0, 30.0]), ("V2", [30.0, 20.0, 90.0, 70.0])];
    assert_eq!(views_taken(&Shape::boxed([-5.0, -5.0], [45.0, 35.0]), views), ["V1"]);
    assert!(views_taken(&Shape::boxed([15.0, 10.0], [25.0, 20.0]), views).is_empty());
    assert_eq!(views_taken(&Shape::circle([20.0, 15.0], 26.0), views), ["V1"]);
    assert!(views_taken(&Shape::circle([20.0, 15.0], 24.0), views).is_empty());
    assert_eq!(view_under([12.0, 12.0, 16.0, 16.0], views), Some("V1"));
    assert_eq!(view_under([80.0, 60.0, 84.0, 64.0], views), Some("V2"));
    assert_eq!(view_under([35.0, 22.0, 39.0, 26.0], views), Some("V1"), "where views overlap, the smaller one");
    assert_eq!(view_under([200.0, 200.0, 210.0, 210.0], views), None);
    assert_eq!(where_in_view([38.0, 28.0], views[0].1), "upper right");
    assert_eq!(where_in_view([20.0, 15.0], views[0].1), "middle");
    assert_eq!(where_in_view([20.0, 2.0], views[0].1), "lower middle");
    assert_eq!(where_in_view([-4.0, 15.0], views[0].1), "middle left, outside the outline");
}

#[test]
fn handles_resize_and_move_a_shape() {
    use Handle::{E, N, Ne, Nw, S, Se, Sw, W};
    let names = |shape: Shape, room| shape.handles(room).into_iter().map(|(handle, _)| handle).collect::<Vec<_>>();
    let at = |shape: Shape, which| shape.handles(0.0).into_iter().find(|(handle, _)| *handle == which).unwrap().1;
    let boxed = Shape::boxed([10.0, 10.0], [50.0, 30.0]);
    assert_eq!(names(boxed, 0.0), [Sw, S, Se, E, Ne, N, Nw, W]);
    assert_eq!((at(boxed, Ne), at(boxed, S)), ([50.0, 30.0], [30.0, 10.0]));
    assert_eq!(names(boxed, 25.0), [Sw, S, Se, Ne, N, Nw], "a short side keeps its corners only");
    assert_eq!(boxed.handle_at([50.5, 29.6], 1.0, 0.0), Some(Ne));
    assert_eq!(boxed.handle_at([30.0, 20.0], 1.0, 0.0), None);
    assert_eq!(boxed.handle_at([10.4, 20.3], 1.0, 0.0), Some(W));
    assert_eq!(boxed.reshaped(Ne, [70.0, 45.0]), Shape::boxed([10.0, 10.0], [70.0, 45.0]));
    assert_eq!(boxed.reshaped(W, [0.0, 99.0]), Shape::boxed([0.0, 10.0], [50.0, 30.0]), "a side handle moves its one edge");
    assert_eq!(boxed.reshaped(S, [99.0, 5.0]).bounds(), [10.0, 5.0, 50.0, 30.0]);
    assert_eq!(boxed.reshaped(E, [5.0, 20.0]), Shape::boxed([10.0, 10.0], [11.0, 30.0]), "an edge stops short of the one opposite");
    assert_eq!(boxed.shifted(5.0, -2.5), Shape::boxed([15.0, 7.5], [55.0, 27.5]));

    let circle = Shape::circle([100.0, 80.0], 20.0);
    assert_eq!(names(circle, 0.0), [E, N, W, S]);
    assert_eq!(at(circle, N), [100.0, 100.0]);
    assert_eq!(circle.reshaped(E, [130.0, 80.0]), Shape::circle([100.0, 80.0], 30.0));
    assert_eq!(circle.reshaped(N, [100.0, 80.2]), Shape::circle([100.0, 80.0], LEAST_MM));
    assert_eq!(circle.shifted(-10.0, 4.0).bounds(), [70.0, 64.0, 110.0, 104.0]);
}

#[test]
fn a_mark_is_put_into_shape_and_old_loops_still_read() {
    let made = mark(json!({"kind": "box", "rule": "crossing", "corners": [[40, 30], [10, 12]], "items": ["d1"]}));
    let file = Value::Object(made.to_map());
    assert_eq!(file["corners"], json!([[10.0, 12.0], [40.0, 30.0]]));
    assert_eq!(file["loop"], json!([[10.0, 12.0], [40.0, 12.0], [40.0, 30.0], [10.0, 30.0]]));
    assert_eq!(file["box"], json!([10.0, 12.0, 40.0, 30.0]));
    assert_eq!(Mark::read(&made.to_map()).unwrap(), made);
    let ring = mark(json!({"kind": "circle", "centre": [100, 80], "radius": 20}));
    assert_eq!(ring.shape, Some((Shape::circle([100.0, 80.0], 20.0), Rule::Window)));
    assert_eq!(Mark::read(&ring.to_map()).unwrap(), ring);
    let place = mark(json!({"kind": "area", "corners": [[0, 0], [5, 5]]}));
    assert_eq!((place.kind, place.drawn_as()), (Kind::Area, "box"), "a box that took nothing can still be resized");
    // A mark from before boxes and circles keeps exactly the entries it had.
    let old = mark(json!({"kind": "loop", "loop": [[0, 0], [10, 1], [11, 9], [1, 10]], "items": ["d1"], "note": "old"}));
    assert_eq!(old.to_map().keys().collect::<Vec<_>>(), ["number", "sheet", "kind", "loop", "box", "items", "view", "note", "status", "thread"]);
    assert_eq!((old.shape, old.drawn_as(), old.bounds), (None, "loop", Some([0.0, 0.0, 11.0, 10.0])));
    let clicked = mark(json!({"kind": "items", "box": [1, 1, 5, 5], "items": ["d1"]}));
    assert!(!clicked.to_map().contains_key("rule") && clicked.drawn_as() == "items");
    for bad in [json!({"kind": "box"}), json!({"kind": "circle", "centre": [1, 1]}), json!({"kind": "box", "corners": [[0, 0], [1, 1]], "rule": "lasso"}), json!({"kind": "lasso"}), json!({"number": 0})] {
        assert!(try_mark(bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn tags_sit_outside_their_marks_and_clear_of_each_other() {
    let nothing: HashMap<String, Box2> = HashMap::new();
    let paper = Some([420.0, 297.0]);
    let marks: Vec<Mark> = (1..4).map(|n| mark(json!({"number": n, "kind": "area", "centre": [100, 100], "radius": 15}))).collect();
    let rows = place_tags(&marks, &nothing, paper, TAG_R);
    assert_eq!(rows.iter().map(|r| r.number).collect::<Vec<_>>(), [1, 2, 3]);
    let ring = marks[0].outline().unwrap();
    for (n, row) in rows.iter().enumerate() {
        assert!(!g::point_in_poly(row.tag, &ring), "a tag is never on top of what its mark encloses");
        assert!(ring.iter().all(|p| dist(row.tag, *p) >= row.r - 0.5));
        assert!(rows[n + 1..].iter().all(|other| dist(row.tag, other.tag) >= row.r + other.r));
    }
    assert_eq!(rows[0].connector, None, "a tag right beside its mark needs no connector");
    assert_eq!((tag_at(&rows, rows[1].tag, TAG_SLACK), tag_at(&rows, [5.0, 5.0], TAG_SLACK)), (Some(2), None));
    assert!(mark_at(&rows, ring[3], TAG_SLACK).is_some());
    // In the corner of the sheet, and crowded: the tags stay on the paper and are joined to their mark.
    let corner: Vec<Mark> = (1..9).map(|n| mark(json!({"number": n, "kind": "area", "corners": [[395, 275], [415, 295]]}))).collect();
    let many = place_tags(&corner, &nothing, paper, TAG_R);
    let first = &many[0];
    assert!(first.r <= first.tag[0] && first.tag[0] <= 420.0 - first.r && first.r <= first.tag[1] && first.tag[1] <= 297.0 - first.r);
    assert!(many.iter().any(|r| r.connector.is_some()));
    assert!(many.iter().enumerate().all(|(n, a)| many[n + 1..].iter().all(|b| a.tag != b.tag)));
    // A mark on clicked items is drawn round each of them where it is now.
    let clicked = mark(json!({"kind": "items", "box": [10, 10, 30, 14], "items": ["d1", "d2"]}));
    let shapes = clicked.outlines(&HashMap::from([("d1".to_owned(), [50.0, 50.0, 70.0, 54.0]), ("d2".to_owned(), [80.0, 50.0, 90.0, 54.0])]));
    let round_first = g::box_of(&shapes[0]);
    assert!(shapes.len() == 2 && round_first[0] < 50.0 && 50.0 < round_first[2]);
    assert_eq!(clicked.outlines(&nothing).len(), 1, "items that are gone: the place where they were");
}

#[test]
fn merge_keeps_what_each_side_added() {
    let said = |who, text: &str, time: &str| Entry { who, text: text.into(), time: time.into() };
    let base = mark(json!({"kind": "area", "box": [0, 0, 5, 5], "note": "move this"}));
    let asked = said(Who::Ai, "Where to?", "2026-01-01 10:00");
    let mine = [Mark { status: Status::Question, thread: vec![asked.clone()], ..base.clone() }];
    let answered = Mark { thread: vec![asked, said(Who::User, "Below the view", "2026-01-01 10:05")], ..base };
    let theirs = [answered, mark(json!({"number": 2, "kind": "area", "box": [0, 0, 5, 5], "note": "new one"}))];
    let none = BTreeSet::new();
    let (merged, touched) = merge(&mine, &theirs, &none);
    assert_eq!(touched, [1, 2]);
    assert_eq!(merged[0].status, Status::Open);
    assert_eq!(merged[0].thread.iter().map(|e| e.who).collect::<Vec<_>>(), [Who::Ai, Who::User]);
    assert!(merge(&merged, &merged, &none).1.is_empty(), "nothing new, nothing touched");
    assert_eq!(summary(&merged), "2 review notes open");
    assert_eq!(counts(&merged), Counts { open: 2, question: 0, done: 0 });
    // A mark resized in the file is taken as the file has it, unless this side resized it itself.
    let boxed = mark(json!({"kind": "box", "corners": [[0, 0], [5, 5]], "items": ["d1"]}));
    let resized = mark(json!({"kind": "box", "corners": [[0, 0], [9, 9]], "items": ["d1", "d2"]}));
    let (taken, touched) = merge(std::slice::from_ref(&boxed), std::slice::from_ref(&resized), &none);
    assert_eq!((touched, &taken[0]), (vec![1], &resized));
    let (kept, touched) = merge(std::slice::from_ref(&boxed), &[resized], &BTreeSet::from([1]));
    assert_eq!((touched, &kept[0]), (vec![], &boxed));
}
