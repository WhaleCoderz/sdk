package br.com.whalecoderz.remoteconfig;

import android.content.Context;
import android.util.Log;

import com.google.firebase.FirebaseApp;
import com.google.firebase.remoteconfig.FirebaseRemoteConfig;
import com.google.firebase.remoteconfig.FirebaseRemoteConfigValue;

import java.util.Map;

/**
 * Firebase Remote Config: `fetch` brings the server's template in the
 * background and `activate`, when the game asks, makes it active and hands
 * the whole active set to Rust (`nativeActivated`). The Rust side
 * (whale_remote_config's android.rs) calls the static methods straight, with
 * the activity as their Context. The game sets no in-app defaults, so the
 * active set holds only what came from the server. An APK built without
 * google-services.json has no Firebase app: each call writes one line and
 * does nothing.
 */
public final class RemoteConfig {
    private static final String TAG = "whale_remote_config";

    // The separators of the pairs, as the Rust `parse` reads them.
    private static final String PAIR = "\u001e";
    private static final String KEY = "\u001f";

    /** What `fetch` takes for "the SDK's default interval" (12 hours). */
    private static final long DEFAULT_INTERVAL = -1;

    private RemoteConfig() {}

    /** The SDK, or null when this APK has no Firebase app. */
    private static FirebaseRemoteConfig sdk(Context context, String what) {
        if (FirebaseApp.getApps(context).isEmpty()) {
            Log.w(TAG, "REMOTE " + what + " skipped: no Firebase app (built without google-services.json)");
            return null;
        }
        return FirebaseRemoteConfig.getInstance();
    }

    /** Fetches in the background, no more often than every `minIntervalSecs` (-1: the SDK's default). */
    public static void fetch(Context context, long minIntervalSecs) {
        FirebaseRemoteConfig config = sdk(context, "fetch");
        if (config == null) {
            return;
        }
        try {
            (minIntervalSecs < 0 ? config.fetch() : config.fetch(minIntervalSecs))
                    .addOnCompleteListener(task -> {
                        if (!task.isSuccessful()) {
                            Log.w(TAG, "REMOTE fetch failed: " + exceptionOf(task.getException()));
                        }
                    });
        } catch (RuntimeException e) {
            Log.w(TAG, "REMOTE fetch failed: " + exceptionOf(e));
        }
    }

    /**
     * Makes the last fetch active and hands Rust the active set. A failed
     * activation still hands it over, with `changed` false, so the game
     * applies what is active.
     */
    public static void activate(Context context) {
        FirebaseRemoteConfig config = sdk(context, "activate");
        if (config == null) {
            return;
        }
        try {
            config.activate().addOnCompleteListener(task -> {
                boolean changed = task.isSuccessful() && Boolean.TRUE.equals(task.getResult());
                if (!task.isSuccessful()) {
                    Log.w(TAG, "REMOTE activate failed: " + exceptionOf(task.getException()));
                }
                deliver(config, changed);
            });
        } catch (RuntimeException e) {
            Log.w(TAG, "REMOTE activate failed: " + exceptionOf(e));
            deliver(config, false);
        }
    }

    private static void deliver(FirebaseRemoteConfig config, boolean changed) {
        StringBuilder pairs = new StringBuilder();
        try {
            for (Map.Entry<String, FirebaseRemoteConfigValue> entry : config.getAll().entrySet()) {
                if (pairs.length() > 0) {
                    pairs.append(PAIR);
                }
                pairs.append(clean(entry.getKey())).append(KEY).append(clean(entry.getValue().asString()));
            }
        } catch (RuntimeException e) {
            Log.w(TAG, "REMOTE values unreadable: " + exceptionOf(e));
            pairs.setLength(0);
        }
        // An Error, not a RuntimeException: without the Rust symbol (a game
        // that never referenced the library) it would crash the main thread
        // this listener runs on.
        try {
            nativeActivated(changed, pairs.toString());
        } catch (UnsatisfiedLinkError e) {
            Log.w(TAG, "REMOTE activated not delivered: " + e.getClass().getSimpleName());
        }
    }

    /** A text that never breaks the pairs apart. */
    private static String clean(String text) {
        return text.replace(PAIR, " ").replace(KEY, " ");
    }

    private static String exceptionOf(Exception e) {
        return e == null ? "unknown" : e.getClass().getSimpleName();
    }

    /** The finished activation, for Rust's `take_activated`. */
    private static native void nativeActivated(boolean changed, String pairs);
}
