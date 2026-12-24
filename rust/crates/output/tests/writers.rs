//! A small sheet through every writer.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use dimension_output::{DimensionStyle, Error, Format, Layer, Linetype, Prim, Scene, Shape, TextRec, export, pdf, png, svg};

const LOGO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../data/icon.png");

fn style() -> DimensionStyle {
    DimensionStyle { text_h: 3.0, arrow_len: 3.0, ext_gap: 1.5, ext_over: 2.5, text_gap: 1.0, text_mode: "inline".into(), thin: 0.3, thick: 0.6 }
}

fn text(text: &str) -> TextRec {
    TextRec { text: text.into(), x: 20.0, y: 20.0, height: 3.0, rotation: 0.0, layer: Layer::Title, item: None }
}

fn sheet() -> Scene {
    let on = |layer, shape| Prim { layer, ..Prim::new(shape) };
    let prims = vec![
        Prim { width: 0.6, item: Some("V1".into()), ..on(Layer::Visible, Shape::Line(vec![[20.0, 20.0], [90.0, 20.0], [90.0, 60.0], [20.0, 60.0], [20.0, 20.0]])) },
        Prim { linetype: Linetype::Hidden, ..on(Layer::Hidden, Shape::Line(vec![[20.0, 40.0], [90.0, 40.0]])) },
        Prim { linetype: Linetype::Center, ..on(Layer::Center, Shape::Line(vec![[55.0, 15.0], [55.0, 65.0]])) },
        on(Layer::Dim, Shape::Fill(vec![[20.0, 70.0], [23.0, 70.5], [23.0, 69.5]])),
        on(Layer::Visible, Shape::Glyph(vec![vec![[30.0, 75.0], [34.0, 75.0], [34.0, 79.0], [30.0, 79.0]], vec![[31.0, 76.0], [31.0, 78.0], [33.0, 78.0], [33.0, 76.0]]])),
    ];
    Scene { width: 100.0, height: 80.0, prims, texts: vec![text("PLATE ⌀6.6 ↧ 4 (REF)")], ..Scene::default() }
}

/// The operators of the first page.
fn page(pdf: &[u8]) -> String {
    let find = |what: &[u8]| pdf.windows(what.len()).position(|w| w == what).unwrap();
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(&pdf[find(b"stream\n") + 7..find(b"endstream")]).read_to_end(&mut out).unwrap();
    out.into_iter().map(char::from).collect() // near enough to Windows-1252 for these tests
}

fn has(data: &[u8], what: &str) -> bool {
    data.windows(what.len()).any(|w| w == what.as_bytes())
}

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("dimension-output-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    path
}

#[test]
fn a_pdf_has_true_size_pages_line_widths_dashes_and_text_to_search() {
    let out = pdf::to_pdf(&[sheet(), sheet()], "Set (1)");
    assert!(out.starts_with(b"%PDF-1.4") && out.ends_with(b"%%EOF\n"));
    assert!(has(&out, "/Count 2") && has(&out, "/MediaBox [0 0 283.46 226.77]") && has(&out, "/Title (Set \\(1\\))"));
    let page = page(&out);
    assert!(page.contains("0.000 G 1.701 w\n56.69 56.69 m\n255.12 56.69 l"), "0.6 mm is 1.701 pt");
    assert!(page.contains("[8.50 4.25] 0 d") && page.contains("[25.51 4.25 4.25 4.25] 0 d"));
    assert!(page.contains("(PLATE \u{d8}6.6  DEEP  4 \\(REF\\)) Tj"), "drafting symbols are spelled out for the search");
}

