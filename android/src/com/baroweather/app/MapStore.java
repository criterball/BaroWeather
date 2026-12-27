package com.baroweather.app;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Comparator;
import java.util.List;

/**
 * Forecast pressure, wind and cloud on a world lattice of 2.5 degree points.
 * Only the points a view needs are downloaded, and each is kept for an hour.
 *
 * Open-Meteo counts every point as a request and allows about 600 a minute,
 * so full detail is used around the place and when zoomed in, and 5 degree
 * spacing elsewhere (the points between are interpolated in {@link #compose}).
 * Used from the UI thread only; points are never changed once stored.
 */
final class MapStore {
    static final double STEP = 2.5;
    /** Lattice size: longitudes from 180 W, latitudes from 85 S to 85 N. */
    static final int LON_N = 144;
    static final int LAT_N = 69;
    static final double LAT_MIN = -85;
    /** The full-detail box around the place: 65 degrees of longitude, 45 of latitude. */
    static final int BOX_COLS = 27;
    static final int BOX_ROWS = 19;
    /** Most points in one download (the full-detail box). */
    static final int BATCH = BOX_COLS * BOX_ROWS;
    /** A view needing no more points than this is loaded in full detail anywhere. */
    private static final int FINE_LIMIT = 300;
    static final long MAX_AGE_MS = 60L * 60L * 1000L;
    /** Values per point and time: pressure, u, v, speed, cloud. */
    static final int FIELDS = 5;
    private static final int MAGIC = 0x42574D31;

    /** Points just downloaded: nodes are {row, col}, values [frame * FIELDS + field]. */
    static final class Batch {
        long[] times;
        List<int[]> nodes;
        float[][] values;
        long fetchedAt;
    }

    private long[] times = new long[0];
    private final float[][] points = new float[LAT_N * LON_N][];
    private final long[] fetched = new long[LAT_N * LON_N];

    boolean isEmpty() {
        return times.length == 0;
    }

    private static int mod(int a, int n) {
        return ((a % n) + n) % n;
    }

    private static int slot(int row, int col) {
        return row * LON_N + mod(col, LON_N);
    }

    static double latOfRow(int row) {
        return LAT_MIN + row * STEP;
    }

    /** Longitude of a column, always -180..180. */
    static double lonOfCol(int col) {
        return mod(col, LON_N) * STEP - 180;
    }

    /** South-west corner of the full-detail box: snapped to 5 degrees so nearby places share points. */
    static double[] originFor(double lat, double lon) {
        double cLat = Math.max(-55, Math.min(55, Math.round(lat / 5.0) * 5.0));
        double cLon = Math.round(lon / 5.0) * 5.0;
        return new double[] {cLat - (BOX_ROWS - 1) * STEP / 2.0, cLon - (BOX_COLS - 1) * STEP / 2.0};
    }

    /**
     * Rows and columns covering a view {west, north, east, south}, on 5 degree
     * lines and a little larger than the view: {r0, r1, c0, c1}.
     */
    static int[] window(double[] view) {
        return new int[] {
                Math.max(0, Math.min(LAT_N - 3, down(view[3] - STEP - LAT_MIN))),
                Math.max(2, Math.min(LAT_N - 1, up(view[1] + STEP - LAT_MIN))),
                down(view[0] - STEP + 180),
                up(view[2] + STEP + 180)};
    }

    private static int down(double degrees) {
        return (int) Math.floor(degrees / 5) * 2;
    }

    private static int up(double degrees) {
        return (int) Math.ceil(degrees / 5) * 2;
    }

    /**
     * Points still to download for a view, the most useful first: the
     * full-detail box around the place, then outwards from the view's middle.
     */
    List<int[]> missing(double[] view, double placeLat, double placeLon, long now) {
        int[] w = window(view);
        boolean fineView = (w[1] - w[0] + 1) * (w[3] - w[2] + 1) <= FINE_LIMIT;
        double[] origin = originFor(placeLat, placeLon);
        int br = (int) Math.round((origin[0] - LAT_MIN) / STEP);
        int bc = (int) Math.round((origin[1] + 180) / STEP);
        double midR = ((view[1] + view[3]) / 2 - LAT_MIN) / STEP;
        double midC = ((view[0] + view[2]) / 2 + 180) / STEP;
        List<double[]> found = new ArrayList<>();
        for (int r = w[0]; r <= w[1]; r++) {
            for (int c = w[2]; c <= Math.min(w[3], w[2] + LON_N - 1); c++) {
                boolean boxed = r >= br && r < br + BOX_ROWS && mod(c - bc, LON_N) < BOX_COLS;
                if (!(boxed || fineView || (mod(r, 2) == 0 && mod(c, 2) == 0))) continue;
                int i = slot(r, c);
                if (points[i] != null && now - fetched[i] < MAX_AGE_MS) continue;
                found.add(new double[] {boxed ? 0 : 1, Math.hypot(r - midR, c - midC), r, c});
            }
        }
        Collections.sort(found, new Comparator<double[]>() {
            @Override
            public int compare(double[] a, double[] b) {
                int first = Double.compare(a[0], b[0]);
                return first != 0 ? first : Double.compare(a[1], b[1]);
            }
        });
        List<int[]> out = new ArrayList<>(found.size());
        for (double[] f : found) {
            out.add(new int[] {(int) f[2], (int) f[3]});
        }
        return out;
    }

