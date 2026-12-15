//! Small extras on the dashboard, as on Android 0.5.0 (`Extras.java`): a rain-soon note
//! (Open-Meteo 15-minute forecast), Bureau of Meteorology warnings for the state (public
//! RSS feed, Australia only), air quality (Open-Meteo air quality) and the moon (MET Norway
//! Sunrise 3.0). Each part is optional: a failure leaves that part empty.

use crate::net;
use serde_json::Value;

#[derive(Clone, Debug, Default)]
pub struct Extras {
    /// "Light rain likely in about 30 min"; None when no rain is expected soon.
    pub rain_note: Option<String>,
    /// One line per 15 minutes for the next 2 hours.
    pub rain_detail: String,
    /// (title, link) of current land warnings.
    pub warnings: Vec<(String, String)>,
    pub warnings_state: Option<String>,
    pub pm25: f64,
    pub pm10: f64,
    /// Degrees: 0 new, 90 first quarter, 180 full, 270 last quarter.
    pub moon_phase: f64,
    pub moonrise: Option<String>,
    pub moonset: Option<String>,
}

pub fn fetch(lat: f64, lon: f64, utc_offset: i32) -> Extras {
    let mut e = Extras { pm25: f64::NAN, pm10: f64::NAN, moon_phase: moon_phase_now(), ..Default::default() };
    let _ = load_rain(&mut e, lat, lon);
    let _ = load_warnings(&mut e, lat, lon);
    let _ = load_air(&mut e, lat, lon);
    let _ = load_moon(&mut e, lat, lon, utc_offset);
    e
}

// ---- rain in the next 2 hours ------------------------------------------------------------

fn load_rain(e: &mut Extras, lat: f64, lon: f64) -> Result<(), String> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&minutely_15=precipitation&forecast_minutely_15=12&timezone=GMT&timeformat=unixtime"
    );
    let root: Value = serde_json::from_str(&net::get_text(&url, net::APP_UA)?).map_err(|x| x.to_string())?;
    let m = &root["minutely_15"];
    let (Some(times), Some(rain)) = (m["time"].as_array(), m["precipitation"].as_array()) else { return Err("no minutely_15".into()) };
    let now = crate::model::now_unix();
    let slots: Vec<f64> = times
        .iter()
        .zip(rain)
        .filter(|(t, _)| t.as_i64().is_some_and(|t| t + 15 * 60 > now)) // not over yet
        .map(|(_, r)| r.as_f64().unwrap_or(0.0))
        .take(8)
        .collect();
    let (note, detail) = rain_summary(&slots);
    e.rain_note = note;
    e.rain_detail = detail;
    Ok(())
}

/// Rain note and per-15-minute detail from the coming slots (mm per 15 minutes).
pub fn rain_summary(slots: &[f64]) -> (Option<String>, String) {
    if slots.is_empty() {
        return (None, String::new());
    }
    let detail = slots
        .iter()
        .enumerate()
        .map(|(i, v)| if i == 0 { format!("now–15 min: {v:.1} mm") } else { format!("+{} min: {v:.1} mm", i * 15) })
        .collect::<Vec<_>>()
        .join("\n");
    const WET: f64 = 0.1;
    let peak = |from: usize, n: usize| slots[from..slots.len().min(from + n)].iter().cloned().fold(0.0, f64::max);
    let note = if slots[0] < WET {
        (1..slots.len()).find(|&i| slots[i] >= WET).map(|i| format!("{} rain likely in about {} min", intensity(peak(i, 4)), i * 15))
    } else {
        let max = peak(0, 4);
        Some(match (1..slots.len()).find(|&i| slots[i] < WET) {
            Some(i) => format!("{} rain now, easing in about {} min", intensity(max), i * 15),
            None => format!("{} rain now, for the next 2 hours", intensity(max)),
        })
    };
    (note, detail)
}

