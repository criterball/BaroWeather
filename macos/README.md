# BaroWeather for macOS

A native macOS version of BaroWeather that lives alongside the Android app in
this repository. It uses the **same Rust core** (`../core`, unchanged) for the
pressure warnings, 3 h / 12 h trend rules, hysteresis, unit conversion and WMO
weather-code text, so the Mac and Android apps always reach the same verdict.

![BaroWeather on macOS](../docs/screenshots/macos-dashboard.png)

*Dashboard with the default sample location (London).*

## Download

`dist/macos/BaroWeather-0.5.0-macos-universal.dmg` (also on the GitHub release
page) — one app for Apple Silicon and Intel Macs (macOS 11 or newer). Open the
.dmg and drag `BaroWeather` onto `Applications`. It is ad-hoc signed, not
notarized: the first time, right-click the app and choose **Open** (on macOS 15
use System Settings › Privacy & Security › Open Anyway), or run
`xattr -dr com.apple.quarantine /Applications/BaroWeather.app`.

## What it has

Same data, rules and look as the Android app, arranged like the tablet-landscape
layout (single column when the window is narrow):

- Red warning banner with icon, title, values, `WHY?` (with the non-medical
  disclaimer) and a 1-hour acknowledge; green/amber strip when steady.
- Hero card, pressure card (value + unit toggle, trend chips, 980–1045 hPa gauge
  with animated needle, 24 h sparkline, six-row table, status line), pressure
  story and `ADD SYMPTOMS`.
- 24-hour strip with pressure trend line and expandable details, 7-day list with
  range bars and expandable rain/pressure/sun rows, details grid.
- Full date and time at the place under its name (the place's own time zone,
  e.g. "Monday 7 December 2026 · 13:42"); hover it to compare with this computer.
- UV index card (desktop only) under the pressure card: UV now with its WHO
  level and advice, today's peak and when it happens, the hours with UV 3+, and
  today's hourly UV as coloured bars. Click it for the UV history.
- Long-range history: up to 92 past + 16 forecast days, hourly/daily, 7/30/all
  days, threshold guides, colour-blind hatch patterns, hover tooltip, symptom
  dots, statistics, `SHARE PNG` / `SHARE CSV` (saved where you choose).
  A **Pressure / UV** switch shows the same chart for the UV index: daily bars
  are each day's peak, coloured by WHO level (green low, yellow moderate,
  orange high, red very high, violet extreme), with guides at 3, 6, 8 and 11.

![UV history](../docs/screenshots/macos-uv-history.png)

*UV history, 30 days, sample location (Cape Town, southern summer).*
- From Android 0.5.0 (macOS 0.5.0):
  - **Rain soon** under the pressure banner, from the 15-minute forecast ("Light
    rain likely in about 30 min", "Moderate rain now, easing in about 45 min").
  - **Official warnings** in Australia: the Bureau of Meteorology's land warnings
    for the state (amber strip; click for the list with links).
  - **Air quality** (PM2.5, Australian categories) and **Moon** (phase, share lit,
    moonrise and moonset from MET Norway) in Details.
  - **Weather maps** (Weather maps & graphs card under Details): **Baro**
    (shaded sea-level pressure, isobars every 4 hPa, H/L centres), **Wind**
    (moving streaks; arrows with Reduce motion), **Sat** (Himawari-9 visible or
    infrared via NASA GIBS, Asia–Pacific) and **Rain** (RainViewer radar, last
    2 hours, within 3000 km of the place). Time slider and Play (forecast: 4
    days, 3-hourly, one Open-Meteo request for 513 points, cached for an hour);
    drag or scroll to move, pinch, ⌘-scroll or double-click to zoom; click a
    point for its values and a 24 h outlook, or load its full forecast. Land
    outlines: Natural Earth 1:50m (public domain).
  - **Temperature graph**, in a set with the pressure and UV history (History ›
    Pressure | UV | Temperature, or the card under Details): hourly temperature,
    feels-like and chance of rain for the coming week. It opens showing the
    whole week; drag or scroll to move, pinch, ⌘-scroll, double-click or the
    buttons to zoom, hover for values.
  - The 7-day list starts at today by the clock at the place, so an old saved
    forecast rolls over at midnight.
- Starred favorites page and chip strip, place search, private symptom log.
- Settings: units, thresholds and trend sensitivity, banner and notifications,
  100–200 % text size, all seven themes, chart patterns, reduce motion.
- Hover help: rest the pointer on almost anything for 3 seconds (values, chips,
  gauge, sparkline, hourly cards, 7-day columns, details, chart summary) for a
  short explanation. For example, the 7-day bar is a temperature range, not a
  trend: grey = the week's coldest-to-warmest span, coloured = that day's low to
  high, shaded cold to warm.
- Data: Open-Meteo first; keyless MET Norway Locationforecast fallback with the
  identifying User-Agent, `Expires`/`Last-Modified` handling and 30 min Nordic /
  3 h global minimum intervals; last forecast cached for offline use.

Differences from Android:

- **Notifications** use macOS notifications and run only while the app is open
  (it refreshes every 30 minutes, notifies once per new warning level and
  respects the 1-hour acknowledge).
- **No home-screen widget** (macOS widgets need a separate WidgetKit app).
- **No device location yet**: choose a place with search (as on Android when
  location permission is off).

Settings, places, the symptom log and caches are stored only in
`~/Library/Application Support/BaroWeather`. No account, ads or analytics.

## Build

Rust stable with both macOS targets, and Xcode Command Line Tools:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
./macos/build-mac.sh        # tests (mac + core), universal build, sign, .dmg → dist/macos/
./macos/screenshot.sh       # regenerate docs/screenshots/macos-dashboard.png (London sample)
```

Tests: `cd macos && cargo test` (parsing, evaluation through the shared core,
history bars/CSV); `cargo test -- --ignored` also checks the live services with
the London sample.

| Path | Purpose |
| --- | --- |
| `src/model.rs` | Open-Meteo / MET Norway parsing, evaluation via the core, pressure story |
| `src/net.rs` | HTTP, provider fallback and caching, history, geocoding |
| `src/store.rs` | Settings (Android defaults), places, symptom log, caches |
| `src/app.rs` | Window, dashboard, pages, banner, notifications |
| `src/draw.rs` | Canvas-drawn icons, gauge, sparkline, range bar |
| `src/history.rs` | Long-range histogram, statistics, CSV |
| `src/theme.rs` | The seven Android palettes |
