pub mod core;
pub mod ui;

use crate::ui::app::GrubThemeApp;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("GRUB Theme Studio")
            .with_inner_size([1280.0, 780.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "GRUB Theme Studio",
        options,
        Box::new(|cc| Ok(Box::new(GrubThemeApp::new(cc)))),
    )
}
