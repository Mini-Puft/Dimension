//! The whole window in one sitting: the steps of `scripts/click_test.py` on the shaft in `work`, with the mouse and the keys,
//! each judged by what it did to the drawing.
//!
//!     cargo test -p dimension-window click_through -- --ignored --nocapture

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;
use crate::document::{EdgeKind, Feature, View};
use crate::samples::project;

type Done<T> = std::result::Result<T, String>;

/// The steps so far, each with what it found or why it failed.
struct Steps {
    section: &'static str,
    rows: Vec<(&'static str, &'static str, Done<String>)>,
}

impl Steps {
    fn step(&mut self, name: &'static str, w: &mut Window, job: impl FnOnce(&mut Window) -> String) {
        let done = catch_unwind(AssertUnwindSafe(|| job(w))).map_err(|why| {
            let words = why.downcast_ref::<String>().cloned().or_else(|| why.downcast_ref::<&str>().map(|s| s.to_string()));
            words.unwrap_or_else(|| "no words".into())
        });
        match &done {
            Ok(note) => println!("pass  {}  |  {name}  |  {note}", self.section),
            Err(why) => {
                println!("FAIL  {}  |  {name}  |  {why}", self.section);
                // What a failed step left open is not the next one's trouble.
                w.app().questions.clear();
                w.app().form = None;
                w.app().note_cancelled();
            }
        }
        self.rows.push((self.section, name, done));
    }
}

fn level(f: &&Feature) -> bool {
    f.kind == EdgeKind::Line && (f.line[0][1] - f.line[1][1]).abs() < 1e-6
}

fn upright(f: &&Feature) -> bool {
    f.kind == EdgeKind::Line && (f.line[0][0] - f.line[1][0]).abs() < 1e-6
}

fn length(f: &Feature) -> f64 {
    f.line.windows(2).map(|p| dist(p[0], p[1])).sum()
}

/// Half the width of a circle or arc about its centre.
fn radius(f: &Feature) -> f64 {
    dist(f.anchor, f.line[0])
}

/// The point this far along an edge.
fn along(f: &Feature, share: f64) -> Pt {
    let i = ((f.line.len() - 1) as f64 * share) as usize;
    g::lerp(f.line[i], f.line[(i + 1).min(f.line.len() - 1)], 0.5)
}

fn longest(found: Vec<Feature>) -> Feature {
    found.into_iter().max_by(|a, b| length(a).total_cmp(&length(b))).expect("such an edge")
}

fn middle(v: &View) -> Pt {
    g::box_center(v.bounds)
}

impl Window {
    fn view(&mut self, direction: &str) -> View {
        self.sheet().views.iter().find(|v| v.direction == direction && matches!(v.kind.as_str(), "standard" | "isometric")).cloned().expect("the view")
    }

    fn edges(&mut self, direction: &str, wanted: impl Fn(&&Feature) -> bool) -> Vec<Feature> {
        let view = self.view(direction).id;
        self.sheet().features.iter().filter(|f| f.view == view && f.visible).filter(wanted).cloned().collect()
    }

    fn count(&mut self, kind: &str) -> usize {
        self.stored().iter().filter(|i| i["type"] == kind).count()
    }

    /// Choose a tool, click, and see that one more of these is on the sheet.
    fn adds(&mut self, kind: &str, tool: &str, clicks: impl FnOnce(&mut Window)) -> String {
        let before = self.count(kind);
        self.push(tool);
        assert!(self.app().tool.is_some_and(|t| t.label == tool) && !self.status().is_empty(), "{tool} is on and says what to click");
        clicks(self);
        assert_eq!(self.count(kind), before + 1, "{}", self.status());
        let added = self.added();
        added["id"].as_str().unwrap_or_default().to_owned()
    }

    /// Answer the question that is up: type, or take what it proposes, and press OK.
    fn say(&mut self, text: Option<&str>) {
        assert!(!self.question().is_empty(), "a question is asked; the status says {}", self.status());
        if let Some(text) = text {
            self.h.event(Event::Text(text.into()));
            self.settle();
        }
        self.push("OK");
    }

    /// Fill in a tool's form and press its button.
    fn form(&mut self, tool: &'static str, values: &[(&str, &str)]) -> Done<Map> {
        let ctx = self.h.ctx.clone();
        self.app().command(&ctx, Command::Tool(tool));
        self.settle();
        for (name, value) in values {
            assert!(self.app().form().unwrap().field(name).is_some(), "{tool} has no field {name}");
            self.app().form().unwrap().set(name, *value);
        }
        self.settle();
        if !self.app().form().unwrap().fields.is_empty() {
            self.push("Run");
        }
        let form = self.app().form.take().unwrap();
        self.settle();
        match form.result.strip_prefix("Not done: ") {
            Some(why) => Err(why.to_owned()),
            None => Ok(serde_json::from_str(&form.result).expect("what the tool gave")),
        }
    }

    /// Open a group of the toolbar.
    fn menu(&mut self, name: &str) {
        self.h.query_all_by_label(name).next().expect("the group").click();
        self.settle();
    }

    fn sheet_size(&mut self) -> String {
        self.desk(|d| d.session.doc.drawing.sheets[0].spec.size.clone())
    }

