//! Scenes as a PDF file, one page each: vector lines and outlines, and the lettering again as invisible text so that
//! the file can be searched and text can be copied.
//!
//! The file holds six kinds of object, so it is written directly.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write as _;

use flate2::Compression;
use flate2::write::ZlibEncoder;

use crate::picture;
use crate::scene::{Layer, Linetype, Prim, Pt, Scene, Shape};

const MM_TO_PT: f64 = 72.0 / 25.4;

/// A length or position in points, as the page content writes it.
fn pt(mm: f64) -> String {
    format!("{:.2}", mm * MM_TO_PT)
}

/// The drawing operators of one page, collected as text.
#[derive(Default)]
struct Content {
    text: String,
    /// The dash pattern in force, so that it is stated only when it changes.
    dash: Option<Linetype>,
}

impl Content {
    fn line(&mut self, operators: std::fmt::Arguments) {
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        let _ = self.text.write_fmt(operators);
    }

    fn path(&mut self, pts: &[Pt], close: bool) {
        for (n, p) in pts.iter().enumerate() {
            self.line(format_args!("{} {} {}", pt(p[0]), pt(p[1]), if n == 0 { "m" } else { "l" }));
        }
        if close {
            self.line(format_args!("h"));
        }
    }

    fn dash(&mut self, linetype: Linetype) {
        if self.dash != Some(linetype) {
            let pattern: Vec<String> = linetype.dashes().unwrap_or_default().iter().map(|&v| pt(v)).collect();
            self.line(format_args!("[{}] 0 d", pattern.join(" ")));
            self.dash = Some(linetype);
        }
    }

    fn prim(&mut self, prim: &Prim) {
        // A coloured mark (review mark-up on a proof) is the same three shapes, in colour and never dashed.
        let (tone, stroke, fill) = match prim.color {
            Some(rgb) => (rgb.map(|c| format!("{:.3}", f64::from(c) / 255.0)).join(" "), "RG", "rg"),
            None => (format!("{:.3}", f64::from(prim.gray) / 255.0), "G", "g"),
        };
        match &prim.shape {
            Shape::Line(pts) if pts.len() >= 2 => {
                self.dash(if prim.color.is_some() { Linetype::Solid } else { prim.linetype });
                self.line(format_args!("{tone} {stroke} {:.3} w", (prim.width * MM_TO_PT).max(0.1)));
                self.path(pts, false);
                self.line(format_args!("S"));
            }
            Shape::Fill(pts) if !pts.is_empty() => {
                self.line(format_args!("{tone} {fill}"));
                self.path(pts, true);
                if prim.layer == Layer::Shade && prim.color.is_none() {
                    // Stroke in the same tone so no hairline shows between shading triangles.
                    self.dash(Linetype::Solid);
                    self.line(format_args!("{tone} {stroke} 0.6 w B"));
                } else {
                    self.line(format_args!("f"));
                }
            }
            Shape::Glyph(contours) => {
                self.line(format_args!("{tone} {fill}"));
                for contour in contours {
                    self.path(contour, true);
                }
                self.line(format_args!("f"));
            }
            _ => {}
        }
    }
}

/// The page's operators, and the picture files it shows in the order of their names Im1, Im2, ...
fn page(scene: &Scene) -> (Vec<u8>, Vec<&str>) {
    let mut out = Content::default();
    let mut images: Vec<&str> = Vec::new();
    out.line(format_args!("1 J 1 j"));
    for prim in &scene.prims {
        let Shape::Image([low, _, high, _]) = &prim.shape else { continue };
        let at = images.iter().position(|&file| file == prim.image).unwrap_or_else(|| {
            images.push(&prim.image);
            images.len() - 1
        });
        let (w, h) = (pt(high[0] - low[0]), pt(high[1] - low[1]));
        out.line(format_args!("q {w} 0 0 {h} {} {} cm /Im{} Do Q", pt(low[0]), pt(low[1]), at + 1));
    }
    for prim in &scene.prims {
        out.prim(prim);
    }
    out.line(format_args!("BT 3 Tr"));
    for rec in &scene.texts {
        let text = search_text(&rec.text);
        if text.trim().is_empty() {
            continue;
        }
        let size = rec.height * MM_TO_PT / 0.72;
        let (s, c) = rec.rotation.to_radians().sin_cos();
        out.line(format_args!("/F1 {size:.2} Tf {c:.4} {s:.4} {:.4} {c:.4} {} {} Tm ({}) Tj", -s, pt(rec.x), pt(rec.y), escaped(&text)));
    }
    out.line(format_args!("ET"));
    (cp1252(&out.text), images)
}

