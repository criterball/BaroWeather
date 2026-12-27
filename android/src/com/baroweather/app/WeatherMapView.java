package com.baroweather.app;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.LinearGradient;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PorterDuff;
import android.graphics.PorterDuffXfermode;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Shader;
import android.util.AttributeSet;
import android.view.GestureDetector;
import android.view.MotionEvent;
import android.view.ScaleGestureDetector;
import android.view.View;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Random;

/**
 * Weather map in Web Mercator: land outlines, a shaded forecast field
 * (pressure, wind speed or cloud) with isobars and H/L centres, moving
 * wind streaks, and image layers (satellite picture, radar tiles).
 * Positions use "Mercator degrees": x = longitude, y = Mercator latitude.
 */
public final class WeatherMapView extends View {
    public static final int MODE_BARO = 0;
    public static final int MODE_WIND = 1;
    public static final int MODE_SKY = 2;
    public static final int MODE_SAT = 3;
    public static final int MODE_RAIN = 4;

    public interface Listener {
        void onMapTap(double lat, double lon);

        void onViewportChanged();
    }

    /** An image placed on the map by its Mercator-degree bounds. */
    public static final class Overlay {
        final Bitmap bitmap;
        final double west, north, east, south; // x and Mercator-y bounds

        public Overlay(Bitmap bitmap, double west, double north, double east, double south) {
            this.bitmap = bitmap;
            this.west = west;
            this.north = north;
            this.east = east;
            this.south = south;
        }
    }

    private final float density;
    private final ThemeColors colors;
    private final Paint landFill = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint landStroke = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint isobarPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint labelPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint labelBg = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint hlPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint markerPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint bitmapPaint = new Paint(Paint.FILTER_BITMAP_FLAG);
    private final Paint trailPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint fadePaint = new Paint();
    private final Paint arrowPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint legendPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint legendText = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint gridPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Matrix toScreen = new Matrix();
    private final ScaleGestureDetector scaleDetector;
    private final GestureDetector gestureDetector;
    private final Random random = new Random();

    private Listener listener;
    private MapGrid grid;
    private double time;
    private int mode = MODE_BARO;
    private int windUnit;
    private boolean reduceMotion;
    private String overlayLabel = "";
    private List<Overlay> overlays = new ArrayList<>();
    private float overlayAlpha = 1f;

    private double placeLat = Double.NaN;
    private double placeLon = Double.NaN;
    private double tapLat = Double.NaN;
    private double tapLon = Double.NaN;

    // Viewport: centre in Mercator degrees and pixels per degree.
    private double cx;
    private double cy;
    private double scale;
    private double fitScale;
    private boolean fitted;

    /** Widest view, in degrees of longitude (the world is never shown twice). */
    private static final double MAX_VIEW_LON = 340;

    private Path landMerc;
    private double landWest;
    private double landEast;
    private final Path landScreen = new Path();
    private boolean viewportDirty = true;

    private Bitmap shade;
    private boolean shadeDirty = true;
    private int[] shadePixels;

    private float[][] isoMerc;       // per level: x1,y1,x2,y2 in Mercator degrees
    private int[] isoLevels;
    private float[] isoScreen = new float[0];
    private final List<float[]> highsLows = new ArrayList<>(); // {lat, lon, value, isHigh}
    private boolean contourDirty = true;

    // Wind streaks.
    private Bitmap trails;
    private Canvas trailCanvas;
    private float[] px;
    private float[] py;
    private int[] age;

    public WeatherMapView(Context context) {
        this(context, null);
    }

