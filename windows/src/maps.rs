//! Weather maps (Android 0.5.0 `MapActivity` + `WeatherMapView`), in Web Mercator:
//! - Baro: shaded sea-level pressure, isobars every 4 hPa, H/L centres;
//! - Wind: shaded wind speed with moving streaks (arrows with Reduce motion);
//! - Sat: Himawari-9 infrared or visible picture via NASA GIBS (about 1 h behind);
//! - Rain: RainViewer radar for the last 2 hours, within 3000 km of the place.
//!
//! Baro and Wind load the forecast for the whole view, also after moving or zooming; the
//! service allows about 600 points a minute, so a very large view may fill in two steps.
//! Forecast modes have a time slider over 4 days and Play. Drag or scroll to move, pinch,
//! Ctrl+scroll or double-click to zoom, click a point for its values and a 24 h outlook.
//! Positions are "Mercator degrees": x = longitude, y = Mercator latitude.

use crate::mapgrid::{self, lat_of, merc_y, Batch, Field, LoadError, MapGrid, Store, View, STEP};
use crate::store::Settings;
use crate::theme::Palette;
use eframe::egui::{self, pos2, vec2, Align2, Color32, ColorImage, FontId, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Baro,
    Wind,
    Sat,
    Rain,
}

impl Mode {
    pub const ALL: [(Mode, &'static str, &'static str); 4] = [
        (Mode::Baro, "Baro", "Forecast sea-level pressure: isobars every 4 hPa, highs (H) and lows (L)"),
        (Mode::Wind, "Wind", "Forecast wind speed with moving streaks along the wind"),
        (Mode::Sat, "Sat", "Himawari-9 satellite picture (Asia–Pacific), about an hour behind"),
        (Mode::Rain, "Rain", "Rain radar for the last 2 hours, within 3000 km of the place"),
    ];
    fn grid(self) -> bool {
        matches!(self, Mode::Baro | Mode::Wind)
    }
}

/// A picture placed by its bounds in Mercator degrees.
struct Overlay {
    tex: TextureHandle,
    west: f64,
    north: f64,
    east: f64,
    south: f64,
}

/// Decoded picture from a worker thread (turned into a texture on the UI thread).
struct Picture {
    img: ColorImage,
    west: f64,
    north: f64,
    east: f64,
    south: f64,
}

enum Msg {
    Grid(Result<Batch, LoadError>),
    Frame { gen: u32, idx: usize, pic: Option<Picture> },
    Radar { gen: u32, host: String, times: Vec<i64>, paths: Vec<String> },
    Failed { gen: u32, text: String },
}

/// A wind particle: where it is, how long it has lived (seconds) and its life span.
struct Particle {
    pos: Pos2,
    age: f32,
    life: f32,
}

/// Fading trail picture (as Android's trail bitmap): one alpha value per point of the map.
#[derive(Default)]
struct Trails {
    w: usize,
    h: usize,
    alpha: Vec<u8>,
    tex: Option<TextureHandle>,
}

const RADAR_RADIUS_KM: f64 = 3000.0;
/// Widest view, in degrees of longitude (the world is never shown twice).
const MAX_VIEW_LON: f64 = 340.0;

pub struct MapState {
    pub mode: Mode,
    place_lat: f64,
    place_lon: f64,
    utc_offset: i32,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    store: Store,
    /// The part of the store around the view.
    grid: Option<Arc<MapGrid>>,
    /// Counts new grids, so cached drawings know when to refresh.
    grid_serial: i64,
    grid_loading: bool,
    /// When to look for missing points next (None: nothing to do until the view changes).
    grid_check: Option<Instant>,
    /// Not before this time: the service's limit was reached or a download failed.
    grid_wait: Option<Instant>,
    grid_error: Option<String>,
    progress: Arc<AtomicU64>,
    time: f64,
    playing: bool,
    last_tick: Instant,
    // viewport: centre in Mercator degrees, points per degree
    cx: f64,
    cy: f64,
    scale: f64,
    fit_scale: f64,
    fitted: bool,
    rect: Rect,
    view_changed: Option<Instant>,
    // cached layers
    land_tex: Option<TextureHandle>,
    land_key: Option<(i64, i64, i64, i64, i64)>,
    shade_tex: Option<TextureHandle>,
    shade_key: Option<(i64, i64, i64, i64, i64, i64, Mode)>,
    contours: Option<(f64, Vec<(i32, Vec<[f32; 4]>)>, Vec<(f64, f64, f32, bool)>)>,
    particles: Vec<Particle>,
    trails: Trails,
    rng: Rng,
    // satellite / radar
    sat_visible: bool,
    image_times: Vec<i64>,
    frames: Vec<Option<Overlay>>,
    frame: usize,
    loaded: usize,
    gen: u32,
    radar: Option<(String, Vec<String>)>,
    tiles: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    status: Option<(String, bool)>,
    tap: Option<(f64, f64)>,
}

impl MapState {
    pub fn new(mode: Mode, lat: f64, lon: f64, utc_offset: i32) -> MapState {
        let (tx, rx) = channel();
        let local_hour = ((crate::model::now_unix() + utc_offset as i64) / 3600).rem_euclid(24);
        let mut m = MapState {
            mode,
            place_lat: lat,
            place_lon: lon,
            utc_offset,
            tx,
            rx,
            store: Store::load(crate::model::now_unix()),
            grid: None,
            grid_serial: 0,
            grid_loading: false,
            grid_check: Some(Instant::now()),
            grid_wait: None,
            grid_error: None,
            progress: Arc::new(AtomicU64::new(0)),
            time: 0.0,
            playing: false,
            last_tick: Instant::now(),
            cx: lon,
            cy: merc_y(lat),
            scale: 10.0,
            fit_scale: 10.0,
            fitted: false,
            rect: Rect::NOTHING,
            view_changed: None,
            land_tex: None,
            land_key: None,
            shade_tex: None,
            shade_key: None,
            contours: None,
            particles: Vec::new(),
            trails: Trails::default(),
            rng: Rng::seeded(),
            sat_visible: (8..=17).contains(&local_hour),
            image_times: Vec::new(),
            frames: Vec::new(),
            frame: 0,
            loaded: 0,
            gen: 0,
            radar: None,
            tiles: Arc::new(Mutex::new(HashMap::new())),
            status: None,
            tap: None,
        };
        m.select(mode);
        m
    }

    /// True while something is still loading (used by the screenshot mode).
    pub fn busy(&self) -> bool {
        (self.mode.grid() && (self.grid_loading || self.grid_check.is_some())) || self.status.as_ref().is_some_and(|s| s.1)
    }

    fn view(&self) -> View {
        View { west: self.lon_at(self.rect.left()), north: self.lat_at(self.rect.top()), east: self.lon_at(self.rect.right()), south: self.lat_at(self.rect.bottom()) }
    }

