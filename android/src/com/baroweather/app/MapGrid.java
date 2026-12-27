package com.baroweather.app;

import android.content.Context;

import org.json.JSONArray;
import org.json.JSONObject;
import org.json.JSONTokener;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.List;
import java.util.Locale;
import java.util.zip.GZIPInputStream;

/**
 * The forecast pressure, wind and cloud around the current view, 4 days ahead
 * in 3-hour steps, cut out of {@link MapStore}; and the Open-Meteo download
 * (one POST request for many points). Drawn by {@link WeatherMapView}.
 */
final class MapGrid {
    static final double STEP = MapStore.STEP;
    private static final String CACHE_FILE = "map_points.bin";
    private static final String OLD_CACHE_FILE = "map_grid.json";

    /** Reports download progress (bytes so far) from the worker thread. */
    interface Progress {
        void onBytes(long bytes);
    }

    /** The service's request limit is reached; try again after this many seconds. */
    static final class BusyException extends Exception {
        final int seconds;

        BusyException(int seconds) {
            super("The forecast service needs a pause");
            this.seconds = seconds;
        }
    }

    int[] window;                   // {r0, r1, c0, c1} of MapStore
    int rows;
    int cols;
    double south;
    double west;
    long[] times = new long[0];     // unix seconds (UTC)
    float[][] pressure;             // [frame][row * cols + col] hPa; NaN where not loaded yet
    float[][] u;                    // km/h towards east
    float[][] v;                    // km/h towards north
    float[][] speed;                // km/h
    float[][] cloud;                // percent

    int frames() {
        return times.length;
    }

    double north() {
        return south + (rows - 1) * STEP;
    }

    double east() {
        return west + (cols - 1) * STEP;
    }

    /** Points saved by an earlier visit (under an hour old), or an empty store. */
    static MapStore loadCache(Context context) {
        new File(context.getCacheDir(), OLD_CACHE_FILE).delete();   // cache of version 0.5.1
        File cache = new File(context.getCacheDir(), CACHE_FILE);
        if (cache.exists()) {
            try {
                MapStore s = MapStore.fromBytes(readAll(new FileInputStream(cache), null),
                        System.currentTimeMillis());
                if (s != null) return s;
            } catch (Exception ignored) {
                // Damaged cache: start empty.
            }
        }
        return new MapStore();
    }

    static void saveCache(Context context, MapStore store) {
        try {
            byte[] bytes = store.toBytes();
            File tmp = new File(context.getCacheDir(), CACHE_FILE + ".tmp");
            OutputStream out = new FileOutputStream(tmp);
            out.write(bytes);
            out.close();
            tmp.renameTo(new File(context.getCacheDir(), CACHE_FILE));
        } catch (Exception ignored) {
            // Cache is optional.
        }
    }

