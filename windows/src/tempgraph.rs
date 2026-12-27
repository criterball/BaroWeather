//! Hour-by-hour temperature, feels-like and chance of rain (Android 0.5.0 `TempGraphView`).
//! Drag or scroll sideways to move through the days; pinch, Ctrl+scroll, the buttons or a
//! double-click to zoom. Hover an hour for its values.

use crate::model::Hour;
use crate::store::Settings;
use crate::theme::Palette;
use baroweather_core::units::c_to_f;
use eframe::egui::{self, pos2, vec2, Align2, FontId, Pos2, Rect, Sense, Shape, Stroke};

/// Zoom and scroll position (points per hour, scrolled distance).
#[derive(Clone, Copy)]
pub struct TempView {
    pub hour_w: f32,
    pub offset: f32,
}

impl Default for TempView {
    fn default() -> Self {
        // 0 = as narrow as allowed: the whole forecast fits the window until the user zooms in
        TempView { hour_w: 0.0, offset: 0.0 }
    }
}

const GUTTER: f32 = 46.0;
/// Room left of the first hour, so its label is not under the scale.
const PAD: f32 = 14.0;
const MAX_HOUR_W: f32 = 80.0;
/// From this width on, every hour gets its own label and value.
const DETAIL_W: f32 = 34.0;

