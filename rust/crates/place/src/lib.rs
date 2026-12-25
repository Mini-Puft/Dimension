//! Views on the sheet, automatic placement of dimensions and callouts, and composing the drawn scene.
//!
//! * `ViewRT` is a view as it sits on its sheet: `ViewRT::new(&drawing, &sheet, &view, &model)`.
//! * `Layout` places every item of a sheet: `Layout::new(&drawing, &sheet, Some(&model), &resources)`. It keeps its own
//!   copy of the sheet and borrows nothing, so one can be kept as `Arc<Layout>` while the drawing is edited on. Of use
//!   from outside: the fields `views` (by view id, in sheet order), `placed`, `problems`, `part`, `border` and `title`, and
//!   the methods `find`, `anchor`, `anchor3d`, `axis_of`, `edge_frame`, `text_conflicts`, `seg_conflicts`, `in_sheet`.
//! * `Resources` holds the fonts and the tables of fits: loaded once, handed to every layout.
//! * `PlaceError::Unresolved` says that a feature is not in its view (`Unresolved` in the Python version). Every
//!   `PlaceError` turns into the `Error` of dimension-sheet with `?`.
//! * `compose(&drawing, &sheet, &layout)` makes the scene of dimension-output. `simple_text` and `emit_text` add lettering to
//!   a scene; the lettering of a drawing is `layout.pen().lettering`.
//! * `arrange_standard_views` returns the gap it settled for beside the views.

mod aligned;
mod arrange;
mod callout;
mod clip;
mod compose;
mod emptiest;
mod envelope;
mod gdt;
mod item;
mod layout;
mod pen;
mod spacing;
mod symbols;
mod view;

pub use arrange::{Arranged, Arrangement, arrange_standard_views, aux_camera, drawable_area, projected_position, revision_box};
pub use callout::hole_callout_lines;
pub use clip::{Polyline, clip_circle, clip_half};
pub use compose::{TextLook, compose, emit_text, simple_text, title_values};
pub use emptiest::emptiest;
pub use envelope::{RingPart, envelope_radius};
pub use gdt::{GDT_SYMBOLS, MODIFIERS, NEEDS_DATUM, NO_DATUM, gdt_cells, gdt_frame_lines, gdt_symbol};
pub use layout::{AnnTag, Axis, EdgeFrame, Layout, Near, Pair, stands_on, PartTag, PlaceError, Problem, SegCheck, Shows, Tapped, Way, longest_leader, shows_thread};
pub use pen::{Pen, Resources};
pub use spacing::{CLEAR, TO_BORDER, note_on, Body, Even, Room, Standing, free_places, standings};
pub use symbols::finish::{finish_rows, finish_text};
pub use symbols::weld::{WELD_EXTRAS, WELDS};
pub use view::{CutRecord, DrawnLines, HalfPlane, Overlay, Ring, SCALES, ViewRT, camera_for};