    static MapStore.Batch download(List<int[]> nodes, Progress progress) throws Exception {
        StringBuilder lats = new StringBuilder();
        StringBuilder lons = new StringBuilder();
        for (int[] n : nodes) {
            if (lats.length() > 0) {
                lats.append(',');
                lons.append(',');
            }
            lats.append(String.format(Locale.US, "%.1f", MapStore.latOfRow(n[0])));
            lons.append(String.format(Locale.US, "%.1f", MapStore.lonOfCol(n[1])));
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
            if (status == 429) {
                InputStream err = connection.getErrorStream();
                String why = "";
                if (err != null) {
                    String ec = connection.getContentEncoding();
                    if (ec != null && ec.toLowerCase(Locale.US).contains("gzip")) {
                        err = new GZIPInputStream(err);
                    }
                    why = new String(readAll(err, null), "UTF-8").toLowerCase(Locale.US);
                }
                throw new BusyException(why.contains("hourly") || why.contains("daily") ? 15 * 60 : 62);
            }
            if (status < 200 || status >= 300) {
                throw new IllegalStateException("Map data service returned HTTP " + status);
            }
            InputStream in = connection.getInputStream();
            String enc = connection.getContentEncoding();
            if (enc != null && enc.toLowerCase(Locale.US).contains("gzip")) {
                in = new GZIPInputStream(in);
            }
            return parse(new String(readAll(in, progress), "UTF-8"), nodes, System.currentTimeMillis());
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

    static MapStore.Batch parse(String body, List<int[]> nodes, long fetchedAt) throws Exception {
        // One point comes back as an object, several as a list.
        Object root = new JSONTokener(body).nextValue();
        JSONArray data = root instanceof JSONArray ? (JSONArray) root : new JSONArray().put(root);
        if (data.length() != nodes.size()) {
            throw new IllegalStateException("Unexpected number of map points " + data.length());
        }
        JSONArray t0 = data.getJSONObject(0).getJSONObject("hourly").getJSONArray("time");
        MapStore.Batch b = new MapStore.Batch();
        b.nodes = nodes;
        b.fetchedAt = fetchedAt;
        b.times = new long[t0.length()];
        for (int i = 0; i < b.times.length; i++) {
            b.times[i] = t0.getLong(i);
        }
        b.values = new float[data.length()][b.times.length * MapStore.FIELDS];
        for (int p = 0; p < b.values.length; p++) {
            JSONObject hourly = data.getJSONObject(p).getJSONObject("hourly");
            JSONArray pr = hourly.getJSONArray("pressure_msl");
            JSONArray sp = hourly.getJSONArray("wind_speed_10m");
            JSONArray dir = hourly.getJSONArray("wind_direction_10m");
            JSONArray cl = hourly.getJSONArray("cloud_cover");
            float[] out = b.values[p];
            for (int f = 0; f < b.times.length; f++) {
                float s = num(sp, f);
                float d = (float) Math.toRadians(num(dir, f));
                int i = f * MapStore.FIELDS;
                out[i] = num(pr, f);
                // Direction is where the wind comes FROM.
                out[i + 1] = (float) (-s * Math.sin(d));
                out[i + 2] = (float) (-s * Math.cos(d));
                out[i + 3] = s;
                out[i + 4] = num(cl, f);
            }
        }
        return b;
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
        double d = (lon - west) % 360;
        return (d < 0 ? d + 360 : d) / STEP;
    }

    double rowOf(double lat) {
        return (Math.max(MapStore.LAT_MIN, Math.min(-MapStore.LAT_MIN, lat)) - south) / STEP;
    }

    /** Field value at a fractional time, bilinear in space and linear in time; NaN outside. */
    float sample(float[][] field, double time, double row, double col) {
        if (row < 0 || col < 0 || row > rows - 1 || col > cols - 1 || field == null) {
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

    private float bilinear(float[] g, double row, double col) {
        int r0 = Math.min(rows - 2, (int) row);
        int c0 = Math.min(cols - 2, (int) col);
        float fr = (float) (row - r0);
        float fc = (float) (col - c0);
        float a = g[r0 * cols + c0];
        float b = g[r0 * cols + c0 + 1];
        float c = g[(r0 + 1) * cols + c0];
        float d = g[(r0 + 1) * cols + c0 + 1];
        return (a * (1 - fc) + b * fc) * (1 - fr) + (c * (1 - fc) + d * fc) * fr;
    }

    /** One time frame of a field (blended between frames), for contouring. */
    float[] frameAt(float[][] field, double time) {
        int f0 = (int) Math.max(0, Math.min(frames() - 1, Math.floor(time)));
        int f1 = Math.min(frames() - 1, f0 + 1);
        float ft = (float) Math.max(0, Math.min(1, time - f0));
        float[] out = new float[rows * cols];
        for (int i = 0; i < out.length; i++) {
            float a = field[f0][i];
            out[i] = (ft == 0f) ? a : a + (field[f1][i] - a) * ft;
        }
        return out;
    }
}