#[test]
fn an_svg_groups_the_shapes_by_layer() {
    let out = svg::to_svg(&sheet());
    assert!(out.contains(r#"width="100mm" height="80mm" viewBox="0 0 100 80""#));
    assert!(out.contains(r#"<g id="VISIBLE">"#) && out.contains(r#"<g class="VISIBLE">"#), "an id is used only once");
    assert!(out.contains(r#"points="20,40 90,40""#) && out.contains(r#"stroke-dasharray="3 1.5""#));
    assert!(out.contains(r#"d="M30 5 L34 5 L34 1 L30 1 Z M31 4 L31 2 L33 2 L33 4 Z""#), "y runs downwards");
}

#[test]
fn a_logo_is_part_of_the_pdf_and_the_svg() {
    let mut scene = sheet();
    let logo = Prim { layer: Layer::Title, image: LOGO.into(), ..Prim::new(Shape::Image([[5.0, 5.0], [15.0, 5.0], [15.0, 15.0], [5.0, 15.0]])) };
    scene.prims.push(logo);
    assert!(has(&pdf::to_pdf(&[scene.clone()], ""), "/Subtype /Image"));
    assert!(svg::to_svg(&scene).contains("data:image/png;base64,"));
    assert_ne!(png::to_image(&scene, 50.0, None, &HashSet::new()).unwrap().pixels, png::to_image(&sheet(), 50.0, None, &HashSet::new()).unwrap().pixels);
}

#[test]
fn a_picture_has_the_size_and_the_resolution_asked_for() {
    let out = png::to_png(&sheet(), 200.0, None).unwrap();
    assert!(out.starts_with(b"\x89PNG"));
    let size = |at: usize| u32::from_be_bytes(out[at..at + 4].try_into().unwrap());
    assert_eq!((size(16), size(20)), (787, 630));
    let at = out.windows(4).position(|w| w == b"pHYs").unwrap() + 4;
    assert_eq!(size(at), 7870, "787 pixels on 100 mm");
    // A picture past the limit is made smaller instead.
    let large = png::to_image(&Scene { width: 841.0, height: 594.0, ..Scene::default() }, 600.0, None, &HashSet::new()).unwrap();
    let pixels = u64::from(large.width) * u64::from(large.height);
    assert!((59_900_000..60_100_000).contains(&pixels));
}

#[test]
fn a_region_shows_that_part_and_highlights_items_in_red() {
    let lit = HashSet::from(["V1".to_owned()]);
    let image = png::to_image(&sheet(), 254.0, Some([25.0, 25.0, 15.0, 15.0]), &lit).unwrap();
    assert_eq!((image.width, image.height), (100, 100));
    let at = |x: usize, y: usize| <[u8; 3]>::try_from(&image.pixels[(y * 100 + x) * 3..][..3]).unwrap();
    assert_eq!(at(50, 50), [200, 30, 30], "the corner of the part");
    assert_eq!((at(20, 80), at(80, 20)), ([255; 3], [255; 3]));
    assert!(matches!(png::to_image(&sheet(), 100.0, Some([200.0, 0.0, 300.0, 50.0]), &lit), Err(Error::EmptyRegion)));
}

#[test]
fn a_shaded_flat_face_has_one_even_tone() {
    // Triangles that share edges, in one tone, over something darker.
    let fan = |n: usize| {
        let p = |n: usize| [50.0 + 30.0 * (n as f64 * 0.37).cos(), 40.0 + 30.0 * (n as f64 * 0.37).sin()];
        Prim { layer: Layer::Shade, gray: 180, ..Prim::new(Shape::Fill(vec![[50.3, 40.2], p(n), p(n + 1)])) }
    };
    let under = Prim { layer: Layer::Shade, gray: 60, ..Prim::new(Shape::Fill(vec![[25.0, 15.0], [75.0, 15.0], [50.0, 65.0]])) };
    let scene = Scene { width: 100.0, height: 80.0, prims: std::iter::once(under).chain((0..17).map(fan)).collect(), ..Scene::default() };
    let image = png::to_image(&scene, 400.0, Some([40.0, 30.0, 60.0, 50.0]), &HashSet::new()).unwrap();
    assert!(image.pixels.iter().all(|&tone| tone == 180));
}

#[test]
fn each_sheet_gets_its_own_file_except_in_a_pdf() {
    let folder = folder("names");
    let scenes = [sheet(), sheet()];
    let write = |scenes: &[Scene], name: &str, format| -> Vec<String> {
        let files = export(scenes, &folder.join(name), format, 50.0, "", &style()).unwrap();
        assert!(files.iter().all(|f| f.is_file()));
        files.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect()
    };
    assert_eq!(write(&scenes, "part.pdf", Format::Pdf), ["part.pdf"]);
    assert_eq!(write(&scenes, "part.dxf", Format::Dxf), ["part-sheet1.dxf", "part-sheet2.dxf"]);
    assert_eq!(write(&scenes[..1], "part.pdf", Format::Svg), ["part.svg"]);
    assert_eq!(write(&scenes[..1], "part.PNG", Format::Png), ["part.PNG"]);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn the_ending_picks_the_format() {
    assert_eq!(Format::pick(None, Path::new("a/b.DXF")).unwrap(), Format::Dxf);
    assert_eq!(Format::pick(Some("svg"), Path::new("a/b.dxf")).unwrap(), Format::Svg);
    assert_eq!(Format::pick(None, Path::new("a/b.jpg")).unwrap_err().to_string(), "Export format must be pdf, png, svg or dxf.");
}
