//! Drawn primitives and the PDF, DXF, SVG and PNG writers.
//!
//! One display list per sheet ([`Scene`]); every output draws from it:
//!
//! - [`pdf::to_pdf`]: vector pages, one per scene, with an invisible text layer for searching.
//! - [`svg::to_svg`]: the same shapes as SVG, one group per layer.
//! - [`png::to_png`], [`png::png_bytes`], [`png::to_image`]: pictures at a given resolution, whole or in part.
//! - [`dxf::to_dxf`]: layers, linetypes, text and DIMENSION entities for CAD programs.
//! - [`export::export`]: the files of a drawing, named as the program names them.
//!
//! The writers return bytes or text and leave the files to the caller; only `export` touches the disk.

pub mod dxf;
pub mod export;
mod numbers;
pub mod pdf;
pub mod picture;
pub mod png;
mod raster;
mod scene;
mod stroke;
pub mod svg;

pub use export::{Format, export};
pub use scene::{DimensionStyle, Frag, Layer, LinearDimension, Linetype, Prim, Pt, Rgb, Scene, Shape, TextRec};

/// Why a drawing could not be written. The messages are shown to the person as they are.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("The region is empty or lies outside the sheet.")]
    EmptyRegion,
    #[error("Export format must be pdf, png, svg or dxf.")]
    UnknownFormat,
    #[error("Could not write {0}.")]
    Unwritable(String, #[source] std::io::Error),
}

/// How text files end their lines. The Python version writes them in text mode, which follows the system.
const NEWLINE: &str = if cfg!(windows) { "\r\n" } else { "\n" };
