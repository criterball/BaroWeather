package com.baroweather.app;

import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;
import java.util.TimeZone;

/** WHO UV index levels, colours and advice, plus the place clock line. */
public final class UvLevels {
    private UvLevels() {
    }

    /** WHO colours: green, yellow, orange, red, violet. */
    public static int color(double uv) {
        if (uv < 3.0) {
            return 0xFF3EA72D;
        }
        if (uv < 6.0) {
            return 0xFFF2C81B;
        }
        if (uv < 8.0) {
            return 0xFFF57C1F;
        }
        if (uv < 11.0) {
            return 0xFFD81E2C;
        }
        return 0xFF8E5BD9;
    }

    public static String name(double uv) {
        if (Double.isNaN(uv)) {
            return "";
        }
        if (uv < 3.0) {
            return "Low";
        }
        if (uv < 6.0) {
            return "Moderate";
        }
        if (uv < 8.0) {
            return "High";
        }
        if (uv < 11.0) {
            return "Very high";
        }
        return "Extreme";
    }

    public static String advice(double uv) {
        if (Double.isNaN(uv)) {
            return "";
        }
        if (uv < 3.0) {
            return "No protection needed.";
        }
        if (uv < 6.0) {
            return "Seek shade around midday; shirt, sunscreen and hat.";
        }
        if (uv < 8.0) {
            return "Protection essential: shade, shirt, SPF 30+, hat, sunglasses.";
        }
        if (uv < 11.0) {
            return "Extra protection: avoid the midday sun.";
        }
        return "Avoid being outside around midday.";
    }

    /**
     * Full date and time at the place, e.g. "Monday 7 December 2026 · 13:42".
     * {@code offsetSeconds} is seconds east of UTC; null uses the device time zone.
     */
    public static String placeTime(long utcMillis, Integer offsetSeconds) {
        SimpleDateFormat f = new SimpleDateFormat("EEEE d MMMM yyyy · HH:mm", Locale.UK);
        f.setTimeZone(offsetSeconds == null ? TimeZone.getDefault()
                : new java.util.SimpleTimeZone(offsetSeconds * 1000, "place"));
        return f.format(new Date(utcMillis));
    }
}