    /// Baro and Wind: download the points the view still needs, one batch at a time.
    fn load_grid(&mut self) {
        let now = Instant::now();
        if !self.mode.grid() || self.grid_loading || !self.fitted || self.grid_check.is_none_or(|t| now < t) || self.grid_wait.is_some_and(|t| now < t) {
            return;
        }
        self.grid_wait = None;
        self.grid_error = None;
        let mut nodes = self.store.missing(&self.view(), (self.place_lat, self.place_lon), crate::model::now_unix());
        if nodes.is_empty() {
            self.grid_check = None;
            return;
        }
        nodes.truncate(mapgrid::BATCH);
        self.grid_loading = true;
        self.progress.store(0, Ordering::Relaxed);
        let (tx, progress) = (self.tx.clone(), self.progress.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Grid(mapgrid::download(&nodes, &progress)));
        });
    }

    /// Cut the grid for the view out of the store, when the view has left the last one.
    fn update_grid(&mut self) {
        if self.store.is_empty() || !self.fitted {
            return;
        }
        let w = self.view().window();
        if self.grid.as_ref().is_some_and(|g| g.window == w) {
            return;
        }
        let g = self.store.compose(w);
        if self.grid.is_none() {
            self.time = g.frame_near(crate::model::now_unix()) as f64;
        }
        self.grid = Some(Arc::new(g));
        self.grid_serial += 1;
        self.contours = None;
    }

    pub fn select(&mut self, mode: Mode) {
        self.playing = false;
        self.mode = mode;
        self.gen += 1;
        self.frames.clear();
        self.image_times.clear();
        self.clear_wind();
        self.status = None;
        if mode.grid() {
            self.grid_check = Some(Instant::now());
        } else {
            self.start_imagery();
        }
    }

    // ---- projection ---------------------------------------------------------------------

    fn sx(&self, x: f64) -> f32 {
        ((x - self.cx) * self.scale) as f32 + self.rect.center().x
    }
    fn sy(&self, my: f64) -> f32 {
        ((self.cy - my) * self.scale) as f32 + self.rect.center().y
    }
    fn lon_at(&self, sx: f32) -> f64 {
        self.cx + (sx - self.rect.center().x) as f64 / self.scale
    }
    fn my_at(&self, sy: f32) -> f64 {
        self.cy - (sy - self.rect.center().y) as f64 / self.scale
    }
    fn lat_at(&self, sy: f32) -> f64 {
        lat_of(self.my_at(sy))
    }
    /// Longitude moved by whole turns so it is nearest the view centre.
    fn near_lon(&self, mut lon: f64) -> f64 {
        while lon - self.cx > 180.0 {
            lon -= 360.0;
        }
        while lon - self.cx < -180.0 {
            lon += 360.0;
        }
        lon
    }

    fn fit(&mut self) {
        let b = mapgrid::place_box(self.place_lat, self.place_lon);
        let (ms, mn) = (merc_y(b.south), merc_y(b.north));
        self.cx = (b.west + b.east) / 2.0;
        self.cy = (ms + mn) / 2.0;
        self.fit_scale = (self.rect.width() as f64 / (b.east - b.west)).min(self.rect.height() as f64 / (mn - ms));
        self.scale = self.fit_scale;
        // screenshot mode only: "lon,lat,zoom" opens the map somewhere else
        if std::env::var_os("BAROWEATHER_SCREENSHOT").is_some() {
            let at: Vec<f64> = std::env::var("BAROWEATHER_MAPVIEW").unwrap_or_default().split(',').filter_map(|v| v.parse().ok()).collect();
            if let [lon, lat, zoom] = at[..] {
                (self.cx, self.cy) = (lon, merc_y(lat));
                self.zoom_at(zoom, self.rect.center());
            }
        }
        self.fitted = true;
        self.changed();
    }

    fn zoom_at(&mut self, factor: f64, at: Pos2) {
        let lon = self.lon_at(at.x);
        let my = self.my_at(at.y);
        let widest = (self.fit_scale * 0.6).max(self.rect.width() as f64 / MAX_VIEW_LON);
        let ns = (self.scale * factor).clamp(widest, (self.fit_scale * 14.0).max(widest));
        self.cx = lon - (at.x - self.rect.center().x) as f64 / ns;
        self.cy = my + (at.y - self.rect.center().y) as f64 / ns;
        self.scale = ns;
        self.clamp_view();
        self.changed();
    }

    fn clamp_view(&mut self) {
        self.cy = self.cy.clamp(merc_y(-80.0), merc_y(80.0));
    }

    fn changed(&mut self) {
        self.clear_wind();
        self.grid_check = Some(Instant::now() + Duration::from_millis(600)); // once it rests
        if !self.mode.grid() && !self.image_times.is_empty() {
            self.view_changed = Some(Instant::now());
        }
    }

    // ---- messages and timers ----------------------------------------------------------

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Grid(r) => {
                    self.grid_loading = false;
                    // look again: the view may need more, or may have moved meanwhile
                    self.grid_check = self.grid_check.max(Some(Instant::now()));
                    match r {
                        Ok(b) => {
                            let window = self.grid.as_ref().map(|g| g.window);
                            if self.store.merge(b) {
                                self.grid = None; // new forecast times: start again at now
                            } else if let Some(w) = window {
                                self.grid = Some(Arc::new(self.store.compose(w)));
                            }
                            self.grid_serial += 1;
                            self.contours = None;
                            let bytes = self.store.to_bytes();
                            std::thread::spawn(move || Store::save(&bytes));
                        }
                        Err(LoadError::Busy(secs)) => {
                            self.grid_wait = Some(Instant::now() + Duration::from_secs(secs));
                            self.grid_error = None;
                        }
                        Err(LoadError::Other(e)) => {
                            self.grid_wait = Some(Instant::now() + Duration::from_secs(60));
                            self.grid_error = Some(e);
                        }
                    }
                }
                Msg::Radar { gen, host, times, paths } if gen == self.gen => {
                    self.radar = Some((host, paths));
                    self.frame = times.len().saturating_sub(1);
                    self.image_times = times;
                    self.load_imagery();
                }
                Msg::Frame { gen, idx, pic } if gen == self.gen => {
                    if let (Some(p), Some(slot)) = (pic, self.frames.get_mut(idx)) {
                        let tex = ctx.load_texture(format!("map-frame-{idx}"), p.img, TextureOptions::LINEAR);
                        *slot = Some(Overlay { tex, west: p.west, north: p.north, east: p.east, south: p.south });
                    }
                    self.loaded += 1;
                    let n = self.image_times.len();
                    let what = if self.mode == Mode::Sat { "Loading satellite pictures…" } else { "Loading radar…" };
                    self.status = if self.loaded >= n {
                        if self.frames.iter().all(Option::is_none) {
                            Some((if self.mode == Mode::Sat { "Satellite pictures are not available here right now (Himawari covers Asia and the Pacific)." } else { "No radar here: it is shown within 3000 km of the place." }.into(), false))
                        } else {
                            None
                        }
                    } else {
                        Some((format!("{what} {}/{n}", self.loaded), true))
                    };
                }
                Msg::Failed { gen, text } if gen == self.gen => self.status = Some((text, false)),
                _ => {}
            }
        }
        if self.view_changed.is_some_and(|t| t.elapsed() > Duration::from_millis(700)) {
            self.view_changed = None;
            self.load_imagery();
        }
        self.load_grid();
        if self.mode.grid() && self.grid_check.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if self.playing {
            let dt = self.last_tick.elapsed();
            if self.mode.grid() {
                if let Some(g) = &self.grid {
                    if g.frames() > 1 {
                        self.time += dt.as_secs_f64(); // one 3-hour step per second
                        if self.time > (g.frames() - 1) as f64 {
                            self.time = 0.0;
                        }
                    }
                }
                self.last_tick = Instant::now();
            } else if dt > Duration::from_millis(650) && self.image_times.len() > 1 {
                let n = self.image_times.len();
                let mut next = self.frame;
                for _ in 0..n {
                    next = (next + 1) % n;
                    if self.frames.get(next).is_some_and(Option::is_some) {
                        break;
                    }
                }
                self.frame = next;
                self.last_tick = Instant::now();
            }
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }

    // ---- satellite and radar ------------------------------------------------------------

    fn start_imagery(&mut self) {
        let now = crate::model::now_unix();
        if self.mode == Mode::Sat {
            let latest = (now - 3600) / 600 * 600;
            self.image_times = (0..7).map(|i| latest - (6 - i) * 1800).collect();
            self.frame = 6;
            self.load_imagery();
        } else {
            self.status = Some(("Loading radar…".into(), true));
            let (tx, gen) = (self.tx.clone(), self.gen);
            std::thread::spawn(move || {
                let r = (|| -> Result<(String, Vec<i64>, Vec<String>), String> {
                    let root: serde_json::Value = serde_json::from_slice(&fetch("https://api.rainviewer.com/public/weather-maps.json")?).map_err(|e| e.to_string())?;
                    let host = root["host"].as_str().ok_or("no host")?.to_string();
                    let past = root["radar"]["past"].as_array().ok_or("no radar frames")?;
                    // every second frame: 20-minute steps over the last 2 hours
                    let mut keep: Vec<(i64, String)> = past.iter().rev().step_by(2).filter_map(|f| Some((f["time"].as_i64()?, f["path"].as_str()?.to_string()))).collect();
                    keep.reverse();
                    Ok((host, keep.iter().map(|k| k.0).collect(), keep.into_iter().map(|k| k.1).collect()))
                })();
                let _ = tx.send(match r {
                    Ok((host, times, paths)) => Msg::Radar { gen, host, times, paths },
                    Err(e) => Msg::Failed { gen, text: format!("Could not load radar: {e}") },
                });
            });
        }
    }

    /// (Re)load every satellite or radar frame for the current view, newest first.
    fn load_imagery(&mut self) {
        if self.mode.grid() || self.image_times.is_empty() || self.rect.width() <= 0.0 {
            return;
        }
        self.gen += 1;
        let gen = self.gen;
        let n = self.image_times.len();
        self.frames = (0..n).map(|_| None).collect();
        self.loaded = 0;
        let view = [self.lon_at(self.rect.left()), self.lat_at(self.rect.top()), self.lon_at(self.rect.right()), self.lat_at(self.rect.bottom())];
        let what = if self.mode == Mode::Sat { "Loading satellite pictures…" } else { "Loading radar…" };
        self.status = Some((format!("{what} 0/{n}"), true));
        if self.mode == Mode::Sat {
            let (w, visible) = (self.rect.width(), self.sat_visible);
            for (idx, &t) in self.image_times.iter().enumerate().rev() {
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let pic = sat_frame(view, w, t, visible).ok();
                    let _ = tx.send(Msg::Frame { gen, idx, pic });
                });
            }
        } else if let Some((host, paths)) = self.radar.clone() {
            let (tx, ppd, tiles) = (self.tx.clone(), self.scale, self.tiles.clone());
            let area = radar_area(self.place_lat, self.place_lon);
            std::thread::spawn(move || {
                for idx in (0..paths.len()).rev() {
                    let pic = radar_frame(view, area, ppd, &format!("{host}{}", paths[idx]), &tiles).ok().flatten();
                    if tx.send(Msg::Frame { gen, idx, pic }).is_err() {
                        return;
                    }
                }
            });
        }
    }

    // ---- drawing ------------------------------------------------------------------------

    pub fn show(&mut self, ui: &mut egui::Ui, s: &Settings, c: &Palette) -> Option<(f64, f64)> {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        let mut go_to = None;

        // top row: modes, satellite variant, play, time slider
        ui.horizontal(|ui| {
            for (m, name, tip) in Mode::ALL {
                if ui.selectable_label(self.mode == m, egui::RichText::new(name).size(15.0)).on_hover_text(tip).clicked() && self.mode != m {
                    self.select(m);
                }
            }
            if self.mode == Mode::Sat {
                ui.separator();
                let label = if self.sat_visible { "Visible (daylight)" } else { "Infrared (day + night)" };
                if ui.button(label).on_hover_text("Switch between the visible-light picture (daytime only) and infrared cloud tops (day and night)").clicked() {
                    self.sat_visible = !self.sat_visible;
                    self.load_imagery();
                }
            }
            ui.separator();
            let max = if self.mode.grid() { self.grid.as_ref().map(|g| g.frames().saturating_sub(1)).unwrap_or(0) } else { self.image_times.len().saturating_sub(1) };
            if ui.add_enabled(max > 0, egui::Button::new(if self.playing { "Pause" } else { "Play" })).on_hover_text("Play the frames as an animation").clicked() {
                self.playing = !self.playing;
                self.last_tick = Instant::now();
            }
            let label = self.time_label();
            ui.label(egui::RichText::new(label).strong());
            ui.spacing_mut().slider_width = (ui.available_width() - 20.0).max(80.0);
            if self.mode.grid() {
                let mut t = self.time;
                if ui.add_enabled(max > 0, egui::Slider::new(&mut t, 0.0..=max as f64).show_value(false)).on_hover_text("Forecast time: 4 days ahead in 3-hour steps").changed() {
                    self.time = t;
                    self.playing = false;
                }
            } else {
                let mut f = self.frame;
                if ui.add_enabled(max > 0, egui::Slider::new(&mut f, 0..=max).show_value(false)).on_hover_text("Picture time").changed() {
                    self.frame = f;
                    self.playing = false;
                }
            }
        });
        let source = match self.mode {
            Mode::Sat => "Satellite: Himawari-9 (JMA) via NASA GIBS · about 1 h behind",
            Mode::Rain => "Radar: RainViewer · last 2 hours · within 3000 km of the place",
            _ => "Forecast: Open-Meteo · 4 days, 3-hourly · click the map for values",
        };
        ui.label(egui::RichText::new(source).size(12.5).color(c.text2));

        // the map
        let info_h = if self.tap.is_some() { 92.0 } else { 0.0 };
        let avail = ui.available_rect_before_wrap();
        let rect = Rect::from_min_max(avail.min, pos2(avail.right(), avail.bottom() - info_h));
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        if (rect.size() - self.rect.size()).length() > 0.5 || rect.min != self.rect.min {
            let refit = !self.fitted || self.rect.width() <= 0.0;
            self.rect = rect;
            if refit {
                self.fit();
            } else {
                self.changed();
            }
        }
        if !self.fitted && rect.width() > 0.0 {
            self.fit();
        }
        self.input(ui, &resp);
        self.update_grid();
        let p = ui.painter_at(rect);
        self.draw(ui, &p, s, c);

        // info about the clicked point
        if let Some((lat, lon)) = self.tap {
            let text = self.info(lat, lon, s);
            egui::Frame::new().fill(c.surface_raised).corner_radius(10.0_f32).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(text).size(13.5));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            self.tap = None;
                        }
                        if ui.button("Show forecast here").on_hover_text("Load the full forecast for this point on the main screen").clicked() {
                            go_to = Some((lat, lon));
                        }
                    });
                });
            });
        }
        go_to
    }

    fn time_label(&self) -> String {
        let fmt = |t: i64, pat: &str| chrono::DateTime::from_timestamp(t + self.utc_offset as i64, 0).map(|d| d.format(pat).to_string()).unwrap_or_default();
        if self.mode.grid() {
            let Some(g) = &self.grid else { return String::new() };
            if g.frames() == 0 {
                return String::new();
            }
            let f0 = (self.time.floor() as usize).min(g.frames() - 1);
            let f1 = (f0 + 1).min(g.frames() - 1);
            let t = g.times[f0] as f64 + (g.times[f1] - g.times[f0]) as f64 * (self.time - f0 as f64);
            fmt(((t / 3600.0).round() * 3600.0) as i64, "%a %-d %b %H:%M")
        } else {
            self.image_times.get(self.frame).map(|&t| fmt(t, "%a %H:%M")).unwrap_or_default()
        }
    }

    fn input(&mut self, ui: &egui::Ui, resp: &egui::Response) {
        if resp.dragged() {
            let d = resp.drag_delta();
            self.cx -= d.x as f64 / self.scale;
            self.cy += d.y as f64 / self.scale;
            self.clamp_view();
            self.changed();
        }
        if resp.hovered() {
            let (zoom, scroll, pos) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
            if (zoom - 1.0).abs() > 1e-4 {
                self.zoom_at(zoom as f64, pos.unwrap_or(self.rect.center()));
            } else if scroll.length() > 0.0 {
                self.cx -= scroll.x as f64 / self.scale;
                self.cy += scroll.y as f64 / self.scale;
                self.clamp_view();
                self.changed();
            }
        }
        if resp.double_clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                self.zoom_at(2.0, p);
            }
        } else if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                let lon = self.lon_at(p.x);
                self.tap = Some((self.lat_at(p.y), (lon + 540.0).rem_euclid(360.0) - 180.0));
            }
        }
    }

    fn draw(&mut self, ui: &egui::Ui, p: &egui::Painter, s: &Settings, c: &Palette) {
        let earth = !self.mode.grid();
        let ocean = if earth { Color32::from_rgb(0x0F, 0x2A, 0x46) } else { darker(c.background, 0.82) };
        let land = if earth { Color32::from_rgb(0x2F, 0x4A, 0x35) } else { c.surface_raised };
        self.draw_land(ui, p, ocean, land);
        if self.mode.grid() && self.grid.is_some() {
            self.draw_shade(ui, p);
        }
        if !self.mode.grid() {
            if let Some(Some(o)) = self.frames.get(self.frame) {
                let r = Rect::from_min_max(pos2(self.sx(self.near_lon(o.west)), self.sy(o.north)), pos2(self.sx(self.near_lon(o.west) + (o.east - o.west)), self.sy(o.south)));
                let alpha = if self.mode == Mode::Sat { 1.0 } else { 0.85 };
                p.image(o.tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(alpha));
            }
        }
        self.draw_outlines(p);
        if self.grid.is_some() {
            match self.mode {
                Mode::Baro => self.draw_isobars(p),
                Mode::Wind if s.reduce_motion => self.draw_arrows(p),
                Mode::Wind => {
                    self.draw_streaks(ui, p);
                    ui.ctx().request_repaint();
                }
                _ => {}
            }
        }
        self.draw_markers(p, c);
        self.draw_legend(p, s);
        // status (loading, errors)
        let status = if self.mode.grid() {
            if self.grid_loading {
                let kb = self.progress.load(Ordering::Relaxed) / 1024;
                Some((if kb > 0 { format!("Downloading map data… {kb} KB") } else { "Loading map data…".into() }, true))
            } else if let Some(t) = self.grid_wait.filter(|_| self.grid_check.is_some()) {
                let secs = t.saturating_duration_since(Instant::now()).as_secs() + 1;
                let left = if secs > 90 { format!("{} min", secs.div_ceil(60)) } else { format!("{secs} s") };
                Some(match &self.grid_error {
                    Some(e) => (format!("Could not load map data: {e}. Trying again in {left}"), true),
                    None => (format!("The free forecast service needs a pause. The rest of the map loads in {left}"), true),
                })
            } else {
                None
            }
        } else {
            self.status.clone()
        };
        if let Some((text, busy)) = status {
            let galley = p.layout_no_wrap(text, FontId::proportional(14.0), Color32::WHITE);
            let r = Rect::from_center_size(pos2(self.rect.center().x, self.rect.top() + 30.0), galley.size() + vec2(28.0, 14.0));
            p.rect_filled(r, 10.0_f32, Color32::from_black_alpha(170));
            p.galley(r.min + vec2(14.0, 7.0), galley, Color32::WHITE);
            if busy {
                ui.ctx().request_repaint_after(Duration::from_millis(200));
            }
        }
    }

    /// Ocean and filled land as one picture, redrawn when the view changes.
    fn draw_land(&mut self, ui: &egui::Ui, p: &egui::Painter, ocean: Color32, land: Color32) {
        let (w, h) = (self.rect.width().max(1.0) as usize, self.rect.height().max(1.0) as usize);
        let key = ((self.cx * 1e4) as i64, (self.cy * 1e4) as i64, (self.scale * 1e4) as i64, (w * 100_000 + h) as i64, ocean.to_array()[0] as i64 * 1000 + land.to_array()[1] as i64);
        if self.land_key != Some(key) || self.land_tex.is_none() {
            let mut px = vec![ocean; w * h];
            let fill = land_mask(self, w, h);
            for (i, on) in fill.into_iter().enumerate() {
                if on {
                    px[i] = land;
                }
            }
            let img = ColorImage { size: [w, h], source_size: vec2(w as f32, h as f32), pixels: px };
            match &mut self.land_tex {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.land_tex = Some(ui.ctx().load_texture("map-land", img, TextureOptions::LINEAR)),
            }
            self.land_key = Some(key);
        }
        if let Some(t) = &self.land_tex {
            p.image(t.id(), self.rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }

    fn draw_outlines(&self, p: &egui::Painter) {
        let col = if self.mode == Mode::Sat { Color32::from_rgba_unmultiplied(0xFF, 0xE0, 0x82, 0xCC) } else { Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xB0) };
        let stroke = Stroke::new(1.0_f32, col);
        let (west, east) = (self.lon_at(self.rect.left()), self.lon_at(self.rect.right()));
        for r in mapgrid::land() {
            for shift in [0.0, 360.0, -360.0] {
                if (r.max_lon as f64 + shift) < west || (r.min_lon as f64 + shift) > east {
                    continue;
                }
                let pts: Vec<Pos2> = r.pts.iter().map(|&(x, y)| pos2(self.sx(x as f64 + shift), self.sy(y as f64))).collect();
                let mut closed = pts;
                if let Some(&f) = closed.first() {
                    closed.push(f);
                }
                p.add(Shape::line(closed, stroke));
            }
        }
    }

    /// Shaded field at a quarter of the resolution, smoothed by the texture filter.
    fn draw_shade(&mut self, ui: &egui::Ui, p: &egui::Painter) {
        let Some(g) = self.grid.clone() else { return };
        let ds = 4.0;
        let (bw, bh) = ((self.rect.width() / ds).max(1.0) as usize, (self.rect.height() / ds).max(1.0) as usize);
        let key = ((self.cx * 1e4) as i64, (self.cy * 1e4) as i64, (self.scale * 1e4) as i64, (bw * 100_000 + bh) as i64, (self.time * 1e4) as i64, self.grid_serial, self.mode);
        if self.shade_key != Some(key) {
            let cols: Vec<f64> = (0..bw).map(|x| g.col_of(self.lon_at(self.rect.left() + x as f32 * ds + ds / 2.0))).collect();
            let rows: Vec<f64> = (0..bh).map(|y| g.row_of(self.lat_at(self.rect.top() + y as f32 * ds + ds / 2.0))).collect();
            let mut px = Vec::with_capacity(bw * bh);
            for &row in &rows {
                for &col in &cols {
                    let v = g.sample(if self.mode == Mode::Baro { Field::Pressure } else { Field::Speed }, self.time, row, col);
                    px.push(if v.is_nan() {
                        Color32::TRANSPARENT
                    } else if self.mode == Mode::Baro {
                        ramp(v, &BARO_STOPS, &BARO_COLORS).gamma_multiply(0x80 as f32 / 255.0)
                    } else {
                        ramp(v, &WIND_STOPS, &WIND_COLORS).gamma_multiply(0xA8 as f32 / 255.0)
                    });
                }
            }
            let img = ColorImage { size: [bw, bh], source_size: vec2(bw as f32, bh as f32), pixels: px };
            match &mut self.shade_tex {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.shade_tex = Some(ui.ctx().load_texture("map-shade", img, TextureOptions::LINEAR)),
            }
            self.shade_key = Some(key);
        }
        if let Some(t) = &self.shade_tex {
            let r = Rect::from_min_size(self.rect.min, vec2(bw as f32 * ds, bh as f32 * ds));
            p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }

    fn draw_isobars(&mut self, p: &egui::Painter) {
        let Some(g) = self.grid.clone() else { return };
        if self.contours.as_ref().is_none_or(|c| (c.0 - self.time).abs() > 1e-4) {
            let (levels, hl) = contours(&g, self.time);
            self.contours = Some((self.time, levels, hl));
        }
        let Some((_, levels, hl)) = &self.contours else { return };
        let turn = self.turn(&g);
        let near = self.rect.expand(4.0);
        let mut placed: Vec<Pos2> = Vec::new();
        let inset = 28.0;
        for (level, segs) in levels {
            let major = level % 8 == 0;
            let stroke = Stroke::new(if major { 1.6_f32 } else { 1.0 }, Color32::from_rgba_unmultiplied(255, 255, 255, if major { 0xF0 } else { 0xA8 }));
            let at = |x: f32, y: f32| pos2(self.sx(x as f64 + turn), self.sy(y as f64));
            let pts: Vec<(Pos2, Pos2)> = segs.iter().map(|s| (at(s[0], s[1]), at(s[2], s[3]))).filter(|(a, b)| near.contains(*a) || near.contains(*b)).collect();
            for (a, b) in &pts {
                p.line_segment([*a, *b], stroke);
            }
            if !major {
                continue;
            }
            let mut count = 0;
            for (a, b) in pts.iter().step_by(6) {
                if count >= 4 {
                    break;
                }
                let m = pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
                let r = self.rect;
                if m.x < r.left() + inset || m.y < r.top() + inset || m.x > r.right() - inset || m.y > r.bottom() - inset * 2.0 {
                    continue;
                }
                if placed.iter().any(|q| q.distance(m) < 150.0) {
                    continue;
                }
                placed.push(m);
                let galley = p.layout_no_wrap(level.to_string(), FontId::proportional(11.0), Color32::WHITE);
                let br = Rect::from_center_size(m, galley.size() + vec2(8.0, 2.0));
                p.rect_filled(br, 5.0_f32, Color32::from_rgba_unmultiplied(0x10, 0x1C, 0x2C, 0xB0));
                p.galley(br.min + vec2(4.0, 1.0), galley, Color32::WHITE);
                count += 1;
            }
        }
        for &(lat, lon, v, high) in hl {
            let at = pos2(self.sx(lon + turn), self.sy(merc_y(lat)));
            if !self.rect.expand(40.0).contains(at) {
                continue;
            }
            let col = if high { Color32::from_rgb(0x64, 0xB5, 0xF6) } else { Color32::from_rgb(0xFF, 0x6E, 0x6E) };
            let letter = if high { "H" } else { "L" };
            p.text(at + vec2(1.5, 1.5), Align2::CENTER_BOTTOM, letter, FontId::proportional(30.0), Color32::BLACK);
            p.text(at, Align2::CENTER_BOTTOM, letter, FontId::proportional(30.0), col);
            p.text(at + vec2(0.0, 2.0), Align2::CENTER_TOP, format!("{v:.0}"), FontId::proportional(11.5), Color32::WHITE);
        }
    }

    fn wind_at(&self, g: &MapGrid, at: Pos2) -> (f32, f32) {
        let (row, col) = (g.row_of(self.lat_at(at.y)), g.col_of(self.lon_at(at.x)));
        (g.sample(Field::U, self.time, row, col), g.sample(Field::V, self.time, row, col))
    }

    fn clear_wind(&mut self) {
        self.particles.clear();
        self.trails.alpha.iter_mut().for_each(|a| *a = 0);
    }

    /// Whole turns (in degrees) that bring the grid next to the view.
    fn turn(&self, g: &MapGrid) -> f64 {
        ((self.cx - (g.west + g.east()) / 2.0) / 360.0).round() * 360.0
    }

    /// The part of the map covered by the forecast grid (where particles can live).
    fn grid_screen(&self, g: &MapGrid) -> Rect {
        let w = self.sx(g.west + self.turn(g));
        let a = Rect::from_min_max(pos2(w, self.sy(merc_y(g.north()))), pos2(w + ((g.east() - g.west) * self.scale) as f32, self.sy(merc_y(g.south))));
        a.intersect(self.rect)
    }

    /// Moving streaks: particles carried by the wind draw into a picture that fades a little
    /// every frame, so each leaves a smooth tail (Android 0.5.0 `drawStreaks`).
    fn draw_streaks(&mut self, ui: &egui::Ui, p: &egui::Painter) {
        let Some(g) = self.grid.clone() else { return };
        let area = self.grid_screen(&g);
        if area.width() < 4.0 || area.height() < 4.0 {
            return;
        }
        let r = self.rect;
        let (w, h) = (r.width().max(1.0) as usize, r.height().max(1.0) as usize);
        if self.trails.w != w || self.trails.h != h {
            self.trails = Trails { w, h, alpha: vec![0; w * h], tex: self.trails.tex.take() };
            self.particles.clear();
        }
        let dt = ui.input(|i| i.stable_dt).clamp(0.001, 0.05);
        // fade: Android keeps 232/255 of the trail per frame at 60 frames a second
        let keep = (232.0_f32 / 255.0).powf(dt * 60.0);
        let lut: Vec<u8> = (0..=255u32).map(|a| (a as f32 * keep) as u8).collect();
        for a in self.trails.alpha.iter_mut() {
            *a = lut[*a as usize];
        }
        let n = ((area.width() * area.height()) / 380.0).clamp(400.0, 2600.0) as usize;
        let rng = &mut self.rng;
        let spawn = |rng: &mut Rng| Particle {
            pos: pos2(area.left() + rng.next() * area.width(), area.top() + rng.next() * area.height()),
            age: 0.0,
            life: 0.8 + rng.next() * 1.6,
        };
        while self.particles.len() < n {
            let mut pt = spawn(rng);
            pt.age = rng.next() * pt.life; // start part-way so they do not all renew together
            self.particles.push(pt);
        }
        self.particles.truncate(n);
        const K: f32 = 2.6; // points per second per km/h (as on Android)
        for i in 0..self.particles.len() {
            let pos = self.particles[i].pos;
            let (u, v) = self.wind_at(&g, pos);
            if u.is_nan() || v.is_nan() || self.particles[i].age > self.particles[i].life || !area.contains(pos) {
                self.particles[i] = spawn(&mut self.rng);
                continue;
            }
            let next = pos + vec2(u, -v) * K * dt;
            let spd = (u * u + v * v).sqrt();
            let alpha = (90.0 + spd * 3.0).min(255.0) as u8;
            line_into(&mut self.trails, pos - r.min.to_vec2(), next - r.min.to_vec2(), alpha);
            let pt = &mut self.particles[i];
            pt.pos = next;
            pt.age += dt;
        }
        let px: Vec<Color32> = self.trails.alpha.iter().map(|&a| Color32::from_rgba_premultiplied(a, a, a, a)).collect();
        let img = ColorImage { size: [w, h], source_size: vec2(w as f32, h as f32), pixels: px };
        match &mut self.trails.tex {
            Some(t) => t.set(img, TextureOptions::LINEAR),
            None => self.trails.tex = Some(ui.ctx().load_texture("map-wind-trails", img, TextureOptions::LINEAR)),
        }
        if let Some(t) = &self.trails.tex {
            p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }

    fn draw_arrows(&self, p: &egui::Painter) {
        let Some(g) = &self.grid else { return };
        let gap = 46.0;
        let stroke = Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 0xEE));
        let mut y = self.rect.top() + gap / 2.0;
        while y < self.rect.bottom() {
            let mut x = self.rect.left() + gap / 2.0;
            while x < self.rect.right() {
                let (u, v) = self.wind_at(g, pos2(x, y));
                let spd = (u * u + v * v).sqrt();
                if !u.is_nan() && !v.is_nan() && spd >= 1.0 {
                    let len = (gap * 0.45).min(6.0 + spd * 0.35);
                    let d = vec2(u / spd * len, -v / spd * len);
                    let (a, b) = (pos2(x, y) - d / 2.0, pos2(x, y) + d / 2.0);
                    p.line_segment([a, b], stroke);
                    let back = -d / len * 5.0;
                    p.line_segment([b, b + vec2(back.x - back.y * 0.6, back.y + back.x * 0.6)], stroke);
                    p.line_segment([b, b + vec2(back.x + back.y * 0.6, back.y - back.x * 0.6)], stroke);
                }
                x += gap;
            }
            y += gap;
        }
    }

    fn draw_markers(&self, p: &egui::Painter, c: &Palette) {
        let at = pos2(self.sx(self.near_lon(self.place_lon)), self.sy(merc_y(self.place_lat)));
        p.circle_filled(at, 4.5, Color32::WHITE);
        p.circle_stroke(at, 8.0, Stroke::new(2.2_f32, c.accent));
        if let Some((lat, lon)) = self.tap {
            let t = pos2(self.sx(self.near_lon(lon)), self.sy(merc_y(lat)));
            let (r, st) = (9.0, Stroke::new(2.0_f32, c.warm));
            p.line_segment([t - vec2(r, 0.0), t - vec2(r / 3.0, 0.0)], st);
            p.line_segment([t + vec2(r / 3.0, 0.0), t + vec2(r, 0.0)], st);
            p.line_segment([t - vec2(0.0, r), t - vec2(0.0, r / 3.0)], st);
            p.line_segment([t + vec2(0.0, r / 3.0), t + vec2(0.0, r)], st);
        }
    }

    fn draw_legend(&self, p: &egui::Painter, s: &Settings) {
        let unit = match s.wind_unit {
            1 => "mph",
            2 => "m/s",
            _ => "km/h",
        };
        let w = |kmh: f64| match s.wind_unit {
            1 => format!("{:.0}", kmh * 0.621371),
            2 => format!("{:.0}", kmh / 3.6),
            _ => format!("{kmh:.0}"),
        };
        let sat = if self.sat_visible { "Satellite · visible light" } else { "Satellite · infrared cloud tops (colder = higher)" };
        let (title, stops, cols, labels): (String, Vec<f32>, Vec<Color32>, [String; 3]) = match self.mode {
            Mode::Baro => ("Pressure (hPa) · isobars every 4 hPa".into(), BARO_STOPS.to_vec(), BARO_COLORS.to_vec(), ["970".into(), "1000".into(), "1035".into()]),
            Mode::Wind => (format!("Wind speed ({unit})"), WIND_STOPS.to_vec(), WIND_COLORS.to_vec(), [w(0.0), w(40.0), w(120.0)]),
            Mode::Rain => (
                "Rain radar".into(),
                vec![0.0, 1.0, 2.0, 3.0, 4.0],
                vec![rgb(0x88DDEE), rgb(0x0099CC), rgb(0xFFEE00), rgb(0xFF4400), rgb(0xC10087)],
                ["light".into(), String::new(), "heavy".into()],
            ),
            Mode::Sat => (sat.into(), vec![], vec![], [String::new(), String::new(), String::new()]),
        };
        let left = self.rect.left() + 12.0;
        let bar_w = (220.0_f32).min(self.rect.width() * 0.55);
        let bottom = self.rect.bottom() - 12.0;
        let mut top = bottom - 8.0;
        let shadow = |pos: Pos2, align: Align2, t: &str| {
            p.text(pos + vec2(1.0, 1.0), align, t, FontId::proportional(11.5), Color32::BLACK);
            p.text(pos, align, t, FontId::proportional(11.5), Color32::WHITE);
        };
        if !stops.is_empty() {
            let (lo, hi) = (stops[0], *stops.last().unwrap());
            let mut mesh = egui::Mesh::default();
            for i in 1..stops.len() {
                let x0 = left + (stops[i - 1] - lo) / (hi - lo) * bar_w;
                let x1 = left + (stops[i] - lo) / (hi - lo) * bar_w;
                let k = mesh.vertices.len() as u32;
                mesh.colored_vertex(pos2(x0, top), cols[i - 1]);
                mesh.colored_vertex(pos2(x1, top), cols[i]);
                mesh.colored_vertex(pos2(x1, bottom), cols[i]);
                mesh.colored_vertex(pos2(x0, bottom), cols[i - 1]);
                mesh.add_triangle(k, k + 1, k + 2);
                mesh.add_triangle(k, k + 2, k + 3);
            }
            p.add(Shape::mesh(mesh));
            shadow(pos2(left, top - 3.0), Align2::LEFT_BOTTOM, &labels[0]);
            shadow(pos2(left + bar_w / 2.0, top - 3.0), Align2::CENTER_BOTTOM, &labels[1]);
            shadow(pos2(left + bar_w, top - 3.0), Align2::RIGHT_BOTTOM, &labels[2]);
            top -= 18.0;
        }
        shadow(pos2(left, top - 3.0), Align2::LEFT_BOTTOM, &title);
    }

    /// Values at a clicked point and a quick look at the next 24 hours.
    fn info(&self, lat: f64, lon: f64, s: &Settings) -> String {
        let mut out = format!("{:.2}°{}  {:.2}°{}", lat.abs(), if lat < 0.0 { "S" } else { "N" }, lon.abs(), if lon < 0.0 { "W" } else { "E" });
        let Some(g) = self.grid.as_ref().filter(|_| self.mode.grid()) else { return out };
        let (row, col) = (g.row_of(lat), g.col_of(lon));
        let pr = g.sample(Field::Pressure, self.time, row, col);
        if pr.is_nan() {
            out.push_str("\nThe forecast for this point is not loaded yet.");
            return out;
        }
        let sp = g.sample(Field::Speed, self.time, row, col);
        let (u, v) = (g.sample(Field::U, self.time, row, col), g.sample(Field::V, self.time, row, col));
        let cl = g.sample(Field::Cloud, self.time, row, col);
        let from = ((-u).atan2(-v).to_degrees() + 360.0) % 360.0;
        out.push_str(&format!(
            "\n{}:  {} · wind {} {} · cloud {:.0}%",
            self.time_label(),
            crate::fmt::pressure(s, pr as f64),
            crate::fmt::wind(s, sp as f64),
            crate::fmt::compass(from as f64),
            cl
        ));
        let end = ((g.frames() - 1) as f64).min(self.time + 8.0);
        let (mut pmin, mut pmax, mut smax, mut csum, mut n) = (f32::MAX, f32::MIN, 0.0_f32, 0.0_f32, 0);
        let mut t = self.time;
        while t <= end + 1e-9 {
            let (pp, ss, cc) = (g.sample(Field::Pressure, t, row, col), g.sample(Field::Speed, t, row, col), g.sample(Field::Cloud, t, row, col));
            pmin = pmin.min(pp);
            pmax = pmax.max(pp);
            smax = smax.max(ss);
            csum += cc;
            n += 1;
            t += 1.0;
        }
        let pend = g.sample(Field::Pressure, end, row, col);
        let trend = if pend - pr > 2.0 { "rising" } else if pr - pend > 2.0 { "falling" } else { "steady" };
        out.push_str(&format!(
            "\nNext 24 h: pressure {trend} ({pmin:.0}–{pmax:.0} hPa), wind up to {}, cloud about {:.0}%",
            crate::fmt::wind(s, smax as f64),
            csum / n.max(1) as f32
        ));
        out
    }
}