    public WeatherMapView(Context context, AttributeSet attrs) {
        super(context, attrs);
        density = getResources().getDisplayMetrics().density;
        colors = new ThemeColors(context);
        landFill.setStyle(Paint.Style.FILL);
        landStroke.setStyle(Paint.Style.STROKE);
        landStroke.setStrokeWidth(1.1f * density);
        landStroke.setStrokeJoin(Paint.Join.ROUND);
        isobarPaint.setStyle(Paint.Style.STROKE);
        isobarPaint.setStrokeWidth(1.4f * density);
        isobarPaint.setColor(0xE6FFFFFF);
        labelPaint.setTextSize(10.5f * density);
        labelPaint.setColor(0xFFFFFFFF);
        labelPaint.setTextAlign(Paint.Align.CENTER);
        labelBg.setColor(0xB0101C2C);
        hlPaint.setTextAlign(Paint.Align.CENTER);
        hlPaint.setFakeBoldText(true);
        trailPaint.setStrokeWidth(1.3f);
        trailPaint.setStrokeCap(Paint.Cap.ROUND);
        trailPaint.setColor(0xFFFFFFFF);
        fadePaint.setXfermode(new PorterDuffXfermode(PorterDuff.Mode.DST_IN));
        fadePaint.setColor(Color.argb(232, 0, 0, 0));
        arrowPaint.setStyle(Paint.Style.STROKE);
        arrowPaint.setStrokeWidth(1.5f * density);
        arrowPaint.setColor(0xEEFFFFFF);
        arrowPaint.setStrokeCap(Paint.Cap.ROUND);
        legendText.setTextSize(10.5f * density);
        legendText.setColor(0xFFFFFFFF);
        legendText.setShadowLayer(2f * density, 0, 0, 0xFF000000);
        gridPaint.setStyle(Paint.Style.STROKE);
        gridPaint.setStrokeWidth(0.6f * density);
        gridPaint.setColor(0x22FFFFFF);
        LandShapes.load(context);

        scaleDetector = new ScaleGestureDetector(context,
                new ScaleGestureDetector.SimpleOnScaleGestureListener() {
                    @Override
                    public boolean onScale(ScaleGestureDetector detector) {
                        zoomAt(detector.getScaleFactor(), detector.getFocusX(), detector.getFocusY());
                        return true;
                    }
                });
        gestureDetector = new GestureDetector(context, new GestureDetector.SimpleOnGestureListener() {
            @Override
            public boolean onDown(MotionEvent e) {
                return true;
            }

            @Override
            public boolean onScroll(MotionEvent e1, MotionEvent e2, float dx, float dy) {
                cx += dx / scale;
                cy -= dy / scale;
                clampViewport();
                viewportChanged();
                return true;
            }

            @Override
            public boolean onDoubleTap(MotionEvent e) {
                zoomAt(2f, e.getX(), e.getY());
                return true;
            }

            @Override
            public boolean onSingleTapConfirmed(MotionEvent e) {
                double lon = lonAt(e.getX());
                double lat = latAt(e.getY());
                tapLat = lat;
                tapLon = lon;
                invalidate();
                if (listener != null) {
                    listener.onMapTap(lat, normLon(lon));
                }
                return true;
            }
        });
    }

    // ---- public API ------------------------------------------------------

    public void setListener(Listener listener) {
        this.listener = listener;
    }

    public void setPlace(double lat, double lon) {
        placeLat = lat;
        placeLon = lon;
        invalidate();
    }

    public void setWindUnit(int unit) {
        windUnit = unit;
    }

    public void setReduceMotion(boolean reduce) {
        reduceMotion = reduce;
    }

    /** New forecast data for the view; the view itself stays where it is. */
    public void setGrid(MapGrid grid) {
        this.grid = grid;
        shadeDirty = true;
        contourDirty = true;
        invalidate();
    }

    /** True once the view has its size and position. */
    public boolean isReady() {
        return fitted && getWidth() > 0;
    }

    public MapGrid getGrid() {
        return grid;
    }

    public void setTime(double time) {
        if (Math.abs(this.time - time) > 1e-4) {
            this.time = time;
            shadeDirty = true;
            contourDirty = true;
            invalidate();
        }
    }

    public void setMode(int mode) {
        if (this.mode != mode) {
            this.mode = mode;
            shadeDirty = true;
            contourDirty = true;
            clearTrails();
            invalidate();
        }
    }

    public int getMode() {
        return mode;
    }

    public void setOverlays(List<Overlay> overlays, float alpha, String label) {
        this.overlays = overlays == null ? new ArrayList<Overlay>() : overlays;
        this.overlayAlpha = alpha;
        this.overlayLabel = label == null ? "" : label;
        invalidate();
    }

    public void clearTap() {
        tapLat = Double.NaN;
        tapLon = Double.NaN;
        invalidate();
    }

    /** Current view bounds: west, north(lat), east, south(lat). */
    public double[] visibleBounds() {
        return new double[] {lonAt(0), latAt(0), lonAt(getWidth()), latAt(getHeight())};
    }

    /** Pixels per Mercator degree (for picking a tile zoom). */
    public double pixelsPerDegree() {
        return scale;
    }

    // ---- projection ------------------------------------------------------

    static double mercY(double lat) {
        double clamped = Math.max(-85, Math.min(85, lat));
        return Math.toDegrees(Math.log(Math.tan(Math.PI / 4 + Math.toRadians(clamped) / 2)));
    }

    static double latOf(double my) {
        return Math.toDegrees(2 * Math.atan(Math.exp(Math.toRadians(my))) - Math.PI / 2);
    }

    private static double normLon(double lon) {
        while (lon > 180) lon -= 360;
        while (lon < -180) lon += 360;
        return lon;
    }

    private double lonAt(float sx) {
        return cx + (sx - getWidth() / 2.0) / scale;
    }

