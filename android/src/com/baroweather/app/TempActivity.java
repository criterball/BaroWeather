package com.baroweather.app;

import android.graphics.Typeface;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Date;
import java.util.List;
import java.util.Locale;
import java.util.TimeZone;

/** Hourly temperature graph for the current place, from the saved forecast. */
public final class TempActivity extends BaseActivity {
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        SettingsStore store = new SettingsStore(this);
        ThemeColors c = new ThemeColors(this);
        float d = getResources().getDisplayMetrics().density;

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(c.background);

        LinearLayout bar = new LinearLayout(this);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        bar.setPadding((int) (4 * d), (int) (4 * d), (int) (8 * d), 0);
        TextView back = new TextView(this);
        back.setText("‹");
        back.setTextSize(30);
        back.setGravity(Gravity.CENTER);
        back.setTextColor(c.textPrimary);
        back.setContentDescription("Back");
        back.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                finish();
            }
        });
        bar.addView(back, new LinearLayout.LayoutParams((int) (44 * d), (int) (44 * d)));
        TextView title = new TextView(this);
        String place = store.getPlaceName();
        int comma = place == null ? -1 : place.indexOf(',');
        title.setText(getString(R.string.temp_title) + " · "
                + (comma > 0 ? place.substring(0, comma) : place));
        title.setTextSize(16);
        title.setTypeface(null, Typeface.BOLD);
        title.setTextColor(c.textPrimary);
        bar.addView(title);
        root.addView(bar);

        TextView legend = new TextView(this);
        legend.setText("━ temperature    ┅ feels like    ▮ chance of rain\nDrag to scroll · pinch or double-tap to zoom");
        legend.setTextSize(14);
        legend.setTextColor(c.textSecondary);
        legend.setPadding((int) (16 * d), (int) (4 * d), (int) (16 * d), (int) (8 * d));
        root.addView(legend);

        TempGraphView graph = new TempGraphView(this);
        root.addView(graph, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));

        TextView note = new TextView(this);
        note.setTextSize(12);
        note.setTextColor(c.textSecondary);
        note.setPadding((int) (16 * d), (int) (6 * d), (int) (16 * d), (int) (8 * d));
        root.addView(note);
        setContentView(root);

        List<WeatherData.Hour> hours = new ArrayList<>();
        try {
            WeatherData w = WeatherRepository.parse(store.getCacheJson());
            SimpleDateFormat f = new SimpleDateFormat("yyyy-MM-dd'T'HH", Locale.US);
            if (w.utcOffsetSeconds != null) {
                f.setTimeZone(new java.util.SimpleTimeZone(w.utcOffsetSeconds * 1000, "place"));
            } else {
                f.setTimeZone(TimeZone.getDefault());
            }
            String nowHour = f.format(new Date());
            for (WeatherData.Hour h : w.hours) {
                if (h.time != null && h.time.length() >= 13
                        && h.time.substring(0, 13).compareTo(nowHour) >= 0) {
                    hours.add(h);
                }
            }
            note.setText("From the saved forecast (" + hours.size() + " hours ahead). "
                    + "Refresh on the main screen for the latest.");
        } catch (Exception e) {
            note.setText("No saved forecast yet. Open the main screen and refresh first.");
        }
        graph.setData(hours, store.getTempUnit());
    }
}
