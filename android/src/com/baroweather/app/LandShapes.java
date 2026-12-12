package com.baroweather.app;

import android.content.Context;

import java.io.BufferedInputStream;
import java.io.DataInputStream;

/**
 * World land outlines (Natural Earth 1:50m land, public domain), packed by
 * the build into assets/land50.bin as big-endian int16 lon/lat x100 rings.
 */
final class LandShapes {
    /** Interleaved lon,lat (degrees) per ring. */
    static float[][] rings;
    /** minLon, minLat, maxLon, maxLat per ring. */
    static float[][] bounds;

    private LandShapes() {
    }

    static synchronized void load(Context context) {
        if (rings != null) {
            return;
        }
        try {
            DataInputStream in = new DataInputStream(new BufferedInputStream(
                    context.getAssets().open("land50.bin"), 65536));
            int count = in.readInt();
            float[][] r = new float[count][];
            float[][] b = new float[count][];
            for (int i = 0; i < count; i++) {
                int n = in.readInt();
                float[] pts = new float[n * 2];
                float minLon = 999, minLat = 999, maxLon = -999, maxLat = -999;
                for (int k = 0; k < n; k++) {
                    float lon = in.readShort() / 100f;
                    float lat = in.readShort() / 100f;
                    pts[k * 2] = lon;
                    pts[k * 2 + 1] = lat;
                    minLon = Math.min(minLon, lon);
                    maxLon = Math.max(maxLon, lon);
                    minLat = Math.min(minLat, lat);
                    maxLat = Math.max(maxLat, lat);
                }
                r[i] = pts;
                b[i] = new float[] {minLon, minLat, maxLon, maxLat};
            }
            in.close();
            rings = r;
            bounds = b;
        } catch (Exception e) {
            rings = new float[0][];
            bounds = new float[0][];
        }
    }
}