// ---- colours ------------------------------------------------------------------------------

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

const BARO_STOPS: [f32; 6] = [970.0, 985.0, 1000.0, 1010.0, 1020.0, 1035.0];
const BARO_COLORS: [Color32; 6] = [rgb(0x6A1B9A), rgb(0xC62828), rgb(0xEF8A4A), rgb(0x8F9BA6), rgb(0x4E9CD0), rgb(0x1F4E9C)];
const WIND_STOPS: [f32; 9] = [0.0, 10.0, 20.0, 30.0, 40.0, 55.0, 70.0, 90.0, 120.0];
const WIND_COLORS: [Color32; 9] = [rgb(0x1B3B6F), rgb(0x1F6FB2), rgb(0x18A39A), rgb(0x6CC04A), rgb(0xE6D43A), rgb(0xF39C32), rgb(0xE5483A), rgb(0xB0247A), rgb(0x6B1D8A)];

fn ramp(v: f32, stops: &[f32], cols: &[Color32]) -> Color32 {
    if v <= stops[0] {
        return cols[0];
    }
    for i in 1..stops.len() {
        if v <= stops[i] {
            let t = (v - stops[i - 1]) / (stops[i] - stops[i - 1]);
            let (a, b) = (cols[i - 1], cols[i]);
            let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
            return Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()));
        }
    }
    cols[cols.len() - 1]
}

