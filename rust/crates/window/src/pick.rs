//! What is under the mouse, and what a click or a drag on it means as a tool call.
//!
//! The tools of the toolbar call the same functions the agent uses, so a dimension added by clicking is attached to its
//! feature in exactly the same way.

use serde_json::{Value, json};

use dimension_tools::Map;

use crate::document::{EdgeKind, Feature, Placed, Sheet, View};
use dimension_geom::geom2d::{self as g, Box2, Pt, dist};

/// Annotations the mouse can move.
const DRAGGABLE: [&str; 17] = [
    "envelope", "table", "linear", "ordinate", "diameter", "radius", "hole_callout", "thread", "leader_note", "chamfer", "gdt", "finish", "note", "angular", "weld",
    "balloon", "datum_target",
];
/// Annotations it can only choose.
const CHOOSABLE: [&str; 4] = ["datum", "centermark", "centerline", "bolt_circle"];

/// The annotation at a point: lettering under it, else the nearest line within `reach`.
fn placed_at<'a>(placed: impl Iterator<Item = &'a Placed>, p: Pt, reach: f64) -> Option<&'a str> {
    let mut best = (reach, None);
    for one in placed {
        if one.texts.iter().any(|t| g::point_in_poly(p, &grown(t, 0.8))) {
            return Some(&one.id);
        }
        for (a, b) in one.segments() {
            let d = g::point_seg_dist(p, a, b);
            if d < best.0 {
                best = (d, Some(one.id.as_str()));
            }
        }
    }
    best.1
}

/// A turned rectangle made larger by `d` on every side.
fn grown(corners: &[Pt; 4], d: f64) -> [Pt; 4] {
    let u = g::unit(g::sub(corners[1], corners[0]));
    let v = [-u[1], u[0]];
    let out = |p: Pt, across: f64, up: f64| [p[0] + d * (u[0] * across + v[0] * up), p[1] + d * (u[1] * across + v[1] * up)];
    [out(corners[0], -1.0, -1.0), out(corners[1], 1.0, -1.0), out(corners[2], 1.0, 1.0), out(corners[3], -1.0, 1.0)]
}

/// The annotation a click with the Select tool takes.
pub fn item_at(sheet: &Sheet, p: Pt) -> Option<&str> {
    let of_use = |one: &&Placed| DRAGGABLE.contains(&one.r#type.as_str()) || CHOOSABLE.contains(&one.r#type.as_str());
    placed_at(sheet.placed.iter().filter(of_use), p, 2.5)
}

/// For a review mark: the annotation under a point, whatever kind it is, else the view the point is on.
pub fn anything_at(sheet: &Sheet, p: Pt, zoom: f64) -> Option<&str> {
    placed_at(sheet.placed.iter(), p, (6.0 / zoom).clamp(1.0, 2.5)).or_else(|| view_at(sheet, p).map(|v| v.id.as_str()))
}

fn area([x0, y0, x1, y1]: Box2) -> f64 {
    (x1 - x0) * (y1 - y0)
}

/// The view whose box holds a point; the smallest, when boxes nest.
pub fn view_at(sheet: &Sheet, p: Pt) -> Option<&View> {
    sheet.views.iter().filter(|v| g::box_contains(v.bounds, p, 3.0)).min_by(|a, b| area(a.bounds).total_cmp(&area(b.bounds)))
}

/// The edge nearest to a point. Visible edges win over hidden ones that are about as near.
pub fn feature_at(sheet: &Sheet, p: Pt, zoom: f64) -> Option<&Feature> {
    // Easier to hit when zoomed out: about 7 pixels, between 0.8 and 3 mm.
    let reach = (7.0 / zoom).clamp(0.8, 3.0);
    let mut best = (reach, None);
    for feature in &sheet.features {
        let away = if feature.visible { 0.0 } else { 0.6 };
        for (a, b) in feature.line.windows(2).map(|w| (w[0], w[1])) {
            let near = |axis: usize| a[axis].min(b[axis]) - reach <= p[axis] && p[axis] <= a[axis].max(b[axis]) + reach;
            if near(0) && near(1) {
                let d = g::point_seg_dist(p, a, b) + away;
                if d < best.0 {
                    best = (d, Some(feature));
                }
            }
        }
    }
    best.1
}

pub fn feature<'a>(sheet: &'a Sheet, id: &str, view: &str) -> Option<&'a Feature> {
    sheet.features.iter().find(|f| f.id == id && f.view == view)
}

fn tenth(x: f64) -> f64 {
    (x * 10.0).round_ties_even() / 10.0 + 0.0
}

/// Side and distance of a dimension line from where it was put: above or below, or left or right of a view.
fn beside(view: &View, horizontal: bool, p: Pt) -> (&'static str, f64) {
    let [x0, y0, x1, y1] = view.bounds;
    if horizontal {
        if p[1] > (y0 + y1) / 2.0 { ("top", p[1] - y1) } else { ("bottom", y0 - p[1]) }
    } else if p[0] > (x0 + x1) / 2.0 {
        ("right", p[0] - x1)
    } else {
        ("left", x0 - p[0])
    }
}

