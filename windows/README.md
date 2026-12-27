# BaroWeather for Windows

A native Windows version of BaroWeather that lives alongside the Android and
macOS apps in this repository. It is the macOS app's code with the
platform-specific parts swapped out, and it uses the **same Rust core**
(`../core`, unchanged) for the pressure warnings, 3 h / 12 h trend rules,
hysteresis, unit conversion and WMO weather-code text. The Windows, Mac and
Android apps therefore always reach the same verdict. The interface is drawn by
the app itself (egui), so it looks the same as on the Mac.

![BaroWeather on Windows](../docs/screenshots/windows-dashboard.png)

*Dashboard with the default sample location (London).*

## Download

`BaroWeather-0.5.2-windows-x64.zip` on the
[Releases](https://github.com/criterball/BaroWeather/releases) page holds a
**portable single .exe** for 64-bit Windows 10 or 11. There is nothing to
install: unzip it anywhere and double-click `BaroWeather.exe`. It is not code-signed, so the first time
SmartScreen may say "Windows protected your PC". Click **More info**, then
**Run anyway**.

## Graphics

The app opens on any Windows 10/11 PC, even without a graphics driver. It tries
these renderers in order and uses the first one that works. The window looks the
same with each one.

1. **Direct3D 12 on the graphics card** (the normal case).
2. **Direct3D 12 in software** (WARP, the "Microsoft Basic Render Driver" that
   is part of Windows). Used on PCs without a GPU driver, in virtual machines
   and over Remote Desktop. It is slower, but fine for this app.
3. **OpenGL**, as a last resort.

Settings › About shows which renderer is in use. To force one (for testing),
set `BAROWEATHER_RENDERER` to `gpu`, `warp` or `gl` before starting the app.

## What it has

Everything the macOS version has (see [`../macos/README.md`](../macos/README.md)):
the warning banner, hero card with the place's date and time, pressure card with gauge and sparkline, pressure
story, UV index card, 24-hour strip, 7-day list, details grid, long-range
pressure and UV history with statistics and PNG/CSV export, favorites, place search, private symptom log,
all settings and seven themes, 3-second hover help, and Open-Meteo with the
MET Norway fallback and offline cache.

Since 0.5.1 also everything Android 0.5.0 added: the rain-soon note, Bureau of
Meteorology warnings (Australia), air quality and moon in Details, weather maps
(Baro, Wind, Sat, Rain, with a time slider and Play) and the temperature graph.
In the maps and the graph, drag or scroll to move, and pinch, Ctrl+scroll or
double-click to zoom.
Since 0.5.2 Baro, Wind and Sat load the whole visible map, wherever you move it.

Differences from Android (the same as on the Mac):

- **Notifications** are standard Windows notifications. They run only while the
  app is open: it refreshes every 30 minutes, notifies once per new warning
  level and respects the 1-hour acknowledge. While a notification is shown, a
  BaroWeather icon appears in the system tray, and it goes away when the app
  closes.
- **No widget.**
- **No device location yet**: choose a place with search.

Settings, places, the symptom log and caches are stored only in
`%APPDATA%\BaroWeather`. To remove everything, delete that folder and the
.exe. No account, ads or analytics.

## Build

Rust stable for Windows: either the MSVC toolchain (Visual Studio Build Tools)
or the GNU toolchain (MinGW-w64 with `windres` on `PATH`).

```powershell
.\windows\build-win.ps1      # tests (windows + core), release build → dist/windows/
.\windows\screenshot.ps1     # regenerate docs/screenshots/windows-dashboard.png (London sample)
```

Tests: `cd windows; cargo test` (parsing, evaluation through the shared core,
history bars/CSV). `cargo test -- --ignored` also checks the live services with
the London sample.

| Path | Purpose |
| --- | --- |
| `src/model.rs` | Open-Meteo / MET Norway parsing, evaluation via the core, pressure story |
| `src/net.rs` | HTTP, provider fallback and caching, history, geocoding |
| `src/store.rs` | Settings (Android defaults), places, symptom log, caches (`%APPDATA%`) |
| `src/app.rs` | Window, dashboard, pages, banner, notifications |
| `src/main.rs` | Window, renderer chain (Direct3D 12 GPU → WARP software → OpenGL) |
| `src/winnotify.rs` | Windows notifications (tray balloon / toast), error dialog |
| `src/draw.rs` | Canvas-drawn icons, gauge, sparkline, range bar |
| `src/history.rs` | Long-range histogram, statistics, CSV |
| `src/extras.rs` | Rain soon, official warnings, air quality, moon |
| `src/maps.rs`, `src/mapgrid.rs` | Weather maps, forecast grid, land outlines |
| `src/tempgraph.rs` | Temperature graph |
| `src/theme.rs` | The seven Android palettes |
| `build.rs`, `assets/app.rc`, `assets/app.ico` | Exe icon and version info |

## Built by GitHub Actions

`.github/workflows/windows.yml` runs `build-win.ps1` (Windows and core tests,
release build with local paths stripped) on GitHub's Windows runner and zips
the result. Every push that changes `windows/` or `core/` keeps the zip as a
run artifact; running the workflow by hand with a tag (e.g. `v0.4.7`) attaches
the zip to that release.
