//! Canvas-drawn views (no image assets), mirroring ConditionIconView,
//! PressureGaugeView, SparklineView, RangeBarView and the banner icon.

use crate::theme::Palette;
use baroweather_core::weather::{family, WeatherFamily};
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Shape, Stroke};
use std::f32::consts::PI;

/// Weather glyph for a WMO code inside `rect`.
pub fn condition_icon(p: &egui::Painter, rect: Rect, code: i32, day: bool, c: &Palette) {
    let s = rect.width().min(rect.height());
    let ctr = rect.center();
    let sun = Color32::from_rgb(0xFF, 0xC1, 0x3B);
    let cloud = if c.dark { Color32::from_rgb(0xD8, 0xE3, 0xEE) } else { Color32::from_rgb(0x9A, 0xAE, 0xC0) };
    let rain = c.accent;
    let draw_sun = |p: &egui::Painter, at: Pos2, r: f32| {
        if day {
            p.circle_filled(at, r, sun);
            for i in 0..8 {
                let a = i as f32 * PI / 4.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([at + d * (r * 1.35), at + d * (r * 1.8)], Stroke::new(s * 0.045, sun));
            }
        } else {
            p.circle_filled(at, r, Color32::from_rgb(0xE8, 0xE4, 0xC9));
            p.circle_filled(at + vec2(r * 0.45, -r * 0.3), r * 0.85, if c.dark { c.surface } else { c.surface_raised });
        }
    };
    let draw_cloud = |p: &egui::Painter, at: Pos2, w: f32, col: Color32| {
        p.circle_filled(at + vec2(-w * 0.28, w * 0.06), w * 0.24, col);
        p.circle_filled(at + vec2(0.02 * w, -w * 0.08), w * 0.32, col);
        p.circle_filled(at + vec2(w * 0.3, w * 0.08), w * 0.22, col);
        p.rect_filled(Rect::from_min_max(at + vec2(-w * 0.28, w * 0.04), at + vec2(w * 0.3, w * 0.3)), 0.0, col);
    };
    match family(code) {
        WeatherFamily::Clear if code == 1 => {
            draw_sun(p, ctr + vec2(-s * 0.08, -s * 0.08), s * 0.2);
            draw_cloud(p, ctr + vec2(s * 0.12, s * 0.12), s * 0.42, cloud);
        }
        WeatherFamily::Clear => draw_sun(p, ctr, s * 0.24),
        WeatherFamily::Cloudy => {
            if code == 2 {
                draw_sun(p, ctr + vec2(-s * 0.16, -s * 0.14), s * 0.18);
            }
            draw_cloud(p, ctr + vec2(0.0, s * 0.02), s * 0.6, cloud);
        }
        WeatherFamily::Fog => {
            draw_cloud(p, ctr + vec2(0.0, -s * 0.1), s * 0.5, cloud);
            for i in 0..3 {
                let y = ctr.y + s * (0.18 + i as f32 * 0.1);
                p.line_segment([pos2(ctr.x - s * 0.3, y), pos2(ctr.x + s * 0.3, y)], Stroke::new(s * 0.04, cloud.gamma_multiply(0.8)));
            }
        }
        WeatherFamily::Drizzle | WeatherFamily::Rain => {
            draw_cloud(p, ctr + vec2(0.0, -s * 0.12), s * 0.56, cloud);
            let n = if family(code) == WeatherFamily::Drizzle { 3 } else { 4 };
            for i in 0..n {
                let x = ctr.x - s * 0.2 + i as f32 * s * 0.4 / (n - 1) as f32;
                let y = ctr.y + s * 0.2;
                p.line_segment([pos2(x, y), pos2(x - s * 0.05, y + s * 0.16)], Stroke::new(s * 0.045, rain));
            }
        }
        WeatherFamily::Snow => {
            draw_cloud(p, ctr + vec2(0.0, -s * 0.12), s * 0.56, cloud);
            for i in 0..3 {
                let at = pos2(ctr.x - s * 0.2 + i as f32 * s * 0.2, ctr.y + s * 0.28);
                for k in 0..3 {
                    let a = k as f32 * PI / 3.0;
                    let d = vec2(a.cos(), a.sin()) * s * 0.06;
                    p.line_segment([at - d, at + d], Stroke::new(s * 0.025, Color32::WHITE));
                }
            }
        }
        WeatherFamily::Storm => {
            draw_cloud(p, ctr + vec2(0.0, -s * 0.12), s * 0.56, cloud.gamma_multiply(0.85));
            let pts = vec![ctr + vec2(s * 0.02, s * 0.08), ctr + vec2(-s * 0.1, s * 0.26), ctr + vec2(0.0, s * 0.26), ctr + vec2(-s * 0.06, s * 0.42), ctr + vec2(s * 0.12, s * 0.2), ctr + vec2(s * 0.02, s * 0.2)];
            p.add(Shape::convex_polygon(pts, sun, Stroke::NONE));
        }
    }
}

