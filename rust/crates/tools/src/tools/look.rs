//! Looking: features, items, pictures, the checks, the guides and the standards library.

use std::collections::BTreeSet;

use dimension_document::{Listing, Map, Result, paths};
use dimension_geom::geom2d::Box2;
use dimension_geom::num::round_nd;
use dimension_geom::progress;
use dimension_library::standards::SectionText;
use dimension_library::{Standards, add, guides};
use dimension_review::Summary;
use dimension_sheet::style::Fits;
use dimension_sheet::value::{g, quoted};
use regex::Regex;
use serde_json::{Value, json};

use super::fields;
use crate::schema::{flag, library_document, list, number, one_of, sheet, text as word, texts, view, whole};
use crate::session::Session;
use crate::tool::{Answer, Tool, map, refuse};

#[allow(clippy::too_many_lines)] // a table
pub fn tools() -> Vec<Tool> {
    vec![
        Tool::new(
            "list_features",
            "Look",
            "List the edges, circles and arcs of a view with their ids, so dimensions can be attached to them.",
            "list_features(view='V1')",
            |s, a| {
                let kinds = a.words("kinds");
                let listing = Listing {
                    kinds: kinds.iter().map(String::as_str).collect(),
                    visible_only: !a.yes("include_hidden"),
                    min_length: a.size("min_length"),
                    limit: a.whole("limit").and_then(|n| usize::try_from(n).ok()).unwrap_or(200),
                };
                Ok(s.doc.list_features(a.must("view"), &listing)?.into())
            },
        )
        .takes([
            ("view", view()),
            ("kinds", list(one_of(&["line", "circle", "arc", "curve"], ""), "")),
            ("include_hidden", flag("Also list features drawn as hidden lines. Default false.")),
            ("min_length", number("Skip straight edges shorter than this (model mm).")),
            ("limit", whole("Most features to return. Default 200.")),
        ])
        .needs(&["view"])
        .only_looks(),
        Tool::new(
            "list_items",
            "Look",
            "List the views and every dimension, callout, note and symbol on a sheet, with ids, text and positions.",
            "list_items()",
            |s, a| Ok(s.doc.list_items(a.word("sheet"), a.word("view"))?.into()),
        )
        .takes([("sheet", sheet()), ("view", word("Only items of this view."))])
        .only_looks(),
        Tool::new(
            "render_preview",
            "Look",
            "Return a picture of the sheet, or of a region of it, so the result can be looked at. Use region or around to zoom in.",
            "render_preview(around='V1', dpi=250)",
            |s, a| {
                let sheet = s.doc.drawing.sheet(a.word("sheet"))?;
                let (id, (w, h)) = (sheet.id.clone(), sheet.spec.size_mm()?);
                let region = match a.filled("around") {
                    Some(target) => {
                        let around = drawn_box(s, &id, target)?;
                        let m = a.number("margin").unwrap_or(15.0);
                        Some([around[0] - m, around[1] - m, around[2] + m, around[3] + m])
                    }
                    None => <[f64; 4]>::try_from(a.numbers("region")?).ok(),
                };
                let dpi = a.number("dpi").unwrap_or(if region.is_none() { 100.0 } else { 220.0 });
                let (wide, high) = region.map_or((w, h), |[x0, y0, x1, y1]| ((x1 - x0).abs(), (y1 - y0).abs()));
                let longest = wide.max(high) / 25.4 * dpi;
                let used = if longest > MOST_PIXELS { dpi * MOST_PIXELS / longest } else { dpi };
                let picture = s.doc.preview(Some(&id), used, region, &a.words("highlight").into_iter().collect(), a.yes("markups"))?;
                // What the caller gave as whole numbers comes back as whole numbers.
                let shown = match region {
                    _ if !a.yes("around") && a.has("region") => a.list("region").iter().map(|c| if c.is_f64() { json!(round_nd(c.as_f64().unwrap_or(0.0), 1)) } else { c.clone() }).collect(),
                    Some(region) => json!(region.map(|c| round_nd(c, 1))),
                    None => json!([0, 0, w, h]),
                };
                let mut values = map! {"sheet": id, "sheet_mm": [w, h], "region_mm": shown, "dpi": round_nd(used, 1), "origin": "sheet mm are measured from the lower-left corner; y increases upward"};
                if used < dpi - 0.5 {
                    values.insert("note".into(), format!("dpi was lowered from {} to keep the picture under 2400 px. Use a smaller region for more detail.", g(dpi)).into());
                }
                Ok(Answer { values, picture: Some(picture) })
            },
        )
        .takes([
            ("sheet", sheet()),
            ("dpi", number("Resolution. Default 100 for a whole sheet; use 250 to 400 with a region to read small text.")),
            ("region", json!({"type": "array", "items": {"type": "number"}, "minItems": 4, "maxItems": 4, "description": "[x0, y0, x1, y1] in sheet mm from the lower-left corner."})),
            ("around", word("A view id or item id to zoom on.")),
            ("margin", number("Extra mm around 'around'. Default 15.")),
            ("highlight", texts("Item ids to draw in red.")),
            ("markups", flag("Also draw the person's review marks with their numbers (red: open, amber: question asked, green: done), to see where each one is. Default false.")),
        ])
        .only_looks(),
        Tool::new(
            "check_drawing",
            "Look",
            "Check the drawing against the drafting rules, whether the part is fully dimensioned among them, and list every violation with the item id and a suggested fix. Repeat until clean.",
            "check_drawing()",
            |s, a| {
                let mut found = dimension_review::check_finished(&mut s.doc, a.word("sheet"))?;
                let wanted = a.words("items");
                if !wanted.is_empty() {
                    let named = |id: &Option<String>| id.as_ref().is_some_and(|id| wanted.contains(id));
                    found.retain(|f| named(&f.item) || named(&f.other_item));
                }
                let codes: BTreeSet<_> = found.iter().map(|f| f.code).collect();
                let mut out = fields(&Summary::of(found));
                // The drafting rule behind each kind of finding, once per kind: get_rule(id=...) has the links.
                let mut why = Map::new();
                let rules = s.rules()?;
                for code in codes {
                    let Some(rule) = rules.for_check(code) else { continue };
                    let mut row = map! {"rule": rule.id, "says": format!("{}. {}", rule.title, rule.rule)};
                    let from: Vec<_> = rule.sources.iter().take(2).map(|x| format!("{} page {}", x.document, x.page)).collect();
                    if !from.is_empty() {
                        row.insert("from".into(), from.join("; ").into());
                    }
                    why.insert(code.into(), row.into());
                }
                if !why.is_empty() {
                    out.insert("why".into(), why.into());
                }
                out.insert("rules".into(), "Errors must be fixed. Warnings are advice. Look at render_preview as well: the checker cannot judge whether the drawing reads well.".into());
                Ok(out.into())
            },
        )
        .takes([
            ("sheet", sheet()),
            ("items", texts("Only report findings that involve these item ids (for a quick look after moving one thing).")),
        ])
        .only_looks(),
        Tool::new(
            "check_coverage",
            "Look",
            "Check that the part is fully dimensioned: every hole, diameter, radius, chamfer, slot and overall size has a size and a position somewhere on the sheets. Lists what is missing with the tool call that adds it.",
            "check_coverage()",
            |s, _| Ok(fields(&dimension_review::coverage(&mut s.doc)?).into()),
        )
        .only_looks(),
        Tool::new(
            "get_guide",
            "Look",
            "Read the built-in guides: 'dimensioning' (what to dimension and how), 'standards' (ASME Y14.5 / ISO quick reference), 'review' (showing the drawing to the person and acting on their marks), 'fusion'. With no arguments, lists them and their sections.",
            "get_guide(topic='dimensioning', section='Shaft or turned part')",
            |s, a| {
                let data = s.doc.kit().data.path();
                let Some(topic) = a.filled("topic") else {
                    return Ok(map! {"guides": guides::overview(data)?, "next": "Call get_guide(topic=..., section=...) for the text."}.into());
                };
                Ok(match a.filled("section") {
                    Some(section) => map! {"topic": topic, "section": section, "text": guides::find_section(data, topic, section)?},
                    None => map! {"topic": topic, "text": guides::guide_text(data, topic)?},
                }
                .into())
            },
        )
        .takes([
            ("topic", one_of(&["dimensioning", "standards", "fusion", "review"], "")),
            ("section", word("A section heading or a word to look for, for example 'Shaft', 'Choosing datums', 'Fits', 'Geometric tolerances', 'position'. Leave out for the whole guide.")),
        ])
        .only_looks(),
        Tool::new(
            "list_standards",
            "Look",
            "List the documents in the library (Dimension's own manual, the free documents that come with it, and the standards or company rules the person added), or one document's numbered sections with their pages. Says where the person can add their own.",
            "list_standards()",
            |s, a| {
                if let Some(document) = a.filled("document") {
                    return Ok(fields(&s.standards.contents(document)?).into());
                }
                let documents = s.standards.documents()?;
                let next = if documents.is_empty() {
                    "The library is empty. The built-in guides (get_guide) still apply."
                } else {
                    "search_standards(query=...) to find a rule; read_standard(document=..., section=...) to read one; show_figure(document=..., figure=...) or show_standard_page(document=..., page=...) to see its figures."
                };
                let mut out = map! {"documents": documents, "next": next};
                if let Some(folder) = s.standards.added_folder() {
                    out.insert("add_your_own".into(), json!({
                        "folder": folder, "how": format!("add_standard(file=...), or the person clicks 'Add your standards' in the Dimension window. {}", add::ADVICE),
                        "tell_the_person": if s.standards.has_added() { None } else { Some(NONE_ADDED) },
                    }));
                }
                let waiting = s.standards.waiting();
                if !waiting.is_empty() {
                    out.insert("not_readable_yet".into(), json!(waiting));
                }
                Ok(out.into())
            },
        )
        .takes([("document", word("A document id, to get its table of contents. Leave out to list the documents."))])
        .only_looks(),
        Tool::new(
            "add_standard",
            "Look",
            "Add a standard, company rule or manual of the person's own to the library, so that search_standards and read_standard use it from now on. Takes a Markdown (.md) file, which is best, with its pictures beside it, or a PDF. It is copied into the person's own folder on this computer; the original stays as it is. Only when the person asks for it or agrees.",
            "add_standard(file='D:/standards/company-rules.md', title='Company drafting rules', family='Company')",
            |s, a| {
                let file = paths::resolved(&paths::from_home(a.must("file")));
                let about = add::About { title: a.filled("title").map(Into::into), family: a.filled("family").map(Into::into), replace: a.yes("replace") };
                let added = add::add(&s.standards, &file, &about, &mut |done, all| progress::report(&format!("page {done} of {all}")))?;
                let next = format!("read_standard(document='{0}') lists its sections; search_standards finds passages in it. Compare a few numbers and tables with the original before relying on them.", added.id);
                let mut out = fields(&added);
                out.insert("next".into(), next.into());
                Ok(out.into())
            },
        )
        .takes([
            ("file", word("The .md or .pdf file, for example 'D:/standards/company-rules.md'.")),
            ("title", word("Its title with the edition, for example 'ASME Y14.5-2018 Dimensioning and Tolerancing'. Left out, the title in the file or its name.")),
            ("family", word("Who issued it: ASME, ISO, Company ... or Textbook for a book, which ranks behind the standards.")),
            ("replace", flag("Put it in place of a document of the same name that was added before. Default false.")),
        ])
        .needs(&["file"]),
        Tool::new(
            "search_standards",
            "Look",
            "Search the library (Dimension's manual, the free documents and what the person added) for a rule or a term, and get the best passages with their document, section and page. A standard the person added counts before the manual.",
            "search_standards(query='arc length symbol')",
            |s, a| Ok(fields(&s.standards.search(a.must("query"), a.word("document"), a.whole("limit").unwrap_or(6))?).into()),
        )
        .takes([
            ("query", word("Words to look for, for example 'radius centre not located', 'datum target area', 'equally spaced features'.")),
            ("document", word("Search one document only. Leave out to search all.")),
            ("limit", whole("How many passages to return. Default 6.")),
        ])
        .needs(&["query"])
        .only_looks(),
        Tool::new(
            "read_standard",
            "Look",
            "Read a section or a page of a document in the library as text.",
            "read_standard(document='iso-129-1', section='7.3')",
            |s, a| {
                let document = a.must("document");
                Ok(match (a.whole("page"), a.filled("section")) {
                    (Some(page), _) => fields(&s.standards.read_page(document, page)?),
                    (None, Some(section)) => fields(&section_of(&s.standards, document, section)?),
                    (None, None) => fields(&s.standards.contents(document)?),
                }
                .into())
            },
        )
        .takes([
            ("document", library_document()),
            ("section", word("A section number ('7.3') or words of its title ('Radii'). It comes with its sub-sections.")),
            ("page", whole("Or a page number.")),
        ])
        .needs(&["document"])
        .only_looks(),
        Tool::new(
            "show_standard_page",
            "Look",
            "Show a page of a document in the library as a picture, to see its figures and symbols exactly as printed. The manual has no page pictures: use show_figure.",
            "show_standard_page(document='iso-129-1', page=35)",
            |s, a| {
                let (document, page) = (a.must("document"), a.whole("page").unwrap_or(0));
                let picture = s.standards.page_image(document, page)?;
                Ok(Answer { values: map! {"document": document, "page": page}, picture: Some(picture) })
            },
        )
        .takes([("document", library_document()), ("page", whole(""))])
        .needs(&["document", "page"])
        .only_looks(),
        Tool::new(
            "tolerance_stack",
            "Look",
            "Add up a chain of dimensions with their tolerances: the mean, the worst-case range and the statistical (root sum square) range.",
            "tolerance_stack(dimensions=['d1', 'd2', '-d3'], general=0.2)",
            |s, a| {
                let mut stack = s.doc.tolerance_stack(&a.words("dimensions"), a.number("general"))?;
                let is_fit = |id: &Value| s.doc.drawing.sheets.iter().flat_map(|sheet| &sheet.items).any(|i| i.get("id") == Some(id) && i.get("tolerance").is_some_and(|t| t["type"] == "fit"));
                for row in stack.get_mut("dimensions").and_then(Value::as_array_mut).into_iter().flatten() {
                    // The zero of a fit such as H7 has no sign.
                    if row["lower_mm"].as_f64() == Some(0.0) && is_fit(&row["id"]) {
                        row["lower_mm"] = json!(0.0);
                    }
                }
                Ok(stack.into())
            },
        )
        .takes([
            ("dimensions", texts("Dimension ids along the chain, for example ['d1', 'd2', '-d3']; a minus sign for one that runs back the other way.")),
            ("general", number("The general tolerance, plus and minus in drawing units, for dimensions with none of their own.")),
        ])
        .needs(&["dimensions"])
        .only_looks(),
        Tool::new(
            "lookup_fit",
            "Look",
            "Look up the deviations and limits of an ISO 286 fit class for a size, for example H7 on 25 mm, or a hole and shaft pair with the clearance or interference between them.",
            "lookup_fit(size_mm=25, fit='H7/g6')",
            |s, a| Ok(fit(&s.doc.kit().resources.fits, a.size("size_mm"), a.must("fit"))?.into()),
        )
        .takes([
            ("size_mm", number("Nominal size in millimetres, up to 3150 for ISO classes; ANSI inch classes run to 19.69 in (500 mm).")),
            ("fit", word("An ISO class such as 'H7' or 'k6', an ISO pair such as 'H7/g6', or an ANSI B4.1 inch class such as 'RC4', 'LC2', 'LT3', 'LN2' or 'FN1'.")),
        ])
        .needs(&["size_mm", "fit"])
        .only_looks(),
    ]
}

