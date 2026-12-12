package com.baroweather.app;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.DashPathEffect;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.view.GestureDetector;
import android.view.MotionEvent;
import android.view.ScaleGestureDetector;
import android.view.View;
import android.widget.OverScroller;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/**
 * Hour-by-hour temperature, feels-like and chance of rain. Drag to scroll
 * through the days, pinch to zoom the time axis in or out.
 */
public final class TempGraphView extends View {
    private final float density;
    private final float sp;
    private final ThemeColors colors;
    private final Paint line = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint feels = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint rain = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint text = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint grid = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint now = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint gutterBg = new Paint();
    private final Paint dot = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final ScaleGestureDetector scaleDetector;
    private final GestureDetector gestures;
    private final OverScroller scroller;

    private List<WeatherData.Hour> hours = new ArrayList<>();
    private int tempUnit;
    private float hourWidth;
    private final float minHourWidth;
    private final float maxHourWidth;
    private float offset;          // scroll position in content pixels

    public TempGraphView(Context context) {
        super(context);
        density = getResources().getDisplayMetrics().density;
        sp = getResources().getDisplayMetrics().scaledDensity;
        colors = new ThemeColors(context);
        hourWidth = 18 * density;
        minHourWidth = 5 * density;
        maxHourWidth = 70 * density;
        line.setStyle(Paint.Style.STROKE);
        line.setStrokeWidth(3f * density);
        line.setColor(colors.warm);
        line.setStrokeJoin(Paint.Join.ROUND);
        feels.setStyle(Paint.Style.STROKE);
        feels.setStrokeWidth(2f * density);
        feels.setColor(colors.accent);
        feels.setPathEffect(new DashPathEffect(new float[] {7 * density, 5 * density}, 0));
        fill.setStyle(Paint.Style.FILL);
        fill.setColor((colors.warm & 0x00FFFFFF) | 0x26000000);
        rain.setColor(0xAA3D8BFD);
        text.setColor(colors.textSecondary);
        text.setTextSize(14 * sp);
        grid.setColor(colors.divider);
        grid.setStrokeWidth(1);
        now.setColor(colors.textPrimary);
        now.setStrokeWidth(1.5f * density);
        gutterBg.setColor(colors.background);
        dot.setColor(colors.warm);
        scroller = new OverScroller(context);

        scaleDetector = new ScaleGestureDetector(context,
                new ScaleGestureDetector.SimpleOnScaleGestureListener() {
                    @Override
                    public boolean onScale(ScaleGestureDetector d) {
                        float old = hourWidth;
                        hourWidth = Math.max(minHourWidth, Math.min(maxHourWidth,
                                hourWidth * d.getScaleFactor()));
                        // Keep the hour under the fingers in place.
                        float focus = d.getFocusX() - gutter();
                        offset = (offset + focus) * hourWidth / old - focus;
                        clampOffset();
                        invalidate();
                        return true;
                    }
                });
        gestures = new GestureDetector(context, new GestureDetector.SimpleOnGestureListener() {
            @Override
            public boolean onDown(MotionEvent e) {
                scroller.forceFinished(true);
                return true;
            }

            @Override
            public boolean onScroll(MotionEvent e1, MotionEvent e2, float dx, float dy) {
                offset += dx;
                clampOffset();
                invalidate();
                return true;
            }

            @Override
            public boolean onFling(MotionEvent e1, MotionEvent e2, float vx, float vy) {
                scroller.fling((int) offset, 0, (int) -vx, 0, 0, (int) maxOffset(), 0, 0);
                postInvalidateOnAnimation();
                return true;
            }

            @Override
            public boolean onDoubleTap(MotionEvent e) {
                float old = hourWidth;
                hourWidth = hourWidth < 30 * density ? 44 * density : 14 * density;
                float focus = e.getX() - gutter();
                offset = (offset + focus) * hourWidth / old - focus;
                clampOffset();
                invalidate();
                return true;
            }
        });
    }

    public void setData(List<WeatherData.Hour> hours, int tempUnit) {
        this.hours = hours;
        this.tempUnit = tempUnit;
        offset = 0;
        invalidate();
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        scaleDetector.onTouchEvent(event);
        if (!scaleDetector.isInProgress()) {
            gestures.onTouchEvent(event);
        }
        return true;
    }

