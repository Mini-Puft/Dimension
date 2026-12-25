//! The geometry under Dimension: the shapes of `dimension-solid`, looked at with `dimension-hidden`.
//!
//! This is all that `dimension-geom` knows of them; the rest of the program never sees a shape. The constants here tell
//! how much work can be given at once.

/// Gives up work that takes too long.
pub use dimension_solid::limit;

mod own;

pub use own::*;