/// Text for the PDF's hidden search layer: in the page font's character set, drafting symbols spelled out.
fn search_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        out.push_str(match ch {
            '⌀' => "Ø",
            '↧' => " DEEP ",
            '⌴' => "CBORE ",
            '⌵' => "CSK ",
            '⟂' => "PERP",
            '⫽' => "PAR",
            '⌖' => "POS",
            '⏥' => "FLAT",
            '⌒' | '⌓' => "PROFILE",
            '∠' => "ANG",
            'Ⓜ' => "(M)",
            'Ⓛ' => "(L)",
            'Ⓟ' => "(P)",
            'Ⓕ' => "(F)",
            'Ⓣ' => "(T)",
            'Ⓤ' => "(U)",
            'Ⓔ' => "(E)",
            'Ⓘ' => "(I)",
            'Ⓢ' => "(S)",
            'Ⓐ' => "(A)",
            '′' => "'",
            '″' => "\"",
            '≤' => "<=",
            '≥' => ">=",
            _ => {
                if cp1252_byte(ch).is_some() {
                    out.push(ch);
                }
                continue;
            }
        });
    }
    out
}

/// The byte of a character in the page font's character set (Windows-1252), or None when it has none.
fn cp1252_byte(ch: char) -> Option<u8> {
    const HIGH: &str = "€\0‚ƒ„…†‡ˆ‰Š‹Œ\0Ž\0\0‘’“”•–—˜™š›œ\0žŸ";
    match ch {
        '\0'..='\x7f' | '\u{a0}'..='\u{ff}' => u8::try_from(u32::from(ch)).ok(),
        _ => HIGH.chars().zip(0x80..).find_map(|(c, byte)| (c == ch).then_some(byte)),
    }
}

fn cp1252(text: &str) -> Vec<u8> {
    text.chars().filter_map(cp1252_byte).collect()
}

fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)")
}

fn compressed(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::with_capacity(data.len() / 4), Compression::best());
    encoder.write_all(data).and_then(|()| encoder.finish()).expect("writing to memory cannot fail")
}

/// The numbered objects of the file.
#[derive(Default)]
struct Objects(Vec<Vec<u8>>);

impl Objects {
    fn add(&mut self, data: impl Into<Vec<u8>>) -> usize {
        self.0.push(data.into());
        self.0.len()
    }

    /// A compressed stream; `about` is what its dictionary says besides the length.
    fn stream(&mut self, about: &str, length_first: bool, data: &[u8]) -> usize {
        let data = compressed(data);
        let head = if length_first { format!("<< /Length {} {about} >>", data.len()) } else { format!("<< {about} /Length {} >>", data.len()) };
        self.add([head.as_bytes(), b"\nstream\n", &data, b"\nendstream"].concat())
    }
}

/// One page per scene.
pub fn to_pdf(scenes: &[Scene], title: &str) -> Vec<u8> {
    let mut objects = Objects::default();
    let font = objects.add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
    let pages = objects.add(""); // written last, when its pages are known
    let mut page_ids = Vec::new();
    let mut pictures: HashMap<&str, usize> = HashMap::new();
    for scene in scenes {
        let (content, used) = page(scene);
        let mut names = Vec::new();
        for (n, file) in used.into_iter().enumerate() {
            let known = pictures.get(file).copied().or_else(|| {
                let picture = picture::load(file)?;
                let about = format!("/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode", picture.width(), picture.height());
                Some(objects.stream(&about, false, picture.pixels()))
            });
            if let Some(id) = known {
                pictures.insert(file, id);
                names.push(format!("/Im{} {id} 0 R", n + 1));
            }
        }
        let xobjects = if names.is_empty() { String::new() } else { format!(" /XObject << {} >>", names.join(" ")) };
        let content = objects.stream("/Filter /FlateDecode", true, &content);
        page_ids.push(objects.add(format!(
            "<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 {} {}] /Contents {content} 0 R /Resources << /Font << /F1 {font} 0 R >>{xobjects} >> >>",
            pt(scene.width),
            pt(scene.height)
        )));
    }
    let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
    objects.0[pages - 1] = format!("<< /Type /Pages /Count {} /Kids [{}] >>", page_ids.len(), kids.join(" ")).into_bytes();
    let catalog = objects.add(format!("<< /Type /Catalog /Pages {pages} 0 R >>"));
    let info = objects.add(cp1252(&format!("<< /Title ({}) /Producer (Dimension) >>", escaped(&search_text(title)))));

    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.0.len() + 1);
    for (n, object) in objects.0.iter().enumerate() {
        let _ = writeln!(table, "{:010} 00000 n ", out.len());
        out.extend_from_slice(format!("{} 0 obj\n", n + 1).as_bytes());
        out.extend_from_slice(object);
        out.extend_from_slice(b"\nendobj\n");
    }
    let start = out.len();
    out.extend_from_slice(table.as_bytes());
    out.extend_from_slice(format!("trailer << /Size {} /Root {catalog} 0 R /Info {info} 0 R >>\nstartxref\n{start}\n%%EOF\n", objects.0.len() + 1).as_bytes());
    out
}
