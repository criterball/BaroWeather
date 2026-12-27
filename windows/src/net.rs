//! Network access: Open-Meteo (primary), MET Norway Locationforecast (keyless
//! fallback) and Open-Meteo geocoding. Same endpoints, fields, User-Agent
//! policy and cache rules as the Android `WeatherRepository`.

use crate::model::{self, Series, WeatherData};
use crate::store::{self, Cache, Place};
use std::time::Duration;

const FORECAST_URL: &str = "https://api.open-meteo.com/v1/forecast";
const GEO_URL: &str = "https://geocoding-api.open-meteo.com/v1/search";
const METNO_URL: &str = "https://api.met.no/weatherapi/locationforecast/2.0/compact";
pub(crate) const APP_UA: &str = concat!("BaroWeather/", env!("CARGO_PKG_VERSION"), " (Windows app)");
/// MET Norway requires an identifying User-Agent with a contact/site.
pub(crate) const METNO_UA: &str = concat!("BaroWeather/", env!("CARGO_PKG_VERSION"), " github.com/criterball/BaroWeather");
const NORDIC_MIN_CACHE: i64 = 30 * 60;
const GLOBAL_MIN_CACHE: i64 = 3 * 60 * 60;

const CURRENT_FIELDS: &str = "temperature_2m,relative_humidity_2m,apparent_temperature,is_day,precipitation,weather_code,cloud_cover,pressure_msl,surface_pressure,wind_speed_10m,wind_direction_10m,wind_gusts_10m";
const HOURLY_FIELDS: &str = "temperature_2m,relative_humidity_2m,apparent_temperature,precipitation_probability,precipitation,weather_code,cloud_cover,pressure_msl,surface_pressure,wind_speed_10m,wind_direction_10m,wind_gusts_10m,uv_index,visibility";
const DAILY_FIELDS: &str = "weather_code,temperature_2m_max,temperature_2m_min,apparent_temperature_max,apparent_temperature_min,precipitation_probability_max,precipitation_sum,sunrise,sunset,daylight_duration,uv_index_max,wind_speed_10m_max,wind_gusts_10m_max,wind_direction_10m_dominant";

struct Http {
    status: u16,
    body: String,
    expires: i64,
    last_modified: i64,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(12))).http_status_as_error(false).build().into()
}

fn http_date(v: Option<&ureq::http::HeaderValue>) -> i64 {
    v.and_then(|h| h.to_str().ok()).and_then(|s| chrono::DateTime::parse_from_rfc2822(s).ok()).map(|d| d.timestamp()).unwrap_or(0)
}

fn get(url: &str, ua: &str, if_modified_since: i64) -> Result<Http, String> {
    let mut req = agent().get(url).header("User-Agent", ua).header("Accept", "application/json");
    if if_modified_since > 0 {
        if let Some(t) = chrono::DateTime::from_timestamp(if_modified_since, 0) {
            req = req.header("If-Modified-Since", t.format("%a, %d %b %Y %H:%M:%S GMT").to_string());
        }
    }
    let mut r = req.call().map_err(|e| format!("Network error: {e}"))?;
    let status = r.status().as_u16();
    let expires = http_date(r.headers().get("Expires"));
    let last_modified = http_date(r.headers().get("Last-Modified"));
    let body = if status == 304 { String::new() } else { r.body_mut().with_config().limit(16 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())? };
    Ok(Http { status, body, expires, last_modified })
}

/// Plain GET for the dashboard extras (JSON or the BoM RSS feed); 2xx only.
pub(crate) fn get_text(url: &str, ua: &str) -> Result<String, String> {
    let mut r = agent().get(url).header("User-Agent", ua).call().map_err(|e| format!("Network error: {e}"))?;
    let status = r.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    r.body_mut().with_config().limit(4 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())
}

fn cache_key(lat: f64, lon: f64) -> String {
    format!("{lat:.2},{lon:.2}")
}

/// Foreground refresh: Open-Meteo, else MET Norway, else last cached forecast.
pub fn fetch_weather(p: &Place) -> Result<WeatherData, String> {
    let key = cache_key(p.latitude, p.longitude);
    let url = format!(
        "{FORECAST_URL}?latitude={:.4}&longitude={:.4}&current={CURRENT_FIELDS}&hourly={HOURLY_FIELDS}&daily={DAILY_FIELDS}&timezone=auto&forecast_days=7&past_days=1",
        p.latitude, p.longitude
    );
    let om_err = match get(&url, APP_UA, 0) {
        Ok(r) if (200..300).contains(&r.status) => match model::parse_open_meteo(&r.body) {
            Ok(mut d) => {
                d.fetched_at = model::now_unix();
                store::save_cache("forecast.json", &Cache { key, provider: "open-meteo".into(), raw: r.body, fetched_at: d.fetched_at, ..Default::default() });
                return Ok(d);
            }
            Err(e) => e,
        },
        Ok(r) => format!("Open-Meteo returned HTTP {}", r.status),
        Err(e) => e,
    };
    match fetch_met_no(p) {
        Ok(d) => Ok(d),
        Err(met_err) => offline(&key).ok_or(format!("{om_err}; MET Norway fallback: {met_err}")),
    }
}

fn offline(key: &str) -> Option<WeatherData> {
    let c = store::load_cache("forecast.json").filter(|c| c.key == key)?;
    let mut d = if c.provider == "met-no" { model::parse_met_no(&c.raw).ok()? } else { model::parse_open_meteo(&c.raw).ok()? };
    d.fetched_at = c.fetched_at;
    d.stale = true;
    Some(d)
}

fn nordic(lat: f64, lon: f64) -> bool {
    (53.0..=72.0).contains(&lat) && (-25.0..=35.0).contains(&lon)
}

