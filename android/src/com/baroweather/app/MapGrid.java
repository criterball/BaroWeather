package com.baroweather.app;

import android.content.Context;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.Locale;
import java.util.zip.GZIPInputStream;

/**
 * A regular latitude/longitude grid of forecast pressure, wind and cloud
 * around the current place, 4 days ahead in 3-hour steps (Open-Meteo,
 * one POST request for all points). Drawn by {@link WeatherMapView}.
 */
final class MapGrid {
    static final double STEP = 2.5;
    static final int COLS = 27;     // 65 degrees of longitude
    static final int ROWS = 19;     // 45 degrees of latitude
    private static final long MAX_AGE_MS = 60L * 60L * 1000L;
    private static final String CACHE_FILE = "map_grid.json";

    /** Reports download progress (bytes so far) from the worker thread. */
    interface Progress {
        void onBytes(long bytes);
    }

    double south;
    double west;
    long[] times = new long[0];     // unix seconds (UTC)
    float[][] pressure;             // [frame][row * COLS + col] hPa
    float[][] u;                    // km/h towards east
    float[][] v;                    // km/h towards north
    float[][] speed;                // km/h
    float[][] cloud;                // percent
    long fetchedAt;

    int frames() {
        return times.length;
    }

    double north() {
        return south + (ROWS - 1) * STEP;
    }

    double east() {
        return west + (COLS - 1) * STEP;
    }

    /** Grid origin (south-west corner) for a place: snapped to 5 degrees so nearby places share a cache. */
    static double[] originFor(double lat, double lon) {
        double cLat = Math.max(-55, Math.min(55, Math.round(lat / 5.0) * 5.0));
        double cLon = Math.round(lon / 5.0) * 5.0;
        return new double[] {cLat - (ROWS - 1) * STEP / 2.0, cLon - (COLS - 1) * STEP / 2.0};
    }

    static MapGrid load(Context context, double lat, double lon, boolean force, Progress progress)
            throws Exception {
        double[] origin = originFor(lat, lon);
        File cache = new File(context.getCacheDir(), CACHE_FILE);
        if (!force && cache.exists()) {
            try {
                MapGrid cached = parse(readFile(cache));
                if (Math.abs(cached.south - origin[0]) < 1e-6
                        && Math.abs(cached.west - origin[1]) < 1e-6
                        && System.currentTimeMillis() - cached.fetchedAt < MAX_AGE_MS) {
                    return cached;
                }
            } catch (Exception ignored) {
                // Old or corrupt cache: download again.
            }
        }
        String raw = download(origin[0], origin[1], progress);
        JSONObject wrapped = new JSONObject();
        wrapped.put("south", origin[0]);
        wrapped.put("west", origin[1]);
        wrapped.put("fetched", System.currentTimeMillis());
        String body = wrapped.toString();
        // {"south":..,"west":..,"fetched":..,"data":[...]} without re-serialising the big array.
        body = body.substring(0, body.length() - 1) + ",\"data\":" + raw + "}";
        MapGrid grid = parse(body);
        try {
            OutputStream out = new FileOutputStream(cache);
            out.write(body.getBytes("UTF-8"));
            out.close();
        } catch (Exception ignored) {
            // Cache is optional.
        }
        return grid;
    }

    private static String download(double south, double west, Progress progress) throws Exception {
        StringBuilder lats = new StringBuilder();
        StringBuilder lons = new StringBuilder();
        for (int r = 0; r < ROWS; r++) {
            for (int c = 0; c < COLS; c++) {
                if (lats.length() > 0) {
                    lats.append(',');
                    lons.append(',');
                }
                double lon = west + c * STEP;
                if (lon > 180) lon -= 360;
                if (lon < -180) lon += 360;
                lats.append(String.format(Locale.US, "%.2f", south + r * STEP));
                lons.append(String.format(Locale.US, "%.2f", lon));
            }
        }
        String form = "latitude=" + lats + "&longitude=" + lons
                + "&hourly=pressure_msl,wind_speed_10m,wind_direction_10m,cloud_cover"
                + "&forecast_days=4&temporal_resolution=hourly_3&timezone=GMT"
                + "&wind_speed_unit=kmh&timeformat=unixtime";
        HttpURLConnection connection =
                (HttpURLConnection) new URL("https://api.open-meteo.com/v1/forecast").openConnection();
        connection.setConnectTimeout(15000);
        connection.setReadTimeout(60000);
        connection.setRequestMethod("POST");
        connection.setDoOutput(true);
        connection.setRequestProperty("Content-Type", "application/x-www-form-urlencoded");
        connection.setRequestProperty("User-Agent", WeatherRepository.APP_UA);
        connection.setRequestProperty("Accept-Encoding", "gzip");
        try {
            OutputStream out = connection.getOutputStream();
            out.write(form.getBytes("UTF-8"));
            out.close();
            int status = connection.getResponseCode();
            if (status < 200 || status >= 300) {
                throw new IllegalStateException("Map data service returned HTTP " + status);
            }
            InputStream in = connection.getInputStream();
            String enc = connection.getContentEncoding();
            if (enc != null && enc.toLowerCase(Locale.US).contains("gzip")) {
                in = new GZIPInputStream(in);
            }
            return new String(readAll(in, progress), "UTF-8");
        } finally {
            connection.disconnect();
        }
    }