fn darker(c: Color32, f: f32) -> Color32 {
    Color32::from_rgb((c.r() as f32 * f) as u8, (c.g() as f32 * f) as u8, (c.b() as f32 * f) as u8)
}

/// Small random numbers for the wind particles (splitmix64), kept between frames.
struct Rng(u64);
impl Rng {
    fn seeded() -> Rng {
        Rng(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1))
    }
    /// 0.0 ..< 1.0
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Draw a thin line into the trail picture (keeping the brighter value where lines cross).
fn line_into(t: &mut Trails, a: Pos2, b: Pos2, alpha: u8) {
    let d = b - a;
    let steps = d.x.abs().max(d.y.abs()).ceil().max(1.0) as usize;
    for k in 0..=steps {
        let q = a + d * (k as f32 / steps as f32);
        if q.x < 0.0 || q.y < 0.0 {
            continue;
        }
        let (x, y) = (q.x as usize, q.y as usize);
        if x < t.w && y < t.h {
            let px = &mut t.alpha[y * t.w + x];
            *px = (*px).max(alpha);
        }
    }
}

// ---- land filling (even-odd scanline fill of the outlines in view) ----------------------------

fn land_mask(m: &MapState, w: usize, h: usize) -> Vec<bool> {
    let mut edges: Vec<(f32, f32, f32, f32)> = Vec::new(); // y0 < y1: (y0, y1, x at y0, dx/dy)
    let (west, east) = (m.lon_at(m.rect.left()), m.lon_at(m.rect.right()));
    let to = |x: f64, y: f64| (m.sx(x) - m.rect.left(), m.sy(y) - m.rect.top());
    for r in mapgrid::land() {
        for shift in [0.0, 360.0, -360.0] {
            if (r.max_lon as f64 + shift) < west || (r.min_lon as f64 + shift) > east {
                continue;
            }
            let n = r.pts.len();
            for i in 0..n {
                let (a, b) = (r.pts[i], r.pts[(i + 1) % n]);
                let (ax, ay) = to(a.0 as f64 + shift, a.1 as f64);
                let (bx, by) = to(b.0 as f64 + shift, b.1 as f64);
                if (ay - by).abs() < 1e-6 {
                    continue;
                }
                let (x0, y0, x1, y1) = if ay < by { (ax, ay, bx, by) } else { (bx, by, ax, ay) };
                if y1 < 0.0 || y0 > h as f32 {
                    continue;
                }
                edges.push((y0, y1, x0, (x1 - x0) / (y1 - y0)));
            }
        }
    }
    edges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = vec![false; w * h];
    let mut active: Vec<usize> = Vec::new();
    let mut next = 0;
    let mut xs: Vec<f32> = Vec::new();
    for row in 0..h {
        let y = row as f32 + 0.5;
        while next < edges.len() && edges[next].0 <= y {
            active.push(next);
            next += 1;
        }
        active.retain(|&e| edges[e].1 > y);
        xs.clear();
        for &e in &active {
            let (y0, _, x0, k) = edges[e];
            if y >= y0 {
                xs.push(x0 + (y - y0) * k);
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        for pair in xs.chunks(2) {
            if pair.len() < 2 {
                break;
            }
            let a = (pair[0] - 0.5).ceil().max(0.0) as usize;
            let b = ((pair[1] - 0.5).floor() + 1.0).clamp(0.0, w as f32) as usize;
            for x in a..b.min(w) {
                out[row * w + x] = true;
            }
        }
    }
    out
}

// ---- isobars (marching squares on a smoothed grid) and highs / lows --------------------------

type Contours = (Vec<(i32, Vec<[f32; 4]>)>, Vec<(f64, f64, f32, bool)>);

fn contours(g: &MapGrid, time: f64) -> Contours {
    let f = g.frame_at(Field::Pressure, time);
    let up = 4;
    let (rows, cols) = (g.rows, g.cols);
    let rr = (rows - 1) * up + 1;
    let cc = (cols - 1) * up + 1;
    let mut fine = vec![0.0_f32; rr * cc];
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for r in 0..rr {
        for c in 0..cc {
            let v = bicubic(&f, rows, cols, r as f64 / up as f64, c as f64 / up as f64);
            fine[r * cc + c] = v;
            if !v.is_nan() {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
    }
    if lo > hi {
        return (Vec::new(), Vec::new()); // nothing loaded here yet
    }
    let step = STEP / up as f64;
    let mut levels = Vec::new();
    let mut level = (lo / 4.0).ceil() as i32 * 4;
    while (level as f32) <= hi {
        let lv = level as f32;
        let mut segs = Vec::new();
        for r in 0..rr - 1 {
            for c in 0..cc - 1 {
                let (a, b, d, e) = (fine[r * cc + c], fine[r * cc + c + 1], fine[(r + 1) * cc + c], fine[(r + 1) * cc + c + 1]);
                if a.is_nan() || b.is_nan() || d.is_nan() || e.is_nan() {
                    continue;
                }
                let idx = (a > lv) as u8 | ((b > lv) as u8) << 1 | ((e > lv) as u8) << 2 | ((d > lv) as u8) << 3;
                if idx == 0 || idx == 15 {
                    continue;
                }
                let (r, c) = (r as f64, c as f64);
                let bottom = (r, c + frac(a, b, lv));
                let right = (r + frac(b, e, lv), c + 1.0);
                let top = (r + 1.0, c + frac(d, e, lv));
                let left = (r + frac(a, d, lv), c);
                let pairs: &[((f64, f64), (f64, f64))] = &match idx {
                    1 | 14 => vec![(left, bottom)],
                    2 | 13 => vec![(bottom, right)],
                    3 | 12 => vec![(left, right)],
                    4 | 11 => vec![(top, right)],
                    6 | 9 => vec![(bottom, top)],
                    7 | 8 => vec![(left, top)],
                    5 => vec![(left, top), (bottom, right)],
                    10 => vec![(left, bottom), (top, right)],
                    _ => vec![],
                };
                for (p, q) in pairs {
                    let to = |pt: (f64, f64)| ((g.west + pt.1 * step) as f32, merc_y(g.south + pt.0 * step) as f32);
                    let (p, q) = (to(*p), to(*q));
                    segs.push([p.0, p.1, q.0, q.1]);
                }
            }
        }
        levels.push((level, segs));
        level += 4;
    }
    // highs and lows: local extremes on the raw grid
    let mut hl = Vec::new();
    let rad: i32 = 3;
    for r in 1..rows - 1 {
        for c in 1..cols - 1 {
            let v = f[r * cols + c];
            // not beside a part that is still loading: the real extreme may lie there
            if (r - 1..=r + 1).any(|r| (c - 1..=c + 1).any(|c| f[r * cols + c].is_nan())) {
                continue;
            }
            let (mut is_max, mut is_min) = (v >= 1012.0, v <= 1010.0);
            'outer: for dr in -rad..=rad {
                for dc in -rad..=rad {
                    if !(is_max || is_min) {
                        break 'outer;
                    }
                    let (r2, c2) = (r as i32 + dr, c as i32 + dc);
                    if (dr == 0 && dc == 0) || r2 < 0 || c2 < 0 || r2 >= rows as i32 || c2 >= cols as i32 {
                        continue;
                    }
                    let o = f[r2 as usize * cols + c2 as usize];
                    if o.is_nan() {
                        continue;
                    }
                    let earlier = dr < 0 || (dr == 0 && dc < 0);
                    if o > v || (o == v && earlier) {
                        is_max = false;
                    }
                    if o < v || (o == v && earlier) {
                        is_min = false;
                    }
                }
            }
            if is_max || is_min {
                hl.push((g.south + r as f64 * STEP, g.west + c as f64 * STEP, v, is_max));
            }
        }
    }
    (levels, hl)
}

fn frac(a: f32, b: f32, level: f32) -> f64 {
    if a == b {
        0.5
    } else {
        ((level - a) / (b - a)).clamp(0.0, 1.0) as f64
    }
}

/// Catmull-Rom interpolation of the coarse grid, for smooth isobars.
fn bicubic(g: &[f32], rows: usize, cols: usize, row: f64, col: f64) -> f32 {
    let (r1, c1) = (row.floor() as i64, col.floor() as i64);
    let (fr, fc) = (row - r1 as f64, col - c1 as f64);
    let at = |r: i64, c: i64| g[r.clamp(0, rows as i64 - 1) as usize * cols + c.clamp(0, cols as i64 - 1) as usize] as f64;
    let mut v = [0.0; 4];
    for (k, i) in (-1..=2).enumerate() {
        let r = r1 + i;
        v[k] = cr(at(r, c1 - 1), at(r, c1), at(r, c1 + 1), at(r, c1 + 2), fc);
    }
    cr(v[0], v[1], v[2], v[3], fr) as f32
}

fn cr(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    0.5 * ((2.0 * p1) + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t * t * t)
}

// ---- satellite and radar pictures ----------------------------------------------------------

fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30))).http_status_as_error(false).build().into();
    let mut r = agent.get(url).header("User-Agent", crate::net::APP_UA).call().map_err(|e| e.to_string())?;
    let status = r.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    r.body_mut().with_config().limit(32 * 1024 * 1024).read_to_vec().map_err(|e| e.to_string())
}


