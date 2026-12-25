//! Dimension: the program with its window. `Dimension [FILE] [--review]`

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dimension_document::{Kit, Result, paths};
use dimension_geom::project::{EXACT_TIMEOUT, ExactHelper, hlr_worker};
use dimension_sheet::DataFolder;
use dimension_splash::Splash;
use dimension_tools::presence::call_window;
use dimension_window::app::{App, WindowsFiles};
use dimension_window::books::icon;
use eframe::egui;
#[cfg(windows)]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

fn main() -> ExitCode {
    let words: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if let [mode, brep, out, spec] = &words[..]
        && mode == Path::new("hlr")
    {
        return hidden_lines(brep, out, &spec.to_string_lossy());
    }
    let file = words.iter().find(|w| !w.to_string_lossy().starts_with('-')).cloned();
    if let Some(file) = file.as_ref().filter(|f| paths::ending(f) == "dsd" && f.is_file())
        && call_window(file)
    {
        return ExitCode::SUCCESS; // a window has this drawing open already: it was asked to come to the front
    }
    let review = words.iter().any(|w| w == Path::new("--review"));
    // From the installer: the AI assistant the person has chosen must be connected by hand.
    let connect = words.iter().find_map(|w| w.to_str()?.strip_prefix("--connect=")?.parse().ok());
    let splash = Splash::open(env!("CARGO_PKG_VERSION"), "Starting");
    match show(file, review, connect, splash.clone()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            splash.close();
            rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("Dimension").set_description(format!("The window could not be opened: {why}")).show();
            ExitCode::FAILURE
        }
    }
}

/// The window with the start screen before it: that goes when the window has something to show, and then the window comes.
struct Opening {
    app: App,
    splash: Option<Splash>,
    pictures: u32,
}

impl eframe::App for Opening {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
        // The first picture is on the screen when the second is asked for.
        self.pictures = self.pictures.saturating_add(1);
        if self.pictures == 2
            && let Some(splash) = self.splash.take()
        {
            splash.close();
        } else if self.splash.is_some() {
            ui.ctx().request_repaint();
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.app.raw_input_hook(ctx, input);
    }
}

fn show(file: Option<PathBuf>, review: bool, connect: Option<u32>, splash: Splash) -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id("Mini-Puft.Dimension")
        .with_title("Dimension")
        .with_inner_size([1500.0, 950.0])
        // Small enough for the narrow zones of a Windows snap layout.
        .with_min_inner_size([480.0, 320.0]);
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Wgpu, wgpu_options: dimension_window::graphics::configuration(), ..eframe::NativeOptions::default() };
    eframe::run_native(
        "Dimension",
        options,
        Box::new(move |cc| {
            #[cfg(windows)]
            if let Ok(RawWindowHandle::Win32(own)) = cc.window_handle().map(|handle| handle.as_raw()) {
                splash.hold(own.hwnd.get());
            }
            splash.say(0.5, "Loading the tools and the rules");
            let mut app = App::new(&cc.egui_ctx, kit, Box::new(WindowsFiles));
            if let Some(name) = file.as_deref().and_then(Path::file_name) {
                splash.say(0.75, &format!("Opening {}", name.to_string_lossy()));
            }
            app.started_with(file.as_deref(), review);
            if let Some(chosen) = connect {
                app.connect(chosen);
            }
            splash.say(0.9, "Drawing the window");
            Ok(Box::new(Opening { app, splash: Some(splash), pictures: 0 }))
        }),
    )
}

/// The program's data. Exact views of large models are worked out by this same program, started a second time with `hlr`:
/// in a process of its own a view that takes too long can be stopped.
fn kit() -> Result<Arc<Kit>> {
    let helper = std::env::current_exe().ok().map(|own| ExactHelper::new(own, ["hlr"]));
    Kit::load(DataFolder::find()?, helper)
}

/// The helper process: see [`kit`]. It answers through a file; its exit code says whether there is one.
fn hidden_lines(brep: &Path, out: &Path, spec: &str) -> ExitCode {
    // The window stops it when the time is up. Should the window be closed before that, nobody listens to its output any
    // more, and it ends by itself.
    std::thread::spawn(|| {
        let start = Instant::now();
        while start.elapsed().as_secs_f64() < EXACT_TIMEOUT + 5.0 && std::io::stdout().write_all(b".\n").is_ok() {
            std::thread::sleep(Duration::from_millis(500));
        }
        std::process::exit(1);
    });
    if hlr_worker(brep, out, spec).is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
