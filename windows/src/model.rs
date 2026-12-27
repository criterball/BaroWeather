//! Weather data model, Open-Meteo / MET Norway parsing, and the pressure
//! evaluation. Mirrors the Android `WeatherData`, `WeatherRepository` parsing,
//! `PressureEvaluation` and `PressureStory`, using the shared Rust core.
#![allow(dead_code)] // some parsed fields mirror Android but are not shown on the desktop yet

use baroweather_core::pressure::{assess, AlertLevel, Assessment, PressureConfig};
use baroweather_core::units::{format_pressure, PressureUnit};
use chrono::{DateTime, Local, NaiveDateTime, TimeZone, Utc};
use serde_json::Value;

#[derive(Clone, Debug, Default)]
pub struct Current {
    pub time: String,
    pub temperature: f64,
    pub apparent_temperature: f64,
    pub humidity: f64,
    pub precipitation: f64,
    pub pressure_msl: f64,
    pub surface_pressure: f64,
    pub wind_speed: f64,
    pub wind_direction: f64,
    pub wind_gusts: f64,
    pub cloud_cover: f64,
    pub weather_code: i32,
    pub is_day: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Hour {
    pub time: String,
    pub temperature: f64,
    pub apparent_temperature: f64,
    pub humidity: f64,
    pub precipitation_probability: f64,
    pub precipitation: f64,
    pub pressure_msl: f64,
    pub surface_pressure: f64,
    pub wind_speed: f64,
    pub wind_direction: f64,
    pub wind_gusts: f64,
    pub uv_index: f64,
    pub visibility: f64,
    pub cloud_cover: f64,
    pub weather_code: i32,
}

#[derive(Clone, Debug, Default)]
pub struct Day {
    pub time: String,
    pub weather_code: i32,
    pub temperature_max: f64,
    pub temperature_min: f64,
    pub apparent_max: f64,
    pub apparent_min: f64,
    pub precipitation_probability: f64,
    pub precipitation_sum: f64,
    pub uv_index_max: f64,
    pub wind_speed_max: f64,
    pub wind_gusts_max: f64,
    pub wind_direction_dominant: f64,
    pub daylight_duration: f64,
    pub sunrise: String,
    pub sunset: String,
}

#[derive(Clone, Debug, Default)]
pub struct WeatherData {
    pub latitude: f64,
    pub longitude: f64,
    pub elevation: f64,
    pub timezone: String,
    /// Seconds east of UTC at the place (Open-Meteo `utc_offset_seconds`; the
    /// computer's own offset for MET Norway, which reports UTC only).
    pub utc_offset: Option<i32>,
    /// "open-meteo" or "met-no".
    pub provider: String,
    /// Served from cache (offline or MET Norway policy cache).
    pub stale: bool,
    pub fetched_at: i64,
    pub current: Current,
    pub hours: Vec<Hour>,
    pub days: Vec<Day>,
}

fn num(v: Option<&Value>) -> f64 {
    v.and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn int(v: Option<&Value>) -> i32 {
    v.and_then(Value::as_i64).map(|x| x as i32).unwrap_or(-1)
}

fn text(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).unwrap_or("").to_owned()
}

/// Parse an Open-Meteo forecast response.
pub fn parse_open_meteo(raw: &str) -> Result<WeatherData, String> {
    let root: Value = serde_json::from_str(raw).map_err(|e| format!("Weather data is not valid: {e}"))?;
    if root.get("error").and_then(Value::as_bool) == Some(true) {
        return Err(format!("Weather service error: {}", text(root.get("reason"))));
    }
    let c = root.get("current").ok_or("No current conditions returned")?;
    let mut d = WeatherData {
        latitude: num(root.get("latitude")),
        longitude: num(root.get("longitude")),
        elevation: num(root.get("elevation")),
        timezone: text(root.get("timezone")),
        utc_offset: root.get("utc_offset_seconds").and_then(Value::as_i64).map(|v| v as i32),
        provider: "open-meteo".into(),
        current: Current {
            time: text(c.get("time")),
            temperature: num(c.get("temperature_2m")),
            apparent_temperature: num(c.get("apparent_temperature")),
            humidity: num(c.get("relative_humidity_2m")),
            precipitation: num(c.get("precipitation")),
            pressure_msl: num(c.get("pressure_msl")),
            surface_pressure: num(c.get("surface_pressure")),
            wind_speed: num(c.get("wind_speed_10m")),
            wind_direction: num(c.get("wind_direction_10m")),
            wind_gusts: num(c.get("wind_gusts_10m")),
            cloud_cover: num(c.get("cloud_cover")),
            weather_code: int(c.get("weather_code")),
            is_day: c.get("is_day").and_then(Value::as_i64).unwrap_or(1) == 1,
        },
        ..Default::default()
    };
    if let Some(h) = root.get("hourly") {
        let times = h.get("time").and_then(Value::as_array).cloned().unwrap_or_default();
        let col = |k: &str, i: usize| num(h.get(k).and_then(|a| a.get(i)));
        for (i, t) in times.iter().enumerate() {
            d.hours.push(Hour {
                time: t.as_str().unwrap_or("").to_owned(),
                temperature: col("temperature_2m", i),
                apparent_temperature: col("apparent_temperature", i),
                humidity: col("relative_humidity_2m", i),
                precipitation_probability: col("precipitation_probability", i),
                precipitation: col("precipitation", i),
                pressure_msl: col("pressure_msl", i),
                surface_pressure: col("surface_pressure", i),
                wind_speed: col("wind_speed_10m", i),
                wind_direction: col("wind_direction_10m", i),
                wind_gusts: col("wind_gusts_10m", i),
                uv_index: col("uv_index", i),
                visibility: col("visibility", i),
                cloud_cover: col("cloud_cover", i),
                weather_code: int(h.get("weather_code").and_then(|a| a.get(i))),
            });
        }
    }
    if let Some(dd) = root.get("daily") {
        let times = dd.get("time").and_then(Value::as_array).cloned().unwrap_or_default();
        let col = |k: &str, i: usize| num(dd.get(k).and_then(|a| a.get(i)));
        let s = |k: &str, i: usize| text(dd.get(k).and_then(|a| a.get(i)));
        for (i, t) in times.iter().enumerate() {
            d.days.push(Day {
                time: t.as_str().unwrap_or("").to_owned(),
                weather_code: int(dd.get("weather_code").and_then(|a| a.get(i))),
                temperature_max: col("temperature_2m_max", i),
                temperature_min: col("temperature_2m_min", i),
                apparent_max: col("apparent_temperature_max", i),
                apparent_min: col("apparent_temperature_min", i),
                precipitation_probability: col("precipitation_probability_max", i),
                precipitation_sum: col("precipitation_sum", i),
                uv_index_max: col("uv_index_max", i),
                wind_speed_max: col("wind_speed_10m_max", i),
                wind_gusts_max: col("wind_gusts_10m_max", i),
                wind_direction_dominant: col("wind_direction_10m_dominant", i),
                daylight_duration: col("daylight_duration", i),
                sunrise: s("sunrise", i),
                sunset: s("sunset", i),
            });
        }
    }
    if d.current.pressure_msl.is_nan() && d.hours.iter().all(|h| h.pressure_msl.is_nan()) {
        return Err("The weather service returned no sea-level pressure".into());
    }
    Ok(d)
}

/// MET Norway symbol codes → WMO codes (same mapping as Android `symbolToCode`).
pub fn symbol_to_code(code: &str) -> i32 {
    let v = code.to_lowercase();
    if v.is_empty() {
        return -1;
    }
    if v.contains("thunder") && v.contains("hail") {
        return 99;
    }
    if v.contains("thunder") {
        return 95;
    }
    if v.contains("hail") || v.contains("sleet") {
        return 66;
    }
    if v.contains("snow") {
        return if v.contains("heavy") { 75 } else { 71 };
    }
    if v.contains("rain") {
        if v.contains("heavy") || v.contains("violent") {
            return 65;
        }
        return if v.contains("shower") { 80 } else { 61 };
    }
    if v.contains("drizzle") {
        return 51;
    }
    if v.contains("fog") {
        return 45;
    }
    if v.contains("clearsky") {
        return 0;
    }
    if v.contains("fair") {
        return 1;
    }
    if v.contains("partlycloudy") {
        return 2;
    }
    if v.contains("cloudy") {
        return 3;
    }
    -1
}

fn local_iso(ts: i64) -> String {
    Local.timestamp_opt(ts, 0).single().map(|t| t.format("%Y-%m-%dT%H:%M").to_string()).unwrap_or_default()
}

fn lerp(a: f64, b: f64, f: f64) -> f64 {
    if a.is_nan() {
        return b;
    }
    if b.is_nan() {
        return a;
    }
    a + (b - a) * f
}

/// Parse MET Norway Locationforecast 2.0 `compact`, interpolated onto an hourly
/// grid in local time (as on Android), with synthesised daily rows.
pub fn parse_met_no(raw: &str) -> Result<WeatherData, String> {
    let root: Value = serde_json::from_str(raw).map_err(|e| format!("MET Norway data is not valid: {e}"))?;
    let series = root.pointer("/properties/timeseries").and_then(Value::as_array).ok_or("No MET Norway forecast times returned")?;
    let periods = ["next_1_hours", "next_6_hours", "next_12_hours"];
    let choose = |e: &Value| -> &'static str {
        for p in periods {
            if let Some(d) = e.pointer(&format!("/data/{p}/details")) {
                if d.get("probability_of_precipitation").is_some() || d.get("precipitation_amount").is_some() {
                    return p;
                }
            }
        }
        for p in periods {
            if e.pointer(&format!("/data/{p}/summary/symbol_code")).is_some() {
                return p;
            }
        }
        ""
    };
    let mut samples: Vec<(i64, Hour, bool)> = Vec::new();
    for e in series {
        let Some(t) = e.get("time").and_then(Value::as_str).and_then(|s| DateTime::parse_from_rfc3339(s).ok()) else { continue };
        let ts = t.timestamp();
        let inst = e.pointer("/data/instant/details");
        let g = |k: &str| num(inst.and_then(|d| d.get(k)));
        let p = choose(e);
        let pd = e.pointer(&format!("/data/{p}/details"));
        let pg = |k: &str| num(pd.and_then(|d| d.get(k)));
        let symbol = e.pointer(&format!("/data/{p}/summary/symbol_code")).and_then(Value::as_str).unwrap_or("");
        let mut precip = pg("precipitation_amount");
        if p == "next_6_hours" && !precip.is_nan() {
            precip /= 6.0;
        } else if p == "next_12_hours" && !precip.is_nan() {
            precip /= 12.0;
        }
        let mut uv = g("ultraviolet_index_clear_sky");
        if uv.is_nan() {
            uv = pg("ultraviolet_index_clear_sky");
        }
        let h = Hour {
            time: local_iso(ts),
            temperature: g("air_temperature"),
            humidity: g("relative_humidity"),
            pressure_msl: g("air_pressure_at_sea_level"),
            wind_speed: g("wind_speed") * 3.6,
            wind_gusts: g("wind_speed_of_gust") * 3.6,
            wind_direction: g("wind_from_direction"),
            cloud_cover: g("cloud_area_fraction"),
            uv_index: uv,
            precipitation_probability: pg("probability_of_precipitation"),
            precipitation: precip,
            weather_code: symbol_to_code(symbol),
            apparent_temperature: f64::NAN,
            surface_pressure: f64::NAN,
            visibility: f64::NAN,
        };
        samples.push((ts, h, !symbol.to_lowercase().ends_with("_night")));
    }
    if samples.is_empty() {
        return Err("No usable MET Norway forecast times".into());
    }
    let mut d = WeatherData {
        provider: "met-no".into(),
        timezone: iana_local(),
        utc_offset: Some(Local::now().offset().local_minus_utc()),
        elevation: num(root.pointer("/geometry/coordinates/2")),
        latitude: num(root.pointer("/geometry/coordinates/1")),
        longitude: num(root.pointer("/geometry/coordinates/0")),
        ..Default::default()
    };
    let (start, end) = (samples[0].0, samples[samples.len() - 1].0);
    let mut cursor = 0;
    let mut t = start;
    while t <= end {
        while cursor + 1 < samples.len() && samples[cursor + 1].0 <= t {
            cursor += 1;
        }
        let (bt, b, _) = &samples[cursor];
        let (at, a, _) = samples.get(cursor + 1).unwrap_or(&samples[cursor]);
        let f = if at == bt { 0.0 } else { (t - bt) as f64 / (at - bt) as f64 };
        d.hours.push(Hour {
            time: local_iso(t),
            temperature: lerp(b.temperature, a.temperature, f),
            humidity: lerp(b.humidity, a.humidity, f),
            pressure_msl: lerp(b.pressure_msl, a.pressure_msl, f),
            wind_speed: lerp(b.wind_speed, a.wind_speed, f),
            wind_direction: lerp(b.wind_direction, a.wind_direction, f),
            wind_gusts: lerp(b.wind_gusts, a.wind_gusts, f),
            cloud_cover: lerp(b.cloud_cover, a.cloud_cover, f),
            uv_index: lerp(b.uv_index, a.uv_index, f),
            precipitation_probability: lerp(b.precipitation_probability, a.precipitation_probability, f),
            precipitation: lerp(b.precipitation, a.precipitation, f),
            weather_code: if b.weather_code >= 0 { b.weather_code } else { a.weather_code },
            apparent_temperature: f64::NAN,
            surface_pressure: f64::NAN,
            visibility: f64::NAN,
        });
        t += 3600;
    }
    let first = d.hours.iter().find(|h| !h.pressure_msl.is_nan()).cloned().ok_or("MET Norway returned no sea-level pressure")?;
    d.current = Current {
        time: first.time.clone(),
        temperature: first.temperature,
        apparent_temperature: f64::NAN,
        humidity: first.humidity,
        precipitation: first.precipitation,
        pressure_msl: first.pressure_msl,
        surface_pressure: f64::NAN,
        wind_speed: first.wind_speed,
        wind_direction: first.wind_direction,
        wind_gusts: first.wind_gusts,
        cloud_cover: first.cloud_cover,
        weather_code: first.weather_code,
        is_day: samples[0].2,
    };
    synthesize_days(&mut d);
    Ok(d)
}

