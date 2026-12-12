package com.baroweather.app;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Paint;
import android.location.Location;
import android.location.LocationManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.TypedValue;
import android.view.LayoutInflater;
import android.view.View;
import android.widget.Button;
import android.widget.GridLayout;
import android.widget.HorizontalScrollView;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;
import android.widget.Toast;

import java.util.List;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Pressure-first weather dashboard for phones and tablets. */
public final class MainActivity extends BaseActivity {
    private static final int REQUEST_LOCATION = 101;
    private static final int REQUEST_SEARCH = 202;
    private static final int REQUEST_FAVORITES = 403;
    private static final int REQUEST_NOTIFICATIONS = 303;

    private final ExecutorService executor = Executors.newSingleThreadExecutor();
    private final ExecutorService extrasExecutor = Executors.newSingleThreadExecutor();
    private Extras extras;
    private boolean extrasLoading;
    private String extrasKey = "";
    private final Handler ui = new Handler(Looper.getMainLooper());

    private SettingsStore store;
    private WeatherData data;
    private boolean showingCache;
    private boolean forceMetNo;
    private int currentTheme;

    private AlertBannerView banner;
    private ProgressBar progress;
    private Button placeButton;
    private TextView placeName;
    private TextView placeTime;
    private TextView uvValue;
    private TextView uvLevel;
    private TextView uvAdvice;
    private TextView uvPeakChip;
    private TextView uvWindowChip;
    private UvBarsView uvBars;
    private final Runnable clockTick = new Runnable() {
        @Override
        public void run() {
            updatePlaceTime();
            long now = System.currentTimeMillis();
            ui.postDelayed(this, 60000L - now % 60000L + 50L);
        }
    };
    private TextView temperature;
    private TextView condition;
    private TextView feelsLike;
    private TextView highLow;
    private TextView rainChip;
    private TextView uvChip;
    private TextView windChip;
    private ConditionIconView heroIcon;
    private TextView pressureValue;
    private TextView pressureTrend;
    private TextView delta3Chip;
    private TextView delta12Chip;
    private PressureGaugeView gauge;
    private SparklineView sparkline;
    private TextView pNow;
    private TextView p3h;
    private TextView p12h;
    private TextView pMin24;
    private TextView pMax24;
    private TextView pNext12;
    private TextView pressureStatus;
    private TextView storyText;
    private LinearLayout hourlyContainer;
    private LinearLayout dailyContainer;
    private GridLayout detailsGrid;
    private TextView lastUpdated;
    private TextView sourceLabel;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        store = new SettingsStore(this);
        currentTheme = store.getTheme();
        forceMetNo = "met-no".equals(getIntent().getStringExtra("forceProvider"));
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);

        PressureNotifier.createChannel(this);
        PressureAlertScheduler.sync(this);
        if (store.getNotificationsEnabled() && Build.VERSION.SDK_INT >= 33
                && !PressureNotifier.hasPermission(this)) {
            requestPermissions(new String[] { Manifest.permission.POST_NOTIFICATIONS },
                    REQUEST_NOTIFICATIONS);
        }

        banner = findViewById(R.id.banner);
        progress = findViewById(R.id.refresh_progress);
        placeButton = findViewById(R.id.place_button);
        placeName = findViewById(R.id.place_name);
        placeTime = findViewById(R.id.place_time);
        uvValue = findViewById(R.id.uv_value);
        uvLevel = findViewById(R.id.uv_level);
        uvAdvice = findViewById(R.id.uv_advice);
        uvPeakChip = findViewById(R.id.uv_peak_chip);
        uvWindowChip = findViewById(R.id.uv_window_chip);
        uvBars = findViewById(R.id.uv_bars);
        temperature = findViewById(R.id.temperature);
        condition = findViewById(R.id.condition);
        feelsLike = findViewById(R.id.feels_like);
        highLow = findViewById(R.id.high_low);
        rainChip = findViewById(R.id.rain_chip);
        uvChip = findViewById(R.id.uv_chip);
        windChip = findViewById(R.id.wind_chip);
        heroIcon = findViewById(R.id.hero_icon);
        pressureValue = findViewById(R.id.pressure_value);
        pressureTrend = findViewById(R.id.pressure_trend);
        delta3Chip = findViewById(R.id.delta3_chip);
        delta12Chip = findViewById(R.id.delta12_chip);
        gauge = findViewById(R.id.gauge);
        sparkline = findViewById(R.id.sparkline);
        pNow = findViewById(R.id.p_now);
        p3h = findViewById(R.id.p_3h);
        p12h = findViewById(R.id.p_12h);
        pMin24 = findViewById(R.id.p_min24);
        pMax24 = findViewById(R.id.p_max24);
        pNext12 = findViewById(R.id.p_next12);
        pressureStatus = findViewById(R.id.pressure_status);
        storyText = findViewById(R.id.story_text);
        hourlyContainer = findViewById(R.id.hourly_container);
        dailyContainer = findViewById(R.id.daily_container);
        detailsGrid = findViewById(R.id.details_grid);
        lastUpdated = findViewById(R.id.last_updated);
        sourceLabel = findViewById(R.id.source_label);

        placeButton.setText(store.getPlaceName());
        placeButton.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                startActivityForResult(new Intent(MainActivity.this, SearchActivity.class),
                        REQUEST_SEARCH);
            }
        });
        findViewById(R.id.search_button).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                startActivityForResult(new Intent(MainActivity.this, SearchActivity.class),
                        REQUEST_SEARCH);
            }
        });
        findViewById(R.id.favorites_button).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                startActivityForResult(new Intent(MainActivity.this, FavoritesActivity.class),
                        REQUEST_FAVORITES);
            }
        });
        findViewById(R.id.settings_button).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                startActivity(new Intent(MainActivity.this, SettingsActivity.class));
            }
        });
        findViewById(R.id.refresh_button).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                fetchWeather();
            }
        });
        setupMapButtons();
        View.OnClickListener openHistory = new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                startActivity(new Intent(MainActivity.this, PressureChartActivity.class));
            }
        };
        gauge.setOnClickListener(openHistory);
        pressureValue.setOnClickListener(openHistory);
        gauge.setContentDescription(getString(R.string.pressure_history_hint));
        pressureValue.setContentDescription(getString(R.string.pressure_history_hint));
        View.OnClickListener openUv = new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                Intent intent = new Intent(MainActivity.this, PressureChartActivity.class);
                intent.putExtra(PressureChartActivity.EXTRA_METRIC, PressureChartActivity.METRIC_UV);
                startActivity(intent);
            }
        };
        findViewById(R.id.uv_card).setOnClickListener(openUv);
        uvBars.setOnClickListener(openUv);
        findViewById(R.id.button_symptom_log).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                openSymptomLog();
            }
        });
        findViewById(R.id.location_button).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                useMyLocation();
            }
        });

        String cached = store.getCacheJson();
        if (cached != null && cached.length() > 0) {
            try {
                data = WeatherRepository.parse(cached);
                data.fetchedAt = store.getCacheTime();
                data.placeName = store.getPlaceName();
                render(data, true);
            } catch (Exception ignored) {
                // Ignore corrupt cache and download fresh data.
            }
        }
        fetchWeather();
        openFromIntent();
    }

    /** Test/shortcut hook: "open" extra = map:0..4 or temp (used by adb tests). */
    private void openFromIntent() {
        String open = getIntent().getStringExtra("open");
        if (open == null) {
            return;
        }
        if (open.startsWith("map:")) {
            try {
                Intent intent = new Intent(this, MapActivity.class);
                intent.putExtra(MapActivity.EXTRA_MODE, Integer.parseInt(open.substring(4)));
                startActivityForResult(intent, REQUEST_SEARCH);
            } catch (NumberFormatException ignored) {
            }
        } else if (open.equals("temp")) {
            startActivity(new Intent(this, TempActivity.class));
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        PressureAlertScheduler.sync(this);
        renderSavedPlaces();
        if (store.getTheme() != currentTheme) {
            recreate();
            return;
        }
        if (data != null) {
            data.placeName = store.getPlaceName();
            render(data, showingCache);
        }
        ui.removeCallbacks(clockTick);
        clockTick.run();
    }

    @Override
    protected void onPause() {
        ui.removeCallbacks(clockTick);
        super.onPause();
    }

    /** Full date and time at the place, under its name; kept current to the minute. */
    private void updatePlaceTime() {
        if (placeTime == null) {
            return;
        }
        if (data == null) {
            placeTime.setText("");
            return;
        }
        placeTime.setText(UvLevels.placeTime(System.currentTimeMillis(), data.utcOffsetSeconds));
    }

    @Override
    protected void onDestroy() {
        executor.shutdownNow();
        super.onDestroy();
    }

    private void openSymptomLog() {
        if (data == null || data.current == null) {
            Toast.makeText(this, R.string.loading, Toast.LENGTH_SHORT).show();
            return;
        }
        Intent intent = new Intent(this, SymptomActivity.class);
        intent.putExtra("weatherTime", data.current.time);
        intent.putExtra("pressureHpa", valid(data.current.pressureMsl, 1013.0));
        startActivity(intent);
    }

    private void renderSavedPlaces() {
        View row = findViewById(R.id.saved_places_row);
        LinearLayout container = findViewById(R.id.saved_places_container);
        if (row == null || container == null) {
            return;
        }
        container.removeAllViews();
        List<PlaceStore.Place> entries = new PlaceStore(this).getPlaces();
        int starred = 0;
        for (PlaceStore.Place place : entries) {
            if (place.favorite) {
                starred++;
            }
        }
        row.setVisibility(starred == 0 ? View.GONE : View.VISIBLE);
        ThemeColors colors = new ThemeColors(this);
        for (int i = 0; i < entries.size(); i++) {
            final PlaceStore.Place place = entries.get(i);
            if (!place.favorite) {
                continue;
            }
            Button chip = new Button(this);
            chip.setText(place.name);
            chip.setAllCaps(false);
            chip.setTextSize(12f);
            chip.setTextColor(colors.accent);
            chip.setBackgroundResource(R.drawable.bg_chip);
            chip.setSingleLine(true);
            chip.setEllipsize(android.text.TextUtils.TruncateAt.END);
            LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT, dp(38));
            params.rightMargin = dp(6);
            chip.setOnClickListener(new View.OnClickListener() {
                @Override
                public void onClick(View v) {
                    store.setPlace(place.name, place.lat, place.lon);
                    placeButton.setText(place.name);
                    fetchWeather();
                }
            });
            container.addView(chip, params);
        }
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    private void fetchWeather() {
        progress.setVisibility(View.VISIBLE);
        progress.setIndeterminate(true);
        final double lat = store.getLat();
        final double lon = store.getLon();
        executor.execute(new Runnable() {
            @Override
            public void run() {
                try {
                    final WeatherData fresh = WeatherRepository.fetch(
                            getApplicationContext(), lat, lon, forceMetNo);
                    fresh.placeName = store.getPlaceName();
                    store.saveCache(fresh.rawJson, fresh.fetchedAt);
                    PressureNotifier.evaluateAndMaybeNotify(MainActivity.this, fresh);
                    ui.post(new Runnable() {
                        @Override
                        public void run() {
                            progress.setVisibility(View.GONE);
                            data = fresh;
                            showingCache = false;
                            render(data, false);
                            loadExtras(true);
                        }
                    });
                } catch (final Exception error) {
                    ui.post(new Runnable() {
                        @Override
                        public void run() {
                            progress.setVisibility(View.GONE);
                            if (data == null) {
                                new AlertDialog.Builder(MainActivity.this)
                                        .setTitle("Weather unavailable")
                                        .setMessage(error.getMessage() == null
                                                ? "Check the connection and try again."
                                                : error.getMessage())
                                        .setPositiveButton(R.string.retry, null)
                                        .show();
                            } else if (!showingCache) {
                                showingCache = true;
                                Toast.makeText(MainActivity.this, R.string.offline_data,
                                        Toast.LENGTH_SHORT).show();
                            }
                        }
                    });
                }
            }
        });
    }

    private void useMyLocation() {
        if (Build.VERSION.SDK_INT >= 23
                && checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION)
                != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[] { Manifest.permission.ACCESS_FINE_LOCATION,
                    Manifest.permission.ACCESS_COARSE_LOCATION }, REQUEST_LOCATION);
            return;
        }
        LocationManager manager = (LocationManager) getSystemService(Context.LOCATION_SERVICE);
        if (manager == null) {
            Toast.makeText(this, R.string.location_unavailable, Toast.LENGTH_SHORT).show();
            return;
        }
        Location location = null;
        try {
            location = manager.getLastKnownLocation(LocationManager.NETWORK_PROVIDER);
            if (location == null) {
                location = manager.getLastKnownLocation(LocationManager.GPS_PROVIDER);
            }
        } catch (SecurityException ignored) {
            // Permission was revoked between the check and the read.
        }
        if (location == null) {
            Toast.makeText(this, R.string.location_unavailable, Toast.LENGTH_SHORT).show();
            return;
        }
        store.setPlace("My location", location.getLatitude(), location.getLongitude());
        new PlaceStore(this).add("My location", location.getLatitude(), location.getLongitude());
        placeButton.setText("My location");
        renderSavedPlaces();
        fetchWeather();
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        if (requestCode == REQUEST_LOCATION && grantResults.length > 0
                && grantResults[0] == PackageManager.PERMISSION_GRANTED) {
            useMyLocation();
        } else if (requestCode == REQUEST_LOCATION) {
            Toast.makeText(this, R.string.permission_denied, Toast.LENGTH_LONG).show();
        } else if (requestCode == REQUEST_NOTIFICATIONS) {
            PressureAlertScheduler.sync(this);
            if (grantResults.length == 0
                    || grantResults[0] != PackageManager.PERMISSION_GRANTED) {
                Toast.makeText(this, R.string.notification_permission_needed,
                        Toast.LENGTH_LONG).show();
            }
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent intent) {
        super.onActivityResult(requestCode, resultCode, intent);
        if (requestCode == REQUEST_SEARCH && resultCode == RESULT_OK && intent != null) {
            double lat = intent.getDoubleExtra("lat", store.getLat());
            double lon = intent.getDoubleExtra("lon", store.getLon());
            String name = intent.getStringExtra("name");
            if (name == null) {
                name = "Selected place";
            }
            store.setPlace(name, lat, lon);
            new PlaceStore(this).add(name, lat, lon);
            placeButton.setText(name);
            renderSavedPlaces();
            fetchWeather();
        } else if (requestCode == REQUEST_FAVORITES && resultCode == RESULT_OK && intent != null) {
            double lat = intent.getDoubleExtra("lat", store.getLat());
            double lon = intent.getDoubleExtra("lon", store.getLon());
            String name = intent.getStringExtra("name");
            if (name == null) {
                name = "Selected place";
            }
            store.setPlace(name, lat, lon);
            placeButton.setText(name);
            fetchWeather();
        }
    }

    private void render(WeatherData weather, boolean fromCache) {
        if (weather == null || weather.current == null) {
            return;
        }
        WeatherData.Current now = weather.current;
        int nowIndex = findHourIndex(weather, now.time);
        double currentHpa = valid(now.pressureMsl, 1013.0);
        double h3 = hourPressure(weather, nowIndex - 3, currentHpa);
        double h12 = hourPressure(weather, nowIndex - 12, currentHpa);

        double forecastMin = currentHpa;
        double forecastMax = currentHpa;
        int end = Math.min(weather.hours.size() - 1, nowIndex + 12);
        for (int i = Math.max(0, nowIndex + 1); i <= end; i++) {
            double value = hourPressure(weather, i, currentHpa);
            forecastMin = Math.min(forecastMin, value);
            forecastMax = Math.max(forecastMax, value);
        }

        int previous = store.getPreviousLevel();
        long ackUntil = store.getAckUntil();
        PressureAlert alert = PressureAlert.fromJson(NativeCore.assessJson(
                currentHpa, h3, h12, forecastMin, forecastMax,
                store.getLow(), store.getHigh(), store.getDrop3(), store.getChange12(),
                previous));
        if (alert == null) {
            alert = PressureEngine.assess(currentHpa, h3, h12, forecastMin, forecastMax,
                    store.getLow(), store.getHigh(), store.getDrop3(), store.getChange12(),
                    previous);
        }
        store.setPreviousLevel(alert.level);
        boolean bannerEnabled = store.getBannerEnabled() && System.currentTimeMillis() >= ackUntil;

        String valueText = NativeCore.formatPressureText(currentHpa, store.getPressureUnit());
        banner.setAlert(alert, bannerEnabled, valueText,
                new View.OnClickListener() {
                    @Override
                    public void onClick(View v) {
                        showDisclaimer();
                    }
                },
                new View.OnClickListener() {
                    @Override
                    public void onClick(View v) {
                        store.acknowledgeNow(System.currentTimeMillis() + 60L * 60L * 1000L);
                        render(data, showingCache);
                    }
                });
        applyExtrasNotice();
        loadExtras(false);

        placeName.setText(weather.placeName);
        updatePlaceTime();
        temperature.setText(formatTemp(now.temperature));
        fitTemperatureText();
        condition.setText(NativeCore.condition(now.weatherCode));
        heroIcon.setWeatherCode(now.weatherCode);
        feelsLike.setText(getString(R.string.feels_like) + ": " + formatTemp(now.apparentTemperature));

        WeatherData.Day today = findDay(weather, now.time);
        if (today != null) {
            highLow.setText(getString(R.string.high_low) + ": "
                    + formatTemp(today.temperatureMax) + " / " + formatTemp(today.temperatureMin));
        } else {
            highLow.setText("");
        }

        WeatherData.Hour currentHour = hourAt(weather, nowIndex);
        rainChip.setText("rain " + (currentHour != null
                ? rainText(currentHour.precipitationProbability, currentHour.precipitation)
                : "—"));
        uvChip.setText("UV " + (currentHour != null
                ? String.format(Locale.US, "%.1f", valid(currentHour.uvIndex, 0))
                : "—"));
        windChip.setText(formatWind(now.windSpeed));

        pressureValue.setText(valueText);
        double delta3 = alert.delta3Hpa;
        double delta12 = alert.delta12Hpa;
        pressureTrend.setText(delta3 > 0.3 ? "▲" : delta3 < -0.3 ? "▼" : "▶");
        delta3Chip.setText("3 h " + signed(delta3));
        delta12Chip.setText("12 h " + signed(delta12));
        gauge.setReduceMotion(store.getReduceMotion());
        gauge.setPressure((float) currentHpa, (float) store.getLow(), (float) store.getHigh());
        sparkline.setValues(collect24h(weather, nowIndex, currentHpa),
                (float) store.getLow(), (float) store.getHigh());

        pNow.setText(valueText);
        p3h.setText(NativeCore.formatPressureText(h3, store.getPressureUnit()));
        p12h.setText(NativeCore.formatPressureText(h12, store.getPressureUnit()));
        float[] day24 = collect24h(weather, nowIndex, currentHpa);
        pMin24.setText(NativeCore.formatPressureText(min(day24), store.getPressureUnit()));
        pMax24.setText(NativeCore.formatPressureText(max(day24), store.getPressureUnit()));
        pNext12.setText(NativeCore.formatPressureText(forecastMin, store.getPressureUnit())
                + " / " + NativeCore.formatPressureText(forecastMax, store.getPressureUnit()));
        storyText.setText(PressureStory.describe(currentHpa, delta3, delta12,
                min(day24), max(day24), forecastMin, forecastMax, alert,
                store.getLow(), store.getHigh(), store.getDrop3(), store.getChange12(),
                store.getPressureUnit()));
        ThemeColors colors = new ThemeColors(this);
        pressureStatus.setText(alert.warning ? alert.title : getString(R.string.stable_pressure));
        pressureStatus.setTextColor(alert.warning ? colors.alert : colors.accent);

        renderUv(weather, nowIndex);
        renderHourly(weather, nowIndex);
        renderDaily(weather);
        renderDetails(weather, now, today, currentHpa);

        String updated = weather.fetchedAt > 0
                ? new java.text.SimpleDateFormat("HH:mm", Locale.US)
                        .format(new java.util.Date(weather.fetchedAt))
                : "—";
        lastUpdated.setText(getString(R.string.last_updated, updated)
                + ((fromCache || weather.stale)
                        ? "  ·  " + getString(R.string.offline_data) : ""));
        sourceLabel.setText("met-no".equals(weather.provider)
                ? R.string.source_met_no : R.string.source);
        WidgetUpdater.update(this, weather);
    }

    /** UV card: the index now with its WHO level, today's peak and hourly bars. */
    private void renderUv(WeatherData weather, int nowIndex) {
        WeatherData.Hour hourNow = hourAt(weather, nowIndex);
        double uvNow = hourNow == null ? Double.NaN : hourNow.uvIndex;
        String date = weather.current.time != null && weather.current.time.length() >= 10
                ? weather.current.time.substring(0, 10) : "";
        java.util.List<Float> values = new java.util.ArrayList<Float>();
        java.util.List<String> hours = new java.util.ArrayList<String>();
        int nowPos = -1;
        double peak = Double.NaN;
        String peakAt = "";
        String firstProtect = null;
        String lastProtect = null;
        for (int i = 0; i < weather.hours.size(); i++) {
            WeatherData.Hour h = weather.hours.get(i);
            if (h.time == null || date.length() == 0 || !h.time.startsWith(date)) {
                continue;
            }
            if (i == nowIndex) {
                nowPos = values.size();
            }
            values.add((float) h.uvIndex);
            hours.add(h.time.length() >= 13 ? h.time.substring(11, 13) : "");
            if (!Double.isNaN(h.uvIndex)) {
                if (Double.isNaN(peak) || h.uvIndex > peak) {
                    peak = h.uvIndex;
                    peakAt = WeatherRepository.clockTime(h.time);
                }
                if (h.uvIndex >= 3.0) {
                    if (firstProtect == null) {
                        firstProtect = WeatherRepository.clockTime(h.time);
                    }
                    lastProtect = WeatherRepository.clockTime(h.time);
                }
            }
        }
        ThemeColors colors = new ThemeColors(this);
        if (Double.isNaN(uvNow) && Double.isNaN(peak)) {
            uvValue.setText("—");
            uvLevel.setText("");
            uvAdvice.setText(R.string.uv_no_data);
            uvPeakChip.setVisibility(View.GONE);
            uvWindowChip.setVisibility(View.GONE);
            uvBars.setVisibility(View.GONE);
            return;
        }
        uvPeakChip.setVisibility(View.VISIBLE);
        uvWindowChip.setVisibility(View.VISIBLE);
        uvBars.setVisibility(View.VISIBLE);
        if (Double.isNaN(uvNow)) {
            uvValue.setText("—");
            uvLevel.setText("");
            uvAdvice.setText("");
        } else {
            uvValue.setText(String.format(Locale.US, "%.0f", uvNow));
            uvLevel.setText(UvLevels.name(uvNow));
            uvLevel.setTextColor(UvLevels.color(uvNow));
            uvAdvice.setText(UvLevels.advice(uvNow));
        }
        if (Double.isNaN(peak)) {
            uvPeakChip.setVisibility(View.GONE);
        } else {
            uvPeakChip.setText(String.format(Locale.US, "Peak today %.0f at %s", peak, peakAt));
            uvPeakChip.setTextColor(UvLevels.color(peak));
        }
        uvWindowChip.setText(firstProtect == null ? "No UV 3+ today"
                : "UV 3+ " + firstProtect + "–" + lastProtect);
        float[] array = new float[values.size()];
        for (int i = 0; i < array.length; i++) {
            array[i] = values.get(i);
        }
        uvBars.setValues(array, hours.toArray(new String[hours.size()]), nowPos);
        uvBars.setContentDescription("UV index today, hour by hour. "
                + getString(R.string.uv_history_hint));
        uvValue.setTextColor(colors.textPrimary);
    }

    private void showDisclaimer() {
        new AlertDialog.Builder(this)
                .setTitle(R.string.disclaimer_title)
                .setMessage(R.string.disclaimer_body)
                .setPositiveButton(R.string.close, null)
                .show();
    }

    private void renderHourly(final WeatherData weather, int nowIndex) {
        hourlyContainer.removeAllViews();
        LayoutInflater inflater = LayoutInflater.from(this);
        int end = Math.min(weather.hours.size() - 1, nowIndex + 24);
        for (int i = Math.max(0, nowIndex); i <= end; i++) {
            final WeatherData.Hour hour = weather.hours.get(i);
            View item = inflater.inflate(R.layout.hourly_item, hourlyContainer, false);
            ((TextView) item.findViewById(R.id.hour_time))
                    .setText(WeatherRepository.clockTime(hour.time));
            ((ConditionIconView) item.findViewById(R.id.hour_icon)).setWeatherCode(hour.weatherCode);
            ((TextView) item.findViewById(R.id.hour_temp)).setText(formatTemp(hour.temperature));
            ((TextView) item.findViewById(R.id.hour_rain)).setText(
                    String.format(Locale.US, "%.0f%%", valid(hour.precipitationProbability, 0)));
            ((TextView) item.findViewById(R.id.hour_pressure)).setText(
                    NativeCore.formatPressureText(hour.pressureMsl, store.getPressureUnit()));
            final TextView detail = item.findViewById(R.id.hour_detail);
            detail.setText("rain " + rainText(hour.precipitationProbability,
                    hour.precipitation)
                    + "\ngust " + formatWind(hour.windGusts) + "\ncloud "
                    + String.format(Locale.US, "%.0f%%", valid(hour.cloudCover, 0)));
            item.setOnClickListener(new View.OnClickListener() {
                @Override
                public void onClick(View v) {
                    detail.setVisibility(detail.getVisibility() == View.VISIBLE
                            ? View.GONE : View.VISIBLE);
                }
            });
            hourlyContainer.addView(item);
        }
    }

    private void renderDaily(final WeatherData weather) {
        dailyContainer.removeAllViews();
        LayoutInflater inflater = LayoutInflater.from(this);
        double scaleMin = Double.MAX_VALUE;
        double scaleMax = -Double.MAX_VALUE;
        for (WeatherData.Day d : weather.days) {
            scaleMin = Math.min(scaleMin, d.temperatureMin);
            scaleMax = Math.max(scaleMax, d.temperatureMax);
        }
        if (scaleMin > scaleMax) {
            scaleMin = 0;
            scaleMax = 30;
        }
        // The data also holds yesterday (past_days=1): start at today's date at the
        // place, worked out from the clock so an old cached forecast rolls over too.
        final String placeToday = placeToday(weather);
        java.util.List<WeatherData.Day> shown = new java.util.ArrayList<>();
        for (WeatherData.Day d : weather.days) {
            if (d.time != null && d.time.compareTo(placeToday) >= 0 && shown.size() < 7) {
                shown.add(d);
            }
        }
        if (shown.isEmpty()) {
            shown.addAll(weather.days);
        }
        for (final WeatherData.Day day : shown) {
            View item = inflater.inflate(R.layout.daily_item, dailyContainer, false);
            ((TextView) item.findViewById(R.id.day_name))
                    .setText(placeToday.equals(day.time) ? "Today"
                            : WeatherRepository.dayName(day.time));
            ((ConditionIconView) item.findViewById(R.id.day_icon)).setWeatherCode(day.weatherCode);
            ((TextView) item.findViewById(R.id.day_condition))
                    .setText(NativeCore.condition(day.weatherCode));
            ((TextView) item.findViewById(R.id.day_rain)).setText(
                    String.format(Locale.US, "%.0f%%", valid(day.precipitationProbability, 0)));
            ((TextView) item.findViewById(R.id.day_high)).setText(formatTemp(day.temperatureMax));
            ((TextView) item.findViewById(R.id.day_low)).setText(formatTemp(day.temperatureMin));
            ((RangeBarView) item.findViewById(R.id.day_range)).setRange(
                    (float) day.temperatureMin, (float) day.temperatureMax,
                    (float) scaleMin, (float) scaleMax);
            final TextView detail = item.findViewById(R.id.day_detail);
            double dayPressureMin = Double.NaN;
            double dayPressureMax = Double.NaN;
            for (WeatherData.Hour h : weather.hours) {
                if (h.time != null && day.time != null && h.time.startsWith(day.time)) {
                    double p = h.pressureMsl;
                    if (!Double.isNaN(p)) {
                        dayPressureMin = Double.isNaN(dayPressureMin) ? p : Math.min(dayPressureMin, p);
                        dayPressureMax = Double.isNaN(dayPressureMax) ? p : Math.max(dayPressureMax, p);
                    }
                }
            }
            String pressureRange = Double.isNaN(dayPressureMin) ? "—"
                    : NativeCore.formatPressureText(dayPressureMin, store.getPressureUnit())
                            + " / " + NativeCore.formatPressureText(dayPressureMax,
                                    store.getPressureUnit());
            detail.setText("rain " + rainText(day.precipitationProbability,
                    day.precipitationSum)
                    + "\npressure " + pressureRange + "\nsunrise "
                    + WeatherRepository.clockTime(day.sunrise) + " · sunset "
                    + WeatherRepository.clockTime(day.sunset) + " · daylight "
                    + String.format(Locale.US, "%.1f h", valid(day.daylightDuration, 0) / 3600.0));
            item.setOnClickListener(new View.OnClickListener() {
                @Override
                public void onClick(View v) {
                    detail.setVisibility(detail.getVisibility() == View.VISIBLE
                            ? View.GONE : View.VISIBLE);
                }
            });
            dailyContainer.addView(item);
        }
    }

    private void renderDetails(WeatherData weather, WeatherData.Current now,
            WeatherData.Day today, double currentHpa) {
        detailsGrid.removeAllViews();
        addDetail(getString(R.string.humidity),
                String.format(Locale.US, "%.0f%%", valid(now.humidity, 0)));
        addDetail(getString(R.string.dew_point), formatTemp(dewPoint(now.temperature, now.humidity)));
        addDetail(getString(R.string.wind), formatWind(now.windSpeed) + " "
                + compass(now.windDirection) + " · gust " + formatWind(now.windGusts));
        addDetail(getString(R.string.uv_index), today == null ? "—"
                : String.format(Locale.US, "%.1f", valid(today.uvIndexMax, 0)));
        addDetail(getString(R.string.cloud_cover),
                String.format(Locale.US, "%.0f%%", valid(now.cloudCover, 0)));
        addDetail(getString(R.string.precipitation),
                String.format(Locale.US, "%.1f mm", valid(now.precipitation, 0)));
        addDetail("Rain today", today == null ? "—"
                : String.format(Locale.US, "%.1f mm", valid(today.precipitationSum, 0)));
        addDetail(getString(R.string.sunrise), today == null ? "—"
                : WeatherRepository.clockTime(today.sunrise));
        addDetail(getString(R.string.sunset), today == null ? "—"
                : WeatherRepository.clockTime(today.sunset));
        addDetail(getString(R.string.daylight), today == null ? "—"
                : String.format(Locale.US, "%.1f h", valid(today.daylightDuration, 0) / 3600.0));
        addDetail(getString(R.string.visibility), visibilityText(weather, now));
        addDetail(getString(R.string.sea_level),
                NativeCore.formatPressureText(currentHpa, store.getPressureUnit()));
        addDetail(getString(R.string.surface_pressure),
                Double.isNaN(now.surfacePressure) ? "—"
                        : NativeCore.formatPressureText(now.surfacePressure,
                                store.getPressureUnit()));
        if (extras != null && !Double.isNaN(extras.pm25)) {
            addDetail("Air quality", Extras.airCategory(extras.pm25)
                    + String.format(Locale.US, " · PM2.5 %.0f µg/m³", extras.pm25));
        }
        double phase = extras != null ? extras.moonPhase : Extras.moonPhaseNow();
        StringBuilder moon = new StringBuilder(Extras.moonName(phase))
                .append(" ").append(Extras.moonLit(phase)).append("%");
        if (extras != null && extras.moonrise != null) moon.append(" · rise ").append(extras.moonrise);
        if (extras != null && extras.moonset != null) moon.append(" · set ").append(extras.moonset);
        addDetail("Moon", moon.toString());
        addDetail(getString(R.string.data_source), "met-no".equals(weather.provider)
                ? getString(R.string.provider_met_no) : getString(R.string.provider_open_meteo));
        addDetail("Coordinates", String.format(Locale.US, "%.3f, %.3f",
                valid(weather.latitude, 0), valid(weather.longitude, 0)));
        addDetail("Elevation", String.format(Locale.US, "%.0f m", valid(weather.elevation, 0)));
    }

    private void addDetail(String label, String value) {
        TextView labelView = new TextView(this);
        labelView.setText(label);
        labelView.setTextSize(12f);
        labelView.setTextColor(new ThemeColors(this).textSecondary);
        GridLayout.LayoutParams lp = new GridLayout.LayoutParams();
        lp.width = 0;
        lp.columnSpec = GridLayout.spec(GridLayout.UNDEFINED, 1f);
        lp.setMargins(0, 4, 0, 4);
        detailsGrid.addView(labelView, lp);

        TextView valueView = new TextView(this);
        valueView.setText(value);
        valueView.setTextSize(13f);
        valueView.setTextColor(new ThemeColors(this).textPrimary);
        GridLayout.LayoutParams vp = new GridLayout.LayoutParams();
        vp.width = 0;
        vp.columnSpec = GridLayout.spec(GridLayout.UNDEFINED, 1f);
        vp.setMargins(0, 4, 0, 4);
        detailsGrid.addView(valueView, vp);
    }

    private String formatTemp(double celsius) {
        if (Double.isNaN(celsius)) {
            return "—";
        }
        if (store.getTempUnit() == 1) {
            return String.format(Locale.US, "%.0f°F", celsius * 9.0 / 5.0 + 32.0);
        }
        return String.format(Locale.US, "%.0f°C", celsius);
    }

    private String formatWind(double kmh) {
        if (Double.isNaN(kmh)) {
            return "—";
        }
        switch (store.getWindUnit()) {
            case 1:
                return String.format(Locale.US, "%.0f mph", kmh * 0.621371);
            case 2:
                return String.format(Locale.US, "%.1f m/s", kmh / 3.6);
            default:
                return String.format(Locale.US, "%.0f km/h", kmh);
        }
    }

    private static String signed(double value) {
        return String.format(Locale.US, "%+.1f hPa", value);
    }

    private static double valid(double value, double fallback) {
        return Double.isNaN(value) ? fallback : value;
    }

    private static String rainText(double probability, double millimetres) {
        return String.format(Locale.US, "%.0f%% · %.1f mm",
                valid(probability, 0), valid(millimetres, 0));
    }

    /** Shrinks the large temperature only as far as needed to stay on one line. */
    private void fitTemperatureText() {
        temperature.post(new Runnable() {
            @Override
            public void run() {
                float size = 52f;
                temperature.setTextSize(TypedValue.COMPLEX_UNIT_SP, size);
                int available = temperature.getWidth() - temperature.getPaddingLeft()
                        - temperature.getPaddingRight();
                if (available <= 0) {
                    return;
                }
                Paint paint = temperature.getPaint();
                String text = temperature.getText().toString();
                while (size > 28f && paint.measureText(text) > available) {
                    size -= 2f;
                    temperature.setTextSize(TypedValue.COMPLEX_UNIT_SP, size);
                }
            }
        });
    }

    private static double dewPoint(double temp, double humidity) {
        if (Double.isNaN(temp) || Double.isNaN(humidity)) {
            return Double.NaN;
        }
        double a = 17.62;
        double b = 243.12;
        double gamma = Math.log(Math.max(1.0, humidity) / 100.0)
                + a * temp / (b + temp);
        return b * gamma / (a - gamma);
    }

    private static String compass(double degrees) {
        if (Double.isNaN(degrees)) {
            return "";
        }
        String[] points = { "N", "NE", "E", "SE", "S", "SW", "W", "NW" };
        int index = (int) Math.floor(((degrees % 360) + 360) % 360 / 45.0 + 0.5) % 8;
        return points[index];
    }

    private String visibilityText(WeatherData weather, WeatherData.Current now) {
        WeatherData.Hour hour = findHour(weather, now.time);
        double metres = hour == null ? Double.NaN : hour.visibility;
        if (Double.isNaN(metres)) {
            return "—";
        }
        return String.format(Locale.US, "%.1f km", metres / 1000.0);
    }

    private static WeatherData.Hour findHour(WeatherData weather, String time) {
        int index = findHourIndex(weather, time);
        return index < 0 ? null : weather.hours.get(index);
    }

    private static int findHourIndex(WeatherData weather, String time) {
        if (time == null || time.length() < 13 || weather.hours.isEmpty()) {
            return 0;
        }
        String prefix = time.substring(0, 13);
        for (int i = 0; i < weather.hours.size(); i++) {
            String candidate = weather.hours.get(i).time;
            if (candidate != null && candidate.length() >= 13 && candidate.startsWith(prefix)) {
                return i;
            }
        }
        return 0;
    }

    private static WeatherData.Hour hourAt(WeatherData weather, int index) {
        if (index < 0 || index >= weather.hours.size()) {
            return null;
        }
        return weather.hours.get(index);
    }

    private static double hourPressure(WeatherData weather, int index, double fallback) {
        WeatherData.Hour hour = hourAt(weather, index);
        return hour == null ? fallback : valid(hour.pressureMsl, fallback);
    }

    /** Today's date (yyyy-MM-dd) at the forecast place, from the device clock. */
    private static String placeToday(WeatherData weather) {
        java.text.SimpleDateFormat f = new java.text.SimpleDateFormat("yyyy-MM-dd", Locale.US);
        if (weather.utcOffsetSeconds != null) {
            f.setTimeZone(new java.util.SimpleTimeZone(weather.utcOffsetSeconds * 1000, "place"));
        }
        return f.format(new java.util.Date());
    }

    /** Rain-soon note, official warnings, air quality and moon; at most every 10 minutes. */
    private void loadExtras(boolean force) {
        final double lat = store.getLat();
        final double lon = store.getLon();
        String key = String.format(Locale.US, "%.3f,%.3f", lat, lon);
        boolean fresh = extras != null && key.equals(extrasKey)
                && System.currentTimeMillis() - extras.fetchedAt < 10 * 60 * 1000L;
        if (extrasLoading || (fresh && !force)) {
            return;
        }
        if (!key.equals(extrasKey)) {
            extras = null;
        }
        extrasLoading = true;
        final String requestKey = key;
        final int offset = data != null && data.utcOffsetSeconds != null ? data.utcOffsetSeconds
                : java.util.TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 1000;
        extrasExecutor.execute(new Runnable() {
            @Override
            public void run() {
                final Extras loaded = Extras.fetch(lat, lon, offset);
                ui.post(new Runnable() {
                    @Override
                    public void run() {
                        extrasLoading = false;
                        if (isFinishing() || isDestroyed()) return;
                        extras = loaded;
                        extrasKey = requestKey;
                        if (data != null) {
                            render(data, showingCache);
                        }
                    }
                });
            }
        });
    }

    private void applyExtrasNotice() {
        String place = String.format(Locale.US, "%.3f,%.3f", store.getLat(), store.getLon());
        if (extras == null || !place.equals(extrasKey)) {
            banner.setNotice(null, 0, null);
            return;
        }
        StringBuilder text = new StringBuilder();
        if (!extras.warnings.isEmpty()) {
            text.append("⚠ ").append(extras.warnings.get(0)[0]);
            if (extras.warnings.size() > 1) {
                text.append("  +").append(extras.warnings.size() - 1).append(" more");
            }
        }
        if (extras.rainNote != null) {
            if (text.length() > 0) text.append("\n");
            text.append("☂ ").append(extras.rainNote);
        }
        if (text.length() == 0) {
            banner.setNotice(null, 0, null);
            return;
        }
        int color = !extras.warnings.isEmpty() ? 0xFFB45309 : 0xFF1E5BB8;
        banner.setNotice(text.toString(), color, new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                showExtrasDialog();
            }
        });
    }

    private void showExtrasDialog() {
        if (extras == null) return;
        final List<String[]> rows = new java.util.ArrayList<>();
        if (extras.rainNote != null) {
            rows.add(new String[] {"☂ " + extras.rainNote + "\n" + extras.rainDetail, ""});
        }
        for (String[] w : extras.warnings) {
            rows.add(new String[] {"⚠ " + w[0] + "  ›", w[1]});
        }
        String[] labels = new String[rows.size()];
        for (int i = 0; i < labels.length; i++) labels[i] = rows.get(i)[0];
        String title = extras.warnings.isEmpty() ? "Rain soon"
                : "Bureau of Meteorology warnings · " + extras.warningsState;
        new AlertDialog.Builder(this)
                .setTitle(title)
                .setItems(labels, new android.content.DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(android.content.DialogInterface dialog, int which) {
                        String link = rows.get(which)[1];
                        if (link != null && link.length() > 0) {
                            try {
                                startActivity(new Intent(Intent.ACTION_VIEW,
                                        android.net.Uri.parse(link)));
                            } catch (Exception ignored) {
                            }
                        }
                    }
                })
                .setPositiveButton("Close", null)
                .show();
    }

    /** Icon row under Details: weather maps and the temperature graph. */
    private void setupMapButtons() {
        int[] ids = {R.id.map_btn_baro, R.id.map_btn_wind, R.id.map_btn_sat, R.id.map_btn_rain};
        int[] modes = {WeatherMapView.MODE_BARO, WeatherMapView.MODE_WIND,
                WeatherMapView.MODE_SAT, WeatherMapView.MODE_RAIN};
        for (int i = 0; i < ids.length; i++) {
            final int mode = modes[i];
            View button = findViewById(ids[i]);
            if (button == null) {
                continue;
            }
            button.setOnClickListener(new View.OnClickListener() {
                @Override
                public void onClick(View v) {
                    Intent intent = new Intent(MainActivity.this, MapActivity.class);
                    intent.putExtra(MapActivity.EXTRA_MODE, mode);
                    // "Show forecast here" on the map returns like a search result.
                    startActivityForResult(intent, REQUEST_SEARCH);
                }
            });
        }
        View temp = findViewById(R.id.map_btn_temp);
        if (temp != null) {
            temp.setOnClickListener(new View.OnClickListener() {
                @Override
                public void onClick(View v) {
                    startActivity(new Intent(MainActivity.this, TempActivity.class));
                }
            });
        }
    }

    private static WeatherData.Day findDay(WeatherData weather, String time) {
        if (time == null || time.length() < 10) {
            return weather.days.isEmpty() ? null : weather.days.get(0);
        }
        String date = time.substring(0, 10);
        for (WeatherData.Day day : weather.days) {
            if (date.equals(day.time)) {
                return day;
            }
        }
        return weather.days.isEmpty() ? null : weather.days.get(weather.days.size() - 1);
    }

    private static float[] collect24h(WeatherData weather, int nowIndex, double fallback) {
        int start = Math.max(0, nowIndex - 23);
        int end = Math.min(weather.hours.size() - 1, nowIndex);
        int count = Math.max(0, end - start + 1);
        float[] values = new float[count];
        for (int i = 0; i < count; i++) {
            values[i] = (float) hourPressure(weather, start + i, fallback);
        }
        return values;
    }

    private static float min(float[] values) {
        if (values.length == 0) {
            return 0f;
        }
        float result = values[0];
        for (float value : values) {
            result = Math.min(result, value);
        }
        return result;
    }

    private static float max(float[] values) {
        if (values.length == 0) {
            return 0f;
        }
        float result = values[0];
        for (float value : values) {
            result = Math.max(result, value);
        }
        return result;
    }
}