/// What the AI is asked to pass on while the library holds only what came with the program.
pub const NONE_ADDED: &str = "The library holds only Dimension's own manual and free documents. Tell the person once, not every time: if they have standards or company rules of their own (ASME, ISO, a drafting manual), they can add them and you will follow those first; a Markdown file works best, a PDF works too.";

/// The longest side of a preview; more tells the one who looks at it nothing.
const MOST_PIXELS: f64 = 2400.0;

/// The box of a view with everything drawn at it, or of one item.
fn drawn_box(s: &mut Session, sheet: &str, target: &str) -> Result<Box2> {
    let layout = s.doc.layout(Some(sheet))?;
    let found = match layout.views.get(target) {
        Some(view) => {
            let around = layout.placed.iter().filter(|p| p.view.as_deref() == Some(target)).filter_map(|p| p.bounds());
            Some(around.fold(view.bbox(), |a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]))
        }
        None => layout.placed.iter().find(|p| p.id == target).and_then(|p| p.bounds()),
    };
    match found {
        Some(found) => Ok(found),
        None => refuse!("Nothing named {} is drawn on sheet {sheet}.", quoted(target)),
    }
}

/// A section by its number or words of its title, or a line copied from list_standards, "4.5 Dimensioning features
/// (page 33)", or an annex by its name.
fn section_of(standards: &Standards, document: &str, given: &str) -> Result<SectionText> {
    let given = given.trim();
    let page = Regex::new(r"\s*\(page \d+\)\s*$").expect("fixed pattern");
    let wanted = page.replace(given, "");
    let missing = match standards.read_section(document, &wanted) {
        Ok(found) => return Ok(found),
        Err(missing) => missing,
    };
    let known = standards.document(document)?;
    let rows = &known.index.sections;
    let low = wanted.to_lowercase();
    let number = |n: &str| n.to_lowercase();
    let row = (rows.iter().find(|r| format!("{} {}", r.number, r.title).to_lowercase() == low))
        .or_else(|| rows.iter().find(|r| low.starts_with(&format!("{} ", number(&r.number))) && r.number.chars().count() > 3))
        .or_else(|| rows.iter().find(|r| !r.number.is_empty() && low.contains(&number(&r.number)) && !r.number.starts_with(|c: char| c.is_ascii_digit())));
    match row {
        Some(row) => Ok(standards.read_section(document, if row.number.is_empty() { &row.title } else { &row.number })?),
        None => Err(missing.into()),
    }
}

