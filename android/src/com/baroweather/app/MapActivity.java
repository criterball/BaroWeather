package com.baroweather.app;

import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Rect;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.SeekBar;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Date;
import java.util.List;
import java.util.Locale;
import java.util.TimeZone;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Weather maps: forecast pressure (isobars, highs and lows), wind, cloud,
 * the Himawari satellite picture and rain radar, with a time slider and
 * a play button.
 */
public final class MapActivity extends BaseActivity implements WeatherMapView.Listener {
    public static final String EXTRA_MODE = "mode";

    private static final String[] TAB_NAMES = {"Baro", "Wind", "Sat", "Rain"};
    private static final int[] TAB_MODES = {WeatherMapView.MODE_BARO, WeatherMapView.MODE_WIND,
            WeatherMapView.MODE_SAT, WeatherMapView.MODE_RAIN};

    private final ExecutorService gridExec = Executors.newSingleThreadExecutor();
    private final ExecutorService imageExec = Executors.newFixedThreadPool(3);
    /** Radar frames one at a time (newest first); each frame fetches its tiles in parallel. */
    private final ExecutorService radarExec = Executors.newSingleThreadExecutor();
    private final ExecutorService tileExec = Executors.newFixedThreadPool(8);
    /** Downloaded radar tiles (PNG bytes), so panning and zooming back reuse them. */
    private final java.util.Map<String, byte[]> tileCache =
            java.util.Collections.synchronizedMap(new java.util.LinkedHashMap<String, byte[]>(64, 0.75f, true) {
                @Override
                protected boolean removeEldestEntry(java.util.Map.Entry<String, byte[]> eldest) {
                    return size() > 600;
                }
            });
    /** Radar is only loaded within this distance of the place. */
    private static final double RADAR_RADIUS_KM = 3000;
    private final Handler ui = new Handler(Looper.getMainLooper());

    private SettingsStore store;
    private WeatherMapView map;
    private SeekBar seek;
    private TextView timeLabel;
    private TextView playButton;
    private TextView sourceLabel;
    private TextView variantChip;
    private View statusBox;
    private TextView statusText;
    private View infoBox;
    private TextView infoText;
    private final List<TextView> tabs = new ArrayList<>();

    private int mode;
    private int utcOffset;
    private double placeLat;
    private double placeLon;
    private boolean playing;
    private double gridTime;
    private int imageFrame;
    /** Forecast points downloaded so far; null until the saved ones have been read. */
    private MapStore gridStore;
    private boolean gridLoading;
    /** Do not ask the forecast service before this time (its limit, or a failed download). */
    private long gridWaitUntil;
    private String gridError;
    private double tapLat = Double.NaN;
    private double tapLon = Double.NaN;
    private boolean satVisible;
    private boolean destroyed;

    // Satellite and radar frames for the current view.
    private long[] imageTimes = new long[0];
    private WeatherMapView.Overlay[] imageFrames = new WeatherMapView.Overlay[0];
    private volatile int imageGeneration;
    private String radarHost;
    private String[] radarPaths;

    private final Runnable playTick = new Runnable() {
        @Override
        public void run() {
            if (!playing || destroyed) {
                return;
            }
            if (isGridMode()) {
                MapGrid g = map.getGrid();
                if (g != null && g.frames() > 1) {
                    gridTime += 0.08;
                    if (gridTime > g.frames() - 1) {
                        gridTime = 0;
                    }
                    applyGridTime(true);
                }
                ui.postDelayed(this, 80);
            } else {
                if (imageTimes.length > 1) {
                    int next = imageFrame;
                    for (int i = 0; i < imageTimes.length; i++) {
                        next = (next + 1) % imageTimes.length;
                        if (imageFrames[next] != null) break;
                    }
                    imageFrame = next;
                    applyImageFrame(true);
                }
                ui.postDelayed(this, 650);
            }
        }
    };

    private final Runnable loadMissing = new Runnable() {
        @Override
        public void run() {
            loadGrid();
        }
    };

    private final Runnable reloadImages = new Runnable() {
        @Override
        public void run() {
            loadImagery();
        }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_map);
        store = new SettingsStore(this);
        placeLat = store.getLat();
        placeLon = store.getLon();
        utcOffset = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 1000;
        try {
            String cached = store.getCacheJson();
            if (cached != null && cached.length() > 0) {
                WeatherData w = WeatherRepository.parse(cached);
                if (w.utcOffsetSeconds != null) {
                    utcOffset = w.utcOffsetSeconds;
                }
            }
        } catch (Exception ignored) {
            // Device time zone is a fine fallback.
        }
        int localHour = (int) (((System.currentTimeMillis() / 1000 + utcOffset) / 3600) % 24);
        satVisible = localHour >= 8 && localHour <= 17;