    private double latAt(float sy) {
        return latOf(cy - (sy - getHeight() / 2.0) / scale);
    }

    private float sxOf(double x) {
        return (float) ((x - cx) * scale + getWidth() / 2.0);
    }

    private float syOf(double my) {
        return (float) ((cy - my) * scale + getHeight() / 2.0);
    }

    /** Longitude moved by whole turns so it is nearest the view centre. */
    private double nearLon(double lon) {
        while (lon - cx > 180) lon -= 360;
        while (lon - cx < -180) lon += 360;
        return lon;
    }


    private void fit() {
        double west, east, south, north;
        if (!Double.isNaN(placeLat)) {
            double[] origin = MapStore.originFor(placeLat, placeLon);
            south = origin[0];
            west = origin[1];
            east = west + (MapStore.BOX_COLS - 1) * MapStore.STEP;
            north = south + (MapStore.BOX_ROWS - 1) * MapStore.STEP;
        } else {
            west = 105;
            east = 170;
            south = -50;
            north = -5;
        }
        double ms = mercY(south);
        double mn = mercY(north);
        cx = (west + east) / 2;
        cy = (ms + mn) / 2;
        fitScale = Math.min(getWidth() / (east - west), getHeight() / (mn - ms));
        // On a tall phone, fill more of the height rather than leaving bands.
        fitScale = Math.max(fitScale, getWidth() / (east - west) * 0.95);
        scale = fitScale;
        fitted = true;
        viewportChanged();
    }

    private void zoomAt(float factor, float fx, float fy) {
        double lon = lonAt(fx);
        double my = cy - (fy - getHeight() / 2.0) / scale;
        double widest = Math.max(fitScale * 0.6, getWidth() / MAX_VIEW_LON);
        double newScale = Math.max(widest, Math.min(fitScale * 14, scale * factor));
        cx = lon - (fx - getWidth() / 2.0) / newScale;
        cy = my + (fy - getHeight() / 2.0) / newScale;
        scale = newScale;
        clampViewport();
        viewportChanged();
    }

    private void clampViewport() {
        cy = Math.max(mercY(-80), Math.min(mercY(80), cy));
    }

    private void viewportChanged() {
        viewportDirty = true;
        shadeDirty = true;
        clearTrails();
        invalidate();
        if (listener != null) {
            listener.onViewportChanged();
        }
    }

    // ---- layout ----------------------------------------------------------

    @Override
    protected void onSizeChanged(int w, int h, int oldw, int oldh) {
        super.onSizeChanged(w, h, oldw, oldh);
        if (w <= 0 || h <= 0) {
            return;
        }
        if (!fitted || oldw == 0) {
            fit();
        } else {
            viewportChanged();
        }
        trails = null;
        shade = null;
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        boolean a = scaleDetector.onTouchEvent(event);
        boolean b = gestureDetector.onTouchEvent(event);
        if (event.getPointerCount() > 1 || scaleDetector.isInProgress()) {
            getParent().requestDisallowInterceptTouchEvent(true);
        }
        return a || b || super.onTouchEvent(event);
    }

    // ---- drawing ---------------------------------------------------------

    @Override
    protected void onDraw(Canvas canvas) {
        int w = getWidth();
        int h = getHeight();
        if (w == 0 || h == 0) {
            return;
        }
        if (!fitted) {
            fit();
        }
        boolean earth = mode == MODE_SKY || mode == MODE_SAT || mode == MODE_RAIN;
        int ocean = earth ? 0xFF0F2A46 : darker(colors.background, 0.82f);
        int land = earth ? 0xFF2F4A35 : colors.surfaceRaised;
        canvas.drawColor(ocean);
        if (viewportDirty) {
            updateLandScreen();
            viewportDirty = false;
        }
        landFill.setColor(land);
        canvas.drawPath(landScreen, landFill);

        if (grid != null && (mode == MODE_BARO || mode == MODE_WIND || mode == MODE_SKY)) {
            drawShade(canvas);
        }
        for (Overlay o : overlays) {
            RectF dst = new RectF(sxOf(nearLon(o.west)), syOf(o.north),
                    sxOf(nearLon(o.west) + (o.east - o.west)), syOf(o.south));
            bitmapPaint.setAlpha((int) (overlayAlpha * 255));
            canvas.drawBitmap(o.bitmap, null, dst, bitmapPaint);
        }

        landStroke.setColor(mode == MODE_SAT ? 0xCCFFE082 : 0xB0FFFFFF);
        canvas.drawPath(landScreen, landStroke);

        if (grid != null && mode == MODE_BARO) {
            drawIsobars(canvas);
        }
        if (grid != null && mode == MODE_WIND) {
            if (reduceMotion) {
                drawArrows(canvas);
            } else {
                drawStreaks(canvas);
                postInvalidateOnAnimation();
            }
        }
        drawMarkers(canvas);
        drawLegend(canvas);
    }

