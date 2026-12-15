//! BaroWeather for macOS. Shares the pressure rules, units and weather codes
//! with the Android app through `../core` (unchanged).

mod app;
mod draw;
mod extras;
mod fmt;
mod history;
mod mapgrid;
mod maps;
mod model;
mod net;
mod store;
mod tempgraph;
mod theme;

fn main() -> eframe::Result {
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("BaroWeather")
        .with_inner_size(if std::env::var_os("BAROWEATHER_SCREENSHOT").is_some() { [1320.0, 880.0] } else { [1280.0, 860.0] })
        .with_min_inner_size([760.0, 560.0]);
    if let Ok(i) = image::load_from_memory(include_bytes!("../assets/icon_256.png")) {
        let i = i.to_rgba8();
        viewport = viewport.with_icon(std::sync::Arc::new(eframe::egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }));
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("BaroWeather", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
