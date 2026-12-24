//! The geometry kernel under Dimension, chosen when the program is built.
//!
//! Shapes are those of `dimension-solid`, looked at with `dimension-hidden`. With the feature `occt` they are
//! OpenCascade's, through `dimension-kernel`, to compare the two. Both offer the same types and calls, which is all
//! that `dimension-geom` knows of; the rest of the program never sees a shape. What the two do differently is told by
//! the constants here: how much work each can be given at once.

/// Gives up work that takes too long. OpenCascade never asks for the time, so it is only our own work that ends.
pub use dimension_solid::limit;

/// Always here, so that both can be asked the same in one program.
pub mod own;

#[cfg(feature = "occt")]
mod occt;

#[cfg(feature = "occt")]
pub use occt::*;
#[cfg(not(feature = "occt"))]
pub use own::*;