    private static int darker(int color, float f) {
        return Color.rgb((int) (Color.red(color) * f), (int) (Color.green(color) * f),
                (int) (Color.blue(color) * f));
    }

    private void updateLandScreen() {
        double west = lonAt(0);
        double east = lonAt(getWidth());
        if (landMerc == null || west < landWest || east > landEast) {
            landWest = west - 40;
            landEast = east + 40;
            landMerc = buildLand(landWest, landEast);
        }
        toScreen.reset();
        toScreen.setScale((float) scale, (float) -scale);
        toScreen.postTranslate((float) (getWidth() / 2.0 - cx * scale),
                (float) (getHeight() / 2.0 + cy * scale));
        landMerc.transform(toScreen, landScreen);
    }

    /** Land rings between two longitudes, shifted across the date line where needed. */
    private Path buildLand(double west, double east) {
        Path path = new Path();
        float[][] rings = LandShapes.rings;
        float[][] bounds = LandShapes.bounds;
        if (rings == null) {
            return path;
        }
        double turn = Math.round((west + east) / 2 / 360) * 360;
        double[] shifts = {turn, turn + 360, turn - 360};
        for (int i = 0; i < rings.length; i++) {
            float[] b = bounds[i];
            for (double shift : shifts) {
                if (b[2] + shift < west || b[0] + shift > east) {
                    continue;
                }
                float[] r = rings[i];
                for (int k = 0; k < r.length; k += 2) {
                    float x = (float) (r[k] + shift);
                    float y = (float) mercY(r[k + 1]);
                    if (k == 0) {
                        path.moveTo(x, y);
                    } else {
                        path.lineTo(x, y);
                    }
                }
                path.close();
            }
        }
        return path;
    }

    // Shaded field ---------------------------------------------------------

    private static final float[] BARO_STOPS = {970, 985, 1000, 1010, 1020, 1035};
    private static final int[] BARO_COLORS = {0xFF6A1B9A, 0xFFC62828, 0xFFEF8A4A, 0xFF8F9BA6,
            0xFF4E9CD0, 0xFF1F4E9C};
    private static final float[] WIND_STOPS = {0, 10, 20, 30, 40, 55, 70, 90, 120};
    private static final int[] WIND_COLORS = {0xFF1B3B6F, 0xFF1F6FB2, 0xFF18A39A, 0xFF6CC04A,
            0xFFE6D43A, 0xFFF39C32, 0xFFE5483A, 0xFFB0247A, 0xFF6B1D8A};

    private static int ramp(float v, float[] stops, int[] cols) {
        if (v <= stops[0]) return cols[0];
        for (int i = 1; i < stops.length; i++) {
            if (v <= stops[i]) {
                float t = (v - stops[i - 1]) / (stops[i] - stops[i - 1]);
                int a = cols[i - 1];
                int b = cols[i];
                return Color.rgb(
                        (int) (Color.red(a) + (Color.red(b) - Color.red(a)) * t),
                        (int) (Color.green(a) + (Color.green(b) - Color.green(a)) * t),
                        (int) (Color.blue(a) + (Color.blue(b) - Color.blue(a)) * t));
            }
        }
        return cols[cols.length - 1];
    }

    private void drawShade(Canvas canvas) {
        int ds = 4;
        int bw = Math.max(1, getWidth() / ds);
        int bh = Math.max(1, getHeight() / ds);
        if (shade == null || shade.getWidth() != bw || shade.getHeight() != bh) {
            shade = Bitmap.createBitmap(bw, bh, Bitmap.Config.ARGB_8888);
            shadePixels = new int[bw * bh];
            shadeDirty = true;
        }
        if (shadeDirty) {
            double[] cols = new double[bw];
            double[] rows = new double[bh];
            for (int x = 0; x < bw; x++) {
                cols[x] = grid.colOf(lonAt(x * ds + ds / 2f));
            }
            for (int y = 0; y < bh; y++) {
                rows[y] = grid.rowOf(latAt(y * ds + ds / 2f));
            }
            float[][] field = mode == MODE_BARO ? grid.pressure
                    : mode == MODE_WIND ? grid.speed : grid.cloud;
            for (int y = 0; y < bh; y++) {
                for (int x = 0; x < bw; x++) {
                    float v = grid.sample(field, time, rows[y], cols[x]);
                    int c;
                    if (Float.isNaN(v)) {
                        c = 0;
                    } else if (mode == MODE_BARO) {
                        c = (ramp(v, BARO_STOPS, BARO_COLORS) & 0x00FFFFFF) | 0x80000000;
                    } else if (mode == MODE_WIND) {
                        c = (ramp(v, WIND_STOPS, WIND_COLORS) & 0x00FFFFFF) | 0xA8000000;
                    } else {
                        int a = (int) (Math.max(0, Math.min(100, v)) * 2.3f);
                        c = (a << 24) | 0x00F4F7FA;
                    }
                    shadePixels[y * bw + x] = c;
                }
            }
            shade.setPixels(shadePixels, 0, bw, 0, 0, bw, bh);
            shadeDirty = false;
        }
        bitmapPaint.setAlpha(255);
        canvas.drawBitmap(shade, null, new Rect(0, 0, bw * ds, bh * ds), bitmapPaint);
    }

