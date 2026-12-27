# BaroWeather verification record

Date: 2026-11-28 (v0.4.4 Android 15 / 16 KB compatibility fix added; earlier checks retained)

## Host checks

| Check | Result |
| --- | --- |
| `cargo test --offline` (core) | 15 passed, 0 failed |
| Rust static libraries | arm64, armv7, x86_64 built with NDK 27.2.12479018 |
| JNI `.so` files | 3 ABIs linked with NDK clang; all `LOAD` segments and RELRO end at 16 KB (`0x4000`) alignment |
| `zipalign -c -P 16 4` | Passed on the final signed APK |
| `aapt2 compile` / `link` | Passed, min SDK 21, target SDK 35 |
| `javac` / `d8` | Passed, single `classes.dex` |
| APK contents | `classes.dex` plus `lib/{arm64-v8a,armeabi-v7a,x86_64}/libbaroweather_core.so` |
| `apksigner verify` | v1 true, v2 true, v3 true |
| Build/version | v0.4.4, versionCode 7, output `dist\android\baroweather-0.4.4.apk` |
| APK size | 4,906,197 bytes (v0.4.3 was 4,906,198 bytes) |
| Final APK SHA-256 | `6470BA486BBBC1175E84A2DF3DB84460074D1CBEAF96C892766B982853D3648C` |
| Backup source ZIP SHA-256 | `B386BDBDF1641AC5FFF27854F28D9C72FD3507DBC917D259A18CFABE5891F58E` |

## Runtime checks

| Check | Result |
| --- | --- |
| `adb install -r` | Success |
| Launch via `monkey` | `MainActivity` in the foreground; no FATAL EXCEPTION or ANR |
| Live Open-Meteo data | Place, temperature, condition, hourly and daily rows populated |
| Pressure banner | Stable strip shown with live sea-level pressure |
| Tablet two-pane layout | Left pane `place_name` / `pressure_value`, right pane `hourly_container` / `daily_container` |
| Saved places | `SAVE CURRENT PLACE` added the current place; dashboard chip strip appeared after returning |
| Pressure story | Scrolling the left pane revealed `story_text` and `button_symptom_log` |
| Symptom log | Opened from the chart; note field and save button present |
| History chart | `histogram`, `chart_legend`, `button_export_png` and `button_export_csv` present |
| PNG export | `SHARE PNG` opened `android/com.android.internal.app.ChooserActivity`, proving cache + URI provider + share sheet work |
| Quiet alerts | `dumpsys jobscheduler` shows job `7301` for `com.baroweather.app/.PressureAlertJobService` with a roughly 6 h window |
| Widget | `dumpsys package` lists `com.baroweather.app/.BaroWeatherWidget` with its provider metadata |
| Widget/export provider | `dumpsys package` also lists `com.baroweather.app/.ExportFileProvider` |
| Logcat | No FATAL EXCEPTION, ANR or AndroidRuntime crash during the full flow |
| Installed version | `dumpsys package` reports versionName `0.4.4`, versionCode `7` after the final regression install |

## Earlier v0.2/v0.3 checks retained

| Check | Result |
| --- | --- |
| Long-range data | 92 past + 16 forecast days requested; test location returned 61 past + 15 forecast days (1,836 hourly points) |
| Histogram | 77 daily or 1,836 hourly bars, 7/30/all filters, tooltip and summary stats verified |
| Landscape layout | Phone and tablet landscape two-pane layouts; chart bounds `[362,36][1920,1128]` |
| High contrast light / 150% text | Tested and restored; no clipping or crash |
| Orientation setting | `Landscape only` and `Follow device` both applied correctly |
| Backups | `2026-11-27_v0.2_pre-horizontal`, `2026-11-27_v0.3_horizontal`, `2026-11-27_v0.3_pre-bonus` in the local backup area |

## v0.4 top-edge spacing check