/// One Himawari picture for the view (with a margin), from NASA GIBS WMS. It is asked for in
/// plain latitude/longitude and redrawn in Web Mercator here: the service's own Mercator
/// picture leaves out a strip beside the date line. A view over the date line takes two.
fn sat_frame(view: [f64; 4], view_w: f32, time: i64, visible: bool) -> Result<Picture, String> {
    let (mut west, mut east) = (view[0], view[2]);
    let (mut north, mut south) = (merc_y(view[1]), merc_y(view[3]));
    let (mx, my) = (((east - west) * 0.1).min((359.0 - (east - west)) / 2.0).max(0.0), (north - south) * 0.1);
    west -= mx;
    east += mx;
    north = (north + my).min(merc_y(85.0));
    south = (south - my).max(merc_y(-85.0));
    let mut w = (1400.0_f64).min(view_w as f64 * 1.2) as i64;
    let mut h = ((w as f64 * (north - south) / (east - west)) as i64).max(1);
    if h > 2000 {
        h = 2000;
        w = (h as f64 * (east - west) / (north - south)) as i64;
    }
    let layer = if visible { "Himawari_AHI_Band3_Red_Visible_1km" } else { "Himawari_AHI_Band13_Clean_Infrared" };
    let when = chrono::DateTime::from_timestamp(time, 0).ok_or("time")?.format("%Y-%m-%dT%H:%M:00Z");
    let (w, h) = (w.max(1) as usize, h.max(1) as usize);
    let (lat_n, lat_s) = (lat_of(north), lat_of(south));
    let mut px = vec![Color32::BLACK; w * h];
    let mut last = Err("no picture".to_string());
    for (x0, x1, shift) in date_line_parts(west, east, w) {
        let lon = |x: usize| west + (east - west) * x as f64 / w as f64 + shift;
        let url = format!(
            "https://gibs.earthdata.nasa.gov/wms/epsg4326/best/wms.cgi?SERVICE=WMS&REQUEST=GetMap&VERSION=1.1.1&LAYERS={layer}&STYLES=&FORMAT=image/jpeg&SRS=EPSG:4326&BBOX={:.4},{lat_s:.4},{:.4},{lat_n:.4}&WIDTH={}&HEIGHT={h}&TIME={when}",
            lon(x0).max(-180.0),
            lon(x1).min(180.0),
            x1 - x0
        );
        let img = match fetch(&url).and_then(|b| image::load_from_memory(&b).map_err(|e| e.to_string())) {
            Ok(i) => i.to_rgb8(),
            Err(e) => {
                if last.is_err() {
                    last = Err(e);
                }
                continue;
            }
        };
        if img.width() as usize != x1 - x0 || img.height() == 0 {
            continue;
        }
        last = Ok(());
        let rows = img.height() as f64;
        for y in 0..h {
            let lat = lat_of(north - (north - south) * (y as f64 + 0.5) / h as f64);
            let from = ((lat_n - lat) / (lat_n - lat_s) * rows).clamp(0.0, rows - 1.0) as u32;
            for x in x0..x1 {
                let p = img.get_pixel((x - x0) as u32, from).0;
                px[y * w + x] = Color32::from_rgb(p[0], p[1], p[2]);
            }
        }
    }
    last?;
    let img = ColorImage { size: [w, h], source_size: vec2(w as f32, h as f32), pixels: px };
    Ok(Picture { img, west, north, east, south })
}