fn iana_local() -> String {
    std::env::var("TZ").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "local".into())
}

fn synthesize_days(d: &mut WeatherData) {
    let mut days: Vec<Day> = Vec::new();
    for h in &d.hours {
        if h.time.len() < 13 {
            continue;
        }
        let date = &h.time[..10];
        match days.last_mut() {
            Some(day) if day.time == date => {
                day.temperature_max = day.temperature_max.max(h.temperature);
                day.temperature_min = day.temperature_min.min(h.temperature);
                if !h.precipitation_probability.is_nan() {
                    day.precipitation_probability = day.precipitation_probability.max(h.precipitation_probability);
                }
                if !h.precipitation.is_nan() {
                    day.precipitation_sum += h.precipitation;
                }
                if h.wind_speed > day.wind_speed_max || day.wind_speed_max.is_nan() {
                    day.wind_speed_max = h.wind_speed;
                    day.wind_direction_dominant = h.wind_direction;
                }
                day.wind_gusts_max = day.wind_gusts_max.max(h.wind_gusts);
                if &h.time[11..13] == "12" && h.weather_code >= 0 {
                    day.weather_code = h.weather_code;
                }
            }
            _ => {
                if days.len() >= 7 {
                    break;
                }
                days.push(Day {
                    time: date.to_owned(),
                    weather_code: h.weather_code,
                    temperature_max: h.temperature,
                    temperature_min: h.temperature,
                    precipitation_probability: if h.precipitation_probability.is_nan() { 0.0 } else { h.precipitation_probability },
                    precipitation_sum: if h.precipitation.is_nan() { 0.0 } else { h.precipitation },
                    wind_speed_max: h.wind_speed,
                    wind_gusts_max: h.wind_gusts,
                    wind_direction_dominant: h.wind_direction,
                    uv_index_max: f64::NAN,
                    apparent_max: f64::NAN,
                    apparent_min: f64::NAN,
                    daylight_duration: f64::NAN,
                    sunrise: String::new(),
                    sunset: String::new(),
                });
            }
        }
    }
    d.days = days;
}

