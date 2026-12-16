package br.com.whalecoderz.consent;

import android.app.Activity;
import android.app.Application;
import android.content.Context;
import android.content.SharedPreferences;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.provider.Settings;
import android.util.Log;

import com.google.android.ump.ConsentDebugSettings;
import com.google.android.ump.ConsentForm;
import com.google.android.ump.ConsentInformation;
import com.google.android.ump.ConsentRequestParameters;
import com.google.android.ump.FormError;
import com.google.android.ump.UserMessagingPlatform;

import java.lang.ref.WeakReference;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Locale;

/**
 * Google's consent message (UMP) for the game. Rust
 * (crates/whale-consent/src/android.rs) calls the static methods below on
 * the game's activity; every answer goes back through the native methods,
 * which only set the library's state, and the game passes the signals on to
 * each SDK itself.
 *
 * At every start: the consent update (requestConsentInfoUpdate), with the
 * stored answer sent at once; the form where it is due, loaded while the
 * game plays and shown with the game held still (#727); the tries of the
 * Rust rule (nativeRetry) and again when the network comes back; a form due
 * while the game is not calm waits until it is (calm, #801). The game holds
 * a privacy button that opens openPrivacyOptions. Every failed UMP call
 * (nativeFailed) and every step that gets through after failing
 * (nativeRecovered) go to Rust too, for the game's crash reports.
 *
 * Nothing starts on its own: the game calls start, which registers the
 * lifecycle callbacks that move a form whose activity went away to the
 * game's new one (#730). All the state lives on the main thread.
 */
public final class Consent {
    private static final String TAG = "whale_consent";

    // What the player chose in UMP's form, in the IAB TCF strings UMP keeps
    // in the default preferences: one digit per purpose, purpose 1 (store
    // and access information on the device) first.
    private static final String PURPOSES = "IABTCF_PurposeConsents";
    private static final String TC_STRING = "IABTCF_TCString";
    private static final String GPP_STRING = "IABGPP_HDR_GppString";

    private static final Handler main = new Handler(Looper.getMainLooper());
    /** The longest wait for the game to stop before the form shows anyway. */
    private static final long HOLD_WAIT_MS = 2000;
    private static final long HOLD_POLL_MS = 16;
    /** The frame the game's last update made still renders after it stops. */
    private static final long HOLD_MARGIN_MS = 250;

    // The UMP call an answer follows, as Rust's `Step` numbers them
    // (nativeFailed, nativeRecovered).
    private static final int UPDATE = 0;
    private static final int FORM_LOAD = 1;
    private static final int FORM_SHOW = 2;
    private static final int PRIVACY_OPTIONS = 3;
    /** The answer an earlier launch stored: no call, never a failure. */
    private static final int STORED = -1;

    private static ConsentInformation consent;
    /** The launch's request (with the test geography): retries reuse it. */
    private static ConsentRequestParameters request;
    /** The game is held still for a form (src/hold.rs on the Rust side). */
    private static boolean holding;
    /**
     * The activity whose form holds the game (#730): only its close or its
     * end lets the game go. A new activity in the same process may hold the
     * game before the old one's end reaches us.
     */
    private static WeakReference<Activity> holder = new WeakReference<>(null);
    /**
     * The activity the consent form loads or shows for now (#730): the
     * close of an older one, that went away, does not end this one's try.
     */
    private static WeakReference<Activity> formFor = new WeakReference<>(null);
    // The form's tries (#724): one load at a time, the next try waiting in
    // `main`.
    private static boolean formLoading;
    private static Runnable nextTry;
    // The update's tries (#793): one request at a time, the next waiting in
    // `main`, and whether the last one failed.
    private static boolean updating;
    private static boolean updateFailed;
    private static Runnable nextUpdate;
    /** The game's activity, for the tries the network triggers. */
    private static WeakReference<Activity> game = new WeakReference<>(null);
    /** A form came due while the game was not calm and waits for it (#801). */
    private static boolean formWaiting;
    /** Android has a validated connection (#793). */
    private static boolean online;
    private static boolean watching;
    /** The lifecycle callbacks are registered, once per process. */
    private static boolean following;

