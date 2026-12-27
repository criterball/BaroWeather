//! BaroWeather main window: dashboard (as the Android tablet-landscape layout,
//! single column when narrow), history, favorites, search, symptoms, settings.

use crate::draw;
use crate::extras::{self, Extras};
use crate::fmt;
use crate::history::{self, HistState, Metric, Window};
use crate::maps::{self, MapState};
use crate::model::{self, Evaluation, Series, WeatherData};
use crate::net;
use crate::store::{self, Place, Settings, Symptom, SYMPTOM_TAGS};
use crate::tempgraph::{self, TempView};
use crate::theme::{self, Palette};
use baroweather_core::pressure::AlertLevel;
use baroweather_core::weather;
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Stroke};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

const AUTO_REFRESH: Duration = Duration::from_secs(30 * 60);
const ACK_SECONDS: i64 = 60 * 60;
/// Rain-soon note, warnings, air quality and moon: at most every 10 minutes (as on Android).
const EXTRAS_EVERY: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Dashboard,
    History,
    Favorites,
    Search,
    Symptoms,
    Settings,
    Temp,
    Map,
}

enum Msg {
    Weather(Place, Result<WeatherData, String>),
    Series(Place, Result<Series, String>),
    Search(Result<Vec<Place>, String>),
    Extras(Place, Extras),
}

struct Shot {
    path: PathBuf,
    frames: u32,
    requested: bool,
}

pub struct App {
    s: Settings,
    pal: Palette,
    data: Option<WeatherData>,
    eval: Option<Evaluation>,
    error: Option<String>,
    jobs: Vec<Receiver<Msg>>,
    last_refresh: Option<Instant>,
    page: Page,
    series: Option<(Place, Series)>,
    hist: HistState,
    search_q: String,
    search_res: Vec<Place>,
    search_star: bool,
    symptoms: Vec<Symptom>,
    sym_mask: u32,
    sym_note: String,
    why: bool,
    sel_hour: Option<usize>,
    sel_day: Option<usize>,
    status: Option<String>,
    png_export: Option<(PathBuf, Rect)>,
    chart_rect: Option<Rect>,
    shot: Option<Shot>,
    applied_theme: Option<usize>,
    /// Extras for this place and when they were fetched.
    extras: Option<(Place, Extras, Instant)>,
    extras_loading: bool,
    extras_dialog: bool,
    temp_view: TempView,
    map: Option<MapState>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let s = store::load_settings();
        let pal = theme::palette(s.theme);
        theme::apply(&cc.egui_ctx, &pal);
        // Explanations appear after hovering for 3 seconds (they are extra help, not clutter).
        cc.egui_ctx.style_mut(|st| st.interaction.tooltip_delay = 3.0);
        let mut app = App {
            pal,
            data: None,
            eval: None,
            error: None,
            jobs: Vec::new(),
            last_refresh: None,
            page: Page::Dashboard,
            series: None,
            hist: HistState::default(),
            search_q: String::new(),
            search_res: Vec::new(),
            search_star: false,
            symptoms: store::load_symptoms(),
            sym_mask: 0,
            sym_note: String::new(),
            why: false,
            sel_hour: None,
            sel_day: None,
            status: None,
            png_export: None,
            chart_rect: None,
            shot: std::env::var_os("BAROWEATHER_SCREENSHOT").map(|p| Shot { path: p.into(), frames: 0, requested: false }),
            applied_theme: None,
            extras: None,
            extras_loading: false,
            extras_dialog: false,
            temp_view: TempView::default(),
            map: None,
            s,
        };
        app.refresh();
        app
    }

    fn save(&mut self) {
        if let Err(e) = store::save_settings(&self.s) {
            self.status = Some(format!("Settings could not be saved: {e}"));
        }
    }

    fn refresh(&mut self) {
        let (tx, rx) = channel();
        let p = self.s.place.clone();
        std::thread::spawn(move || {
            let r = net::fetch_weather(&p);
            let _ = tx.send(Msg::Weather(p, r));
        });
        self.jobs.push(rx);
        self.last_refresh = Some(Instant::now());
    }

    fn load_series(&mut self) {
        let (tx, rx) = channel();
        let p = self.s.place.clone();
        std::thread::spawn(move || {
            let r = net::fetch_series(&p);
            let _ = tx.send(Msg::Series(p, r));
        });
        self.jobs.push(rx);
    }

    /// The rain-soon note, warnings, air quality and moon for the current place.
    fn load_extras(&mut self, force: bool) {
        let p = self.s.place.clone();
        let fresh = self.extras.as_ref().is_some_and(|(q, _, t)| q.same_spot(&p) && t.elapsed() < EXTRAS_EVERY);
        if self.extras_loading || (fresh && !force) {
            return;
        }
        let offset = self.data.as_ref().and_then(|d| d.utc_offset).unwrap_or_else(|| chrono::Local::now().offset().local_minus_utc());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let e = extras::fetch(p.latitude, p.longitude, offset);
            let _ = tx.send(Msg::Extras(p, e));
        });
        self.jobs.push(rx);
        self.extras_loading = true;
    }

    /// Extras only when they belong to the place shown.
    fn extras_here(&self) -> Option<&Extras> {
        self.extras.as_ref().filter(|(p, _, _)| p.same_spot(&self.s.place)).map(|(_, e, _)| e)
    }

    fn search(&mut self) {
        let (tx, rx) = channel();
        let q = self.search_q.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Search(net::search(&q)));
        });
        self.jobs.push(rx);
    }

    fn switch_place(&mut self, p: Place) {
        self.s.place = Place { starred: false, ..p };
        self.save();
        self.data = None;
        self.eval = None;
        self.series = None;
        self.sel_hour = None;
        self.sel_day = None;
        self.extras = None;
        self.temp_view = TempView::default();
        self.map = None;
        self.page = Page::Dashboard;
        self.refresh();
    }

    fn poll(&mut self) {
        let mut done = Vec::new();
        for (i, rx) in self.jobs.iter().enumerate() {
            match rx.try_recv() {
                Ok(m) => done.push((i, Some(m))),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => done.push((i, None)),
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        for (i, m) in done.into_iter().rev() {
            self.jobs.remove(i);
            match m {
                Some(Msg::Weather(p, r)) if p.same_spot(&self.s.place) => match r {
                    Ok(d) => {
                        self.error = None;
                        self.apply_weather(d);
                    }
                    Err(e) => self.error = Some(e),
                },
                Some(Msg::Series(p, r)) if p.same_spot(&self.s.place) => match r {
                    Ok(sr) => self.series = Some((p, sr)),
                    Err(e) => self.status = Some(format!("History unavailable: {e}")),
                },
                Some(Msg::Extras(p, e)) => {
                    self.extras_loading = false;
                    if p.same_spot(&self.s.place) {
                        self.extras = Some((p, e, Instant::now()));
                    }
                }
                Some(Msg::Search(r)) => match r {
                    Ok(v) => {
                        if v.is_empty() {
                            self.status = Some("No matching place — check the spelling.".into());
                        }
                        self.search_res = v;
                    }
                    Err(e) => self.status = Some(e),
                },
                _ => {}
            }
        }
    }

    fn apply_weather(&mut self, d: WeatherData) {
        let prev = (self.s.previous_level != 0).then(|| AlertLevel::from_id(self.s.previous_level));
        let e = model::evaluate(&d, self.s.config(), prev);
        let level = e.assessment.level;
        self.s.previous_level = level.id();
        // Quiet alert: once per warning level, respecting the 1-hour Ack.
        let now = model::now_unix();
        if !level.is_warning() {
            self.s.last_notification_level = 0;
        } else if self.s.notifications_enabled && level.id() != self.s.last_notification_level && now >= self.s.ack_until && self.shot.is_none() {
            notify(e.assessment.title, &format!("{} — {}", self.s.place.name, e.assessment.message));
            self.s.last_notification_level = level.id();
            self.s.last_notification_time = now;
        }
        self.save();
        self.eval = Some(e);
        self.data = Some(d);
        self.load_extras(false);
    }
}

/// Windows notification (a tray balloon, shown as a toast on Windows 10/11).
fn notify(title: &str, body: &str) {
    crate::winnotify::show(title, body);
}

fn card(ui: &mut egui::Ui, c: &Palette, raised: bool, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(if raised { c.surface_raised } else { c.surface })
        .stroke(Stroke::new(1.0_f32, c.divider.gamma_multiply(0.6)))
        .corner_radius(14.0_f32)
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
    ui.add_space(10.0);
}

fn chip(ui: &mut egui::Ui, c: &Palette, text: &str, col: Color32) -> egui::Response {
    egui::Frame::new()
        .fill(col.gamma_multiply(0.18))
        .stroke(Stroke::new(1.0_f32, col))
        .corner_radius(10.0_f32)
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.5).color(c.text));
        })
        .response
        .interact(Sense::hover())
}

/// A label that explains itself after the hover delay.
fn tip(r: egui::Response, text: &str) -> egui::Response {
    r.on_hover_text(text)
}

