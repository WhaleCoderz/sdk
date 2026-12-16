package br.com.whalecoderz.attribution;

import android.app.Activity;
import android.app.Application;
import android.content.Context;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import com.tenjin.android.TenjinSDK;

import org.json.JSONObject;

/**
 * Tenjin's SDK for the game: the install attribution, the events and what
 * each ad impression paid. Rust calls the static methods through
 * {@code whale_android::with_class}; nothing here calls Rust, and only
 * {@link #installationId} answers.
 *
 * <p>Nothing starts on its own. {@link #init} only keeps the game's key: the
 * SDK reads the device's identifiers as soon as it is created, so it is
 * created at the first {@link #optIn}, after the player's answer. The SDK's
 * own consent filter is driven by the game's Signals
 * ({@link #optIn} and {@link #optOut}), never by {@code optInOutUsingCMP}.
 * After an opt-in, {@code connect()} runs on every resume of the game's
 * activity (the SDK's lifecycle contract), and never after an opt-out.
 *
 * <p>Every call is posted to the main thread, which owns the state below, and
 * a Java exception from the SDK is logged here and never reaches Rust.
 */
public final class Attribution {
    private static final String TAG = "whale_attribution";
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    /** The player's last answer. */
    private enum Consent { UNKNOWN, IN, OUT }

    // The state is read and written on the main thread only.
    private static Context appContext;
    private static String sdkKey;
    private static TenjinSDK sdk;
    private static String pendingId;
    private static Consent consent = Consent.UNKNOWN;
    private static Application watched;
    private static Application.ActivityLifecycleCallbacks watch;
    // Written on the main thread, read from Rust's.
    private static volatile String installation;

    private Attribution() {}

    /**
     * Keeps the game's key and watches the game's activities, so that
     * {@code connect()} runs on every resume after an opt-in. It does not
     * start the SDK: the SDK reads the device's identifiers when it is
     * created, so it is created at the first {@link #optIn}, never before
     * the player's consent. An empty key keeps nothing.
     */
    public static void init(Activity activity, String key) {
        if (key == null || key.isEmpty()) {
            Log.w(TAG, "init: no key, the SDK stays off");
            return;
        }
        Context app = activity.getApplicationContext();
        Application application = activity.getApplication();
        run("init", () -> {
            appContext = app;
            sdkKey = key;
            watchResumes(application);
        });
    }

    /**
     * The player lets the SDK measure: the first time creates it, gives it
     * the kept customer id, opts in, connects now and keeps the SDK's
     * install id ({@link #installationId}). A repeated opt-in while already
     * in does nothing more.
     */
    public static void optIn(Context context) {
        run("optIn", () -> {
            if (sdkKey == null) {
                Log.i(TAG, "ATTRIBUTION consent optIn dropped: not started");
                return;
            }
            if (consent == Consent.IN && sdk != null) {
                return;
            }
            consent = Consent.IN;
            if (sdk == null) {
                sdk = TenjinSDK.getInstance(appContext, sdkKey);
            }
            if (pendingId != null) {
                sdk.setCustomerUserId(pendingId);
                pendingId = null;
            }
            sdk.optIn();
            // The activity is already resumed when the first answer comes:
            // no onResume will connect for it.
            sdk.connect();
            // Last: a failure here leaves the opt-in done.
            if (installation == null) {
                installation = sdk.getAnalyticsInstallationId();
            }
        });
    }

    /**
     * The player stops the SDK: nothing connects until an opt-in. Before the
     * SDK exists nothing of it is touched.
     */
    public static void optOut(Context context) {
        run("optOut", () -> {
            if (sdkKey == null) {
                Log.i(TAG, "ATTRIBUTION consent optOut dropped: not started");
                return;
            }
            consent = Consent.OUT;
            if (sdk != null) {
                sdk.optOut();
            }
        });
    }

    /**
     * Tenjin's install id, for a store that reports purchases to Tenjin:
     * null until the first {@link #optIn} creates the SDK.
     */
    public static String installationId() {
        return installation;
    }

    /**
     * The player's id for Tenjin: kept in memory (the latest one) until
     * the SDK exists and the player has let it measure, then given to it
     * (it is sent with the next connect). While the answer is OUT nothing
     * is sent: the id waits for the next opt-in.
     */
    public static void customerUserId(Context context, String id) {
        run("customerUserId", () -> {
            if (sdkKey == null) {
                Log.i(TAG, "ATTRIBUTION customer user id dropped: not started");
                return;
            }
            if (sdk == null || consent != Consent.IN) {
                pendingId = id;
            } else {
                sdk.setCustomerUserId(id);
            }
        });
    }

    /** A named event. */
    public static void event(Context context, String name) {
        run("event", () -> {
            if (!measuring()) {
                Log.i(TAG, "ATTRIBUTION event " + name + " dropped: not started");
                return;
            }
            sdk.eventWithName(name);
        });
    }

    /** A named event with a whole-number value. */
    public static void eventWithValue(Context context, String name, int value) {
        run("eventWithValue", () -> {
            if (!measuring()) {
                Log.i(TAG, "ATTRIBUTION event " + name + " dropped: not started");
                return;
            }
            sdk.eventWithNameAndValue(name, value);
        });
    }

    /**
     * An ad impression: {@code json} is the AdMob object Tenjin reads
     * ({@code ad_unit_id}, {@code currency_code}, {@code response_id},
     * {@code value_micros}, {@code mediation_adapter_class_name},
     * {@code precision_type}).
     */
    public static void adImpression(Context context, String json) {
        run("adImpression", () -> {
            if (!measuring()) {
                Log.i(TAG, "ATTRIBUTION impression dropped: not started");
                return;
            }
            sdk.eventAdImpressionAdMobNextGen(new JSONObject(json));
        });
    }

    /** Started, and the player has not opted out or left the answer open. */
    private static boolean measuring() {
        return sdk != null && consent == Consent.IN;
    }

    /** Registers (once per Application) the resume watch that connects. */
    private static void watchResumes(Application application) {
        if (watched == application) {
            return;
        }
        if (watched != null && watch != null) {
            watched.unregisterActivityLifecycleCallbacks(watch);
        }
        watch = new Application.ActivityLifecycleCallbacks() {
            @Override
            public void onActivityResumed(Activity activity) {
                if (measuring()) {
                    guard("connect", () -> sdk.connect());
                }
            }

            @Override
            public void onActivityCreated(Activity activity, Bundle state) {}

            @Override
            public void onActivityStarted(Activity activity) {}

            @Override
            public void onActivityPaused(Activity activity) {}

            @Override
            public void onActivityStopped(Activity activity) {}

            @Override
            public void onActivitySaveInstanceState(Activity activity, Bundle state) {}

            @Override
            public void onActivityDestroyed(Activity activity) {}
        };
        application.registerActivityLifecycleCallbacks(watch);
        watched = application;
    }

    /** What the SDK may throw, on the main thread. */
    private interface Call {
        void run() throws Exception;
    }

    /** Posts {@code call} to the main thread, where the state lives. */
    private static void run(String what, Call call) {
        MAIN.post(() -> guard(what, call));
    }

    /** Runs {@code call}; a failure is logged, never thrown. */
    private static void guard(String what, Call call) {
        try {
            call.run();
        } catch (Throwable error) {
            Log.w(TAG, "ATTRIBUTION " + what + " failed: " + error);
        }
    }
}
