//! How fast a drawing is drawn: `frame_times DRAWING.dsd [WIDTHxHEIGHT] [--software] [--twice]`
//!
//! With `--twice` everything is drawn twice as large, as on a screen set to 200 %.
//!
//! Opens the real window for a few seconds without taking the keyboard, pans and zooms over the drawing with the screen's
//! rhythm switched off, prints the times and closes itself.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use dimension_document::Kit;
use dimension_sheet::DataFolder;
use dimension_window::app::{App, Chooser, FileQuestion};
use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};

struct Nothing;

impl Chooser for Nothing {
    fn choose(&mut self, _: &egui::Context, _: &FileQuestion) -> Receiver<Option<PathBuf>> {
        channel().1
    }
}

/// Pictures drawn for each kind of movement.
fn steps() -> usize {
    if software() { 40 } else { 240 }
}

fn software() -> bool {
    std::env::args().any(|a| a == "--software")
}

struct Measure {
    app: App,
    start: Instant,
    drawing: PathBuf,
    count: usize,
    last: Instant,
    kinds: [(&'static str, Vec<f64>); 3],
}

impl eframe::App for Measure {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ms = |since: Instant| since.elapsed().as_secs_f64() * 1000.0;
        match self.count {
            1 => println!("window with its first picture: {:.0} ms", ms(self.start)),
            3 => {
                let t = Instant::now();
                self.app.open_path(&self.drawing);
                println!("reading the drawing: {:.0} ms", ms(t));
            }
            _ => {}
        }
        if self.count == 4 {
            println!("first picture of the drawing, reading included: {:.0} ms", ms(self.last));
        }
        if self.count > 30 {
            let i = self.count - 31;
            let (kind, k) = (i / steps(), i % steps());
            if kind < 3 && k > 3 {
                self.kinds[kind].1.push(ms(self.last));
            }
            let canvas = &mut self.app.canvas;
            match kind {
                0 => {}
                1 => {
                    canvas.zoom = 3.0;
                    canvas.origin = [k as f64 * 0.7, 250.0 + (k as f64 / 20.0).sin() * 40.0];
                }
                2 => {
                    // About the middle of the sheet, from the whole of it to a corner of a view.
                    canvas.zoom = 1.5 * 120_f64.powf(k as f64 / steps() as f64);
                    let half = [f64::from(canvas.size.x) / canvas.zoom / 2.0, f64::from(canvas.size.y) / canvas.zoom / 2.0];
                    canvas.origin = [200.0 - half[0], 150.0 + half[1]];
                }
                _ => {
                    for (name, times) in self.kinds.iter_mut().filter(|k| !k.1.is_empty()) {
                        times.sort_by(f64::total_cmp);
                        let mean = times.iter().sum::<f64>() / times.len() as f64;
                        println!("{name}: {mean:.2} ms on average, half under {:.2}, 95 in 100 under {:.2}, longest {:.2}", times[times.len() / 2], times[times.len() * 95 / 100], times[times.len() - 1]);
                    }
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    self.kinds = Default::default();
                }
            }
        }
        self.last = Instant::now();
        self.count += 1;
        self.app.ui(ui, frame);
        ui.ctx().request_repaint();
    }
}

fn main() -> eframe::Result {
    let start = Instant::now();
    let words: Vec<_> = std::env::args().skip(1).collect();
    let drawing = Path::new(words.first().expect("frame_times DRAWING.dsd [WIDTHxHEIGHT]")).to_owned();
    let size = words.get(1).and_then(|s| s.split_once('x')).and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?])).unwrap_or([1500.0, 950.0]);
    let mut options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_title("Dimension frame times").with_inner_size(size).with_active(false), renderer: eframe::Renderer::Wgpu, wgpu_options: dimension_window::graphics::configuration(), ..Default::default() };
    if software()
        && let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup
    {
        // As on a computer without a graphics card: Windows draws with the processor.
        setup.instance_descriptor.backends = wgpu::Backends::DX12;
        setup.native_adapter_selector = Some(std::sync::Arc::new(|cards, _| cards.iter().find(|a| a.get_info().device_type == wgpu::DeviceType::Cpu).cloned().ok_or_else(|| "no software adapter".to_owned())));
    }
    options.wgpu_options.surface.present_mode = wgpu::PresentMode::AutoNoVsync;
    eframe::run_native(
        "Dimension frame times",
        options,
        Box::new(move |cc| {
            if let Some(state) = &cc.wgpu_render_state {
                let about = state.adapter.get_info();
                println!("{} ({:?})", about.name, about.backend);
            }
            let mut app = App::new(&cc.egui_ctx, || Kit::load(DataFolder::find()?, None), Box::new(Nothing));
            app.patience = Duration::from_secs(100);
            if std::env::args().any(|a| a == "--twice") {
                cc.egui_ctx.set_zoom_factor(2.0);
            }
            Ok(Box::new(Measure { app, start, drawing, count: 0, last: Instant::now(), kinds: [("standing still", vec![]), ("panning", vec![]), ("zooming", vec![])] }))
        }),
    )
}