fn detail_help(k: &str) -> &'static str {
    match k {
        "Wind" => "Average wind speed and the direction it blows from; gusts are short peaks",
        "Humidity" => "Relative humidity. Dew point: the temperature at which the air would be saturated",
        "UV index" => "Sunburn risk this hour: 0–2 low, 3–5 moderate, 6–7 high, 8–10 very high, 11+ extreme",
        "Visibility" => "How far you can see clearly",
        "Sun" => "Sunrise – sunset today and the length of daylight",
        "Precipitation now" => "Rain or snow falling this hour",
        "Rain today" => "Total rain expected over today",
        "Cloud cover" => "Share of the sky covered by cloud",
        "Surface pressure" => "Actual air pressure at ground level (depends on altitude)",
        "Sea-level pressure" => "Pressure adjusted to sea level, so places at different heights compare fairly — used for all warnings",
        "Coordinates" => "Latitude, longitude of the selected place",
        "Elevation" => "Height above sea level used by the weather model",
        "Data source" => "Open-Meteo was unavailable, so this forecast comes from MET Norway",
        "Air quality" => "Fine particles (PM2.5) now, from Open-Meteo air quality. Australian categories: Good below 25, Fair 25–50, Poor 50–100, Very poor 100–300, Extremely poor 300+ µg/m³",
        "Moon" => "Moon phase and how much of it is lit; moonrise and moonset today at this place (MET Norway)",
        _ => "",
    }
}

fn label2(ui: &mut egui::Ui, c: &Palette, t: impl Into<String>) {
    ui.label(RichText::new(t.into()).size(12.5).color(c.text2));
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::winnotify::cleanup();
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        crate::winnotify::remember_window(frame);
        self.poll();
        if self.applied_theme != Some(self.s.theme) {
            self.pal = theme::palette(self.s.theme);
            theme::apply(ctx, &self.pal);
            self.applied_theme = Some(self.s.theme);
        }
        if (ctx.zoom_factor() - self.s.text_scale).abs() > 0.001 {
            ctx.set_zoom_factor(self.s.text_scale);
        }
        if self.jobs.is_empty() && self.last_refresh.is_some_and(|t| t.elapsed() > AUTO_REFRESH) {
            self.refresh();
        }
        ctx.request_repaint_after(if self.jobs.is_empty() { Duration::from_secs(30) } else { Duration::from_millis(100) });
        self.screenshots(ctx);

        let c = self.pal;
        egui::TopBottomPanel::top("toolbar").frame(egui::Frame::new().fill(c.surface).inner_margin(egui::Margin::symmetric(14, 8))).show(ctx, |ui| self.toolbar(ui));
        if !self.jobs.is_empty() {
            egui::TopBottomPanel::top("progress").exact_height(3.0).frame(egui::Frame::new()).show(ctx, |ui| {
                let r = ui.max_rect();
                let t = ctx.input(|i| i.time) as f32;
                let x = r.left() + (t * 0.6).fract() * r.width();
                ui.painter().rect_filled(Rect::from_min_max(pos2(x, r.top()), pos2((x + r.width() * 0.25).min(r.right()), r.bottom())), 0.0, c.accent);
            });
        }
        egui::TopBottomPanel::top("banner").frame(egui::Frame::new()).show(ctx, |ui| self.banner(ui));
        if self.extras_here().is_some_and(|e| e.rain_note.is_some() || !e.warnings.is_empty()) {
            egui::TopBottomPanel::top("notice").frame(egui::Frame::new()).show(ctx, |ui| self.notice(ui));
        }
        let starred: Vec<Place> = self.s.places.iter().filter(|p| p.starred).cloned().collect();
        if !starred.is_empty() && self.page == Page::Dashboard {
            egui::TopBottomPanel::top("chips").frame(egui::Frame::new().fill(c.background).inner_margin(egui::Margin::symmetric(14, 6))).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for p in starred {
                        let on = p.same_spot(&self.s.place);
                        if ui.selectable_label(on, format!("★ {}", p.name)).on_hover_text(p.label()).clicked() && !on {
                            self.switch_place(p);
                        }
                    }
                });
            });
        }
        if let Some(st) = self.status.clone() {
            egui::TopBottomPanel::bottom("status").frame(egui::Frame::new().fill(c.surface).inner_margin(egui::Margin::symmetric(14, 6))).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(st).size(13.0).color(c.text2));
                    if ui.small_button("×").clicked() {
                        self.status = None;
                    }
                });
            });
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(c.background).inner_margin(egui::Margin::same(14))).show(ctx, |ui| match self.page {
            Page::Dashboard => self.dashboard(ui),
            Page::History => self.history_page(ui),
            Page::Favorites => self.favorites_page(ui),
            Page::Search => self.search_page(ui),
            Page::Symptoms => self.symptoms_page(ui),
            Page::Settings => self.settings_page(ui),
            Page::Temp => self.temp_page(ui),
            Page::Map => self.map_page(ui),
        });
        self.why_dialog(ctx);
        self.extras_dialog(ctx);
    }
}

