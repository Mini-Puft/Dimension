//! The drawn sheets: as a scene, as a picture, as files.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use dimension_output::{DimensionStyle, Format, Scene, png};
use dimension_place::compose;
use dimension_sheet::value::text;

use crate::marks::{draw_marks, layout_boxes};
use crate::{Document, Result};

impl Document {
    /// Everything drawn on a sheet. The review marks are laid over it only when asked for: a proof, never the drawing.
    pub fn scene(&mut self, sheet: Option<&str>, marks: bool) -> Result<Scene> {
        let layout = self.layout(sheet)?;
        let sheet = self.drawing.sheet(sheet)?;
        let mut scene = compose(&self.drawing, sheet, &layout)?;
        if marks {
            let on_sheet: Vec<_> = self.marks()?.into_iter().filter(|m| m.sheet == sheet.id).collect();
            draw_marks(&mut scene, &on_sheet, &layout_boxes(&layout).shown, &layout.pen().lettering);
        }
        Ok(scene)
    }

    /// A sheet, or a region of it in sheet mm, as a PNG picture. The items named in `highlight` are set off.
    pub fn preview(&mut self, sheet: Option<&str>, dpi: f64, region: Option<[f64; 4]>, highlight: &HashSet<String>, marks: bool) -> Result<Vec<u8>> {
        Ok(png::png_bytes(&self.scene(sheet, marks)?, dpi, region, highlight)?)
    }

    /// Writes the drawing, or one sheet of it, as pdf, png, svg or dxf. The format is the file's ending unless one is
    /// named. Returns the files made.
    pub fn export(&mut self, path: &Path, format: Option<&str>, sheet: Option<&str>, dpi: f64, marks: bool) -> Result<Vec<PathBuf>> {
        let format = Format::pick(format, path)?;
        let sheets: Vec<String> = match sheet.filter(|s| !s.is_empty()) {
            Some(sheet) => vec![self.drawing.sheet(Some(sheet))?.id.clone()],
            None => self.drawing.sheets.iter().map(|s| s.id.clone()).collect(),
        };
        let scenes = sheets.iter().map(|id| self.scene(Some(id), marks)).collect::<Result<Vec<_>>>()?;
        let s = &self.drawing.style;
        let style = DimensionStyle {
            text_h: s.text_h,
            arrow_len: s.arrow_len,
            ext_gap: s.ext_gap,
            ext_over: s.ext_over,
            text_gap: s.text_gap,
            text_mode: s.text_mode.word().into(),
            thin: s.thin,
            thick: s.thick,
        };
        let title = self.drawing.title.get("title").map(text).unwrap_or_default();
        Ok(dimension_output::export(&scenes, path, format, dpi, &title, &style)?)
    }
}
