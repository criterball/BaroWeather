package com.baroweather.app;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayInputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Date;
import java.util.List;
import java.util.Locale;

import javax.xml.parsers.DocumentBuilderFactory;

import org.w3c.dom.Document;
import org.w3c.dom.Element;
import org.w3c.dom.NodeList;

/**
 * Small extras shown on the main screen: a rain-soon note (Open-Meteo
 * 15-minute forecast), Bureau of Meteorology warnings for the state
 * (public RSS feed, Australia only), air quality and the moon.
 * Each part is optional; a failure leaves that part empty.
 */
final class Extras {
    String rainNote;                 // null when no rain is expected soon
    String rainDetail = "";
    final List<String[]> warnings = new ArrayList<>(); // {title, link}
    String warningsState;
    double pm25 = Double.NaN;
    double pm10 = Double.NaN;
    double moonPhase = Double.NaN;   // degrees: 0 new, 90 first quarter, 180 full
    String moonrise;
    String moonset;
    long fetchedAt;

    static Extras fetch(double lat, double lon, int utcOffsetSeconds) {
        Extras e = new Extras();
        e.fetchedAt = System.currentTimeMillis();
        try {
            e.loadRain(lat, lon);
        } catch (Exception ignored) {
        }
        try {
            e.loadWarnings(lat, lon);
        } catch (Exception ignored) {
        }
        try {
            e.loadAir(lat, lon);
        } catch (Exception ignored) {
        }
        e.moonPhase = moonPhaseNow();
        try {
            e.loadMoon(lat, lon, utcOffsetSeconds);
        } catch (Exception ignored) {
        }
        return e;
    }

    // ---- rain in the next 2 hours ---------------------------------------

    private void loadRain(double lat, double lon) throws Exception {
        JSONObject root = new JSONObject(get(String.format(Locale.US,
                "https://api.open-meteo.com/v1/forecast?latitude=%.4f&longitude=%.4f"
                        + "&minutely_15=precipitation&forecast_minutely_15=12&timezone=GMT"
                        + "&timeformat=unixtime", lat, lon), WeatherRepository.APP_UA));
        JSONObject m = root.getJSONObject("minutely_15");
        JSONArray times = m.getJSONArray("time");
        JSONArray rain = m.getJSONArray("precipitation");
        long now = System.currentTimeMillis() / 1000;
        List<Double> slots = new ArrayList<>();
        for (int i = 0; i < times.length() && slots.size() < 8; i++) {
            if (times.getLong(i) + 15 * 60 <= now) continue;  // already over
            slots.add(rain.isNull(i) ? 0.0 : rain.getDouble(i));
        }
        if (slots.isEmpty()) return;
        StringBuilder detail = new StringBuilder();
        for (int i = 0; i < slots.size(); i++) {
            detail.append(String.format(Locale.US, "%s%d min: %.1f mm\n",
                    i == 0 ? "now–" : "+", i == 0 ? 15 : i * 15, slots.get(i)));
        }
        rainDetail = detail.toString().trim();
        double wet = 0.1;
        boolean rainingNow = slots.get(0) >= wet;
        if (!rainingNow) {
            for (int i = 1; i < slots.size(); i++) {
                if (slots.get(i) >= wet) {
                    double max = 0;
                    for (int k = i; k < Math.min(slots.size(), i + 4); k++) max = Math.max(max, slots.get(k));
                    rainNote = intensity(max) + " rain likely in about " + (i * 15) + " min";
                    return;
                }
            }
        } else {
            double max = 0;
            for (int i = 0; i < Math.min(4, slots.size()); i++) max = Math.max(max, slots.get(i));
            for (int i = 1; i < slots.size(); i++) {
                if (slots.get(i) < wet) {
                    rainNote = intensity(max) + " rain now, easing in about " + (i * 15) + " min";
                    return;
                }
            }
            rainNote = intensity(max) + " rain now, for the next 2 hours";
        }
    }

    private static String intensity(double mmPer15) {
        if (mmPer15 >= 1.0) return "Heavy";
        if (mmPer15 >= 0.3) return "Moderate";
        return "Light";
    }

    // ---- Bureau of Meteorology warnings ---------------------------------

    /** State feed for a position in Australia, or null outside Australia. */
    static String[] bomFeed(double lat, double lon) {
        if (lat > -9 || lat < -44.5 || lon < 112 || lon > 154.5) return null;
        if (lat < -39.3) return new String[] {"IDZ00058.warnings_tas", "Tasmania"};
        if (lon < 129) return new String[] {"IDZ00060.warnings_wa", "Western Australia"};
        if (lon < 138 && lat > -26) return new String[] {"IDZ00055.warnings_nt", "Northern Territory"};
        if (lon < 141) {
            if (lat > -26) return new String[] {"IDZ00056.warnings_qld", "Queensland"};
            return new String[] {"IDZ00057.warnings_sa", "South Australia"};
        }
        if (lat > -29) return new String[] {"IDZ00056.warnings_qld", "Queensland"};
        // Rough Victoria / NSW border (Murray River, then the line to Cape Howe).
        double[][] border = {{141, -34.0}, {143, -35.0}, {144.5, -36.0}, {147, -36.1},
                {148.2, -36.8}, {150, -37.5}};
        double limit = -37.5;
        for (int i = 1; i < border.length; i++) {
            if (lon <= border[i][0]) {
                double t = (lon - border[i - 1][0]) / (border[i][0] - border[i - 1][0]);
                limit = border[i - 1][1] + (border[i][1] - border[i - 1][1]) * t;
                break;
            }
        }
        if (lat < limit) return new String[] {"IDZ00059.warnings_vic", "Victoria"};
        return new String[] {"IDZ00054.warnings_nsw", "New South Wales / ACT"};
    }