    /** Add points. True when the forecast times changed (a new day), which drops everything older. */
    boolean merge(Batch b) {
        boolean reset = !Arrays.equals(times, b.times);
        if (reset) {
            times = b.times;
            Arrays.fill(points, null);
        }
        for (int i = 0; i < b.values.length; i++) {
            int[] n = b.nodes.get(i);
            points[slot(n[0], n[1])] = b.values[i];
            fetched[slot(n[0], n[1])] = b.fetchedAt;
        }
        return reset;
    }

    /** The forecast for a window, with the points between 5 degree ones interpolated. */
    MapGrid compose(int[] w) {
        MapGrid g = new MapGrid();
        g.window = w;
        g.rows = w[1] - w[0] + 1;
        g.cols = w[3] - w[2] + 1;
        g.south = latOfRow(w[0]);
        g.west = w[2] * STEP - 180;
        g.times = times;
        int n = g.rows * g.cols;
        float[][][] fields = new float[FIELDS][times.length][n];
        for (int r = 0; r < g.rows; r++) {
            for (int c = 0; c < g.cols; c++) {
                float[] p = points[slot(w[0] + r, w[2] + c)];
                int i = r * g.cols + c;
                for (int k = 0; k < FIELDS; k++) {
                    for (int f = 0; f < times.length; f++) {
                        fields[k][f][i] = p == null ? Float.NaN : p[f * FIELDS + k];
                    }
                }
            }
        }
        for (int k = 0; k < FIELDS; k++) {
            for (float[] frame : fields[k]) {
                fillBetween(frame, g.rows, g.cols);
                for (int i = 0; i < n && k >= 3; i++) {
                    if (frame[i] < 0) frame[i] = 0;
                    if (k == 4 && frame[i] > 100) frame[i] = 100;
                }
            }
        }
        g.pressure = fields[0];
        g.u = fields[1];
        g.v = fields[2];
        g.speed = fields[3];
        g.cloud = fields[4];
        return g;
    }

    /** Fill gaps between points at 5 degree spacing: along the even rows, then between the rows. */
    private static void fillBetween(float[] g, int rows, int cols) {
        for (int r = 0; r < rows; r += 2) {
            for (int c = 1; c < cols - 1; c += 2) {
                int i = r * cols + c;
                if (Float.isNaN(g[i])) {
                    g[i] = middle(c >= 3 ? g[i - 3] : Float.NaN, g[i - 1], g[i + 1],
                            c + 3 < cols ? g[i + 3] : Float.NaN);
                }
            }
        }
        for (int r = 1; r < rows - 1; r += 2) {
            for (int c = 0; c < cols; c++) {
                int i = r * cols + c;
                if (Float.isNaN(g[i])) {
                    g[i] = middle(r >= 3 ? g[i - 3 * cols] : Float.NaN, g[i - cols], g[i + cols],
                            r + 3 < rows ? g[i + 3 * cols] : Float.NaN);
                }
            }
        }
    }

    /** Smooth (cubic) middle value where both outer neighbours are known, else the average. */
    private static float middle(float o0, float a, float b, float o1) {
        float cubic = (9f * (a + b) - (o0 + o1)) / 16f;
        return Float.isNaN(cubic) ? (a + b) / 2f : cubic;
    }

    /** A copy that another thread may save while this one goes on being filled. */
    MapStore snapshot() {
        MapStore s = new MapStore();
        s.times = times;
        System.arraycopy(points, 0, s.points, 0, points.length);
        System.arraycopy(fetched, 0, s.fetched, 0, fetched.length);
        return s;
    }

    byte[] toBytes() throws Exception {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        DataOutputStream out = new DataOutputStream(bytes);
        out.writeInt(MAGIC);
        out.writeInt(times.length);
        for (long t : times) out.writeLong(t);
        for (int i = 0; i < points.length; i++) {
            if (points[i] == null) continue;
            out.writeInt(i);
            out.writeLong(fetched[i]);
            for (float v : points[i]) out.writeFloat(v);
        }
        out.flush();
        return bytes.toByteArray();
    }

    /** Points saved earlier that are still under an hour old; null when there are none. */
    static MapStore fromBytes(byte[] bytes, long now) throws Exception {
        DataInputStream in = new DataInputStream(new ByteArrayInputStream(bytes));
        if (in.readInt() != MAGIC) return null;
        int frames = in.readInt();
        if (frames <= 0 || frames > 200) return null;
        MapStore s = new MapStore();
        s.times = new long[frames];
        for (int i = 0; i < frames; i++) s.times[i] = in.readLong();
        boolean any = false;
        while (in.available() >= 12 + frames * FIELDS * 4) {
            int i = in.readInt();
            long at = in.readLong();
            float[] v = new float[frames * FIELDS];
            for (int k = 0; k < v.length; k++) v[k] = in.readFloat();
            if (i < 0 || i >= s.points.length || at > now || now - at >= MAX_AGE_MS) continue;
            s.points[i] = v;
            s.fetched[i] = at;
            any = true;
        }
        return any ? s : null;
    }
}
