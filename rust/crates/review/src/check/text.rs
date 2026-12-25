//! Lettering: off the part, off other lines, off other lettering.

use dimension_document::Result;
use dimension_geom::geom2d::{self as g, Pt};
use dimension_sheet::placed::Role;
use dimension_sheet::sheets::{margin_mm, zone_divisions};
use dimension_sheet::value::quoted;
use indexmap::IndexMap;

use super::{Lettered, SheetCheck, is_annotation, move_it, on_cut_face};
use crate::Finding;
use crate::values::is_set;

impl SheetCheck<'_> {
    pub(super) fn text(&mut self) -> Result<()> {
        let (width, height) = self.sheet.spec.size_mm()?;
        let ticks = zone_divisions(width, height, margin_mm(width, height));
        self.not_drawable();
        for lettered in std::mem::take(&mut self.lettered) {
            self.one_text(&lettered, &ticks);
            self.lettered.push(lettered);
        }
        for (i, a) in self.lettered.iter().enumerate() {
            for b in &self.lettered[i + 1..] {
                if a.placed.id != b.placed.id && g::box_overlap(a.bounds, b.bounds, 0.0) && g::poly_poly_hit(&a.poly, &b.poly) {
                    let message = format!("The text of {} ({}) overlaps the text of {} ({}).", a.placed.id, a.quoted(), b.placed.id, b.quoted());
                    self.found.push(Finding::error("TEXT_OVERLAP", message).on(b.placed).fix(move_it(b.placed)).at(b.text.center()).other(&a.placed.id));
                }
            }
        }
        Ok(())
    }

    fn not_drawable(&mut self) {
        let lettering = &self.layout.pen().lettering;
        for placed in &self.layout.placed {
            let mut lost: Vec<char> = vec![];
            for ch in placed.texts.iter().flat_map(|text| lettering.missing(&text.block.text())) {
                if !lost.contains(&ch) {
                    lost.push(ch);
                }
            }
            if !lost.is_empty() {
                let listed: Vec<String> = lost.iter().map(|c| quoted(&c.to_string())).collect();
                let message = format!(
                    "{} holds {}, which the lettering font cannot draw; it shows as '?'. Use Latin letters and the drafting symbols.",
                    placed.id,
                    listed.join(", ")
                );
                self.found.push(Finding::warning("TEXT_NOT_DRAWABLE", message).on(placed).fix("Reword the text with characters the font has."));
            }
        }
    }

    fn one_text(&mut self, lettered: &Lettered, ticks: &[(Pt, Pt)]) {
        let Lettered { placed, text, poly, bounds } = lettered;
        let (id, center) = (&placed.id, text.center());
        if ticks.iter().any(|&(a, b)| g::box_overlap(*bounds, g::box_of(&[a, b]), 0.5) && g::seg_poly_hit(a, b, poly)) {
            let start = quoted(&text.block.text().chars().take(30).collect::<String>());
            let message = format!("The text of {id} ({start}) sits on a zone mark of the border.");
            self.found.push(Finding::warning("TEXT_ON_BORDER", message).on(placed).fix(move_it(placed)).at(center));
        }

        let hits = self.layout.part.poly_hits(poly);
        if let Some(first) = hits.first() {
            let what = if hits.iter().any(|s| !s.tag.hidden) { "a visible part line" } else { "a hidden line" };
            let message = format!("The text of {id} ({}) touches {what} of view {}.", lettered.quoted(), first.tag.view);
            self.found.push(Finding::error("TEXT_ON_PART", message).on(placed).fix(move_it(placed)).at(center));
        } else if let Some(rt) = self.view_of(placed).filter(|rt| is_annotation(&placed.kind) && rt.on_material(center)) {
            // Put beside its feature on purpose (ASME Y14.5 4.4.8 allows it where that is clearer), or a texture symbol
            // standing on its surface in a section, in the opening the plane cuts along (a bore, a slot): that is the
            // open side of the surface, where the symbol belongs (ASME Y14.36 para. 4.5 (a)).
            let asked = self.sheet.item(id).is_some_and(|item| is_set(item, "near"));
            let on_surface = placed.kind == "finish" && super::leader_of(placed).is_none() && on_cut_face(rt, center) == Some(false);
            if !asked && !on_surface {
                let message = format!("The text of {id} ({}) sits on the part. Dimensions belong outside the outline.", lettered.quoted());
                self.found.push(Finding::error("TEXT_INSIDE_OUTLINE", message).on(placed).fix(move_it(placed)).at(center));
            }
        } else if !["detail_circle", "cut_line"].contains(&placed.kind.as_str()) && !id.starts_with("ht_") {
            let under = self.layout.views.iter().find(|(view, rt)| {
                placed.view.as_ref() != Some(*view) && g::box_overlap(*bounds, rt.bbox(), 0.0) && rt.on_material(center)
            });
            if let Some((view, _)) = under {
                let message = format!("The text of {id} sits on view {view}.");
                self.found.push(Finding::error("VIEW_OVERLAP", message).on(placed).fix(move_it(placed)).at(center));
            }
        }

        // The value of a dimension on the lines of that dimension itself.
        if ["linear", "angular"].contains(&placed.kind.as_str()) {
            let own = |s: &&&g::Seg<_>| -> bool { let tag: &dimension_place::AnnTag = &s.tag; *tag.item == **id && matches!(tag.role, Role::Ext | Role::Dim) };
            if let Some(seg) = self.layout.ann.poly_hits(&g::shrunk(poly, 0.8)).iter().find(own) {
                let line = if seg.tag.role == Role::Ext { "extension" } else { "dimension" };
                let message = format!("The text of {id} ({}) stands on its own {line} line.", lettered.quoted());
                self.found.push(Finding::error("TEXT_ON_LINE", message).on(placed).fix(format!("move_item('{id}', auto=True)")).at(center));
            }
        }

        // Each item that runs through the text is named once, by the first of its lines met.
        let mut crossing: IndexMap<&str, Role> = IndexMap::new();
        for seg in self.layout.ann.poly_hits(poly) {
            if *seg.tag.item != **id && seg.tag.role != Role::Frame {
                crossing.entry(&seg.tag.item).or_insert(seg.tag.role);
            }
        }
        for (other, role) in crossing {
            if matches!(role, Role::Leader | Role::Dim) {
                let message = format!("A {} line of {other} runs through the text of {id}.", role.word());
                let mut finding = Finding::error("LEADER_CROSSES_TEXT", message).item(other).at(center).other(id);
                if let Some(line) = self.by_id.get(other) {
                    finding = finding.view(line.view.as_deref()).fix(move_it(line));
                }
                self.found.push(finding);
                continue;
            }
            let kind = match role {
                Role::Ext => "extension line",
                Role::Center => "centre line",
                Role::CenterSolid => "centre mark",
                _ => "line",
            };
            let message = format!("The text of {id} ({}) is crossed by a {kind} of {other}.", lettered.quoted());
            let finding = if role == Role::Ext { Finding::error("TEXT_ON_LINE", message) } else { Finding::warning("TEXT_ON_LINE", message) };
            self.found.push(finding.on(placed).fix(move_it(placed)).at(center).other(other));
        }
    }
}

impl Lettered<'_> {
    fn quoted(&self) -> String {
        quoted(&self.text.block.text())
    }
}