    /// The numbered dimensions, those standing most alone first.
    fn lettered(&mut self) -> Vec<String> {
        let sheet = self.sheet();
        let boxes: Vec<(String, Pt)> = sheet.placed.iter().filter(|p| !p.texts.is_empty()).filter_map(|p| Some((p.id.clone(), g::box_center(*sheet.boxes.get(&p.id)?)))).collect();
        let alone = |id: &str, at: Pt| boxes.iter().filter(|(other, _)| other != id).map(|(_, b)| dist(at, *b)).fold(99.0, f64::min);
        let mut out: Vec<_> = boxes.iter().filter(|(id, _)| sheet.item(id).is_some_and(|i| matches!(i.r#type.as_str(), "linear" | "diameter" | "radius"))).map(|(id, at)| (alone(id, *at), id.clone())).collect();
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        out.into_iter().map(|(_, id)| id).collect()
    }

    /// As the script does: a dimension with lines well beyond its number, the one standing most alone.
    fn lone_dim(&mut self) -> (String, Box2, Box2) {
        let sheet = self.sheet();
        self.lettered().into_iter().find_map(|id| {
            let (number, whole) = (sheet.boxes[&id], self.extent(&id));
            let longer = |i: usize, j: usize| (whole[j] - whole[i]) - (number[j] - number[i]) > 8.0;
            (longer(0, 2) || longer(1, 3)).then_some((id, number, whole))
        }).expect("a dimension with lines beyond its number")
    }

    fn undo_brings_back(&mut self, before: &Mark) {
        self.key(CTRL, Key::Z);
        assert_eq!(self.mark(1), *before, "one Ctrl+Z undoes it");
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.05
}

#[test]
#[ignore = "needs click_shaft.step and the 30-body click_assembly.step in work, which are not in the repository"]
fn click_through() {
    let models = project().join("work");
    let mut w = empty([1500.0, 950.0]);
    let part = w.folder.join("shaft.step");
    std::fs::copy(models.join("click_shaft.step"), &part).unwrap();
    let saved = w.folder.join("click_test.dsd");
    let mut s = Steps { section: "1 Start", rows: vec![] };

    s.step("the window opens and says how to begin", &mut w, |w| {
        assert!(w.status().starts_with("Pick a tool on the toolbar") && w.app().state.sheet_ids.is_empty());
        w.status()[..70].into()
    });
    s.step("new drawing from its form: standard, units, sheet size", &mut w, |w| {
        w.form("new_drawing", &[("standard", "ASME"), ("units", "mm"), ("sheet_size", "A2")]).unwrap();
        assert_eq!(w.sheet_size(), "A2");
        String::new()
    });
    s.step("import the shaft: the file window, then the standard views", &mut w, |w| {
        w.files.0.borrow_mut().1 = Some(part.clone());
        w.key(CTRL, Key::I);
        assert!(matches!(w.files.0.borrow().0[..], [FileQuestion::Import]));
        assert!(w.app().state.has_model && w.sheet().views.len() >= 3);
        format!("{} views", w.sheet().views.len())
    });

    s.section = "2 Toolbar tools";
    s.step("the edge under the mouse lights up", &mut w, |w| {
        w.push("Dimension");
        let edge = longest(w.edges("front", |f| f.kind == EdgeKind::Line));
        let at = w.on_screen(along(&edge, 0.5));
        w.h.event(Event::PointerMoved(at));
        w.settle();
        let hover = w.app().canvas.hover.clone();
        assert!(hover.is_some(), "the edge under the mouse is found");
        String::new()
    });
    s.step("Dimension: one edge, then empty space", &mut w, |w| w.adds("linear", "Dimension", |w| {
        let edge = longest(w.edges("front", level));
        w.click(along(&edge, 0.5));
        assert!(!w.app().canvas.marked.is_empty(), "the picked edge stays marked");
        let front = w.view("front");
        w.click([front.bounds[0] - 16.0, middle(&front)[1]]);
        assert!(w.app().tool.is_some(), "the tool stays on");
    }));
    let flats = |w: &mut Window| {
        let mut flats: Vec<_> = w.edges("front", level).into_iter().filter(|e| length(e) > 3.0).collect();
        flats.sort_by(|a, b| a.line[0][1].total_cmp(&b.line[0][1]));
        flats
    };
    s.step("Between: two edges, then where it goes", &mut w, |w| w.adds("linear", "Between", |w| {
        let flats = flats(w);
        w.click(along(&flats[0], 0.5));
        w.click(along(flats.last().unwrap(), 0.5));
        let v = w.view("front");
        w.click([v.bounds[2] + 22.0, middle(&v)[1]]);
    }));
    s.step("Esc cancels cleanly in the middle of a pick", &mut w, |w| {
        w.push("Between");
        let edge = flats(w).remove(0);
        w.click(along(&edge, 0.5));
        assert!(!w.app().picks.is_empty());
        let n = w.stored().len();
        w.key(Modifiers::NONE, Key::Escape);
        assert!(w.app().tool.is_none() && w.app().canvas.marked.is_empty() && w.stored().len() == n);
        String::new()
    });
    let circles = |w: &mut Window| {
        let mut found = w.edges("top", |f| f.kind == EdgeKind::Circle);
        found.sort_by(|a, b| radius(b).total_cmp(&radius(a)));
        found
    };
    s.step("Diameter: a circle", &mut w, |w| w.adds("diameter", "Diameter", |w| {
        let circle = circles(w).remove(0);
        w.click(along(&circle, 0.12));
    }));
    let arcs = |w: &mut Window, first: &str, second: &str| {
        let found = w.edges(first, |f| f.kind == EdgeKind::Arc);
        if found.is_empty() { w.edges(second, |f| f.kind == EdgeKind::Arc) } else { found }
    };
    s.step("Radius: an arc", &mut w, |w| w.adds("radius", "Radius", |w| {
        let arc = arcs(w, "front", "top").remove(0);
        w.click(along(&arc, 0.5));
    }));
    s.step("Angle: two edges", &mut w, |w| w.adds("angular", "Angle", |w| {
        let slope = longest(w.edges("front", |f| f.kind == EdgeKind::Line && !level(f) && !upright(f)));
        w.click(along(&slope, 0.5));
        let flat = longest(flats(w));
        w.click(along(&flat, 0.5));
    }));
    s.step("Hole callout", &mut w, |w| w.adds("hole_callout", "Hole callout", |w| {
        let hole = circles(w).pop().unwrap();
        w.click(along(&hole, 0.1));
    }));
    s.step("Centre marks", &mut w, |w| {
        let before = w.count("centermark") + w.count("centerline");
        w.push("Centre marks");
        let at = middle(&w.view("top"));
        w.click(at);
        let after = w.count("centermark") + w.count("centerline");
        assert!(after > before, "{}", w.status());
        format!("{} more", after - before)
    });
    s.step("Note: the text typed into its question", &mut w, |w| {
        let id = w.adds("note", "Note", |w| {
            let b = w.view("front").bounds;
            w.click([b[0] + 5.0, b[1] - 30.0]);
            w.say(Some("CLICK TEST NOTE"));
        });
        assert_eq!(w.added()["text"], "CLICK TEST NOTE");
        id
    });
    let longest_upright = |w: &mut Window| longest(w.edges("front", upright));
    let longest_level = |w: &mut Window| longest(w.edges("front", level));
    s.step("Leader note", &mut w, |w| w.adds("leader_note", "Leader note", |w| {
        let at = along(&longest_upright(w), 0.3);
        w.click(at);
        w.say(Some("TYPED LEADER NOTE"));
    }));
    s.step("Datum: the letter proposed is taken", &mut w, |w| {
        w.adds("datum", "Datum", |w| {
            let edge = longest_level(w);
            w.click(g::lerp(edge.line[0], edge.line[1], 0.8));
            w.say(None);
        });
        assert_eq!(w.added()["letter"], "A");
        String::new()
    });
    s.step("Finish", &mut w, |w| {
        w.adds("finish", "Finish", |w| {
            let edge = longest_upright(w);
            w.click(g::lerp(edge.line[0], edge.line[1], 0.7));
            w.say(Some("0.8"));
        });
        assert_eq!(w.added()["ra"], "0.8");
        String::new()
    });
    s.step("Detail view", &mut w, |w| {
        let n = w.sheet().views.len();
        w.push("Detail view");
        let small = w.edges("front", |f| f.kind == EdgeKind::Arc).into_iter().min_by(|a, b| length(a).total_cmp(&length(b))).unwrap();
        w.click(along(&small, 0.5));
        w.say(None);
        w.say(None);
        assert_eq!(w.sheet().views.len(), n + 1, "{}", w.status());
        String::new()
    });
    s.step("Section view: on the sheet, clear of the other views", &mut w, |w| {
        let n = w.sheet().views.len();
        w.push("Section view");
        let circle = circles(w).remove(0);
        w.click(along(&circle, 0.1));
        w.say(None);
        assert_eq!(w.sheet().views.len(), n + 1, "{}", w.status());
        let check = w.desk(|d| d.session.check_all().unwrap());
        let off: Vec<_> = check["findings"].as_array().unwrap().iter().filter(|f| f["code"] == "OFF_SHEET" || f["code"] == "VIEW_OVERLAP").collect();
        assert!(off.is_empty(), "{off:?}");
        String::new()
    });
    s.step("Arc length", &mut w, |w| w.adds("angular", "Arc length", |w| {
        let arc = arcs(w, "top", "front").into_iter().max_by(|a, b| radius(a).total_cmp(&radius(b))).unwrap();
        w.click(along(&arc, 0.5));
    }));
    s.step("Datum target", &mut w, |w| w.adds("datum_target", "Datum target", |w| {
        let at = middle(&w.view("front"));
        w.click(at);
        w.say(Some("A1"));
    }));
    s.step("Weld: type, size and side", &mut w, |w| {
        w.adds("weld", "Weld", |w| {
            let edge = longest_level(w);
            let (sheet, zoom) = (w.sheet(), w.app().canvas.zoom);
            let clear = [0.5, 0.3, 0.7, 0.2, 0.8].map(|k| g::lerp(edge.line[0], edge.line[1], k)).into_iter().find(|p| pick::feature_at(&sheet, *p, zoom).is_some()).unwrap();
            w.click(clear);
            w.say(None);
            w.say(Some("5"));
            w.say(None);
        });
        assert_eq!((&w.added()["weld"], &w.added()["size"]), (&json!("fillet"), &json!("5")));
        String::new()
    });
    s.step("View settings: a click opens the form filled in, and it runs", &mut w, |w| {
        w.push("View settings");
        let top = w.view("top");
        w.click(middle(&top));
        assert_eq!(w.app().form().unwrap().field("view").unwrap().text, top.id);
        w.app().form().unwrap().set("show_hidden", "no");
        w.push("Run");
        w.app().form = None;
        w.settle();
        assert!(!w.view("top").show_hidden);
        String::new()
    });

    s.section = "3 Editing";
    w.push("Select");
    w.push("Fit");
    s.step("drag a dimension to the other side", &mut w, |w| {
        let id = w.stored().iter().find(|i| i["type"] == "linear").unwrap()["id"].as_str().unwrap().to_owned();
        let sheet = w.sheet();
        let placed = sheet.placed(&id).unwrap();
        let (start, b, side) = (w.on_text(&id), sheet.view(placed.view.as_ref().unwrap()).unwrap().bounds, placed.info.side.clone().unwrap());
        let far = match side.as_str() {
            "left" => [b[2] + 30.0, start[1]],
            "right" => [b[0] - 30.0, start[1]],
            "top" => [start[0], b[1] - 30.0],
            _ => [start[0], b[3] + 30.0],
        };
        w.drag(start, far);
        let after = w.sheet().placed(&id).unwrap().info.side.clone().unwrap();
        assert!(dist(w.on_text(&id), start) > 5.0 && after != side);
        format!("{id}: {side} to {after}")
    });
    s.step("drag a note", &mut w, |w| {
        let place = |w: &mut Window| w.stored().into_iter().find(|i| i.get("text") == Some(&json!("CLICK TEST NOTE"))).map(|i| (i["id"].as_str().unwrap().to_owned(), [i["x"].as_f64().unwrap(), i["y"].as_f64().unwrap()])).unwrap();
        let (id, before) = place(w);
        let start = w.on_text(&id);
        w.drag(start, [start[0] + 25.0, start[1] - 6.0]);
        let after = place(w).1;
        assert!((after[0] - before[0] - 25.0).abs() < 0.11 && (after[1] - before[1] + 6.0).abs() < 0.11, "{before:?} {after:?}");
        format!("{id} moved 25, -6 mm")
    });
    s.step("drag the front view; the projected views follow", &mut w, |w| {
        let (front, sheet) = (w.view("front"), w.sheet());
        let b = front.bounds;
        let spots = (1..20).flat_map(|i| (1..20).map(move |j| [i as f64 / 20.0, j as f64 / 20.0]));
        let grab = spots.map(|[u, v]| [b[0] + (b[2] - b[0]) * u, b[1] + (b[3] - b[1]) * v]).find(|p| pick::item_at(&sheet, *p).is_none()).unwrap();
        w.drag(grab, [grab[0] + 12.0, grab[1] + 8.0]);
        let now = w.sheet();
        let moved: Vec<_> = sheet.views.iter().filter(|v| dist(v.center, now.view(&v.id).unwrap().center) > 1.0).map(|v| v.id.clone()).collect();
        assert!(moved.contains(&front.id) && moved.len() >= 3, "{moved:?}");
        format!("{} moved", moved.join(", "))
    });
    s.step("double-click a dimension and change its text", &mut w, |w| {
        let id = w.stored().iter().find(|i| i["type"] == "linear").unwrap()["id"].as_str().unwrap().to_owned();
        let at = w.on_text(&id);
        w.double_click(at);
        w.say(Some("<> REF"));
        let text = w.sheet().item(&id).unwrap().text.clone();
        assert!(text.contains("REF"), "{text}");
        text
    });
    s.step("select, Delete, then Undo and Redo three steps by keyboard", &mut w, |w| {
        let id = w.stored().iter().find(|i| i["type"] == "leader_note").unwrap()["id"].as_str().unwrap().to_owned();
        let n = w.stored().len();
        let at = w.on_text(&id);
        w.click(at);
        assert_eq!(w.app().canvas.selection.as_ref(), Some(&id));
        w.key(Modifiers::NONE, Key::Delete);
        let gone = w.desk(|d| d.session.doc.drawing.clone());
        assert_eq!(gone.sheets[0].items.len(), n - 1);
        for _ in 0..3 {
            w.key(CTRL, Key::Z);
        }
        assert!(w.sheet().item(&id).is_some());
        for _ in 0..3 {
            w.key(CTRL, Key::Y);
        }
        let again = w.desk(|d| d.session.doc.drawing.clone());
        assert!(again.sheets[0].items == gone.sheets[0].items && again.title == gone.title);
        String::new()
    });

    s.section = "4 Menus and forms";
    s.step("form: add_note", &mut w, |w| {
        w.form("add_note", &[("text", "FROM A FORM"), ("x", "60"), ("y", "40")]).unwrap();
        assert_eq!(w.added()["text"], "FROM A FORM");
        String::new()
    });
    s.step("form: add_view", &mut w, |w| {
        let n = w.sheet().views.len();
        w.form("add_view", &[("direction", "iso"), ("x", "470"), ("y", "330"), ("scale", "1")]).unwrap();
        assert_eq!(w.sheet().views.len(), n + 1);
        String::new()
    });
    s.step("general notes: text typed, OK pressed", &mut w, |w| {
        w.menu("Notes and symbols");
        w.push("Set general notes");
        w.say(Some("BREAK ALL EDGES"));
        let notes = w.stored().into_iter().find(|i| i["id"] == "notes").expect("the general notes");
        assert!(notes["text"].as_str().unwrap().contains("BREAK ALL EDGES"));
        String::new()
    });
    s.step("form: add_revision", &mut w, |w| {
        w.form("add_revision", &[("rev", "A"), ("description", "FIRST ISSUE")]).unwrap();
        assert_eq!(w.desk(|d| d.session.doc.drawing.revisions.len()), 1);
        String::new()
    });
    s.step("form: add_sheet", &mut w, |w| {
        w.form("add_sheet", &[("size", "A3")]).unwrap();
        assert_eq!(w.app().state.sheet_ids.len(), 2);
        String::new()
    });
    s.step("form: list_items", &mut w, |w| {
        let n = w.stored().len();
        let found = w.form("list_items", &[]).unwrap();
        assert!(!found.is_empty());
        format!("{n} items")
    });
    s.step("form: check_coverage", &mut w, |w| {
        assert!(!w.form("check_coverage", &[]).unwrap().is_empty());
        String::new()
    });
    s.step("a required field left empty: what is needed is said", &mut w, |w| w.form("add_note", &[("x", "10"), ("y", "10")]).unwrap_err());
    s.step("a wrong value: what to fix is said", &mut w, |w| w.form("set_view", &[("view", "V1"), ("scale", "-3")]).unwrap_err());
    s.step("title block: a field typed in, OK pressed", &mut w, |w| {
        w.menu("Sheet");
        w.push("Set title block");
        let Some(Ask::Fields(fields)) = w.app().questions.front().map(|q| &q.ask) else { panic!("the fields are asked") };
        let field = fields.iter().find(|f| f.id == "title").unwrap();
        let label = field.label.clone();
        w.h.query_all_by_label(&label).find(|n| n.accesskit_node().role() == egui::accesskit::Role::TextInput).unwrap().focus();
        w.settle();
        w.h.event(Event::Text("TYPED TITLE FIELD".into()));
        w.settle();
        w.h.run_steps(10); // the list of fields finds its height over some pictures
        w.push("OK");
        let title = w.desk(|d| d.session.doc.drawing.title["title"].clone());
        assert!(title.as_str().unwrap().contains("TYPED TITLE FIELD"), "{title}");
        title.to_string()
    });
    s.step("change sheet size and standard; the sheet redraws", &mut w, |w| {
        for size in ["A4", "A2", "C"] {
            w.form("set_sheet_size", &[("size", size)]).unwrap();
            assert_eq!(w.sheet_size(), size);
        }
        for standard in ["ISO", "ASME"] {
            w.form("set_standard", &[("standard", standard)]).unwrap();
            assert_eq!(w.desk(|d| format!("{:?}", d.session.doc.drawing.style.standard)).to_uppercase(), standard);
        }
        w.form("set_sheet_size", &[("size", "A2")]).unwrap();
        "A4, A2, ANSI C, ISO and back".into()
    });
    s.step("second sheet: there and back", &mut w, |w| {
        let first = w.sheet().id.clone();
        w.push("View");
        w.push("Next sheet");
        assert_ne!(w.sheet().id, first);
        w.push("View");
        w.push("Next sheet");
        assert_eq!(w.sheet().id, first);
        String::new()
    });

    s.section = "5 Check";
    s.step("Check drawing lists what it found", &mut w, |w| {
        w.push("Check drawing");
        assert!(!w.app().found.is_empty());
        format!("{} lines, first: {}", w.app().found.len(), w.app().found[0].text)
    });
    s.step("a finding is clicked: its item is marked", &mut w, |w| {
        let found = w.app().found.iter().find(|f| f.item.is_some()).map(|f| (f.text.clone(), f.item.clone()));
        let Some((text, item)) = found else { return "no finding has an item".into() };
        w.push(&text);
        assert_eq!(w.app().canvas.selection, item);
        text
    });
    s.step("what is not dimensioned yet is listed", &mut w, |w| {
        let texts: Vec<_> = w.app().found.iter().map(|f| f.text.clone()).collect();
        assert!(texts.iter().any(|t| t.starts_with("NOT DIMENSIONED") || t.contains("Every recognised feature")), "{texts:?}");
        format!("{} features still to dimension", texts.iter().filter(|t| t.starts_with("NOT DIMENSIONED")).count())
    });

    s.section = "6 Navigation";
    s.step("wheel zoom, right-drag pan, F to fit", &mut w, |w| {
        w.push("Fit");
        let mark = [100.0, 100.0];
        let fitted = w.on_screen(mark);
        let centre = w.app().canvas.corner + w.app().canvas.size / 2.0;
        w.h.event(Event::PointerMoved(centre));
        for _ in 0..6 {
            w.h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, 1.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::NONE });
            w.settle();
        }
        let zoomed = w.on_screen(mark);
        assert!(zoomed.distance(fitted) > 5.0, "the wheel zooms");
        let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
        w.h.event(press(centre, true));
        w.settle();
        w.h.event(Event::PointerMoved(centre + vec2(60.0, 40.0)));
        w.settle();
        w.h.event(press(centre + vec2(60.0, 40.0), false));
        w.settle();
        let moved = w.on_screen(mark) - zoomed;
        assert!((moved - vec2(60.0, 40.0)).length() < 1.0, "right-drag pans: {moved:?}");
        w.key(Modifiers::NONE, Key::F);
        assert!(w.on_screen(mark).distance(fitted) < 0.5, "F fits the sheet again");
        String::new()
    });

    s.section = "7 Stop and pick up again";
    s.step("save, close the window, start again, open the file", &mut w, |w| {
        w.files.0.borrow_mut().1 = Some(saved.clone());
        w.key(CTRL, Key::S);
        assert!(saved.is_file() && !w.app().state.dirty && w.app().title == "Dimension - click_test.dsd");
        let before = w.desk(|d| d.session.doc.drawing.clone());
        let fresh = empty([1500.0, 950.0]);
        // The old window goes, its folder with the drawing stays.
        w.h = fresh.h;
        w.files = fresh.files;
        w.files.0.borrow_mut().1 = Some(saved.clone());
        w.key(CTRL, Key::O);
        let after = w.desk(|d| d.session.doc.drawing.clone());
        assert!(after.sheets == before.sheets && after.title == before.title && after.revisions == before.revisions);
        format!("{} items and {} views came back", after.sheets[0].items.len(), after.sheets[0].views.len())
    });
    s.step("add more dimensions and save with Ctrl+S", &mut w, |w| {
        let n = w.stored().len();
        w.push("Diameter");
        for circle in circles(w).into_iter().skip(1).take(2) {
            w.click(along(&circle, 0.3));
        }
        w.push("Select");
        assert!(w.stored().len() > n && w.app().state.dirty, "{}", w.status());
        w.key(CTRL, Key::S);
        assert!(!w.app().state.dirty);
        format!("{} more", w.stored().len() - n)
    });

    s.section = "7b Review marks";
    marking(&mut s, &mut w, &saved);

    s.section = "8 Export";
    s.step("export PDF, PNG, SVG and DXF", &mut w, |w| {
        let mut sizes = vec![];
        for ending in ["pdf", "png", "svg", "dxf"] {
            w.files.0.borrow_mut().1 = Some(w.folder.join(&format!("out.{ending}")));
            w.key(CTRL, Key::E);
            assert!(w.question().is_empty(), "{}", w.question());
            let written: Vec<_> = std::fs::read_dir(saved.parent().unwrap()).unwrap().map(|f| f.unwrap()).filter(|f| f.file_name().to_string_lossy().starts_with("out") && f.file_name().to_string_lossy().ends_with(ending)).collect();
            assert!(!written.is_empty() && written.iter().all(|f| f.metadata().unwrap().len() > 800), "{ending}");
            sizes.push(format!("{ending} {} KB", written.iter().map(|f| f.metadata().unwrap().len()).sum::<u64>() / 1024));
        }
        sizes.join(", ")
    });

    s.section = "9 Help";
    s.step("F1, F2 and F3 open the three guides", &mut w, |w| {
        let mut titles = vec![];
        for key in [Key::F1, Key::F2, Key::F3] {
            w.key(Modifiers::NONE, key);
            titles.push(w.app().guide.take().expect("a guide").title);
            w.settle();
        }
        assert_eq!(titles, ["Dimension - User guide", "Dimension - Dimensioning guide", "Dimension - Standards quick reference"]);
        titles.join(" | ")
    });

    s.section = "10 Misuse";
    s.step("resize very small, then large", &mut w, |w| {
        w.h.set_size(vec2(320.0, 240.0));
        w.settle();
        w.h.set_size(vec2(1920.0, 1040.0));
        w.settle();
        w.push("Fit");
        assert!(w.app().canvas.size.x > 600.0);
        w.h.set_size(vec2(1500.0, 950.0));
        w.settle();
        String::new()
    });
    s.step("double-click tools, click empty space, switch tools mid-way", &mut w, |w| {
        let before = w.stored();
        let names = ["Dimension", "Between", "Diameter", "Radius", "Angle", "Hole callout", "Leader note", "Datum", "Finish", "Arc length", "Section view"];
        for name in names {
            w.push(name);
            w.push(name);
            w.click([6.0, 6.0]);
            w.push("Radius");
        }
        w.push("Select");
        assert_eq!(w.stored(), before);
        format!("{} tools", names.len())
    });
    s.step("open a file that is not a drawing: refused, the open one stays", &mut w, |w| {
        let bad = w.folder.join("not_a_drawing.dsd");
        std::fs::write(&bad, "# just some notes\nnot a drawing\n").unwrap();
        w.key(CTRL, Key::S);
        let before = w.stored();
        w.app().open_path(&bad);
        w.settle();
        let said = w.question();
        assert!(!said.is_empty());
        w.push("OK");
        assert!(w.app().state.path.as_ref() == Some(&saved) && w.stored() == before);
        said
    });
    s.step("import an assembly (30 bodies) and place a balloon", &mut w, |_| {
        let mut w = empty([1300.0, 850.0]);
        let assembly = w.folder.join("assembly.step");
        std::fs::copy(models.join("click_assembly.step"), &assembly).unwrap();
        let started = std::time::Instant::now();
        w.app().import(&assembly);
        w.settle();
        let took = started.elapsed().as_secs_f64();
        assert!(w.question().is_empty() && w.sheet().views.len() >= 3, "{}", w.question());
        w.push("Balloon");
        let at = middle(&w.sheet().views[0]);
        w.click(at);
        w.say(None);
        assert_eq!(w.count("balloon"), 1, "{}", w.status());
        format!("{took:.1} s, balloon {}", w.added()["number"])
    });

    let failed: Vec<_> = s.rows.iter().filter(|r| r.2.is_err()).map(|r| r.1).collect();
    println!("{} of {} steps passed", s.rows.len() - failed.len(), s.rows.len());
    assert!(failed.is_empty(), "failed: {failed:#?}");
}

/// Section 7b: the review marks, and what the agent does meanwhile.
fn marking(s: &mut Steps, w: &mut Window, saved: &std::path::Path) {
    s.step("the four note tools side by side: one at a time; Ctrl+M is the box", w, |w| {
        w.push("Fit");
        let names = ["Mark box", "Mark circle", "Mark item", "Review notes"];
        let places: Vec<_> = names.iter().map(|n| w.h.get_by_label(n).rect()).collect();
        assert!(places.windows(2).all(|p| (p[0].right() - p[1].left()).abs() < 1.0 && p[0].top() == p[1].top()));
        for (name, tool) in [("Mark circle", Some(MarkTool::Circle)), ("Mark item", Some(MarkTool::Item)), ("Mark item", None)] {
            w.push(name);
            assert_eq!(w.app().canvas.marking(), tool);
        }
        assert!(w.app().shown(Dock::Review));
        w.push("Review notes");
        assert!(!w.app().shown(Dock::Review));
        w.push("Review notes");
        w.key(CTRL, Key::M);
        assert!(w.app().shown(Dock::Review) && w.app().canvas.marking() == Some(MarkTool::Box));
        String::new()
    });
    s.step("Mark box, left to right: takes what is inside; the note opens beside it; Ctrl+Enter keeps it", w, |w| {
        let (id, _, whole) = w.lone_dim();
        let whole = box_grow(whole, 2.0);
        w.app().canvas.show_box(box_grow(whole, 25.0));
        w.settle();
        let before = w.stored();
        let (a, b) = ([whole[0], whole[1]], [whole[2], whole[3]]);
        w.pull(a, b, Modifiers::NONE);
        assert!(w.status().contains("inside only"), "{}", w.status());
        w.let_go(b, Modifiers::NONE);
        let mark = w.pending();
        assert!(mark.kind == Kind::Box && mark.shape.unwrap().1 == Rule::Window && mark.items.contains(&id), "{mark:?}");
        assert!(w.stored() == before && w.numbers().is_empty(), "nothing is stored before the note");
        let note = w.h.get_by_label("Cancel").rect();
        let (left, right) = (w.on_screen([whole[0], whole[3]]).x, w.on_screen(b).x);
        assert!(note.left() >= right || note.right() <= left, "the note stands beside the box");
        w.h.event(Event::Text("Move this one further out".into()));
        w.key(CTRL, Key::Enter);
        let kept = w.mark(1);
        assert!(w.app().note().is_none() && kept.note == "Move this one further out" && kept.shape == mark.shape && kept.items == mark.items);
        let tag = w.app().canvas.mark_rows()[0].tag;
        assert!(!mark.shape.unwrap().0.contains(tag), "the tag is outside the box");
        format!("round {id}: {}", mark.items.join(", "))
    });
    s.step("handles: a side, a corner and the inside; one undo step each", w, |w| {
        let mark = w.mark(1);
        assert_eq!(w.app().canvas.selected_shape().and_then(|m| m.0), Some(1), "the new mark is chosen");
        let [x0, y0, x1, y1] = mark.bounds.unwrap();
        let sizes = |w: &mut Window| w.mark(1).bounds.unwrap();
        w.drag([x1, (y0 + y1) / 2.0], [x1 + 12.0, (y0 + y1) / 2.0]);
        assert!(near(sizes(w)[2], x1 + 12.0) && sizes(w)[0] == x0 && w.mark(1).note == mark.note);
        w.undo_brings_back(&mark);
        w.app().go_to_mark(1, false);
        w.drag([x0, y0], [x0 + 6.0, y0 + 3.0]);
        let smaller = w.mark(1);
        assert!(near(sizes(w)[0], x0 + 6.0) && near(sizes(w)[1], y0 + 3.0) && smaller.items != mark.items, "its items are found again");
        w.undo_brings_back(&mark);
        w.app().go_to_mark(1, false);
        let inside = [x0 + (x1 - x0) * 0.25, y0 + (y1 - y0) * 0.75];
        w.drag(inside, [inside[0] + 15.0, inside[1] - 8.0]);
        assert!(near(sizes(w)[0], x0 + 15.0) && near(sizes(w)[3], y1 - 8.0) && near(sizes(w)[2] - sizes(w)[0], x1 - x0) && w.app().note().is_none());
        w.undo_brings_back(&mark);
        format!("{} items, {} after the corner", mark.items.len(), smaller.items.len())
    });
    s.step("Mark box, right to left: takes what it touches; Alt swaps; Esc drops the mark", w, |w| {
        let (id, number, _) = w.lone_dim();
        let [x0, y0, x1, y1] = box_grow(number, 1.5);
        w.push("Fit");
        w.click([5.0, 5.0]);
        assert!(w.app().canvas.selected_shape().is_none(), "empty paper lets go of the mark");
        w.pull([x1, y1], [x0, y0], Modifiers::NONE);
        assert!(w.status().contains("everything touched"));
        w.h.event(Event::ModifiersChanged(ALT));
        w.settle();
        assert!(w.status().contains("inside only"), "Alt swaps the rule while dragging");
        w.h.event(Event::ModifiersChanged(Modifiers::NONE));
        w.settle();
        assert!(w.status().contains("everything touched"));
        w.let_go([x0, y0], Modifiers::NONE);
        let takes = |w: &mut Window| {
            let mark = w.pending();
            w.key(Modifiers::NONE, Key::Escape);
            assert!(w.app().note().is_none() && w.app().canvas.pending.is_none());
            (mark.shape.unwrap().1, mark.items.contains(&id))
        };
        assert_eq!(takes(w), (Rule::Crossing, true));
        w.drag([x0, y0], [x1, y1]);
        assert_eq!(takes(w), (Rule::Window, false), "its lines run outside the box");
        w.drag_with([x0, y0], [x1, y1], ALT);
        assert_eq!(takes(w), (Rule::Crossing, true));
        assert_eq!(w.numbers(), [1]);
        format!("across the number of {id}")
    });
    s.step("Mark circle: from the centre; Alt takes what it touches; a handle resizes it with the note open", w, |w| {
        w.push("Mark circle");
        let (id, number, _) = w.lone_dim();
        let centre = g::box_center(number);
        let r = g::box_poly(number).iter().map(|q| dist(centre, *q)).fold(0.0, f64::max) + 1.5;
        w.drag(centre, [centre[0] + r, centre[1]]);
        let mark = w.pending();
        let Some((Shape::Circle { centre: c, radius: found }, Rule::Window)) = mark.shape else { panic!("{mark:?}") };
        assert!(dist(c, centre) < 0.05 && near(found, r) && !mark.items.contains(&id));
        w.key(Modifiers::NONE, Key::Escape);
        w.drag_with(centre, [centre[0], centre[1] + r], ALT);
        let mark = w.pending();
        assert!(mark.kind == Kind::Circle && mark.shape.unwrap().1 == Rule::Crossing && mark.items.contains(&id));
        w.h.event(Event::Text("And this".into()));
        w.settle();
        w.drag([centre[0] + r, centre[1]], [centre[0] + r + 6.0, centre[1]]);
        let Some((Shape::Circle { centre: c, radius: wider }, _)) = w.pending().shape else { panic!("a circle still") };
        assert!(dist(c, centre) < 0.05 && near(wider, r + 6.0) && w.app().note().is_some_and(|n| n.text == "And this"));
        w.key(Modifiers::NONE, Key::Escape);
        assert!(w.app().note().is_none() && w.numbers() == [1]);
        format!("on {id}, radius {r:.1} then {wider:.1}")
    });
    s.step("Mark item: click one, Shift-click another, type, press OK", w, |w| {
        w.push("Mark item");
        w.push("Fit");
        let ids = w.lettered()[1..3].to_vec();
        let at = |w: &mut Window, id: &String| g::box_center(w.sheet().boxes[id]);
        let p = at(w, &ids[0]);
        w.click(p);
        assert_eq!(w.pending().items, ids[..1]);
        let p = at(w, &ids[1]);
        w.drag_with(p, p, Modifiers::SHIFT);
        assert_eq!(w.pending().items, ids);
        w.h.event(Event::Text("These two disagree".into()));
        w.settle();
        w.push("OK");
        assert!(w.numbers() == [1, 2] && w.mark(2).kind == Kind::Items && w.mark(2).items == ids && w.mark(2).note == "These two disagree");
        ids.join(", ")
    });
    s.step("empty paper does nothing, a drag moves nothing, Esc drops a mark", w, |w| {
        let before = w.stored();
        w.click([5.0, 5.0]);
        assert!(w.app().note().is_none() && w.app().canvas.pending.is_none());
        let id = w.lettered().remove(3);
        let at = g::box_center(w.sheet().boxes[&id]);
        w.drag(at, [at[0] + 30.0, at[1] + 22.0]);
        assert!(w.stored() == before && w.pending().items == [id]);
        w.h.event(Event::Text("never mind".into()));
        w.key(Modifiers::NONE, Key::Escape);
        assert!(w.app().note().is_none() && w.numbers() == [1, 2]);
        w.double_click(at);
        assert!(w.question().is_empty() && w.stored() == before, "no text is asked for while marking up");
        if w.app().note().is_some() {
            w.key(Modifiers::NONE, Key::Escape);
        }
        assert_eq!(w.numbers(), [1, 2]);
        String::new()
    });
    s.step("save; the agent answers one mark and asks about the other; the window reads it by itself", w, |w| {
        w.key(CTRL, Key::S);
        assert!(!w.app().state.dirty && std::fs::read_to_string(saved).unwrap().contains("markups:"));
        let mut desk = Desk::new(kit().unwrap());
        desk.open(&saved.to_string_lossy()).unwrap();
        let listing = desk.run("list_markups", json!({})).unwrap();
        assert!(listing["open"] == 2 && listing["marks"][0]["items"][0]["text"].is_string(), "{listing:?}");
        desk.run("reply_markup", json!({"number": 1, "text": "Moved 6 mm further from the outline."})).unwrap();
        desk.run("ask_markup", json!({"number": 2, "question": "Which of the two is the right value?"})).unwrap();
        desk.run("save_drawing", json!({})).unwrap();
        let place = (w.app().canvas.zoom, w.app().canvas.origin);
        w.until("read again", |app| app.state.marks[0].status == Status::Done);
        assert!(w.mark(2).status == Status::Question && (w.app().canvas.zoom, w.app().canvas.origin) == place && !w.app().state.dirty);
        assert!(w.sees_part("AI:  Moved 6 mm") && w.sees_part("AI asks:  Which of the two"));
        w.status()
    });
    s.step("double-click the amber tag, type the answer: the mark is open again", w, |w| {
        let tag = w.app().canvas.mark_rows().iter().find(|r| r.number == 2).unwrap().tag;
        w.double_click(tag);
        assert!(w.app().note().is_some() && w.sees_part("Which of the two"));
        w.h.event(Event::Text("The larger one".into()));
        w.key(CTRL, Key::Enter);
        let mark = w.mark(2);
        assert!(mark.status == Status::Open && mark.thread.last().is_some_and(|e| e.who == Who::User && e.text == "The larger one"));
        String::new()
    });
    s.step("Review notes: click a row, Clear done, undo and redo", w, |w| {
        (w.app().canvas.zoom, w.app().canvas.origin) = (8.0, [0.0, 40.0]);
        w.settle();
        let row = crate::review::row_text(&w.mark(1));
        let label = w.h.query_all_by_label_contains(row.lines().next().unwrap()).next().unwrap().accesskit_node().label().unwrap();
        w.push(&label);
        assert_eq!(w.app().canvas.focus, Some(1));
        let b = w.mark(1).bounds.unwrap();
        assert!(w.app().canvas.sees(b), "it is brought into view");
        w.push("Clear done");
        assert_eq!(w.numbers(), [2]);
        w.key(CTRL, Key::Z);
        assert_eq!(w.numbers(), [1, 2]);
        w.key(CTRL, Key::Y);
        assert_eq!(w.numbers(), [2]);
        String::new()
    });
    s.step("Esc ends marking up; an export shows no marks, a proof does", w, |w| {
        w.key(Modifiers::NONE, Key::Escape);
        assert!(w.app().canvas.marking().is_none());
        w.push("Fit");
        assert_eq!(w.app().canvas.mark_rows().len(), 1, "the marks stay on show");
        let (plain, proof) = (w.folder.join("plain.svg"), w.folder.join("proof.svg"));
        w.files.0.borrow_mut().1 = Some(plain);
        w.key(CTRL, Key::E);
        let to = proof.to_string_lossy().into_owned();
        w.desk(move |d| d.run("export_drawing", json!({"path": to, "markups": true})).unwrap());
        let shows = |name: &str| std::fs::read_dir(saved.parent().unwrap()).unwrap().map(|f| f.unwrap()).filter(|f| f.file_name().to_string_lossy().starts_with(name)).map(|f| std::fs::read_to_string(f.path()).unwrap().contains("MARKUP")).collect::<Vec<_>>();
        assert!(!shows("plain").is_empty() && !shows("plain").contains(&true) && shows("proof").contains(&true));
        w.key(CTRL, Key::S);
        assert!(!w.app().state.dirty);
        String::new()
    });
    s.step("open a drawing whose STEP file is missing", w, |w| {
        let lost = w.folder.join("lost_model.dsd");
        std::fs::write(&lost, std::fs::read_to_string(saved).unwrap().replace("shaft.step", "not-there.step")).unwrap();
        let mut other = empty([1000.0, 700.0]);
        other.app().open_path(&lost);
        other.settle();
        let said = other.question();
        assert!(said.contains("not-there.step"), "{said}");
        said
    });
    s.step("new drawing and close with unsaved changes both ask; Cancel keeps the work", w, |w| {
        w.adds("note", "Note", |w| {
            w.click([40.0, 40.0]);
            w.say(Some("UNSAVED"));
        });
        w.push("Select");
        w.key(CTRL, Key::N);
        assert_eq!(w.question(), "Save changes before starting a new drawing?");
        w.push("Cancel");
        w.h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        w.settle();
        assert_eq!(w.question(), "Save changes before closing?");
        w.push("Cancel");
        assert!(!w.app().leaving && w.app().state.dirty);
        String::new()
    });
}