| Check | Result |
| --- | --- |
| 24 h sparkline | Density-aware 16 dp top / 8 dp bottom clearance replaced the fixed 8 px padding; `layout_height` raised from 90 dp to 104 dp (measured bounds `[39,984][651,1128]`) |
| Sparkline top guide | Screenshot pixel check: warm high-threshold guide moved from row 20 to row 32 inside the card; accent line moved from row 74 to row 84 |
| Pressure gauge | Gauge geometry now reserves 20 dp top / 26 dp bottom and uses a 160 dp view height; screenshot pixel check: green arc starts at row 18 instead of row 0 |
| Long-range chart | Plot top moved from 34 dp to 42 dp and unit label from 20 dp to 24 dp, giving the landscape chart extra room above the bars |
| Visual rationale | Fixes the obscured top edges without touching pressure data or thresholds |

## v0.4.1 rain and reading checks

| Check | Result |
| --- | --- |
| Hero rain chip | Shows `rain 6% · 0.0 mm` from current-hour `precipitation_probability` + `precipitation` |
| Expanded hourly card | `hour_detail` shows `rain 6% · 0.0 mm`, gust and cloud after tap |
| Expanded daily row | Includes rain chance and projected mm alongside pressure and sun details |
| Details grid | New `Rain today` entry from daily `precipitation_sum` |
| Temperature at 110% | `temperature` bounds `[42,348][225,463]`, single-line `21°C` |
| Temperature at 125% | `temperature` bounds `[42,362][251,492]`, still single-line `21°C` |
| Text-scale options | Dropdown verified: System, 100%, 110%, 125%, 150%, 175%, 200% |
| Theme options | Dropdown verified all seven themes; Matrix green applied with black background pixel `(0,0,0)` and surface `(0,18,10)` |
| Theme/font/orientation | Restored to Dark, System text size and Follow device after checks |

## v0.4.2 starred-favorites checks

| Check | Result |
| --- | --- |
| Toolbar shortcut | Star button opens `FavoritesActivity`; page title, hint and one starred row shown |
| Existing favorite | `favorite_name` showed the saved test place and coordinates; exact values redacted for privacy |
| Open a favorite | Tapping the row's location button returned to `MainActivity` with the redacted test place name and refreshed the dashboard |
| Add from search | `ADD FROM SEARCH` opened the geocoder, a second local place resolved, and the chosen result was added as a second starred row |
| Unstar/remove | Removing the newly added row restored the single original favorite; the dashboard chip strip also follows the star flag |
| Screenshot | A favorites screenshot was captured during testing but has been removed from `docs\screenshots` and unlinked from README because it exposed a suburb name |
| Logcat | No FATAL EXCEPTION or ANR during page open, favorite selection, search add or remove |

## v0.4.3 keyless fallback checks

| Check | Result |
| --- | --- |
| `cargo test --offline` (core) | Re-run: 15 passed, 0 failed |
| Live MET Norway sample | `compact` endpoint returned `air_pressure_at_sea_level` 1012.8 hPa with `Expires` and `Last-Modified` headers |
| `adb install -r` | v0.4.3 installed; `versionName=0.4.3`, `versionCode=6` |
| Normal Open-Meteo path | Details `Data source` = `Open-Meteo`; footer `Open-Meteo · informational, not medical advice`; surface pressure `998 hPa`; no `OFFLINE DATA` |
| Forced fallback path | `am start ... -e forceProvider met-no`; Details `Data source` = `MET Norway`; footer `Data from MET Norway · forecast only · informational, not medical advice` |
| Fallback surface pressure | Shows `—` instead of `NaN hPa` when MET Norway does not supply surface pressure |
| Fallback cadence | Hourly Nordic / coarser 6-hourly samples normalised to an hourly grid; 24 h and next-12-hour windows remain window-correct |
| Fallback cache state | Reused MET Norway response showed `Updated 09:21 · OFFLINE DATA`; cached raw JSON reparsed with the final provider label |
| Past-trend limitation | MET Norway has no past samples, so 3 h/12 h past-trend chips read `+0.0 hPa`; current and incoming forecast warnings remain active |
| Logcat | No FATAL EXCEPTION, `ANR in com.baroweather.app` or AndroidRuntime crash during either provider path |
| No secret | No API key or token in source, resources or APK; only an identifying User-Agent is sent |

