use super::*;
use crate::scene::{Frag, LinearDimension, TextRec};

fn style(text_mode: &str) -> DimensionStyle {
    DimensionStyle { text_h: 3.0, arrow_len: 3.0, ext_gap: 1.5, ext_over: 2.5, text_gap: 1.0, text_mode: text_mode.into(), thin: 0.3, thick: 0.6 }
}

/// A 120 mm dimension drawn at half scale.
fn dimension(text: &str) -> LinearDimension {
    LinearDimension {
        id: "D1".into(),
        p1: [100.0, 100.0],
        p2: [160.0, 105.0],
        line: [100.0, 130.0],
        angle: 0.0,
        value: Some(120.0),
        center: [130.0, 130.0],
        frags: vec![Frag::Text { text: text.into() }],
        boxed: false,
        arrows: 2,
        thick: false,
        text_inside: Some(true),
        text_shift: false,
    }
}

fn prim(shape: Shape, layer: Layer, item: &str) -> Prim {
    Prim { layer, item: Some(item.into()), ..Prim::new(shape) }
}

fn letters(item: &str) -> Prim {
    Prim { lettering: true, ..prim(Shape::Glyph(vec![vec![[0.0, 0.0], [2.0, 0.0], [2.0, 3.0]]]), Layer::Dim, item) }
}

fn text(text: &str, item: &str) -> TextRec {
    TextRec { text: text.into(), x: 40.0, y: 60.0, height: 3.0, rotation: 0.0, layer: Layer::Dim, item: Some(item.into()) }
}

fn sheet(dimensions: Vec<LinearDimension>) -> Scene {
    let prims = vec![
        prim(Shape::Line(vec![[100.0, 130.0], [160.0, 130.0]]), Layer::Dim, "D1"),
        letters("D1"),
        Prim { linetype: Linetype::Hidden, ..prim(Shape::Line(vec![[10.0, 10.0], [50.0, 10.0]]), Layer::Hidden, "V1") },
        Prim { linetype: Linetype::Hidden, ..prim(Shape::Line(vec![[10.0, 12.0], [50.0, 12.0]]), Layer::Dim, "N1") },
        prim(Shape::Line(vec![[10.0, 10.0], [50.0, 10.0], [50.0, 40.0], [10.0, 40.0], [10.0, 10.0]]), Layer::Border, "V1"),
    ];
    Scene { width: 297.0, height: 210.0, prims, texts: vec![text("120", "D1")], dimensions, sheet_id: "S1".into() }
}

/// The entities of the model space, each as its list of tags.
fn entities(dxf: &str) -> Vec<Vec<(i32, String)>> {
    let lines: Vec<&str> = dxf.lines().collect();
    let tags: Vec<(i32, String)> = lines.as_chunks::<2>().0.iter().map(|[code, value]| (code.trim().parse().unwrap(), (*value).to_owned())).collect();
    let start = tags.iter().position(|t| *t == (2, "ENTITIES".into())).unwrap() + 1;
    let length = tags[start..].iter().position(|t| *t == (0, "ENDSEC".into())).unwrap();
    tags[start..start + length].chunk_by(|_, next| next.0 != 0).map(<[_]>::to_vec).collect()
}

fn of_kind<'a>(entities: &'a [Vec<(i32, String)>], kind: &str) -> Vec<&'a Vec<(i32, String)>> {
    entities.iter().filter(|e| e[0].1 == kind).collect()
}

fn value(entity: &[(i32, String)], code: i32) -> Option<&str> {
    entity.iter().find(|t| t.0 == code).map(|t| t.1.as_str())
}

#[test]
fn a_linear_dimension_is_an_entity_that_measures_the_true_size() {
    let out = to_dxf(&sheet(vec![dimension("120")]), &style("inline"));
    let found = entities(&out);
    let dims = of_kind(&found, "DIMENSION");
    assert_eq!(dims.len(), 1);
    assert_eq!((value(dims[0], 1), value(dims[0], 2), value(dims[0], 8)), (Some("120"), Some("*D1"), Some("DIM")));
    assert_eq!(value(dims[0], 1040), Some("2.0"), "sheet millimetres are scaled to the part's");
    assert!(of_kind(&found, "HATCH").is_empty() && of_kind(&found, "TEXT").is_empty(), "its lines and lettering are not written a second time");
}

