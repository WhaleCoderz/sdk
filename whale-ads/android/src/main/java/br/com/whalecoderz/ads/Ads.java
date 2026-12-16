package br.com.whalecoderz.ads;

import android.app.Activity;
import android.app.Application;
import android.content.Context;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import com.google.android.libraries.ads.mobile.sdk.MobileAds;
import com.google.android.libraries.ads.mobile.sdk.common.AdRequest;
import com.google.android.libraries.ads.mobile.sdk.common.AdSourceResponseInfo;
import com.google.android.libraries.ads.mobile.sdk.common.AdValue;
import com.google.android.libraries.ads.mobile.sdk.common.FullScreenContentError;
import com.google.android.libraries.ads.mobile.sdk.common.LoadAdError;
import com.google.android.libraries.ads.mobile.sdk.common.PrecisionType;
import com.google.android.libraries.ads.mobile.sdk.common.PreloadCallback;
import com.google.android.libraries.ads.mobile.sdk.common.PreloadConfiguration;
import com.google.android.libraries.ads.mobile.sdk.common.ResponseInfo;
import com.google.android.libraries.ads.mobile.sdk.initialization.InitializationConfig;
import com.google.android.libraries.ads.mobile.sdk.rewarded.RewardedAd;
import com.google.android.libraries.ads.mobile.sdk.rewarded.RewardedAdEventCallback;
import com.google.android.libraries.ads.mobile.sdk.rewarded.RewardedAdPreloader;

/**
 * Rewarded ads from Google's GMA Next-Gen SDK, with AdMob's mediation, for
 * the game. Rust (crates/whale-ads/src/android.rs) calls the static methods
 * below on the game's activity; every answer goes back through the native
 * methods, which only set the library's state.
 *
 * One RewardedAdPreloader per place, each with its own unit: a place is its
 * index in the lists start gets. A load that fails goes to Rust with its
 * LoadAdError code (#710), and retry starts the place's preload over. Each
 * shown ad's news (on screen, reward, close) goes back tagged with the id
 * Rust gave it, and what each impression paid (onAdPaid) with the ad source
 * that filled it. Rust's watch ends an ad the SDK goes silent on.
 *
 * Nothing starts on its own: the game calls start once consent lets it
 * request ads, on each new activity. The first call starts the SDK and the
 * preloads, and registers what follows the activity (resumed and paused:
 * an ad covers the game while paused) and Android's network (#793).
 */
public final class Ads {
    private static final String TAG = "whale_ads";

    // A shown ad's news, as Rust's `AdEvent` numbers it.
    private static final int SHOWN = 0;
    private static final int REWARDED = 1;
    private static final int CLOSED = 2;

    // Where the service is at launch, as Rust's `Service` numbers it: the
    // game's loading screen waits on it (#795).
    private static final int SERVICE_UP = 1;
    private static final int SERVICE_OFFLINE = 2;

    // How sure the SDK is of an impression's value, as Rust's `Precision`
    // numbers it.
    private static final int PRECISION_UNKNOWN = 0;
    private static final int PRECISION_ESTIMATED = 1;
    private static final int PRECISION_PUBLISHER_PROVIDED = 2;
    private static final int PRECISION_PRECISE = 3;

    private static final Handler main = new Handler(Looper.getMainLooper());

    /** Each place's preload id (its key) and unit, by the place's index. */
    private static volatile String[] keys = new String[0];
    private static volatile String[] units = new String[0];
    /** Ads each place keeps loaded; 0 leaves it to the SDK. */
    private static volatile int buffer;
    /** The SDK's start was asked for, once per process. */
    private static boolean starting;
    /**
     * The SDK started and the preloads began, for the whole process: an
     * activity that opens later in it finds the service already up (#806).
     */
    private static volatile boolean serviceUp;
    /** The class of the game's activity: the ad's own activity is not it. */
    private static Class<?> gameClass;
    /** Android has a validated connection (#793), main thread. */
    private static boolean online;
    private static boolean watching;
    /** The lifecycle callbacks are registered, once per process. */
    private static boolean following;

    private Ads() {}

    /**
     * Starts the SDK with the game's AdMob `appId` and preloads each place's
     * unit, `buffer` ads each. `keys` and `units` hold one place per line, in
     * the same order; a place with an empty unit never loads. The game calls
     * it on each new activity: the SDK starts once per process, and the
     * service is told again for this launch (#806).
     */
    public static void start(Activity activity, String appId, String keys, String units, int buffer) {
        activity.runOnUiThread(() -> begin(activity, appId, keys, units, buffer));
    }

