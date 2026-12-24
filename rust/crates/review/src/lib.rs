//! The drawing checker and the coverage check.
//!
//! [`check`] looks at how a drawing is drawn: every drafting rule is tested on the finished sheet. [`coverage`] looks at
//! what it says: whether every feature of the part has a size and a position.

mod check;
mod coverage;
mod finding;
mod values;

pub use check::{RULES, check};
pub use coverage::{Checked, Coverage, Gap, coverage};
pub use finding::{Finding, Severity, Summary};