fn intensity(mm_per_15: f64) -> &'static str {
    if mm_per_15 >= 1.0 {
        "Heavy"
    } else if mm_per_15 >= 0.3 {
        "Moderate"
    } else {
        "Light"
    }
}

// ---- Bureau of Meteorology warnings --------------------------------------------------------

/// The state warnings feed for a position in Australia (feed id, state name), or None outside.
pub fn bom_feed(lat: f64, lon: f64) -> Option<(&'static str, &'static str)> {
    if lat > -9.0 || lat < -44.5 || !(112.0..=154.5).contains(&lon) {
        return None;
    }
    let qld = ("IDZ00056.warnings_qld", "Queensland");
    if lat < -39.3 {
        return Some(("IDZ00058.warnings_tas", "Tasmania"));
    }
    if lon < 129.0 {
        return Some(("IDZ00060.warnings_wa", "Western Australia"));
    }
    if lon < 138.0 && lat > -26.0 {
        return Some(("IDZ00055.warnings_nt", "Northern Territory"));
    }
    if lon < 141.0 {
        return Some(if lat > -26.0 { qld } else { ("IDZ00057.warnings_sa", "South Australia") });
    }
    if lat > -29.0 {
        return Some(qld);
    }
    // Rough Victoria / NSW border (Murray River, then the line to Cape Howe).
    const BORDER: [(f64, f64); 6] = [(141.0, -34.0), (143.0, -35.0), (144.5, -36.0), (147.0, -36.1), (148.2, -36.8), (150.0, -37.5)];
    let mut limit = -37.5;
    for w in BORDER.windows(2) {
        if lon <= w[1].0 {
            let t = (lon - w[0].0) / (w[1].0 - w[0].0);
            limit = w[0].1 + (w[1].1 - w[0].1) * t;
            break;
        }
    }
    Some(if lat < limit { ("IDZ00059.warnings_vic", "Victoria") } else { ("IDZ00054.warnings_nsw", "New South Wales / ACT") })
}

fn load_warnings(e: &mut Extras, lat: f64, lon: f64) -> Result<(), String> {
    let Some((feed, state)) = bom_feed(lat, lon) else { return Ok(()) };
    e.warnings_state = Some(state.into());
    let xml = net::get_text(&format!("https://www.bom.gov.au/fwo/{feed}.xml"), net::APP_UA)?;
    e.warnings = parse_warnings(&xml);
    Ok(())
}

/// Land warnings from the RSS items (marine and coastal-waters items left out).
pub fn parse_warnings(xml: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for item in xml.split("<item>").skip(1) {
        let item = item.split("</item>").next().unwrap_or("");
        let Some(title) = tag(item, "title") else { continue };
        let lower = title.to_lowercase();
        if ["marine", "coastal waters", "ocean wind", "gale warning", "storm force wind"].iter().any(|w| lower.contains(w)) {
            continue;
        }
        // Titles start with "12/14:24 CDT "; keep the warning name.
        let clean = strip_stamp(&title.split_whitespace().collect::<Vec<_>>().join(" "));
        let link = tag(item, "link").unwrap_or_default().replace("http://", "https://");
        out.push((clean, link));
    }
    out
}

fn tag(s: &str, name: &str) -> Option<String> {
    let start = s.find(&format!("<{name}>"))? + name.len() + 2;
    let end = s[start..].find(&format!("</{name}>"))? + start;
    let mut v = s[start..end].trim();
    if let Some(x) = v.strip_prefix("<![CDATA[").and_then(|x| x.strip_suffix("]]>")) {
        v = x.trim();
    }
    Some(v.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&"))
}

/// "12/14:24 CDT Severe Weather Warning…" -> "Severe Weather Warning…"
fn strip_stamp(t: &str) -> String {
    let mut parts = t.splitn(3, char::is_whitespace);
    let (a, b, rest) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next());
    let stamp = a.split('/').count() == 2 && a.contains(':') && a.chars().all(|ch| ch.is_ascii_digit() || ch == '/' || ch == ':') && !b.is_empty();
    match (stamp, rest) {
        (true, Some(r)) => r.trim().to_string(),
        _ => t.to_string(),
    }
}