/// Long-range series (92 past + 16 forecast days of hourly sea-level pressure and UV).
#[derive(Clone, Debug, Default)]
pub struct Series {
    pub times: Vec<NaiveDateTime>,
    pub hpa: Vec<f64>,
    /// UV index for the same hours (NaN where the provider has none).
    pub uv: Vec<f64>,
    /// Index of the hour that is "now" (last past sample).
    pub now_index: usize,
}

pub fn parse_series(raw: &str) -> Result<Series, String> {
    let root: Value = serde_json::from_str(raw).map_err(|e| format!("History data is not valid: {e}"))?;
    let h = root.get("hourly").ok_or("No pressure history returned")?;
    let times = h.get("time").and_then(Value::as_array).ok_or("No pressure history returned")?;
    let vals = h.get("pressure_msl").and_then(Value::as_array).ok_or("No pressure history returned")?;
    let uvs = h.get("uv_index").and_then(Value::as_array);
    let now_txt = root.pointer("/current/time").and_then(Value::as_str).unwrap_or("");
    let mut s = Series::default();
    for (i, (t, v)) in times.iter().zip(vals).enumerate() {
        let (Some(t), Some(v)) = (t.as_str().and_then(|x| NaiveDateTime::parse_from_str(x, "%Y-%m-%dT%H:%M").ok()), v.as_f64()) else { continue };
        if now_txt.len() >= 13 && t.format("%Y-%m-%dT%H").to_string() == now_txt[..13] {
            s.now_index = s.times.len();
        }
        s.times.push(t);
        s.hpa.push(v);
        s.uv.push(uvs.and_then(|u| u.get(i)).and_then(Value::as_f64).unwrap_or(f64::NAN));
    }
    if s.times.is_empty() {
        return Err("No pressure history returned".into());
    }
    Ok(s)
}

