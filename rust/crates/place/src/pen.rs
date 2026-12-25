//! What text is made with: the style of the drawing, its lettering, and the tables of fits.

use std::sync::Arc;

use dimension_geom::geom2d::Pt;
use dimension_sheet::font::{Face, Fonts, Lettering};
use dimension_sheet::style::{Fits, Style};
use dimension_sheet::textblock::{BlockStyle, Fragment, Line, PlacedText, TextBlock};
use dimension_sheet::{DataFolder, Map, Result};

use crate::item::number;

/// The fonts and tables of the data folder. Read once and handed to every layout.
#[derive(Clone)]
pub struct Resources {
    pub fonts: Arc<Fonts>,
    pub fits: Arc<Fits>,
}

impl Resources {
    pub fn load(data: &DataFolder) -> Result<Resources> {
        Ok(Resources { fonts: Fonts::load(data)?, fits: Arc::new(Fits::load(data)?) })
    }
}

#[derive(Clone)]
pub struct Pen {
    pub style: Style,
    pub lettering: Lettering,
    pub fits: Arc<Fits>,
}

impl Pen {
    /// The lettering is the drawing's own choice, or what its standard calls for.
    pub fn new(style: &Style, resources: &Resources) -> Pen {
        let lettering = resources.fonts.lettering(Face::of(style.standard, style.lettering));
        Pen { style: style.clone(), lettering, fits: resources.fits.clone() }
    }

    /// Text height of an item: its own, or the drawing's.
    pub(crate) fn height(&self, item: &Map) -> Result<f64> {
        Ok(number(item, "text_height")?.unwrap_or(self.style.text_h))
    }

    pub(crate) fn block(&self, lines: &[Line], h: f64, style: BlockStyle) -> TextBlock {
        TextBlock::new(lines, h, style, &self.lettering)
    }

    /// A single line of plain text.
    pub(crate) fn line(&self, text: impl Into<String>, h: f64) -> TextBlock {
        self.block(&[text_line(text)], h, BlockStyle::default())
    }

    pub(crate) fn boxed_line(&self, text: impl Into<String>, h: f64) -> TextBlock {
        self.block(&[text_line(text)], h, BlockStyle { boxed: true, ..Default::default() })
    }

    /// Room for a drawn symbol. `mid` is the height at which a leader meets it.
    pub(crate) fn room(&self, width: f64, height: f64, mid: f64, text_h: f64, label: &str) -> TextBlock {
        let mut spacer = TextBlock::spacer(width, height, text_h, label, &self.lettering);
        std::sync::Arc::make_mut(&mut spacer.rows)[0].mid = mid;
        spacer
    }
}

pub(crate) fn text_line(text: impl Into<String>) -> Line {
    Line::Text(vec![Fragment::text(text)])
}

/// The middle of the left end and of the right end of the lower edge of a placed text.
pub(crate) fn lower_ends(text: &PlacedText) -> (Pt, Pt) {
    (text.at([0.0, 0.0]), text.at([text.block.width, 0.0]))
}