/// Split a picture `w` pixels wide at the date line: pixel columns from..to, and the whole
/// turn that brings their longitudes into -180..180.
fn date_line_parts(west: f64, east: f64, w: usize) -> Vec<(usize, usize, f64)> {
    let first = ((west + 180.0) / 360.0).floor();
    let line = first * 360.0 + 180.0;
    let cut = (((line - west) / (east - west) * w as f64).round().max(0.0) as usize).min(w);
    [(0, cut, -first * 360.0), (cut, w, -(first + 1.0) * 360.0)].into_iter().filter(|p| p.1 > p.0).collect()
}

/// Area within RADAR_RADIUS_KM of the place: west, north (lat), east, south (lat).
fn radar_area(lat: f64, lon: f64) -> [f64; 4] {
    let d_lat = RADAR_RADIUS_KM / 111.0;
    let d_lon = (d_lat / lat.to_radians().cos().max(0.2)).min(80.0);
    [lon - d_lon, (lat + d_lat).min(85.0), lon + d_lon, (lat - d_lat).max(-85.0)]
}

fn tile_y(lat: f64, n: i64) -> i64 {
    let l = lat.clamp(-85.0, 85.0).to_radians();
    ((1.0 - (l.tan() + 1.0 / l.cos()).ln() / std::f64::consts::PI) / 2.0 * n as f64).floor() as i64
}