// ---- air quality ----------------------------------------------------------------------------

fn load_air(e: &mut Extras, lat: f64, lon: f64) -> Result<(), String> {
    let url = format!("https://air-quality-api.open-meteo.com/v1/air-quality?latitude={lat:.4}&longitude={lon:.4}&current=pm2_5,pm10");
    let root: Value = serde_json::from_str(&net::get_text(&url, net::APP_UA)?).map_err(|x| x.to_string())?;
    e.pm25 = root["current"]["pm2_5"].as_f64().unwrap_or(f64::NAN);
    e.pm10 = root["current"]["pm10"].as_f64().unwrap_or(f64::NAN);
    Ok(())
}

/// Australian (NSW/EPA style) hourly PM2.5 categories, as on Android.
pub fn air_category(pm25: f64) -> &'static str {
    match pm25 {
        v if v.is_nan() => "",
        v if v < 25.0 => "Good",
        v if v < 50.0 => "Fair",
        v if v < 100.0 => "Poor",
        v if v < 300.0 => "Very poor",
        _ => "Extremely poor",
    }
}

// ---- moon ------------------------------------------------------------------------------------

/// Moon phase angle now from the mean synodic month (good to a few hours).
pub fn moon_phase_now() -> f64 {
    moon_phase_at(crate::model::now_unix())
}

pub fn moon_phase_at(unix: i64) -> f64 {
    let days = (unix as f64 - 947_182_440.0) / 86_400.0; // new moon 2000-01-06 18:14 UTC
    const SYNODIC: f64 = 29.530_588_853;
    let age = days.rem_euclid(SYNODIC);
    age / SYNODIC * 360.0
}

fn load_moon(e: &mut Extras, lat: f64, lon: f64, utc_offset: i32) -> Result<(), String> {
    let off = utc_offset.abs() / 60;
    let offset = format!("{}{:02}:{:02}", if utc_offset < 0 { "-" } else { "%2B" }, off / 60, off % 60);
    let date = (chrono::Utc::now() + chrono::Duration::seconds(utc_offset as i64)).format("%Y-%m-%d");
    let url = format!("https://api.met.no/weatherapi/sunrise/3.0/moon?lat={lat:.4}&lon={lon:.4}&date={date}&offset={offset}");
    let root: Value = serde_json::from_str(&net::get_text(&url, net::METNO_UA)?).map_err(|x| x.to_string())?;
    let p = &root["properties"];
    if let Some(v) = p["moonphase"].as_f64() {
        e.moon_phase = v;
    }
    e.moonrise = clock(&p["moonrise"]);
    e.moonset = clock(&p["moonset"]);
    Ok(())
}

fn clock(o: &Value) -> Option<String> {
    let t = o["time"].as_str()?;
    let i = t.find('T')?;
    t.get(i + 1..i + 6).map(str::to_string)
}

pub fn moon_name(deg: f64) -> &'static str {
    if deg.is_nan() {
        return "";
    }
    const N: [&str; 8] = ["New moon", "Waxing crescent", "First quarter", "Waxing gibbous", "Full moon", "Waning gibbous", "Last quarter", "Waning crescent"];
    N[(((deg + 22.5).rem_euclid(360.0)) / 45.0) as usize % 8]
}