pub const GAUGE_MIN: f64 = 980.0;
pub const GAUGE_MAX: f64 = 1045.0;

fn gauge_angle(hpa: f64) -> f32 {
    let t = ((hpa - GAUGE_MIN) / (GAUGE_MAX - GAUGE_MIN)).clamp(0.0, 1.0) as f32;
    PI + t * PI
}

fn arc(center: Pos2, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    let n = 48;
    (0..=n).map(|i| {
        let a = a0 + (a1 - a0) * i as f32 / n as f32;
        center + vec2(a.cos(), a.sin()) * r
    }).collect()
}

/// Semicircular 980–1045 hPa gauge: low/normal/high zones, ticks, needle.
pub fn gauge(p: &egui::Painter, rect: Rect, hpa: f64, low: f64, high: f64, c: &Palette) {
    let w = rect.width();
    let r = (w * 0.42).min(rect.height() * 0.78);
    let center = pos2(rect.center().x, rect.top() + r + 14.0);
    let sw = (r * 0.13).max(8.0);
    for (a, b, col) in [(GAUGE_MIN, low, c.alert), (low, high, c.ok), (high, GAUGE_MAX, c.warm)] {
        p.add(Shape::line(arc(center, r, gauge_angle(a), gauge_angle(b)), Stroke::new(sw, col)));
    }
    for v in [990.0, 1000.0, 1010.0, 1020.0, 1030.0, 1040.0] {
        let a = gauge_angle(v);
        let d = vec2(a.cos(), a.sin());
        p.line_segment([center + d * (r - sw * 0.9), center + d * (r - sw * 1.6)], Stroke::new(1.5_f32, c.text2));
    }
    let a = gauge_angle(hpa);
    let d = vec2(a.cos(), a.sin());
    p.line_segment([center, center + d * (r - sw * 0.4)], Stroke::new(3.5_f32, c.text));
    p.circle_filled(center, 7.0, c.text);
    p.circle_filled(center, 3.5, c.surface);
    let font = egui::FontId::proportional(11.0);
    p.text(center + vec2(-r, 14.0), egui::Align2::CENTER_TOP, "980", font.clone(), c.text2);
    p.text(center + vec2(r, 14.0), egui::Align2::CENTER_TOP, "1045", font, c.text2);
}

/// 24 h sparkline with threshold guides and min/max dots.
/// WHO UV index colours: green, yellow, orange, red, violet.
pub fn uv_color(uv: f64) -> Color32 {
    match uv {
        u if u < 3.0 => Color32::from_rgb(0x3E, 0xA7, 0x2D),
        u if u < 6.0 => Color32::from_rgb(0xF2, 0xC8, 0x1B),
        u if u < 8.0 => Color32::from_rgb(0xF5, 0x7C, 0x1F),
        u if u < 11.0 => Color32::from_rgb(0xD8, 0x1E, 0x2C),
        _ => Color32::from_rgb(0x8E, 0x5B, 0xD9),
    }
}

/// Small hourly UV bar strip (dashboard card). `now` marks the current hour.
pub fn uv_bars(p: &egui::Painter, rect: Rect, values: &[f64], now: Option<usize>, c: &Palette) {
    p.rect_filled(rect, 8.0_f32, c.surface_raised);
    if values.is_empty() {
        return;
    }
    let inner = rect.shrink2(egui::vec2(8.0, 8.0));
    let top = values.iter().cloned().filter(|v| !v.is_nan()).fold(8.0_f64, f64::max);
    let slot = inner.width() / values.len() as f32;
    let bw = (slot * 0.72).max(1.0);
    for (i, v) in values.iter().enumerate() {
        let x = inner.left() + slot * i as f32 + (slot - bw) / 2.0;
        if Some(i) == now {
            p.line_segment([egui::pos2(x + bw / 2.0, inner.top()), egui::pos2(x + bw / 2.0, inner.bottom())], Stroke::new(1.0_f32, c.text2));
        }
        if v.is_nan() || *v <= 0.0 {
            p.line_segment([egui::pos2(x, inner.bottom()), egui::pos2(x + bw, inner.bottom())], Stroke::new(1.0_f32, c.divider));
            continue;
        }
        let h = (*v / top) as f32 * inner.height();
        p.rect_filled(Rect::from_min_max(egui::pos2(x, inner.bottom() - h.max(2.0)), egui::pos2(x + bw, inner.bottom())), 1.5_f32, uv_color(*v));
    }
}

