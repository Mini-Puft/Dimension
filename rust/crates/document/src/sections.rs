//! Sections: cut views, windows cut into a view, stretches left out of a long part.

use std::sync::LazyLock;

use dimension_geom::geom2d::{self as g, Pt};
use dimension_geom::num::{hypot, order, round_nd};
use dimension_geom::vec::{Vec3, add, dot, mul, norm};
use dimension_place::{Axis, ViewRT, projected_position};
use dimension_sheet::drawing::View;
use dimension_sheet::value::{Fault, float, g as short, text, truthy};
use regex::Regex;
use serde_json::{Value, json};

use crate::centers::fix_axis;
use crate::models::Status;
use crate::signature::rounded3;
use crate::values::{is_set, kind, map, point, word};
use crate::views::off_center;
use crate::{Document, Map, Result, refuse};

/// How a section is cut and where it goes.
#[derive(Debug, Clone)]
pub struct Section<'a> {
    /// The cutting line in the parent view: vertical, horizontal or inclined (with `angle`).
    pub cut: &'a str,
    /// The way the arrows point: left, right, up or down.
    pub look: Option<&'a str>,
    pub label: Option<&'a str>,
    pub at: Option<Pt>,
    pub scale: Option<f64>,
    /// The half, seen in the parent view, that is shown cut open.
    pub half: Option<&'a str>,
    /// full, removed (only the cut face) or revolved (only the cut face, drawn on the parent view)
    pub kind: &'a str,
    /// A feature swung about the centre onto the cutting line.
    pub aligned_through: Option<&'a Value>,
    pub angle: Option<f64>,
}

impl Default for Section<'_> {
    fn default() -> Self {
        Section { cut: "vertical", look: None, label: None, at: None, scale: None, half: None, kind: "full", aligned_through: None, angle: None }
    }
}

