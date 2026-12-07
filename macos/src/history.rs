//! Long-range pressure and UV histogram (PressureHistogramView / PressureChartActivity).

use crate::fmt;
use crate::model::Series;
use crate::store::{Settings, Symptom};
use crate::theme::Palette;
use chrono::{Local, NaiveDateTime, TimeZone};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke};

#[derive(Clone, Copy, PartialEq)]
pub enum Window {
    Week,
    Month,
    All,
}

/// What the history chart shows.
#[derive(Clone, Copy, PartialEq)]
pub enum Metric {
    Pressure,
    Uv,
}

pub struct HistState {
    pub hourly: bool,
    pub window: Window,
    pub metric: Metric,
}

impl Default for HistState {
    fn default() -> Self {
        HistState { hourly: false, window: Window::Week, metric: Metric::Pressure }
    }
}

fn values<'a>(s: &'a Series, m: Metric) -> &'a [f64] {
    match m {
        Metric::Pressure => &s.hpa,
        Metric::Uv => &s.uv,
    }
}

/// One drawn bar (an hour, or a day average with its min/max).
#[derive(Clone, Debug)]
pub struct Bar {
    pub label: String,
    pub start: NaiveDateTime,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub forecast: bool,
}

pub fn bars(s: &Series, st: &HistState) -> Vec<Bar> {
    if s.times.is_empty() {
        return Vec::new();
    }
    let now = s.times[s.now_index.min(s.times.len() - 1)];
    let half_days = match st.window {
        Window::Week => Some(3.5),
        Window::Month => Some(15.0),
        Window::All => None,
    };
    let in_window = |t: &NaiveDateTime| match half_days {
        Some(h) => (*t - now).num_minutes().abs() as f64 <= h * 24.0 * 60.0,
        None => true,
    };
    let vals = values(s, st.metric);
    if st.hourly {
        return s
            .times
            .iter()
            .zip(vals)
            .enumerate()
            .filter(|(_, (t, v))| in_window(t) && !v.is_nan())
            .map(|(i, (t, v))| Bar { label: fmt::short_dt(t), start: *t, value: *v, min: *v, max: *v, forecast: i > s.now_index })
            .collect();
    }
    let mut out: Vec<(Bar, f64, usize)> = Vec::new();
    for (i, (t, v)) in s.times.iter().zip(vals).enumerate() {
        if !in_window(t) || v.is_nan() {
            continue;
        }
        let date = t.date();
        match out.last_mut() {
            Some((b, sum, n)) if b.start.date() == date => {
                *sum += v;
                *n += 1;
                b.min = b.min.min(*v);
                b.max = b.max.max(*v);
                b.value = *sum / *n as f64;
                b.forecast = b.forecast && i > s.now_index;
            }
            _ => out.push((Bar { label: date.format("%a %d %b").to_string(), start: date.and_hms_opt(0, 0, 0).unwrap(), value: *v, min: *v, max: *v, forecast: i > s.now_index }, *v, 1)),
        }
    }
    // UV: a day's bar is its peak (the average over day and night means little).
    let peak = st.metric == Metric::Uv;
    out.into_iter()
        .map(|(mut b, _, _)| {
            if peak {
                b.value = b.max;
            }
            b
        })
        .collect()
}

pub struct Stats {
    pub min: f64,
    pub max: f64,
    pub avg: f64,
    pub change: f64,
    pub fc_low: f64,
    pub fc_high: f64,
    pub count: usize,
}

pub fn stats(b: &[Bar]) -> Option<Stats> {
    if b.is_empty() {
        return None;
    }
    let min = b.iter().map(|x| x.min).fold(f64::MAX, f64::min);
    let max = b.iter().map(|x| x.max).fold(f64::MIN, f64::max);
    let avg = b.iter().map(|x| x.value).sum::<f64>() / b.len() as f64;
    let fc: Vec<&Bar> = b.iter().filter(|x| x.forecast).collect();
    Some(Stats {
        min,
        max,
        avg,
        change: b[b.len() - 1].value - b[0].value,
        fc_low: fc.iter().map(|x| x.min).fold(f64::NAN, f64::min),
        fc_high: fc.iter().map(|x| x.max).fold(f64::NAN, f64::max),
        count: b.len(),
    })
}