pub fn show(ui: &mut egui::Ui, hours: &[Hour], s: &Settings, c: &Palette, v: &mut TempView) {
    let rect = ui.available_rect_before_wrap();
    let resp = ui.allocate_rect(rect, Sense::click_and_drag());
    let n = hours.len();
    if n == 0 {
        return;
    }
    let plot_w = rect.width() - GUTTER;
    let fit_w = ((plot_w - 24.0 - PAD) / n as f32).max(2.0);
    let min_w = fit_w.min(MAX_HOUR_W);

    // --- input: drag, sideways scroll, zoom about the pointer, double-click ---------------
    let anchor = resp.hover_pos().map(|p| p.x - rect.left() - GUTTER).unwrap_or(plot_w / 2.0);
    let mut zoom = 1.0;
    if resp.hovered() {
        let (z, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
        zoom *= z;
        // plain scrolling pans; a vertical wheel also pans (there is nothing to scroll up/down)
        v.offset -= if scroll.x.abs() > scroll.y.abs() { scroll.x } else { scroll.y };
    }
    if resp.dragged() {
        v.offset -= resp.drag_delta().x;
    }
    if resp.double_clicked() {
        zoom = if v.hour_w > fit_w * 1.5 { fit_w / v.hour_w } else { DETAIL_W * 1.3 / v.hour_w };
    }
    v.hour_w = v.hour_w.clamp(min_w, MAX_HOUR_W);
    if (zoom - 1.0).abs() > f32::EPSILON {
        let new_w = (v.hour_w * zoom).clamp(min_w, MAX_HOUR_W);
        v.offset = (v.offset + anchor) * new_w / v.hour_w - anchor;
        v.hour_w = new_w;
    }
    v.hour_w = v.hour_w.clamp(min_w, MAX_HOUR_W);
    let max_off = (n as f32 * v.hour_w + 24.0 + PAD - plot_w).max(0.0);
    v.offset = v.offset.clamp(0.0, max_off);
    let hw = v.hour_w;

    // --- layout --------------------------------------------------------------------------
    let unit = |t: f64| if s.temp_unit == 1 { c_to_f(t) } else { t };
    let top = rect.top() + 56.0;
    let axis_h = 30.0;
    let rain_h = 56.0;
    let rain_top = rect.bottom() - axis_h - rain_h;
    let bottom = rain_top - 18.0;
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for h in hours {
        for t in [h.temperature, h.apparent_temperature] {
            if !t.is_nan() {
                lo = lo.min(unit(t));
                hi = hi.max(unit(t));
            }
        }
    }
    if lo > hi {
        return;
    }
    let (lo, hi) = ((lo - 1.0).floor(), (hi + 1.0).ceil());
    let step = if hi - lo > 30.0 { 10.0 } else { 5.0 };
    let y_of = |t: f64| bottom - ((t - lo) / (hi - lo)) as f32 * (bottom - top);
    let x0 = rect.left() + GUTTER + PAD - v.offset;
    let x_of = |i: usize| x0 + i as f32 * hw;
    let p = ui.painter_at(rect);
    let plot = p.with_clip_rect(Rect::from_min_max(pos2(rect.left() + GUTTER, rect.top()), rect.max));
    let grid = Stroke::new(1.0_f32, c.divider.gamma_multiply(0.7));
    let font = |size: f32| FontId::proportional(size);

    let mut t = (lo / step).ceil() * step;
    while t <= hi {
        p.hline(rect.left() + GUTTER..=rect.right(), y_of(t), grid);
        t += step;
    }

    let first = ((v.offset / hw) as usize).saturating_sub(2);
    let last = (((v.offset + plot_w) / hw) as usize + 2).min(n - 1);
    let label_every = if hw >= DETAIL_W { 1 } else if hw >= 14.0 { 3 } else if hw >= 8.0 { 6 } else { 12 };

    // day separators, day names, hour labels
    for (i, h) in hours.iter().enumerate().take(last + 1).skip(first) {
        let Some(hour) = h.time.get(11..13).and_then(|x| x.parse::<usize>().ok()) else { continue };
        let x = x_of(i);
        if hour == 0 || i == 0 {
            plot.vline(x, (top - 30.0)..=(rect.bottom() - axis_h + 4.0), grid);
            let day = h.time.get(..10).unwrap_or("");
            let num = day.get(8..10).and_then(|d| d.parse::<u32>().ok()).unwrap_or(0);
            plot.text(pos2(x + 5.0, top - 34.0), Align2::LEFT_BOTTOM, format!("{} {num}", crate::fmt::day_name(day, false)), FontId::proportional(15.0), c.text);
        }
        if hour % label_every == 0 {
            plot.text(pos2(x, rect.bottom() - 9.0), Align2::CENTER_BOTTOM, format!("{hour:02}"), font(13.0), c.text2);
        }
    }

    // rain chance bars
    let rain_col = c.accent.gamma_multiply(0.45);
    for (i, h) in hours.iter().enumerate().take(last + 1).skip(first) {
        let pr = h.precipitation_probability;
        if pr.is_nan() || pr <= 0.0 {
            continue;
        }
        let x = x_of(i);
        let bh = (pr / 100.0) as f32 * rain_h;
        plot.rect_filled(Rect::from_min_max(pos2(x - hw * 0.38, rain_top + rain_h - bh), pos2(x + hw * 0.38, rain_top + rain_h)), 1.0, rain_col);
        if hw >= DETAIL_W && pr >= 10.0 {
            plot.text(pos2(x, rain_top + rain_h - bh - 3.0), Align2::CENTER_BOTTOM, format!("{pr:.0}%"), font(11.0), c.text2);
        }
    }

    // temperature area and line, feels-like dashed
    let pts: Vec<(usize, Pos2)> = (first..=last).filter(|&i| !hours[i].temperature.is_nan()).map(|i| (i, pos2(x_of(i), y_of(unit(hours[i].temperature))))).collect();
    let fill = c.warm.gamma_multiply(0.16);
    for w in pts.windows(2) {
        let (a, b) = (w[0].1, w[1].1);
        plot.add(Shape::convex_polygon(vec![a, b, pos2(b.x, bottom), pos2(a.x, bottom)], fill, Stroke::NONE));
    }
    let feels: Vec<Pos2> = (first..=last).filter(|&i| !hours[i].apparent_temperature.is_nan()).map(|i| pos2(x_of(i), y_of(unit(hours[i].apparent_temperature)))).collect();
    if feels.len() > 1 {
        plot.extend(Shape::dashed_line(&feels, Stroke::new(2.0_f32, c.accent), 7.0, 5.0));
    }
    if pts.len() > 1 {
        plot.add(Shape::line(pts.iter().map(|x| x.1).collect(), Stroke::new(2.6_f32, c.warm)));
    }

    // values: every hour when zoomed in, else each day's high and low
    if hw >= DETAIL_W {
        for &(i, pt) in &pts {
            plot.circle_filled(pt, 3.0, c.warm);
            plot.text(pt - vec2(0.0, 9.0), Align2::CENTER_BOTTOM, format!("{:.0}°", unit(hours[i].temperature)), font(13.0), c.text);
        }
    } else {
        let mut start = 0;
        let mut placed: Vec<Pos2> = Vec::new();
        // a label that would overlap one already drawn is left out (two days' lows either side of midnight)
        let mut free = |at: Pos2| {
            let ok = placed.iter().all(|q| (q.x - at.x).abs() > 30.0 || (q.y - at.y).abs() > 18.0);
            if ok {
                placed.push(at);
            }
            ok
        };
        while start < n {
            let day = hours[start].time.get(..10).unwrap_or("");
            let end = (start..n).find(|&k| !hours[k].time.starts_with(day)).unwrap_or(n).max(start + 1);
            let valid = (start..end).filter(|&k| !hours[k].temperature.is_nan());
            let hi_i = valid.clone().max_by(|&a, &b| hours[a].temperature.total_cmp(&hours[b].temperature));
            let lo_i = valid.min_by(|&a, &b| hours[a].temperature.total_cmp(&hours[b].temperature));
            if end >= first && start <= last {
                if let Some(k) = hi_i.filter(|&k| free(pos2(x_of(k), y_of(unit(hours[k].temperature)) - 10.0))) {
                    plot.text(pos2(x_of(k), y_of(unit(hours[k].temperature)) - 10.0), Align2::CENTER_BOTTOM, format!("{:.0}°", unit(hours[k].temperature)), FontId::proportional(14.5), c.text);
                }
                if let Some(k) = lo_i.filter(|&k| free(pos2(x_of(k), y_of(unit(hours[k].temperature)) + 8.0))) {
                    plot.text(pos2(x_of(k), y_of(unit(hours[k].temperature)) + 8.0), Align2::CENTER_TOP, format!("{:.0}°", unit(hours[k].temperature)), FontId::proportional(14.5), c.text);
                }
            }
            start = end;
        }
    }

    // "now" marker on the first hour
    plot.vline(x_of(0), (top - 12.0)..=bottom, Stroke::new(1.5_f32, c.alert));
    plot.text(pos2(x_of(0) + 4.0, top - 12.0), Align2::LEFT_BOTTOM, "now", font(13.0), c.text);

    // hover: line and values for the nearest hour
    if let Some(hp) = resp.hover_pos().filter(|hp| hp.x > rect.left() + GUTTER) {
        let i = (((hp.x - x0) / hw).round().max(0.0) as usize).min(n - 1);
        let h = &hours[i];
        plot.vline(x_of(i), top..=(rain_top + rain_h), Stroke::new(1.0_f32, c.text2));
        let tip = format!(
            "{} {}\nTemperature {}\nFeels like {}\nChance of rain {}",
            crate::fmt::day_name(&h.time, false),
            crate::fmt::hhmm(&h.time),
            crate::fmt::temp(s, h.temperature),
            crate::fmt::temp(s, h.apparent_temperature),
            crate::fmt::pct(h.precipitation_probability)
        );
        resp.clone().on_hover_text_at_pointer(tip);
    }

    // fixed temperature scale on the left
    let g = Rect::from_min_max(rect.min, pos2(rect.left() + GUTTER, rect.bottom()));
    p.rect_filled(g, 0.0, c.background);
    let mut t = (lo / step).ceil() * step;
    while t <= hi {
        p.text(pos2(g.right() - 6.0, y_of(t)), Align2::RIGHT_CENTER, format!("{t:.0}°"), font(13.0), c.text2);
        t += step;
    }
    p.text(pos2(g.right() - 6.0, rain_top + rain_h), Align2::RIGHT_BOTTOM, "rain", font(11.0), c.text2);
}

/// Zoom by a factor about the middle (for the buttons).
pub fn zoom_middle(v: &mut TempView, factor: f32, plot_w: f32) {
    let anchor = (plot_w - GUTTER) / 2.0;
    if v.hour_w <= 0.0 {
        return; // not drawn yet: it already shows the whole week
    }
    let new_w = (v.hour_w * factor).clamp(2.0, MAX_HOUR_W);
    v.offset = (v.offset + anchor) * new_w / v.hour_w - anchor;
    v.hour_w = new_w;
}

/// The hours from the current hour at the place on (the saved forecast also holds the past).
pub fn hours_ahead(d: &crate::model::WeatherData) -> &[Hour] {
    let now = chrono::Utc::now() + chrono::Duration::seconds(d.utc_offset.unwrap_or_else(|| chrono::Local::now().offset().local_minus_utc()) as i64);
    let key = now.format("%Y-%m-%dT%H").to_string();
    let i = d.hours.iter().position(|h| h.time.get(..13).is_some_and(|t| t >= key.as_str())).unwrap_or(d.hours.len());
    &d.hours[i..]
}