/// A free point `@x,y` among the features of an offset section arrives cut in two at its own comma: it is put together
/// again.
fn rejoined(through: &[Value]) -> Vec<Value> {
    // The pattern is fixed and covered by the tests.
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*[-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?\s*$").expect("valid pattern"));
    let mut joined: Vec<Value> = vec![];
    for piece in through {
        let number = piece.as_str().filter(|p| NUMBER.is_match(p));
        let open = joined.last().and_then(Value::as_str).filter(|last| last.trim().starts_with('@') && !last.contains(','));
        if let (Some(number), Some(open)) = (number, open) {
            let whole = json!(format!("{},{}", open.trim(), number.trim()));
            joined.pop();
            joined.push(whole);
        } else {
            joined.push(piece.clone());
        }
    }
    joined
}

fn back(v: Vec3) -> Vec3 {
    mul(v, -1.0)
}

impl Document {
    /// Cuts the part through a feature of a view and shows what is behind the cutting line.
    pub fn add_section_view(&mut self, parent: &str, through: &Value, section: &Section) -> Result<Map> {
        let model = self.need_model()?.clone();
        let (sheet, record) = self.drawing.find_view(parent)?;
        let (sheet, record) = (sheet.id.clone(), record.clone());
        if !["standard", "auxiliary"].contains(&record.kind.as_str()) {
            refuse!("A section is cut from a standard or auxiliary view.");
        }
        let view = self.view(parent)?;
        let cut = section.cut.to_lowercase();
        let half = section.half.filter(|h| !h.is_empty());
        let several = through.as_array().is_some_and(|t| t.len() > 1);
        let slope = match cut.as_str() {
            "vertical" | "horizontal" => None,
            "inclined" => {
                let square = |angle: f64| angle.sin().abs() < 1e-6 || angle.cos().abs() < 1e-6;
                let Some(angle) = section.angle.map(f64::to_radians).filter(|a| !square(*a)) else {
                    refuse!("An inclined cutting line needs angle: its direction in degrees from horizontal in the parent view (not 0 or 90).");
                };
                if half.is_some() || section.aligned_through.is_some() || several {
                    refuse!("An inclined section is a plain full, removed or revolved section.");
                }
                Some(angle)
            }
            _ => refuse!("cut must be 'vertical', 'horizontal' or 'inclined' (with angle): the direction of the cutting line in the parent view."),
        };
        let vertical = cut == "vertical";
        let usual = if cut == "horizontal" { "down" } else { "right" };
        let look = section.look.filter(|l| !l.is_empty()).unwrap_or(usual).to_lowercase();
        let allowed: &[&str] = match cut.as_str() {
            "vertical" => &["left", "right"],
            "horizontal" => &["down", "up"],
            _ => &["down", "left", "right", "up"],
        };
        if !allowed.contains(&look.as_str()) {
            refuse!("For a {cut} cutting line, look must be one of: {} (the way the arrows point).", allowed.join(", "));
        }
        if !["full", "removed", "revolved"].contains(&section.kind) {
            refuse!("kind is 'full' (the usual section), 'removed' (only the cut face, placed anywhere) or 'revolved' (only the cut face, drawn on the parent view where it is cut).");
        }
        let features = match through {
            Value::Array(pieces) => rejoined(pieces),
            one => vec![one.clone()],
        };
        let offset = features.len() > 1;
        let on_sheet = self.locate(&view, features.first().unwrap_or(&Value::Null))?;
        let in_view = view.from_sheet(on_sheet);
        let whole = view.geom.whole().clone();
        let cam = view.camera;
        let mut look_way = match look.as_str() {
            "left" => back(cam.right),
            "right" => cam.right,
            "up" => cam.up,
            _ => back(cam.up),
        };
        let mut up = match (vertical, look.as_str()) {
            (true, _) => cam.up,
            (false, "down") => back(cam.eye),
            (false, _) => cam.eye,
        };
        if let Some(angle) = slope {
            // An auxiliary section: the plane stands on a sloping line, and the view looks square at it.
            let line = add(mul(cam.right, angle.cos()), mul(cam.up, angle.sin()));
            let square = add(mul(cam.right, angle.sin()), mul(cam.up, -angle.cos()));
            look_way = if dot(square, look_way) >= 0.0 { square } else { back(square) };
            up = if dot(line, cam.up) >= 0.0 { line } else { back(line) };
        }
        // The viewer stands on the side the arrows point away from.
        let eye = back(look_way);
        let label = self.label_or_next(section.label);
        let mut spec = map! {"point": rounded3(whole.unproject(in_view), 5), "normal": rounded3(eye, 6)};
        if let Some(half) = half {
            // Half section: only the half of the part on this side of the point is cut open.
            let sides = if vertical { [("top", cam.up), ("bottom", back(cam.up))] } else { [("left", back(cam.right)), ("right", cam.right)] };
            let Some((_, side)) = sides.iter().find(|(name, _)| *name == half) else {
                refuse!("For a {cut} cutting line, half is one of: {} (the half, seen in the parent view, that is shown cut open).", sides.map(|(name, _)| name).join(", "));
            };
            spec.insert("side".into(), json!(rounded3(*side, 6)));
        }
        if offset {
            // Offset section: one plane through each feature, stepping half way between neighbours.
            if half.is_some() || section.aligned_through.is_some() {
                refuse!("An offset section (several 'through' features) cannot also be a half or aligned section.");
            }
            let along = if vertical { cam.up } else { cam.right };
            let mut points = vec![];
            for feature in &features {
                let q = whole.unproject(view.from_sheet(self.locate(&view, feature)?));
                points.push((dot(q, along), q));
            }
            points.sort_by(|a, b| order(&a.0, &b.0));
            let step = |n: usize| {
                let (t, q) = points[n];
                let lo = if n == 0 { -1e6 } else { ((points[n - 1].0 + t) / 2.0).max(-1e6) };
                let hi = points.get(n + 1).map_or(1e6, |next| ((t + next.0) / 2.0).min(1e6));
                json!({"point": rounded3(q, 5), "lo": round_nd(lo, 4), "hi": round_nd(hi, 4)})
            };
            let steps: Vec<Value> = (0..points.len()).map(step).collect();
            spec.insert("point".into(), steps[0]["point"].clone());
            spec.insert("steps".into(), json!(steps));
            spec.insert("along".into(), json!(rounded3(along, 6)));
        }
        if let Some(through) = section.aligned_through {
            // Aligned section: the half of the part holding this feature is swung about the centre until the feature
            // lies on the cutting line.
            if half.is_some() {
                refuse!("An aligned section cannot also be a half section.");
            }
            let arm = g::sub(view.from_sheet(self.locate(&view, through)?), in_view);
            if hypot(arm[0], arm[1]) < 1e-6 {
                refuse!("aligned_through must be a feature away from the centre the cutting line passes through.");
            }
            let mut line = if vertical { [0.0, 1.0] } else { [1.0, 0.0] };
            if g::dot(arm, line) > 0.0 {
                line = line.map(|c| -c); // the straight arm runs the other way from the swung arm
            }
            let in_model = |d: Pt| add(mul(cam.right, d[0]), mul(cam.up, d[1]));
            let target = line.map(|c| -c);
            let angle = g::cross(arm, target).atan2(g::dot(arm, target)).to_degrees();
            let swung = in_model(arm);
            spec.insert("aligned".into(), json!({"axis": rounded3(cam.eye, 6), "keep": rounded3(in_model(line), 6), "arm": rounded3(mul(swung, 1.0 / norm(swung)), 6), "angle": round_nd(angle, 5)}));
        }
        let revolved = section.kind == "revolved";
        if section.kind != "full" {
            spec.insert("slice".into(), json!(true));
        }
        if revolved {
            spec.insert("revolved".into(), json!(true));
        }
        self.snapshot();
        let id = self.drawing.next_id("V");
        let mut made = View {
            kind: "section".into(),
            direction: record.direction,
            scale: section.scale.filter(|s| *s != 0.0).unwrap_or(record.scale),
            show_hidden: false,
            label: label.clone(),
            parent: Some(record.id),
            eye: Some(json!(eye)),
            up: Some(json!(up)),
            line_weight: revolved.then(|| json!(self.drawing.style.thin)),
            cut: Some(Value::Object(spec.clone())),
            ..View::new(&id)
        };
        self.drawing.sheet_mut(Some(&sheet))?.views.push(made.clone());
        self.changed();
        let child = match ViewRT::new(&self.drawing, self.drawing.sheet(Some(&sheet))?, &made, &model) {
            Ok(child) => child,
            Err(why) => return Err(self.undone(why.0)),
        };
        made.center = if revolved {
            // Drawn in place: the cut point of the section lands on the cut point in the parent view.
            let point = crate::signature::vector(&spec["point"])?;
            g::sub(on_sheet, g::mul(child.geom.whole().project(point), made.scale))
        } else {
            section.at.unwrap_or_else(|| projected_position(&self.drawing, &view, &child.camera, child.geom.bbox(), made.scale, 42.0))
        };
        self.view_mut(&id)?.center = made.center;
        let note = if !revolved && section.at.is_none() { self.settle_view(&sheet, &id, Some(view.center))? } else { None };
        self.changed();
        let told = if offset {
            "offset"
        } else if section.aligned_through.is_some() {
            "aligned"
        } else {
            section.kind
        };
        let mut out = map! {"id": id, "label": label, "kind": told, "center": point(self.drawing.find_view(&id)?.1.center, 2)};
        if let Some(note) = note {
            out.insert("note".into(), json!(note));
        }
        Ok(out)
    }

    /// Leaves part of a section without section lining: a rib, web, spoke or shaft cut along its length. Returns the
    /// boxes left clear, in view mm.
    pub fn add_unhatched(&mut self, id: &str, around: Option<&Value>, width: f64, height: f64) -> Result<Vec<Value>> {
        self.must_be_cut(id)?;
        let Some(around) = around.filter(|_| width != 0.0 && height != 0.0) else {
            refuse!("Give around (the middle of the rib or spoke), width and height in model mm, or clear=true.");
        };
        let view = self.view(id)?;
        let [u, v] = view.from_sheet(self.locate(&view, around)?);
        self.snapshot();
        let view = self.view_mut(id)?;
        let mut all = view.unhatched.as_ref().and_then(Value::as_array).cloned().unwrap_or_default();
        all.push(json!([u - width / 2.0, v - height / 2.0, u + width / 2.0, v + height / 2.0].map(|c| round_nd(c, 4))));
        view.unhatched = Some(json!(all));
        self.changed();
        Ok(all)
    }

    /// Lines the whole section again.
    pub fn clear_unhatched(&mut self, id: &str) -> Result<()> {
        self.must_be_cut(id)?;
        self.snapshot();
        self.view_mut(id)?.unhatched = None;
        self.changed();
        Ok(())
    }

    fn must_be_cut(&self, id: &str) -> Result<()> {
        if !self.drawing.find_view(id)?.1.cut.as_ref().is_some_and(truthy) {
            refuse!("{id} is not a section view.");
        }
        Ok(())
    }

    /// Cuts a window into a view, down to a depth, to show what is inside without a separate section view.
    pub fn add_broken_out_section(&mut self, id: &str, center: &Value, width: f64, height: f64, depth: f64) -> Result<Map> {
        let model = self.need_model()?.clone();
        let (sheet, record) = self.drawing.find_view(id)?;
        let sheet = sheet.id.clone();
        let set = |value: &Option<Value>| value.as_ref().is_some_and(truthy);
        if !["standard", "auxiliary"].contains(&record.kind.as_str()) || set(&record.cut) || set(&record.breaks) {
            refuse!("A broken-out section is cut into a plain standard or auxiliary view (not a section, detail or broken view).");
        }
        if width <= 0.0 || height <= 0.0 || depth <= 0.0 {
            refuse!("width, height and depth are in model mm and must be greater than zero.");
        }
        let view = self.view(id)?;
        let p = view.from_sheet(self.locate(&view, center)?);
        let b = view.geom.bbox();
        if p[0] + width / 2.0 < b[0] || p[0] - width / 2.0 > b[2] || p[1] + height / 2.0 < b[1] || p[1] - height / 2.0 > b[3] {
            refuse!(
                "The window at {} lies off the part in view {id}: nothing would be cut. Put its middle on the part, for example on a feature id or '@x,y' inside the outline ({:.1} to {:.1} across, {:.1} to {:.1} up).",
                text(center),
                b[0],
                b[2],
                b[1],
                b[3]
            );
        }
        let cam = view.camera;
        let m = model.bbox();
        let corners = [m[0], m[3]].into_iter().flat_map(|x| [m[1], m[4]].into_iter().flat_map(move |y| [m[2], m[5]].map(|z| [x, y, z])));
        let front = corners.map(|c| dot(c, cam.eye)).fold(f64::MIN, f64::max);
        let on_view = view.geom.whole().unproject(p);
        let at = add(on_view, mul(cam.eye, front - depth - dot(on_view, cam.eye)));
        // Where the centre lines and marks of this view run now: one whose hole the window cuts open stays in place.
        let mut axes: Vec<(String, Axis)> = vec![];
        for item in &self.drawing.sheet(Some(&sheet))?.items {
            if word(item, "view") == id && ["centerline", "centermark"].contains(&kind(item)) && is_set(item, "sig") && !is_set(item, "lost") {
                axes.extend(view.layout().axis_of(&view, item)?.map(|axis| (word(item, "id").to_owned(), axis)));
            }
        }
        self.snapshot();
        let made = self.view_mut(id)?;
        made.cut = Some(json!({"point": rounded3(at, 5), "normal": rounded3(cam.eye, 6), "box": {"right": rounded3(cam.right, 6), "u": width / 2.0, "v": height / 2.0}}));
        if made.label.is_empty() {
            // What its feature ids start with; not a name, and not lettered under the view.
            made.label = format!("B{id}");
        }
        self.changed();
        let (on, made) = self.drawing.find_view(id)?;
        if let Err(why) = ViewRT::new(&self.drawing, on, made, &model) {
            return Err(self.undone(format!("The broken-out section could not be cut: {why}")));
        }
        let mut report = self.reattach()?;
        for (lost, axis) in &axes {
            let Some(item) = self.item_mut(&sheet, lost).filter(|i| is_set(i, "lost")) else { continue };
            // The hole is no longer whole in this view, but it is still there in the part and the window shows it in
            // section on the same axis: the line keeps to that axis.
            fix_axis(item, axis);
            for key in ["lost", "lost_reason", "sig"] {
                item.shift_remove(key);
            }
            for row in report.iter_mut().filter(|r| r.id == *lost) {
                (row.status, row.reason) = (Status::Kept, None);
            }
        }
        self.forget_layout(&sheet);
        let report: Vec<Map> = report.iter().map(|r| r.to_map()).collect();
        Ok(map! {
            "view": id, "depth": depth, "reattached": report,
            "note": "Feature ids in this view changed (they now start with 'B' and the view's id, such as BV1:E12). Call list_features again before adding dimensions here."
        })
    }

    /// Leaves out a stretch of a long part so the rest can be drawn larger. Dimensions still give true sizes.
    pub fn break_view(&mut self, id: &str, axis: &str, stretch: Option<[f64; 2]>) -> Result<Map> {
        let (sheet, record) = self.drawing.find_view(id)?;
        if !["standard", "auxiliary", "section"].contains(&record.kind.as_str()) {
            refuse!("A standard, auxiliary or section view can be broken; a detail or pictorial view cannot.");
        }
        let (k, code) = match axis {
            "horizontal" => (0, "h"),
            "vertical" => (1, "v"),
            _ => refuse!("axis is 'horizontal' (a stretch between two positions across the view is left out) or 'vertical'."),
        };
        let Some([start, end]) = stretch else {
            refuse!("Give start and end: the two positions in view mm between which the part is left out (list_features gives view coordinates).");
        };
        let (lo, hi) = (start.min(end), start.max(end));
        let plain = View { breaks: None, ..record.clone() };
        let b = ViewRT::new(&self.drawing, sheet, &plain, self.need_model()?)?.geom.bbox();
        if lo <= b[k] || hi >= b[k + 2] {
            refuse!("The break must lie inside the part: between {:.2} and {:.2} in this view.", b[k], b[k + 2]);
        }
        let least = 12.0 / record.scale;
        if hi - lo < least {
            refuse!("That stretch is too short to be worth breaking: it must be at least {} mm long at this view's scale.", short(least));
        }
        let mut breaks: Vec<Map> = record.breaks.as_ref().and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object).cloned().collect();
        let end_of = |b: &Map, key: &str| Ok::<_, crate::DraftError>(float(b.get(key).ok_or_else(|| Fault::Missing(key.into()))?)?);
        for other in breaks.iter().filter(|b| word(b, "axis") == code) {
            if lo < end_of(other, "to")? && end_of(other, "from")? < hi {
                refuse!("That stretch overlaps a break this view already has. Remove it first with break_view(view=..., remove=true).");
            }
        }
        breaks.push(map! {"axis": code, "from": round_nd(lo, 4), "to": round_nd(hi, 4)});
        let from = |b: &Map| b.get("from").and_then(Value::as_f64).unwrap_or(0.0);
        breaks.sort_by(|a, b| word(a, "axis").cmp(word(b, "axis")).then_with(|| order(&from(a), &from(b))));
        self.snapshot();
        let before = self.view(id)?.bbox();
        self.view_mut(id)?.breaks = Some(json!(breaks));
        self.changed();
        // The shortened view stays centred where the full one was, not hanging from one end.
        if let Err(why) = self.center_again(id, before) {
            return Err(self.undone(format!("The view could not be broken there: {why}")));
        }
        self.refresh_tables()?;
        Ok(map! {"view": id, "breaks": breaks, "left_out_mm": round_nd(hi - lo, 3), "note": "Dimensions across the break still show the true size. Check the positions of projected views with render_preview."})
    }

    /// Draws a broken view in full again, centred where the broken one was.
    pub fn unbreak_view(&mut self, id: &str) -> Result<()> {
        self.drawing.find_view(id)?;
        self.snapshot();
        let before = self.view(id)?.bbox();
        self.view_mut(id)?.breaks = None;
        self.changed();
        self.center_again(id, before)?;
        self.refresh_tables()?;
        Ok(())
    }

    fn center_again(&mut self, id: &str, before: g::Box2) -> Result<()> {
        let off = off_center(before, self.view(id)?.bbox());
        let view = self.view_mut(id)?;
        view.center = g::add(view.center, off);
        self.changed();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_point_cut_at_its_comma_is_put_together() {
        let joined = |pieces: Value| json!(rejoined(pieces.as_array().unwrap()));
        assert_eq!(joined(json!(["@1.5", " -2e1", "H3", "7"])), json!(["@1.5,-2e1", "H3", "7"]));
        assert_eq!(joined(json!(["@1,2", "3"])), json!(["@1,2", "3"]));
    }
}