    // Isobars --------------------------------------------------------------

    private void computeContours() {
        float[] f = grid.frameAt(grid.pressure, time);
        int up = 4;
        int rows = grid.rows;
        int cols = grid.cols;
        int rr = (rows - 1) * up + 1;
        int cc = (cols - 1) * up + 1;
        float[] fine = new float[rr * cc];
        float min = Float.MAX_VALUE;
        float max = -Float.MAX_VALUE;
        for (int r = 0; r < rr; r++) {
            for (int c = 0; c < cc; c++) {
                float v = bicubic(f, rows, cols, r / (double) up, c / (double) up);
                fine[r * cc + c] = v;
                if (!Float.isNaN(v)) {
                    min = Math.min(min, v);
                    max = Math.max(max, v);
                }
            }
        }
        List<Integer> levels = new ArrayList<>();
        for (int level = min > max ? 0 : (int) Math.ceil(min / 4f) * 4; level <= max; level += 4) {
            levels.add(level);
        }
        isoLevels = new int[levels.size()];
        isoMerc = new float[levels.size()][];
        double step = MapGrid.STEP / up;
        for (int li = 0; li < levels.size(); li++) {
            float level = levels.get(li);
            isoLevels[li] = levels.get(li);
            FloatList seg = new FloatList();
            for (int r = 0; r < rr - 1; r++) {
                for (int c = 0; c < cc - 1; c++) {
                    float a = fine[r * cc + c];          // bottom-left
                    float b = fine[r * cc + c + 1];      // bottom-right
                    float d = fine[(r + 1) * cc + c];    // top-left
                    float e = fine[(r + 1) * cc + c + 1];// top-right
                    if (Float.isNaN(a) || Float.isNaN(b) || Float.isNaN(d) || Float.isNaN(e)) {
                        continue;
                    }
                    int idx = (a > level ? 1 : 0) | (b > level ? 2 : 0)
                            | (e > level ? 4 : 0) | (d > level ? 8 : 0);
                    if (idx == 0 || idx == 15) {
                        continue;
                    }
                    // Edge crossing points (row, col) in fine-grid units.
                    double[] bottom = {r, c + frac(a, b, level)};
                    double[] right = {r + frac(b, e, level), c + 1};
                    double[] top = {r + 1, c + frac(d, e, level)};
                    double[] left = {r + frac(a, d, level), c};
                    double[][] pairs;
                    switch (idx) {
                        case 1: case 14: pairs = new double[][] {left, bottom}; break;
                        case 2: case 13: pairs = new double[][] {bottom, right}; break;
                        case 3: case 12: pairs = new double[][] {left, right}; break;
                        case 4: case 11: pairs = new double[][] {top, right}; break;
                        case 6: case 9: pairs = new double[][] {bottom, top}; break;
                        case 7: case 8: pairs = new double[][] {left, top}; break;
                        case 5: pairs = new double[][] {left, top, bottom, right}; break;
                        case 10: pairs = new double[][] {left, bottom, top, right}; break;
                        default: pairs = new double[0][]; break;
                    }
                    for (double[] p : pairs) {
                        seg.add((float) (grid.west + p[1] * step));
                        seg.add((float) mercY(grid.south + p[0] * step));
                    }
                }
            }
            isoMerc[li] = seg.toArray();
        }
        // Highs and lows: local extremes on the raw grid.
        highsLows.clear();
        int rad = 3;
        for (int r = 1; r < rows - 1; r++) {
            for (int c = 1; c < cols - 1; c++) {
                float v = f[r * cols + c];
                // Not beside a part that is still loading: the real extreme may lie there.
                boolean known = true;
                for (int k = 0; k < 9; k++) {
                    known &= !Float.isNaN(f[(r - 1 + k / 3) * cols + c - 1 + k % 3]);
                }
                if (!known) continue;
                boolean isMax = v >= 1012;
                boolean isMin = v <= 1010;
                for (int dr = -rad; dr <= rad && (isMax || isMin); dr++) {
                    for (int dc = -rad; dc <= rad; dc++) {
                        int r2 = r + dr;
                        int c2 = c + dc;
                        if ((dr == 0 && dc == 0) || r2 < 0 || c2 < 0
                                || r2 >= rows || c2 >= cols) continue;
                        float o = f[r2 * cols + c2];
                        if (Float.isNaN(o)) continue;
                        boolean earlier = dr < 0 || (dr == 0 && dc < 0);
                        if (o > v || (o == v && earlier)) isMax = false;
                        if (o < v || (o == v && earlier)) isMin = false;
                    }
                }
                if (isMax || isMin) {
                    highsLows.add(new float[] {(float) (grid.south + r * MapGrid.STEP),
                            (float) (grid.west + c * MapGrid.STEP), v, isMax ? 1 : 0});
                }
            }
        }
        contourDirty = false;
    }