    private Consent() {}

    /**
     * Asks UMP for this launch's answer and shows the form where it is due.
     * The game calls it at every launch, on each new activity. `eeaTest`
     * (only a test build sets it): UMP answers as in the EEA on this device,
     * so the GDPR message opens outside Europe; `reset` forgets the stored
     * answer first, so it opens again without clearing the app's data.
     */
    public static void start(Activity activity, boolean eeaTest, boolean reset) {
        activity.runOnUiThread(() -> begin(activity, eeaTest, reset));
    }

    private static void begin(Activity activity, boolean eeaTest, boolean reset) {
        consent = UserMessagingPlatform.getConsentInformation(activity);
        ConsentRequestParameters.Builder builder = new ConsentRequestParameters.Builder();
        if (eeaTest) {
            if (reset) {
                consent.reset();
            }
            String device = hashedDevice(activity);
            Log.i(TAG, "CONSENT test: EEA geography, device " + device
                    + (reset ? ", answer reset" : ""));
            builder.setConsentDebugSettings(new ConsentDebugSettings.Builder(activity)
                    .setDebugGeography(ConsentDebugSettings.DebugGeography.DEBUG_GEOGRAPHY_EEA)
                    .addTestDeviceHashedId(device)
                    .build());
        }
        request = builder.build();
        game = new WeakReference<>(activity);
        follow(activity);
        requestUpdate(activity, 0);
        // The answer an earlier launch stored, before this launch's update
        // answers: the game need not wait for the network to use it.
        answer(activity, STORED, null);
        watchNetwork(activity);
    }

    /**
     * A form on screen goes away with its activity (#727, #730): the
     * callbacks hand it to the game's new activity. Registered once, by the
     * first start.
     */
    private static void follow(Activity activity) {
        if (following) {
            return;
        }
        following = true;
        activity.getApplication().registerActivityLifecycleCallbacks(
                new Application.ActivityLifecycleCallbacks() {
                    @Override
                    public void onActivityDestroyed(Activity destroyed) {
                        gone(destroyed);
                    }

                    @Override
                    public void onActivityCreated(Activity created, Bundle state) {}

                    @Override
                    public void onActivityStarted(Activity started) {}

                    @Override
                    public void onActivityResumed(Activity resumed) {}

                    @Override
                    public void onActivityPaused(Activity paused) {}

                    @Override
                    public void onActivityStopped(Activity stopped) {}

                    @Override
                    public void onActivitySaveInstanceState(Activity saved, Bundle state) {}
                });
    }

    /**
     * Where a consent step goes on (#730): the activity it began on, or,
     * when that one went away, the game's activity now (a new one in the
     * same process). Null when neither can show anything.
     */
    private static Activity live(Activity activity) {
        if (!activity.isFinishing() && !activity.isDestroyed()) {
            return activity;
        }
        Activity now = game.get();
        if (now == null || now == activity || now.isFinishing() || now.isDestroyed()) {
            return null;
        }
        return now;
    }

    /**
     * The consent update (#793). Offline it fails with 2, and on a first
     * launch without a stored answer no ad loads until it gets through: it
     * tries again after the waits of the Rust rule and, after the last one,
     * when the network comes back. `failed` counts the tries that already
     * failed.
     */
    private static void requestUpdate(Activity began, int failed) {
        nextUpdate = null;
        Activity activity = live(began);
        if (updating || activity == null) {
            return;
        }
        updating = true;
        consent.requestConsentInfoUpdate(
                activity,
                request,
                () -> {
                    updating = false;
                    if (updateFailed) {
                        updateFailed = false;
                        Log.i(TAG, "CONSENT update done on try " + (failed + 1));
                        nativeRecovered(UPDATE, failed + 1);
                    }
                    showConsentForm(activity, 0, false, false);
                },
                error -> {
                    updating = false;
                    updateFailed = true;
                    answer(activity, UPDATE, error);
                    long wait = nativeRetry(failed + 1, error.getErrorCode());
                    if (wait < 0) {
                        Log.w(TAG, "CONSENT update waits for the network after "
                                + (failed + 1) + " tries");
                        return;
                    }
                    Log.i(TAG, "CONSENT update try " + (failed + 2) + " in " + wait + " ms");
                    nextUpdate = () -> requestUpdate(activity, failed + 1);
                    main.postDelayed(nextUpdate, wait);
                });
    }

