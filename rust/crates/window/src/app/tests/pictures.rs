//! Pictures of the window, to look at: every button of the bars in each of its states, and the window at work. Run with
//! `DIMENSION_PICTURES=folder cargo test --release -p dimension-window --lib pictures -- --ignored`.

use super::*;
use image::RgbaImage;
use image::imageops::{crop_imm, replace};

fn folder() -> PathBuf {
    let folder = PathBuf::from(std::env::var_os("DIMENSION_PICTURES").expect("DIMENSION_PICTURES names a folder"));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// With the drawing itself, which the other tests do without.
fn drawn(size: [f32; 2]) -> Window {
    let mut w = with(size, true);
    let file = w.folder.plate();
    w.app().open_path(&file);
    w.settle();
    w
}

impl Window {
    fn shot(&mut self) -> RgbaImage {
        self.h.render().unwrap()
    }

    fn save(&mut self, name: &str) {
        self.shot().save(folder().join(format!("{name}.png"))).unwrap();
    }

    fn mouse(&mut self, pos: Pos2, pressed: Option<bool>) {
        self.h.event(match pressed {
            None => Event::PointerMoved(pos),
            Some(pressed) => Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
        });
    }
}

const BUTTONS: [&str; 33] = [
    "Undo", "Redo", "Fit", "Check", "Lay out", "Mark box", "Mark circle", "Mark item", "Review notes", "Select", "Dimension", "Between", "Diameter", "Radius", "Arc length", "Angle", "Hole callout", "Centre marks", "Note",
    "Leader note", "Datum", "Datum target", "Finish", "Weld", "Balloon", "View settings", "Detail view", "Section view", "Sheet", "Views", "Dimensions", "Notes and symbols", "Other tools",
];

/// A row for each button: at rest, under the mouse, pressed, the first picture after letting go, and a moment later with
/// the mouse still on it and with the mouse gone.
#[test]
#[ignore = "makes pictures to look at"]
fn pictures_of_the_buttons() {
    let mut w = drawn([1500.0, 950.0]);
    let (wide, high) = (116, 62);
    let mut sheet = RgbaImage::from_pixel(wide * 12 + 40, high * 16, image::Rgba([255, 255, 255, 255]));
    for (i, name) in BUTTONS.iter().enumerate() {
        let rect = w.h.query_all_by_label(name).find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button).unwrap_or_else(|| panic!("no button {name}")).rect();
        let at = rect.center() + vec2(0.0, -8.0);
        let (x, y) = ((i / 16) as u32 * (wide * 6 + 40), (i % 16) as u32 * high);
        let mut keep = |w: &mut Window, k: u32| {
            let all = w.shot();
            let left = (rect.center().x as u32).saturating_sub(wide / 2 - 2).min(all.width() - wide);
            replace(&mut sheet, &*crop_imm(&all, left, rect.top() as u32 - 2, wide - 4, high - 2), i64::from(x + k * wide), i64::from(y));
        };
        w.mouse(Pos2::new(700.0, 600.0), None);
        w.h.run_steps(20);
        keep(&mut w, 0);
        w.mouse(at, None);
        w.h.run_steps(4);
        keep(&mut w, 1);
        w.mouse(at, Some(true));
        w.h.run_steps(2);
        keep(&mut w, 2);
        w.mouse(at, Some(false));
        w.h.step();
        keep(&mut w, 3);
        w.h.run_steps(5);
        keep(&mut w, 4);
        w.mouse(Pos2::new(700.0, 600.0), None);
        w.h.run_steps(20);
        keep(&mut w, 5);
        w.key(Modifiers::NONE, Key::Escape);
        w.h.run_steps(40);
    }
    sheet.save(folder().join("buttons.png")).unwrap();
}