        map = findViewById(R.id.map_view);
        seek = findViewById(R.id.map_seek);
        timeLabel = findViewById(R.id.map_time);
        playButton = findViewById(R.id.map_play);
        sourceLabel = findViewById(R.id.map_source);
        variantChip = findViewById(R.id.map_variant);
        statusBox = findViewById(R.id.map_status_box);
        statusText = findViewById(R.id.map_status);
        infoBox = findViewById(R.id.map_info);
        infoText = findViewById(R.id.map_info_text);
        ((TextView) findViewById(R.id.map_title)).setText(
                getString(R.string.maps_title) + " · " + shortPlace(store.getPlaceName()));

        map.setListener(this);
        map.setPlace(placeLat, placeLon);
        map.setWindUnit(store.getWindUnit());
        map.setReduceMotion(store.getReduceMotion());

        findViewById(R.id.map_back).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                finish();
            }
        });
        findViewById(R.id.map_info_close).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                hideInfo();
            }
        });
        findViewById(R.id.map_info_open).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                openForecastHere();
            }
        });
        playButton.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                setPlaying(!playing);
            }
        });
        variantChip.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                satVisible = !satVisible;
                updateVariantChip();
                imageFrames = new WeatherMapView.Overlay[imageTimes.length];
                map.setOverlays(null, 1f, satLabel());
                loadImagery();
            }
        });
        seek.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override
            public void onProgressChanged(SeekBar bar, int progress, boolean fromUser) {
                if (!fromUser) return;
                if (isGridMode()) {
                    gridTime = progress / 10.0;
                    applyGridTime(false);
                } else {
                    imageFrame = progress;
                    applyImageFrame(false);
                }
            }

            @Override
            public void onStartTrackingTouch(SeekBar bar) {
                setPlaying(false);
            }

            @Override
            public void onStopTrackingTouch(SeekBar bar) {
            }
        });

        LinearLayout tabRow = findViewById(R.id.map_tabs);
        float d = getResources().getDisplayMetrics().density;
        for (int i = 0; i < TAB_NAMES.length; i++) {
            final int m = TAB_MODES[i];
            TextView tab = new TextView(this);
            tab.setText(TAB_NAMES[i]);
            tab.setTextSize(14);
            tab.setGravity(android.view.Gravity.CENTER);
            tab.setMinWidth((int) (64 * d));
            tab.setPadding((int) (14 * d), (int) (8 * d), (int) (14 * d), (int) (8 * d));
            tab.setBackgroundResource(R.drawable.bg_chip);
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
            lp.rightMargin = (int) (8 * d);
            tab.setLayoutParams(lp);
            tab.setOnClickListener(new View.OnClickListener() {
                @Override
                public void onClick(View v) {
                    selectMode(m);
                }
            });
            tabRow.addView(tab);
            tabs.add(tab);
        }

        int startMode = getIntent().getIntExtra(EXTRA_MODE, WeatherMapView.MODE_BARO);
        if (startMode == WeatherMapView.MODE_SKY) startMode = WeatherMapView.MODE_SAT;
        selectMode(startMode);
        gridExec.execute(new Runnable() {
            @Override
            public void run() {
                final MapStore saved = MapGrid.loadCache(MapActivity.this);
                ui.post(new Runnable() {
                    @Override
                    public void run() {
                        if (destroyed) return;
                        gridStore = saved;
                        updateGrid();
                        loadGrid();
                    }
                });
            }
        });
    }

    @Override
    protected void onPause() {
        super.onPause();
        setPlaying(false);
    }

    @Override
    protected void onDestroy() {
        destroyed = true;
        ui.removeCallbacksAndMessages(null);
        gridExec.shutdownNow();
        imageExec.shutdownNow();
        radarExec.shutdownNow();
        tileExec.shutdownNow();
        super.onDestroy();
    }

    private static String shortPlace(String name) {
        if (name == null) return "";
        int comma = name.indexOf(',');
        return comma > 0 ? name.substring(0, comma) : name;
    }

    private boolean isGridMode() {
        return mode == WeatherMapView.MODE_BARO || mode == WeatherMapView.MODE_WIND;
    }

    // ---- modes -----------------------------------------------------------

    private void selectMode(int newMode) {
        setPlaying(false);
        mode = newMode;
        ThemeColors c = new ThemeColors(this);
        for (int i = 0; i < tabs.size(); i++) {
            TextView t = tabs.get(i);
            boolean on = TAB_MODES[i] == newMode;
            t.setTextColor(on ? c.background : c.textPrimary);
            t.getBackground().mutate().setTint(on ? c.accent : c.surfaceRaised);
            t.setTypeface(null, on ? android.graphics.Typeface.BOLD : android.graphics.Typeface.NORMAL);
        }
        map.setMode(newMode);
        map.setOverlays(null, 1f, "");
        imageGeneration++;
        variantChip.setVisibility(newMode == WeatherMapView.MODE_SAT ? View.VISIBLE : View.GONE);
        switch (newMode) {
            case WeatherMapView.MODE_SAT:
                sourceLabel.setText("Satellite: Himawari-9 (JMA) via NASA GIBS · about 1 h behind");
                updateVariantChip();
                startImagery();
                break;
            case WeatherMapView.MODE_RAIN:
                sourceLabel.setText("Radar: RainViewer · last 2 hours · within 3000 km of the place");
                startImagery();
                break;
            default:
                sourceLabel.setText("Forecast: Open-Meteo · 4 days, 3-hourly · tap the map for values");
                hideStatus();
                setupGridTimeline();
                updateGrid();
                loadGrid();
                break;
        }
        if (!Double.isNaN(tapLat)) {
            showInfo(tapLat, tapLon);
        }
    }

    private void updateVariantChip() {
        variantChip.setText(satVisible ? "Visible (daylight)" : "Infrared (day + night)");
    }

    private String satLabel() {
        return satVisible ? "Satellite · visible light" : "Satellite · infrared cloud tops (colder = higher)";
    }

    private void setPlaying(boolean play) {
        playing = play;
        playButton.setText(play ? "❚❚" : "▶");
        playButton.setContentDescription(play ? "Pause" : "Play");
        ui.removeCallbacks(playTick);
        if (play) {
            ui.post(playTick);
        }
    }

    // ---- forecast grid ---------------------------------------------------

    /** Cut the part around the view out of the downloaded points, when the view has left the last one. */
    private void updateGrid() {
        if (gridStore == null || gridStore.isEmpty() || !map.isReady()) return;
        int[] w = MapStore.window(map.visibleBounds());
        MapGrid old = map.getGrid();
        if (old != null && java.util.Arrays.equals(old.window, w)) return;
        showGrid(gridStore.compose(w));
    }

    private void showGrid(MapGrid grid) {
        boolean first = map.getGrid() == null;
        map.setGrid(grid);
        if (first) {
            gridTime = grid.frameNear(System.currentTimeMillis() / 1000);
            if (isGridMode()) setupGridTimeline();
        }
    }

    /**
     * Baro and Wind: download the points the view still needs, one batch at a
     * time. Called again after each batch and whenever the view has moved.
     */
    private void loadGrid() {
        ui.removeCallbacks(loadMissing);
        if (destroyed || !isGridMode() || gridStore == null || gridLoading || !map.isReady()) return;
        long now = System.currentTimeMillis();
        List<int[]> all = gridStore.missing(map.visibleBounds(), placeLat, placeLon, now);
        if (all.isEmpty()) {
            hideStatus();
            return;
        }
        if (now < gridWaitUntil) {
            long secs = (gridWaitUntil - now) / 1000 + 1;
            String left = secs > 90 ? (secs + 59) / 60 + " min" : secs + " s";
            showStatus(gridError != null ? "Could not load map data: " + gridError + ". Trying again in " + left
                    : "The free forecast service needs a pause. The rest of the map loads in " + left, true);
            ui.postDelayed(loadMissing, 1000);
            return;
        }
        gridError = null;
        gridLoading = true;
        showStatus("Loading map data…", true);
        final List<int[]> nodes = new ArrayList<>(all.subList(0, Math.min(MapStore.BATCH, all.size())));
        gridExec.execute(new Runnable() {
            @Override
            public void run() {
                MapStore.Batch loaded = null;
                Exception failed = null;
                try {
                    loaded = MapGrid.download(nodes, new MapGrid.Progress() {
                        @Override
                        public void onBytes(final long bytes) {
                            ui.post(new Runnable() {
                                @Override
                                public void run() {
                                    if (isGridMode() && gridLoading) {
                                        showStatus(String.format(Locale.US,
                                                "Downloading map data… %d KB", bytes / 1024), true);
                                    }
                                }
                            });
                        }
                    });
                } catch (Exception e) {
                    failed = e;
                }
                final MapStore.Batch batch = loaded;
                final Exception error = failed;
                ui.post(new Runnable() {
                    @Override
                    public void run() {
                        if (!destroyed) gridLoaded(batch, error);
                    }
                });
            }
        });
    }

    private void gridLoaded(MapStore.Batch batch, Exception error) {
        gridLoading = false;
        if (batch != null) {
            boolean newTimes = gridStore.merge(batch);
            if (newTimes) map.setGrid(null);    // a new day: start again at now
            showGrid(gridStore.compose(MapStore.window(map.visibleBounds())));
            final MapStore copy = gridStore.snapshot();
            gridExec.execute(new Runnable() {
                @Override
                public void run() {
                    MapGrid.saveCache(MapActivity.this, copy);
                }
            });
            if (isGridMode() && !Double.isNaN(tapLat)) showInfo(tapLat, tapLon);
        } else if (error instanceof MapGrid.BusyException) {
            gridWaitUntil = System.currentTimeMillis() + ((MapGrid.BusyException) error).seconds * 1000L;
        } else {
            gridError = error.getMessage();
            if (gridError == null) gridError = "no connection";
            gridWaitUntil = System.currentTimeMillis() + 60000;
        }
        loadGrid();     // the view may need more, or may have moved meanwhile
    }
    private void setupGridTimeline() {
        MapGrid g = map.getGrid();
        if (g == null || g.frames() == 0) {
            seek.setMax(0);
            timeLabel.setText("");
            return;
        }
        seek.setMax((g.frames() - 1) * 10);
        applyGridTime(true);
    }

    private void applyGridTime(boolean moveSeek) {
        MapGrid g = map.getGrid();
        if (g == null) return;
        map.setTime(gridTime);
        if (moveSeek) {
            seek.setProgress((int) Math.round(gridTime * 10));
        }
        int f0 = (int) Math.floor(gridTime);
        int f1 = Math.min(g.frames() - 1, f0 + 1);
        double ft = gridTime - f0;
        long t = (long) (g.times[f0] + (g.times[f1] - g.times[f0]) * ft);
        t = Math.round(t / 3600.0) * 3600;
        timeLabel.setText(formatTime(t, "EEE d MMM HH:mm"));
        if (infoBox.getVisibility() == View.VISIBLE && !Double.isNaN(tapLat) && !playing) {
            showInfo(tapLat, tapLon);
        }
    }

    private String formatTime(long unixSeconds, String pattern) {
        SimpleDateFormat f = new SimpleDateFormat(pattern, Locale.US);
        f.setTimeZone(new java.util.SimpleTimeZone(utcOffset * 1000, "place"));
        return f.format(new Date(unixSeconds * 1000));
    }

    // ---- satellite and radar ---------------------------------------------

    private void startImagery() {
        hideStatus();
        long now = System.currentTimeMillis() / 1000;
        if (mode == WeatherMapView.MODE_SAT) {
            long latest = (now - 60 * 60) / 600 * 600;
            imageTimes = new long[7];
            for (int i = 0; i < 7; i++) {
                imageTimes[i] = latest - (6 - i) * 30 * 60;
            }
            imageFrames = new WeatherMapView.Overlay[7];
            imageFrame = 6;
            seek.setMax(6);
            seek.setProgress(6);
            timeLabel.setText(formatTime(imageTimes[6], "EEE HH:mm"));
            loadImagery();
        } else {
            imageTimes = new long[0];
            imageFrames = new WeatherMapView.Overlay[0];
            seek.setMax(0);
            timeLabel.setText("");
            showStatus("Loading radar…", true);
            final int gen = ++imageGeneration;
            imageExec.execute(new Runnable() {
                @Override
                public void run() {
                    try {
                        JSONObject root = new JSONObject(new String(fetch(
                                "https://api.rainviewer.com/public/weather-maps.json"), "UTF-8"));
                        JSONArray past = root.getJSONObject("radar").getJSONArray("past");
                        final String host = root.getString("host");
                        // Every second frame: 20-minute steps over the last 2 hours.
                        List<long[]> keep = new ArrayList<>();
                        final List<String> paths = new ArrayList<>();
                        for (int i = past.length() - 1; i >= 0; i -= 2) {
                            JSONObject f = past.getJSONObject(i);
                            keep.add(0, new long[] {f.getLong("time")});
                            paths.add(0, f.getString("path"));
                        }
                        final long[] times = new long[keep.size()];
                        for (int i = 0; i < times.length; i++) times[i] = keep.get(i)[0];
                        ui.post(new Runnable() {
                            @Override
                            public void run() {
                                if (gen != imageGeneration || mode != WeatherMapView.MODE_RAIN) return;
                                radarHost = host;
                                radarPaths = paths.toArray(new String[0]);
                                imageTimes = times;
                                imageFrames = new WeatherMapView.Overlay[times.length];
                                imageFrame = times.length - 1;
                                seek.setMax(Math.max(0, times.length - 1));
                                seek.setProgress(imageFrame);
                                timeLabel.setText(formatTime(times[imageFrame], "EEE HH:mm"));
                                loadImagery();
                            }
                        });
                    } catch (final Exception e) {
                        ui.post(new Runnable() {
                            @Override
                            public void run() {
                                if (gen == imageGeneration) {
                                    showStatus("Could not load radar: " + e.getMessage(), false);
                                }
                            }
                        });
                    }
                }
            });
        }
    }

    /** (Re)loads every satellite or radar frame for the current view, newest first. */
    private void loadImagery() {
        if (isGridMode() || imageTimes.length == 0 || map.getWidth() == 0) {
            return;
        }
        final int gen = ++imageGeneration;
        final int frameCount = imageTimes.length;
        final double[] b = map.visibleBounds();   // west, northLat, east, southLat
        final int vw = map.getWidth();
        final int vh = map.getHeight();
        final double ppd = map.pixelsPerDegree();
        final boolean sat = mode == WeatherMapView.MODE_SAT;
        final boolean visible = satVisible;
        final long[] times = imageTimes.clone();
        final String host = radarHost;
        final String[] paths = radarPaths == null ? null : radarPaths.clone();
        final int[] done = {0};
        showStatus(sat ? "Loading satellite pictures… 0/" + frameCount
                : "Loading radar… 0/" + frameCount, true);
        for (int k = frameCount - 1; k >= 0; k--) {
            final int frame = k;
            (sat ? imageExec : radarExec).execute(new Runnable() {
                @Override
                public void run() {
                    if (gen != imageGeneration) return;
                    WeatherMapView.Overlay o = null;
                    try {
                        o = sat ? satFrame(b, vw, vh, times[frame], visible)
                                : radarFrame(b, ppd, host + paths[frame], gen);
                    } catch (Exception ignored) {
                        // Leave this frame empty; others may still load.
                    }
                    final WeatherMapView.Overlay result = o;
                    ui.post(new Runnable() {
                        @Override
                        public void run() {
                            if (gen != imageGeneration || destroyed) return;
                            if (frame < imageFrames.length) imageFrames[frame] = result;
                            done[0]++;
                            if (done[0] >= frameCount) {
                                hideStatus();
                                boolean any = false;
                                for (WeatherMapView.Overlay x : imageFrames) any |= x != null;
                                if (!any) showStatus(sat ? "Satellite pictures are not available right now."
                                        : "No radar here: it is shown within 3000 km of the place.", false);
                            } else {
                                showStatus(String.format(Locale.US, "%s %d/%d",
                                        sat ? "Loading satellite pictures…" : "Loading radar…",
                                        done[0], frameCount), true);
                            }
                            if (frame == imageFrame) applyImageFrame(false);
                        }
                    });
                }
            });
        }
    }

    private void applyImageFrame(boolean moveSeek) {
        if (imageFrame < 0 || imageFrame >= imageTimes.length) return;
        if (moveSeek) seek.setProgress(imageFrame);
        timeLabel.setText(formatTime(imageTimes[imageFrame], "EEE HH:mm"));
        WeatherMapView.Overlay o = imageFrames[imageFrame];
        List<WeatherMapView.Overlay> list = new ArrayList<>();
        if (o != null) list.add(o);
        boolean sat = mode == WeatherMapView.MODE_SAT;
        map.setOverlays(list, sat ? 1f : 0.85f, sat ? satLabel() : "Rain radar");
    }

    /**
     * One Himawari picture for the view, from NASA GIBS. It is asked for in
     * plain latitude/longitude and redrawn in Web Mercator here: the service's
     * own Mercator picture leaves out a strip beside the date line. A view over
     * the date line takes two pictures.
     */
    private static WeatherMapView.Overlay satFrame(double[] b, int vw, int vh, long time,
            boolean visible) throws Exception {
        double west = b[0], east = b[2];
        double north = WeatherMapView.mercY(b[1]);
        double south = WeatherMapView.mercY(b[3]);
        // A little margin so small pans do not show edges.
        double mx = Math.max(0, Math.min((east - west) * 0.1, (359 - (east - west)) / 2));
        double my = (north - south) * 0.1;
        west -= mx;
        east += mx;
        north = Math.min(WeatherMapView.mercY(85), north + my);
        south = Math.max(WeatherMapView.mercY(-85), south - my);
        int w = (int) Math.min(1400, vw * 0.6 * 1.2);
        int h = (int) Math.max(1, w * (north - south) / (east - west));
        if (h > 2000) {
            h = 2000;
            w = (int) Math.max(1, h * (east - west) / (north - south));
        }
        SimpleDateFormat iso = new SimpleDateFormat("yyyy-MM-dd'T'HH:mm:00'Z'", Locale.US);
        iso.setTimeZone(TimeZone.getTimeZone("UTC"));
        String layer = visible ? "Himawari_AHI_Band3_Red_Visible_1km"
                : "Himawari_AHI_Band13_Clean_Infrared";
        double latN = WeatherMapView.latOf(north);
        double latS = WeatherMapView.latOf(south);
        Bitmap out = Bitmap.createBitmap(w, h, Bitmap.Config.RGB_565);
        android.graphics.Canvas canvas = new android.graphics.Canvas(out);
        // Pixel columns left and right of the date line, and the turn into -180..180.
        double turns = Math.floor((west + 180) / 360);
        int cut = (int) Math.max(0, Math.min(w,
                Math.round((turns * 360 + 180 - west) / (east - west) * w)));
        int[][] parts = {{0, cut}, {cut, w}};
        Exception failed = null;
        boolean any = false;
        for (int i = 0; i < 2; i++) {
            int x0 = parts[i][0];
            int x1 = parts[i][1];
            if (x1 <= x0) continue;
            double shift = -(turns + i) * 360;
            double lon0 = Math.max(-180, west + (east - west) * x0 / w + shift);
            double lon1 = Math.min(180, west + (east - west) * x1 / w + shift);
            String url = "https://gibs.earthdata.nasa.gov/wms/epsg4326/best/wms.cgi?SERVICE=WMS"
                    + "&REQUEST=GetMap&VERSION=1.1.1&LAYERS=" + layer
                    + "&STYLES=&FORMAT=image/jpeg&SRS=EPSG:4326"
                    + String.format(Locale.US, "&BBOX=%.4f,%.4f,%.4f,%.4f", lon0, latS, lon1, latN)
                    + "&WIDTH=" + (x1 - x0) + "&HEIGHT=" + h + "&TIME=" + iso.format(new Date(time * 1000));
            try {
                byte[] bytes = fetch(url);
                BitmapFactory.Options opts = new BitmapFactory.Options();
                opts.inPreferredConfig = Bitmap.Config.RGB_565;
                Bitmap flat = BitmapFactory.decodeByteArray(bytes, 0, bytes.length, opts);
                if (flat == null) throw new IllegalStateException("not an image");
                android.graphics.Rect from = new android.graphics.Rect();
                android.graphics.Rect to = new android.graphics.Rect();
                for (int y = 0; y < h; y++) {
                    double lat = WeatherMapView.latOf(north - (north - south) * (y + 0.5) / h);
                    int row = (int) Math.max(0, Math.min(flat.getHeight() - 1,
                            (latN - lat) / (latN - latS) * flat.getHeight()));
                    from.set(0, row, flat.getWidth(), row + 1);
                    to.set(x0, y, x1, y + 1);
                    canvas.drawBitmap(flat, from, to, null);
                }
                flat.recycle();
                any = true;
            } catch (Exception e) {
                failed = e;     // the other half may still load
            }
        }
        if (!any) throw failed != null ? failed : new IllegalStateException("no picture");
        return new WeatherMapView.Overlay(out, west, north, east, south);
    }
    /** Area within RADAR_RADIUS_KM of the place: west, northLat, east, southLat. */
    private double[] radarArea() {
        double dLat = RADAR_RADIUS_KM / 111.0;
        double dLon = Math.min(80, dLat / Math.max(0.2, Math.cos(Math.toRadians(placeLat))));
        return new double[] {placeLon - dLon, Math.min(85, placeLat + dLat),
                placeLon + dLon, Math.max(-85, placeLat - dLat)};
    }

    /**
     * Radar for the view (clipped to the area around the place): 512-pixel
     * tiles fetched 8 at a time, stitched into one picture so memory stays small.
     */
    private WeatherMapView.Overlay radarFrame(double[] view, double ppd, final String base,
            final int gen) throws Exception {
        double[] area = radarArea();
        // The view longitude may be shifted by whole turns; bring the area next to it.
        double shift = Math.round((view[0] + view[2]) / 2 / 360.0 - (area[0] + area[2]) / 2 / 360.0) * 360;
        double[] b = {Math.max(view[0], area[0] + shift), Math.min(view[1], area[1]),
                Math.min(view[2], area[2] + shift), Math.max(view[3], area[3])};
        if (b[0] >= b[2] || b[3] >= b[1]) {
            return null;    // view is outside the radar area
        }
        int z = (int) Math.floor(Math.log(ppd * 360 / 512) / Math.log(2) + 0.4);
        z = Math.max(1, Math.min(7, z));
        int n, x0, x1, y0, y1;
        while (true) {
            n = 1 << z;
            x0 = (int) Math.floor((b[0] + 180) / 360 * n);
            x1 = (int) Math.floor((b[2] + 180) / 360 * n);
            y0 = Math.max(0, tileY(b[1], n));
            y1 = Math.min(n - 1, tileY(b[3], n));
            if ((x1 - x0 + 1) * (y1 - y0 + 1) <= 16 || z <= 1) break;
            z--;   // too many tiles: one zoom level coarser
        }
        final int zz = z;
        final int nn = n;
        int cols = x1 - x0 + 1;
        int rows = y1 - y0 + 1;
        List<java.util.concurrent.Future<byte[]>> futures = new ArrayList<>();
        for (int ty = y0; ty <= y1; ty++) {
            for (int tx = x0; tx <= x1; tx++) {
                final int wx = ((tx % nn) + nn) % nn;
                final int fy = ty;
                futures.add(tileExec.submit(new java.util.concurrent.Callable<byte[]>() {
                    @Override
                    public byte[] call() {
                        if (gen != imageGeneration) return null;
                        String url = base + "/512/" + zz + "/" + wx + "/" + fy + "/2/1_1.png";
                        byte[] bytes = tileCache.get(url);
                        if (bytes != null) return bytes;
                        try {
                            bytes = fetch(url);
                            tileCache.put(url, bytes);
                            return bytes;
                        } catch (Exception e) {
                            return null;
                        }
                    }
                }));
            }
        }
        int tile = 512;
        int maxSide = 1600;
        float shrink = Math.min(1f, maxSide / (float) (Math.max(cols, rows) * tile));
        int ts = Math.max(1, (int) (tile * shrink));
        Bitmap out = Bitmap.createBitmap(cols * ts, rows * ts, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(out);
        android.graphics.Paint paint = new android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG);
        int k = 0;
        for (int ty = y0; ty <= y1; ty++) {
            for (int tx = x0; tx <= x1; tx++) {
                byte[] bytes = futures.get(k++).get();
                if (bytes == null) continue;
                Bitmap t = BitmapFactory.decodeByteArray(bytes, 0, bytes.length);
                if (t == null) continue;
                int dx = (tx - x0) * ts;
                int dy = (ty - y0) * ts;
                canvas.drawBitmap(t, null, new Rect(dx, dy, dx + ts, dy + ts), paint);
                t.recycle();
            }
        }
        // Clip away anything outside the radar area so the edge is clean.
        double west = (double) x0 / n * 360 - 180;
        double east = (double) (x1 + 1) / n * 360 - 180;
        double north = Math.toDegrees(Math.PI * (1 - 2.0 * y0 / n));
        double south = Math.toDegrees(Math.PI * (1 - 2.0 * (y1 + 1) / n));
        android.graphics.Paint clear = new android.graphics.Paint();
        clear.setXfermode(new android.graphics.PorterDuffXfermode(android.graphics.PorterDuff.Mode.CLEAR));
        float pxPerX = out.getWidth() / (float) (east - west);
        float pxPerY = out.getHeight() / (float) (north - south);
        float ax0 = (float) ((area[0] + shift - west) * pxPerX);
        float ax1 = (float) ((area[2] + shift - west) * pxPerX);
        float ay0 = (float) ((north - WeatherMapView.mercY(area[1])) * pxPerY);
        float ay1 = (float) ((north - WeatherMapView.mercY(area[3])) * pxPerY);
        if (ax0 > 0) canvas.drawRect(0, 0, ax0, out.getHeight(), clear);
        if (ax1 < out.getWidth()) canvas.drawRect(ax1, 0, out.getWidth(), out.getHeight(), clear);
        if (ay0 > 0) canvas.drawRect(0, 0, out.getWidth(), ay0, clear);
        if (ay1 < out.getHeight()) canvas.drawRect(0, ay1, out.getWidth(), out.getHeight(), clear);
        return new WeatherMapView.Overlay(out, west, north, east, south);
    }

    private static int tileY(double lat, int n) {
        double l = Math.toRadians(Math.max(-85, Math.min(85, lat)));
        return (int) Math.floor((1 - Math.log(Math.tan(l) + 1 / Math.cos(l)) / Math.PI) / 2 * n);
    }

    static byte[] fetch(String url) throws Exception {
        HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
        c.setConnectTimeout(15000);
        c.setReadTimeout(30000);
        c.setRequestProperty("User-Agent", WeatherRepository.APP_UA);
        try {
            int status = c.getResponseCode();
            if (status < 200 || status >= 300) {
                throw new IllegalStateException("HTTP " + status);
            }
            InputStream in = c.getInputStream();
            return MapGrid.readAll(in, null);
        } finally {
            c.disconnect();
        }
    }

    // ---- map callbacks ---------------------------------------------------

    @Override
    public void onMapTap(double lat, double lon) {
        tapLat = lat;
        tapLon = lon;
        showInfo(lat, lon);
    }

    @Override
    public void onViewportChanged() {
        if (isGridMode()) {
            updateGrid();                       // what is already loaded, at once
            ui.removeCallbacks(loadMissing);
            ui.postDelayed(loadMissing, 600);   // the rest, once the map rests
        } else if (imageTimes.length > 0) {
            ui.removeCallbacks(reloadImages);
            ui.postDelayed(reloadImages, 700);
        }
    }

    private void showInfo(double lat, double lon) {
        StringBuilder sb = new StringBuilder();
        sb.append(String.format(Locale.US, "%.2f°%s  %.2f°%s", Math.abs(lat), lat < 0 ? "S" : "N",
                Math.abs(lon), lon < 0 ? "W" : "E"));
        MapGrid g = map.getGrid();
        if (g != null && isGridMode()) {
            double row = g.rowOf(lat);
            double col = g.colOf(lon);
            float p = g.sample(g.pressure, gridTime, row, col);
            if (Float.isNaN(p)) {
                sb.append("\nThe forecast for this point is not loaded yet.");
            } else {
                float s = g.sample(g.speed, gridTime, row, col);
                float u = g.sample(g.u, gridTime, row, col);
                float v = g.sample(g.v, gridTime, row, col);
                float cl = g.sample(g.cloud, gridTime, row, col);
                double from = (Math.toDegrees(Math.atan2(-u, -v)) + 360) % 360;
                sb.append("\n").append(timeLabel.getText()).append(":  ")
                        .append(NativeCore.formatPressureText(p, store.getPressureUnit()))
                        .append(" · wind ").append(formatWind(s)).append(' ').append(compass(from))
                        .append(" · cloud ").append(String.format(Locale.US, "%.0f%%", cl));
                // Quick look at the next 24 hours from the selected time.
                float pMin = Float.MAX_VALUE, pMax = -Float.MAX_VALUE, sMax = 0, cSum = 0;
                int n = 0;
                for (double t = gridTime; t <= Math.min(g.frames() - 1, gridTime + 8); t += 1) {
                    float pp = g.sample(g.pressure, t, row, col);
                    float ss = g.sample(g.speed, t, row, col);
                    float cc = g.sample(g.cloud, t, row, col);
                    pMin = Math.min(pMin, pp);
                    pMax = Math.max(pMax, pp);
                    sMax = Math.max(sMax, ss);
                    cSum += cc;
                    n++;
                }
                float pEnd = g.sample(g.pressure, Math.min(g.frames() - 1, gridTime + 8), row, col);
                String trend = pEnd - p > 2 ? "rising" : p - pEnd > 2 ? "falling" : "steady";
                sb.append("\nNext 24 h: pressure ").append(trend).append(" (")
                        .append(String.format(Locale.US, "%.0f–%.0f hPa", pMin, pMax))
                        .append("), wind up to ").append(formatWind(sMax))
                        .append(", cloud about ").append(String.format(Locale.US, "%.0f%%", cSum / Math.max(1, n)));
            }
        }
        infoText.setText(sb.toString());
        infoBox.setVisibility(View.VISIBLE);
    }

    private void hideInfo() {
        infoBox.setVisibility(View.GONE);
        tapLat = Double.NaN;
        tapLon = Double.NaN;
        map.clearTap();
    }

    private void openForecastHere() {
        if (Double.isNaN(tapLat)) return;
        Intent result = new Intent();
        result.putExtra("name", String.format(Locale.US, "Map point %.2f°%s %.2f°%s",
                Math.abs(tapLat), tapLat < 0 ? "S" : "N", Math.abs(tapLon), tapLon < 0 ? "W" : "E"));
        result.putExtra("lat", tapLat);
        result.putExtra("lon", tapLon);
        setResult(RESULT_OK, result);
        finish();
    }

    private String formatWind(double kmh) {
        if (Double.isNaN(kmh)) return "—";
        switch (store.getWindUnit()) {
            case 1: return String.format(Locale.US, "%.0f mph", kmh * 0.621371);
            case 2: return String.format(Locale.US, "%.1f m/s", kmh / 3.6);
            default: return String.format(Locale.US, "%.0f km/h", kmh);
        }
    }

    private static String compass(double deg) {
        String[] names = {"N", "NE", "E", "SE", "S", "SW", "W", "NW"};
        return names[(int) Math.round(deg / 45.0) % 8];
    }

    private void showStatus(String text, boolean busy) {
        statusText.setText(text);
        findViewById(R.id.map_status_spinner).setVisibility(busy ? View.VISIBLE : View.GONE);
        statusBox.setVisibility(View.VISIBLE);
    }

    private void hideStatus() {
        statusBox.setVisibility(View.GONE);
    }
}