/// Radar for the view, clipped to the area around the place: 512-pixel RainViewer tiles fetched
/// together and stitched into one picture. None when the view is outside the radar area.
fn radar_frame(view: [f64; 4], area: [f64; 4], ppd: f64, base: &str, cache: &Mutex<HashMap<String, Vec<u8>>>) -> Result<Option<Picture>, String> {
    let shift = (((view[0] + view[2]) / 2.0 - (area[0] + area[2]) / 2.0) / 360.0).round() * 360.0;
    let b = [view[0].max(area[0] + shift), view[1].min(area[1]), view[2].min(area[2] + shift), view[3].max(area[3])];
    if b[0] >= b[2] || b[3] >= b[1] {
        return Ok(None);
    }
    let mut z = ((ppd * 360.0 / 512.0).log2() + 0.4).floor().clamp(1.0, 7.0) as i64;
    let (mut n, mut x0, mut x1, mut y0, mut y1);
    loop {
        n = 1i64 << z;
        x0 = ((b[0] + 180.0) / 360.0 * n as f64).floor() as i64;
        x1 = ((b[2] + 180.0) / 360.0 * n as f64).floor() as i64;
        y0 = tile_y(b[1], n).max(0);
        y1 = tile_y(b[3], n).min(n - 1);
        if (x1 - x0 + 1) * (y1 - y0 + 1) <= 16 || z <= 1 {
            break;
        }
        z -= 1; // too many tiles: one zoom level coarser
    }
    let (cols, rows) = ((x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32);
    let tiles: Vec<Option<Vec<u8>>> = std::thread::scope(|sc| {
        let handles: Vec<_> = (y0..=y1)
            .flat_map(|ty| (x0..=x1).map(move |tx| (tx, ty)))
            .map(|(tx, ty)| {
                let url = format!("{base}/512/{z}/{}/{ty}/2/1_1.png", tx.rem_euclid(n));
                sc.spawn(move || {
                    if let Some(b) = cache.lock().ok().and_then(|c| c.get(&url).cloned()) {
                        return Some(b);
                    }
                    let b = fetch(&url).ok()?;
                    if let Ok(mut c) = cache.lock() {
                        if c.len() > 600 {
                            c.clear();
                        }
                        c.insert(url, b.clone());
                    }
                    Some(b)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    let shrink = (1600.0 / (cols.max(rows) as f32 * 512.0)).min(1.0);
    let ts = ((512.0 * shrink) as u32).max(1);
    let mut out = image::RgbaImage::new(cols * ts, rows * ts);
    for (k, t) in tiles.into_iter().enumerate() {
        let Some(bytes) = t else { continue };
        let Ok(img) = image::load_from_memory(&bytes) else { continue };
        let mut img = img.to_rgba8();
        if ts != img.width() {
            img = image::imageops::resize(&img, ts, ts, image::imageops::FilterType::Triangle);
        }
        let (cx, cy) = (k as u32 % cols, k as u32 / cols);
        image::imageops::overlay(&mut out, &img, (cx * ts) as i64, (cy * ts) as i64);
    }
    let west = x0 as f64 / n as f64 * 360.0 - 180.0;
    let east = (x1 + 1) as f64 / n as f64 * 360.0 - 180.0;
    let north = (std::f64::consts::PI * (1.0 - 2.0 * y0 as f64 / n as f64)).to_degrees();
    let south = (std::f64::consts::PI * (1.0 - 2.0 * (y1 + 1) as f64 / n as f64)).to_degrees();
    // clear everything outside the radar area so its edge is clean
    let (w, h) = (out.width() as f64, out.height() as f64);
    let (ppx, ppy) = (w / (east - west), h / (north - south));
    let ax0 = ((area[0] + shift - west) * ppx).max(0.0);
    let ax1 = ((area[2] + shift - west) * ppx).min(w);
    let ay0 = ((north - merc_y(area[1])) * ppy).max(0.0);
    let ay1 = ((north - merc_y(area[3])) * ppy).min(h);
    for (x, y, px) in out.enumerate_pixels_mut() {
        let (x, y) = (x as f64, y as f64);
        if x < ax0 || x >= ax1 || y < ay0 || y >= ay1 {
            px.0[3] = 0;
        }
    }
    let size = [out.width() as usize, out.height() as usize];
    Ok(Some(Picture { img: ColorImage::from_rgba_unmultiplied(size, out.as_raw()), west, north, east, south }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-frame pressure grid from the equator and Greenwich.
    fn grid(rows: usize, cols: usize, pressure: Vec<f32>) -> MapGrid {
        let blank = Vec::new;
        let window = mapgrid::Window { r0: 34, r1: 34 + rows as i32 - 1, c0: 72, c1: 72 + cols as i32 - 1 };
        MapGrid { window, south: 0.0, west: 0.0, rows, cols, times: vec![0], pressure: vec![pressure], u: blank(), v: blank(), speed: blank(), cloud: blank() }
    }

    #[test]
    fn satellite_split_at_the_date_line() {
        assert_eq!(date_line_parts(100.0, 170.0, 700), vec![(0, 700, 0.0)]);
        assert_eq!(date_line_parts(100.0, 200.0, 1000), vec![(0, 800, 0.0), (800, 1000, -360.0)]);
        assert_eq!(date_line_parts(-200.0, -100.0, 1000), vec![(0, 200, 360.0), (200, 1000, 0.0)]);
        assert_eq!(date_line_parts(190.0, 200.0, 10), vec![(0, 10, -360.0)]);
    }

    #[test]
    fn isobars_follow_a_simple_field() {
        // pressure rising to the east: 1000 at the west edge, +1 hPa per column
        let f: Vec<f32> = (0..19 * 27).map(|i| 1000.0 + (i % 27) as f32).collect();
        let g = grid(19, 27, f);
        let (levels, _) = contours(&g, 0.0);
        let lv: Vec<i32> = levels.iter().map(|l| l.0).collect();
        assert_eq!(lv, vec![1000, 1004, 1008, 1012, 1016, 1020, 1024]);
        // the 1008 hPa line runs north-south at column 8 = 20° E
        let segs = &levels.iter().find(|l| l.0 == 1008).unwrap().1;
        assert!(!segs.is_empty());
        assert!(segs.iter().all(|s| (s[0] - 20.0).abs() < 0.01 && (s[2] - 20.0).abs() < 0.01));
    }

    #[test]
    fn highs_and_lows() {
        let mut f = vec![1011.0_f32; 19 * 27];
        f[9 * 27 + 13] = 1030.0; // a high in the middle
        f[4 * 27 + 5] = 990.0; // a low
        assert!(contours(&grid(19, 27, vec![f32::NAN; 19 * 27]), 0.0).0.is_empty()); // nothing loaded
        let (_, hl) = contours(&grid(19, 27, f), 0.0);
        assert!(hl.contains(&(22.5, 32.5, 1030.0, true)), "{hl:?}");
        assert!(hl.contains(&(10.0, 12.5, 990.0, false)), "{hl:?}");
        assert_eq!(hl.len(), 2);
    }

    #[test]
    fn land_fill_is_land() {
        let mut m = MapState::new(Mode::Sat, 51.5, -0.13, 0);
        m.gen += 1; // ignore the background loads started by new()
        m.rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1500.0, 740.0));
        m.cx = 10.0;
        m.cy = merc_y(55.0);
        m.scale = 9.0;
        let (w, h) = (1500, 740);
        let mask = land_mask(&m, w, h);
        let at = |lat: f64, lon: f64| {
            let (x, y) = (m.sx(lon) as usize, m.sy(merc_y(lat)) as usize);
            mask[y * w + x]
        };
        for (name, lat, lon, land) in [("London", 51.5, -0.13, true), ("Moscow", 55.75, 37.6, true), ("Greenland", 72.0, -40.0, true), ("Atlantic", 45.0, -30.0, false), ("North Sea", 56.0, 3.0, false), ("Labrador Sea", 58.0, -55.0, false), ("Baltic", 58.0, 20.0, false)] {
            assert_eq!(at(lat, lon), land, "{name}");
        }
    }

    #[test]
    fn colour_ramp_and_radar_tiles() {
        assert_eq!(ramp(960.0, &BARO_STOPS, &BARO_COLORS), BARO_COLORS[0]);
        assert_eq!(ramp(1050.0, &BARO_STOPS, &BARO_COLORS), BARO_COLORS[5]);
        assert_eq!(tile_y(0.0, 2), 1);
        assert_eq!(tile_y(80.0, 4), 0);
        let a = radar_area(51.5, 0.0);
        assert!(a[0] < -40.0 && a[2] > 40.0 && a[1] <= 85.0);
    }
}
