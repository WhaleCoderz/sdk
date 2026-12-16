package br.com.whalecoderz.telemetry;

import android.app.Activity;
import android.content.Context;
import android.os.Bundle;
import android.util.Log;

import com.google.firebase.FirebaseApp;
import com.google.firebase.analytics.FirebaseAnalytics;
import com.google.firebase.analytics.FirebaseAnalytics.ConsentStatus;
import com.google.firebase.analytics.FirebaseAnalytics.ConsentType;
import com.google.firebase.crashlytics.FirebaseCrashlytics;

import java.util.EnumMap;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Firebase Analytics events and user properties, Crashlytics logs and keys.
 * The Rust side (whale_telemetry's android.rs) calls the static methods
 * straight, with the activity as their Context, from any thread; the game's
 * Java calls `lifecycle` and `gameClosed`. An APK built
 * without google-services.json has no Firebase app: every call is dropped,
 * and the game keeps only its log lines.
 *
 * Analytics starts off (the game's manifest) and collects only once UMP answered
 * (`consent`, which the game calls with the four signals its consent library
 * read); Crashlytics always reports.
 */
public final class Telemetry {
    private static final String TAG = "whale_telemetry";

    // The separators of an event's parameters, as the Rust `bundle`
    // writes them.
    private static final String PARAM = "\u001e";
    private static final char KIND = '\u001f';

    /** The player's id, kept like the properties: it goes again when collection starts. */
    private static volatile String userId;

    /** Each user property's last value: they go again when collection starts. */
    private static final Map<String, String> properties = new ConcurrentHashMap<>();

    private Telemetry() {}

    /** Whether this APK has Firebase (it was built with google-services.json). */
    public static boolean start(Context context) {
        boolean up = !FirebaseApp.getApps(context).isEmpty();
        if (!up) {
            Log.w(TAG, "TELEMETRY no Firebase app: built without google-services.json");
        }
        return up;
    }

    private static FirebaseAnalytics analytics(Context context) {
        return FirebaseApp.getApps(context).isEmpty() ? null : FirebaseAnalytics.getInstance(context);
    }

    private static FirebaseCrashlytics crashlytics(Context context) {
        return FirebaseApp.getApps(context).isEmpty() ? null : FirebaseCrashlytics.getInstance();
    }

    public static void event(Context context, String name, String params) {
        FirebaseAnalytics analytics = analytics(context);
        if (analytics != null) {
            analytics.logEvent(name, bundle(params));
        }
    }

    /**
     * `name KIND kind value` per parameter, joined by PARAM; kind s, i or d:
     * a Long, a Double or a String each, in the order Rust wrote them.
     */
    static Map<String, Object> values(String params) {
        Map<String, Object> values = new LinkedHashMap<>();
        if (params.isEmpty()) {
            return values;
        }
        for (String param : params.split(PARAM, -1)) {
            int cut = param.indexOf(KIND);
            String key = param.substring(0, cut);
            String value = param.substring(cut + 2);
            switch (param.charAt(cut + 1)) {
                case 'i' -> values.put(key, Long.parseLong(value));
                case 'd' -> values.put(key, Double.parseDouble(value));
                default -> values.put(key, value);
            }
        }
        return values;
    }

    static Bundle bundle(String params) {
        Bundle bundle = new Bundle();
        values(params).forEach((key, value) -> {
            if (value instanceof Long whole) {
                bundle.putLong(key, whole);
            } else if (value instanceof Double real) {
                bundle.putDouble(key, real);
            } else {
                bundle.putString(key, (String) value);
            }
        });
        return bundle;
    }

    public static void property(Context context, String name, String value) {
        properties.put(name, value);
        FirebaseAnalytics analytics = analytics(context);
        if (analytics != null) {
            analytics.setUserProperty(name, value);
        }
    }

    /**
     * The player's id for every later event and crash report. Analytics
     * keeps it like the user properties: applied now, and again when
     * collection starts. Crashlytics always reports, so it takes the id now:
     * a crash then crosses with the player and their events.
     */
    public static void userId(Context context, String id) {
        userId = id;
        FirebaseAnalytics analytics = analytics(context);
        if (analytics != null) {
            analytics.setUserId(id);
        }
        FirebaseCrashlytics crashlytics = crashlytics(context);
        if (crashlytics != null) {
            crashlytics.setUserId(id);
            Log.i(TAG, "TELEMETRY crashlytics user_id " + id);
        }
    }

    public static void crashLog(Context context, String text) {
        FirebaseCrashlytics crashlytics = crashlytics(context);
        if (crashlytics != null) {
            crashlytics.log(text);
        }
    }

    public static void crashKey(Context context, String name, String value) {
        FirebaseCrashlytics crashlytics = crashlytics(context);
        if (crashlytics != null) {
            crashlytics.setCustomKey(name, value);
        }
    }

    /** A step of the activity's life: in the log and in the next report (#628). */
    public static void lifecycle(Activity activity, String step) {
        String text = "ACTIVITY " + step + " instance=" + System.identityHashCode(activity)
                + " task=" + activity.getTaskId();
        Log.i(TAG, text);
        crashLog(activity, text);
    }

    /** The game closing with the process alive, which no crash report tells (#628). */
    public static void gameClosed(Activity activity) {
        lifecycle(activity, "finish");
        nonFatal(activity, new GameClosed());
    }

    /** A report of something that did not crash; dropped without Firebase. */
    public static void nonFatal(Context context, Exception report) {
        FirebaseCrashlytics crashlytics = crashlytics(context);
        if (crashlytics != null) {
            crashlytics.recordException(report);
        }
    }

    /** What Crashlytics shows for `gameClosed`. */
    private static final class GameClosed extends Exception {
        GameClosed() {
            super("The game closed itself with the process alive");
        }
    }

    /**
     * A Rust panic as a fatal crash, called by the panic hook. On Android a
     * panic only unwinds: the game closes, the process stays and Crashlytics
     * sees nothing. An uncaught exception on a thread of its own makes the
     * report (with the panic's text, the logs and the keys) and then the
     * system ends the process, so this never returns.
     */
    public static void panic(String text, String file, int line) {
        RustPanic crash = new RustPanic(text, file, line);
        Thread thread = new Thread(() -> {
            throw crash;
        }, "rust-panic");
        thread.start();
        try {
            thread.join();
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }

    /**
     * The panic's text, with one stack frame at the place in the Rust code:
     * Crashlytics groups issues by frames, so each panic gets its own.
     */
    static final class RustPanic extends RuntimeException {
        RustPanic(String text, String file, int line) {
            super(text);
            setStackTrace(new StackTraceElement[] {
                new StackTraceElement("rust", "panic", file.isEmpty() ? null : file, line)
            });
        }
    }

    /**
     * Consent Mode and collection from one UMP answer (spec of services 6.1,
     * #834, #897): `measure` is analytics_storage, and the three ad signals
     * as whale-consent mapped them from the TCF purposes (where UMP asks
     * nothing, outside the EEA, everything is granted). The game calls this only with
     * an answer: with none (the first launch offline, or UMP failing, #611)
     * the last one stands, since setConsent and the collection switch
     * persist, and before any the manifest keeps Analytics off.
     */
    public static void consent(Context context, boolean measure, boolean adStorage,
            boolean adUserData, boolean adPersonalization) {
        FirebaseAnalytics analytics = analytics(context);
        if (analytics == null) {
            return;
        }
        Map<ConsentType, ConsentStatus> consent = new EnumMap<>(ConsentType.class);
        consent.put(ConsentType.ANALYTICS_STORAGE, granted(measure));
        consent.put(ConsentType.AD_STORAGE, granted(adStorage));
        consent.put(ConsentType.AD_USER_DATA, granted(adUserData));
        consent.put(ConsentType.AD_PERSONALIZATION, granted(adPersonalization));
        analytics.setConsent(consent);
        analytics.setAnalyticsCollectionEnabled(measure);
        Log.i(TAG, "TELEMETRY analytics " + (measure ? "on" : "off")
                + ", ad storage " + adStorage
                + ", ad user data " + adUserData
                + ", ad personalization " + adPersonalization);
        if (measure) {
            properties.forEach(analytics::setUserProperty);
            String id = userId;
            if (id != null) {
                analytics.setUserId(id);
            }
        }
    }

    private static ConsentStatus granted(boolean yes) {
        return yes ? ConsentStatus.GRANTED : ConsentStatus.DENIED;
    }
}