fn hatch(p: &egui::Painter, r: Rect, kind: u8, col: Color32) {
    let clip = p.with_clip_rect(r);
    let st = Stroke::new(1.0_f32, col);
    let step = 5.0;
    match kind {
        0 => {
            let mut x = r.left() - r.height();
            while x < r.right() {
                clip.line_segment([pos2(x, r.bottom()), pos2(x + r.height(), r.top())], st);
                x += step;
            }
        }
        1 => {
            let mut y = r.top();
            while y < r.bottom() {
                clip.line_segment([pos2(r.left(), y), pos2(r.right(), y)], st);
                y += step;
            }
        }
        _ => {
            let mut x = r.left();
            while x < r.right() {
                clip.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], st);
                x += step;
            }
        }
    }
}

/// Draw the histogram; returns the chart rect (for PNG export).
pub fn chart(ui: &mut egui::Ui, b: &[Bar], metric: Metric, s: &Settings, symptoms: &[Symptom], c: &Palette, size: egui::Vec2) -> Rect {
    if metric == Metric::Uv {
        return uv_chart(ui, b, c, size);
    }
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 10.0_f32, c.surface);
    if b.is_empty() {
        p.text(rect.center(), Align2::CENTER_CENTER, "No pressure history yet", FontId::proportional(14.0), c.text2);
        return rect;
    }
    // Plot area with room for the unit label (top), y labels (left), x labels (bottom).
    // Right margin holds the LOW/HIGH labels so bars never cover them.
    let plot = Rect::from_min_max(rect.min + vec2(56.0, 42.0), rect.max - vec2(48.0, 34.0));
    let lo0 = b.iter().map(|x| x.min).fold(f64::MAX, f64::min).min(s.low_hpa);
    let hi0 = b.iter().map(|x| x.max).fold(f64::MIN, f64::max).max(s.high_hpa);
    let pad = ((hi0 - lo0) * 0.08).max(2.0);
    let (lo, hi) = (lo0 - pad, hi0 + pad);
    let y = |v: f64| plot.bottom() - ((v - lo) / (hi - lo)) as f32 * plot.height();
    let unit = baroweather_core::units::PressureUnit::from_id(s.pressure_unit).suffix();
    p.text(rect.min + vec2(12.0, 12.0), Align2::LEFT_TOP, unit, FontId::proportional(12.0), c.text2);
    for i in 0..=4 {
        let v = lo + (hi - lo) * i as f64 / 4.0;
        let yy = y(v);
        p.line_segment([pos2(plot.left(), yy), pos2(plot.right(), yy)], Stroke::new(0.5_f32, c.divider));
        p.text(pos2(plot.left() - 6.0, yy), Align2::RIGHT_CENTER, fmt::pressure_num(s, v), FontId::proportional(11.0), c.text2);
    }
    let n = b.len();
    let slot = plot.width() / n as f32;
    let bw = (slot * 0.78).max(1.0);
    let mut now_x = None;
    for (i, bar) in b.iter().enumerate() {
        let x = plot.left() + slot * i as f32 + (slot - bw) / 2.0;
        let r = Rect::from_min_max(pos2(x, y(bar.value)), pos2(x + bw, plot.bottom()));
        let (col, kind) = if bar.value < s.low_hpa {
            (c.alert, 0)
        } else if bar.value > s.high_hpa {
            (c.warm, 2)
        } else {
            (c.accent, 1)
        };
        let fill = if bar.forecast { col.gamma_multiply(0.45) } else { col };
        p.rect_filled(r, 1.5_f32, fill);
        if bar.forecast {
            p.rect_stroke(r, 1.5_f32, Stroke::new(1.0_f32, col), egui::StrokeKind::Inside);
            if now_x.is_none() {
                now_x = Some(x - (slot - bw) / 2.0);
            }
        }
        if s.chart_patterns && bw >= 4.0 {
            hatch(&p, r, kind, c.background.gamma_multiply(0.7));
        }
    }
    if let Some(x) = now_x {
        p.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], Stroke::new(1.5_f32, c.text));
        p.text(pos2(x + 4.0, plot.top() - 4.0), Align2::LEFT_BOTTOM, "now ➡ forecast", FontId::proportional(11.0), c.text2);
    }
    for (t, col, name) in [(s.low_hpa, c.alert, "LOW"), (s.high_hpa, c.warm, "HIGH")] {
        let yy = y(t);
        p.extend(Shape::dashed_line(&[pos2(plot.left(), yy), pos2(plot.right(), yy)], Stroke::new(1.5_f32, col), 6.0, 4.0));
        p.text(pos2(plot.right() + 6.0, yy), Align2::LEFT_CENTER, name, FontId::proportional(11.0), col);
    }
    // x labels: about 6 evenly spaced.
    let every = (n / 6).max(1);
    for i in (0..n).step_by(every) {
        let x = plot.left() + slot * (i as f32 + 0.5);
        let t = if b[i].start.format("%H:%M").to_string() == "00:00" { b[i].start.format("%d %b").to_string() } else { b[i].start.format("%d %b %H:%M").to_string() };
        p.text(pos2(x, plot.bottom() + 6.0), Align2::CENTER_TOP, t, FontId::proportional(11.0), c.text2);
    }
    // Symptom dots.
    for sym in symptoms {
        let Some(t) = Local.timestamp_opt(sym.time, 0).single().map(|t| t.naive_local()) else { continue };
        if let Some(i) = b.iter().rposition(|bar| bar.start <= t) {
            if i + 1 < n || (t - b[i].start).num_hours() < 24 {
                let x = plot.left() + slot * (i as f32 + 0.5);
                p.circle_filled(pos2(x, y(b[i].value) - 7.0), 4.0, c.warm);
                p.circle_stroke(pos2(x, y(b[i].value) - 7.0), 4.0, Stroke::new(1.0_f32, c.background));
            }
        }
    }
    // Hover tooltip.
    if let Some(pos) = resp.hover_pos().filter(|p| plot.contains(*p)) {
        let i = (((pos.x - plot.left()) / slot) as usize).min(n - 1);
        let bar = &b[i];
        let x = plot.left() + slot * (i as f32 + 0.5);
        p.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], Stroke::new(1.0_f32, c.text2));
        let mut text = format!("{}\n{}", bar.label, fmt::pressure(s, bar.value));
        if bar.min != bar.max {
            text.push_str(&format!("\nmin {} · max {}", fmt::pressure(s, bar.min), fmt::pressure(s, bar.max)));
        }
        text.push_str(if bar.forecast { "\nforecast" } else { "\npast" });
        tooltip(&p, pos2(x, plot.top() + 8.0), &text, c, rect);
    }
    rect
}

