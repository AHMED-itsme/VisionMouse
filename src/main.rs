#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod capture;
mod directshow;
mod gesture;
mod input;
mod vision;

fn main() -> eframe::Result {
    let logo = app::logo();
    let icon = eframe::egui::IconData {
        width: logo.width(),
        height: logo.height(),
        rgba: logo.into_raw(),
    };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([940., 700.])
            .with_min_inner_size([690., 520.])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "VisionMouse",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
