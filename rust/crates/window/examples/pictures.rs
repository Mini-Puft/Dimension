//! Pictures of the window without opening one: `pictures DRAWING.dsd FOLDER [--software]`
//!
//! The same drawing at several sizes, a box and a circle being dragged, a note being typed, the panel, forms and questions.
//! With `--software` everything is drawn by the processor, as on a computer without a graphics card.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use dimension_document::marks::{Status, Who, layout_extents};
use dimension_document::{Kit, MarkEdit};
use dimension_geom::geom2d::{self as g, Pt};
use dimension_sheet::DataFolder;
use dimension_window::app::{App, Chooser, FileQuestion};
use dimension_window::desk::Desk;
use dimension_window::review::MarkTool;
use dimension_window::toolbar::Command;
use eframe::egui::{self, Event, Modifiers, PointerButton};
use eframe::egui_wgpu;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

struct Nothing;

impl Chooser for Nothing {
    fn choose(&mut self, _: &egui::Context, _: &FileQuestion) -> Receiver<Option<PathBuf>> {
        channel().1
    }
}

struct Shot {
    h: Harness<'static, App>,
    folder: PathBuf,
}

/// The graphics card the window itself would use, rather than the processor.
fn hardware() -> egui_wgpu::WgpuSetup {
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.native_adapter_selector = Some(Arc::new(|adapters, _| {
        let discrete = adapters.iter().find(|a| a.get_info().device_type == egui_wgpu::wgpu::DeviceType::DiscreteGpu);
        discrete.or(adapters.first()).cloned().ok_or_else(|| "no graphics adapter".to_owned())
    }));
    egui_wgpu::WgpuSetup::CreateNew(setup)
}

impl Shot {
    fn new(drawing: &Path, folder: &Path, size: [f32; 2], scale: f32) -> Self {
        let builder = Harness::builder().with_size(size).with_pixels_per_point(scale).with_step_dt(1.0 / 60.0).with_theme(egui::Theme::Light).with_os(egui::os::OperatingSystem::Windows).allow_missing_glyphs();
        let builder = if std::env::args().any(|a| a == "--software") { builder.wgpu() } else { builder.wgpu_setup(hardware()) };
        let mut h = builder.build_eframe(|cc| {
            let mut app = App::new(&cc.egui_ctx, || Kit::load(DataFolder::find()?, None), Box::new(Nothing));
            // Every job is done before the next picture.
            app.patience = Duration::from_secs(100);
            app
        });
        h.run_steps(2);
        h.state_mut().open_path(drawing);
        let mut out = Self { h, folder: folder.to_owned() };
        out.settle();
        // A drawing may have something to say when it is opened: its model changed.
        if let Some(ok) = out.h.query_by_label("OK") {
            ok.click();
        }
        out.settle();
        out
    }

    fn settle(&mut self) {
        self.h.run_steps(6);
    }

    fn save(&mut self, name: &str) {
        self.settle();
        let picture = self.h.render().expect("a picture");
        picture.save(self.folder.join(name)).expect("the picture is written");
        println!("{name}: {} x {}", picture.width(), picture.height());
    }

    /// Something of the drawing itself, or done to it.
    fn desk<T: Send + 'static>(&mut self, job: impl FnOnce(&mut Desk) -> T + Send + 'static) -> T {
        let (sender, receiver) = channel();
        self.h.state_mut().work(job, move |_, found| sender.send(found).expect("this waits for it"));
        receiver.recv().expect("done")
    }

    fn command(&mut self, command: Command) {
        let ctx = self.h.ctx.clone();
        self.h.state_mut().command(&ctx, command);
        self.settle();
    }

    fn at(&self, p: Pt) -> egui::Pos2 {
        let canvas = &self.h.state().canvas;
        canvas.corner + canvas.to_canvas(p).to_vec2()
    }

    fn drag(&mut self, from: Pt, to: Pt, release: bool) {
        self.h.run_steps(35);
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.h.event(Event::PointerMoved(self.at(from)));
        self.h.event(button(self.at(from), true));
        for k in [0.4, 1.0] {
            self.h.event(Event::PointerMoved(self.at(g::lerp(from, to, k))));
        }
        if release {
            self.h.event(button(self.at(to), false));
        }
        self.settle();
    }
}

