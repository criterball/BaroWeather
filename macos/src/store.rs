//! Local storage (settings, places, symptom log, caches) in
//! ~/Library/Application Support/BaroWeather. Nothing is uploaded.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("BAROWEATHER_DATA") {
        return PathBuf::from(p);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join("Library/Application Support/BaroWeather")
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Place {
    pub name: String,
    #[serde(default)]
    pub detail: String,
    pub latitude: f64,
    pub longitude: f64,
    #[serde(default)]
    pub starred: bool,
}

impl Place {
    pub fn london() -> Place {
        Place { name: "London".into(), detail: "United Kingdom".into(), latitude: 51.5085, longitude: -0.1257, starred: false }
    }
    pub fn label(&self) -> String {
        if self.detail.is_empty() { self.name.clone() } else { format!("{}, {}", self.name, self.detail) }
    }
    pub fn same_spot(&self, o: &Place) -> bool {
        (self.latitude - o.latitude).abs() < 0.01 && (self.longitude - o.longitude).abs() < 0.01
    }
}

/// Same settings and defaults as the Android `SettingsStore`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub place: Place,
    pub places: Vec<Place>,
    /// 0 °C, 1 °F
    pub temp_unit: i32,
    /// 0 km/h, 1 mph, 2 m/s
    pub wind_unit: i32,
    /// 0 hPa, 1 inHg, 2 mmHg
    pub pressure_unit: i32,
    pub theme: usize,
    /// 1.0 … 2.0
    pub text_scale: f32,
    pub low_hpa: f64,
    pub high_hpa: f64,
    pub drop3_hpa: f64,
    pub change12_hpa: f64,
    pub banner_enabled: bool,
    pub notifications_enabled: bool,
    pub chart_patterns: bool,
    pub reduce_motion: bool,
    pub previous_level: i32,
    pub ack_until: i64,
    pub last_notification_level: i32,
    pub last_notification_time: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            place: Place::london(),
            places: Vec::new(),
            temp_unit: 0,
            wind_unit: 0,
            pressure_unit: 0,
            theme: 0,
            text_scale: 1.0,
            low_hpa: 1005.0,
            high_hpa: 1030.0,
            drop3_hpa: 2.0,
            change12_hpa: 4.0,
            banner_enabled: true,
            notifications_enabled: true,
            chart_patterns: false,
            reduce_motion: false,
            previous_level: 0,
            ack_until: 0,
            last_notification_level: 0,
            last_notification_time: 0,
        }
    }
}

impl Settings {
    pub fn config(&self) -> baroweather_core::pressure::PressureConfig {
        baroweather_core::pressure::PressureConfig { low_hpa: self.low_hpa, high_hpa: self.high_hpa, drop3_hpa: self.drop3_hpa, change12_hpa: self.change12_hpa }
    }
}

pub const SYMPTOM_TAGS: [&str; 5] = ["Headache", "Dizziness", "Fatigue", "Joint pain", "Nausea"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Symptom {
    /// Unix seconds.
    pub time: i64,
    /// Bit mask over SYMPTOM_TAGS.
    pub mask: u32,
    #[serde(default)]
    pub note: String,
    pub pressure_hpa: f64,
    #[serde(default)]
    pub place: String,
}

impl Symptom {
    pub fn tags(&self) -> Vec<&'static str> {
        SYMPTOM_TAGS.iter().enumerate().filter(|(i, _)| self.mask & (1 << i) != 0).map(|(_, t)| *t).collect()
    }
}

fn path(name: &str) -> PathBuf {
    data_dir().join(name)
}

fn write_atomic(name: &str, bytes: &[u8]) -> Result<(), String> {
    let dir = data_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!(".{name}.tmp"));
    fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    fs::rename(&tmp, dir.join(name)).map_err(|e| e.to_string())
}

pub fn load_settings() -> Settings {
    fs::read(path("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_settings(s: &Settings) -> Result<(), String> {
    write_atomic("settings.json", &serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?)
}

pub fn load_symptoms() -> Vec<Symptom> {
    fs::read(path("symptoms.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_symptoms(v: &[Symptom]) -> Result<(), String> {
    write_atomic("symptoms.json", &serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?)
}

/// Raw provider responses kept for offline use.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Cache {
    pub key: String,
    pub provider: String,
    pub raw: String,
    pub fetched_at: i64,
    pub expires_at: i64,
    pub last_modified: i64,
}

pub fn load_cache(name: &str) -> Option<Cache> {
    fs::read(path(name)).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

pub fn save_cache(name: &str, c: &Cache) {
    if let Ok(b) = serde_json::to_vec(c) {
        let _ = write_atomic(name, &b);
    }
}