    private static void begin(Activity activity, String appId, String keyLines, String unitLines, int ads) {
        gameClass = activity.getClass();
        follow(activity);
        watchNetwork(activity);
        if (starting) {
            return;
        }
        starting = true;
        keys = keyLines.split("\n", -1);
        units = unitLines.split("\n", -1);
        buffer = ads;
        Context app = activity.getApplicationContext();
        // The SDK must start off the main thread (an ANR otherwise).
        new Thread(() -> {
            try {
                MobileAds.initialize(app, new InitializationConfig.Builder(appId).build());
            } catch (RuntimeException e) {
                // No ads this session; the loading screen leaves at once.
                Log.e(TAG, "ADS SDK start failed: " + e);
                nativeService(SERVICE_OFFLINE);
                return;
            }
            Log.i(TAG, "ADS SDK started, preloading " + units.length + " places");
            for (int place = 0; place < units.length; place++) {
                preload(place);
            }
            serviceUp = true;
            nativeService(SERVICE_UP);
        }, "whale_ads").start();
    }

    /**
     * Follows the game's activity in front (#482: a new one after a
     * recreation has the same class). Main thread only.
     */
    private static void follow(Activity activity) {
        if (following) {
            return;
        }
        following = true;
        activity.getApplication().registerActivityLifecycleCallbacks(
                new Application.ActivityLifecycleCallbacks() {
                    @Override
                    public void onActivityResumed(Activity resumed) {
                        if (resumed.getClass() == gameClass) {
                            nativeFront(true);
                        }
                    }

                    @Override
                    public void onActivityPaused(Activity paused) {
                        if (paused.getClass() == gameClass) {
                            nativeFront(false);
                        }
                    }

                    @Override
                    public void onActivityCreated(Activity created, Bundle state) {}

                    @Override
                    public void onActivityStarted(Activity started) {}

                    @Override
                    public void onActivityStopped(Activity stopped) {}

                    @Override
                    public void onActivitySaveInstanceState(Activity saved, Bundle state) {}

                    @Override
                    public void onActivityDestroyed(Activity destroyed) {}
                });
    }

