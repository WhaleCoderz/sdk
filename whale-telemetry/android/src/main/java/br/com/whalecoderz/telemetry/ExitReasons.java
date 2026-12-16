package br.com.whalecoderz.telemetry;

import android.app.ActivityManager;
import android.app.ApplicationExitInfo;
import android.content.Context;
import android.content.SharedPreferences;
import android.util.Log;

import java.nio.charset.StandardCharsets;
import java.util.List;

/**
 * Why the game's last processes ended, as the system recorded it (#628): a
 * process that dies before its report leaves, or in a way Crashlytics does
 * not catch, still has its reason here on the next start. Only a process the
 * player was looking at counts: the system ends background ones all the
 * time. A close with the process alive never shows here; that is
 * Telemetry.gameClosed.
 *
 * Each process also says how far its start got (#987): the game calls
 * reach with the stage it just reached, the system keeps the newest one
 * with the process's exit (setProcessStateSummary), and the next start
 * writes it at the end of the PreviousExit's text, "stage=..." ("none" when
 * the process died before its first stage).
 */
public final class ExitReasons {
    private static final String TAG = "whale_telemetry";
    private static final String PREFERENCES = "exit_reasons";
    private static final String LAST_TOLD = "last_told";
    /** The system keeps a few; a loop of closes only needs its latest. */
    private static final int MOST_TOLD = 5;

    private ExitReasons() {}

    /**
     * Called by the game's Application as early as a new process can: the
     * library never starts itself.
     */
    public static void report(Context context) {
        try {
            tell(context);
        } catch (RuntimeException e) {
            // A diagnostic never stops the game from starting.
            Log.w(TAG, "EXIT could not read the last exits", e);
        }
    }

    /**
     * The stage the process just reached (#987), at most 128 bytes: the
     * system writes the newest one in this process's exit record, which the
     * next start reads. A Java stage is named here; the game's Rust ones
     * come through whale-telemetry's reach_stage. Never stops the game.
     */
    public static void reach(Context context, String stage) {
        try {
            ActivityManager system = context.getSystemService(ActivityManager.class);
            system.setProcessStateSummary(stage.getBytes(StandardCharsets.UTF_8));
            Log.i(TAG, "EXIT stage " + stage);
        } catch (RuntimeException e) {
            Log.w(TAG, "EXIT could not keep the stage " + stage, e);
        }
    }

    /**
     * The text of one exit: the system's record, then the stage its process
     * reached (#987).
     */
    static String record(String exit, byte[] stage) {
        String reached = stage == null || stage.length == 0
                ? "none"
                : new String(stage, StandardCharsets.UTF_8);
        return exit + " stage=" + reached;
    }

    private static void tell(Context context) {
        String game = context.getPackageName();
        ActivityManager system = context.getSystemService(ActivityManager.class);
        List<ApplicationExitInfo> exits = system.getHistoricalProcessExitReasons(game, 0, MOST_TOLD);
        SharedPreferences told = context.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE);
        long last = told.getLong(LAST_TOLD, 0);
        long newest = last;
        for (ApplicationExitInfo exit : exits) {
            if (exit.getTimestamp() <= last) {
                continue;
            }
            newest = Math.max(newest, exit.getTimestamp());
            String text = record(exit.toString(), exit.getProcessStateSummary());
            Log.i(TAG, "EXIT " + text);
            if (game.equals(exit.getProcessName()) && onScreen(exit) && !playerAsked(exit)) {
                Telemetry.nonFatal(context, new PreviousExit(text));
            }
        }
        if (newest != last) {
            told.edit().putLong(LAST_TOLD, newest).apply();
        }
    }

    private static boolean onScreen(ApplicationExitInfo exit) {
        return exit.getImportance() <= ActivityManager.RunningAppProcessInfo.IMPORTANCE_VISIBLE;
    }

    /** Ended from the system's settings, or to update the game. */
    private static boolean playerAsked(ApplicationExitInfo exit) {
        return switch (exit.getReason()) {
            case ApplicationExitInfo.REASON_USER_REQUESTED,
                    ApplicationExitInfo.REASON_USER_STOPPED,
                    ApplicationExitInfo.REASON_PACKAGE_UPDATED,
                    ApplicationExitInfo.REASON_PACKAGE_STATE_CHANGE -> true;
            default -> false;
        };
    }

    /** What Crashlytics shows: the system's whole record of the exit. */
    private static final class PreviousExit extends Exception {
        PreviousExit(String record) {
            super(record);
        }
    }
}