## v0.4.4 Android 15 / 16 KB compatibility checks

| Check | Result |
| --- | --- |
| Reported compatibility issue | Android API 15 (Android 15) with a 16 KB-capable kernel; no direct logcat was available |
| Root cause | v0.4.3 `.so` files had `PT_LOAD` alignment `0x1000` (4 KB); Android 15 devices with 16 KB pages can crash while loading such native libraries, causing the immediate app restart loop |
| Fix | `build-native.ps1` now links with `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384` and asserts every `LOAD` line is `0x4000` aligned |
| ELF verification | `llvm-readelf -l -W` shows `0x4000` `LOAD` alignment for arm64, armv7 and x86_64; `GNU_RELRO` end addresses are 16 KB aligned |
| APK packaging | `build-apk.ps1` now runs `zipalign -f -P 16 4`; `zipalign -c -P 16 4` passes on the signed APK |
| Java fallback | Retained unchanged for unsupported ABIs or any native-load failure |
| `cargo test --offline` (core) | Re-run after the change: 15 passed, 0 failed |
| Regression smoke test | Final v0.4.4 installed; `versionName=0.4.4`, `versionCode=7`; `MainActivity` stayed in the foreground with no FATAL EXCEPTION, ANR or `dlopen` error |
| Not directly verified | The reported configuration was unavailable for a direct install; the fix is verified by ELF/APK alignment checks and local regression checks |

## v0.4.5 Android 16 start-up fix

| Check | Result |
| --- | --- |
| Reported issue | App did not work on an Android 16 tablet (4 KB pages) |
| Root cause | Logcat: `SecurityException: android.permission.ACCESS_NETWORK_STATE required for jobs with a connectivity constraint` thrown by `PressureAlertScheduler.sync()` from `MainActivity.onCreate`, so the app closed at once on every launch |
| Fix | `ACCESS_NETWORK_STATE` added to the manifest; `JobScheduler.schedule()` wrapped so a refusal can never stop the app opening |
| Device test | v0.4.5 (versionCode 8) installed over v0.4.3 on that tablet; process stays running, no FATAL EXCEPTION; `dumpsys jobscheduler` lists job 7301 `PressureAlertJobService` |
| APK | `dist\android\baroweather-0.4.5.apk`, SHA-256 `7d45a031059628dd04e240711d19bc55f2e3d182e5d33f82acb7bb95263d4041`, same signing key as earlier releases |

## Publication checks

| Check | Result |
| --- | --- |
| Final backup | `2026-11-28_v0.4.4_16kb-compat` with source ZIP, signed APK and `SHA256.txt` record |
| Local signing keystore | `android\debug.jks` excluded by `.gitignore`; not pushed |
| Push | Source, docs and signed v0.4.4 APK pushed to `main` |
| GitHub Release | `v0.4.4` created with `baroweather-0.4.4.apk` attached as a release asset, digest verified as `sha256:6470ba486bbb1175e84a2df3db84460074d1cbeaf96c892766b982853d3648c` |

## Notes

- The app default place remains London, United Kingdom. Saved-place checks used
  a local test place as a chip; the exact name is redacted for privacy.
- No thresholds, theme, font scale or orientation preference was left changed.
- Quiet notifications remain enabled by default; the banner Ack suppression and
  12 h dedupe are documented in `PRESSURE_ALERTS.md`.
- All weather/pressure guidance is informational, not medical advice.

## macOS version (0.4.4)

- `macos/` is a separate Rust crate that depends on `core/` unchanged; the
  Android sources, build scripts and APKs were not modified.
