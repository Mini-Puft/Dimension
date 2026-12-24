//! What is painted over the sheet: the review marks, the shape being dragged, the edges a tool has picked, and the bar that
//! says what to do next.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use eframe::egui_wgpu::RenderState;

use super::{Canvas, Press, SIDE, Way, gpu, shapes};
use crate::look::{BLUE, BOLD, EDGE, INK, status_colour};
use dimension_document::marks::{Rule, Shape, Status};
use crate::pick;
use dimension_geom::geom2d::Pt;

/// The side of a grab handle.
const HANDLE: f32 = 7.0;

/// The colours CAD programs use for the two rules.
fn rule_colour(rule: Rule) -> Color32 {
    match rule {
        Rule::Window => Color32::from_rgb(0, 96, 210),
        Rule::Crossing => Color32::from_rgb(16, 140, 60),
    }
}

fn faint(colour: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), alpha)
}

impl Canvas {
    pub(super) fn paint(&mut self, ui: &egui::Ui, rect: Rect, state: Option<&RenderState>) {
        let painter = ui.painter_at(rect);
        let Some(sheet) = self.sheet.clone() else {
            let [r, g, b] = gpu::GROUND;
            painter.rect_filled(rect, 0.0, Color32::from_rgb(r, g, b));
            self.loaded = None;
            return;
        };
        if let Some(state) = state {
            let points = f64::from(ui.ctx().pixels_per_point());
            let look = gpu::Look {
                corner: self.origin,
                scale: self.zoom * points,
                size: [rect.width(), rect.height()].map(|side| (f64::from(side) * points).round().max(1.0) as u32),
                lit: self.lit(),
            };
            let gpu = self.painter.get_or_insert_with(|| gpu::Painter::new(state));
            if self.loaded.as_ref().is_none_or(|s| !std::sync::Arc::ptr_eq(s, &sheet)) {
                gpu.load(Some(shapes::Shapes::of(&sheet.scene)));
                self.loaded = Some(sheet.clone());
            }
            let picture = gpu.show(look, [sheet.scene.width, sheet.scene.height]);
            painter.image(picture, rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
            // On the light ground the paper needs an edge.
            let paper = Rect::from_two_pos(rect.min + self.to_canvas([0.0, 0.0]).to_vec2(), rect.min + self.to_canvas([sheet.scene.width, sheet.scene.height]).to_vec2());
            painter.rect_stroke(paper, 0.0, Stroke::new(1.0, Color32::from_rgb(196, 201, 209)), StrokeKind::Outside);
        }

        let at = |canvas: &Self, p: Pt| rect.min + canvas.to_canvas(p).to_vec2();
        self.paint_marks(&painter, rect);
        self.paint_pending(&painter, rect);
        let chosen = self.selected_shape().map(|(_, (shape, _), mark)| (shape, mark.status));
        let resizing = matches!(&self.press, Some(Press::Mark(drag)) if drag.way != Way::New);
        if let Some((shape, rule)) = self.rubber {
            self.paint_rubber(&painter, rect, &shape, rule);
            if resizing {
                self.paint_handles(&painter, rect, &shape, chosen.map_or(Status::Open, |c| c.1));
            }
        } else if let Some((shape, status)) = chosen {
            self.paint_handles(&painter, rect, &shape, status);
        }
        if let (Some(Press::Item { start, .. } | Press::View { start, .. }), Some(mouse)) = (&self.press, self.mouse) {
            let line = [at(self, *start), at(self, mouse)];
            painter.extend(egui::Shape::dashed_line(&line, Stroke::new(1.0, Color32::from_rgb(200, 30, 30)), 4.0, 2.0));
        }
        if self.tool.is_some() {
            let marked = self.marked.iter().map(|f| (f, Color32::from_rgb(20, 150, 70)));
            for ((feature, view), colour) in marked.chain(self.hover.iter().map(|f| (f, Color32::from_rgb(255, 130, 0)))) {
                if let Some(f) = pick::feature(&sheet, feature, view) {
                    painter.line(f.line.iter().map(|p| at(self, *p)).collect(), Stroke::new(2.5, colour));
                }
            }
        }
        self.paint_banner(&painter, rect);
    }

    /// The items drawn in the colour of the selection.
    fn lit(&self) -> Vec<String> {
        let focus = self.focus.filter(|_| self.show_marks);
        let marked = self.marks.iter().filter(|m| Some(m.number) == focus).chain(&self.pending).flat_map(|m| &m.items);
        self.selection.iter().chain(marked).cloned().collect()
    }

    /// The marks of the sheet on show: outline, connector and numbered tag, by status.
    fn paint_marks(&mut self, painter: &egui::Painter, rect: Rect) {
        self.mark_rows();
        let at = |p: Pt| rect.min + self.to_canvas(p).to_vec2();
        for row in &self.rows {
            let ink = status_colour(row.status);
            let chosen = self.focus == Some(row.number);
            let old = self.marks.iter().any(|m| m.number == row.number && m.freehand.is_some());
            for outline in &row.outlines {
                let points: Vec<_> = outline.iter().map(|p| at(*p)).collect();
                let line = Stroke::new(if chosen { 1.75 } else { 1.25 }, ink);
                // Faint: the drawing shows through. A freehand outline of an old mark may bend inward and is not filled.
                let fill = if old { Color32::TRANSPARENT } else { faint(ink, if chosen { 20 } else { 10 }) };
                painter.add(egui::Shape::convex_polygon(points, fill, line));
            }
            if let Some((a, b)) = row.connector {
                painter.line_segment([at(a), at(b)], Stroke::new(1.0, ink));
            }
            tag(painter, at(row.tag), (row.r * self.zoom) as f32, row.number, row.status);
        }
    }

    /// The mark being made, while its note is typed: its box or circle, or the clicked items, in dashed red.
    fn paint_pending(&self, painter: &egui::Painter, rect: Rect) {
        let (Some(mark), Some(sheet)) = (&self.pending, &self.sheet) else { return };
        if mark.sheet != sheet.id || self.rubber.is_some() && mark.shape.is_some() {
            return;
        }
        let ink = status_colour(Status::Open);
        for outline in mark.outlines(&sheet.boxes) {
            let mut points: Vec<_> = outline.iter().map(|p| rect.min + self.to_canvas(*p).to_vec2()).collect();
            painter.add(egui::Shape::convex_polygon(points.clone(), faint(ink, 16), Stroke::NONE));
            points.extend(points.first().copied());
            painter.extend(egui::Shape::dashed_line(&points, Stroke::new(1.25, ink), 6.0, 4.0));
        }
    }

    /// The box or circle while it is being dragged, resized or moved, showing by which rule it takes items: 'window' (inside
    /// only) a solid blue outline, 'crossing' (everything touched) a dashed green one, both faintly filled.
    fn paint_rubber(&self, painter: &egui::Painter, rect: Rect, shape: &Shape, rule: Rule) {
        let at = |p: Pt| rect.min + self.to_canvas(p).to_vec2();
        let ink = rule_colour(rule);
        let line = Stroke::new(1.0, ink);
        let solid = if rule == Rule::Window { line } else { Stroke::NONE };
        let outline: Vec<_> = match *shape {
            Shape::Box([a, b]) => {
                let drawn = Rect::from_two_pos(at(a), at(b));
                painter.rect(drawn, 0.0, faint(ink, 22), solid, StrokeKind::Middle);
                vec![drawn.left_top(), drawn.right_top(), drawn.right_bottom(), drawn.left_bottom(), drawn.left_top()]
            }
            Shape::Circle { centre, radius } => {
                let (c, r) = (at(centre), (radius * self.zoom) as f32);
                painter.circle(c, r, faint(ink, 22), solid);
                // Where the circle was begun.
                painter.line_segment([c - vec2(4.0, 0.0), c + vec2(4.0, 0.0)], line);
                painter.line_segment([c - vec2(0.0, 4.0), c + vec2(0.0, 4.0)], line);
                (0..=180_u8).map(|i| c + r * egui::Vec2::angled((f32::from(i) * 2.0).to_radians())).collect()
            }
        };
        if rule == Rule::Crossing {
            painter.extend(egui::Shape::dashed_line(&outline, line, 6.0, 4.0));
        }
    }

    /// The grab handles of the selected box or circle: white squares with a dark edge, the same size at every zoom.
    fn paint_handles(&self, painter: &egui::Painter, rect: Rect, shape: &Shape, status: Status) {
        let dark = status_colour(status).linear_multiply(1.0).to_array().map(|c| (f32::from(c) / 1.4) as u8);
        let edge = Stroke::new(1.0, Color32::from_rgb(dark[0], dark[1], dark[2]));
        for (_, p) in shape.handles(SIDE / self.zoom) {
            let c = painter.round_to_pixel_center(rect.min.x + self.to_canvas(p).x);
            let middle = pos2(c, painter.round_to_pixel_center(rect.min.y + self.to_canvas(p).y));
            painter.rect(Rect::from_center_size(middle, vec2(HANDLE, HANDLE)), 0.0, Color32::WHITE, edge, StrokeKind::Middle);
        }
    }

    /// The bar across the top: what to click next, or how the marking tool works.
    fn paint_banner(&self, painter: &egui::Painter, rect: Rect) {
        let laid = |text: String| painter.layout_no_wrap(text, FontId::proportional(13.0), INK);
        let (words, accent) = if let Some(prompt) = &self.tool {
            (laid(format!("{prompt}     (Esc to finish)")), BLUE)
        } else if let Some(tool) = self.marking {
            // The longest wording that fits: a narrow window, snapped to the side of the screen, gets the short one.
            let mut wordings = tool.banners().iter().map(|t| laid((*t).to_owned()));
            let shortest = laid((*tool.banners().last().expect("there is one")).to_owned());
            (wordings.find(|t| t.size().x + 44.0 <= rect.width()).unwrap_or(shortest), status_colour(Status::Open))
        } else {
            return;
        };
        let bar = Rect::from_min_size(pos2(rect.center().x - words.size().x / 2.0 - 22.0, rect.top() + 10.0), vec2(words.size().x + 44.0, 30.0));
        painter.add(egui::Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(28) }.as_shape(bar, 15.0));
        painter.rect(bar, 15.0, Color32::WHITE, Stroke::new(1.0, EDGE), StrokeKind::Inside);
        // The colour of what the tool makes: blue for the drawing, red for a mark.
        painter.circle_filled(bar.left_center() + vec2(16.0, 0.0), 4.0, accent);
        painter.galley(pos2(bar.left() + 28.0, bar.center().y - words.size().y / 2.0), words, INK);
    }
}

/// The numbered tag of a mark, on the sheet and in the panel.
pub fn tag(painter: &egui::Painter, centre: Pos2, r: f32, number: u32, status: Status) {
    painter.circle(centre, r, status_colour(status), Stroke::new(1.25, Color32::WHITE));
    let label = number.to_string();
    let size = r * match label.len() {
        1 => 1.25,
        2 => 1.0,
        _ => 0.8,
    };
    painter.text(centre, Align2::CENTER_CENTER, label, FontId::new(size.max(8.0), BOLD.clone()), Color32::WHITE);
}
