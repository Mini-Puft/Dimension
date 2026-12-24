//! Reading a PDF: its own text, a picture of every page, and the text of a scanned page recognised from its picture.
//! The pictures and the recognition are those built into Windows, so nothing leaves the computer.

use std::panic::catch_unwind;
use std::path::Path;

use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Graphics::Imaging::BitmapDecoder;
use windows::Media::Ocr::OcrEngine;
use windows::Storage::StorageFile;
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
use windows::core::HSTRING;

use crate::{Error, Result, said, unreadable};

/// Dots per inch of a page picture: small figure text and the digits of a table are clear at this.
const DPI: f64 = 150.0;
/// Windows recognises no text in a picture larger than about this.
const LARGEST: f64 = 2500.0;
/// A page with less text of its own than this, in characters, is taken for a scan.
const SCANT: usize = 40;

pub(crate) struct Page {
    pub text: String,
    /// The text was recognised from the picture.
    pub recognised: bool,
}

pub(crate) struct Read {
    pub pages: Vec<Page>,
}

/// Writes `p001.png` and so on into the folder `pictures`.
pub(crate) fn read(file: &Path, pictures: &Path, progress: &mut dyn FnMut(usize, usize)) -> Result<Read> {
    let full = std::path::absolute(file).map_err(|e| unreadable(file, e))?;
    let refused = |e: windows::core::Error| Error::Said(format!("Windows cannot open the PDF {}: {}. If it is locked with a password, save an unlocked copy first.", file.display(), e.message().trim_end_matches('.')));
    let open = || -> windows::core::Result<PdfDocument> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(full.as_os_str()))?.join()?;
        PdfDocument::LoadFromFileAsync(&file)?.join()
    };
    let document = open().map_err(refused)?;
    let count = document.PageCount().map_err(refused)? as usize;
    if count == 0 {
        return said(format!("The PDF {} has no pages.", file.display()));
    }
    std::fs::create_dir_all(pictures).map_err(|e| unreadable(pictures, e))?;
    // The library that reads the text gives up on some files by panicking: those are read from their pictures.
    let own = catch_unwind(|| pdf_extract::extract_text_by_pages(&full)).ok().and_then(std::result::Result::ok).unwrap_or_default();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok();
    let mut pages = Vec::with_capacity(count);
    for n in 0..count {
        progress(n, count);
        let own = own.get(n).map(|text| tidy(text)).unwrap_or_default();
        let scan = own.chars().filter(|c| c.is_alphanumeric()).count() < SCANT;
        let (picture, seen) = draw(&document, n, engine.as_ref().filter(|_| scan)).map_err(|e| Error::Said(format!("Page {} of {} cannot be drawn: {}.", n + 1, file.display(), e.message())))?;
        let target = pictures.join(format!("p{:03}.png", n + 1));
        std::fs::write(&target, picture).map_err(|e| unreadable(&target, e))?;
        pages.push(if scan && seen.len() > own.len() { Page { text: seen, recognised: true } } else { Page { text: own, recognised: false } });
    }
    progress(count, count);
    Ok(Read { pages })
}

/// The picture of a page as a PNG file, and the text an engine recognises in it.
fn draw(document: &PdfDocument, page: usize, engine: Option<&OcrEngine>) -> windows::core::Result<(Vec<u8>, String)> {
    let page = document.GetPage(page as u32)?;
    // In 1/96 inch.
    let size = page.Size()?;
    let (width, height) = (f64::from(size.Width) / 96.0 * DPI, f64::from(size.Height) / 96.0 * DPI);
    let scale = (LARGEST / width.max(height)).min(1.0);
    let options = PdfPageRenderOptions::new()?;
    options.SetDestinationWidth((width * scale).round().max(1.0) as u32)?;
    options.SetDestinationHeight((height * scale).round().max(1.0) as u32)?;
    let stream = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&stream, &options)?.join()?;
    let length = stream.Size()? as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(length)?.join()?;
    let mut bytes = vec![0; length as usize];
    reader.ReadBytes(&mut bytes)?;
    let mut text = String::new();
    if let Some(engine) = engine {
        let bitmap = BitmapDecoder::CreateAsync(&stream)?.join()?.GetSoftwareBitmapAsync()?.join()?;
        for line in engine.RecognizeAsync(&bitmap)?.join()?.Lines()? {
            text.push_str(&line.Text()?.to_string_lossy());
            text.push('\n');
        }
    }
    Ok((bytes, text))
}

/// The text of a page without runs of spaces and empty lines, and without control characters.
fn tidy(text: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for line in text.replace(['\u{c}', '\u{b}'], "\n").replace('\r', "\n").lines() {
        let line: String = line.chars().filter(|c| !c.is_control() || *c == '\t').collect();
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            gap = !out.is_empty();
            continue;
        }
        if std::mem::take(&mut gap) {
            out.push('\n');
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}