/// UV index bars, coloured by WHO level, with the level boundaries as guides.
fn uv_chart(ui: &mut egui::Ui, b: &[Bar], c: &Palette, size: egui::Vec2) -> Rect {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 10.0_f32, c.surface);
    if b.is_empty() {
        p.text(rect.center(), Align2::CENTER_CENTER, "No UV data for this place", FontId::proportional(14.0), c.text2);
        return rect;
    }
    let plot = Rect::from_min_max(rect.min + vec2(44.0, 42.0), rect.max - vec2(92.0, 34.0));
    let hi = b.iter().map(|x| x.max).fold(8.0_f64, f64::max).ceil() + 1.0;
    let y = |v: f64| plot.bottom() - (v / hi) as f32 * plot.height();
    p.text(rect.min + vec2(12.0, 12.0), Align2::LEFT_TOP, "UV index", FontId::proportional(12.0), c.text2);
    let step = if hi > 12.0 { 3 } else { 2 };
    for v in (0..=hi as i32).step_by(step) {
        let yy = y(v as f64);
        p.line_segment([pos2(plot.left(), yy), pos2(plot.right(), yy)], Stroke::new(0.5_f32, c.divider));
        p.text(pos2(plot.left() - 6.0, yy), Align2::RIGHT_CENTER, v.to_string(), FontId::proportional(11.0), c.text2);
    }
    let n = b.len();
    let slot = plot.width() / n as f32;
    let bw = (slot * 0.78).max(1.0);
    let mut now_x = None;
    for (i, bar) in b.iter().enumerate() {
        let x = plot.left() + slot * i as f32 + (slot - bw) / 2.0;
        let col = crate::draw::uv_color(bar.value);
        if bar.value > 0.0 {
            let r = Rect::from_min_max(pos2(x, y(bar.value).min(plot.bottom() - 1.5)), pos2(x + bw, plot.bottom()));
            p.rect_filled(r, 1.5_f32, if bar.forecast { col.gamma_multiply(0.45) } else { col });
            if bar.forecast {
                p.rect_stroke(r, 1.5_f32, Stroke::new(1.0_f32, col), egui::StrokeKind::Inside);
            }
        }
        if bar.forecast && now_x.is_none() {
            now_x = Some(x - (slot - bw) / 2.0);
        }
    }
    if let Some(x) = now_x {
        p.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], Stroke::new(1.5_f32, c.text));
        p.text(pos2(x + 4.0, plot.top() - 4.0), Align2::LEFT_BOTTOM, "now ➡ forecast", FontId::proportional(11.0), c.text2);
    }
    for (t, name) in [(3.0, "MODERATE"), (6.0, "HIGH"), (8.0, "VERY HIGH"), (11.0, "EXTREME")] {
        if t > hi {
            continue;
        }
        let yy = y(t);
        let col = crate::draw::uv_color(t);
        p.extend(Shape::dashed_line(&[pos2(plot.left(), yy), pos2(plot.right(), yy)], Stroke::new(1.0_f32, col), 6.0, 4.0));
        p.text(pos2(plot.right() + 6.0, yy), Align2::LEFT_CENTER, name, FontId::proportional(10.5), col);
    }
    let every = (n / 6).max(1);
    for i in (0..n).step_by(every) {
        let x = plot.left() + slot * (i as f32 + 0.5);
        let t = if b[i].start.format("%H:%M").to_string() == "00:00" { b[i].start.format("%d %b").to_string() } else { b[i].start.format("%d %b %H:%M").to_string() };
        p.text(pos2(x, plot.bottom() + 6.0), Align2::CENTER_TOP, t, FontId::proportional(11.0), c.text2);
    }
    if let Some(pos) = resp.hover_pos().filter(|p| plot.contains(*p)) {
        let i = (((pos.x - plot.left()) / slot) as usize).min(n - 1);
        let bar = &b[i];
        let x = plot.left() + slot * (i as f32 + 0.5);
        p.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], Stroke::new(1.0_f32, c.text2));
        let mut text = if bar.min != bar.max {
            format!("{}\npeak UV {:.1} ({})", bar.label, bar.value, fmt::uv_text(bar.value))
        } else {
            format!("{}\nUV {:.1} ({})", bar.label, bar.value, fmt::uv_text(bar.value))
        };
        text.push_str(if bar.forecast { "\nforecast" } else { "\npast" });
        tooltip(&p, pos2(x, plot.top() + 8.0), &text, c, rect);
    }
    rect
}

