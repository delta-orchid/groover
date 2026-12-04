mod audio;
mod dsp;
mod mix;
mod ui;

use eframe::egui;
use ui::app::GrooverApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 720.0])
            .with_min_inner_size([800.0, 520.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "Groover — Auto DJ Mixer",
        options,
        Box::new(|cc| Ok(Box::new(GrooverApp::new(cc)))),
    )
}