    private static double frac(float a, float b, float level) {
        if (a == b) return 0.5;
        return Math.max(0, Math.min(1, (level - a) / (b - a)));
    }

    /** Catmull-Rom interpolation of the coarse grid for smooth isobars. */
    private static float bicubic(float[] g, int rows, int cols, double row, double col) {
        int r1 = (int) Math.floor(row);
        int c1 = (int) Math.floor(col);
        double fr = row - r1;
        double fc = col - c1;
        double[] colVals = new double[4];
        for (int i = -1; i <= 2; i++) {
            int r = Math.max(0, Math.min(rows - 1, r1 + i));
            double p0 = g[r * cols + Math.max(0, Math.min(cols - 1, c1 - 1))];
            double p1 = g[r * cols + Math.max(0, Math.min(cols - 1, c1))];
            double p2 = g[r * cols + Math.max(0, Math.min(cols - 1, c1 + 1))];
            double p3 = g[r * cols + Math.max(0, Math.min(cols - 1, c1 + 2))];
            colVals[i + 1] = cr(p0, p1, p2, p3, fc);
        }
        return (float) cr(colVals[0], colVals[1], colVals[2], colVals[3], fr);
    }

    private static double cr(double p0, double p1, double p2, double p3, double t) {
        return 0.5 * ((2 * p1) + (-p0 + p2) * t + (2 * p0 - 5 * p1 + 4 * p2 - p3) * t * t
                + (-p0 + 3 * p1 - 3 * p2 + p3) * t * t * t);
    }

    private void drawIsobars(Canvas canvas) {
        if (contourDirty) {
            computeContours();
        }
        // Whole turns that bring the grid next to the view.
        double turn = Math.round((cx - (grid.west + grid.east()) / 2) / 360) * 360;
        List<float[]> placed = new ArrayList<>();
        float minGap = 150 * density;
        float inset = 28 * density;
        for (int li = 0; li < isoMerc.length; li++) {
            float[] src = isoMerc[li];
            if (src.length == 0) continue;
            if (isoScreen.length < src.length) {
                isoScreen = new float[src.length];
            }
            for (int i = 0; i < src.length; i += 2) {
                isoScreen[i] = sxOf(src[i] + turn);
                isoScreen[i + 1] = syOf(src[i + 1]);
            }
            boolean major = isoLevels[li] % 8 == 0;
            isobarPaint.setStrokeWidth((major ? 1.6f : 1.0f) * density);
            isobarPaint.setColor(major ? 0xF0FFFFFF : 0xA8FFFFFF);
            canvas.drawLines(isoScreen, 0, src.length, isobarPaint);
            if (!major) continue;
            // Labels along the line, spread out.
            int count = 0;
            for (int i = 0; i + 3 < src.length && count < 4; i += 4 * 6) {
                float mx = (isoScreen[i] + isoScreen[i + 2]) / 2;
                float my = (isoScreen[i + 1] + isoScreen[i + 3]) / 2;
                if (mx < inset || my < inset || mx > getWidth() - inset
                        || my > getHeight() - inset * 2) continue;
                boolean ok = true;
                for (float[] p : placed) {
                    float ddx = p[0] - mx;
                    float ddy = p[1] - my;
                    if (ddx * ddx + ddy * ddy < minGap * minGap) {
                        ok = false;
                        break;
                    }
                }
                if (!ok) continue;
                placed.add(new float[] {mx, my});
                String text = String.valueOf(isoLevels[li]);
                float tw = labelPaint.measureText(text) / 2 + 4 * density;
                canvas.drawRoundRect(new RectF(mx - tw, my - 8 * density, mx + tw,
                        my + 6 * density), 5 * density, 5 * density, labelBg);
                canvas.drawText(text, mx, my + 3.5f * density, labelPaint);
                count++;
            }
        }
        for (float[] hl : highsLows) {
            float sx = sxOf(hl[1] + turn);
            float sy = syOf(mercY(hl[0]));
            if (sx < -40 || sy < -40 || sx > getWidth() + 40 || sy > getHeight() + 40) continue;
            boolean high = hl[3] > 0;
            hlPaint.setTextSize(30 * density);
            hlPaint.setColor(high ? 0xFF64B5F6 : 0xFFFF6E6E);
            hlPaint.setShadowLayer(3 * density, 0, 0, 0xFF000000);
            canvas.drawText(high ? "H" : "L", sx, sy + 8 * density, hlPaint);
            hlPaint.setTextSize(11 * density);
            hlPaint.setColor(0xFFFFFFFF);
            canvas.drawText(String.format(Locale.US, "%.0f", hl[2]), sx, sy + 22 * density, hlPaint);
        }
    }

