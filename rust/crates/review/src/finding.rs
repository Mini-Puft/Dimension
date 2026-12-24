//! What the checker says about a drawing.

use dimension_geom::geom2d::Pt;
use dimension_geom::num::round_nd;
use dimension_sheet::placed::Placed;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

/// One broken rule: which, where, in words, and the tool call that mends it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    pub code: &'static str,
    pub severity: Severity,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other_item: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    /// Where on the sheet, in mm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<Pt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    pub sheet: String,
}

/// Empty text is no name.
fn name(id: Option<&str>) -> Option<String> {
    id.filter(|id| !id.is_empty()).map(Into::into)
}

impl Finding {
    fn new(code: &'static str, severity: Severity, message: String) -> Self {
        Finding { code, severity, message, item: None, other_item: None, view: None, at: None, fix: None, sheet: String::new() }
    }

    pub(crate) fn error(code: &'static str, message: String) -> Self {
        Self::new(code, Severity::Error, message)
    }

    pub(crate) fn warning(code: &'static str, message: String) -> Self {
        Self::new(code, Severity::Warning, message)
    }

    /// About something drawn, and the view it belongs to.
    pub(crate) fn on(self, placed: &Placed) -> Self {
        self.item(&placed.id).view(placed.view.as_deref())
    }

    pub(crate) fn item(mut self, id: &str) -> Self {
        self.item = name(Some(id));
        self
    }

    pub(crate) fn other(mut self, id: &str) -> Self {
        self.other_item = name(Some(id));
        self
    }

    pub(crate) fn view(mut self, id: Option<&str>) -> Self {
        self.view = name(id);
        self
    }

    pub(crate) fn at(mut self, p: Pt) -> Self {
        self.at = Some(p.map(|c| round_nd(c, 1)));
        self
    }

    pub(crate) fn fix(mut self, call: impl Into<String>) -> Self {
        self.fix = name(Some(&call.into()));
        self
    }
}

/// The findings with their count. A drawing with warnings only counts as clean.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    pub clean: bool,
    pub errors: usize,
    pub warnings: usize,
    pub findings: Vec<Finding>,
}

impl Summary {
    pub fn of(findings: Vec<Finding>) -> Self {
        let count = |severity| findings.iter().filter(|f| f.severity == severity).count();
        let (errors, warnings) = (count(Severity::Error), count(Severity::Warning));
        Summary { clean: errors == 0, errors, warnings, findings }
    }
}