/// Inputs to the shared core assessment, taken from the hourly series.
#[derive(Clone, Debug)]
pub struct Evaluation {
    pub current: f64,
    pub h3: f64,
    pub h12: f64,
    pub forecast_min: f64,
    pub forecast_max: f64,
    pub min24: f64,
    pub max24: f64,
    pub now_index: usize,
    pub assessment: Assessment,
}

/// Index of the hour matching the current time (Android `findHourIndex`).
pub fn now_index(d: &WeatherData) -> usize {
    if d.current.time.len() < 13 {
        return 0;
    }
    let prefix = &d.current.time[..13];
    d.hours.iter().position(|h| h.time.starts_with(prefix)).unwrap_or(0)
}

/// Index of today's entry in `days`: the date of the current reading (Android `findDay`).
/// Open-Meteo is asked for `past_days=1`, so `days[0]` is yesterday, not today.
/// Today is worked out from the clock at the place (as Android 0.4.9), so an old saved
/// forecast rolls over at midnight; the date of the reading is the fallback.
pub fn today_index(d: &WeatherData) -> usize {
    let offset = d.utc_offset.unwrap_or_else(|| chrono::Local::now().offset().local_minus_utc());
    let clock = (chrono::Utc::now() + chrono::Duration::seconds(offset as i64)).format("%Y-%m-%d").to_string();
    if let Some(i) = d.days.iter().position(|day| day.time.get(..10) == Some(clock.as_str())) {
        return i;
    }
    let Some(date) = d.current.time.get(..10) else { return 0 };
    d.days.iter().position(|day| day.time.get(..10) == Some(date)).unwrap_or(0)
}

