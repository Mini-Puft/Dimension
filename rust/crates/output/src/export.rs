//! The files of a drawing: one PDF with all its sheets, or one PNG, SVG or DXF file per sheet.

use std::path::{Path, PathBuf};

use crate::scene::{DimensionStyle, Scene};
use crate::{Error, dxf, pdf, png, svg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Pdf,
    Png,
    Svg,
    Dxf,
}

impl Format {
    /// The format named, or else the one the file's ending asks for.
    pub fn pick(name: Option<&str>, path: &Path) -> Result<Self, Error> {
        let ending = path.extension().unwrap_or_default().to_string_lossy();
        match name.filter(|n| !n.is_empty()).unwrap_or(&ending).to_lowercase().as_str() {
            "pdf" => Ok(Self::Pdf),
            "png" => Ok(Self::Png),
            "svg" => Ok(Self::Svg),
            "dxf" => Ok(Self::Dxf),
            _ => Err(Error::UnknownFormat),
        }
    }

    pub fn ending(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Png => "png",
            Self::Svg => "svg",
            Self::Dxf => "dxf",
        }
    }
}

/// Writes the sheets and returns the files made. The path gets the format's ending; where there are several sheets
/// and the format holds one, the files are named `<name>-sheet1`, `<name>-sheet2` and so on.
pub fn export(scenes: &[Scene], path: &Path, format: Format, dpi: f64, title: &str, style: &DimensionStyle) -> Result<Vec<PathBuf>, Error> {
    let mut path = path.to_owned();
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case(format.ending())) {
        path.set_extension(format.ending());
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|e| Error::Unwritable(folder.display().to_string(), e))?;
    }
    if format == Format::Pdf {
        return Ok(vec![write(path, &pdf::to_pdf(scenes, title))?]);
    }
    let name_of = |n: usize| match scenes.len() {
        1 => path.clone(),
        _ => {
            let part = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
            path.with_file_name(format!("{}-sheet{n}.{}", part(path.file_stem()), part(path.extension())))
        }
    };
    let mut written = Vec::new();
    for (n, scene) in (1..).zip(scenes) {
        let data = match format {
            Format::Png => png::to_png(scene, dpi, None)?,
            Format::Svg => svg::to_svg(scene).into_bytes(),
            Format::Dxf | Format::Pdf => dxf::to_dxf(scene, style).into_bytes(),
        };
        written.push(write(name_of(n), &data)?);
    }
    Ok(written)
}

fn write(path: PathBuf, data: &[u8]) -> Result<PathBuf, Error> {
    match std::fs::write(&path, data) {
        Ok(()) => Ok(path),
        Err(e) => Err(Error::Unwritable(path.display().to_string(), e)),
    }
}
