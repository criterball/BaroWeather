package com.baroweather.app;

import android.app.Activity;
import android.content.Context;
import android.content.pm.ActivityInfo;
import android.content.res.Configuration;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;

/**
 * Applies the saved theme, font scale and orientation preference to every
 * screen. Keeping this in one place makes the reading/visibility settings work
 * consistently across the dashboard, history, search and settings screens.
 */
public abstract class BaseActivity extends Activity {
    @Override
    protected void attachBaseContext(Context newBase) {
        Context context = newBase;
        float scale = new SettingsStore(newBase).getFontScale();
        if (scale > 0f) {
            Configuration config = new Configuration(newBase.getResources().getConfiguration());
            config.fontScale = scale;
            context = newBase.createConfigurationContext(config);
        }
        super.attachBaseContext(context);
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        SettingsStore settings = new SettingsStore(this);
        setTheme(ThemeResolver.styleFor(settings.getTheme()));
        super.onCreate(savedInstanceState);
        applyOrientation();
    }

    /**
     * Android 15+ draws apps edge to edge (behind the status bar and the
     * navigation strip). Pad the content by the system bars and any camera
     * cutout so nothing sits under the clock, signal icons or nav keys.
     */
    @Override
    public void onContentChanged() {
        super.onContentChanged();
        View content = findViewById(android.R.id.content);
        if (content == null) {
            return;
        }
        content.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
            @Override
            public WindowInsets onApplyWindowInsets(View v, WindowInsets insets) {
                int left, top, right, bottom;
                if (Build.VERSION.SDK_INT >= 30) {
                    android.graphics.Insets bars = insets.getInsets(
                            WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
                    left = bars.left;
                    top = bars.top;
                    right = bars.right;
                    bottom = bars.bottom;
                } else {
                    left = insets.getSystemWindowInsetLeft();
                    top = insets.getSystemWindowInsetTop();
                    right = insets.getSystemWindowInsetRight();
                    bottom = insets.getSystemWindowInsetBottom();
                }
                v.setPadding(left, top, right, bottom);
                return insets;
            }
        });
        content.requestApplyInsets();
    }

    @Override
    protected void onResume() {
        super.onResume();
        applyOrientation();
    }

    private void applyOrientation() {
        switch (new SettingsStore(this).getOrientation()) {
            case 1:
                setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_PORTRAIT);
                break;
            case 2:
                setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE);
                break;
            default:
                setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED);
                break;
        }
    }
}
