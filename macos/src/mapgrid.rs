//! Data for the weather maps (Android 0.5.0 `MapGrid` and `LandShapes`):
//! - a regular 2.5° latitude/longitude grid of forecast pressure, wind and cloud around the
//!   place, 4 days ahead in 3-hour steps, from one Open-Meteo POST for all 513 points, cached
//!   for an hour;
//! - world land outlines (Natural Earth 1:50m, public domain), the same `land50.bin` as Android.

use crate::store;
use serde_json::Value;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};

pub const STEP: f64 = 2.5;
pub const COLS: usize = 27; // 65 degrees of longitude
pub const ROWS: usize = 19; // 45 degrees of latitude
const MAX_AGE: i64 = 60 * 60;
const CACHE_FILE: &str = "map_grid.json";

#[derive(Clone, Debug, Default)]
pub struct MapGrid {
    pub south: f64,
    pub west: f64,
    /// Unix seconds (UTC) of each frame.
    pub times: Vec<i64>,
    /// [frame][row * COLS + col]
    pub pressure: Vec<Vec<f32>>,
    /// km/h towards east / north
    pub u: Vec<Vec<f32>>,
    pub v: Vec<Vec<f32>>,
    pub speed: Vec<Vec<f32>>,
    pub cloud: Vec<Vec<f32>>,
    pub fetched_at: i64,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Field {
    Pressure,
    U,
    V,
    Speed,
    Cloud,
}

impl MapGrid {
    pub fn frames(&self) -> usize {
        self.times.len()
    }
    pub fn north(&self) -> f64 {
        self.south + (ROWS - 1) as f64 * STEP
    }
    pub fn east(&self) -> f64 {
        self.west + (COLS - 1) as f64 * STEP
    }

    fn field(&self, f: Field) -> &Vec<Vec<f32>> {
        match f {
            Field::Pressure => &self.pressure,
            Field::U => &self.u,
            Field::V => &self.v,
            Field::Speed => &self.speed,
            Field::Cloud => &self.cloud,
        }
    }

    /// Index of the frame nearest a time.
    pub fn frame_near(&self, unix: i64) -> usize {
        (0..self.times.len()).min_by_key(|&i| (self.times[i] - unix).abs()).unwrap_or(0)
    }

    /// Fractional grid column / row of a position (may lie outside the grid).
    pub fn col_of(&self, lon: f64) -> f64 {
        let mut d = lon - self.west;
        while d < -180.0 {
            d += 360.0;
        }
        while d > 180.0 {
            d -= 360.0;
        }
        d / STEP
    }
    pub fn row_of(&self, lat: f64) -> f64 {
        (lat - self.south) / STEP
    }

    /// Value at a fractional time, bilinear in space and linear in time; NaN outside.
    pub fn sample(&self, f: Field, time: f64, row: f64, col: f64) -> f32 {
        let field = self.field(f);
        if row < 0.0 || col < 0.0 || row > (ROWS - 1) as f64 || col > (COLS - 1) as f64 || field.is_empty() {
            return f32::NAN;
        }
        let last = self.frames() - 1;
        let f0 = (time.floor().max(0.0) as usize).min(last);
        let f1 = (f0 + 1).min(last);
        let ft = (time - f0 as f64).clamp(0.0, 1.0) as f32;
        let a = bilinear(&field[f0], row, col);
        if ft == 0.0 || f1 == f0 {
            return a;
        }
        a + (bilinear(&field[f1], row, col) - a) * ft
    }

