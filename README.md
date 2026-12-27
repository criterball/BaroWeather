# BaroWeather

A detailed, pressure-first weather app for Android, designed for small phones and
tablets. Its distinguishing feature is an expanded barometric-pressure warning
system: low, falling, and very high pressure are called out in a red banner at
the top of the screen so pressure-sensitive users can take precautions.

![BaroWeather dashboard](docs/screenshots/home-dashboard.png)

*Dashboard view with a sample location.*

## Status

Design pass: **complete**. v0.1–v0.3 code and APKs: **complete and verified**.
v0.4.0 bonus set, v0.4.1 reading/rain refinements, v0.4.2 favorites page,
v0.4.3 keyless MET Norway fallback, v0.4.4 Android 15/16 KB compatibility and
v0.4.5 Android 16 start-up fix:
**complete and verified**.

- v0.2 added the long-range pressure histogram and reading/visibility settings.
- v0.3 added full landscape layouts and an explicit orientation setting.
- v0.4 adds the pressure story, symptom log, quiet incoming-pressure alerts,
  home-screen widget, saved places, colour-blind-safe chart patterns, reduce-motion
  control, and PNG/CSV history export.
- v0.4.1 adds rain chance and millimetres in expanded forecast rows, a 110% text
  scale, three new high-contrast themes, and single-line large temperature text.
- v0.4.2 adds a dedicated starred-favorites page with search, current-place
  starring, open and remove actions, plus a toolbar shortcut.
- v0.4.3 adds a keyless MET Norway Locationforecast fallback for current and
  hourly forecast pressure when Open-Meteo is unavailable, with source display
  and provider-aware caching.
- v0.4.4 rebuilds the native core with 16 KB ELF and APK alignment so the app
  loads correctly on Android 15 devices that use 16 KB memory pages.
- v0.4.5 fixes a crash on opening under Android 16: the background pressure
  check needs the `ACCESS_NETWORK_STATE` permission there, and scheduling it can
  no longer stop the app from starting.

See `VERIFICATION.md` for the build and verification results.

**macOS version:** a native Mac app (Apple Silicon + Intel) now lives in
`macos/`, sharing the same Rust core. Download
`dist/macos/BaroWeather-0.5.0-macos-universal.dmg` (also attached to the
GitHub release); details in
[`macos/README.md`](macos/README.md).

**Windows version:** a portable Windows app (64-bit Windows 10/11, no install,
works even without a graphics driver) lives in `windows/`. It looks the same as the Mac app and uses the same Rust
core. Download `BaroWeather-0.5.2-windows-x64.zip` from the v0.5.2 release (built by
GitHub Actions, `.github/workflows/windows.yml`); details in
[`windows/README.md`](windows/README.md).