#[test]
fn what_an_entity_cannot_show_is_written_as_drawn() {
    let boxed = LinearDimension { boxed: true, ..dimension("120") };
    let one_arrow = LinearDimension { arrows: 1, ..dimension("120") };
    let not_to_scale = LinearDimension { thick: true, ..dimension("120") };
    let symbol = dimension("⌴ 12");
    for dim in [boxed, one_arrow, not_to_scale, symbol] {
        let found = entities(&to_dxf(&sheet(vec![dim]), &style("inline")));
        assert!(of_kind(&found, "DIMENSION").is_empty());
        assert_eq!((of_kind(&found, "TEXT").len(), of_kind(&found, "LINE").len()), (1, 3));
    }
    let moved = LinearDimension { text_shift: true, ..dimension("120") };
    assert!(!dimension::shows_as_drawn(&moved, &style("above")) && dimension::shows_as_drawn(&moved, &style("inline")));
}

#[test]
fn stacked_limits_and_symbols_use_the_codes_of_dxf() {
    let mut dim = dimension("⌀25 ±0.1");
    dim.frags.push(Frag::Stacked { upper: "+0.02".into(), lower: "0".into(), scale: 0.6 });
    let found = entities(&to_dxf(&sheet(vec![dim]), &style("above")));
    assert_eq!(value(of_kind(&found, "DIMENSION")[0], 1), Some("%%c25 %%p0.1\\H0.60x;\\S+0.02^0;\\H1.6667x;"));
}

#[test]
fn text_with_drafting_symbols_becomes_outlines_and_plain_text_stays_text() {
    let mut scene = sheet(vec![]);
    scene.prims.extend([letters("N2"), letters("N3")]);
    scene.texts = vec![text("PLAIN NOTE 12 ⌀", "N2"), text("⌴ 9 ↧ 4", "N3")];
    let found = entities(&to_dxf(&scene, &style("inline")));
    let texts = of_kind(&found, "TEXT");
    assert_eq!(texts.len(), 1);
    assert_eq!(value(texts[0], 1), Some("PLAIN NOTE 12 %%c"));
    assert_eq!(of_kind(&found, "HATCH").len(), 1, "symbol lettering is written as filled outlines");
}

#[test]
fn layers_carry_weights_and_linetypes() {
    let out = to_dxf(&sheet(vec![]), &style("inline")).replace("\r\n", "\n");
    let layer = |name: &str, color: i32, linetype: &str, weight: i32| format!("  2\n{name}\n 70\n0\n 62\n{color}\n  6\n{linetype}\n370\n{weight}\n");
    for expected in [layer("VISIBLE", 7, "CONTINUOUS", 60), layer("HIDDEN", 8, "HIDDEN", 30), layer("CENTER", 1, "CENTER", 30), layer("CUT", 1, "PHANTOM", 60)] {
        assert!(out.contains(&expected), "{expected}");
    }
    assert!(!out.contains("MARKUP"), "no layer for review marks unless there are any");
    assert!(!out.contains("{{"), "every marked place of the template is filled");
    let found = entities(&out);
    let lines = of_kind(&found, "LINE");
    assert_eq!(value(lines[1], 6), None, "a hidden line on the hidden layer looks as the layer does");
    assert_eq!(value(lines[2], 6), Some("HIDDEN"));
    let border = of_kind(&found, "LWPOLYLINE")[0];
    assert_eq!((value(border, 90), value(border, 70)), (Some("4"), Some("1")), "a closed outline repeats no point");
}

#[test]
fn review_marks_are_rings_on_their_own_layer() {
    let mut scene = sheet(vec![]);
    let mark = Prim { color: Some([208, 32, 32]), ..prim(Shape::Fill(vec![[5.0, 5.0], [9.0, 5.0], [9.0, 9.0], [5.0, 9.0]]), Layer::Markup, "") };
    scene.prims.push(mark);
    let found = entities(&to_dxf(&scene, &style("inline")));
    let ring = of_kind(&found, "LWPOLYLINE").into_iter().find(|e| value(e, 8) == Some("MARKUP")).unwrap();
    assert_eq!(value(ring, 70), Some("1"));
}

#[test]
fn line_weights_are_the_nearest_that_dxf_knows() {
    assert_eq!([0.3, 0.6, 0.7, 0.35, 0.24, 9.0, 0.19].map(weight), [30, 60, 70, 35, 25, 211, 18]);
}

#[test]
fn every_handle_is_used_once() {
    let out = to_dxf(&sheet(vec![dimension("120"), dimension("60")]), &style("above"));
    let lines: Vec<&str> = out.lines().collect();
    let mut seen = HashSet::new();
    let mut in_header = true;
    for [code, value] in lines.as_chunks::<2>().0 {
        in_header &= *value != "TABLES";
        if !in_header && matches!(code.trim(), "5" | "105") {
            assert!(seen.insert(*value), "handle {value} is used twice");
        }
    }
    assert!(seen.len() > 150);
}
