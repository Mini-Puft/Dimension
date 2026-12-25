//! The tools: what an agent, or a person by the forms of the window, can do to a drawing.
//!
//! [`TOOLS`] lists them with their descriptions and schemas; [`Session::call`] carries one out on the open drawing. A
//! call is one undo step, or is refused with nothing changed and a [`DraftError`] that says what to give instead.
//! [`presence`] is how the server and the window find each other when a drawing is to be reviewed.

mod args;
mod on_show;
pub mod both;
pub mod looks;
pub mod plan;
pub mod presence;
mod schema;
mod sense;
mod session;
mod sets;
pub mod tidy;
mod tool;
mod tools;

pub use args::{is_no_number, no_number};
pub use dimension_document::{DraftError, Map, Result};
pub use on_show::SheetOnShow;
pub use session::{Session, ShowWindow, Told};
pub use tools::NONE_ADDED;
pub use tool::{Answer, TOOLS, Tool, find};