    /// One time frame of a field, blended between frames (for contouring).
    pub fn frame_at(&self, f: Field, time: f64) -> Vec<f32> {
        let field = self.field(f);
        let last = self.frames().saturating_sub(1);
        let f0 = (time.floor().max(0.0) as usize).min(last);
        let f1 = (f0 + 1).min(last);
        let ft = (time - f0 as f64).clamp(0.0, 1.0) as f32;
        field[f0].iter().zip(&field[f1]).map(|(a, b)| if ft == 0.0 { *a } else { a + (b - a) * ft }).collect()
    }
}

fn bilinear(g: &[f32], row: f64, col: f64) -> f32 {
    let r0 = (row as usize).min(ROWS - 2);
    let c0 = (col as usize).min(COLS - 2);
    let fr = (row - r0 as f64) as f32;
    let fc = (col - c0 as f64) as f32;
    let a = g[r0 * COLS + c0];
    let b = g[r0 * COLS + c0 + 1];
    let c = g[(r0 + 1) * COLS + c0];
    let d = g[(r0 + 1) * COLS + c0 + 1];
    (a * (1.0 - fc) + b * fc) * (1.0 - fr) + (c * (1.0 - fc) + d * fc) * fr
}

/// Grid origin (south-west corner) for a place, snapped to 5° so nearby places share the cache.
pub fn origin_for(lat: f64, lon: f64) -> (f64, f64) {
    let c_lat = ((lat / 5.0).round() * 5.0).clamp(-55.0, 55.0);
    let c_lon = (lon / 5.0).round() * 5.0;
    (c_lat - (ROWS - 1) as f64 * STEP / 2.0, c_lon - (COLS - 1) as f64 * STEP / 2.0)
}

/// The cached grid when it is for this area and under an hour old, else a fresh download.
/// `progress` counts the bytes received.
pub fn load(lat: f64, lon: f64, force: bool, progress: &AtomicU64) -> Result<MapGrid, String> {
    let (south, west) = origin_for(lat, lon);
    let path = store::data_dir().join(CACHE_FILE);
    if !force {
        if let Some(g) = std::fs::read_to_string(&path).ok().and_then(|s| parse(&s).ok()) {
            if (g.south - south).abs() < 1e-6 && (g.west - west).abs() < 1e-6 && crate::model::now_unix() - g.fetched_at < MAX_AGE {
                return Ok(g);
            }
        }
    }
    let raw = download(south, west, progress)?;
    let body = format!("{{\"south\":{south},\"west\":{west},\"fetched\":{},\"data\":{raw}}}", crate::model::now_unix());
    let g = parse(&body)?;
    let _ = std::fs::create_dir_all(store::data_dir());
    let _ = std::fs::write(&path, body);
    Ok(g)
}

fn download(south: f64, west: f64, progress: &AtomicU64) -> Result<String, String> {
    let mut lats = Vec::new();
    let mut lons = Vec::new();
    for r in 0..ROWS {
        for c in 0..COLS {
            let mut lon = west + c as f64 * STEP;
            if lon > 180.0 {
                lon -= 360.0;
            }
            if lon < -180.0 {
                lon += 360.0;
            }
            lats.push(format!("{:.2}", south + r as f64 * STEP));
            lons.push(format!("{lon:.2}"));
        }
    }
    let form = format!(
        "latitude={}&longitude={}&hourly=pressure_msl,wind_speed_10m,wind_direction_10m,cloud_cover&forecast_days=4&temporal_resolution=hourly_3&timezone=GMT&wind_speed_unit=kmh&timeformat=unixtime",
        lats.join(","),
        lons.join(",")
    );
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(90))).http_status_as_error(false).build().into();
    let mut r = agent
        .post("https://api.open-meteo.com/v1/forecast")
        .header("User-Agent", crate::net::APP_UA)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(form)
        .map_err(|e| format!("Network error: {e}"))?;
    let status = r.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("map data service returned HTTP {status}"));
    }
    let mut reader = r.body_mut().with_config().limit(64 * 1024 * 1024).reader();
    let mut out = Vec::new();
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        progress.store(out.len() as u64, Ordering::Relaxed);
    }
    String::from_utf8(out).map_err(|e| e.to_string())
}

pub fn parse(body: &str) -> Result<MapGrid, String> {
    let root: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let data = root["data"].as_array().ok_or("no map data")?;
    if data.len() != ROWS * COLS {
        return Err(format!("unexpected map grid size {}", data.len()));
    }
    let times: Vec<i64> = data[0]["hourly"]["time"].as_array().ok_or("no times")?.iter().filter_map(Value::as_i64).collect();
    let frames = times.len();
    let n = ROWS * COLS;
    let blank = vec![vec![f32::NAN; n]; frames];
    let mut g = MapGrid {
        south: root["south"].as_f64().ok_or("no south")?,
        west: root["west"].as_f64().ok_or("no west")?,
        fetched_at: root["fetched"].as_i64().unwrap_or(0),
        times,
        pressure: blank.clone(),
        u: blank.clone(),
        v: blank.clone(),
        speed: blank.clone(),
        cloud: blank,
    };
    let num = |a: &Value, i: usize| a.get(i).and_then(Value::as_f64).map(|v| v as f32).unwrap_or(f32::NAN);
    for (p, point) in data.iter().enumerate() {
        let h = &point["hourly"];
        let (pr, sp, dir, cl) = (&h["pressure_msl"], &h["wind_speed_10m"], &h["wind_direction_10m"], &h["cloud_cover"]);
        for f in 0..frames {
            g.pressure[f][p] = num(pr, f);
            let s = num(sp, f);
            let d = num(dir, f).to_radians();
            g.speed[f][p] = s;
            // the direction is where the wind comes FROM
            g.u[f][p] = -s * d.sin();
            g.v[f][p] = -s * d.cos();
            g.cloud[f][p] = num(cl, f);
        }
    }
    Ok(g)
}

