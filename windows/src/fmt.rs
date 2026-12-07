//! Display formatting (units follow the Settings, conversions come from the core).

use crate::store::Settings;
use baroweather_core::units::{c_to_f, kmh_to_mph, kmh_to_ms};
use chrono::{Datelike, NaiveDate, NaiveDateTime};

pub fn na(v: f64) -> bool {
    v.is_nan()
}

pub fn temp(s: &Settings, c: f64) -> String {
    if na(c) {
        return "—".into();
    }
    if s.temp_unit == 1 { format!("{:.0}°", c_to_f(c)) } else { format!("{c:.0}°") }
}

pub fn wind(s: &Settings, kmh: f64) -> String {
    if na(kmh) {
        return "—".into();
    }
    match s.wind_unit {
        1 => format!("{:.0} mph", kmh_to_mph(kmh)),
        2 => format!("{:.1} m/s", kmh_to_ms(kmh)),
        _ => format!("{kmh:.0} km/h"),
    }
}

pub fn compass(deg: f64) -> &'static str {
    if na(deg) {
        return "";
    }
    const D: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    D[(((deg % 360.0) + 360.0 + 22.5) / 45.0) as usize % 8]
}

pub fn pct(v: f64) -> String {
    if na(v) { "—".into() } else { format!("{v:.0}%") }
}

pub fn mm(v: f64) -> String {
    if na(v) { "—".into() } else { format!("{v:.1} mm") }
}

pub fn pressure(s: &Settings, hpa: f64) -> String {
    if na(hpa) { "—".into() } else { crate::model::fmt_p(hpa, s.pressure_unit) }
}

/// Pressure number without unit, in the selected unit (for axes).
pub fn pressure_num(s: &Settings, hpa: f64) -> String {
    match s.pressure_unit {
        1 => format!("{:.2}", baroweather_core::units::hpa_to_inhg(hpa)),
        2 => format!("{:.0}", baroweather_core::units::hpa_to_mmhg(hpa)),
        _ => format!("{hpa:.0}"),
    }
}

pub fn signed(v: f64) -> String {
    format!("{v:+.1} hPa")
}

pub fn hhmm(iso: &str) -> String {
    iso.get(11..16).unwrap_or("").to_owned()
}

pub fn day_name(date: &str, is_today: bool) -> String {
    if is_today {
        return "Today".into();
    }
    NaiveDate::parse_from_str(date.get(..10).unwrap_or(""), "%Y-%m-%d")
        .map(|d| ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][d.weekday().num_days_from_monday() as usize].to_string())
        .unwrap_or_else(|_| date.to_owned())
}

pub fn duration(seconds: f64) -> String {
    if na(seconds) {
        return "—".into();
    }
    let m = (seconds / 60.0).round() as i64;
    format!("{} h {:02} min", m / 60, m % 60)
}

pub fn visibility(m: f64) -> String {
    if na(m) {
        "—".into()
    } else if m >= 10_000.0 {
        format!("{:.0} km", m / 1000.0)
    } else {
        format!("{:.1} km", m / 1000.0)
    }
}

pub fn uv_text(uv: f64) -> &'static str {
    match uv {
        u if u.is_nan() => "",
        u if u < 3.0 => "Low",
        u if u < 6.0 => "Moderate",
        u if u < 8.0 => "High",
        u if u < 11.0 => "Very high",
        _ => "Extreme",
    }
}

/// WHO sun-protection advice for a UV index value.
pub fn uv_advice(uv: f64) -> &'static str {
    match uv {
        u if u.is_nan() => "",
        u if u < 3.0 => "No protection needed.",
        u if u < 6.0 => "Seek shade around midday; shirt, sunscreen and hat.",
        u if u < 8.0 => "Protection essential: shade, shirt, SPF 30+, hat, sunglasses.",
        u if u < 11.0 => "Extra protection: avoid the midday sun.",
        _ => "Avoid being outside around midday.",
    }
}

pub fn dew_point(t: f64, rh: f64) -> f64 {
    if na(t) || na(rh) || rh <= 0.0 {
        return f64::NAN;
    }
    let (a, b) = (17.62, 243.12);
    let g = (rh / 100.0).ln() + a * t / (b + t);
    b * g / (a - g)
}

pub fn short_dt(t: &NaiveDateTime) -> String {
    t.format("%a %d %b %H:%M").to_string()
}
