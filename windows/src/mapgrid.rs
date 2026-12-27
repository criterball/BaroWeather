//! Data for the weather maps (Android `MapStore`, `MapGrid` and `LandShapes`):
//! - `Store`: forecast pressure, wind and cloud on a world lattice of 2.5° points, 4 days
//!   ahead in 3-hour steps. Only the points the view needs are downloaded (Open-Meteo, one
//!   POST for many points) and each is kept for an hour, also on disk;
//! - `MapGrid`: the part of the lattice around the view, ready for drawing. Where only every
//!   second point is loaded (5° spacing), the points between are interpolated;
//! - world land outlines (Natural Earth 1:50m, public domain), the same `land50.bin` as Android.
//!
//! Open-Meteo counts every point as a request and allows about 600 a minute, so the full
//! detail is used around the place and when zoomed in, and 5° spacing elsewhere.

use crate::store;
use serde_json::Value;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

pub const STEP: f64 = 2.5;
/// Lattice size: longitudes from 180° W, latitudes from 85° S to 85° N.
const LON_N: i32 = 144;
const LAT_N: i32 = 69;
const LAT_MIN: f64 = -85.0;
/// The full-detail box around the place: 65° of longitude, 45° of latitude.
const BOX_COLS: i32 = 27;
const BOX_ROWS: i32 = 19;
/// Most points in one download (the full-detail box).
pub const BATCH: usize = 513;
/// A view needing no more points than this is loaded in full detail anywhere.
const FINE_LIMIT: i32 = 300;
const MAX_AGE: i64 = 60 * 60;
const CACHE_FILE: &str = "map_points.bin";
const OLD_CACHE_FILE: &str = "map_grid.json";
const MAGIC: &[u8; 8] = b"BWMAP001";
/// Values per point and time: pressure, u, v, speed, cloud.
const FIELDS: usize = 5;

/// A lattice point: row from the south, column from 180° W (columns may run past the date line).
pub type Node = (i32, i32);

fn slot(n: Node) -> usize {
    (n.0 * LON_N + n.1.rem_euclid(LON_N)) as usize
}

/// What the map shows: west, north, east, south in degrees (longitudes may pass ±180).
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub west: f64,
    pub north: f64,
    pub east: f64,
    pub south: f64,
}

/// Lattice rows and columns covering a view, on 5° lines, a little larger than the view.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Window {
    pub r0: i32,
    pub r1: i32,
    pub c0: i32,
    pub c1: i32,
}

impl View {
    pub fn window(&self) -> Window {
        let down = |v: f64| (v / 5.0).floor() as i32 * 2;
        let up = |v: f64| (v / 5.0).ceil() as i32 * 2;
        Window {
            r0: down(self.south - STEP - LAT_MIN).clamp(0, LAT_N - 3),
            r1: up(self.north + STEP - LAT_MIN).clamp(2, LAT_N - 1),
            c0: down(self.west - STEP + 180.0),
            c1: up(self.east + STEP + 180.0),
        }
    }
}

#[derive(Clone)]
struct Point {
    fetched: i64,
    /// [frame * FIELDS + field]
    vals: Arc<[f32]>,
}

/// Every point downloaded so far.
pub struct Store {
    times: Vec<i64>,
    points: Vec<Option<Point>>,
}

/// Points just downloaded.
pub struct Batch {
    times: Vec<i64>,
    points: Vec<(Node, Vec<f32>)>,
    fetched: i64,
}

impl Store {
    pub fn new() -> Store {
        Store { times: Vec::new(), points: vec![None; (LAT_N * LON_N) as usize] }
    }

    pub fn is_empty(&self) -> bool {
        self.times.is_empty()
    }

