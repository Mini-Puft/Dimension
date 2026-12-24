//! Documents in Markdown and the folder of the person's own standards.

use std::path::{Path, PathBuf};

use dimension_library::add::{self, About};
use dimension_library::{Standards, guides};

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("dimension-added-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn write(path: &Path, text: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn message<T>(result: dimension_library::Result<T>) -> String {
    result.err().expect("it is refused").to_string()
}

const RULES: &str = "---\r\ntitle: Company rules\r\nfamily: Company\r\nlicense: ours\r\n---\r\n<!-- page 3 -->\r\n## 4 Holes\r\nAll holes are blue.\r\n### 4.2 **Callouts**\r\nCount first, then the widget diameter.\r\n![Figure 4-1. A blind hole](pictures/4 1.png)\r\n<!-- page 4 -->\r\n| M6 | 5.0 |\r\n```\r\n# not a heading\r\n```\r\n## Appendix B: Colours\r\nBlue.\r\n";

#[test]
fn a_markdown_file_in_the_folder_is_a_document() {
    let root = folder("loose");
    let mine = root.join("mine");
    write(&mine.join("Company Rules.md"), RULES.as_bytes());
    write(&mine.join("pictures/4 1.png"), b"\x89PNG blind");
    write(&mine.join("README.md"), b"# Not one");
    let library = Standards::new(&root).with_added(Some(mine.clone()));
    let all = library.documents().unwrap();
    assert_eq!((all.len(), all[0].id.as_str(), all[0].title.as_str(), all[0].family.as_str(), all[0].from), (1, "company-rules", "Company rules", "Company", "added by the person"));
    let contents = library.contents("company-rules").unwrap();
    assert_eq!(contents.sections, ["4 Holes (page 3)", "4.2 Callouts (page 3)", "Appendix B Colours (page 4)"]);
    let section = library.read_section("company-rules", "4.2").unwrap();
    assert_eq!((section.pages, section.section.as_str()), ([3, 4], "4.2 Callouts"));
    assert!(section.text.contains("widget diameter") && section.text.contains("[page 4]\n| M6 | 5.0 |") && !section.text.contains("Blue."));
    assert!(section.figures.starts_with("4-1: call show_figure"));
    assert!(library.read_section("company-rules", "4").unwrap().text.contains("M6"), "with the sections under it");
    assert_eq!(library.read_section("company-rules", "colours").unwrap().text, "[page 4]\n## Appendix B: Colours\nBlue.");
    assert_eq!(library.figure_image("company-rules", "Figure 4-1").unwrap(), b"\x89PNG blind");
    assert!(message(library.page_image("company-rules", 3)).contains("has no picture of page 3") && message(library.page_image("company-rules", 9)).ends_with("has pages 1 to 4."));
    assert_eq!(library.search("widget diameter", None, 3).unwrap().results[0].page, 3);
    // An edit counts at once.
    std::fs::write(mine.join("Company Rules.md"), "# New title\n\nAll holes are green now.\n").unwrap();
    assert_eq!(library.documents().unwrap()[0].title, "New title");
    assert_eq!(library.search("green", None, 3).unwrap().results.len(), 1);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_picture_outside_the_folder_is_never_read() {
    let root = folder("outside");
    write(&root.join("secret.png"), b"SECRET");
    write(&root.join("mine/a.md"), format!("# A\n## 1 One\n![Figure 1. x](../secret.png)\n![Figure 2. y]({}/secret.png)\n![Figure 3. z](https://x.example/z.png)\n", root.display()).as_bytes());
    let library = Standards::new(&root).with_added(Some(root.join("mine")));
    for number in ["1", "2", "3"] {
        assert!(message(library.figure_image("a", number)).contains("no picture of page"), "{number}");
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn without_page_marks_each_chapter_is_a_page() {
    let root = folder("chapters");
    write(&root.join("mine/book.md"), format!("# Book\nHello.\n## 1 One\na\n### 1.1 Inner\nb\n## 2 Two\n{}\n", "A long paragraph of words.\n\n".repeat(500)).as_bytes());
    let library = Standards::new(&root).with_added(Some(root.join("mine")));
    let contents = library.contents("book").unwrap();
    assert_eq!(contents.sections, ["1 One (page 2)", "1.1 Inner (page 2)", "2 Two (page 3)"]);
    assert_eq!(contents.pages, 5);
    assert_eq!(library.read_section("book", "1").unwrap().pages, [2, 2]);
    assert_eq!(library.read_section("book", "2").unwrap().pages, [3, 5]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn adding_copies_the_text_with_its_pictures() {
    let root = folder("add");
    write(&root.join("from/Company Rules.md"), RULES.as_bytes());
    write(&root.join("from/pictures/4 1.png"), b"\x89PNG blind");
    let mine = root.join("mine");
    let library = Standards::new(&root).with_added(Some(mine.clone()));
    assert!(!library.has_added());
    let file = root.join("from/Company Rules.md");
    let added = add::add(&library, &file, &About::default(), &mut |_, _| ()).unwrap();
    assert_eq!((added.id.as_str(), added.sections, added.figures, added.note.as_str()), ("company-rules", 3, 1, "It can be searched and read now."));
    assert!(library.has_added() && mine.join("How to add your standards.txt").is_file());
    assert_eq!(library.figure_image("company-rules", "4-1").unwrap(), b"\x89PNG blind");
    assert!(message(add::add(&library, &file, &About::default(), &mut |_, _| ())).starts_with("There is already a document 'company-rules'"));
    let about = About { title: Some("Rules 2".into()), family: Some("Textbook".into()), replace: true };
    assert_eq!(add::add(&library, &file, &about, &mut |_, _| ()).unwrap().title, "Rules 2");
    let index = &library.document("company-rules").unwrap().index;
    assert_eq!((index.title.as_str(), index.family.as_str(), index.license.as_str()), ("Rules 2", "Textbook", "ours"));
    assert!(message(add::add(&library, &root.join("from/x.docx"), &about, &mut |_, _| ())).starts_with("Dimension reads .md and .pdf files"));
    // A broken PDF leaves nothing behind, and one that lies in the folder is told of.
    write(&mine.join("Broken one.pdf"), b"not a pdf");
    assert!(add::add(&library, &mine.join("Broken one.pdf"), &About::default(), &mut |_, _| ()).is_err());
    assert_eq!(library.documents().unwrap().len(), 1);
    assert!(library.waiting().iter().any(|w| w.file.ends_with("Broken one.pdf")));
    assert!(std::fs::read_dir(&mine).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with('.')));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_document_of_the_program_keeps_its_id() {
    let root = folder("ids");
    write(&root.join("library/navy/document.md"), b"# Navy\n## 1 A\nship\n");
    write(&root.join("mine/navy.md"), b"# My navy\n## 1 B\nboat\n");
    write(&root.join("mine/bad.md"), b"\xff\xfe\x00bad");
    let library = Standards::new(&root).with_added(Some(root.join("mine")));
    let ids: Vec<_> = library.documents().unwrap().into_iter().map(|d| (d.id, d.title)).collect();
    assert_eq!(ids, [("navy".to_owned(), "Navy".to_owned()), ("navy-2".to_owned(), "My navy".to_owned())]);
    assert_eq!(library.waiting().len(), 1, "the one that is not UTF-8");
    std::fs::remove_dir_all(root).unwrap();
}

/// What comes with the program has everything it points at.
#[test]
fn the_documents_that_come_with_the_program_are_whole() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../data");
    assert!(guides::overview(&data).is_ok());
    for entry in std::fs::read_dir(data.join("library")).into_iter().flatten().flatten() {
        let id = entry.file_name().into_string().unwrap();
        let library = Standards::new(&data);
        let document = library.document(&id).unwrap();
        assert!(!document.index.title.is_empty() && !document.index.family.is_empty() && !document.index.license.is_empty(), "{id}");
        assert!(document.index.sections.len() > 10, "{id}");
        let mut numbers = std::collections::HashSet::new();
        for figure in &document.index.figures {
            assert!(figure.crop.is_none() || document.figure_file(figure).is_some(), "{id} {} {:?}", figure.number, figure.crop);
            assert!(numbers.insert(figure.number.clone()), "{id}: figure {} twice", figure.number);
        }
        for section in &document.index.sections {
            let number = if section.number.is_empty() { &section.title } else { &section.number };
            assert!(!library.read_section(&id, number).unwrap().text.trim().is_empty(), "{id} {section:?}");
        }
    }
}

#[test]
fn what_the_person_added_goes_first_where_it_answers() {
    let root = folder("order");
    // The manual of the program says it at length and in its heading; the person's own says it once.
    write(&root.join("library/manual/document.md"), b"---\ntitle: Manual\nfamily: Dimension\n---\n<!-- page 1 -->\n## 1 Counterbore callout\nThe counterbore callout: a counterbore is a counterbore.\n\n## 2 Knurls\nA knurl has a pitch.\n");
    write(&root.join("mine/own.md"), b"---\ntitle: Own\nfamily: Company\n---\n<!-- page 1 -->\n## 1 General\nMany words about other things, and holes that are counterbored have their depth given.\n\n## 2 Pitch\nThe pitch of threads.\n");
    let library = Standards::new(&root).with_added(Some(root.join("mine")));
    let order = |query: &str| library.search(query, None, 5).unwrap().results.iter().map(|h| h.document.clone()).collect::<Vec<_>>();
    assert_eq!(order("counterbore callout"), ["own", "manual"], "other endings of the word, and a word that says nothing");
    assert_eq!(order("callouts")[0], "manual", "alone it is looked for");
    assert_eq!(order("knurl pitch")[0], "manual", "the person's own does not speak of knurls");
    std::fs::remove_dir_all(root).unwrap();
}