/// Today's forecast day (high/low, sunrise/sunset, rain today).
pub fn today(d: &WeatherData) -> Option<&Day> {
    d.days.get(today_index(d))
}

/// Same as Android `PressureEvaluation.evaluate`, then the shared Rust `assess`.
pub fn evaluate(d: &WeatherData, config: PressureConfig, previous: Option<AlertLevel>) -> Evaluation {
    let ni = now_index(d);
    let current = if d.current.pressure_msl.is_nan() { 1013.0 } else { d.current.pressure_msl };
    let at = |i: isize| -> f64 {
        if i < 0 {
            return current;
        }
        d.hours.get(i as usize).map(|h| h.pressure_msl).filter(|v| !v.is_nan()).unwrap_or(current)
    };
    let h3 = at(ni as isize - 3);
    let h12 = at(ni as isize - 12);
    let (mut fmin, mut fmax) = (current, current);
    let end = (ni + 12).min(d.hours.len().saturating_sub(1));
    for i in (ni + 1)..=end {
        let v = at(i as isize);
        fmin = fmin.min(v);
        fmax = fmax.max(v);
    }
    let (mut min24, mut max24) = (current, current);
    for i in ni.saturating_sub(24)..=ni {
        let v = at(i as isize);
        min24 = min24.min(v);
        max24 = max24.max(v);
    }
    let assessment = assess(current, h3, h12, fmin, fmax, config, previous);
    Evaluation { current, h3, h12, forecast_min: fmin, forecast_max: fmax, min24, max24, now_index: ni, assessment }
}