/// MET Norway with provider-aware caching (Expires / Last-Modified, 30 min
/// Nordic / 3 h global minimum interval). Coordinates rounded to 4 decimals.
pub fn fetch_met_no(p: &Place) -> Result<WeatherData, String> {
    let key = cache_key(p.latitude, p.longitude);
    let now = model::now_unix();
    let cached = store::load_cache("metno.json").filter(|c| c.key == key);
    let min_age = if nordic(p.latitude, p.longitude) { NORDIC_MIN_CACHE } else { GLOBAL_MIN_CACHE };
    let finish = |raw: &str, fetched: i64, stale: bool| -> Result<WeatherData, String> {
        let mut d = model::parse_met_no(raw)?;
        d.latitude = p.latitude;
        d.longitude = p.longitude;
        d.fetched_at = fetched;
        d.stale = stale;
        Ok(d)
    };
    if let Some(c) = &cached {
        if now < c.expires_at.max(c.fetched_at + min_age) {
            return finish(&c.raw, c.fetched_at, true);
        }
    }
    let url = format!("{METNO_URL}?lat={:.4}&lon={:.4}", p.latitude, p.longitude);
    let r = get(&url, METNO_UA, cached.as_ref().map(|c| c.last_modified).unwrap_or(0));
    match r {
        Ok(r) if r.status == 304 => {
            let c = cached.ok_or("MET Norway: not modified but nothing cached")?;
            store::save_cache("metno.json", &Cache { fetched_at: now, expires_at: r.expires, ..c.clone() });
            finish(&c.raw, now, false)
        }
        Ok(r) if (200..300).contains(&r.status) => {
            let d = finish(&r.body, now, false)?; // validate before caching
            let c = Cache { key: key.clone(), provider: "met-no".into(), raw: r.body, fetched_at: now, expires_at: r.expires, last_modified: r.last_modified };
            store::save_cache("metno.json", &c);
            store::save_cache("forecast.json", &c);
            Ok(d)
        }
        Ok(r) => match cached {
            Some(c) => finish(&c.raw, c.fetched_at, true),
            None => Err(format!("MET Norway returned HTTP {}", r.status)),
        },
        Err(e) => match cached {
            Some(c) => finish(&c.raw, c.fetched_at, true),
            None => Err(e),
        },
    }
}

/// 92 past days + 16 forecast days of hourly sea-level pressure and UV index (Open-Meteo only).
pub fn fetch_series(p: &Place) -> Result<Series, String> {
    let key = cache_key(p.latitude, p.longitude);
    let url = format!("{FORECAST_URL}?latitude={:.4}&longitude={:.4}&current=pressure_msl&hourly=pressure_msl,uv_index&timezone=auto&past_days=92&forecast_days=16", p.latitude, p.longitude);
    match get(&url, APP_UA, 0) {
        Ok(r) if (200..300).contains(&r.status) => {
            let s = model::parse_series(&r.body)?;
            store::save_cache("series.json", &Cache { key, provider: "open-meteo".into(), raw: r.body, fetched_at: model::now_unix(), ..Default::default() });
            Ok(s)
        }
        other => {
            let msg = match other {
                Ok(r) => format!("Open-Meteo returned HTTP {}", r.status),
                Err(e) => e,
            };
            store::load_cache("series.json").filter(|c| c.key == key).and_then(|c| model::parse_series(&c.raw).ok()).ok_or(msg)
        }
    }
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Place search (Open-Meteo geocoding, English names).
pub fn search(query: &str) -> Result<Vec<Place>, String> {
    let q = query.trim();
    if q.len() < 2 {
        return Ok(Vec::new());
    }
    let url = format!("{GEO_URL}?name={}&count=8&language=en&format=json", enc(q));
    let r = get(&url, APP_UA, 0)?;
    if !(200..300).contains(&r.status) {
        return Err(format!("Place search returned HTTP {}", r.status));
    }
    let v: serde_json::Value = serde_json::from_str(&r.body).map_err(|e| e.to_string())?;
    Ok(v.get("results")
        .and_then(|a| a.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    let s = |k: &str| x.get(k).and_then(|v| v.as_str()).unwrap_or("").to_owned();
                    let detail = [s("admin1"), s("country")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
                    Some(Place { name: s("name"), detail, latitude: x.get("latitude")?.as_f64()?, longitude: x.get("longitude")?.as_f64()?, starred: false })
                })
                .collect()
        })
        .unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real services with the default sample place (London). Run with --ignored.
    #[test]
    #[ignore = "network"]
    fn live_open_meteo_met_no_series_and_search() {
        let dir = std::env::temp_dir().join(format!("baroweather-live-{}", std::process::id()));
        std::env::set_var("BAROWEATHER_DATA", &dir);
        let p = Place::london();
        let d = fetch_weather(&p).unwrap();
        println!("open-meteo: provider={} hours={} days={} msl={:.1} code={}", d.provider, d.hours.len(), d.days.len(), d.current.pressure_msl, d.current.weather_code);
        let e = crate::model::evaluate(&d, Default::default(), None);
        println!("assessment: {:?} — {}", e.assessment.level, crate::model::story(&e, Default::default(), 0));
        let m = fetch_met_no(&p).unwrap();
        println!("met-no: hours={} days={} msl={:.1} stale={}", m.hours.len(), m.days.len(), m.current.pressure_msl, m.stale);
        let again = fetch_met_no(&p).unwrap();
        println!("met-no second call served from policy cache: {}", again.stale);
        assert!(again.stale);
        let s = fetch_series(&p).unwrap();
        println!("series: {} hourly samples, now at {}", s.hpa.len(), s.now_index);
        let r = search("Oslo").unwrap();
        println!("search Oslo: {:?}", r.iter().take(3).map(|x| x.label()).collect::<Vec<_>>());
        assert!(!r.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