**Desktop 0.4.6 (macOS and Windows):** a UV index card under the pressure card
(UV now, WHO level and advice, today's peak and UV 3+ hours, hourly bars) and a
Pressure / UV switch on the history page (hourly or daily-peak bars over 7, 30
or all days). 0.4.7 adds the full date and time at the place under its name.
Android 0.4.8 brought the same UV card and history to Android.

**macOS 0.5.0:** catches up with Android 0.5.0: weather maps (Baro, Wind, Sat,
Rain with time slider and Play), rain-soon note, Bureau of Meteorology warnings
in Australia, air quality, moon, the temperature graph, and the 7-day list
rolling over at midnight.

**Windows 0.5.1:** the same additions as macOS 0.5.0, so the Windows app matches
Android 0.5.1.

**0.5.2 (Android and Windows):** the Baro, Wind and Sat maps fill the whole visible
map, also after moving or zooming (before, only a box around the place). Rain is
unchanged. The free forecast service allows about 600 points a minute, so a very
large view may finish loading after a one-minute pause.

**Android 0.5.0:** weather maps and more, without changing the main screen
layout. A new **Weather maps** row under Details opens:

- **Baro**: forecast sea-level pressure with isobars every 4 hPa and H / L
  centres, 4 days ahead in 3-hour steps, with a time slider and play button.
- **Wind**: moving wind streaks over wind-speed colours (arrows when
  reduce-motion is on).
- **Sat**: the Himawari-9 satellite picture (infrared day and night, or
  visible light by day), last 3 hours.
- **Rain**: rain radar for the last 2 hours, within 3000 km of the place.
- **Temp**: an hourly temperature, feels-like and rain-chance graph; drag to
  scroll, pinch or double-tap to zoom.

Pinch to zoom the maps; tap a point for its values and a 24-hour outlook, and
"Show forecast here" to load that spot. The top bar now also shows **rain
starting soon** (15-minute forecast) and, in Australia, **Bureau of Meteorology
warnings** for the state (tap for the list). Details gains **Air quality**
(PM2.5, Australian categories) and **Moon** (phase, rise and set). 0.4.9 made
the 7-day forecast start at today; 0.4.10 keeps every screen clear of the status
bar and navigation keys on Android 15 and later.

## Highlights

- **Pressure first.** Sea-level pressure, trend, gauge, sparkline and warning
  banner lead the dashboard; surface pressure is secondary.
- **Plain-language pressure story.** A short card explains the last 24 h, the
  next 12 h and what the current alert means.
- **Private symptom log.** Add optional notes tied to the current pressure
  reading; entries appear as warm dots on the history chart and in CSV exports.
- **Quiet alerts.** An optional platform notification checks forecast pressure
  every six hours, deduplicates by alert level and respects the 1-hour banner Ack.
- **Home-screen widget.** Shows the cached sea-level pressure, place and warning
  colour strip; tapping it opens the app.
- **Multiple saved places.** Search or device locations can be saved and switched
  from a horizontal chip strip, including the tablet left rail.
- **Starred favorites page.** A full page reached from the toolbar star lists only
  starred places; add the current place, search for another, open one instantly,
  or unstar it with the remove button.
- **Rain detail.** Chance of rain (%) and expected amount (mm) in the hero chip,
  hourly/daily rows and expanded details, plus a `Rain today` details entry.
- **Accessible history.** Optional diagonal/horizontal/vertical hatch patterns,
  a reduce-motion switch, 100–200% text scale, seven themes and TalkBack labels.
- **Shareable history.** Export the visible chart as PNG or the full pressure
  series and symptom annotations as CSV using platform sharing only.
- **Offline-friendly.** The last forecast and long-range series are cached; the
  app shows an `OFFLINE DATA` chip when it cannot refresh.
- **Keyless provider fallback.** Open-Meteo stays primary. If it fails, the
  foreground dashboard can use MET Norway's keyless `air_pressure_at_sea_level`
  forecast. Coarser 6-hourly feeds are interpolated to an hourly grid for the
  3 h/12 h rules; past-trend and 92-day history remain Open-Meteo-only. The
  source is labelled in Details, surface pressure shows `—` when unavailable,
  and no API key or secret is embedded in the APK.

## Design decisions

- **Cross-platform logic in Rust.** The pressure assessment, trend detection,
  unit conversion and WMO weather-code mapping live in `core/`. They are tested
  on Windows and exposed to Android through a small JNI bridge.
- **Android UI in Java with platform APIs only.** No Gradle, no Play Services,
  no ad/analytics SDKs, no third-party jars. Notifications, widgets, export URI
  sharing and background jobs all use Android platform APIs.
- **Java fallback.** A Java implementation of the same pressure rules runs when
  the native `.so` is unavailable, so the APK still works on unsupported ABIs.
- **Primary data source: Open-Meteo Forecast API.** No API key is required for
  non-commercial use. The app requests current conditions, hourly pressure,
  hourly/daily forecast and geocoding over HTTPS. The long-range chart asks for
  up to 92 past days and 16 forecast days, then caches the response.
- **Fallback data source: MET Norway Locationforecast 2.0.** Used only for the
  foreground dashboard when Open-Meteo fails. It supplies current and hourly
  sea-level pressure (`air_pressure_at_sea_level`, hPa), is keyless, and is used
  with an identifying User-Agent and provider-aware caching. It has no past
  samples, no 92-day archive and no native place search, so Open-Meteo remains
  primary for history, trends and geocoding. Background notification checks stay
  Open-Meteo-only while the app is inactive.
- **Minimum Android:** API 21 (Android 5.0). Target/build: API 35. The native
  library is built for arm64, armv7 and x86_64 with 16 KB ELF alignment, so it
  also works on Android 15 devices using 16 KB memory pages. The Java fallback
  covers any missing ABI or native-load failure.

## Pressure warnings

See `PRESSURE_ALERTS.md`. Defaults:

- Low current pressure: `< 1005 hPa` sea-level pressure.
- Very high current pressure: `> 1030 hPa`.
- Incoming low: forecast low in the next 12 h below the low threshold, or a
  fall of `>= 4 hPa` in 12 h / `>= 2 hPa` in 3 h.
- Incoming high: forecast high above the high threshold, or a rise of the same
  magnitude.
- Thresholds and trend sensitivity are user-configurable.
- The banner is **red** for both incoming and present low/high pressure.

This is informational, not medical advice.

## GUI design

See `DESIGN_GUI.md` for the full layout, palette, widget inventory and
phone/tablet variants.

Tap the pressure gauge or the large pressure value to open the long-range
histogram. It shows hourly or daily bars, 7/30/all-day windows, threshold guides,
a tap tooltip, and min/max/average/change/forecast statistics. Optional hatch
patterns make the three pressure bands distinguishable without relying on colour.
It has a wide, labelled landscape layout with extra top clearance. The dashboard
also has dedicated phone-landscape and tablet-landscape two-pane layouts.
Settings include `Follow device`, `Portrait only` or `Landscape only`, 100/110/
125/150/175/200% text scaling, seven themes (Dark, Light, two high-contrast
themes, plus Blue, Navy and Matrix green high contrast), chart patterns and a
reduce-motion switch. The large temperature auto-fits on one line even at high
text scales.

## Project folders

| Path | Purpose |
| --- | --- |
| `core/` | Rust cross-platform pressure/weather logic and tests |
| `android/` | AndroidManifest, Java UI, resources, JNI bridge, build scripts |
| `dist/android/` | Built APK |
| `macos/` | macOS app (Rust + egui) using the same `core/`; build scripts |
| `dist/macos/` | Universal macOS app (.dmg) |
| `windows/` | Windows app (Rust + egui) using the same `core/`; build scripts |
| `.github/workflows/windows.yml` | Builds the portable Windows zip on GitHub |
| `reports/` | Data-source notes |
| Root docs | `DESIGN_GUI.md`, `PRESSURE_ALERTS.md`, `FEATURE_BACKLOG.md`, `VERIFICATION.md`, `goals.txt` |

## Build and install

Build everything from the local toolchain (no Gradle and no network fetch of
dependencies):

```powershell
$env:ANDROID_TOOLS_DIR = '<local tools folder>'
$env:ANDROID_BUILD_TOOLS = '<local SDK build-tools folder>'
$env:ANDROID_PLATFORM = '<local SDK platform folder>'
$env:ANDROID_NDK_HOME = '<local NDK folder>'

& '.\android\build-native.ps1'
& '.\android\build-apk.ps1'
```

Output: `dist\android\baroweather-0.4.5.apk` (versionCode 8). Earlier signed
APKs are retained locally for the backup record. The build script verifies
16 KB `.so` alignment and applies `zipalign -P 16`. The local signing keystore
`android\debug.jks` is deliberately excluded from the public repository.

The keyless MET Norway pressure fallback is included in v0.4.3; v0.4.4 adds the
Android 15 / 16 KB page-size compatibility fix. Deferred to a later release: a
full multi-provider replacement with comparable 92-day archive and geocoding,
plus localisation into Spanish, French, German and Polish. Those are listed at
the end of `FEATURE_BACKLOG.md`.

## Credits

- Android app, Rust core and the original repository: built with
  [opencode](https://opencode.ai) using the Big Pickle model.
- macOS version (`macos/`): built with Claude Code, reusing the same Rust core.
- Windows version (`windows/`): built with Claude Code from the macOS version,
  reusing the same Rust core.
- Android 0.4.9 and later (maps, rain soon, warnings, air quality, moon, temperature
  graph): built with Claude Code.
- Weather data: [Open-Meteo](https://open-meteo.com) forecast and air-quality APIs
  (CC BY 4.0) and [MET Norway](https://api.met.no) Locationforecast and Sunrise
  (CC BY 4.0).
- Satellite pictures: Himawari-9 (JMA) via [NASA GIBS](https://earthdata.nasa.gov/gibs).
- Rain radar: [RainViewer](https://www.rainviewer.com).
- Warnings: Bureau of Meteorology public warning feeds, © Commonwealth of Australia;
  each device reads its state's feed for personal use and links to the Bureau's pages.
- Map outlines: [Natural Earth](https://www.naturalearthdata.com) 1:50m land (public domain).