pub fn fmt_p(hpa: f64, unit: i32) -> String {
    format_pressure(hpa, PressureUnit::from_id(unit))
}

/// Plain-language story (same wording as Android `PressureStory.describe`).
pub fn story(e: &Evaluation, c: PressureConfig, unit: i32) -> String {
    let d3 = e.current - e.h3;
    let d12 = e.current - e.h12;
    let headline = match e.assessment.level {
        AlertLevel::LowNow => format!("Low pressure is here now at {}, below {}.", fmt_p(e.current, unit), fmt_p(c.low_hpa, unit)),
        AlertLevel::HighNow => format!("Very high pressure is here now at {}, above {}.", fmt_p(e.current, unit), fmt_p(c.high_hpa, unit)),
        AlertLevel::IncomingLow => format!("Pressure is falling toward low levels. It has changed {d3:+.1} hPa in 3 h."),
        AlertLevel::IncomingHigh => format!("Pressure is rising toward high levels. It has changed {d3:+.1} hPa in 3 h."),
        AlertLevel::Stable if d3 <= -c.drop3_hpa || d12 <= -c.change12_hpa => "Pressure is falling quickly.".into(),
        AlertLevel::Stable if d3 >= c.drop3_hpa || d12 >= c.change12_hpa => "Pressure is rising quickly.".into(),
        AlertLevel::Stable if d3 < -0.5 || d12 < -1.0 => "Pressure is falling slowly.".into(),
        AlertLevel::Stable if d3 > 0.5 || d12 > 1.0 => "Pressure is rising slowly.".into(),
        AlertLevel::Stable => "Pressure is steady.".into(),
    };
    format!(
        "{headline} 24 h range {}–{}. Next 12 h forecast {}–{}.",
        fmt_p(e.min24, unit),
        fmt_p(e.max24, unit),
        fmt_p(e.forecast_min, unit),
        fmt_p(e.forecast_max, unit)
    )
}

