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
use dimension_tools::presence::call_window;
use dimension_window::app::{App, WindowsFiles};
use dimension_window::books::icon;
use eframe::egui;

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
    match show(file, review) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("Dimension").set_description(format!("The window could not be opened: {why}")).show();
            ExitCode::FAILURE
        }
    }
}

fn show(file: Option<PathBuf>, review: bool) -> eframe::Result {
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
            let mut app = App::new(&cc.egui_ctx, kit, Box::new(WindowsFiles));
            app.started_with(file.as_deref(), review);
            Ok(Box::new(app))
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
