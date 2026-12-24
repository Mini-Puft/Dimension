//! The library against the program's own data folder and made-up ones.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use dimension_library::handoff::{self, Round};
use dimension_library::rulebook::build;
use dimension_library::{RuleBook, Standards, guides};
use serde_json::{Value, json};

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../data")
}

/// The library, unless this checkout has none.
fn standards() -> Option<&'static Standards> {
    static OPEN: OnceLock<Standards> = OnceLock::new();
    let standards = OPEN.get_or_init(|| Standards::new(&data()));
    (!standards.documents().unwrap().is_empty()).then_some(standards)
}

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("dimension-library-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn message<T>(result: dimension_library::Result<T>) -> String {
    result.err().expect("it is refused").to_string()
}

#[test]
fn the_standards_are_searched_and_read() {
    let Some(standards) = standards() else { return };
    let documents = standards.documents().unwrap();
    let id = documents.iter().find(|d| d.id == "nasa-ksc-gp-435").unwrap_or(&documents[0]).id.as_str();
    let contents = standards.contents(id).unwrap();
    assert!(contents.pages > 5 && contents.sections.len() > 5);
    let found = standards.search("drawing revision", Some(id), 6).unwrap().results;
    assert!(!found.is_empty() && found.iter().all(|h| h.document == id && (1..=contents.pages).contains(&h.page)));
    let page = standards.read_page(id, i64::try_from(found[0].page).unwrap()).unwrap();
    assert!(page.text.to_lowercase().contains("revision"));
    let number = contents.sections[3].split(' ').next().unwrap();
    assert!(!standards.read_section(id, number).unwrap().text.is_empty());
    assert!(standards.page_image(id, 10).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(message(standards.page_image(id, 9999)), format!("{id} has pages 1 to {}.", contents.pages));
    assert!(message(standards.read_page("no-such-standard", 1)).starts_with("There is no standard 'no-such-standard' in the library. Documents: "));
    assert!(message(standards.search("the of", None, 6)).starts_with("Give one or more words"));
}

/// A made-up library: two standards and a textbook.
fn made_up(name: &str) -> (PathBuf, Standards) {
    let data = folder(name);
    let add = |id: &str, family: &str, text: &str| {
        let folder = data.join("library").join(id);
        std::fs::create_dir_all(folder.join("fig")).unwrap();
        let index = json!({
            "id": id, "title": id.to_uppercase(), "family": family, "pages": 3, "text": "exact",
            "sections": [{"number": "1", "title": "Widgets", "page": 1}, {"number": "1.1", "title": "Round widgets", "page": 1}, {"number": "2", "title": "Gadgets", "page": 2}],
            "figures": [{"number": "1-1", "title": "A round widget", "page": 1, "crop": "fig/1-1.png", "box": [1, 2, 3, 4]}, {"number": "2-1", "title": "A gadget", "page": 2, "crop": null, "box": null}],
        });
        std::fs::write(folder.join("index.json"), index.to_string()).unwrap();
        std::fs::write(folder.join("doc.md"), text).unwrap();
        for file in ["p001.png", "p002.png", "fig/1-1.png"] {
            std::fs::write(folder.join(file), file).unwrap();
        }
    };
    let pages = "## Page 1\r\n\r\n1 Widgets\r\nEvery widget is blue.\r\n1.1 Round widgets\r\nA round widget has a rim.\r\n\r\n## Page 2\r\n\r\n2 Gadgets\r\nA gadget holds a widget.\r\n";
    add("a-one", "ASME", pages);
    add("b-two", "ISO", "## Page 1\n\nNothing of the kind.\n");
    add("c-book", "Textbook", pages);
    let standards = Standards::new(&data);
    (data, standards)
}

#[test]
fn a_section_ends_where_the_next_begins() {
    let (data, library) = made_up("sections");
    let whole = library.read_section("a-one", "1").unwrap();
    assert_eq!((whole.section.as_str(), whole.pages, whole.truncated), ("1 Widgets", [1, 2], false));
    assert!(whole.text.starts_with("[page 1]\n") && whole.text.contains("a rim.") && !whole.text.contains("2 Gadgets"));
    assert_eq!(library.read_section("a-one", "ROUND widgets").unwrap().text, "[page 1]\n1.1 Round widgets\nA round widget has a rim.\n\n[page 2]\n");
    assert_eq!(message(library.read_section("a-one", "9")), "a-one has no section '9'. Call list_standards(document='a-one') for its sections, or search_standards.");
    assert_eq!(library.read_page("a-one", 3).unwrap().text, "", "a page without text");
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
fn a_standard_ranks_ahead_of_a_textbook() {
    let (data, library) = made_up("ranking");
    let found = library.search("round widget", None, 6).unwrap().results;
    let order: Vec<_> = found.iter().map(|h| (h.document.as_str(), h.page, h.section.as_str())).collect();
    // Each section is a passage of its own, and of equal ones the standard's is before the textbook's.
    let sections = [(1, "1.1 Round widgets"), (1, "1 Widgets"), (2, "2 Gadgets")];
    let expected: Vec<_> = sections.iter().flat_map(|&(page, section)| ["a-one", "c-book"].map(|id| (id, page, section))).collect();
    assert_eq!(order, expected);
    assert_eq!(library.search("widget", None, 0).unwrap().results.len(), 1);
    // A heading with nothing under it goes with the section that follows.
    std::fs::write(data.join("library/b-two/doc.md"), "## Page 1\n\n1 Widgets\n1.1 Round widgets\nIt has a sprocket.\n").unwrap();
    let joined = Standards::new(&data).search("widget", Some("b-two"), 6).unwrap().results;
    assert_eq!((joined.len(), joined[0].section.as_str()), (1, "1.1 Round widgets"));
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
fn figures_are_found_by_number_or_words_and_shown() {
    let (data, library) = made_up("figures");
    let numbers = |query| library.figures("a-one", query).unwrap().into_iter().map(|f| f.number).collect::<Vec<_>>();
    assert_eq!(numbers(None), ["1-1", "2-1"]);
    assert_eq!((numbers(Some("Figure 2-1")), numbers(Some("the round WIDGET"))), (vec!["2-1".to_owned()], vec!["1-1".to_owned()]));
    assert_eq!(library.figure_image("a-one", "Fig. 1-1").unwrap(), b"fig/1-1.png");
    assert_eq!(library.figure_image("a-one", "2-1").unwrap(), b"p002.png", "the whole page where the figure was not cut out");
    assert_eq!(message(library.figure_image("a-one", "9")), "a-one has no figure '9'. Call list_figures(document='a-one') for its figures.");
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
fn a_document_is_never_read_from_another_folder() {
    let (data, library) = made_up("paths");
    let outside = data.join("fakestd");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("index.json"), r#"{"id": "fakestd", "title": "x", "pages": 1, "sections": []}"#).unwrap();
    std::fs::write(outside.join("doc.md"), "## Page 1\n\nSECRET\n").unwrap();
    for name in [outside.to_str().unwrap(), "../fakestd", "..\\fakestd", "a-one/../../fakestd", "C:/Windows", ""] {
        assert!(message(library.read_page(name, 1)).ends_with("Documents: a-one, b-two, c-book."), "{name}");
    }
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
fn without_the_folder_the_library_is_empty() {
    let library = Standards::new(Path::new("no such folder"));
    assert!(library.documents().unwrap().is_empty());
    assert_eq!(message(library.search("radius", None, 6)), "No standards are installed in the library.");
    assert_eq!(message(library.contents("x")), "There is no standard 'x' in the library. Documents: none are installed.");
}

#[test]
fn the_rule_book_answers() {
    // Built from the standards, so a checkout without them has only the hand-written rules.
    let rules = RuleBook::open(&data()).unwrap();
    assert!(rules.entries().len() >= 40);
    let mut ids: Vec<_> = rules.entries().iter().map(|r| &r.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), rules.entries().len());
    assert_eq!(rules.find("radius leader", None, None, None, 8).unwrap()[0].id, "radius");
    assert_eq!(rules.find("", None, None, Some("LEADER_FLAT"), 8).unwrap()[0].id, "leaders");
    assert!(rules.find("", None, Some("add_hole_callout"), None, 8).unwrap().iter().all(|r| r.tools.iter().any(|t| t == "add_hole_callout")));
    assert_eq!(rules.for_check("LEADER_FLAT").unwrap().id, "leaders");
    assert!(rules.example("radius").unwrap().calls.last().unwrap().contains("add_radius_dimension"));
    let mut drawn = 0;
    for rule in rules.entries() {
        assert!(!rule.rule.is_empty() && !rule.title.is_empty() && !rule.topic.is_empty());
        assert!(rule.sources.iter().any(|x| x.document == "dimension-manual"), "{}: the manual explains every rule", rule.id);
        assert!(rule.sources.iter().all(|x| x.near.is_none() || ["dimension-manual", "nasa-ksc-gp-435", "navedtra-14040"].contains(&x.document.as_str())), "{}: text of a standard", rule.id);
        // The rules on how to go about the work have no drawing.
        let Some(shown) = rules.example(&rule.id) else { continue };
        drawn += 1;
        assert!(!shown.calls.is_empty() && !shown.caption.is_empty());
        assert!(std::fs::read_to_string(rules.example_file(&rule.id, "svg").unwrap()).unwrap().contains("<svg"), "{}", rule.id);
        assert!(rules.example_file(&rule.id, "png").unwrap().is_file());
    }
    assert!(drawn >= 45 && rules.entries().len() >= 100);
    assert!(message(rules.get("nope")).starts_with("There is no rule 'nope'. find_rule lists them; topics are: "));
    assert!(message(rules.find("", Some("nope"), None, None, 8)).starts_with("Topics are: "));
}

#[test]
fn building_the_rule_book_links_the_rules_and_names_the_faults() {
    let (data, library) = made_up("build");
    let rules = "- {id: a, topic: t, title: Rims, rule: x, tools: [draw, paint], checks: [RIM], checked: [a-one], find: {a-one: round widget rim, c-book: {page: 2, near: gadget holds widget, section: '9.9'}, zz: anything}}\n\
                 - {id: a, topic: t, title: Again, rule: y, checks: [NO], at: {b-two: {section: '4.10', page: 1}}, find: {b-two: x, a-one: purple elephants dancing}}\n";
    let built = build::build(&library, rules, &["draw"], &["RIM", "OTHER"]).unwrap();
    assert_eq!((built.rules, built.links, built.missing), (2, 3, 1));
    assert_eq!(built.orphans, ["OTHER"]);
    assert_eq!(built.problems, ["a: no tool named paint", "a: used twice", "a: no check named NO", "a: nothing close enough in a-one for 'purple elephants dancing'"]);
    let book: Value = serde_json::from_str(&built.json).unwrap();
    let sources = &book["rules"][0]["sources"];
    assert_eq!((&sources[0]["page"], &sources[0]["checked"], &sources[0]["found"], &sources[0]["figure"]["number"]), (&json!(1), &json!(true), &json!("by search"), &json!("1-1")));
    assert_eq!((&sources[1]["section"], &sources[1]["found"]), (&json!("9.9"), &json!("by reading")));
    assert_eq!(book["rules"][1]["sources"][0]["section"], "4.10");
    // What was written is what the program reads.
    std::fs::create_dir_all(data.join("rules")).unwrap();
    std::fs::write(data.join("rules/rules.yaml"), rules).unwrap();
    assert!(RuleBook::open(&data).unwrap().get("a").unwrap().sources.is_empty());
    built.write(&data.join("rules")).unwrap();
    assert_eq!(RuleBook::open(&data).unwrap().get("a").unwrap().sources.len(), 2);
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
fn guides_are_served_whole_and_by_section() {
    let data = data();
    let listing = guides::overview(&data).unwrap();
    assert_eq!(listing.keys().copied().collect::<Vec<_>>(), ["dimensioning", "standards", "review", "fusion"]);
    assert!(listing["dimensioning"].sections.len() >= 10 && listing["standards"].sections.len() >= 10 && listing["fusion"].sections.len() >= 4);
    let shaft = guides::find_section(&data, "dimensioning", "Shaft or turned part").unwrap();
    assert!(shaft.contains("baseline") && shaft.contains("add_diameter_dimension"));
    assert!(guides::find_section(&data, "standards", "Fits").unwrap().contains("H7 / g6"));
    assert!(guides::find_section(&data, "standards", "position").unwrap().to_lowercase().contains("basic"));
    assert!(message(guides::find_section(&data, "standards", "zzzz")).starts_with("The standards guide has no section about 'zzzz'. Sections: "));
    assert_eq!(message(guides::guide_text(&data, "nope")), "There is no guide 'nope'. Guides are: dimensioning, standards, review, fusion.");
}

fn write(folder: &Path, text: &str) -> PathBuf {
    let path = handoff::companion(&folder.join("plate.step"));
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn a_hand_over_brings_threads_and_title() {
    let folder = folder("handoff");
    let details = json!({
        "schema": handoff::SCHEMA, "source": "test", "name": "Test plate", "part_number": "TP-001", "material": "6061-T6", "mass_kg": 0.412,
        "threads": [{"designation": "M6x1", "class": "6H", "internal": true, "depth": 7.0, "point": [10, 20, 8], "direction": [0, 0, -1], "diameter": 6.0},
                    {"designation": "M30x2", "class": "6H", "internal": true, "point": [999.0, 0.0, 0.0], "direction": [0.0, 0.0, 1.0]}],
        "fits": [{"fit": "H7", "diameter": 12, "point": [10, 20, 0], "direction": [0, 0, 1]}],
        "notes": ["BREAK SHARP EDGES 0.3 MAX"], "colour": "red",
    });
    let path = write(&folder, &format!("\u{feff}{details}"));
    assert!(path.ends_with("plate.dimension.json"));
    let read = handoff::load(&path).unwrap();
    assert_eq!(read.entries["colour"], "red", "an unknown entry is kept");
    let hole = Round { id: "H3", point: [10.0, 20.0, 8.0], direction: [0.0, 0.0, -1.0], diameter: 5.0, steps: vec![12.0, 5.0] };
    let tied = handoff::attach(&read, &[hole], &[]).unwrap();
    assert_eq!(tied.hints["H3"], "M6x1 - 6H");
    assert_eq!(tied.fits["H3"].entries["fit"], "H7", "the fit of its counterbore");
    assert_eq!(tied.unmatched, ["thread M30x2 - 6H at [999.0, 0.0, 0.0]"]);
    assert_eq!(json!(handoff::title_fields(&read)), json!({"title": "TEST PLATE", "drawing_no": "TP-001", "material": "6061-T6", "mass": "0.412 kg"}));
    let summary = handoff::summary(Some(&read), Some(&tied));
    assert_eq!((&summary["threads"][0]["feature"], &summary["threads"][0]["thread"], &summary["threads"][0]["depth"]), (&json!("H3"), &json!("M6x1 - 6H"), &json!(7.0)));
    assert_eq!(handoff::summary(None, None)["handed_over"], false);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn an_external_thread_belongs_to_the_diameter_of_its_size() {
    let folder = folder("external");
    let thread = json!({"designation": "M20x1.5", "class": "6g", "internal": false, "diameter": 20, "point": [5, 0, 0], "direction": [1, 0, 0]});
    let read = handoff::load(&write(&folder, &json!({"schema": handoff::SCHEMA, "threads": [thread]}).to_string())).unwrap();
    let round = |id, x, diameter| Round { id, point: [x, 0.0, 0.0], direction: [-1.0, 0.0, 0.0], diameter, steps: vec![] };
    let tied = handoff::attach(&read, &[], &[round("D1", 5.0, 30.0), round("D2", 40.0, 20.0)]).unwrap();
    assert_eq!(tied.threads.keys().collect::<Vec<_>>(), ["D2"], "the size decides before the distance");
    assert!(tied.hints.is_empty());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_hand_over_that_cannot_be_used_is_refused_plainly() {
    let folder = folder("refused");
    let refused = |text: &str| message(handoff::load(&write(&folder, text)));
    assert_eq!(refused("{not json"), "The hand-over file plate.dimension.json is not valid JSON (line 1): Expecting property name enclosed in double quotes.");
    assert_eq!(refused("{}"), "The hand-over file plate.dimension.json does not say schema 'dimension-handoff/1', so it is not read.");
    let with = |rest: &str| refused(&format!(r#"{{"schema": "dimension-handoff/1", {rest}}}"#));
    assert_eq!(with(r#""threads": "M6""#), "'threads' in plate.dimension.json must be a list.");
    assert_eq!(with(r#""threads": [{"point": [0, 0, 0]}]"#), "Thread 1 in plate.dimension.json needs a designation, for example 'M6x1'.");
    assert_eq!(with(r#""threads": [{"designation": "M6", "point": [1, "2"]}]"#), "thread 1 point must be three numbers [x, y, z]; got [1, '2'].");
    assert_eq!(with(r#""fits": [{"fit": "H7", "point": [0, 0, 0]}]"#), "fit 1 direction must be three numbers [x, y, z]; got None.");
    assert_eq!(with(r#""datums": [{"letter": "A"}, {}]"#), "Datum 2 in plate.dimension.json needs a letter.");
    std::fs::remove_dir_all(folder).unwrap();
}
