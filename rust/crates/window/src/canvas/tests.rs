use super::*;
use crate::samples::plate_sheet;

fn canvas() -> Canvas {
    let mut c = Canvas { size: vec2(1000.0, 700.0), ..Canvas::default() };
    c.show(Some(plate_sheet()), Vec::new());
    c.fit();
    c
}

#[test]
fn fitting_centres_the_sheet_and_zooming_keeps_the_point_under_the_mouse() {
    let mut c = canvas();
    let (a, b) = (c.to_canvas([0.0, 297.0]), c.to_canvas([420.0, 0.0]));
    assert!(((a.x + b.x) / 2.0 - 500.0).abs() < 0.1 && ((a.y + b.y) / 2.0 - 350.0).abs() < 0.1);
    assert!(a.y > 0.0 && b.x < 1000.0);
    let at = pos2(300.0, 200.0);
    let before = c.to_sheet(at);
    for _ in 0..40 {
        c.zoom_at(at, 1.2);
    }
    assert_eq!(c.zoom, 60.0, "never closer than this");
    let after = c.to_sheet(at);
    assert!(dist(before, after) < 1e-6);
}

#[test]
fn a_place_is_brought_into_view_at_a_size_that_can_be_read() {
    let mut c = canvas();
    let small = [100.0, 100.0, 104.0, 102.0];
    assert!(c.sees(small));
    c.show_box(small);
    assert!(4.0 * c.zoom >= 47.9 && c.sees(small), "zoom {}", c.zoom);
    c.zoom = 50.0;
    c.show_box([10.0, 10.0, 300.0, 200.0]);
    assert!(c.sees([10.0, 10.0, 300.0, 200.0]));
}

#[test]
fn clicks_select_items_pick_edges_and_find_views() {
    let mut c = canvas();
    let sheet = c.sheet.clone().unwrap();
    let dim = sheet.placed("d4").unwrap();
    let [a, _, b, _] = dim.texts[0];
    assert_eq!(c.press(g::lerp(a, b, 0.5), false, false), [Did::Selected("d4".into())]);
    assert_eq!(c.selection.as_deref(), Some("d4"));
    let moved = c.release([a[0], a[1] - 8.0], false);
    assert!(matches!(&moved[..], [Did::Dropped(id, change)] if id == "d4" && change.contains_key("offset")), "{moved:?}");
    // The outer edge of a view, away from any annotation.
    let edge = sheet.features.iter().find(|f| pick::item_at(&sheet, f.line[0]).is_none()).unwrap();
    let found = c.press(edge.line[0], false, false);
    assert!(matches!(&found[..], [Did::Picked { feature: Some(_), .. }]), "{found:?}");
    assert_eq!(c.selection, None);
    // Double click asks to change the text.
    assert_eq!(c.press(g::lerp(a, b, 0.5), false, true), [Did::EditRequested("d4".into())]);
    // With a tool in use a click goes to the tool.
    c.set_tool(Some("Click an arc".into()));
    assert!(matches!(&c.press(edge.line[0], false, false)[..], [Did::Clicked(_, Some(_))]));
    assert_eq!(c.escape(), Some(Did::Cancelled));
}

#[test]
fn dragging_in_mark_up_mode_makes_shapes_and_clicks_do_not() {
    let mut c = canvas();
    c.set_marking(Some(MarkTool::Box));
    assert!(c.press([50.0, 50.0], false, false).is_empty());
    let hint = c.moved([90.0, 80.0], false);
    assert!(matches!(&hint, Some(Did::Hint(t)) if t.starts_with("Box, inside only: takes only the items lying entirely inside it.  Drag the other way, or hold Alt for everything touched.")), "{hint:?}");
    let hint = c.moved([90.0, 80.0], true);
    assert!(matches!(&hint, Some(Did::Hint(t)) if t.starts_with("Box, everything touched") && t.ends_with("Let go of Alt for inside only.")), "{hint:?}");
    let did = c.release([90.0, 80.0], false);
    assert_eq!(did.last(), Some(&Did::ShapeDrawn(Shape::boxed([50.0, 50.0], [90.0, 80.0]), Rule::Window)));
    // Right to left is crossing.
    c.press([90.0, 80.0], false, false);
    assert_eq!(c.release([50.0, 50.0], false).last(), Some(&Did::ShapeDrawn(Shape::boxed([50.0, 50.0], [90.0, 80.0]), Rule::Crossing)));
    // A click, and a drag brought back to where it began.
    c.press([50.0, 50.0], true, false);
    assert_eq!(c.release([50.4, 50.0], false), [Did::MarkClicked([50.0, 50.0], true)]);
    c.press([50.0, 50.0], false, false);
    c.moved([90.0, 90.0], false);
    assert_eq!(c.release([50.4, 50.0], false).last(), Some(&Did::Hint(String::new())));
    // Esc with the button down gives up the drag only.
    c.press([50.0, 50.0], false, false);
    c.moved([90.0, 90.0], false);
    assert_eq!(c.escape(), Some(Did::Hint(String::new())));
    assert!(c.release([90.0, 90.0], false).is_empty());
    assert_eq!(c.escape(), Some(Did::Cancelled));
}

#[test]
fn the_chosen_mark_is_resized_by_its_handles_and_moved_by_its_inside() {
    let mut c = canvas();
    let mark = Mark { number: 4, sheet: "S1".into(), shape: Some((Shape::boxed([100.0, 100.0], [180.0, 160.0]), Rule::Crossing)), bounds: Some([100.0, 100.0, 180.0, 160.0]), note: "x".into(), ..Mark::default() };
    let sheet = c.sheet.clone();
    c.show(sheet, vec![mark]);
    c.set_marking(Some(MarkTool::Box));
    c.focus = Some(4);
    c.press([180.0, 160.0], false, false);
    assert_eq!(c.release([200.0, 170.0], false).last(), Some(&Did::MarkReshaped(Some(4), Shape::boxed([100.0, 100.0], [200.0, 170.0]))));
    c.press([140.0, 130.0], false, false);
    let hint = c.moved([150.0, 130.0], false);
    assert_eq!(hint, Some(Did::Hint("Moving the box (everything touched): its items are found again when you let go.".into())));
    assert_eq!(c.release([150.0, 130.0], false).last(), Some(&Did::MarkReshaped(Some(4), Shape::boxed([110.0, 100.0], [190.0, 160.0]))));
    // With Shift the mark is not taken hold of: the click may add an item.
    c.press([140.0, 130.0], true, false);
    assert_eq!(c.release([140.0, 130.0], false), [Did::MarkClicked([140.0, 130.0], true)]);
    // The tag chooses the mark, and opens it on a double click.
    let at = c.mark_rows()[0].tag;
    c.press(at, false, false);
    assert_eq!(c.release(at, false), [Did::MarkSelected(4)]);
    assert_eq!(c.press(at, false, true), [Did::MarkOpened(4)]);
}