    static byte[] readAll(InputStream in, Progress progress) throws Exception {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        byte[] buf = new byte[16384];
        int n;
        long total = 0;
        long lastReport = 0;
        while ((n = in.read(buf)) > 0) {
            bytes.write(buf, 0, n);
            total += n;
            if (progress != null && total - lastReport > 32768) {
                lastReport = total;
                progress.onBytes(total);
            }
        }
        in.close();
        if (progress != null) {
            progress.onBytes(total);
        }
        return bytes.toByteArray();
    }

    private static String readFile(File file) throws Exception {
        return new String(readAll(new FileInputStream(file), null), "UTF-8");
    }

    static MapGrid parse(String body) throws Exception {
        JSONObject root = new JSONObject(body);
        MapGrid g = new MapGrid();
        g.south = root.getDouble("south");
        g.west = root.getDouble("west");
        g.fetchedAt = root.getLong("fetched");
        JSONArray data = root.getJSONArray("data");
        if (data.length() != ROWS * COLS) {
            throw new IllegalStateException("Unexpected map grid size " + data.length());
        }
        JSONArray t0 = data.getJSONObject(0).getJSONObject("hourly").getJSONArray("time");
        int frames = t0.length();
        g.times = new long[frames];
        for (int i = 0; i < frames; i++) {
            g.times[i] = t0.getLong(i);
        }
        int n = ROWS * COLS;
        g.pressure = new float[frames][n];
        g.u = new float[frames][n];
        g.v = new float[frames][n];
        g.speed = new float[frames][n];
        g.cloud = new float[frames][n];
        for (int p = 0; p < n; p++) {
            JSONObject hourly = data.getJSONObject(p).getJSONObject("hourly");
            JSONArray pr = hourly.getJSONArray("pressure_msl");
            JSONArray sp = hourly.getJSONArray("wind_speed_10m");
            JSONArray dir = hourly.getJSONArray("wind_direction_10m");
            JSONArray cl = hourly.getJSONArray("cloud_cover");
            for (int f = 0; f < frames; f++) {
                g.pressure[f][p] = num(pr, f);
                float s = num(sp, f);
                float d = (float) Math.toRadians(num(dir, f));
                g.speed[f][p] = s;
                // Direction is where the wind comes FROM.
                g.u[f][p] = (float) (-s * Math.sin(d));
                g.v[f][p] = (float) (-s * Math.cos(d));
                g.cloud[f][p] = num(cl, f);
            }
        }
        return g;
    }

    private static float num(JSONArray a, int i) {
        if (i >= a.length() || a.isNull(i)) {
            return Float.NaN;
        }
        return (float) a.optDouble(i, Double.NaN);
    }

    /** Index of the frame nearest to the given time. */
    int frameNear(long unixSeconds) {
        int best = 0;
        for (int i = 1; i < times.length; i++) {
            if (Math.abs(times[i] - unixSeconds) < Math.abs(times[best] - unixSeconds)) {
                best = i;
            }
        }
        return best;
    }

    /** Fractional grid column/row for a position (may be outside the grid). */
    double colOf(double lon) {
        double d = lon - west;
        while (d < -180) d += 360;
        while (d > 180) d -= 360;
        return d / STEP;
    }

    double rowOf(double lat) {
        return (lat - south) / STEP;
    }

    /** Field value at a fractional time, bilinear in space and linear in time; NaN outside. */
    float sample(float[][] field, double time, double row, double col) {
        if (row < 0 || col < 0 || row > ROWS - 1 || col > COLS - 1 || field == null) {
            return Float.NaN;
        }
        int f0 = (int) Math.floor(time);
        if (f0 < 0) f0 = 0;
        if (f0 > frames() - 1) f0 = frames() - 1;
        int f1 = Math.min(frames() - 1, f0 + 1);
        float ft = (float) Math.max(0, Math.min(1, time - f0));
        float a = bilinear(field[f0], row, col);
        if (ft == 0f || f1 == f0) {
            return a;
        }
        return a + (bilinear(field[f1], row, col) - a) * ft;
    }

    private static float bilinear(float[] g, double row, double col) {
        int r0 = Math.min(ROWS - 2, (int) row);
        int c0 = Math.min(COLS - 2, (int) col);
        float fr = (float) (row - r0);
        float fc = (float) (col - c0);
        float a = g[r0 * COLS + c0];
        float b = g[r0 * COLS + c0 + 1];
        float c = g[(r0 + 1) * COLS + c0];
        float d = g[(r0 + 1) * COLS + c0 + 1];
        return (a * (1 - fc) + b * fc) * (1 - fr) + (c * (1 - fc) + d * fc) * fr;
    }

    /** One time frame of a field (blended between frames), for contouring. */
    float[] frameAt(float[][] field, double time) {
        int f0 = (int) Math.max(0, Math.min(frames() - 1, Math.floor(time)));
        int f1 = Math.min(frames() - 1, f0 + 1);
        float ft = (float) Math.max(0, Math.min(1, time - f0));
        float[] out = new float[ROWS * COLS];
        for (int i = 0; i < out.length; i++) {
            float a = field[f0][i];
            out[i] = (ft == 0f) ? a : a + (field[f1][i] - a) * ft;
        }
        return out;
    }
}