/// The `move_item` arguments a drag stands for, or None when it moves nothing.
pub fn drag_change(sheet: &Sheet, id: &str, start: Pt, end: Pt) -> Option<Map> {
    let placed = sheet.placed(id)?;
    let info = &placed.info;
    let view = placed.view.as_deref().and_then(|v| sheet.view(v));
    let change = match (placed.r#type.as_str(), view) {
        ("linear" | "ordinate", Some(view)) => {
            let horizontal = match info.side.as_deref()? {
                "top" | "bottom" => true,
                "left" | "right" => false,
                _ => return None,
            };
            let (side, offset) = beside(view, horizontal, end);
            json!({"side": side, "offset": tenth(offset.max(0.0))})
        }
        ("note" | "table", _) => {
            let at = sheet.item(id).map_or([0.0; 2], |i| i.at);
            json!({"x": tenth(at[0] + end[0] - start[0]), "y": tenth(at[1] + end[1] - start[1])})
        }
        ("angular", _) if info.vertex.is_some() => json!({"length": tenth(dist(end, info.vertex?))}),
        _ => {
            // A leader turns about the circle it points at, else about its tip.
            let (from, radius) = info.tip.and(info.center).map_or((info.tip?, 0.0), |c| (c, info.radius.unwrap_or(0.0)));
            json!({"angle": tenth(g::angle_deg(g::sub(end, from))), "length": tenth((dist(end, from) - radius).max(3.0))})
        }
    };
    into_arguments(change)
}

fn into_arguments(value: Value) -> Option<Map> {
    if let Value::Object(map) = value { Some(map) } else { None }
}

/// The direction of a straight edge; None for anything else.
fn line_direction(feature: &Feature) -> Option<Pt> {
    let (a, b) = (*feature.line.first()?, *feature.line.last()?);
    (feature.kind == EdgeKind::Line && dist(a, b) >= 1e-9).then(|| g::unit(g::sub(b, a)))
}

