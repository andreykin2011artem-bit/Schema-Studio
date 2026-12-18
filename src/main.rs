#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod app;
mod compare;
mod db;
mod ddl;
mod exchange;
mod generate;
mod models;
mod plugins;
mod sqlite;
mod store;
#[cfg(test)]
mod tests;
fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1340., 840.])
            .with_min_inner_size([920., 580.]),
        ..Default::default()
    };
    eframe::run_native(
        concat!("Schema Studio v", env!("CARGO_PKG_VERSION")),
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