fn tooltip(p: &egui::Painter, at: Pos2, text: &str, c: &Palette, bounds: Rect) {
    let g = p.layout_no_wrap(text.to_owned(), FontId::proportional(12.0), c.text);
    let size = g.size() + vec2(16.0, 12.0);
    let mut min = at + vec2(8.0, 0.0);
    if min.x + size.x > bounds.right() - 4.0 {
        min.x = at.x - size.x - 8.0;
    }
    let r = Rect::from_min_size(min, size);
    p.rect_filled(r, 6.0_f32, c.surface_raised);
    p.rect_stroke(r, 6.0_f32, Stroke::new(1.0_f32, c.divider), egui::StrokeKind::Inside);
    p.galley(r.min + vec2(8.0, 6.0), g, c.text);
}

/// CSV of the full UV series.
pub fn uv_csv(s: &Series) -> String {
    let mut out = String::from("time_local,uv_index,kind\n");
    for (i, (t, v)) in s.times.iter().zip(&s.uv).enumerate() {
        if !v.is_nan() {
            out.push_str(&format!("{},{:.1},{}\n", t.format("%Y-%m-%d %H:%M"), v, if i > s.now_index { "forecast" } else { "past" }));
        }
    }
    out
}

/// CSV of the full series plus symptom annotations (as on Android).
pub fn csv(s: &Series, symptoms: &[Symptom], place: &str) -> String {
    let mut out = String::from("time_local,sea_level_pressure_hpa,kind,symptoms,note\n");
    let esc = |t: &str| format!("\"{}\"", t.replace('"', "\"\""));
    for (i, (t, v)) in s.times.iter().zip(&s.hpa).enumerate() {
        out.push_str(&format!("{},{:.1},{},,\n", t.format("%Y-%m-%d %H:%M"), v, if i > s.now_index { "forecast" } else { "past" }));
    }
    for sym in symptoms.iter().filter(|x| place.is_empty() || x.place == place) {
        if let Some(t) = Local.timestamp_opt(sym.time, 0).single() {
            out.push_str(&format!("{},{:.1},symptom,{},{}\n", t.format("%Y-%m-%d %H:%M"), sym.pressure_hpa, esc(&sym.tags().join("; ")), esc(&sym.note)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn series() -> Series {
        let t0 = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap().and_hms_opt(0, 0, 0).unwrap();
        let times: Vec<NaiveDateTime> = (0..72).map(|h| t0 + chrono::Duration::hours(h)).collect();
        let hpa: Vec<f64> = (0..72).map(|h| 1000.0 + h as f64 * 0.5).collect();
        let uv: Vec<f64> = (0..72).map(|h| { let x = (h % 24) as f64; if (8.0..=16.0).contains(&x) { 8.0 - (x - 12.0).abs() * 2.0 } else { 0.0 } }).collect();
        Series { times, hpa, uv, now_index: 30 }
    }

    #[test]
    fn uv_daily_bars_show_the_peak() {
        let s = series();
        let d = bars(&s, &HistState { hourly: false, window: Window::All, metric: Metric::Uv });
        assert_eq!(d.len(), 3);
        assert_eq!((d[0].value, d[0].min, d[0].max), (8.0, 0.0, 8.0));
        let h = bars(&s, &HistState { hourly: true, window: Window::All, metric: Metric::Uv });
        assert_eq!(h.len(), 72);
        assert_eq!(h[12].value, 8.0);
        assert_eq!(uv_csv(&s).lines().count(), 73);
    }

    #[test]
    fn hourly_and_daily_bars_and_stats() {
        let s = series();
        let h = bars(&s, &HistState { hourly: true, window: Window::All, metric: Metric::Pressure });
        assert_eq!(h.len(), 72);
        assert!(!h[30].forecast && h[31].forecast);
        let d = bars(&s, &HistState { hourly: false, window: Window::All, metric: Metric::Pressure });
        assert_eq!(d.len(), 3);
        assert_eq!((d[0].min, d[0].max), (1000.0, 1011.5));
        assert!((d[0].value - 1005.75).abs() < 1e-9);
        assert!(!d[1].forecast, "a day containing now counts as past");
        assert!(d[2].forecast);
        let st = stats(&d).unwrap();
        assert_eq!((st.min, st.max, st.count), (1000.0, 1035.5, 3));
        let csv = csv(&s, &[], "");
        assert!(csv.starts_with("time_local,sea_level_pressure_hpa"));
        assert_eq!(csv.lines().count(), 73);
    }
}