impl App {
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        ui.horizontal(|ui| {
            if self.page != Page::Dashboard && ui.button("⬅ Back").clicked() {
                self.page = Page::Dashboard;
            }
            ui.label(RichText::new("BaroWeather").size(19.0).strong().color(c.accent));
            ui.add_space(8.0);
            if ui.button(format!("🔍 {}", self.s.place.label())).on_hover_text("Search for a place").clicked() {
                self.search_star = false;
                self.page = Page::Search;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.selectable_label(self.page == Page::Settings, "Settings").on_hover_text("Units, alert thresholds, notifications, text size, themes").clicked() {
                    self.page = Page::Settings;
                }
                if ui.selectable_label(self.page == Page::Symptoms, "Symptoms").on_hover_text("Private symptom log, saved with the pressure at the time").clicked() {
                    self.page = Page::Symptoms;
                }
                if ui.selectable_label(self.page == Page::History, "History").on_hover_text("Long-range pressure and UV charts, and the temperature forecast").clicked() {
                    self.open_history(self.hist.metric);
                }
                if ui.selectable_label(self.page == Page::Favorites, "★ Favorites").on_hover_text("Starred places — also shown as chips under the toolbar").clicked() {
                    self.page = Page::Favorites;
                }
                if ui.add_enabled(self.jobs.is_empty(), egui::Button::new("⟳ Refresh")).on_hover_text("Fetch the latest forecast now (it also refreshes every 30 minutes)").clicked() {
                    self.refresh();
                    self.load_extras(true);
                }
            });
        });
    }

    fn open_history(&mut self, metric: Metric) {
        self.hist.metric = metric;
        self.page = Page::History;
        if self.series.as_ref().is_none_or(|(p, _)| !p.same_spot(&self.s.place)) {
            self.load_series();
        }
    }

    fn banner(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        let Some(e) = &self.eval else { return };
        let a = &e.assessment;
        let now = model::now_unix();
        let acked = now < self.s.ack_until;
        let w = ui.available_width();
        if a.level.is_warning() && self.s.banner_enabled && !acked {
            let falling = matches!(a.level, AlertLevel::LowNow | AlertLevel::IncomingLow);
            let (rect, bresp) = ui.allocate_exact_size(vec2(w, 78.0), Sense::hover());
            tip(bresp, "Pressure warning: low or very high pressure now, or a fall/rise or threshold crossing expected within 12 hours. Values: now · change over 3 h and 12 h · forecast range for the next 12 h.");
            let p = ui.painter_at(rect);
            draw::gradient(&p, rect, c.alert, c.alert_deep);
            draw::banner_icon(&p, Rect::from_min_size(rect.min + vec2(14.0, 15.0), vec2(48.0, 48.0)), falling);
            let sub = format!(
                "{} · {} in 3 h · {} in 12 h · next 12 h {}–{}",
                fmt::pressure(&self.s, e.current),
                fmt::signed(e.current - e.h3),
                fmt::signed(e.current - e.h12),
                fmt::pressure(&self.s, e.forecast_min),
                fmt::pressure(&self.s, e.forecast_max)
            );
            p.text(rect.min + vec2(76.0, 14.0), Align2::LEFT_TOP, a.title, FontId::proportional(20.0), Color32::WHITE);
            p.text(rect.min + vec2(76.0, 44.0), Align2::LEFT_TOP, sub, FontId::proportional(13.5), Color32::WHITE.gamma_multiply(0.92));
            let mut ui2 = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.right() - 220.0, rect.top() + 22.0), rect.right_bottom() - vec2(14.0, 18.0))).layout(Layout::right_to_left(Align::Center)));
            let white = |t: &str| egui::Button::new(RichText::new(t).color(Color32::WHITE).strong()).fill(Color32::from_black_alpha(60)).stroke(Stroke::new(1.0_f32, Color32::WHITE));
            if ui2.add(white("WHY?")).on_hover_text("Explain this warning and the thresholds used").clicked() {
                self.why = true;
            }
            if ui2.add(white("Ack 1 h")).on_hover_text("Hide the banner for one hour").clicked() {
                self.s.ack_until = now + ACK_SECONDS;
                self.save();
            }
        } else {
            let (col, text) = if a.level.is_warning() {
                (c.warm, format!("{} · banner hidden{}", a.title, if acked { " for 1 h" } else { "" }))
            } else {
                let d3 = e.current - e.h3;
                let trend = if d3 < -0.5 { " · falling slowly" } else if d3 > 0.5 { " · rising slowly" } else { "" };
                (c.ok, format!("Pressure steady · {}{trend}", fmt::pressure(&self.s, e.current)))
            };
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
            ui.painter().rect_filled(rect, 0.0_f32, col.gamma_multiply(0.85));
            ui.painter().text(rect.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, text, FontId::proportional(13.5), Color32::WHITE);
            if resp.on_hover_text("No pressure warning right now. Click for how warnings are decided.").clicked() {
                self.why = true;
            }
        }
    }

    fn why_dialog(&mut self, ctx: &egui::Context) {
        if !self.why {
            return;
        }
        let Some(e) = &self.eval else {
            self.why = false;
            return;
        };
        let mut close = false;
        egui::Modal::new(egui::Id::new("why")).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.heading(e.assessment.title);
            ui.add_space(4.0);
            ui.label(&e.assessment.message);
            ui.add_space(6.0);
            ui.label(format!(
                "Warnings: below {} is low, above {} is very high. A fall or rise of {:.1} hPa in 3 h or {:.1} hPa in 12 h, or a forecast crossing a threshold in the next 12 h, counts as incoming. Change these in Settings.",
                fmt::pressure(&self.s, self.s.low_hpa),
                fmt::pressure(&self.s, self.s.high_hpa),
                self.s.drop3_hpa,
                self.s.change12_hpa
            ));
            ui.add_space(6.0);
            ui.label(RichText::new("Informational weather guidance, not medical advice.").strong());
            ui.add_space(6.0);
            close = ui.button("Close").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
        });
        if close {
            self.why = false;
        }
    }

    /// Strip under the pressure banner: official warnings (amber) and rain soon (blue).
    fn notice(&mut self, ui: &mut egui::Ui) {
        let Some(e) = self.extras_here() else { return };
        let mut lines = Vec::new();
        if let Some((first, _)) = e.warnings.first() {
            let more = if e.warnings.len() > 1 { format!("  +{} more", e.warnings.len() - 1) } else { String::new() };
            lines.push(format!("⚠ {first}{more}"));
        }
        if let Some(r) = &e.rain_note {
            lines.push(format!("☂ {r}"));
        }
        let col = if e.warnings.is_empty() { Color32::from_rgb(0x1E, 0x5B, 0xB8) } else { Color32::from_rgb(0xB4, 0x53, 0x09) };
        let tip_text = if e.warnings.is_empty() {
            "Rain expected soon at this place, from the 15-minute forecast. Click for the next 2 hours."
        } else {
            "Current Bureau of Meteorology warnings for this state (land warnings only). Click for the list and links."
        };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0 + 20.0 * lines.len() as f32), Sense::click());
        ui.painter().rect_filled(rect, 0.0_f32, col);
        for (i, l) in lines.iter().enumerate() {
            ui.painter().text(rect.left_top() + vec2(14.0, 4.0 + 20.0 * i as f32), Align2::LEFT_TOP, l, FontId::proportional(13.5), Color32::WHITE);
        }
        if resp.on_hover_text(tip_text).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.extras_dialog = true;
        }
    }

    fn extras_dialog(&mut self, ctx: &egui::Context) {
        if !self.extras_dialog {
            return;
        }
        let Some(e) = self.extras_here().cloned() else {
            self.extras_dialog = false;
            return;
        };
        let mut close = false;
        egui::Modal::new(egui::Id::new("extras")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.heading(match &e.warnings_state {
                Some(st) if !e.warnings.is_empty() => format!("Bureau of Meteorology warnings · {st}"),
                _ => "Rain soon".into(),
            });
            ui.add_space(6.0);
            if let Some(r) = &e.rain_note {
                ui.label(RichText::new(format!("☂ {r}")).strong());
                ui.label(RichText::new(&e.rain_detail).monospace().size(12.5));
                ui.add_space(6.0);
            }
            for (title, link) in &e.warnings {
                if link.is_empty() {
                    ui.label(format!("⚠ {title}"));
                } else {
                    ui.hyperlink_to(format!("⚠ {title}"), link).on_hover_text("Open the warning on the Bureau of Meteorology website");
                }
            }
            ui.add_space(8.0);
            close = ui.button("Close").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
        });
        if close {
            self.extras_dialog = false;
        }
    }

    fn dashboard(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        if self.data.is_none() {
            ui.add_space(60.0);
            ui.vertical_centered(|ui| match &self.error {
                Some(e) => {
                    ui.label(RichText::new("Weather could not be loaded").size(20.0));
                    label2(ui, &c, e.clone());
                    ui.add_space(8.0);
                    if ui.button("Retry").clicked() {
                        self.refresh();
                    }
                }
                None => {
                    ui.spinner();
                    label2(ui, &c, format!("Loading weather for {}…", self.s.place.label()));
                }
            });
            return;
        }
        let wide = ui.available_width() >= 980.0;
        if wide {
            let total = ui.available_width();
            let h = ui.available_height();
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(total * 0.38, h), Layout::top_down(Align::Min), |ui| {
                    egui::ScrollArea::vertical().id_salt("left").show(ui, |ui| {
                        self.hero(ui);
                        self.pressure_card(ui);
                        self.uv_card(ui);
                        self.story_card(ui);
                    });
                });
                ui.add_space(12.0);
                ui.allocate_ui_with_layout(vec2(ui.available_width(), h), Layout::top_down(Align::Min), |ui| {
                    let to_bottom = self.shot.is_some() && std::env::var("BAROWEATHER_PAGE").as_deref() == Ok("dash-bottom");
                    egui::ScrollArea::vertical().id_salt("right").show(ui, |ui| {
                        self.hourly(ui);
                        self.daily(ui);
                        self.details(ui, 4);
                        self.graphs(ui);
                        self.footer(ui);
                        if to_bottom {
                            ui.scroll_to_cursor(Some(Align::BOTTOM));
                        }
                    });
                });
            });
        } else {
            egui::ScrollArea::vertical().show(ui, |ui| {
                self.hero(ui);
                self.pressure_card(ui);
                self.uv_card(ui);
                self.story_card(ui);
                self.hourly(ui);
                self.daily(ui);
                self.details(ui, 2);
                self.graphs(ui);
                self.footer(ui);
            });
        }
    }

    fn hero(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        let Some(d) = &self.data else { return };
        let s = &self.s;
        let shot = self.shot.is_some();
        card(ui, &c, true, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(s.place.label()).size(17.0).strong());
                if d.stale {
                    chip(ui, &c, "OFFLINE DATA", c.warm);
                }
            });
            // Full date and time at the place, kept current to the minute.
            let now = chrono::Utc::now();
            let mine = chrono::Local::now().offset().local_minus_utc();
            let zone = match d.utc_offset {
                Some(o) if !d.timezone.is_empty() => format!("{} ({})", d.timezone, fmt::utc_label(o)),
                Some(o) => fmt::utc_label(o),
                None => "this computer's time zone".into(),
            };
            let mut why = format!("Date and time now at this place: {zone}.");
            if d.utc_offset.is_some_and(|o| o != mine) {
                why.push_str(&format!(" On this computer it is {}.", fmt::place_time(now, None)));
            }
            tip(ui.label(RichText::new(fmt::place_time(now, d.utc_offset)).size(12.5).color(c.text2)), &why);
            ui.ctx().request_repaint_after(Duration::from_secs(60 - (now.timestamp() % 60) as u64));
            let updated = if shot {
                "Sample location".to_string()
            } else {
                chrono::DateTime::from_timestamp(d.fetched_at, 0).map(|t| format!("Updated {}", t.with_timezone(&chrono::Local).format("%H:%M"))).unwrap_or_default()
            };
            label2(ui, &c, updated);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(84.0, 84.0), Sense::hover());
                draw::condition_icon(ui.painter(), r, d.current.weather_code, d.current.is_day, &c);
                ui.vertical(|ui| {
                    tip(ui.label(RichText::new(fmt::temp(s, d.current.temperature)).size(52.0).strong()), "Air temperature now (2 m above ground)");
                    tip(ui.label(RichText::new(weather::description(d.current.weather_code)).size(16.0)), "Current conditions");
                });
            });
            let today = model::today(d);
            let hi_lo = today.map(|t| format!("H {}  L {}", fmt::temp(s, t.temperature_max), fmt::temp(s, t.temperature_min))).unwrap_or_default();
            tip(
                ui.label(RichText::new(format!("Feels like {} · {} · {}", fmt::temp(s, d.current.apparent_temperature), hi_lo, if d.current.is_day { "Day" } else { "Night" })).size(12.5).color(c.text2)),
                "Feels like: apparent temperature including wind and humidity. H / L: today's forecast high and low.",
            );
            ui.add_space(6.0);
            let ni = model::now_index(d);
            let hour = d.hours.get(ni);
            ui.horizontal_wrapped(|ui| {
                let rain = format!("Rain {} · {}", fmt::pct(hour.map(|h| h.precipitation_probability).unwrap_or(f64::NAN)), fmt::mm(today.map(|t| t.precipitation_sum).unwrap_or(f64::NAN)));
                tip(chip(ui, &c, &rain, c.accent), "Chance of rain this hour · total rain expected today");
                let uv = hour.map(|h| h.uv_index).unwrap_or(f64::NAN);
                tip(chip(ui, &c, &format!("UV {} {}", if uv.is_nan() { "—".into() } else { format!("{uv:.0}") }, fmt::uv_text(uv)), c.warm), "UV index this hour (0–2 low … 11+ extreme)");
                tip(chip(ui, &c, &format!("Wind {} {}", fmt::wind(s, d.current.wind_speed), fmt::compass(d.current.wind_direction)), c.text2), "Wind speed now and the direction it blows from");
            });
        });
    }

    fn pressure_card(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        let (Some(d), Some(e)) = (&self.data, &self.eval) else { return };
        let mut open_hist = false;
        let mut unit = self.s.pressure_unit;
        let s = &self.s;
        let reduce = s.reduce_motion;
        card(ui, &c, false, |ui| {
            label2(ui, &c, "SEA-LEVEL PRESSURE");
            ui.horizontal(|ui| {
                let r = ui.add(egui::Label::new(RichText::new(fmt::pressure(s, e.current)).size(34.0).strong()).sense(Sense::click()));
                if r.on_hover_text("Sea-level pressure now (adjusted to sea level so places compare fairly). Click for the long-range history.").clicked() {
                    open_hist = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (i, n) in [(2, "mmHg"), (1, "inHg"), (0, "hPa")] {
                        if ui.selectable_label(unit == i, n).on_hover_text(format!("Show pressure in {n}")).clicked() {
                            unit = i;
                        }
                    }
                });
            });
            let d3 = e.current - e.h3;
            let d12 = e.current - e.h12;
            ui.horizontal(|ui| {
                let arrow = if d3 < -0.5 { "⬇ falling" } else if d3 > 0.5 { "⬆ rising" } else { "➡ steady" };
                tip(ui.label(RichText::new(arrow).size(14.0).color(c.accent)), "Direction of change over the last 3 hours (more than 0.5 hPa counts)");
                tip(
                    chip(ui, &c, &format!("3 h {}", fmt::signed(d3)), if d3.abs() >= s.drop3_hpa { c.alert } else { c.divider }),
                    &format!("Change over the last 3 hours. Red outline when it reaches your 3 h alert sensitivity ({:.1} hPa).", s.drop3_hpa),
                );
                tip(
                    chip(ui, &c, &format!("12 h {}", fmt::signed(d12)), if d12.abs() >= s.change12_hpa { c.alert } else { c.divider }),
                    &format!("Change over the last 12 hours. Red outline when it reaches your 12 h alert sensitivity ({:.1} hPa).", s.change12_hpa),
                );
            });
            ui.add_space(4.0);
            let value = if reduce { e.current as f32 } else { ui.ctx().animate_value_with_time(egui::Id::new("needle"), e.current as f32, 0.25) };
            let (gr, gresp) = ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::click());
            draw::gauge(ui.painter(), gr, value as f64, s.low_hpa, s.high_hpa, &c);
            if gresp
                .on_hover_text(format!(
                    "Gauge from 980 to 1045 hPa. Red zone: low (below {}). Green: normal. Amber: very high (above {}). The needle shows pressure now. Click for the long-range history.",
                    fmt::pressure(s, s.low_hpa),
                    fmt::pressure(s, s.high_hpa)
                ))
                .clicked()
            {
                open_hist = true;
            }
            label2(ui, &c, "Last 24 h");
            let from = e.now_index.saturating_sub(24);
            let vals: Vec<f64> = d.hours.get(from..=e.now_index.min(d.hours.len().saturating_sub(1))).unwrap_or(&[]).iter().map(|h| h.pressure_msl).collect();
            let (sr, sresp) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
            tip(sresp, "Sea-level pressure over the last 24 hours. Dashed lines: low (red) and very-high (amber) thresholds when in range. Dots: lowest (red) and highest (amber) points.");
            ui.painter().rect_filled(sr, 8.0_f32, c.surface_raised);
            draw::sparkline(ui.painter(), sr, &vals, s.low_hpa, s.high_hpa, &c);
            ui.add_space(6.0);
            egui::Grid::new("ptable").num_columns(2).spacing([24.0, 3.0]).show(ui, |ui| {
                for (k, v, why) in [
                    ("Current", fmt::pressure(s, e.current), "Sea-level pressure now"),
                    ("3 h ago", fmt::pressure(s, e.h3), "Pressure 3 hours ago — used for the 3 h trend"),
                    ("12 h ago", fmt::pressure(s, e.h12), "Pressure 12 hours ago — used for the 12 h trend"),
                    ("24 h min", fmt::pressure(s, e.min24), "Lowest pressure in the last 24 hours"),
                    ("24 h max", fmt::pressure(s, e.max24), "Highest pressure in the last 24 hours"),
                    ("Next 12 h", format!("{} – {}", fmt::pressure(s, e.forecast_min), fmt::pressure(s, e.forecast_max)), "Forecast lowest and highest pressure in the next 12 hours — used for incoming warnings"),
                ] {
                    tip(ui.label(RichText::new(k).size(12.5).color(c.text2)), why);
                    tip(ui.label(v), why);
                    ui.end_row();
                }
            });
            ui.add_space(4.0);
            let status = match e.assessment.level {
                AlertLevel::LowNow | AlertLevel::HighNow => "Here now".to_string(),
                AlertLevel::IncomingLow | AlertLevel::IncomingHigh => {
                    let target = |v: f64| if matches!(e.assessment.level, AlertLevel::IncomingLow) { v < s.low_hpa } else { v > s.high_hpa };
                    match d.hours.iter().skip(e.now_index + 1).take(12).position(|h| target(h.pressure_msl)) {
                        Some(i) => format!("Incoming in about {} h", i + 1),
                        None => "Incoming".into(),
                    }
                }
                AlertLevel::Stable => "Stable".into(),
            };
            tip(
                ui.label(RichText::new(status).strong().color(if e.assessment.level.is_warning() { c.alert } else { c.ok })),
                "Here now: a threshold is crossed. Incoming: expected within 12 hours. Stable: no warning.",
            );
        });
        if unit != self.s.pressure_unit {
            self.s.pressure_unit = unit;
            self.save();
        }
        if open_hist {
            self.open_history(Metric::Pressure);
        }
    }

    /// UV index now, today's peak and an hourly strip; click for the UV history.
    fn uv_card(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        let Some(d) = &self.data else { return };
        let ni = model::now_index(d);
        let now_uv = d.hours.get(ni).map(|h| h.uv_index).unwrap_or(f64::NAN);
        let date = d.current.time.get(..10).unwrap_or("").to_owned();
        let today: Vec<(usize, &model::Hour)> = d.hours.iter().enumerate().filter(|(_, h)| h.time.starts_with(&date)).collect();
        let vals: Vec<f64> = today.iter().map(|(_, h)| h.uv_index).collect();
        let now_pos = today.iter().position(|(i, _)| *i == ni);
        let peak = today.iter().filter(|(_, h)| !h.uv_index.is_nan()).max_by(|a, b| a.1.uv_index.total_cmp(&b.1.uv_index)).map(|(_, h)| (h.uv_index, fmt::hhmm(&h.time)));
        let protect: Vec<&str> = today.iter().filter(|(_, h)| h.uv_index >= 3.0).map(|(_, h)| h.time.get(11..16).unwrap_or("")).collect();
        let mut open = false;
        card(ui, &c, false, |ui| {
            label2(ui, &c, "UV INDEX");
            if now_uv.is_nan() && vals.iter().all(|v| v.is_nan()) {
                label2(ui, &c, "No UV data from this weather source.");
                return;
            }
            ui.horizontal(|ui| {
                let big = if now_uv.is_nan() { "—".to_string() } else { format!("{:.0}", now_uv) };
                let r = ui.add(egui::Label::new(RichText::new(big).size(34.0).strong()).sense(Sense::click()));
                if r.on_hover_text("UV index now (forecast for this hour). Click for the UV history: hourly or daily peaks over 7 days, 30 days or everything.").clicked() {
                    open = true;
                }
                if !now_uv.is_nan() {
                    let lvl = ui.add(egui::Label::new(RichText::new(fmt::uv_text(now_uv)).size(16.0).strong().color(draw::uv_color(now_uv))).sense(Sense::click()));
                    if lvl.on_hover_text("WHO UV level: Low 0–2, Moderate 3–5, High 6–7, Very high 8–10, Extreme 11+").clicked() {
                        open = true;
                    }
                }
            });
            if !now_uv.is_nan() {
                tip(ui.label(RichText::new(fmt::uv_advice(now_uv)).size(12.5).color(c.text2)), "WHO sun-protection advice for the UV level now");
            }
            ui.horizontal(|ui| {
                if let Some((p, at)) = &peak {
                    tip(chip(ui, &c, &format!("Peak today {:.0} at {at}", p), draw::uv_color(*p)), "Highest UV index forecast for today and when it happens");
                }
                let window = match (protect.first(), protect.last()) {
                    (Some(a), Some(b)) => format!("UV 3+ {a}–{b}"),
                    _ => "No UV 3+ today".into(),
                };
                tip(chip(ui, &c, &window, c.divider), "Hours today when the UV index is 3 or more: sun protection recommended");
            });
            ui.add_space(4.0);
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::click());
            draw::uv_bars(ui.painter(), r, &vals, now_pos, &c);
            if resp.on_hover_text("Today's UV index hour by hour (colours: WHO levels; the thin line marks now). Click for the UV history.").clicked() {
                open = true;
            }
        });
        if open {
            self.open_history(Metric::Uv);
        }
    }

    fn story_card(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        let Some(e) = &self.eval else { return };
        let text = model::story(e, self.s.config(), self.s.pressure_unit);
        let mut go = false;
        card(ui, &c, false, |ui| {
            label2(ui, &c, "PRESSURE STORY");
            tip(ui.label(RichText::new(text).size(15.0)), "Plain-language summary from the same assessment that drives the banner and notifications");
            ui.add_space(6.0);
            go = ui.button("ADD SYMPTOMS").on_hover_text("Note how you feel; saved with the pressure right now").clicked();
            label2(ui, &c, "Informational weather guidance, not medical advice.");
        });
        if go {
            self.page = Page::Symptoms;
        }
    }

    fn hourly(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        let Some(d) = &self.data else { return };
        let s = &self.s;
        let ni = model::now_index(d);
        let hours: Vec<(usize, &model::Hour)> = d.hours.iter().enumerate().skip(ni).take(24).collect();
        let mut sel = self.sel_hour;
        card(ui, &c, false, |ui| {
            label2(ui, &c, "NEXT 24 HOURS");
            egui::ScrollArea::horizontal().id_salt("hours").show(ui, |ui| {
                let (lo, hi) = hours.iter().fold((f64::MAX, f64::MIN), |(a, b), (_, h)| (a.min(h.pressure_msl), b.max(h.pressure_msl)));
                let row = ui.horizontal(|ui| {
                    let mut centers = Vec::new();
                    for (i, h) in &hours {
                        let on = sel == Some(*i);
                        let (r, resp) = ui.allocate_exact_size(vec2(88.0, 150.0), Sense::click());
                        let p = ui.painter();
                        p.rect_filled(r, 10.0_f32, if on { c.surface_raised } else { c.surface });
                        if on {
                            p.rect_stroke(r, 10.0_f32, Stroke::new(1.5_f32, c.accent), egui::StrokeKind::Inside);
                        }
                        let t = if *i == ni { "Now".to_string() } else { fmt::hhmm(&h.time) };
                        p.text(r.center_top() + vec2(0.0, 8.0), Align2::CENTER_TOP, t, FontId::proportional(13.0), c.text2);
                        let night = h.time.get(11..13).and_then(|x| x.parse::<u32>().ok()).is_some_and(|x| !(6..19).contains(&x));
                        draw::condition_icon(p, Rect::from_center_size(r.center_top() + vec2(0.0, 46.0), vec2(36.0, 36.0)), h.weather_code, !night, &c);
                        p.text(r.center_top() + vec2(0.0, 70.0), Align2::CENTER_TOP, fmt::temp(s, h.temperature), FontId::proportional(17.0), c.text);
                        p.text(r.center_top() + vec2(0.0, 92.0), Align2::CENTER_TOP, fmt::pct(h.precipitation_probability), FontId::proportional(12.0), c.accent);
                        p.text(r.center_top() + vec2(0.0, 108.0), Align2::CENTER_TOP, fmt::pressure_num(s, h.pressure_msl), FontId::proportional(12.0), c.text2);
                        let y = if hi > lo { r.bottom() - 10.0 - ((h.pressure_msl - lo) / (hi - lo)) as f32 * 14.0 } else { r.bottom() - 17.0 };
                        centers.push(pos2(r.center().x, y));
                        let card_tip = format!(
                            "{}: {} · {} chance of rain · sea-level pressure {}. Click for wind, cloud and rain amount. The line along the bottom follows pressure across the hours.",
                            if *i == ni { "Now".to_string() } else { fmt::hhmm(&h.time) },
                            fmt::temp(s, h.temperature),
                            fmt::pct(h.precipitation_probability),
                            fmt::pressure(s, h.pressure_msl)
                        );
                        if resp.on_hover_text(card_tip).clicked() {
                            sel = if on { None } else { Some(*i) };
                        }
                    }
                    centers
                });
                if row.inner.len() > 1 {
                    ui.painter().add(egui::Shape::line(row.inner, Stroke::new(1.5_f32, c.accent.gamma_multiply(0.6))));
                }
            });
            if let Some(h) = sel.and_then(|i| d.hours.get(i)) {
                ui.add_space(6.0);
                ui.label(RichText::new(format!(
                    "{} · rain {} · {} · wind {} {} gusts {} · cloud {} · {}",
                    fmt::hhmm(&h.time),
                    fmt::pct(h.precipitation_probability),
                    fmt::mm(h.precipitation),
                    fmt::wind(s, h.wind_speed),
                    fmt::compass(h.wind_direction),
                    fmt::wind(s, h.wind_gusts),
                    fmt::pct(h.cloud_cover),
                    fmt::pressure(s, h.pressure_msl)
                )).size(13.5));
            }
        });
        self.sel_hour = sel;
    }

    fn daily(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        let Some(d) = &self.data else { return };
        let s = &self.s;
        // Start at today (the data also holds yesterday) and show seven days.
        let first = model::today_index(d);
        let shown: Vec<(usize, &model::Day)> = d.days.iter().enumerate().skip(first).take(7).collect();
        let (wlo, whi) = shown.iter().fold((f64::MAX, f64::MIN), |(a, b), (_, x)| (a.min(x.temperature_min), b.max(x.temperature_max)));
        let mut sel = self.sel_day;
        card(ui, &c, false, |ui| {
            label2(ui, &c, "7-DAY FORECAST");
            for &(i, day) in &shown {
                let on = sel == Some(i);
                let resp = ui.horizontal(|ui| {
                    tip(ui.add_sized([56.0, 30.0], egui::Label::new(RichText::new(fmt::day_name(&day.time, i == first)).strong())), "Click the row for rain amount, pressure range and sunrise/sunset");
                    let (r, ir) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                    draw::condition_icon(ui.painter(), r, day.weather_code, true, &c);
                    tip(ir, weather::description(day.weather_code));
                    tip(ui.add_sized([160.0, 30.0], egui::Label::new(weather::description(day.weather_code)).truncate()), "Main conditions expected that day");
                    tip(ui.add_sized([46.0, 30.0], egui::Label::new(RichText::new(fmt::pct(day.precipitation_probability)).color(c.accent))), "Highest chance of rain during the day");
                    tip(ui.add_sized([36.0, 30.0], egui::Label::new(RichText::new(fmt::temp(s, day.temperature_min)).color(c.text2))), "Lowest temperature (usually overnight)");
                    let (br, bresp) = ui.allocate_exact_size(vec2((ui.available_width() - 50.0).clamp(40.0, 220.0), 30.0), Sense::hover());
                    draw::range_bar(ui.painter(), br, day.temperature_min, day.temperature_max, wlo, whi, &c);
                    tip(
                        bresp,
                        &format!(
                            "Temperature range, not a trend. The grey track spans the whole week, {} to {}. The coloured part is this day, {} to {}, shaded cold (left) to warm (right).",
                            fmt::temp(s, wlo),
                            fmt::temp(s, whi),
                            fmt::temp(s, day.temperature_min),
                            fmt::temp(s, day.temperature_max)
                        ),
                    );
                    tip(ui.label(fmt::temp(s, day.temperature_max)), "Highest temperature (usually afternoon)");
                });
                if resp.response.interact(Sense::click()).clicked() {
                    sel = if on { None } else { Some(i) };
                }
                if on {
                    let ps: Vec<f64> = d.hours.iter().filter(|h| h.time.starts_with(&day.time[..10.min(day.time.len())])).map(|h| h.pressure_msl).filter(|v| !v.is_nan()).collect();
                    let pr = if ps.is_empty() { "—".into() } else { format!("{} – {}", fmt::pressure(s, ps.iter().cloned().fold(f64::MAX, f64::min)), fmt::pressure(s, ps.iter().cloned().fold(f64::MIN, f64::max))) };
                    let sun = if day.sunrise.is_empty() { String::new() } else { format!(" · sunrise {} · sunset {}", fmt::hhmm(&day.sunrise), fmt::hhmm(&day.sunset)) };
                    ui.label(RichText::new(format!("    Rain {} · {} · pressure {pr}{sun}", fmt::pct(day.precipitation_probability), fmt::mm(day.precipitation_sum))).size(13.5).color(c.text2));
                }
                ui.separator();
            }
        });
        self.sel_day = sel;
    }

    fn details(&mut self, ui: &mut egui::Ui, cols: usize) {
        let c = self.pal;
        let Some(d) = &self.data else { return };
        let s = &self.s;
        let ni = model::now_index(d);
        let h = d.hours.get(ni).cloned().unwrap_or_default();
        let today = model::today(d).cloned().unwrap_or_default();
        let cur = &d.current;
        let mut items: Vec<(&str, String)> = vec![
            ("Wind", format!("{} {} · gusts {}", fmt::wind(s, cur.wind_speed), fmt::compass(cur.wind_direction), fmt::wind(s, cur.wind_gusts))),
            ("Humidity", format!("{} · dew point {}", fmt::pct(cur.humidity), fmt::temp(s, fmt::dew_point(cur.temperature, cur.humidity)))),
            ("UV index", if h.uv_index.is_nan() { "—".into() } else { format!("{:.0} {}", h.uv_index, fmt::uv_text(h.uv_index)) }),
            ("Visibility", fmt::visibility(h.visibility)),
            ("Sun", if today.sunrise.is_empty() { "—".into() } else { format!("{} – {} · {}", fmt::hhmm(&today.sunrise), fmt::hhmm(&today.sunset), fmt::duration(today.daylight_duration)) }),
            ("Precipitation now", fmt::mm(cur.precipitation)),
            ("Rain today", fmt::mm(today.precipitation_sum)),
            ("Cloud cover", fmt::pct(cur.cloud_cover)),
            ("Surface pressure", fmt::pressure(s, cur.surface_pressure)),
            ("Sea-level pressure", fmt::pressure(s, cur.pressure_msl)),
            ("Coordinates", format!("{:.3}, {:.3}", s.place.latitude, s.place.longitude)),
            ("Elevation", if d.elevation.is_nan() { "—".into() } else { format!("{:.0} m", d.elevation) }),
        ];
        if let Some(x) = self.extras_here() {
            if !x.pm25.is_nan() {
                items.push(("Air quality", format!("{} · PM2.5 {:.0} µg/m³", extras::air_category(x.pm25), x.pm25)));
            }
        }
        let ex = self.extras_here();
        let phase = ex.map(|x| x.moon_phase).unwrap_or_else(extras::moon_phase_now);
        let mut moon = format!("{} {}%", extras::moon_name(phase), extras::moon_lit(phase));
        if let Some(r) = ex.and_then(|x| x.moonrise.as_ref()) {
            moon.push_str(&format!(" · rise {r}"));
        }
        if let Some(t) = ex.and_then(|x| x.moonset.as_ref()) {
            moon.push_str(&format!(" · set {t}"));
        }
        items.push(("Moon", moon));
        if d.provider == "met-no" {
            items.push(("Data source", "MET Norway".into()));
        }
        card(ui, &c, false, |ui| {
            label2(ui, &c, "DETAILS");
            egui::Grid::new("details").num_columns(cols).spacing([18.0, 10.0]).min_col_width((ui.available_width() / cols as f32) - 18.0).show(ui, |ui| {
                for (i, (k, v)) in items.iter().enumerate() {
                    let r = ui.vertical(|ui| {
                        label2(ui, &c, *k);
                        ui.label(RichText::new(v).size(15.0));
                    });
                    tip(r.response.interact(Sense::hover()), detail_help(k));
                    if (i + 1) % cols == 0 {
                        ui.end_row();
                    }
                }
            });
        });
    }

    /// Row of extra views under Details (Android: the icon row with maps and Temp).
    fn graphs(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        let mut open = false;
        let mut map = None;
        card(ui, &c, false, |ui| {
            label2(ui, &c, "WEATHER MAPS & GRAPHS");
            ui.horizontal_wrapped(|ui| {
                for (m, name, tip) in maps::Mode::ALL {
                    if ui.button(RichText::new(format!("{name} map")).size(15.0)).on_hover_text(tip).clicked() {
                        map = Some(m);
                    }
                }
                ui.separator();
                open = ui.button(RichText::new("Temperature graph").size(15.0)).on_hover_text("Hourly temperature, feels-like and chance of rain for the coming days").clicked();
            });
        });
        if open {
            self.page = Page::Temp;
        }
        if let Some(m) = map {
            self.open_map(m);
        }
    }

    fn open_map(&mut self, mode: maps::Mode) {
        let p = &self.s.place;
        let offset = self.data.as_ref().and_then(|d| d.utc_offset).unwrap_or_else(|| chrono::Local::now().offset().local_minus_utc());
        match &mut self.map {
            Some(m) => m.select(mode),
            None => self.map = Some(MapState::new(mode, p.latitude, p.longitude, offset)),
        }
        self.page = Page::Map;
    }

    fn map_page(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        ui.heading(format!("Weather maps · {}", self.s.place.name));
        let s = self.s.clone();
        let Some(m) = &mut self.map else { return };
        if let Some((lat, lon)) = m.show(ui, &s, &c) {
            let name = format!("Map point {:.2}°{} {:.2}°{}", lat.abs(), if lat < 0.0 { "S" } else { "N" }, lon.abs(), if lon < 0.0 { "W" } else { "E" });
            self.switch_place(Place { name, detail: String::new(), latitude: lat, longitude: lon, starred: false });
        }
    }

    fn temp_page(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        ui.heading(format!("Temperature forecast — {}", self.s.place.label()));
        let mut go = None;
        ui.horizontal(|ui| {
            if ui.selectable_label(false, "Pressure").on_hover_text("Sea-level pressure history").clicked() {
                go = Some(Metric::Pressure);
            }
            if ui.selectable_label(false, "UV").on_hover_text("UV index history, coloured by WHO level").clicked() {
                go = Some(Metric::Uv);
            }
            let _ = ui.selectable_label(true, "Temperature").on_hover_text("Hourly temperature, feels-like and chance of rain for the coming week");
        });
        if let Some(m) = go {
            self.open_history(m);
            return;
        }
        let Some(d) = &self.data else {
            label2(ui, &c, "No forecast yet: refresh on the main screen first.");
            return;
        };
        let hours = tempgraph::hours_ahead(d).to_vec();
        let w = ui.available_width();
        ui.horizontal(|ui| {
            // colour samples drawn by hand (the bundled font has no line-drawing characters)
            for (kind, col, text) in [(0, c.warm, "temperature"), (1, c.accent, "feels like"), (2, c.accent.gamma_multiply(0.45), "chance of rain")] {
                let (r, _) = ui.allocate_exact_size(vec2(24.0, 14.0), Sense::hover());
                let p = ui.painter();
                match kind {
                    0 => {
                        p.hline(r.x_range(), r.center().y, Stroke::new(2.6_f32, col));
                    }
                    1 => p.extend(egui::Shape::dashed_line(&[r.left_center(), r.right_center()], Stroke::new(2.0_f32, col), 6.0, 4.0)),
                    _ => {
                        p.rect_filled(Rect::from_center_size(r.center(), vec2(10.0, 13.0)), 1.0_f32, col);
                    }
                }
                ui.label(RichText::new(text).color(c.text2));
                ui.add_space(10.0);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Whole week").on_hover_text("Fit all the hours in the window").clicked() {
                    tempgraph::zoom_middle(&mut self.temp_view, 0.01, w);
                }
                if ui.button("Zoom in").on_hover_text("Show fewer hours, in more detail (or pinch, Ctrl+scroll, double-click)").clicked() {
                    tempgraph::zoom_middle(&mut self.temp_view, 1.5, w);
                }
                if ui.button("Zoom out").on_hover_text("Show more hours").clicked() {
                    tempgraph::zoom_middle(&mut self.temp_view, 1.0 / 1.5, w);
                }
            });
        });
        label2(ui, &c, "Drag or scroll sideways to move · pinch or double-click to zoom · hover an hour for its values");
        ui.add_space(4.0);
        let note = format!("From the saved forecast ({} hours ahead). Refresh for the latest.", hours.len());
        let graph_h = (ui.available_height() - 26.0).max(200.0);
        let s = self.s.clone();
        ui.allocate_ui(vec2(w, graph_h), |ui| tempgraph::show(ui, &hours, &s, &c, &mut self.temp_view));
        label2(ui, &c, note);
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        let src = match self.data.as_ref().map(|d| d.provider.as_str()) {
            Some("met-no") => "Data from MET Norway (Locationforecast, CC BY 4.0). Long-range history from Open-Meteo.",
            _ => "Weather data by Open-Meteo.com (CC BY 4.0).",
        };
        label2(ui, &c, src);
        label2(ui, &c, "Rain soon and air quality: Open-Meteo. Moon: MET Norway Sunrise (CC BY 4.0). Australian warnings: Bureau of Meteorology.");
        label2(ui, &c, "Informational weather guidance, not medical advice.");
    }

    fn history_page(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        let metric = self.hist.metric;
        let what = if metric == Metric::Uv { "UV index" } else { "Pressure" };
        ui.heading(format!("{what} history — {}", self.s.place.label()));
        let Some((_, series)) = &self.series else {
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                ui.spinner();
                label2(ui, &c, "Loading up to 92 past days and 16 forecast days…");
            });
            return;
        };
        let bars = history::bars(series, &self.hist);
        let mut export_csv = false;
        let mut export_png = false;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.hist.metric, Metric::Pressure, "Pressure").on_hover_text("Sea-level pressure history");
            ui.selectable_value(&mut self.hist.metric, Metric::Uv, "UV").on_hover_text("UV index history, coloured by WHO level");
            if ui.selectable_label(false, "Temperature").on_hover_text("Hourly temperature, feels-like and chance of rain for the coming week").clicked() {
                self.page = Page::Temp;
            }
            ui.separator();
            let daily_tip = if metric == Metric::Uv { "One bar per day: the day's peak UV" } else { "One bar per day: the daily average (hover a bar for its min and max)" };
            ui.selectable_value(&mut self.hist.hourly, false, "Daily").on_hover_text(daily_tip);
            ui.selectable_value(&mut self.hist.hourly, true, "Hourly").on_hover_text("One bar per hour");
            ui.separator();
            ui.selectable_value(&mut self.hist.window, Window::Week, "7 DAYS").on_hover_text("About 3½ days either side of now");
            ui.selectable_value(&mut self.hist.window, Window::Month, "30 DAYS").on_hover_text("About 15 days either side of now");
            ui.selectable_value(&mut self.hist.window, Window::All, "ALL").on_hover_text("Everything available: up to 92 past and 16 forecast days");
            ui.separator();
            if metric == Metric::Pressure && ui.checkbox(&mut self.s.chart_patterns, "Patterns").on_hover_text("Hatch patterns: diagonal = low, horizontal = normal, vertical = high").changed() {
                store::save_settings(&self.s).ok();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                export_csv = ui.button("SHARE CSV").on_hover_text(if metric == Metric::Uv { "Save the full UV series as CSV" } else { "Save the full series and symptom notes as CSV" }).clicked();
                export_png = ui.button("SHARE PNG").on_hover_text("Save the visible chart as a picture").clicked();
            });
        });
        ui.add_space(6.0);
        let stats_w = 230.0;
        let h = (ui.available_height() - 30.0).max(260.0);
        let mut chart_rect = None;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(stats_w, h), Layout::top_down(Align::Min), |ui| {
                card(ui, &c, false, |ui| {
                    label2(ui, &c, "SUMMARY");
                    if metric == Metric::Uv {
                        if let Some(st) = history::stats(&bars) {
                            let uv = |v: f64| if v.is_nan() { "—".to_string() } else { format!("{v:.1} {}", fmt::uv_text(v)) };
                            let high_days = bars.iter().filter(|b| b.max >= 6.0).count();
                            for (k, v, why) in [
                                ("Highest", uv(st.max), "Highest UV index in the shown window"),
                                (if self.hist.hourly { "Average" } else { "Average peak" }, format!("{:.1}", st.avg), "Average of the shown bars (daily: of the daily peaks)"),
                                ("Forecast peak", uv(st.fc_high), "Highest forecast UV after now"),
                                (if self.hist.hourly { "Hours 6+" } else { "Days 6+" }, high_days.to_string(), "Bars reaching High (6) or more"),
                                ("Bars", st.count.to_string(), "Number of hours or days shown"),
                            ] {
                                let r = ui.horizontal(|ui| {
                                    label2(ui, &c, k);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(v));
                                });
                                tip(r.response.interact(Sense::hover()), why);
                            }
                        }
                        ui.add_space(6.0);
                        label2(ui, &c, "Green: low · yellow: moderate · orange: high · red: very high · violet: extreme · faded: forecast.");
                        label2(ui, &c, "UV forecast for clear and cloudy skies from the weather model; not medical advice.");
                    } else if let Some(st) = history::stats(&bars) {
                        for (k, v, why) in [
                            ("Minimum", fmt::pressure(&self.s, st.min), "Lowest pressure in the shown window"),
                            ("Maximum", fmt::pressure(&self.s, st.max), "Highest pressure in the shown window"),
                            ("Average", fmt::pressure(&self.s, st.avg), "Average of the shown bars"),
                            ("Total change", fmt::signed(st.change), "Last bar minus first bar"),
                            ("Forecast low", fmt::pressure(&self.s, st.fc_low), "Lowest forecast value after now"),
                            ("Forecast high", fmt::pressure(&self.s, st.fc_high), "Highest forecast value after now"),
                            ("Bars", st.count.to_string(), "Number of hours or days shown"),
                        ] {
                            let r = ui.horizontal(|ui| {
                                label2(ui, &c, k);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(v));
                            });
                            tip(r.response.interact(Sense::hover()), why);
                        }
                    }
                    if metric == Metric::Pressure {
                        ui.add_space(6.0);
                        label2(ui, &c, "Red: below the low threshold · amber: above the high threshold · faded: forecast · dots: symptom notes.");
                        label2(ui, &c, "Weather-model output, not medical advice.");
                    }
                });
            });
            ui.add_space(10.0);
            let size = vec2(ui.available_width(), h);
            chart_rect = Some(history::chart(ui, &bars, metric, &self.s, &self.symptoms, &c, size));
        });
        self.chart_rect = chart_rect;
        if export_csv {
            let kind = if metric == Metric::Uv { "uv" } else { "pressure" };
            let name = format!("baroweather-{}-{kind}.csv", self.s.place.name.to_lowercase().replace(' ', "-"));
            if let Some(path) = rfd::FileDialog::new().set_file_name(&name).add_filter("CSV", &["csv"]).save_file() {
                let text = if metric == Metric::Uv { history::uv_csv(series) } else { history::csv(series, &self.symptoms, &self.s.place.label()) };
                self.status = Some(match std::fs::write(&path, text) {
                    Ok(()) => format!("Saved {}", path.display()),
                    Err(e) => format!("Could not save: {e}"),
                });
            }
        }
        if export_png {
            let kind = if metric == Metric::Uv { "uv" } else { "pressure" };
            let name = format!("baroweather-{}-{kind}.png", self.s.place.name.to_lowercase().replace(' ', "-"));
            if let (Some(path), Some(r)) = (rfd::FileDialog::new().set_file_name(&name).add_filter("PNG", &["png"]).save_file(), chart_rect) {
                self.png_export = Some((path, r));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
        }
    }

    fn favorites_page(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        ui.heading("Starred favorites");
        label2(ui, &c, "Starred places also appear as chips under the toolbar.");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("ADD FROM SEARCH").clicked() {
                self.search_star = true;
                self.page = Page::Search;
            }
            if ui.button("STAR CURRENT LOCATION").clicked() {
                let cur = self.s.place.clone();
                match self.s.places.iter_mut().find(|p| p.same_spot(&cur)) {
                    Some(p) => p.starred = true,
                    None => self.s.places.push(Place { starred: true, ..cur }),
                }
                self.save();
            }
        });
        ui.add_space(8.0);
        let mut open = None;
        let mut unstar = None;
        for (i, p) in self.s.places.iter().enumerate().filter(|(_, p)| p.starred) {
            card(ui, &c, false, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&p.name).size(16.0).strong());
                        label2(ui, &c, format!("{} · {:.3}, {:.3}", p.detail, p.latitude, p.longitude));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Remove").on_hover_text("Unstar").clicked() {
                            unstar = Some(i);
                        }
                        if ui.button("Open").clicked() {
                            open = Some(p.clone());
                        }
                    });
                });
            });
        }
        if !self.s.places.iter().any(|p| p.starred) {
            label2(ui, &c, "No starred places yet.");
        }
        if let Some(i) = unstar {
            self.s.places.remove(i);
            self.save();
        }
        if let Some(p) = open {
            self.switch_place(p);
        }
    }

    fn search_page(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        ui.heading(if self.search_star { "Add a favorite" } else { "Find a place" });
        ui.add_space(6.0);
        let mut go = false;
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.search_q).hint_text("City or town").desired_width(360.0));
            if !r.has_focus() && self.search_q.is_empty() {
                r.request_focus();
            }
            go = (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) | ui.button("Search").clicked();
        });
        if go {
            self.status = None;
            self.search();
        }
        ui.add_space(8.0);
        let mut chosen = None;
        for p in &self.search_res {
            if ui.button(format!("{}   ·   {:.2}, {:.2}", p.label(), p.latitude, p.longitude)).clicked() {
                chosen = Some(p.clone());
            }
        }
        label2(ui, &c, "Place search by Open-Meteo geocoding.");
        if let Some(p) = chosen {
            if self.search_star && !self.s.places.iter().any(|x| x.same_spot(&p)) {
                self.s.places.push(Place { starred: true, ..p.clone() });
            }
            self.search_res.clear();
            self.search_q.clear();
            self.switch_place(p);
        }
    }

    fn symptoms_page(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        ui.heading("Symptom log");
        label2(ui, &c, "Private and stored only on this PC. Each entry keeps the pressure at the time; entries show as dots on the history chart and in CSV exports.");
        ui.add_space(8.0);
        let current = self.eval.as_ref().map(|e| e.current);
        card(ui, &c, false, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, t) in SYMPTOM_TAGS.iter().enumerate() {
                    let mut on = self.sym_mask & (1 << i) != 0;
                    if ui.checkbox(&mut on, *t).changed() {
                        self.sym_mask ^= 1 << i;
                    }
                }
            });
            ui.add(egui::TextEdit::multiline(&mut self.sym_note).hint_text("Optional note").desired_rows(2).desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                let can = (self.sym_mask != 0 || !self.sym_note.trim().is_empty()) && current.is_some();
                if ui.add_enabled(can, egui::Button::new("SAVE ENTRY")).clicked() {
                    self.symptoms.push(Symptom { time: model::now_unix(), mask: self.sym_mask, note: self.sym_note.trim().to_owned(), pressure_hpa: current.unwrap_or(f64::NAN), place: self.s.place.label() });
                    self.sym_mask = 0;
                    self.sym_note.clear();
                    self.status = Some(match store::save_symptoms(&self.symptoms) {
                        Ok(()) => "Symptom entry saved.".into(),
                        Err(e) => format!("Could not save: {e}"),
                    });
                }
                if let Some(p) = current {
                    label2(ui, &c, format!("Pressure now {}", fmt::pressure(&self.s, p)));
                }
            });
        });
        let mut delete = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (i, sym) in self.symptoms.iter().enumerate().rev() {
                ui.horizontal(|ui| {
                    let when = chrono::DateTime::from_timestamp(sym.time, 0).map(|t| t.with_timezone(&chrono::Local).format("%a %d %b %H:%M").to_string()).unwrap_or_default();
                    ui.label(RichText::new(when).strong());
                    ui.label(sym.tags().join(", "));
                    if !sym.note.is_empty() {
                        label2(ui, &c, format!("“{}”", sym.note));
                    }
                    label2(ui, &c, format!("{} · {}", fmt::pressure(&self.s, sym.pressure_hpa), sym.place));
                    if ui.small_button("🗑").on_hover_text("Delete entry").clicked() {
                        delete = Some(i);
                    }
                });
            }
        });
        if let Some(i) = delete {
            self.symptoms.remove(i);
            let _ = store::save_symptoms(&self.symptoms);
        }
    }

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        let c = self.pal;
        let before = serde_json::to_string(&self.s).unwrap_or_default();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("Settings");
            card(ui, &c, false, |ui| {
                label2(ui, &c, "UNITS");
                ui.horizontal(|ui| {
                    ui.label("Temperature");
                    ui.selectable_value(&mut self.s.temp_unit, 0, "°C");
                    ui.selectable_value(&mut self.s.temp_unit, 1, "°F");
                });
                ui.horizontal(|ui| {
                    ui.label("Wind");
                    ui.selectable_value(&mut self.s.wind_unit, 0, "km/h");
                    ui.selectable_value(&mut self.s.wind_unit, 1, "mph");
                    ui.selectable_value(&mut self.s.wind_unit, 2, "m/s");
                });
                ui.horizontal(|ui| {
                    ui.label("Pressure");
                    ui.selectable_value(&mut self.s.pressure_unit, 0, "hPa");
                    ui.selectable_value(&mut self.s.pressure_unit, 1, "inHg");
                    ui.selectable_value(&mut self.s.pressure_unit, 2, "mmHg");
                });
            });
            card(ui, &c, false, |ui| {
                label2(ui, &c, "PRESSURE ALERTS");
                egui::Grid::new("thr").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                    ui.label("Low below");
                    ui.add(egui::DragValue::new(&mut self.s.low_hpa).range(950.0..=1020.0).speed(0.5).suffix(" hPa"));
                    ui.end_row();
                    ui.label("Very high above");
                    ui.add(egui::DragValue::new(&mut self.s.high_hpa).range(1010.0..=1060.0).speed(0.5).suffix(" hPa"));
                    ui.end_row();
                    ui.label("Fall/rise in 3 h");
                    ui.add(egui::DragValue::new(&mut self.s.drop3_hpa).range(0.5..=10.0).speed(0.1).suffix(" hPa"));
                    ui.end_row();
                    ui.label("Fall/rise in 12 h");
                    ui.add(egui::DragValue::new(&mut self.s.change12_hpa).range(1.0..=20.0).speed(0.1).suffix(" hPa"));
                    ui.end_row();
                });
                if self.s.high_hpa <= self.s.low_hpa + 5.0 {
                    self.s.high_hpa = self.s.low_hpa + 5.0;
                }
                ui.checkbox(&mut self.s.banner_enabled, "Show the red warning banner");
                ui.checkbox(&mut self.s.notifications_enabled, "Notify me (Windows notification) when a new warning appears while BaroWeather is open");
                if ui.button("Reset to defaults (1005 / 1030 / 2 / 4 hPa)").clicked() {
                    let d = Settings::default();
                    (self.s.low_hpa, self.s.high_hpa, self.s.drop3_hpa, self.s.change12_hpa) = (d.low_hpa, d.high_hpa, d.drop3_hpa, d.change12_hpa);
                }
            });
            card(ui, &c, false, |ui| {
                label2(ui, &c, "READING AND VISIBILITY");
                ui.horizontal_wrapped(|ui| {
                    ui.label("Text size");
                    for v in [1.0, 1.1, 1.25, 1.5, 1.75, 2.0] {
                        ui.selectable_value(&mut self.s.text_scale, v, format!("{:.0}%", v * 100.0));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Theme");
                    for (i, n) in theme::NAMES.iter().enumerate() {
                        ui.selectable_value(&mut self.s.theme, i, *n);
                    }
                });
                ui.checkbox(&mut self.s.chart_patterns, "Colour-blind-safe chart patterns");
                ui.checkbox(&mut self.s.reduce_motion, "Reduce motion (no gauge needle animation)");
            });
            card(ui, &c, false, |ui| {
                label2(ui, &c, "SAVED PLACES");
                let mut remove = None;
                for (i, p) in self.s.places.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{} {}", if p.starred { "★" } else { " " }, p.label()));
                        if ui.small_button("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    self.s.places.remove(i);
                }
                if self.s.places.is_empty() {
                    label2(ui, &c, "None — star places from the Favorites page.");
                }
            });
            card(ui, &c, false, |ui| {
                label2(ui, &c, "ABOUT");
                ui.label(format!("BaroWeather for Windows {} · shared Rust core {}", env!("CARGO_PKG_VERSION"), "baroweather-core 0.1.0"));
                ui.label(format!("Graphics: {}", crate::RENDERER.lock().map(|r| r.clone()).unwrap_or_default()));
                ui.label("No account, ads or analytics. Settings, places and the symptom log stay on this PC.");
                label2(ui, &c, "Weather data by Open-Meteo.com (CC BY 4.0); fallback data from MET Norway (CC BY 4.0).");
                ui.label(RichText::new("Informational weather guidance, not medical advice.").strong());
            });
        });
        if serde_json::to_string(&self.s).unwrap_or_default() != before {
            self.save();
            if let Some(d) = self.data.clone() {
                self.eval = Some(model::evaluate(&d, self.s.config(), (self.s.previous_level != 0).then(|| AlertLevel::from_id(self.s.previous_level))));
            }
        }
    }

    /// PNG export of the chart, and the README screenshot mode.
    fn screenshots(&mut self, ctx: &egui::Context) {
        let img = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
        let want_history = self.shot.as_ref().is_some_and(|sh| sh.frames == 2) && matches!(std::env::var("BAROWEATHER_PAGE").as_deref(), Ok("history") | Ok("uv")) && self.page != Page::History;
        if want_history {
            let m = if std::env::var("BAROWEATHER_PAGE").as_deref() == Ok("uv") { Metric::Uv } else { Metric::Pressure };
            self.open_history(m);
        }
        if self.shot.as_ref().is_some_and(|sh| sh.frames == 2) && std::env::var("BAROWEATHER_PAGE").as_deref() == Ok("settings") {
            self.page = Page::Settings;
        }
        if self.shot.as_ref().is_some_and(|sh| sh.frames == 2) {
            match std::env::var("BAROWEATHER_PAGE").as_deref() {
                Ok("temp") => self.page = Page::Temp,
                Ok("map-baro") => self.open_map(maps::Mode::Baro),
                Ok("map-wind") => self.open_map(maps::Mode::Wind),
                Ok("map-sat") => self.open_map(maps::Mode::Sat),
                Ok("map-rain") => self.open_map(maps::Mode::Rain),
                _ => {}
            }
        }
        let ready = (self.page != Page::History || self.series.is_some()) && !self.extras_loading && self.map.as_ref().is_none_or(|m| !m.busy());
        if let Some(sh) = &mut self.shot {
            ctx.request_repaint();
            if self.data.is_some() {
                sh.frames += 1;
            }
            if !ready {
                sh.frames = sh.frames.min(3);
            }
            if sh.frames == 30 && !sh.requested {
                sh.requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
        }
        let Some(img) = img else { return };
        let ppp = ctx.pixels_per_point();
        let [w, h] = img.size;
        let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
        let Some(full) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) else { return };
        if let Some((path, r)) = self.png_export.take() {
            let (x, y) = ((r.left() * ppp) as u32, (r.top() * ppp) as u32);
            let (cw, ch) = (((r.width() * ppp) as u32).min(w as u32 - x), ((r.height() * ppp) as u32).min(h as u32 - y));
            let crop = image::imageops::crop_imm(&full, x, y, cw, ch).to_image();
            self.status = Some(match crop.save(&path) {
                Ok(()) => format!("Saved {}", path.display()),
                Err(e) => format!("Could not save: {e}"),
            });
        } else if let Some(sh) = &self.shot {
            let img = if full.width() > 1600 { image::imageops::resize(&full, 1600, full.height() * 1600 / full.width(), image::imageops::FilterType::Lanczos3) } else { full };
            let _ = img.save(&sh.path);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