    /**
     * Follows Android's default network (#793): when a connection is
     * validated again, Rust restarts the preloads that failed at once, since
     * the SDK's own retries wait ever longer. The callback is one for the
     * whole process, on `main`; the network at launch is read again for
     * every activity (#806), so one that opens later in the same process
     * does not inherit the first one's "offline". Main thread only.
     */
    private static void watchNetwork(Activity activity) {
        ConnectivityManager network = activity.getApplicationContext()
                .getSystemService(ConnectivityManager.class);
        if (network == null) {
            return;
        }
        NetworkCapabilities now = network.getNetworkCapabilities(network.getActiveNetwork());
        online = now != null && now.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED);
        Log.i(TAG, "ADS network " + (online ? "up" : "down") + " at launch"
                + (serviceUp ? ", service already up" : ""));
        if (serviceUp) {
            // The SDK of an earlier activity in this process (#806).
            nativeService(SERVICE_UP);
        } else if (!online) {
            // Nothing will come: the loading screen goes on at once (#795).
            nativeService(SERVICE_OFFLINE);
        }
        if (watching) {
            return;
        }
        try {
            network.registerDefaultNetworkCallback(new ConnectivityManager.NetworkCallback() {
                @Override
                public void onCapabilitiesChanged(Network net, NetworkCapabilities caps) {
                    setOnline(caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED));
                }

                @Override
                public void onLost(Network net) {
                    setOnline(false);
                }
            }, main);
            watching = true;
        } catch (RuntimeException e) {
            // Too many callbacks in the app, or no permission: the SDK's own
            // retries and the retry on resume still run.
            Log.w(TAG, "ADS network watch failed: " + e);
        }
    }

    private static void setOnline(boolean up) {
        if (up == online) {
            return;
        }
        online = up;
        Log.i(TAG, up ? "ADS network up" : "ADS network down");
        if (up) {
            nativeOnline();
        }
    }

    private static void preload(int place) {
        String key = keys[place];
        if (units[place].isEmpty()) {
            Log.i(TAG, "ADS " + key + " has no unit");
            return;
        }
        try {
            startPreload(place, key);
        } catch (RuntimeException e) {
            // The place reads not ready; the game's retry starts it over.
            Log.e(TAG, "ADS " + key + " preload failed: " + e);
            nativeReady(place, false);
        }
    }

    private static void startPreload(int place, String key) {
        AdRequest request = new AdRequest.Builder(units[place]).build();
        PreloadConfiguration config = buffer > 0
                ? new PreloadConfiguration(request, buffer)
                : new PreloadConfiguration(request);
        RewardedAdPreloader.start(key, config, new PreloadCallback() {
            @Override
            public void onAdPreloaded(String id, ResponseInfo info) {
                Log.i(TAG, "ADS " + id + " ready");
                nativeReady(place, true);
            }

            @Override
            public void onAdsExhausted(String id) {
                Log.i(TAG, "ADS " + id + " used, loading the next");
                nativeReady(place, false);
            }

            @Override
            public void onAdFailedToPreload(String id, LoadAdError error) {
                // The SDK retries on its own, ever slower; Rust reports the
                // failure and may start the preload over (retry, #710).
                int code = error.getCode().getValue();
                Log.w(TAG, "ADS " + id + " failed to load: " + code + " " + error.getMessage());
                nativeFailed(place, code);
                nativeReady(place, RewardedAdPreloader.isAdAvailable(id));
            }
        });
    }

    /**
     * Starts the place's preload over (#710): the SDK's own retries wait
     * longer after each failure, and a fresh start asks right away. Rust
     * calls it only for a place that failed, at most every RETRY_GAP.
     */
    public static void retry(int place) {
        if (!serviceUp || place < 0 || place >= units.length || units[place].isEmpty()) {
            return;
        }
        new Thread(() -> {
            String key = keys[place];
            if (RewardedAdPreloader.isAdAvailable(key)) {
                Log.i(TAG, "ADS " + key + " ready, no restart");
                nativeReady(place, true);
                return;
            }
            try {
                RewardedAdPreloader.destroy(key);
            } catch (RuntimeException e) {
                Log.e(TAG, "ADS " + key + " destroy failed: " + e);
                nativeReady(place, false);
                return;
            }
            Log.i(TAG, "ADS " + key + " preload restarted");
            preload(place);
        }, "whale_ads").start();
    }

    /** Shows the place's preloaded ad; its news goes back tagged `ad`. */
    public static void show(Activity activity, int place, int ad) {
        activity.runOnUiThread(() -> {
            String key = place >= 0 && place < keys.length ? keys[place] : null;
            RewardedAd rewarded = key == null ? null : RewardedAdPreloader.pollAd(key);
            if (rewarded == null) {
                Log.w(TAG, "ADS no ad to show for place " + place);
                nativeAdEvent(ad, CLOSED);
                return;
            }
            // The buffer's next ad, if one is already in.
            nativeReady(place, RewardedAdPreloader.isAdAvailable(key));
            String unit = units[place];
            rewarded.setAdEventCallback(new RewardedAdEventCallback() {
                @Override
                public void onAdShowedFullScreenContent() {
                    nativeAdEvent(ad, SHOWN);
                }

                @Override
                public void onAdDismissedFullScreenContent() {
                    nativeAdEvent(ad, CLOSED);
                }

                @Override
                public void onAdFailedToShowFullScreenContent(FullScreenContentError error) {
                    Log.w(TAG, "ADS " + key + " failed to show: " + error.getMessage());
                    nativeAdEvent(ad, CLOSED);
                }

                @Override
                public void onAdPaid(AdValue value) {
                    paid(place, unit, rewarded.getResponseInfo(), value);
                }
            });
            rewarded.setImmersiveMode(true);
            rewarded.show(activity, reward -> nativeAdEvent(ad, REWARDED));
        });
    }

    /** What an impression paid, with the ad source that filled it. */
    private static void paid(int place, String unit, ResponseInfo info, AdValue value) {
        AdSourceResponseInfo source = info == null ? null : info.getLoadedAdSourceResponseInfo();
        nativePaid(place, value.getValueMicros(), value.getCurrencyCode(),
                precision(value.getPrecisionType()), unit,
                info == null ? "" : info.getResponseId(),
                source == null ? "" : source.getName(),
                source == null ? "" : source.getId(),
                source == null ? "" : source.getAdapterClassName());
    }

    private static int precision(PrecisionType type) {
        if (type == PrecisionType.ESTIMATED) {
            return PRECISION_ESTIMATED;
        }
        if (type == PrecisionType.PUBLISHER_PROVIDED) {
            return PRECISION_PUBLISHER_PROVIDED;
        }
        if (type == PrecisionType.PRECISE) {
            return PRECISION_PRECISE;
        }
        return PRECISION_UNKNOWN;
    }

    private static native void nativeReady(int place, boolean ready);

    private static native void nativeFailed(int place, int code);

    private static native void nativeAdEvent(int ad, int event);

    private static native void nativeFront(boolean front);

    private static native void nativeOnline();

    private static native void nativeService(int service);

    private static native void nativePaid(int place, long micros, String currency, int precision, String unit, String responseId, String network, String networkId, String adapter);
}
