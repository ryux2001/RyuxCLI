//! Punto de entrada de `cli-rust`.
//! Configura la ventana nativa de `eframe` e inicia `AppState`.

mod app;
mod db;
mod telemetry;
mod terminal;
mod ui;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("cli-rust")
            .with_inner_size([1180.0, 740.0])
            .with_min_inner_size([760.0, 460.0]),
        ..Default::default()
    };

    eframe::run_native(
        "cli-rust",
        native_options,
        Box::new(|cc| Ok(Box::new(app::AppState::new(&cc.egui_ctx)))),
    )
}
