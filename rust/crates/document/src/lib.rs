//! The open drawing and every operation on it: views, dimensions, callouts, tables, titles, files, undo and review marks.
//!
//! [`Document`] is what the tools and the window both call. Every operation either does what was asked, as one undo step,
//! or gives a [`DraftError`] that says what to change. An operation made of several, which may be refused half way, is
//! put between [`Document::checkpoint`] and [`Document::roll_back`].

mod anchors;
mod callouts;
mod centers;
mod document;
mod editing;
mod error;
mod files;
mod frames;
mod items;
mod kit;
mod linear;
mod lists;
pub mod marks;
mod models;
mod notes;
mod output;
pub mod paths;
mod review;
mod round;
mod sections;
mod settle;
mod sheets;
mod signature;
mod space;
mod stack;
mod symbols;
mod tables;
mod titles;
mod values;
mod views;

pub use callouts::{HoleCallout, Weld, fmt_ratio};
pub use dimension_sheet::Map;
pub use document::{Checkpoint, Document, Shown};
pub use editing::{Move, leader_off_arc};
pub use error::{DraftError, Result};
pub use frames::{Finish, Frame, FramePlace};
pub use items::Wording;
pub use kit::Kit;
pub use linear::{Run, SetKind};
pub use lists::Listing;
pub use models::{ImportOptions, Reattached, Reimported, Status};
pub use notes::NoteLook;
pub use review::MarkEdit;
pub use round::DiameterStyle;
pub use sections::Section;
pub use sheets::{Paper, Revision};
pub use signature::{Found, match_signature, signature_of};
pub use symbols::{AxisSymbol, DatumTarget};
pub use tables::{Origin, TableLook};
pub use views::{OverlayLook, ViewChange, ViewLook};

pub(crate) use error::refuse;