    private void loadWarnings(double lat, double lon) throws Exception {
        String[] feed = bomFeed(lat, lon);
        if (feed == null) return;
        warningsState = feed[1];
        String xml = get("https://www.bom.gov.au/fwo/" + feed[0] + ".xml", WeatherRepository.APP_UA);
        Document doc = DocumentBuilderFactory.newInstance().newDocumentBuilder()
                .parse(new ByteArrayInputStream(xml.getBytes("UTF-8")));
        NodeList items = doc.getElementsByTagName("item");
        for (int i = 0; i < items.getLength(); i++) {
            Element item = (Element) items.item(i);
            String title = text(item, "title");
            String link = text(item, "link");
            if (title == null) continue;
            String lower = title.toLowerCase(Locale.US);
            // Land warnings only: skip marine and coastal-waters items.
            if (lower.contains("marine") || lower.contains("coastal waters")
                    || lower.contains("ocean wind") || lower.contains("gale warning")
                    || lower.contains("storm force wind")) {
                continue;
            }
            // Titles start with "12/14:24 CDT "; keep the warning name.
            String clean = title.replaceFirst("^\\d+/\\d+:\\d+\\s+\\S+\\s+", "");
            warnings.add(new String[] {clean, link == null ? "" : link.replace("http://", "https://")});
        }
    }

    private static String text(Element parent, String tag) {
        NodeList n = parent.getElementsByTagName(tag);
        return n.getLength() == 0 ? null : n.item(0).getTextContent().trim();
    }

    // ---- air quality -----------------------------------------------------

    private void loadAir(double lat, double lon) throws Exception {
        JSONObject root = new JSONObject(get(String.format(Locale.US,
                "https://air-quality-api.open-meteo.com/v1/air-quality?latitude=%.4f&longitude=%.4f"
                        + "&current=pm2_5,pm10", lat, lon), WeatherRepository.APP_UA));
        JSONObject cur = root.getJSONObject("current");
        pm25 = cur.optDouble("pm2_5", Double.NaN);
        pm10 = cur.optDouble("pm10", Double.NaN);
    }

    /** Australian (NSW/EPA style) PM2.5 hourly categories. */
    static String airCategory(double pm25) {
        if (Double.isNaN(pm25)) return "";
        if (pm25 < 25) return "Good";
        if (pm25 < 50) return "Fair";
        if (pm25 < 100) return "Poor";
        if (pm25 < 300) return "Very poor";
        return "Extremely poor";
    }

    // ---- moon ------------------------------------------------------------

    /** Moon phase angle now, from the mean synodic month (good to a few hours). */
    static double moonPhaseNow() {
        double days = (System.currentTimeMillis() / 1000.0 - 947182440.0) / 86400.0; // 2000-01-06 18:14 UTC
        double synodic = 29.530588853;
        double age = ((days % synodic) + synodic) % synodic;
        return age / synodic * 360.0;
    }

    private void loadMoon(double lat, double lon, int utcOffsetSeconds) throws Exception {
        int off = Math.abs(utcOffsetSeconds) / 60;
        String offset = String.format(Locale.US, "%s%02d:%02d", utcOffsetSeconds < 0 ? "-" : "%2B",
                off / 60, off % 60);
        SimpleDateFormat f = new SimpleDateFormat("yyyy-MM-dd", Locale.US);
        f.setTimeZone(new java.util.SimpleTimeZone(utcOffsetSeconds * 1000, "place"));
        String date = f.format(new Date());
        JSONObject root = new JSONObject(get(String.format(Locale.US,
                "https://api.met.no/weatherapi/sunrise/3.0/moon?lat=%.4f&lon=%.4f&date=%s&offset=%s",
                lat, lon, date, offset), WeatherRepository.METNO_UA));
        JSONObject p = root.getJSONObject("properties");
        if (p.has("moonphase")) moonPhase = p.getDouble("moonphase");
        moonrise = clock(p.optJSONObject("moonrise"));
        moonset = clock(p.optJSONObject("moonset"));
    }

    private static String clock(JSONObject o) {
        if (o == null) return null;
        String t = o.optString("time", "");
        int tIdx = t.indexOf('T');
        return tIdx >= 0 && t.length() >= tIdx + 6 ? t.substring(tIdx + 1, tIdx + 6) : null;
    }

    static String moonName(double deg) {
        if (Double.isNaN(deg)) return "";
        String[] names = {"New moon", "Waxing crescent", "First quarter", "Waxing gibbous",
                "Full moon", "Waning gibbous", "Last quarter", "Waning crescent"};
        return names[(int) Math.floor(((deg + 22.5) % 360) / 45.0)];
    }

    static int moonLit(double deg) {
        return (int) Math.round((1 - Math.cos(Math.toRadians(deg))) / 2 * 100);
    }

    // ---- http ------------------------------------------------------------

    private static String get(String url, String ua) throws Exception {
        HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
        c.setConnectTimeout(12000);
        c.setReadTimeout(15000);
        c.setRequestProperty("User-Agent", ua);
        try {
            int status = c.getResponseCode();
            if (status < 200 || status >= 300) throw new IllegalStateException("HTTP " + status);
            return new String(MapGrid.readAll(c.getInputStream(), null), "UTF-8");
        } finally {
            c.disconnect();
        }
    }
}