pub fn sparkline(p: &egui::Painter, rect: Rect, values: &[f64], low: f64, high: f64, c: &Palette) {
    let v: Vec<f64> = values.iter().copied().filter(|x| !x.is_nan()).collect();
    if v.len() < 2 {
        return;
    }
    let inner = Rect::from_min_max(rect.min + vec2(4.0, 16.0), rect.max - vec2(4.0, 8.0));
    let (mut lo, mut hi) = v.iter().fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    for t in [low, high] {
        if (t - lo).abs() < 6.0 || (t - hi).abs() < 6.0 {
            lo = lo.min(t);
            hi = hi.max(t);
        }
    }
    let span = (hi - lo).max(2.0);
    let (lo, hi) = (lo - span * 0.08, hi + span * 0.08);
    let y = |x: f64| inner.bottom() - ((x - lo) / (hi - lo)) as f32 * inner.height();
    for (t, col) in [(low, c.alert), (high, c.warm)] {
        if t >= lo && t <= hi {
            let yy = y(t);
            p.extend(Shape::dashed_line(&[pos2(inner.left(), yy), pos2(inner.right(), yy)], Stroke::new(1.0_f32, col.gamma_multiply(0.8)), 4.0, 4.0));
        }
    }
    let pts: Vec<Pos2> = v.iter().enumerate().map(|(i, x)| pos2(inner.left() + inner.width() * i as f32 / (v.len() - 1) as f32, y(*x))).collect();
    p.add(Shape::line(pts.clone(), Stroke::new(2.2_f32, c.accent)));
    let (imin, imax) = v.iter().enumerate().fold((0, 0), |(a, b), (i, x)| (if *x < v[a] { i } else { a }, if *x > v[b] { i } else { b }));
    p.circle_filled(pts[imin], 3.5, c.alert);
    p.circle_filled(pts[imax], 3.5, c.warm);
}

/// Daily temperature range bar (Android RangeBarView): rounded track = the
/// week's coldest-to-warmest span; the day's low-to-high segment is cut from a
/// cold-to-warm gradient (accent → warm → alert) that spans the whole track.
pub fn range_bar(p: &egui::Painter, rect: Rect, lo: f64, hi: f64, week_lo: f64, week_hi: f64, c: &Palette) {
    let h = 6.0_f32;
    let y = rect.center().y;
    let track = Rect::from_min_max(pos2(rect.left(), y - h / 2.0), pos2(rect.right(), y + h / 2.0));
    p.rect_filled(track, h / 2.0, c.divider);
    if lo.is_nan() || hi.is_nan() || week_hi <= week_lo {
        return;
    }
    let w = track.width();
    let x = |t: f64| (track.left() + ((t - week_lo) / (week_hi - week_lo)) as f32 * w).clamp(track.left(), track.right());
    let (x0, x1) = (x(lo), x(hi).max(x(lo) + 1.0));
    let colour = |xx: f32| {
        let t = ((xx - track.left()) / w).clamp(0.0, 1.0);
        let (a, b, f) = if t < 0.5 { (c.accent, c.warm, t * 2.0) } else { (c.warm, c.alert, (t - 0.5) * 2.0) };
        Color32::from_rgb(
            (a.r() as f32 + (b.r() as f32 - a.r() as f32) * f) as u8,
            (a.g() as f32 + (b.g() as f32 - a.g() as f32) * f) as u8,
            (a.b() as f32 + (b.b() as f32 - a.b() as f32) * f) as u8,
        )
    };
    let mut stops = vec![x0];
    let mid = track.left() + w / 2.0;
    if mid > x0 && mid < x1 {
        stops.push(mid);
    }
    stops.push(x1);
    let mut mesh = egui::Mesh::default();
    for (i, sx) in stops.iter().enumerate() {
        let col = colour(*sx);
        mesh.colored_vertex(pos2(*sx, track.top()), col);
        mesh.colored_vertex(pos2(*sx, track.bottom()), col);
        if i > 0 {
            let b = (i as u32) * 2;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b + 1, b);
        }
    }
    p.add(Shape::mesh(mesh));
    p.circle_filled(pos2(x0, y), h / 2.0, colour(x0));
    p.circle_filled(pos2(x1, y), h / 2.0, colour(x1));
}

/// Banner icon: small gauge with an up or down arrow.
pub fn banner_icon(p: &egui::Painter, rect: Rect, falling: bool) {
    let ctr = rect.center();
    let r = rect.width().min(rect.height()) * 0.36;
    p.add(Shape::line(arc(ctr + vec2(0.0, r * 0.3), r, PI, 2.0 * PI), Stroke::new(3.0_f32, Color32::WHITE)));
    let (a, b) = if falling { (ctr + vec2(0.0, -r * 0.4), ctr + vec2(0.0, r * 0.7)) } else { (ctr + vec2(0.0, r * 0.7), ctr + vec2(0.0, -r * 0.4)) };
    p.line_segment([a, b], Stroke::new(3.0_f32, Color32::WHITE));
    let tip = b;
    let dir = if falling { -1.0 } else { 1.0 };
    p.add(Shape::convex_polygon(vec![tip, tip + vec2(-6.0, dir * 7.0), tip + vec2(6.0, dir * 7.0)], Color32::WHITE, Stroke::NONE));
}

/// Vertical red gradient used behind the warning banner.
pub fn gradient(p: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    p.add(Shape::mesh(mesh));
}