pub fn now_unix() -> i64 {
    Utc::now().timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OM: &str = r#"{"latitude":51.5,"longitude":-0.12,"elevation":23,"timezone":"Europe/London",
      "current":{"time":"2026-12-02T12:00","temperature_2m":8.5,"apparent_temperature":6.1,"relative_humidity_2m":81,
        "precipitation":0.2,"pressure_msl":1004.0,"surface_pressure":1001.2,"wind_speed_10m":14,"wind_direction_10m":230,
        "wind_gusts_10m":30,"cloud_cover":90,"weather_code":61,"is_day":1},
      "hourly":{"time":["2026-12-02T00:00","2026-12-02T01:00","2026-12-02T02:00","2026-12-02T03:00","2026-12-02T04:00","2026-12-02T05:00","2026-12-02T06:00","2026-12-02T07:00","2026-12-02T08:00","2026-12-02T09:00","2026-12-02T10:00","2026-12-02T11:00","2026-12-02T12:00","2026-12-02T13:00","2026-12-02T14:00"],
        "pressure_msl":[1008,1008,1007.8,1007.5,1007.2,1007,1006.8,1006.5,1006.2,1006,1005.4,1004.6,1004,1003.5,1003.1],
        "temperature_2m":[7,7,7,7,7,7,7,7,7,8,8,8,8.5,9,9],"weather_code":[3,3,3,3,3,3,3,3,61,61,61,61,61,63,63],
        "precipitation_probability":[10,10,10,10,10,10,10,20,40,60,70,80,85,90,90]},
      "daily":{"time":["2026-12-02"],"weather_code":[63],"temperature_2m_max":[10],"temperature_2m_min":[6],"sunrise":["2026-12-02T07:45"],"sunset":["2026-12-02T15:53"]}}"#;

    #[test]
    fn open_meteo_parse_and_evaluate_with_shared_core() {
        let d = parse_open_meteo(OM).unwrap();
        assert_eq!(d.hours.len(), 15);
        assert_eq!(d.days[0].sunset, "2026-12-02T15:53");
        assert!(d.hours[0].wind_speed.is_nan(), "missing columns are NaN, not 0");
        let e = evaluate(&d, PressureConfig::default(), None);
        assert_eq!(e.now_index, 12);
        assert_eq!((e.h3, e.h12), (1006.0, 1008.0));
        assert_eq!((e.forecast_min, e.forecast_max), (1003.1, 1004.0));
        assert_eq!(e.assessment.level, AlertLevel::LowNow);
        assert!(e.assessment.title.contains("LOW PRESSURE"));
        let s = story(&e, PressureConfig::default(), 0);
        assert!(s.starts_with("Low pressure is here now at 1004"), "{s}");
        assert!(s.contains("Next 12 h forecast"));
    }

    #[test]
    fn today_skips_the_past_day() {
        // past_days=1: the first daily entry is yesterday.
        let raw = OM.replace(
            r#""daily":{"time":["2026-12-02"],"weather_code":[63],"temperature_2m_max":[10],"temperature_2m_min":[6],"sunrise":["2026-12-02T07:45"],"sunset":["2026-12-02T15:53"]}"#,
            r#""daily":{"time":["2026-12-01","2026-12-02","2026-12-03"],"weather_code":[3,63,61],"temperature_2m_max":[4,10,12],"temperature_2m_min":[1,6,7],"sunrise":["2026-12-01T07:44","2026-12-02T07:45","2026-12-03T07:46"],"sunset":["2026-12-01T15:54","2026-12-02T15:53","2026-12-03T15:53"]}"#,
        );
        let d = parse_open_meteo(&raw).unwrap();
        assert_eq!(d.days.len(), 3);
        assert_eq!(today_index(&d), 1);
        let t = today(&d).unwrap();
        assert_eq!((t.time.as_str(), t.temperature_max, t.sunset.as_str()), ("2026-12-02", 10.0, "2026-12-02T15:53"));
        assert_eq!(crate::fmt::day_name(&d.days[1].time, true), "Today");
        assert_eq!(crate::fmt::day_name(&d.days[2].time, false), "Thu");
    }

    #[test]
    fn met_no_parse_interpolates_to_hourly() {
        let raw = r#"{"geometry":{"coordinates":[10.75,59.91,12]},"properties":{"timeseries":[
          {"time":"2026-12-02T00:00:00Z","data":{"instant":{"details":{"air_pressure_at_sea_level":1010.0,"air_temperature":2.0,"wind_speed":5.0}},
             "next_6_hours":{"summary":{"symbol_code":"rain"},"details":{"precipitation_amount":6.0,"probability_of_precipitation":50}}}},
          {"time":"2026-12-02T06:00:00Z","data":{"instant":{"details":{"air_pressure_at_sea_level":1004.0,"air_temperature":4.0,"wind_speed":10.0}},
             "next_6_hours":{"summary":{"symbol_code":"clearsky_night"},"details":{"precipitation_amount":0.0}}}}]}}"#;
        let d = parse_met_no(raw).unwrap();
        assert_eq!(d.provider, "met-no");
        assert_eq!(d.hours.len(), 7, "6-hourly samples become hourly");
        assert!((d.hours[3].pressure_msl - 1007.0).abs() < 1e-9);
        assert!((d.hours[0].precipitation - 1.0).abs() < 1e-9, "6 h amount spread per hour");
        assert!((d.hours[0].wind_speed - 18.0).abs() < 1e-9, "m/s → km/h");
        assert_eq!(d.hours[0].weather_code, 61);
        assert!(d.current.surface_pressure.is_nan());
        assert!(!d.days.is_empty());
        assert_eq!(symbol_to_code("heavyrainshowers_day"), 65);
        assert_eq!(symbol_to_code("lightssleetshowersandthunder_day"), 95);
        assert_eq!(symbol_to_code("fair_night"), 1);
    }

    #[test]
    fn series_finds_now() {
        let raw = r#"{"current":{"time":"2026-12-02T12:00"},"hourly":{"time":["2026-12-02T11:00","2026-12-02T12:00","2026-12-02T13:00"],"pressure_msl":[1010,1011,null]}}"#;
        let s = parse_series(raw).unwrap();
        assert_eq!(s.hpa.len(), 2);
        assert_eq!(s.now_index, 1);
        assert!(s.uv.iter().all(|v| v.is_nan()), "no uv_index column -> NaN");

        let raw = r#"{"current":{"time":"2026-12-02T12:00"},"hourly":{"time":["2026-12-02T11:00","2026-12-02T12:00"],"pressure_msl":[1010,1011],"uv_index":[2.5,null]}}"#;
        let s = parse_series(raw).unwrap();
        assert_eq!(s.uv[0], 2.5);
        assert!(s.uv[1].is_nan());
    }
}
