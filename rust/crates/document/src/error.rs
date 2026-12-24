//! The one error of this crate.

use dimension_sheet::value::Fault;

use crate::paths;

/// A request that cannot be done, with a message that says what to change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftError(pub String);

pub type Result<T> = std::result::Result<T, DraftError>;

impl DraftError {
    pub fn new(text: impl Into<String>) -> Self {
        DraftError(text.into())
    }
}

impl std::fmt::Display for DraftError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DraftError {}

macro_rules! said_by {
    ($($source:ty),*) => {
        $(impl From<$source> for DraftError {
            fn from(error: $source) -> Self {
                DraftError(error.to_string())
            }
        })*
    };
}
said_by!(dimension_sheet::Error, dimension_geom::Error, dimension_library::Error, dimension_place::PlaceError);

impl From<dimension_output::Error> for DraftError {
    fn from(error: dimension_output::Error) -> Self {
        DraftError(match &error {
            dimension_output::Error::Unwritable(path, why) => paths::unwritten(why, path.as_ref()),
            _ => error.to_string(),
        })
    }
}

impl From<Fault> for DraftError {
    fn from(fault: Fault) -> Self {
        DraftError(match fault {
            Fault::Missing(key) => format!("Something this needs is missing: {key}."),
            Fault::NotANumber(bad) => format!("could not convert string to float: {bad}"),
            other => dimension_sheet::Error::from(other).0,
        })
    }
}

/// Leaves the function with a message for the person who asked.
macro_rules! refuse {
    ($($message:tt)*) => {
        return Err($crate::DraftError(format!($($message)*)))
    };
}
pub(crate) use refuse;