    // Wind -----------------------------------------------------------------

    private void clearTrails() {
        if (trailCanvas != null) {
            trailCanvas.drawColor(0, PorterDuff.Mode.CLEAR);
        }
        px = null;
    }

    private void drawStreaks(Canvas canvas) {
        int tw = Math.max(1, getWidth() / 2);
        int th = Math.max(1, getHeight() / 2);
        if (trails == null || trails.getWidth() != tw || trails.getHeight() != th) {
            trails = Bitmap.createBitmap(tw, th, Bitmap.Config.ARGB_8888);
            trailCanvas = new Canvas(trails);
            px = null;
        }
        int n = Math.max(500, Math.min(2600, getWidth() * getHeight() / 1400));
        if (px == null || px.length != n) {
            px = new float[n];
            py = new float[n];
            age = new int[n];
            for (int i = 0; i < n; i++) {
                respawn(i, tw, th);
                age[i] = random.nextInt(80);
            }
        }
        trailCanvas.drawPaint(fadePaint);
        float k = 0.022f * density;   // half-res pixels per km/h per frame
        for (int i = 0; i < n; i++) {
            double lon = lonAt(px[i] * 2);
            double lat = latAt(py[i] * 2);
            double row = grid.rowOf(lat);
            double col = grid.colOf(lon);
            float u = grid.sample(grid.u, time, row, col);
            float v = grid.sample(grid.v, time, row, col);
            if (Float.isNaN(u) || Float.isNaN(v) || age[i] > 90) {
                respawn(i, tw, th);
                continue;
            }
            float nx = px[i] + u * k;
            float ny = py[i] - v * k;
            float spd = (float) Math.sqrt(u * u + v * v);
            trailPaint.setAlpha((int) Math.min(255, 90 + spd * 3));
            trailCanvas.drawLine(px[i], py[i], nx, ny, trailPaint);
            px[i] = nx;
            py[i] = ny;
            age[i]++;
            if (nx < 0 || ny < 0 || nx > tw || ny > th) {
                respawn(i, tw, th);
            }
        }
        bitmapPaint.setAlpha(255);
        canvas.drawBitmap(trails, null, new Rect(0, 0, tw * 2, th * 2), bitmapPaint);
    }

    private void respawn(int i, int tw, int th) {
        px[i] = random.nextFloat() * tw;
        py[i] = random.nextFloat() * th;
        age[i] = 0;
    }

    private void drawArrows(Canvas canvas) {
        float gap = 46 * density;
        for (float y = gap / 2; y < getHeight(); y += gap) {
            for (float x = gap / 2; x < getWidth(); x += gap) {
                double row = grid.rowOf(latAt(y));
                double col = grid.colOf(lonAt(x));
                float u = grid.sample(grid.u, time, row, col);
                float v = grid.sample(grid.v, time, row, col);
                if (Float.isNaN(u) || Float.isNaN(v)) continue;
                float spd = (float) Math.sqrt(u * u + v * v);
                if (spd < 1) continue;
                float len = Math.min(gap * 0.45f, (6 + spd * 0.35f) * density);
                float dx = u / spd * len;
                float dy = -v / spd * len;
                float x0 = x - dx / 2, y0 = y - dy / 2, x1 = x + dx / 2, y1 = y + dy / 2;
                canvas.drawLine(x0, y0, x1, y1, arrowPaint);
                float ax = -dx / len * 5 * density;
                float ay = -dy / len * 5 * density;
                canvas.drawLine(x1, y1, x1 + ax - ay * 0.6f, y1 + ay + ax * 0.6f, arrowPaint);
                canvas.drawLine(x1, y1, x1 + ax + ay * 0.6f, y1 + ay - ax * 0.6f, arrowPaint);
            }
        }
    }

    // Markers and legend ---------------------------------------------------