    /// Points still to download for a view, the most useful first: the full-detail box
    /// around the place, then outwards from the middle of the view.
    pub fn missing(&self, view: &View, place: (f64, f64), now: i64) -> Vec<Node> {
        let w = view.window();
        let fine_view = (w.r1 - w.r0 + 1) * (w.c1 - w.c0 + 1) <= FINE_LIMIT;
        let (south, west) = origin_for(place.0, place.1);
        let br = ((south - LAT_MIN) / STEP).round() as i32;
        let bc = ((west + 180.0) / STEP).round() as i32;
        let mid = (((view.south + view.north) / 2.0 - LAT_MIN) / STEP, ((view.west + view.east) / 2.0 + 180.0) / STEP);
        let mut out: Vec<(bool, f64, Node)> = Vec::new();
        for r in w.r0..=w.r1 {
            for c in w.c0..=w.c1.min(w.c0 + LON_N - 1) {
                let boxed = (br..br + BOX_ROWS).contains(&r) && (c - bc).rem_euclid(LON_N) < BOX_COLS;
                if !(boxed || fine_view || (r % 2 == 0 && c % 2 == 0)) {
                    continue;
                }
                if self.points[slot((r, c))].as_ref().is_some_and(|p| now - p.fetched < MAX_AGE) {
                    continue;
                }
                out.push((!boxed, (r as f64 - mid.0).hypot(c as f64 - mid.1), (r, c)));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        out.into_iter().map(|o| o.2).collect()
    }

    /// Add downloaded points. True when the forecast times changed (a new day), which drops
    /// everything loaded before.
    pub fn merge(&mut self, b: Batch) -> bool {
        let reset = self.times != b.times;
        if reset {
            self.times = b.times;
            self.points.iter_mut().for_each(|p| *p = None);
        }
        for (n, vals) in b.points {
            self.points[slot(n)] = Some(Point { fetched: b.fetched, vals: vals.into() });
        }
        reset
    }

    /// The forecast for a window, with the points between 5° ones interpolated.
    pub fn compose(&self, w: Window) -> MapGrid {
        let (rows, cols) = ((w.r1 - w.r0 + 1) as usize, (w.c1 - w.c0 + 1) as usize);
        let frames = self.times.len();
        let mut fields: [Vec<Vec<f32>>; FIELDS] = std::array::from_fn(|_| vec![vec![f32::NAN; rows * cols]; frames]);
        for r in 0..rows {
            for c in 0..cols {
                if let Some(p) = &self.points[slot((w.r0 + r as i32, w.c0 + c as i32))] {
                    for (k, field) in fields.iter_mut().enumerate() {
                        for (f, frame) in field.iter_mut().enumerate() {
                            frame[r * cols + c] = p.vals[f * FIELDS + k];
                        }
                    }
                }
            }
        }
        for (k, field) in fields.iter_mut().enumerate() {
            for frame in field.iter_mut() {
                fill_between(frame, rows, cols);
                if k == 3 {
                    frame.iter_mut().filter(|v| **v < 0.0).for_each(|v| *v = 0.0);
                } else if k == 4 {
                    frame.iter_mut().for_each(|v| *v = v.clamp(0.0, 100.0));
                }
            }
        }
        let [pressure, u, v, speed, cloud] = fields;
        MapGrid { window: w, south: LAT_MIN + w.r0 as f64 * STEP, west: w.c0 as f64 * STEP - 180.0, rows, cols, times: self.times.clone(), pressure, u, v, speed, cloud }
    }

    /// The points saved by an earlier run that are still under an hour old.
    pub fn load(now: i64) -> Store {
        let dir = store::data_dir();
        let _ = std::fs::remove_file(dir.join(OLD_CACHE_FILE)); // cache of version 0.5.1
        std::fs::read(dir.join(CACHE_FILE)).ok().and_then(|b| Store::from_bytes(&b, now)).unwrap_or_else(Store::new)
    }

    pub fn save(bytes: &[u8]) {
        let dir = store::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join("map_points.tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join(CACHE_FILE));
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend((self.times.len() as u32).to_le_bytes());
        self.times.iter().for_each(|t| out.extend(t.to_le_bytes()));
        for (i, p) in self.points.iter().enumerate() {
            if let Some(p) = p {
                out.extend((i as u32).to_le_bytes());
                out.extend(p.fetched.to_le_bytes());
                p.vals.iter().for_each(|v| out.extend(v.to_le_bytes()));
            }
        }
        out
    }

    fn from_bytes(b: &[u8], now: i64) -> Option<Store> {
        let rest = b.strip_prefix(MAGIC)?;
        let frames = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        if frames == 0 || frames > 200 {
            return None;
        }
        let i64_at = |b: &[u8]| i64::from_le_bytes(b.try_into().unwrap());
        let mut s = Store::new();
        s.times = rest.get(4..4 + frames * 8)?.chunks_exact(8).map(i64_at).collect();
        let size = 12 + frames * FIELDS * 4;
        for rec in rest[4 + frames * 8..].chunks_exact(size) {
            let i = u32::from_le_bytes(rec[..4].try_into().unwrap()) as usize;
            let fetched = i64_at(&rec[4..12]);
            if i < s.points.len() && (0..MAX_AGE).contains(&(now - fetched)) {
                let vals: Vec<f32> = rec[12..].chunks_exact(4).map(|v| f32::from_le_bytes(v.try_into().unwrap())).collect();
                s.points[i] = Some(Point { fetched, vals: vals.into() });
            }
        }
        s.points.iter().any(Option::is_some).then_some(s)
    }
}

/// Fill the gaps of a window loaded at 5° spacing (even rows and columns): first along the
/// even rows, then between the rows. Smooth (cubic) where both next neighbours are known.
fn fill_between(g: &mut [f32], rows: usize, cols: usize) {
    let mid = |o0: f32, a: f32, b: f32, o1: f32| {
        let cubic = (9.0 * (a + b) - (o0 + o1)) / 16.0;
        if cubic.is_nan() { (a + b) / 2.0 } else { cubic }
    };
    for r in (0..rows).step_by(2) {
        for c in (1..cols.saturating_sub(1)).step_by(2) {
            let i = r * cols + c;
            if g[i].is_nan() {
                let o0 = if c >= 3 { g[i - 3] } else { f32::NAN };
                let o1 = if c + 3 < cols { g[i + 3] } else { f32::NAN };
                g[i] = mid(o0, g[i - 1], g[i + 1], o1);
            }
        }
    }
    for r in (1..rows.saturating_sub(1)).step_by(2) {
        for c in 0..cols {
            let i = r * cols + c;
            if g[i].is_nan() {
                let o0 = if r >= 3 { g[i - 3 * cols] } else { f32::NAN };
                let o1 = if r + 3 < rows { g[i + 3 * cols] } else { f32::NAN };
                g[i] = mid(o0, g[i - cols], g[i + cols], o1);
            }
        }
    }
}

/// The forecast around the view.
#[derive(Clone, Debug)]
pub struct MapGrid {
    pub window: Window,
    pub south: f64,
    pub west: f64,
    pub rows: usize,
    pub cols: usize,
    /// Unix seconds (UTC) of each frame.
    pub times: Vec<i64>,
    /// [frame][row * cols + col]; NaN where nothing is loaded yet
    pub pressure: Vec<Vec<f32>>,
    /// km/h towards east / north
    pub u: Vec<Vec<f32>>,
    pub v: Vec<Vec<f32>>,
    pub speed: Vec<Vec<f32>>,
    pub cloud: Vec<Vec<f32>>,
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
        self.south + (self.rows - 1) as f64 * STEP
    }
    pub fn east(&self) -> f64 {
        self.west + (self.cols - 1) as f64 * STEP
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
        (lon - self.west).rem_euclid(360.0) / STEP
    }
    pub fn row_of(&self, lat: f64) -> f64 {
        (lat.clamp(LAT_MIN, -LAT_MIN) - self.south) / STEP
    }

    /// Value at a fractional time, bilinear in space and linear in time; NaN outside.
    pub fn sample(&self, f: Field, time: f64, row: f64, col: f64) -> f32 {
        let field = self.field(f);
        if row < 0.0 || col < 0.0 || row > (self.rows - 1) as f64 || col > (self.cols - 1) as f64 || field.is_empty() {
            return f32::NAN;
        }
        let last = self.frames() - 1;
        let f0 = (time.floor().max(0.0) as usize).min(last);
        let f1 = (f0 + 1).min(last);
        let ft = (time - f0 as f64).clamp(0.0, 1.0) as f32;
        let a = self.bilinear(&field[f0], row, col);
        if ft == 0.0 || f1 == f0 {
            return a;
        }
        a + (self.bilinear(&field[f1], row, col) - a) * ft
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

    fn bilinear(&self, g: &[f32], row: f64, col: f64) -> f32 {
        let r0 = (row as usize).min(self.rows - 2);
        let c0 = (col as usize).min(self.cols - 2);
        let fr = (row - r0 as f64) as f32;
        let fc = (col - c0 as f64) as f32;
        let i = r0 * self.cols + c0;
        let (a, b, c, d) = (g[i], g[i + 1], g[i + self.cols], g[i + self.cols + 1]);
        (a * (1.0 - fc) + b * fc) * (1.0 - fr) + (c * (1.0 - fc) + d * fc) * fr
    }
}

/// South-west corner of the full-detail box around a place, snapped to 5° so nearby places
/// share the downloaded points.
pub fn origin_for(lat: f64, lon: f64) -> (f64, f64) {
    let c_lat = ((lat / 5.0).round() * 5.0).clamp(-55.0, 55.0);
    let c_lon = (lon / 5.0).round() * 5.0;
    (c_lat - (BOX_ROWS - 1) as f64 * STEP / 2.0, c_lon - (BOX_COLS - 1) as f64 * STEP / 2.0)
}

/// The full-detail box around a place: west, north, east, south.
pub fn place_box(lat: f64, lon: f64) -> View {
    let (south, west) = origin_for(lat, lon);
    View { west, south, east: west + (BOX_COLS - 1) as f64 * STEP, north: south + (BOX_ROWS - 1) as f64 * STEP }
}

pub enum LoadError {
    /// The service's limit is reached; try again after this many seconds.
    Busy(u64),
    Other(String),
}

/// Download the forecast for some points. `progress` counts the bytes received.
pub fn download(nodes: &[Node], progress: &AtomicU64) -> Result<Batch, LoadError> {
    let other = |e: String| LoadError::Other(e);
    let lats: Vec<String> = nodes.iter().map(|n| format!("{:.1}", LAT_MIN + n.0 as f64 * STEP)).collect();
    let lons: Vec<String> = nodes.iter().map(|n| format!("{:.1}", n.1.rem_euclid(LON_N) as f64 * STEP - 180.0)).collect();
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
        .map_err(|e| other(format!("Network error: {e}")))?;
    let status = r.status().as_u16();
    if status == 429 {
        let why = r.body_mut().read_to_string().unwrap_or_default().to_lowercase();
        return Err(LoadError::Busy(if why.contains("hourly") || why.contains("daily") { 15 * 60 } else { 62 }));
    }
    if !(200..300).contains(&status) {
        return Err(other(format!("map data service returned HTTP {status}")));
    }
    let mut reader = r.body_mut().with_config().limit(64 * 1024 * 1024).reader();
    let mut out = Vec::new();
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| other(e.to_string()))?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        progress.store(out.len() as u64, Ordering::Relaxed);
    }
    parse(&out, nodes, crate::model::now_unix()).map_err(other)
}

fn parse(body: &[u8], nodes: &[Node], fetched: i64) -> Result<Batch, String> {
    let root: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    // one point comes back as an object, several as a list
    let data = match &root {
        Value::Array(a) => a.as_slice(),
        one => std::slice::from_ref(one),
    };
    if data.len() != nodes.len() {
        return Err(format!("unexpected number of map points {}", data.len()));
    }
    let times: Vec<i64> = data[0]["hourly"]["time"].as_array().ok_or("no times")?.iter().filter_map(Value::as_i64).collect();
    if times.is_empty() {
        return Err("no times".into());
    }
    let num = |a: &Value, i: usize| a.get(i).and_then(Value::as_f64).map(|v| v as f32).unwrap_or(f32::NAN);
    let points = nodes
        .iter()
        .zip(data)
        .map(|(&n, point)| {
            let h = &point["hourly"];
            let mut vals = Vec::with_capacity(times.len() * FIELDS);
            for f in 0..times.len() {
                let s = num(&h["wind_speed_10m"], f);
                let d = num(&h["wind_direction_10m"], f).to_radians();
                // the direction is where the wind comes FROM
                vals.extend([num(&h["pressure_msl"], f), -s * d.sin(), -s * d.cos(), s, num(&h["cloud_cover"], f)]);
            }
            (n, vals)
        })
        .collect();
    Ok(Batch { times, points, fetched })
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

    const SYDNEY: (f64, f64) = (-33.87, 151.21);

    /// A made-up smooth forecast for some points.
    fn batch(nodes: &[Node], day: i64, fetched: i64) -> Batch {
        let points = nodes
            .iter()
            .map(|&n| {
                let p = 1000.0 + n.0 as f32;
                (n, vec![p, 1.0, 2.0, 3.0, 50.0, p + 10.0, 1.0, 2.0, 3.0, 50.0])
            })
            .collect();
        Batch { times: vec![day, day + 10800], points, fetched }
    }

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

    /// Whatever the view, loading what is missing fills all of it, across the date line too.
    #[test]
    fn every_view_is_filled() {
        let views = [
            View { west: 98.0, north: -11.0, east: 202.0, south: -58.0 },    // Sydney, start view, past 180
            View { west: 60.0, north: 40.0, east: 240.0, south: -80.0 },     // zoomed out
            View { west: 145.0, north: -30.0, east: 156.0, south: -38.0 },   // zoomed in at the place
            View { west: -12.0, north: 60.0, east: 9.0, south: 48.0 },       // zoomed in far away
            View { west: -200.0, north: 88.0, east: 140.0, south: -88.0 },   // the widest view
        ];
        for v in views {
            let mut s = Store::new();
            let mut rounds = 0;
            loop {
                let mut m = s.missing(&v, SYDNEY, 1000);
                if m.is_empty() {
                    break;
                }
                m.truncate(BATCH);
                s.merge(batch(&m, 0, 1000));
                rounds += 1;
                assert!(rounds < 10);
            }
            let g = s.compose(v.window());
            for i in 0..=60 {
                for j in 0..=60 {
                    let lon = v.west + (v.east - v.west) * i as f64 / 60.0;
                    let lat = v.south + (v.north - v.south) * j as f64 / 60.0;
                    let p = g.sample(Field::Pressure, 0.5, g.row_of(lat), g.col_of(lon));
                    let want = 1005.0 + (lat.clamp(-85.0, 85.0) + 85.0) / STEP;
                    assert!((p as f64 - want).abs() < 0.01, "{v:?} {lat} {lon}: {p} not {want}");
                }
            }
        }
    }

    /// The start view stays within what the service allows: the box first, then a small rest.
    #[test]
    fn start_view_is_cheap() {
        let v = View { west: 98.0, north: -11.0, east: 202.0, south: -58.0 };
        let mut s = Store::new();
        let m = s.missing(&v, SYDNEY, 1000);
        assert!(m.len() > BATCH && m.len() < BATCH + 250, "{}", m.len());
        s.merge(batch(&m, 0, 1000));
        assert!(s.missing(&v, SYDNEY, 1000 + MAX_AGE - 1).is_empty());
        assert_eq!(s.missing(&v, SYDNEY, 1000 + MAX_AGE).len(), m.len()); // an hour later
    }

    #[test]
    fn a_new_day_starts_afresh_and_saving_round_trips() {
        let mut s = Store::new();
        assert!(s.merge(batch(&[(10, 10), (10, 150)], 0, 1000)));
        assert!(!s.merge(batch(&[(12, 10)], 0, 1000)));
        let back = Store::from_bytes(&s.to_bytes(), 1500).unwrap();
        assert_eq!(back.times, s.times);
        assert_eq!(back.points.iter().flatten().count(), 3);
        assert_eq!(back.points[slot((10, 6))].as_ref().unwrap().vals, s.points[slot((10, 150))].as_ref().unwrap().vals);
        assert!(Store::from_bytes(&s.to_bytes(), 1000 + MAX_AGE).is_none()); // too old
        assert!(Store::from_bytes(b"BWMAP001\x05", 1000).is_none()); // damaged
        assert!(s.merge(batch(&[(12, 10)], 86400, 1000)));
        assert_eq!(s.points.iter().flatten().count(), 1);
    }

    #[test]
    fn answers_for_one_and_several_points() {
        let one = r#"{"hourly":{"time":[0,10800],"pressure_msl":[1010,null],"wind_speed_10m":[10,20],"wind_direction_10m":[270,0],"cloud_cover":[5,6]}}"#;
        let b = parse(one.as_bytes(), &[(1, 1)], 5).unwrap();
        let v = &b.points[0].1;
        assert!((v[1] - 10.0).abs() < 1e-3 && v[2].abs() < 1e-3); // from the west: towards east
        assert!(v[5].is_nan() && (v[7] + 20.0).abs() < 1e-3); // from the north: towards south
        assert_eq!(parse(format!("[{one},{one}]").as_bytes(), &[(1, 1), (1, 2)], 5).unwrap().points.len(), 2);
        assert!(parse(one.as_bytes(), &[(1, 1), (1, 2)], 5).is_err());
    }
}