    /**
     * Follows Android's default network (#793): when a connection is
     * validated again, a failed update or form tries again. The callback is
     * one for the whole process; the network at launch is read again for
     * every activity, so a new one never inherits an old "offline".
     */
    private static void watchNetwork(Activity activity) {
        ConnectivityManager network = activity.getApplicationContext()
                .getSystemService(ConnectivityManager.class);
        if (network == null) {
            return;
        }
        // The callback answers at once with the network already up: that
        // is no return of the network.
        NetworkCapabilities now = network.getNetworkCapabilities(network.getActiveNetwork());
        online = now != null && now.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED);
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
            // Too many callbacks in the app, or no permission: the tries of
            // the next launch and the privacy button still run.
            Log.w(TAG, "CONSENT network watch failed: " + e);
        }
    }

    private static void setOnline(boolean up) {
        if (up == online) {
            return;
        }
        online = up;
        if (!up) {
            return;
        }
        Activity activity = game.get();
        if (activity == null || consent == null) {
            return;
        }
        if (updateFailed) {
            if (nextUpdate != null) {
                main.removeCallbacks(nextUpdate);
            }
            Log.i(TAG, "CONSENT update again: network up");
            requestUpdate(activity, 0);
        } else if (!updating && !formLoading && nextTry == null
                && consent.getConsentStatus() == ConsentInformation.ConsentStatus.REQUIRED) {
            Log.i(TAG, "CONSENT form again: network up");
            showConsentForm(activity, 0, false, false);
        }
    }

    /**
     * Google's consent message, where the rules want it. The form loads
     * while the game plays (its web view is off screen) and shows only once
     * the game holds still (#727).
     *
     * UMP gives the form's web view about 10 s, with no setting for it: a
     * slow phone or network times out just before the form is ready (#724).
     * `failed` counts the tries that already failed; the Rust rule says
     * whether to try again and after how long. `asked`: the privacy options
     * form failed, so the message shows even after an answer, to change it.
     *
     * The form never opens on its own while the game is not calm (#801):
     * the game says whether it may open now (nativeFormNow) before the
     * load, after it, and once more with the game still, right before the
     * show (#804); one that may not waits for the calm (`calm`). `tapped`:
     * the player asked with the privacy button, which opens it anywhere.
     */
    private static void showConsentForm(Activity began, int failed, boolean asked, boolean tapped) {
        nextTry = null;
        if (formLoading) {
            Log.i(TAG, "CONSENT form already loading");
            return;
        }
        Activity activity = live(began);
        if (activity == null) {
            return;
        }
        if (activity != began) {
            Log.i(TAG, "CONSENT form moves to the new activity");
        }
        if (!consent.isConsentFormAvailable()
                || (!asked && consent.getConsentStatus() != ConsentInformation.ConsentStatus.REQUIRED)) {
            answer(activity, FORM_LOAD, null);
            return;
        }
        if (!nativeFormNow(tapped)) {
            waitForCalm();
            return;
        }
        formWaiting = false;
        formLoading = true;
        formFor = new WeakReference<>(activity);
        UserMessagingPlatform.loadConsentForm(
                activity,
                form -> {
                    if (activity.isFinishing() || activity.isDestroyed()) {
                        // Loaded for an activity that went away (#730): the
                        // game's new one loads its own, unless `gone`
                        // already moved the form there.
                        if (formFor.get() == activity) {
                            formLoading = false;
                            reopen(activity);
                        }
                        return;
                    }
                    // The game may have left its calm while the form loaded.
                    if (!nativeFormNow(tapped)) {
                        formLoading = false;
                        waitForCalm();
                        return;
                    }
                    whileStill(activity, "form", () -> {
                        // With the game still its screen no longer moves: a
                        // change in the frame of the check above shows up
                        // here (#804).
                        if (!nativeFormNow(tapped)) {
                            formLoading = false;
                            letGo(activity, "form");
                            waitForCalm();
                            return;
                        }
                        showForm(activity, form, failed, asked, tapped);
                    }, () -> {
                        // Not already open again by `gone` (#730).
                        if (formFor.get() == activity) {
                            formLoading = false;
                            reopen(activity);
                        }
                    });
                },
                error -> formDone(activity, FORM_LOAD, failed, asked, tapped, error));
    }

    /** The form came due while the game was not calm: it opens at the calm. */
    private static void waitForCalm() {
        if (!formWaiting) {
            Log.i(TAG, "CONSENT form waits for the game to be calm");
        }
        formWaiting = true;
    }

    /**
     * The game turned calm (#801, #804): a consent form that waited opens
     * now, with its tries counted from zero.
     */
    public static void calm(Activity activity) {
        activity.runOnUiThread(() -> {
            if (!formWaiting || formLoading || consent == null) {
                return;
            }
            formWaiting = false;
            if (nextTry != null) {
                main.removeCallbacks(nextTry);
            }
            Log.i(TAG, "CONSENT form opens: the game is calm");
            showConsentForm(activity, 0, false, false);
        });
    }

    private static void showForm(Activity activity, ConsentForm form, int failed, boolean asked, boolean tapped) {
        form.show(activity, error -> {
            letGo(activity, "form");
            formDone(activity, FORM_SHOW, failed, asked, tapped, error);
        });
    }

    /**
     * One try of the consent form ended at `step` (its load or its show):
     * answered, closed or failed.
     */
    private static void formDone(Activity activity, int step, int failed, boolean asked, boolean tapped,
            FormError error) {
        if (formFor.get() != activity) {
            // The form of an activity that went away, already open again in
            // the new one (#730).
            answer(activity, step, error);
            return;
        }
        formLoading = false;
        answer(activity, step, error);
        if ((activity.isFinishing() || activity.isDestroyed()) && reopen(activity)) {
            return;
        }
        if (error != null) {
            tryAgainLater(activity, failed + 1, asked, tapped, error.getErrorCode());
        } else if (failed > 0) {
            Log.i(TAG, "CONSENT form done on try " + (failed + 1));
            nativeRecovered(FORM_SHOW, failed + 1);
        }
    }

    private static void tryAgainLater(Activity activity, int failed, boolean asked, boolean tapped, int code) {
        long wait = nativeRetry(failed, code);
        if (wait < 0) {
            Log.w(TAG, "CONSENT form gave up after " + failed + " tries");
            return;
        }
        Log.i(TAG, "CONSENT form try " + (failed + 1) + " in " + wait + " ms");
        nextTry = () -> showConsentForm(activity, failed, asked, tapped);
        main.postDelayed(nextTry, wait);
    }

    /**
     * Stops the game, then runs `show` once it stopped and its last frame
     * rendered. A game that does not stop in HOLD_WAIT_MS (the activity went
     * to the background) gets the form anyway. `dropped` (or null) runs
     * instead when the activity went away meanwhile. The form's close must
     * call letGo.
     */
    private static void whileStill(Activity activity, String what, Runnable show, Runnable dropped) {
        holding = true;
        holder = new WeakReference<>(activity);
        nativeHold(true);
        main.post(new Runnable() {
            private final long start = SystemClock.uptimeMillis();

            @Override
            public void run() {
                long waited = SystemClock.uptimeMillis() - start;
                boolean held = nativeHeld();
                if (!held && waited < HOLD_WAIT_MS) {
                    main.postDelayed(this, HOLD_POLL_MS);
                    return;
                }
                if (held) {
                    Log.i(TAG, "CONSENT game still after " + waited + " ms, showing the " + what);
                } else {
                    Log.w(TAG, "CONSENT game not still after " + waited + " ms, showing the "
                            + what + " anyway");
                }
                main.postDelayed(() -> {
                    if (activity.isFinishing() || activity.isDestroyed()) {
                        letGo(activity, what);
                        if (dropped != null) {
                            dropped.run();
                        }
                        return;
                    }
                    show.run();
                }, HOLD_MARGIN_MS);
            }
        });
    }

    /**
     * `owner`'s form closed (or never showed): the game goes on. A form of
     * another activity than the one holding the game changes nothing (#730).
     */
    private static void letGo(Activity owner, String what) {
        if (!holding) {
            return;
        }
        if (holder.get() != owner) {
            Log.i(TAG, "CONSENT game stays held: the " + what + " was not the holder's");
            return;
        }
        holding = false;
        holder = new WeakReference<>(null);
        nativeHold(false);
        Log.i(TAG, "CONSENT game goes on after the " + what);
    }

    /**
     * An activity is going away: its form went with it. Only the activity
     * holding the game lets it go (#730): a new one in the same process may
     * already hold it for its own form.
     */
    private static void gone(Activity activity) {
        main.post(() -> {
            boolean form = formLoading && formFor.get() == activity;
            letGo(activity, "activity");
            if (!form) {
                return;
            }
            // Its form went with it, shown or still loading: UMP may never
            // answer a load for a destroyed activity, and `formLoading` would
            // keep the new one from asking again.
            formLoading = false;
            formFor = new WeakReference<>(null);
            reopen(activity);
        });
    }

    /**
     * A consent form that went away with its activity, still unanswered,
     * opens again in the game's new activity, if one came (#730). True when
     * it does.
     */
    private static boolean reopen(Activity gone) {
        if (live(gone) == null || consent == null
                || consent.getConsentStatus() != ConsentInformation.ConsentStatus.REQUIRED) {
            return false;
        }
        Log.i(TAG, "CONSENT form went with its activity: opens again");
        showConsentForm(gone, 0, false, false);
        return true;
    }

    /**
     * UMP's answer now, to Rust, after the call at `step` (STORED: none).
     * A failed call goes to Rust first (nativeFailed: the step and the
     * code, never the message). No answer yet (UNKNOWN: the first launch
     * offline, or UMP failing) sends no signals, and what the game set
     * before stands.
     */
    private static void answer(Activity activity, int step, FormError error) {
        if (error != null) {
            Log.w(TAG, "CONSENT " + stepName(step) + " failed: " + error.getErrorCode() + " "
                    + error.getMessage());
            nativeFailed(step, error.getErrorCode());
        }
        int status = consent.getConsentStatus();
        ConsentInformation.PrivacyOptionsRequirementStatus privacy =
                consent.getPrivacyOptionsRequirementStatus();
        boolean ads = consent.canRequestAds();
        // One line per answer: the proof of the GDPR paths.
        Log.i(TAG, "CONSENT status " + status + ", can request ads " + ads
                + ", privacy options " + privacy);
        Grants grants = switch (status) {
            case ConsentInformation.ConsentStatus.NOT_REQUIRED -> Grants.ALL;
            case ConsentInformation.ConsentStatus.OBTAINED -> tcf(activity);
            case ConsentInformation.ConsentStatus.REQUIRED -> Grants.NONE;
            default -> null;
        };
        if (grants == null) {
            return;
        }
        nativeSignals(status, grants.analytics(), grants.adStorage(), grants.adUserData(),
                grants.adPersonalization(), ads,
                privacy == ConsentInformation.PrivacyOptionsRequirementStatus.REQUIRED);
    }

    /** The step's name in a log line. */
    private static String stepName(int step) {
        return switch (step) {
            case UPDATE -> "update";
            case FORM_LOAD -> "form load";
            case FORM_SHOW -> "form show";
            case PRIVACY_OPTIONS -> "privacy options";
            default -> "stored answer";
        };
    }

    /** What one answer grants: measuring and each of the three ad signals. */
    private record Grants(boolean analytics, boolean adStorage, boolean adUserData, boolean adPersonalization) {
        static final Grants ALL = new Grants(true, true, true, true);
        static final Grants NONE = new Grants(false, false, false, false);
    }

    /**
     * The signals from the TCF purposes in UMP's answer, as Google maps them
     * for Consent Mode (Tag Platform, "Implement TCF strings"): ad storage is
     * purpose 1; ad user data needs 1 and 7 (measure ad performance); ad
     * personalization 3 and 4 (create and use a profile). Measuring
     * (analytics_storage) by purpose 1 is the project's choice: Google's
     * table does not map analytics_storage. An answer with no TCF string (a
     * GPP message, US states) grants nothing: changing that is the owner's
     * call.
     */
    private static Grants tcf(Context context) {
        SharedPreferences preferences = context.getSharedPreferences(
                context.getPackageName() + "_preferences", Context.MODE_PRIVATE);
        String purposes = preferences.getString(PURPOSES, "");
        // Which message answered: TCF (GDPR) or GPP (US states).
        Log.i(TAG, "CONSENT strings: tcf " + preferences.contains(TC_STRING)
                + ", gpp " + preferences.contains(GPP_STRING) + ", purposes '" + purposes + "'");
        boolean storage = purpose(purposes, 1);
        return new Grants(storage, storage, storage && purpose(purposes, 7),
                purpose(purposes, 3) && purpose(purposes, 4));
    }

    /** Whether the player agreed to TCF purpose `n` (1 is the first digit). */
    private static boolean purpose(String purposes, int n) {
        return purposes.length() >= n && purposes.charAt(n - 1) == '1';
    }

    /** UMP's id for a test device: MD5 of ANDROID_ID, upper-case hex. */
    private static String hashedDevice(Context context) {
        String id = Settings.Secure.getString(context.getContentResolver(), Settings.Secure.ANDROID_ID);
        try {
            byte[] digest = MessageDigest.getInstance("MD5")
                    .digest((id == null ? "" : id).getBytes(StandardCharsets.UTF_8));
            StringBuilder hex = new StringBuilder();
            for (byte b : digest) {
                hex.append(String.format(Locale.ROOT, "%02X", b));
            }
            return hex.toString();
        } catch (NoSuchAlgorithmException e) {
            return "";
        }
    }

    /**
     * The player's privacy button. Before any answer (the message timed
     * out, #724) it loads and shows the consent message itself, with the
     * same tries. After an answer, Google's privacy options form; when UMP's
     * own load of that form timed out at launch ("Failed to load and cache
     * a form"), it stays "being loading" for the whole session, so the
     * consent message loads in a new web view instead and shows the same
     * choices to change (after a fresh update: the one at launch may have
     * failed as well, "No valid response received yet").
     */
    public static void openPrivacyOptions(Activity activity) {
        activity.runOnUiThread(() -> {
            if (consent == null) {
                Log.w(TAG, "CONSENT privacy options before start: nothing to show");
                return;
            }
            if (consent.getConsentStatus() == ConsentInformation.ConsentStatus.REQUIRED) {
                if (nextTry != null) {
                    main.removeCallbacks(nextTry);
                }
                Log.i(TAG, "CONSENT privacy options: no answer yet, consent form instead");
                showConsentForm(activity, 0, false, true);
                return;
            }
            // The form loads and shows in one call: the game holds still
            // from the tap (#727).
            whileStill(activity, "privacy options",
                    () -> UserMessagingPlatform.showPrivacyOptionsForm(activity, error -> {
                        letGo(activity, "privacy options");
                        answer(activity, PRIVACY_OPTIONS, error);
                        if (error != null) {
                            // A fresh update first: the one at launch may
                            // have failed too, and then no form is available.
                            Log.i(TAG, "CONSENT privacy options not ready, consent form instead");
                            consent.requestConsentInfoUpdate(
                                    activity,
                                    request,
                                    () -> showConsentForm(activity, 0, true, true),
                                    update -> answer(activity, UPDATE, update));
                        }
                    }), null);
        });
    }

    private static native void nativeSignals(int status, boolean analytics, boolean adStorage, boolean adUserData, boolean adPersonalization, boolean canRequestAds, boolean privacyButton);

    private static native void nativeHold(boolean still);

    private static native boolean nativeHeld();

    private static native boolean nativeFormNow(boolean tapped);

    private static native long nativeRetry(int failed, int code);

    private static native void nativeFailed(int step, int code);

    private static native void nativeRecovered(int step, int attempt);
}
