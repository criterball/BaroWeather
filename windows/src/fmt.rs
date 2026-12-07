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

/// Full date and time at a place, e.g. "Monday 7 December 2026 · 13:42".
/// `offset` is seconds east of UTC; None uses the computer's time zone.
pub fn place_time(utc: chrono::DateTime<chrono::Utc>, offset: Option<i32>) -> String {
    const F: &str = "%A %-d %B %Y · %H:%M";
    match offset.and_then(chrono::FixedOffset::east_opt) {
        Some(o) => utc.with_timezone(&o).format(F).to_string(),
        None => utc.with_timezone(&chrono::Local).format(F).to_string(),
    }
}

/// "UTC+10:30" style label for an offset in seconds.
pub fn utc_label(offset: i32) -> String {
    let sign = if offset < 0 { '-' } else { '+' };
    let m = offset.abs() / 60;
    if m % 60 == 0 { format!("UTC{sign}{}", m / 60) } else { format!("UTC{sign}{}:{:02}", m / 60, m % 60) }
}

#[cfg(test)]
mod clock_tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn place_time_uses_the_place_offset() {
        let t = chrono::Utc.with_ymd_and_hms(2026, 12, 7, 23, 30, 0).unwrap();
        assert_eq!(place_time(t, Some(0)), "Monday 7 December 2026 · 23:30");
        assert_eq!(place_time(t, Some(3600)), "Tuesday 8 December 2026 · 00:30");
        assert_eq!(place_time(t, Some(-5 * 3600)), "Monday 7 December 2026 · 18:30");
        assert_eq!(utc_label(0), "UTC+0");
        assert_eq!(utc_label(-5 * 3600), "UTC-5");
        assert_eq!(utc_label(5 * 3600 + 1800), "UTC+5:30");
    }
}

pub fn short_dt(t: &NaiveDateTime) -> String {
    t.format("%a %d %b %H:%M").to_string()
}