/// Share of the moon's disc that is lit, in percent.
pub fn moon_lit(deg: f64) -> i32 {
    ((1.0 - deg.to_radians().cos()) / 2.0 * 100.0).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rain_notes() {
        assert_eq!(rain_summary(&[0.0; 8]).0, None);
        assert_eq!(rain_summary(&[0.0, 0.0, 0.2, 0.5, 0.0, 0.0, 0.0, 0.0]).0.as_deref(), Some("Moderate rain likely in about 30 min"));
        assert_eq!(rain_summary(&[1.2, 0.4, 0.0, 0.0]).0.as_deref(), Some("Heavy rain now, easing in about 30 min"));
        assert_eq!(rain_summary(&[0.2; 8]).0.as_deref(), Some("Light rain now, for the next 2 hours"));
        assert!(rain_summary(&[0.0, 0.3]).1.starts_with("now–15 min: 0.0 mm\n+15 min: 0.3 mm"));
    }

    #[test]
    fn states_from_position() {
        assert_eq!(bom_feed(51.5, -0.13), None); // London
        assert_eq!(bom_feed(-33.87, 151.21).unwrap().1, "New South Wales / ACT"); // Sydney
        assert_eq!(bom_feed(-37.81, 144.96).unwrap().1, "Victoria"); // Melbourne
        assert_eq!(bom_feed(-34.93, 138.60).unwrap().1, "South Australia"); // Adelaide
        assert_eq!(bom_feed(-31.95, 115.86).unwrap().1, "Western Australia"); // Perth
        assert_eq!(bom_feed(-12.46, 130.84).unwrap().1, "Northern Territory"); // Darwin
        assert_eq!(bom_feed(-27.47, 153.03).unwrap().1, "Queensland"); // Brisbane
        assert_eq!(bom_feed(-42.88, 147.33).unwrap().1, "Tasmania"); // Hobart
        assert_eq!(bom_feed(-35.28, 149.13).unwrap().1, "New South Wales / ACT"); // Canberra
    }

    #[test]
    fn warning_feed_items() {
        let xml = r#"<rss><channel><title>Warnings</title>
            <item><title>15/14:24 AEDT Severe Thunderstorm Warning for Sydney Metropolitan &amp; Hunter</title><link>http://www.bom.gov.au/nsw/warnings/x.shtml</link></item>
            <item><title>15/14:00 AEDT Marine Wind Warning Summary</title><link>http://www.bom.gov.au/m.shtml</link></item>
            <item><title><![CDATA[Flood Watch for coastal rivers]]></title><link>https://www.bom.gov.au/f.shtml</link></item>
            </channel></rss>"#;
        let w = parse_warnings(xml);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].0, "Severe Thunderstorm Warning for Sydney Metropolitan & Hunter");
        assert_eq!(w[0].1, "https://www.bom.gov.au/nsw/warnings/x.shtml");
        assert_eq!(w[1].0, "Flood Watch for coastal rivers");
    }

    #[test]
    #[ignore = "network"]
    fn live_extras() {
        let syd = fetch(-33.87, 151.21, 11 * 3600);
        eprintln!("Sydney: {syd:?}");
        assert_eq!(syd.warnings_state.as_deref(), Some("New South Wales / ACT"));
        assert!(!syd.pm25.is_nan(), "air quality");
        assert!(syd.moonrise.is_some() || syd.moonset.is_some(), "moon times");
        assert!(!syd.rain_detail.is_empty(), "15-minute rain");
        let lon = fetch(51.51, -0.13, 0);
        eprintln!("London: {lon:?}");
        assert!(lon.warnings_state.is_none() && lon.warnings.is_empty());
    }

    #[test]
    fn moon_and_air() {
        // full moon on 2024-01-25 17:54 UTC; new moon on 2024-01-11 11:57 UTC
        assert_eq!(moon_name(moon_phase_at(1_706_205_240)), "Full moon");
        assert_eq!(moon_name(moon_phase_at(1_704_974_220)), "New moon");
        assert_eq!(moon_lit(180.0), 100);
        assert_eq!(moon_lit(0.0), 0);
        assert_eq!(moon_lit(90.0), 50);
        assert_eq!(air_category(12.0), "Good");
        assert_eq!(air_category(60.0), "Poor");
        assert_eq!(air_category(f64::NAN), "");
    }
}
