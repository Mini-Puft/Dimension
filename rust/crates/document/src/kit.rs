//! What every document needs and none changes: read once, shared by all.

use std::sync::Arc;

use dimension_geom::project::ExactHelper;
use dimension_place::{Pen, Resources};
use dimension_sheet::DataFolder;
use dimension_sheet::style::Style;
use dimension_sheet::titleblock::TitleTemplate;

use crate::Result;

/// The program's own data, and how it works out exact views of heavy models.
pub struct Kit {
    pub data: DataFolder,
    /// Fonts and tables of fits.
    pub resources: Resources,
    standard_block: TitleTemplate,
    /// The program that works out exact views in a process of its own; without it they are worked out here.
    pub helper: Option<ExactHelper>,
}

impl Kit {
    pub fn load(data: DataFolder, helper: Option<ExactHelper>) -> Result<Arc<Kit>> {
        Ok(Arc::new(Kit { resources: Resources::load(&data)?, standard_block: TitleTemplate::from_file(&data.join("standard.yaml"))?, data, helper }))
    }

    /// The title block of a drawing that has none of its own, with the entries the person keeps for every drawing as
    /// they are now.
    pub fn standard_block(&self) -> TitleTemplate {
        self.standard_block.clone().with_own_entries()
    }

    /// What a drawing of this style is written with.
    pub(crate) fn pen(&self, style: &Style) -> Pen {
        Pen::new(style, &self.resources)
    }
}
