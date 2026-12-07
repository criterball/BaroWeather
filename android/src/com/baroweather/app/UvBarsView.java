package com.baroweather.app;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.util.AttributeSet;
import android.view.View;

/** Today's UV index hour by hour, coloured by WHO level; a thin line marks now. */
public final class UvBarsView extends View {
    private final Paint barPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint linePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint textPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final ThemeColors colors;
    private float[] values = new float[0];
    private String[] hours = new String[0];
    private int now = -1;

    public UvBarsView(Context context) {
        this(context, null);
    }

    public UvBarsView(Context context, AttributeSet attrs) {
        super(context, attrs);
        colors = new ThemeColors(context);
        linePaint.setStrokeWidth(Math.max(1f, dp(1.5f)));
        textPaint.setTextSize(dp(10));
        textPaint.setTextAlign(Paint.Align.CENTER);
    }

    /** @param hourLabels "HH" per value; @param nowIndex index of the current hour or -1. */
    public void setValues(float[] uv, String[] hourLabels, int nowIndex) {
        values = uv == null ? new float[0] : uv;
        hours = hourLabels == null ? new String[0] : hourLabels;
        now = nowIndex;
        invalidate();
    }

    @Override
    protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        float w = getWidth();
        float h = getHeight();
        if (w <= 0 || h <= 0 || values.length == 0) {
            return;
        }
        float pad = dp(6);
        float labelH = dp(14);
        float top = pad;
        float bottom = h - labelH;
        float max = 11f;
        for (float v : values) {
            if (!Float.isNaN(v)) {
                max = Math.max(max, v);
            }
        }
        float slot = (w - pad * 2f) / values.length;
        float bar = Math.max(1f, slot * 0.72f);
        textPaint.setColor(colors.textSecondary);
        for (int i = 0; i < values.length; i++) {
            float x = pad + i * slot + (slot - bar) / 2f;
            float v = values[i];
            if (!Float.isNaN(v)) {
                barPaint.setColor(UvLevels.color(v));
                float y = bottom - Math.max(dp(1.5f), v / max * (bottom - top));
                canvas.drawRect(x, y, x + bar, bottom, barPaint);
            }
            if (i % 3 == 0 && i < hours.length) {
                canvas.drawText(hours[i], pad + i * slot + slot / 2f, h - dp(3), textPaint);
            }
        }
        if (now >= 0 && now < values.length) {
            float x = pad + now * slot + slot / 2f;
            linePaint.setColor(colors.textPrimary);
            canvas.drawLine(x, top, x, bottom, linePaint);
        }
    }

    private float dp(float value) {
        return value * getResources().getDisplayMetrics().density;
    }
}