// ---- land outlines --------------------------------------------------------------------------

/// One land ring: longitudes and Mercator latitudes, with its bounds (lon range, merc-y range).
pub struct Ring {
    pub pts: Vec<(f32, f32)>,
    pub min_lon: f32,
    pub max_lon: f32,
}

/// Natural Earth 1:50m land (public domain), packed by the Android build: big-endian i32 ring
/// count, then per ring an i32 point count and i16 lon/lat ×100 pairs.
pub fn land() -> &'static [Ring] {
    static LAND: std::sync::OnceLock<Vec<Ring>> = std::sync::OnceLock::new();
    LAND.get_or_init(|| parse_land(include_bytes!("../../android/assets/land50.bin")).unwrap_or_default())
}

fn parse_land(b: &[u8]) -> Option<Vec<Ring>> {
    let i32_at = |o: usize| b.get(o..o + 4).map(|s| i32::from_be_bytes([s[0], s[1], s[2], s[3]]));
    let i16_at = |o: usize| b.get(o..o + 2).map(|s| i16::from_be_bytes([s[0], s[1]]));
    let count = i32_at(0)? as usize;
    let mut at = 4;
    let mut rings = Vec::with_capacity(count);
    for _ in 0..count {
        let n = i32_at(at)? as usize;
        at += 4;
        let mut pts = Vec::with_capacity(n);
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for _ in 0..n {
            let lon = i16_at(at)? as f32 / 100.0;
            let lat = i16_at(at + 2)? as f32 / 100.0;
            at += 4;
            lo = lo.min(lon);
            hi = hi.max(lon);
            pts.push((lon, merc_y(lat as f64) as f32));
        }
        rings.push(Ring { pts, min_lon: lo, max_lon: hi });
    }
    Some(rings)
}

/// Web Mercator: latitude to "Mercator degrees".
pub fn merc_y(lat: f64) -> f64 {
    let l = lat.clamp(-85.0, 85.0).to_radians();
    (std::f64::consts::FRAC_PI_4 + l / 2.0).tan().ln().to_degrees()
}

pub fn lat_of(my: f64) -> f64 {
    (2.0 * my.to_radians().exp().atan() - std::f64::consts::FRAC_PI_2).to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn land_outlines_load() {
        let l = land();
        assert_eq!(l.len(), 1421);
        assert!(l.iter().map(|r| r.pts.len()).sum::<usize>() > 50_000);
    }

    #[test]
    fn mercator_round_trip_and_origin() {
        for lat in [-60.0, -33.9, 0.0, 51.5, 70.0] {
            assert!((lat_of(merc_y(lat)) - lat).abs() < 1e-9);
        }
        assert_eq!(origin_for(51.5, -0.13), (27.5, -32.5));
        assert_eq!(origin_for(-80.0, 0.0).0, -77.5); // clamped to 55 S centre
    }

    #[test]
    fn sampling() {
        let n = ROWS * COLS;
        let f0: Vec<f32> = (0..n).map(|i| (i % COLS) as f32).collect(); // = column
        let f1: Vec<f32> = f0.iter().map(|v| v + 10.0).collect();
        let g = MapGrid { south: 0.0, west: 0.0, times: vec![0, 10800], pressure: vec![f0, f1], ..Default::default() };
        assert_eq!(g.sample(Field::Pressure, 0.0, 3.0, 4.5), 4.5);
        assert_eq!(g.sample(Field::Pressure, 0.5, 3.0, 4.5), 9.5);
        assert!(g.sample(Field::Pressure, 0.0, -1.0, 2.0).is_nan());
        assert_eq!(g.col_of(5.0), 2.0);
        assert_eq!(g.frame_near(9000), 1);
    }
}