    @Override
    public void computeScroll() {
        if (scroller.computeScrollOffset()) {
            offset = scroller.getCurrX();
            clampOffset();
            postInvalidateOnAnimation();
        }
    }

    private float gutter() {
        return 44 * density;
    }

    private float maxOffset() {
        return Math.max(0, hours.size() * hourWidth + 24 * density - (getWidth() - gutter()));
    }

    private void clampOffset() {
        offset = Math.max(0, Math.min(maxOffset(), offset));
    }

    private double unit(double c) {
        return tempUnit == 1 ? c * 9 / 5 + 32 : c;
    }

    @Override
    protected void onDraw(Canvas canvas) {
        if (hours.isEmpty()) {
            return;
        }
        float g = gutter();
        float top = 56 * density;
        float rainH = 56 * density;
        float axisH = 30 * density;
        float rainTop = getHeight() - axisH - rainH;
        float bottom = rainTop - 18 * density;
        double min = Double.MAX_VALUE;
        double max = -Double.MAX_VALUE;
        for (WeatherData.Hour hr : hours) {
            for (double v : new double[] {hr.temperature, hr.apparentTemperature}) {
                if (!Double.isNaN(v)) {
                    min = Math.min(min, unit(v));
                    max = Math.max(max, unit(v));
                }
            }
        }
        if (min > max) return;
        min = Math.floor(min - 1);
        max = Math.ceil(max + 1);
        int step = max - min > 30 ? 10 : 5;

        // Horizontal temperature lines (labels drawn later in the fixed gutter).
        for (double t = Math.ceil(min / step) * step; t <= max; t += step) {
            float y = yOf(t, min, max, top, bottom);
            canvas.drawLine(g, y, getWidth(), y, grid);
        }

        canvas.save();
        canvas.clipRect(g, 0, getWidth(), getHeight());
        canvas.translate(g - offset, 0);
        int first = Math.max(0, (int) (offset / hourWidth) - 2);
        int last = Math.min(hours.size() - 1, (int) ((offset + getWidth()) / hourWidth) + 2);
        int labelEvery = hourWidth >= 34 * density ? 1 : hourWidth >= 14 * density ? 3
                : hourWidth >= 8 * density ? 6 : 12;

        // Day separators, day names and hour labels.
        text.setTextSize(14 * sp);
        for (int i = first; i <= last; i++) {
            String t = hours.get(i).time;
            if (t == null || t.length() < 13) continue;
            float x = i * hourWidth;
            int hour = Integer.parseInt(t.substring(11, 13));
            if (hour == 0 || i == 0) {
                canvas.drawLine(x, top - 30 * density, x, getHeight() - axisH + 4 * density, grid);
                String day = t.substring(0, 10);
                text.setColor(colors.textPrimary);
                text.setFakeBoldText(true);
                text.setTextSize(15 * sp);
                text.setTextAlign(Paint.Align.LEFT);
                canvas.drawText(WeatherRepository.dayName(day) + " " + Integer.parseInt(day.substring(8, 10)),
                        x + 5 * density, top - 34 * density, text);
                text.setFakeBoldText(false);
                text.setTextSize(14 * sp);
            }
            if (hour % labelEvery == 0) {
                text.setColor(colors.textSecondary);
                text.setTextAlign(Paint.Align.CENTER);
                canvas.drawText(t.substring(11, 13), x, getHeight() - 9 * density, text);
            }
        }

        // Rain chance bars.
        for (int i = first; i <= last; i++) {
            double p = hours.get(i).precipitationProbability;
            if (Double.isNaN(p) || p <= 0) continue;
            float x = i * hourWidth;
            float bh = (float) (p / 100.0 * rainH);
            canvas.drawRect(new RectF(x - hourWidth * 0.38f, rainTop + rainH - bh,
                    x + hourWidth * 0.38f, rainTop + rainH), rain);
            if (hourWidth >= 34 * density && p >= 10) {
                text.setColor(colors.textSecondary);
                text.setTextAlign(Paint.Align.CENTER);
                text.setTextSize(11 * sp);
                canvas.drawText(String.format(Locale.US, "%.0f%%", p), x,
                        rainTop + rainH - bh - 3 * density, text);
                text.setTextSize(14 * sp);
            }
        }

        // Temperature and feels-like lines.
        Path temp = new Path();
        Path area = new Path();
        Path app = new Path();
        boolean started = false;
        boolean appStarted = false;
        float lastX = 0;
        float firstX = 0;
        for (int i = first; i <= last; i++) {
            WeatherData.Hour hr = hours.get(i);
            float x = i * hourWidth;
            if (!Double.isNaN(hr.temperature)) {
                float y = yOf(unit(hr.temperature), min, max, top, bottom);
                if (!started) {
                    temp.moveTo(x, y);
                    area.moveTo(x, bottom);
                    area.lineTo(x, y);
                    firstX = x;
                    started = true;
                } else {
                    temp.lineTo(x, y);
                    area.lineTo(x, y);
                }
                lastX = x;
            }
            if (!Double.isNaN(hr.apparentTemperature)) {
                float y = yOf(unit(hr.apparentTemperature), min, max, top, bottom);
                if (!appStarted) {
                    app.moveTo(x, y);
                    appStarted = true;
                } else {
                    app.lineTo(x, y);
                }
            }
        }
        area.lineTo(lastX, bottom);
        area.lineTo(firstX, bottom);
        area.close();
        canvas.drawPath(area, fill);
        canvas.drawPath(app, feels);
        canvas.drawPath(temp, line);

        text.setTextAlign(Paint.Align.CENTER);
        text.setColor(colors.textPrimary);
        if (hourWidth >= 34 * density) {
            // Zoomed in: every hour's temperature.
            for (int i = first; i <= last; i++) {
                double v = hours.get(i).temperature;
                if (Double.isNaN(v)) continue;
                float x = i * hourWidth;
                float y = yOf(unit(v), min, max, top, bottom);
                canvas.drawCircle(x, y, 3 * density, dot);
                canvas.drawText(String.format(Locale.US, "%.0f°", unit(v)), x, y - 9 * density, text);
            }
        } else {
            // Daily high and low.
            text.setFakeBoldText(true);
            text.setTextSize(15 * sp);
            int start = 0;
            while (start < hours.size()) {
                String time = hours.get(start).time;
                String day = time == null || time.length() < 10 ? "" : time.substring(0, 10);
                int end = start;
                int hi = start;
                int lo = start;
                while (end < hours.size() && hours.get(end).time != null
                        && hours.get(end).time.startsWith(day)) {
                    if (hours.get(end).temperature > hours.get(hi).temperature) hi = end;
                    if (hours.get(end).temperature < hours.get(lo).temperature) lo = end;
                    end++;
                }
                if (end == start) end = start + 1;
                if (end >= first && start <= last) {
                    float hx = hi * hourWidth;
                    float hy = yOf(unit(hours.get(hi).temperature), min, max, top, bottom);
                    canvas.drawText(String.format(Locale.US, "%.0f°", unit(hours.get(hi).temperature)),
                            hx, hy - 10 * density, text);
                    float lx = lo * hourWidth;
                    float ly = yOf(unit(hours.get(lo).temperature), min, max, top, bottom);
                    canvas.drawText(String.format(Locale.US, "%.0f°", unit(hours.get(lo).temperature)),
                            lx, ly + 22 * density, text);
                }
                start = end;
            }
            text.setFakeBoldText(false);
            text.setTextSize(14 * sp);
        }

        // "Now" marker on the first hour.
        canvas.drawLine(0, top - 12 * density, 0, bottom, now);
        text.setTextAlign(Paint.Align.LEFT);
        text.setColor(colors.textPrimary);
        canvas.drawText("now", 4 * density, top - 12 * density, text);
        canvas.restore();

        // Fixed temperature scale on the left.
        canvas.drawRect(0, 0, g, getHeight(), gutterBg);
        text.setTextAlign(Paint.Align.RIGHT);
        text.setColor(colors.textSecondary);
        text.setTextSize(13 * sp);
        for (double t = Math.ceil(min / step) * step; t <= max; t += step) {
            float y = yOf(t, min, max, top, bottom);
            canvas.drawText(String.format(Locale.US, "%.0f°", t), g - 6 * density, y + 4 * density, text);
        }
        text.setTextSize(11 * sp);
        canvas.drawText("rain", g - 6 * density, rainTop + rainH, text);
        text.setTextSize(14 * sp);
    }

    private static float yOf(double v, double min, double max, float top, float bottom) {
        return (float) (bottom - (v - min) / (max - min) * (bottom - top));
    }
}