// One window for one drawing: each is closed before the next is opened, or that would send the person to the first.
fn main() {
    let words: Vec<_> = std::env::args().skip(1).filter(|a| !a.starts_with("--")).collect();
    let [drawing, folder] = &words[..] else { panic!("pictures DRAWING.dsd FOLDER [--software]") };
    let (drawing, folder) = (Path::new(drawing), Path::new(folder));
    std::fs::create_dir_all(folder).expect("the folder for the pictures");
    for size in [[1400.0, 900.0], [1000.0, 700.0], [640.0, 500.0], [480.0, 320.0]] {
        let mut shot = Shot::new(drawing, folder, size, 1.0);
        shot.save(&format!("window_{}x{}.png", size[0], size[1]));
    }
    let mut shot = Shot::new(drawing, folder, [1000.0, 700.0], 2.0);
    shot.save("window_1000x700_at_200_percent.png");

    drop(shot);
    let mut shot = Shot::new(drawing, folder, [1400.0, 900.0], 1.0);
    let sheet = shot.h.state().canvas.sheet.clone().expect("a sheet");
    let id = sheet.items.iter().find(|i| i.r#type == "linear" && sheet.placed(&i.id).is_some_and(|p| !p.texts.is_empty())).map(|i| i.id.clone()).expect("a dimension");
    let of = id.clone();
    let whole = shot.desk(move |d| layout_extents(&d.session.doc.layout(None).expect("the layout"))[&of].bounds());
    let b = g::box_grow(whole.expect("its extent"), 3.0);
    shot.h.state_mut().mark_with(Some(MarkTool::Box));
    shot.settle();
    shot.drag([b[0], b[3]], [b[2], b[1]], false);
    shot.save("mark_box_window_mid_drag.png");
    drop(shot);
    let mut shot = Shot::new(drawing, folder, [1400.0, 900.0], 1.0);
    shot.h.state_mut().mark_with(Some(MarkTool::Box));
    shot.settle();
    shot.drag([b[2], b[3]], [b[0], b[1]], false);
    shot.save("mark_box_crossing_mid_drag.png");
    drop(shot);
    let mut shot = Shot::new(drawing, folder, [1400.0, 900.0], 1.0);
    shot.h.state_mut().mark_with(Some(MarkTool::Circle));
    shot.settle();
    let centre = g::box_center(b);
    shot.drag(centre, [centre[0] + (b[2] - b[0]) / 2.0 + 3.0, centre[1]], true);
    shot.h.event(Event::Text("Put this dimension on the other side of the view".into()));
    shot.save("mark_circle_with_note.png");
    shot.h.state_mut().note_accepted();
    let dims: Vec<_> = sheet.items.iter().filter(|i| sheet.placed(&i.id).is_some_and(|p| !p.texts.is_empty()) && i.id != id).take(2).map(|i| i.id.clone()).collect();
    shot.desk(move |d| {
        let doc = &mut d.session.doc;
        for (id, note) in dims.into_iter().zip(["Two decimals here", "Move this clear of the other view"]) {
            let mark = doc.mark_for_items(None, &[id], None).expect("a mark");
            doc.add_mark(mark, note).expect("added");
        }
        // What the agent says to them.
        for (number, status, text) in [(2, Status::Question, "Two decimals on every dimension, or only on this one?"), (3, Status::Done, "Moved to the left, 12 mm from the view.")] {
            doc.edit_mark(number, &MarkEdit { status: Some(status.key()), say: Some((Who::Ai, text)), note: None }).expect("answered");
        }
    });
    shot.h.state_mut().go_to_mark(1, false);
    shot.save("marks_and_panel.png");
    shot.h.state_mut().open_mark(2);
    shot.save("note_with_question.png");
    shot.h.state_mut().note_cancelled();
    shot.h.state_mut().mark_with(None);
    shot.command(Command::Check);
    shot.command(Command::ItemsPanel);
    shot.command(Command::ToolsPanel);
    shot.save("panels.png");
    shot.command(Command::ToolsPanel);
    shot.command(Command::Tool("add_gdt_frame"));
    shot.save("form.png");
    drop(shot);
    let mut shot = Shot::new(drawing, folder, [1400.0, 900.0], 1.0);
    shot.command(Command::Tool("set_title_block"));
    shot.save("title_block.png");
    drop(shot);
    let mut shot = Shot::new(drawing, folder, [1400.0, 900.0], 1.0);
    shot.command(Command::LookupFit);
    shot.save("question.png");
    drop(shot);
    let mut shot = Shot::new(drawing, folder, [1400.0, 900.0], 1.0);
    shot.command(Command::Standards);
    shot.save("standards.png");
    drop(shot);
    let mut shot = Shot::new(drawing, folder, [1400.0, 900.0], 1.0);
    shot.command(Command::Guide("dimensioning"));
    shot.save("guide.png");
    for (name, menu) in [("menu_view.png", "View"), ("menu_group.png", "Drawing")] {
        let mut shot = Shot::new(drawing, folder, [1400.0, 900.0], 1.0);
        shot.h.query_all_by_label(menu).next().expect("the menu").click();
        shot.save(name);
    }
}