/// The call for a linear dimension from what was clicked and where it should go. With `smart`, two parallel edges get the gap
/// between them.
pub fn linear_call(sheet: &Sheet, first: &Feature, second: Option<&Feature>, p: Pt, first_offset: f64, smart: bool) -> Option<Map> {
    let view = sheet.view(&first.view)?;
    let place = |mut args: Value, horizontal: bool| {
        let (side, offset) = beside(view, horizontal, p);
        args["direction"] = if horizontal { "horizontal" } else { "vertical" }.into();
        args["side"] = side.into();
        if offset >= first_offset * 0.8 {
            args["offset"] = tenth(offset).into();
        }
        into_arguments(args)
    };
    let da = line_direction(first);
    let level = |d: Pt| d[1].abs() < 1e-6;
    let upright = |d: Pt| d[0].abs() < 1e-6;
    let Some(second) = second else {
        // One edge: its own length.
        let mut args = json!({"view": view.id, "from": format!("{}.start", first.id), "to": format!("{}.end", first.id)});
        return match da {
            Some(d) if level(d) => place(args, true),
            Some(d) if upright(d) => place(args, false),
            _ => {
                args["direction"] = "aligned".into();
                into_arguments(args)
            }
        };
    };
    let mut args = json!({"view": view.id, "from": first.id, "to": second.id});
    if smart
        && let (Some(da), Some(db)) = (da, line_direction(second))
        && g::cross(da, db).abs() < 1e-6
    {
        if upright(da) {
            return place(args, true);
        }
        if level(da) {
            return place(args, false);
        }
        args["direction"] = "perpendicular".into();
        args["near_feature"] = true.into();
        return into_arguments(args);
    }
    let ([ax, ay], [bx, by]) = (first.anchor, second.anchor);
    let beyond = |p: f64, a: f64, b: f64| (a.min(b) - p).max(p - a.max(b)).max(0.0);
    let horizontal = if (bx - ax).abs() < 1e-6 {
        false
    } else {
        (by - ay).abs() < 1e-6 || beyond(p[1], ay, by) >= beyond(p[0], ax, bx)
    };
    place(args, horizontal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Item, PlacedInfo};

    fn edge(id: &str, kind: EdgeKind, line: Vec<Pt>) -> Feature {
        let anchor = g::lerp(line[0], line[line.len() - 1], 0.5);
        Feature { id: id.into(), view: "V1".into(), kind, visible: true, line, anchor }
    }

    /// A view 40 x 20 at (100, 100) with its four edges, one hidden line close beside the lower edge, and three annotations.
    fn sheet() -> Sheet {
        let view = View { id: "V1".into(), scale: 1.0, bounds: [100., 100., 140., 120.], ..View::default() };
        let small = View { id: "V2".into(), scale: 1.0, bounds: [110., 104., 120., 112.], ..View::default() };
        let line = |id, a, b| edge(id, EdgeKind::Line, vec![a, b]);
        let mut hidden = line("E5", [100., 100.4], [140., 100.4]);
        hidden.visible = false;
        let features = vec![
            line("E1", [100., 100.], [140., 100.]), line("E2", [140., 100.], [140., 120.]), line("E3", [140., 120.], [100., 120.]), line("E4", [100., 120.], [100., 100.]), hidden,
        ];
        let text = |x: f64, y: f64| [[x, y], [x + 8., y], [x + 8., y + 3.], [x, y + 3.]];
        let placed = |id: &str, kind: &str, lines, texts, info| Placed { id: id.into(), r#type: kind.into(), view: Some("V1".into()), lines, texts, info };
        let all = vec![
            placed("d1", "linear", vec![vec![[100., 90.], [140., 90.]]], vec![text(116., 91.)], PlacedInfo { side: Some("bottom".into()), ..PlacedInfo::default() }),
            placed("h1", "hole_callout", vec![vec![[130., 110.], [150., 130.]]], vec![text(150., 129.)], PlacedInfo { tip: Some([130., 110.]), center: Some([130., 110.]), radius: Some(2.), ..PlacedInfo::default() }),
            placed("n1", "note", vec![], vec![text(20., 20.)], PlacedInfo::default()),
            placed("V1.label", "label", vec![], vec![text(116., 126.)], PlacedInfo::default()),
        ];
        let items = [("d1", [0.; 2]), ("h1", [0.; 2]), ("n1", [20., 23.])].map(|(id, at)| Item { id: id.into(), at, ..Item::default() }).to_vec();
        Sheet { id: "S1".into(), scene: dimension_output::Scene::default(), items, placed: all, views: vec![view, small], features, boxes: Default::default() }
    }

    #[test]
    fn lettering_wins_and_lines_are_taken_within_reach() {
        let s = sheet();
        assert_eq!(item_at(&s, [120., 92.]), Some("d1"));
        assert_eq!(item_at(&s, [104., 88.]), Some("d1"), "two millimetres off the line");
        assert_eq!(item_at(&s, [104., 87.]), None);
        assert_eq!(item_at(&s, [120., 127.]), None, "a view's own label cannot be dragged");
        assert_eq!(anything_at(&s, [120., 127.], 4.0), Some("V1.label"), "but it can be marked");
        assert_eq!(anything_at(&s, [115., 108.], 4.0), Some("V2"), "the smaller of two nested views");
        assert_eq!((anything_at(&s, [104., 88.], 2.0), anything_at(&s, [104., 88.], 10.0)), (Some("d1"), None), "zoomed in, the reach is shorter");
        assert_eq!(anything_at(&s, [5., 5.], 4.0), None);
    }

    #[test]
    fn a_visible_edge_wins_over_a_hidden_one_beside_it() {
        let s = sheet();
        assert_eq!(feature_at(&s, [120., 100.3], 4.0).unwrap().id, "E1");
        assert_eq!(feature_at(&s, [120., 101.6], 4.0).unwrap().id, "E1");
        assert!(feature_at(&s, [120., 110.], 4.0).is_none());
    }

    #[test]
    fn a_drag_is_a_side_and_an_offset_or_an_angle_and_a_length() {
        let s = sheet();
        let change = |id, end| Value::Object(drag_change(&s, id, [104., 90.], end).unwrap());
        assert_eq!(change("d1", [104., 84.96]), json!({"side": "bottom", "offset": 15.0}));
        assert_eq!(change("d1", [104., 131.2]), json!({"side": "top", "offset": 11.2}));
        assert_eq!(change("d1", [104., 101.]), json!({"side": "bottom", "offset": 0.0}), "never into the view");
        assert_eq!(change("h1", [130., 130.]), json!({"angle": 90.0, "length": 18.0}), "measured from the rim of the hole");
        assert_eq!(change("n1", [110., 85.]), json!({"x": 26.0, "y": 18.0}));
        assert!(drag_change(&s, "V1.label", [0.; 2], [9.; 2]).is_none());
    }

    #[test]
    fn a_linear_dimension_from_clicks() {
        let s = sheet();
        let at = |id: &str| feature(&s, id, "V1").unwrap();
        let call = |a, b: Option<&'static str>, p, smart| Value::Object(linear_call(&s, at(a), b.map(at), p, 10.0, smart).unwrap());
        assert_eq!(call("E1", None, [120., 85.], true), json!({"view": "V1", "from": "E1.start", "to": "E1.end", "direction": "horizontal", "side": "bottom", "offset": 15.0}));
        assert_eq!(call("E4", None, [98., 110.], true), json!({"view": "V1", "from": "E4.start", "to": "E4.end", "direction": "vertical", "side": "left"}), "too near for an offset of its own");
        assert_eq!(call("E2", Some("E4"), [120., 135.], true), json!({"view": "V1", "from": "E2", "to": "E4", "direction": "horizontal", "side": "top", "offset": 15.0}));
        assert_eq!(call("E1", Some("E3"), [155., 110.], true)["direction"], "vertical");
        assert_eq!(call("E1", Some("E2"), [120., 60.], false)["direction"], "horizontal");
        assert_eq!(call("E1", Some("E2"), [170., 105.], false)["side"], "right");
    }
}