#[test]
#[ignore = "makes pictures to look at"]
fn pictures_of_the_window() {
    let mut w = drawn([1500.0, 950.0]);
    w.save("1 opened");
    let (id, number, whole) = w.far_dim();
    w.push("Mark box");
    let around = box_grow(whole, 6.0);
    w.pull([around[0], around[3]], [around[2], around[1]], Modifiers::NONE);
    w.save("2 dragging a box");
    w.let_go([around[2], around[1]], Modifiers::NONE);
    w.save("3 note on a box");
    w.accept("Make this 45 and move it further out.");
    let centre = g::box_center(number);
    w.push("Mark circle");
    w.pull([centre[0] + 60.0, centre[1] + 40.0], [centre[0] + 85.0, centre[1] + 40.0], ALT);
    w.save("4 dragging a circle, crossing");
    w.let_go([centre[0] + 85.0, centre[1] + 40.0], ALT);
    w.accept("Is this hole tapped?");
    w.answer_as_agent(2, Status::Question, "Which thread: M6 or M8?");
    w.save("5 marks and panel");
    w.app().choose_tool(None);
    w.settle();
    let sheet = w.sheet();
    let on = sheet.boxes[&id];
    w.click(g::box_center(on));
    w.save("6 item selected");
    w.push("Check");
    w.app().show_dock(Dock::Items);
    w.push("Notes and symbols");
    w.save("7 menu open, checked");
    w.key(Modifiers::NONE, Key::Escape);
    w.push("Radius");
    w.save("8 a drawing tool");
    let mut w = drawn([760.0, 600.0]);
    w.push("Mark item");
    w.save("9 narrow");
    let mut w = with([1100.0, 700.0], true);
    w.save("10 nothing open");
}

/// The picture in the README: the drawing `DIMENSION_DRAWING` names, just opened.
#[test]
#[ignore = "makes pictures to look at"]
fn picture_for_the_readme() {
    let file = PathBuf::from(std::env::var_os("DIMENSION_DRAWING").expect("DIMENSION_DRAWING names a drawing"));
    let mut w = with([1400.0, 900.0], true);
    w.app().open_path(&file);
    w.settle();
    w.save("window");
}

/// The library: the manual, a page of a free document, and the page for adding documents.
#[test]
#[ignore = "makes pictures to look at"]
fn pictures_of_the_library() {
    let root = std::env::temp_dir().join(format!("dimension-library-pictures-{}", std::process::id()));
    std::fs::create_dir_all(root.join("mine")).unwrap();
    std::fs::write(root.join("mine/Bearing makers handbook.pdf"), "x").unwrap();
    std::fs::write(root.join("mine/Company rules.md"), "---\ntitle: Company drafting rules, issue 3\nfamily: Company\n---\n## 4 Holes\nEvery hole is reamed.\n").unwrap();
    let mut w = library(&root.join("mine"), [1250.0, 900.0]);
    let keep = |w: &mut Harness<'static, Option<crate::books::Library>>, name: &str| {
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            w.step();
        }
        w.render().unwrap().save(folder().join(format!("{name}.png"))).unwrap();
    };
    keep(&mut w, "library-first");
    let ctx = w.ctx.clone();
    for (document, page) in [("dimension-manual", 6), ("navedtra-14040", 36), ("nasa-ksc-gp-435", 33)] {
        w.state_mut().as_mut().unwrap().go(&ctx, (document.into(), page));
        keep(&mut w, &format!("library-{document}"));
    }
    w.get_by_label_contains("Add your standards...").click();
    keep(&mut w, "library-add");
    std::fs::remove_dir_all(root).unwrap();
}

/// The Help menu and what it opens.
#[test]
#[ignore = "makes pictures to look at"]
fn pictures_of_the_help() {
    let mut w = drawn([1200.0, 800.0]);
    let ctx = w.h.ctx.clone();
    for menu in ["Tools", "Help"] {
        w.push(menu);
        w.settle();
        w.save(&format!("menu {menu}"));
        w.key(Modifiers::NONE, Key::Escape);
        w.settle();
    }
    w.app().command(&ctx, Command::About);
    w.settle();
    w.save("about");
    let home = std::env::temp_dir().join(format!("dimension-pictures-{}", std::process::id()));
    for folder in [".claude", ".codex", ".copilot", ".cursor", ".grokbot"] {
        std::fs::create_dir_all(home.join(folder)).unwrap();
    }
    let program = std::path::Path::new("C:\\Program Files\\Dimension\\Dimension-mcp.exe");
    let place = dimension_connect::Place::in_home(&home);
    dimension_connect::Assistant::ClaudeCode.connect(&place, program).unwrap();
    for (chosen, name) in [(0, "connect"), (dimension_connect::LOCAL_AGENT, "connect local"), (dimension_connect::GROK_BOT, "connect grok bot")] {
        w.app().help = Some(crate::help::Help::Connect(Box::new(crate::help::Connect::new(place.clone(), program, chosen))));
        w.settle();
        w.save(name);
    }
    std::fs::remove_dir_all(&home).unwrap();
    w.key(Modifiers::NONE, Key::Escape);
    w.settle();
    assert!(w.app().help.is_none());
    w.key(Modifiers::NONE, Key::F1);
    w.settle();
    w.save("guide");
}