    private void drawMarkers(Canvas canvas) {
        if (!Double.isNaN(placeLat)) {
            float sx = sxOf(nearLon(placeLon));
            float sy = syOf(mercY(placeLat));
            markerPaint.setStyle(Paint.Style.FILL);
            markerPaint.setColor(0xFFFFFFFF);
            canvas.drawCircle(sx, sy, 4.5f * density, markerPaint);
            markerPaint.setStyle(Paint.Style.STROKE);
            markerPaint.setStrokeWidth(2.2f * density);
            markerPaint.setColor(colors.accent);
            canvas.drawCircle(sx, sy, 8f * density, markerPaint);
        }
        if (!Double.isNaN(tapLat)) {
            float sx = sxOf(nearLon(tapLon));
            float sy = syOf(mercY(tapLat));
            markerPaint.setStyle(Paint.Style.STROKE);
            markerPaint.setStrokeWidth(2f * density);
            markerPaint.setColor(colors.warm);
            float r = 9 * density;
            canvas.drawLine(sx - r, sy, sx - r / 3, sy, markerPaint);
            canvas.drawLine(sx + r / 3, sy, sx + r, sy, markerPaint);
            canvas.drawLine(sx, sy - r, sx, sy - r / 3, markerPaint);
            canvas.drawLine(sx, sy + r / 3, sx, sy + r, markerPaint);
        }
    }

    private void drawLegend(Canvas canvas) {
        float left = 12 * density;
        float barW = Math.min(220 * density, getWidth() * 0.55f);
        float barH = 8 * density;
        float bottom = getHeight() - 12 * density;
        float top = bottom - barH;
        String title;
        float[] stops;
        int[] cols;
        String[] labels;
        switch (mode) {
            case MODE_BARO:
                title = "Pressure (hPa) · isobars every 4 hPa";
                stops = BARO_STOPS;
                cols = BARO_COLORS;
                labels = new String[] {"970", "1000", "1035"};
                break;
            case MODE_WIND:
                title = "Wind speed (" + windUnitLabel() + ")";
                stops = WIND_STOPS;
                cols = WIND_COLORS;
                labels = new String[] {wind(0), wind(40), wind(120)};
                break;
            case MODE_SKY:
                title = "Cloud cover";
                stops = new float[] {0, 100};
                cols = new int[] {0xFF0F2A46, 0xFFF4F7FA};
                labels = new String[] {"clear", "50%", "overcast"};
                break;
            case MODE_RAIN:
                title = overlayLabel;
                stops = new float[] {0, 1, 2, 3, 4};
                cols = new int[] {0xFF88DDEE, 0xFF0099CC, 0xFFFFEE00, 0xFFFF4400, 0xFFC10087};
                labels = new String[] {"light", "", "heavy"};
                break;
            default:
                title = overlayLabel;
                stops = null;
                cols = null;
                labels = null;
                break;
        }
        if (stops != null) {
            float[] pos = new float[stops.length];
            for (int i = 0; i < stops.length; i++) {
                pos[i] = (stops[i] - stops[0]) / (stops[stops.length - 1] - stops[0]);
            }
            legendPaint.setShader(new LinearGradient(left, 0, left + barW, 0, cols, pos,
                    Shader.TileMode.CLAMP));
            canvas.drawRoundRect(new RectF(left, top, left + barW, bottom), barH / 2, barH / 2,
                    legendPaint);
            legendText.setTextAlign(Paint.Align.LEFT);
            canvas.drawText(labels[0], left, top - 4 * density, legendText);
            legendText.setTextAlign(Paint.Align.CENTER);
            canvas.drawText(labels[1], left + barW / 2, top - 4 * density, legendText);
            legendText.setTextAlign(Paint.Align.RIGHT);
            canvas.drawText(labels[2], left + barW, top - 4 * density, legendText);
            top -= 18 * density;
        }
        if (title != null && title.length() > 0) {
            legendText.setTextAlign(Paint.Align.LEFT);
            canvas.drawText(title, left, top - 4 * density, legendText);
        }
    }

    private String windUnitLabel() {
        return windUnit == 1 ? "mph" : windUnit == 2 ? "m/s" : "km/h";
    }

    private String wind(double kmh) {
        switch (windUnit) {
            case 1: return String.format(Locale.US, "%.0f", kmh * 0.621371);
            case 2: return String.format(Locale.US, "%.0f", kmh / 3.6);
            default: return String.format(Locale.US, "%.0f", kmh);
        }
    }

    /** Small growable float array. */
    private static final class FloatList {
        float[] data = new float[256];
        int size;

        void add(float v) {
            if (size == data.length) {
                float[] bigger = new float[data.length * 2];
                System.arraycopy(data, 0, bigger, 0, size);
                data = bigger;
            }
            data[size++] = v;
        }

        float[] toArray() {
            float[] out = new float[size];
            System.arraycopy(data, 0, out, 0, size);
            return out;
        }
    }
}