- `cargo test` in `macos/`: Open-Meteo and MET Norway parsing (6-hourly
  samples interpolated to hourly, m/s → km/h, symbol → WMO mapping), the
  dashboard evaluation through the shared `assess` (current, 3 h, 12 h,
  next-12-h window, low-now case and story wording), history bars (hourly,
  daily averages, past/forecast split), statistics and CSV. `core/` tests still pass.
- Live check (`cargo test -- --ignored`, London sample): Open-Meteo forecast,
  MET Norway fallback (second call served from the policy cache), 92+16-day
  history and geocoding all succeed.
- Visual checks from the app's own window capture: dashboard (dark), red
  low-pressure banner with forced 1020 hPa threshold (light theme), history
  page with hatch patterns; every UI glyph is present in the bundled fonts.
- `macos/build-mac.sh` produces a universal (x86_64 + arm64), ad-hoc signed
  `BaroWeather.app`, packed as a .dmg in `dist/macos/`. Build paths are
  remapped (`--remap-path-prefix`), so the binary holds no local folder or
  user names.


### macOS 0.4.5 day/date fix

| Check | Result |
| --- | --- |
| Issue | The forecast is requested with `past_days=1`, so the first daily entry is yesterday. The Mac app labelled it "Today", so every 7-day row was one day behind, the last forecast day was cut off, and the headline H / L, sunrise/sunset and "Rain today" showed yesterday's values |
| Fix | Today is found by the date of the current reading (as Android's `findDay`); the 7-day list starts there and shows seven days; the range-bar scale uses only the shown days |
| Test | `today_skips_the_past_day` (yesterday + today + tomorrow sample); live London check: rows and H / L match Open-Meteo's daily values for each date |

### Desktop 0.4.6 UV index (macOS and Windows)

| Check | Result |
| --- | --- |
| Data | History request adds `uv_index` to the same 92 + 16 day Open-Meteo series; missing values are kept as gaps (NaN), never as 0 |
| Tests | `series_finds_now` (UV column present/absent/null), `uv_daily_bars_show_the_peak` (daily bar = day's peak, hourly bars, UV CSV) |
| Visual | Dashboard UV card (level, advice, peak, UV 3+ window, hourly bars) and UV history (daily peaks, WHO colours, 3/6/8/11 guides, forecast faded) checked from the app's own window capture with live data |
| Windows | Same source change; built and tested by GitHub Actions |

### Desktop 0.4.7 place date and time

| Check | Result |
| --- | --- |
| Data | Open-Meteo `utc_offset_seconds` (the place's offset); MET Norway fallback uses the computer's offset |
| Test | `place_time_uses_the_place_offset` (UTC+0, UTC+1 rolling into the next day, UTC-5, UTC label) |
| Visual | London and New York checked against UTC: each shows its own local date and time; the line updates every minute |


### Windows 0.5.1 catches up with Android

| Check | Result |
| --- | --- |
| Change | The macOS 0.5.0 modules (`extras`, `maps`, `mapgrid`, `tempgraph`) carried over; Windows notifications, storage folder and renderer chain unchanged |
| Tests | 18 offline, 2 live-service and 15 shared-core tests pass on Windows 11 |
| Visual | Dashboard, the four maps, temperature graph and settings checked from the app's own window capture with live data (Sydney sample); Direct3D 12 GPU, Direct3D 12 software and OpenGL all draw |

### 0.5.2 maps fill the view (Android and Windows)

| Check | Result |
| --- | --- |
| Change | Forecast points are loaded for the visible map (2.5° around the place and when zoomed in, 5° elsewhere) and kept for an hour; satellite pictures are fetched in latitude/longitude, which removes the empty strip beside the date line; Rain unchanged |
| Tests | Windows: 22 offline tests, including views over the date line and the widest zoom. Android: the same view checks and a live download run on a desktop Java |
| Visual | Windows: Baro, Wind, Sat and Rain from the start view, zoomed out and over Europe; the one-minute service pause continues by itself. Android: not yet run on a device |