/// The limits of an inch class, or of one or more ISO classes with the fit between a hole and a shaft.
fn fit(fits: &Fits, size: f64, given: &str) -> Result<Map> {
    let mm = |x: f64| round_nd(x, 4);
    if is_inch_class(given) {
        let found = fits.inch_fit(size, given)?;
        let inch = |thousandths: f64| round_nd(thousandths / 1000.0, 5);
        let kind = match &found.class[..2] {
            "RC" => "running or sliding clearance",
            "LC" => "locational clearance",
            "LT" => "locational transition",
            "LN" => "locational interference",
            _ => "force or shrink",
        };
        let part = |th: [f64; 2], limits: [f64; 2]| json!({"upper_in": inch(th[0]), "lower_in": inch(th[1]), "upper_mm": mm(limits[0]), "lower_mm": mm(limits[1])});
        return Ok(map! {
            "size_mm": size, "size_in": mm(size / 25.4), "class": found.class, "kind": kind, "size_range_in": found.range_in,
            "hole": part(found.hole_thousandths, found.hole),
            "shaft": part(found.shaft_thousandths, found.shaft),
            "fit": {"loosest_in": inch(found.loosest), "tightest_in": inch(found.tightest), "note": "Positive is clearance, negative is interference."},
            "source": format!("ANSI B4.1-1967 (R1987), Tables 3 to 9. To put it on a dimension: tolerance={{type: 'fit', fit: '{} hole'}} or '... shaft'.", found.class),
        });
    }
    let mut rows = Map::new();
    let (mut holes, mut shafts) = (vec![], vec![]);
    for part in given.split('/').map(str::trim).filter(|p| !p.is_empty()) {
        let (upper, lower) = fits.deviations(size, part)?;
        // Whole numbers in Python: the zero of a hole such as H7 has no sign.
        let (upper, lower) = (upper + 0.0, lower + 0.0);
        let letters = part.trim_end_matches(|c: char| c.is_ascii_digit());
        let hole = letters.chars().any(char::is_uppercase) && !letters.chars().any(char::is_lowercase);
        let limits = [mm(size + upper), mm(size + lower)];
        rows.insert(
            part.into(),
            json!({"kind": if hole { "hole" } else { "shaft" }, "upper_deviation_mm": mm(upper), "lower_deviation_mm": mm(lower), "max_size_mm": limits[0], "min_size_mm": limits[1]}),
        );
        if hole { &mut holes } else { &mut shafts }.push(limits);
    }
    let mut out = map! {"size_mm": size, "classes": rows, "source": "ISO 286-1:2010 Tables 1 to 5."};
    if let ([hole], [shaft]) = (&holes[..], &shafts[..]) {
        let (loosest, tightest) = (mm(hole[0] - shaft[1]), mm(hole[1] - shaft[0]));
        let kind = if tightest >= 0.0 { "clearance" } else if loosest <= 0.0 { "interference" } else { "transition" };
        out.insert("fit".into(), json!({"loosest_mm": loosest, "tightest_mm": tightest, "kind": kind, "note": "Positive is clearance, negative is interference."}));
    }
    Ok(out)
}

/// An ANSI B4.1 class, such as RC4; the part it is for may be named with it.
fn is_inch_class(fit: &str) -> bool {
    Regex::new(r"(?i)^(RC|LC|LT|LN|FN)\s*(\d+)\s*[-/ ]?\s*(hole|shaft|h|s)?$").expect("fixed pattern").is_match(fit.trim())
}
