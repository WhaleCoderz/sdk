package br.com.whalecoderz.store;

import android.app.Activity;
import android.app.Application;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

import com.revenuecat.purchases.CacheFetchPolicy;
import com.revenuecat.purchases.CustomerInfo;
import com.revenuecat.purchases.DeviceIdentifierCollectionMode;
import com.revenuecat.purchases.ProductType;
import com.revenuecat.purchases.PurchaseParams;
import com.revenuecat.purchases.Purchases;
import com.revenuecat.purchases.PurchasesConfiguration;
import com.revenuecat.purchases.PurchasesError;
import com.revenuecat.purchases.PurchasesErrorCode;
import com.revenuecat.purchases.VerificationResult;
import com.revenuecat.purchases.interfaces.GetStoreProductsCallback;
import com.revenuecat.purchases.interfaces.LogInCallback;
import com.revenuecat.purchases.interfaces.PurchaseCallback;
import com.revenuecat.purchases.interfaces.ReceiveCustomerInfoCallback;
import com.revenuecat.purchases.models.StoreProduct;
import com.revenuecat.purchases.models.StoreTransaction;
import com.revenuecat.purchases.models.Transaction;

import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * In-app purchases through RevenueCat over Google Play Billing, for the
 * game. Rust (crates/whale-store/src/android.rs) calls the static methods
 * below; every answer goes back through the native methods, which only set
 * the library's state.
 *
 * Nothing starts on its own: the game calls configure once per process,
 * with the player's id and the ids of what it sells. RevenueCat then loads
 * the products and the player's whole list of purchases; the list is asked
 * again each time the game's activity comes back in front (the store's
 * payment sheet is an activity of its own), and the products too while none
 * came (a session that opened offline).
 *
 * A list goes to Rust with `fresh` true only when the server sent it in this
 * session: a fetch, a purchase, a logIn to another player. False when
 * RevenueCat pushed it on its own (the listener, which may hand the cache),
 * when it may come from the cache (a restore that found nothing to send
 * answers with it; a fresh fetch follows) and when RevenueCat built it on
 * the device because the server failed (VERIFIED_ON_DEVICE: no purchase
 * that is not a subscription in it).
 *
 * RevenueCat answers for the player the game asked for last (`wanted`): a
 * logIn that failed is tried again at each resume and at each purchase,
 * and no purchase starts while RevenueCat is still another player (it
 * would go to that player's customer).
 */
public final class Store {
    private static final String TAG = "whale_store";

    // How a purchase that did not close ended, as Rust's `Outcome` reads it.
    private static final int CANCELLED = 0;
    private static final int PENDING = 1;
    private static final int FAILED = 2;

    // What a refusal erases from the customer, RevenueCat's reserved keys:
    // Tenjin's install id and the device's identifiers
    // collectDeviceIdentifiers sets (11.7.0: the advertising id and the IP;
    // no Android ID). Its $deviceVersion, the model and the system's
    // version, names no one and stays.
    private static final String ERASED = "$tenjinId,$gpsAdId,$ip";

    // The lists' separators, as Rust's codec reads them.
    private static final char RECORD = '\u001e';
    private static final char FIELD = '\u001f';

    private static final Handler main = new Handler(Looper.getMainLooper());

    /** RevenueCat was configured, once per process. Main thread only. */
    private static boolean configured;
    /** The class of the game's activity: the payment sheet is not it. */
    private static Class<?> gameClass;
    /** The products RevenueCat loaded, by id: a purchase needs the object. */
    private static final Map<String, StoreProduct> products = new ConcurrentHashMap<>();
    /** The ids of what the game sells, one per line. Main thread only. */
    private static String productIds = "";
    /** The player the game asked for last. Main thread only. */
    private static String wanted = "";
    /** A logIn is on its way. Main thread only. */
    private static boolean loggingIn;
    /**
     * The last attribution ids, set again after a logIn, once the game
     * said them (`attributionKnown`). Main thread only.
     */
    private static String tenjinId = "";
    private static boolean deviceIds;
    private static boolean attributionKnown;

    private Store() {}

    /**
     * Configures RevenueCat with the game's public `apiKey` as player
     * `appUserId`, loads the products of `productIds` (one per line) and the
     * player's list, and follows the game's activity. Only the first call of
     * the process counts.
     */
    public static void configure(Activity activity, String apiKey, String appUserId, String productIds) {
        activity.runOnUiThread(() -> begin(activity, apiKey, appUserId, productIds));
    }

    private static void begin(Activity activity, String apiKey, String appUserId, String productIds) {
        if (configured) {
            return;
        }
        gameClass = activity.getClass();
        try {
            // MANUAL_ONLY: the device's identifiers (the advertising id among
            // them) go only when the game asks, with the player's consent;
            // the default sends them as soon as an attribution id is set.
            Purchases.configure(new PurchasesConfiguration.Builder(activity.getApplicationContext(), apiKey)
                    .appUserID(appUserId)
                    .deviceIdentifierCollectionMode(DeviceIdentifierCollectionMode.MANUAL_ONLY)
                    .build());
        } catch (RuntimeException e) {
            // No store this session: the game shows no product.
            Log.e(TAG, "STORE configure failed: " + e);
            return;
        }
        configured = true;
        wanted = appUserId;
        Store.productIds = productIds;
        Log.i(TAG, "STORE configured");
        Purchases store = Purchases.getSharedInstance();
        store.setUpdatedCustomerInfoListener(info -> sendLedger(info, false));
        follow(activity);
        loadProducts(store);
        fetchLedger();
    }

    /** Asks the player's list from the server again. Main thread only. */
    private static void fetchLedger() {
        Purchases.getSharedInstance().getCustomerInfo(CacheFetchPolicy.FETCH_CURRENT, new ReceiveCustomerInfoCallback() {
            @Override
            public void onReceived(CustomerInfo info) {
                sendLedger(info, true);
            }

            @Override
            public void onError(PurchasesError error) {
                Log.w(TAG, "STORE list failed: " + describe(error));
            }
        });
    }

    private static void loadProducts(Purchases store) {
        List<String> ids = Arrays.asList(productIds.split("\n"));
        store.getProducts(ids, ProductType.INAPP, new GetStoreProductsCallback() {
            @Override
            public void onReceived(List<StoreProduct> found) {
                StringBuilder text = new StringBuilder();
                for (StoreProduct product : found) {
                    products.put(product.getId(), product);
                    if (text.length() > 0) {
                        text.append(RECORD);
                    }
                    text.append(product.getId()).append(FIELD)
                            .append(product.getPrice().getFormatted()).append(FIELD)
                            .append(product.getPrice().getAmountMicros()).append(FIELD)
                            .append(product.getPrice().getCurrencyCode());
                }
                nativeProducts(text.toString());
            }

            @Override
            public void onError(PurchasesError error) {
                // The game shows no product; the next resume asks again.
                Log.w(TAG, "STORE products failed: " + describe(error));
                nativeProducts("");
            }
        });
    }

    /**
     * Asks the list again each time the game's activity comes back in front
     * (#482: a new one after a recreation has the same class), the products
     * while there are none, and the logIn while RevenueCat is not the player
     * the game asked for. Main thread only.
     */
    private static void follow(Activity activity) {
        activity.getApplication().registerActivityLifecycleCallbacks(
                new Application.ActivityLifecycleCallbacks() {
                    @Override
                    public void onActivityResumed(Activity resumed) {
                        if (resumed.getClass() == gameClass) {
                            if (products.isEmpty()) {
                                loadProducts(Purchases.getSharedInstance());
                            }
                            logInWanted();
                        }
                    }

                    @Override
                    public void onActivityPaused(Activity paused) {}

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
     * Opens the store's payment sheet for `productId` over the game's
     * activity. It ends in nativeBought and a fresh list, or in nativeEnded.
     */
    public static void buy(Activity activity, String productId) {
        activity.runOnUiThread(() -> startPurchase(activity, productId));
    }

    private static void startPurchase(Activity activity, String productId) {
        StoreProduct product = products.get(productId);
        if (!configured || product == null) {
            Log.w(TAG, "STORE " + productId + " is not on sale");
            nativeEnded(productId, FAILED, PurchasesErrorCode.ProductNotAvailableForPurchaseError.getCode());
            return;
        }
        if (!wanted.equals(Purchases.getSharedInstance().getAppUserID())) {
            // It would go to the previous player's customer.
            Log.w(TAG, "STORE " + productId + " not started: the player's logIn has not gone through");
            logInWanted();
            nativeEnded(productId, FAILED, PurchasesErrorCode.OperationAlreadyInProgressError.getCode());
            return;
        }
        Purchases.getSharedInstance().purchase(
                new PurchaseParams.Builder(activity, product).build(),
                new PurchaseCallback() {
                    @Override
                    public void onCompleted(StoreTransaction bought, CustomerInfo info) {
                        nativeBought(transactionId(bought, info), productId, bought.getPurchaseTime());
                        sendLedger(info, true);
                    }

                    @Override
                    public void onError(PurchasesError error, boolean userCancelled) {
                        Log.i(TAG, "STORE " + productId + " not bought: " + describe(error));
                        if (userCancelled) {
                            nativeEnded(productId, CANCELLED, error.getCode().getCode());
                        } else if (error.getCode() == PurchasesErrorCode.PaymentPendingError) {
                            nativeEnded(productId, PENDING, error.getCode().getCode());
                        } else {
                            nativeEnded(productId, FAILED, error.getCode().getCode());
                        }
                    }
                });
    }

    /**
     * The id the list gives the purchase `bought` (RevenueCat's
     * transactionIdentifier), found by its Google order id; the order id if
     * the list does not hold it.
     */
    private static String transactionId(StoreTransaction bought, CustomerInfo info) {
        String order = bought.getOrderId();
        if (order == null) {
            return "";
        }
        for (Transaction transaction : info.getNonSubscriptionTransactions()) {
            if (order.equals(transaction.getStoreTransactionId())) {
                return transaction.getTransactionIdentifier();
            }
        }
        return order;
    }

    /**
     * Sends the purchases Google Play holds to RevenueCat again, then asks
     * the server's list: a restore that finds nothing to send answers from
     * the cache (11.7.0's restorePurchases with CacheFetchPolicy.default()).
     */
    public static void restore() {
        main.post(() -> {
            if (!configured) {
                return;
            }
            Purchases.getSharedInstance().restorePurchases(new ReceiveCustomerInfoCallback() {
                @Override
                public void onReceived(CustomerInfo info) {
                    sendLedger(info, false);
                    fetchLedger();
                }

                @Override
                public void onError(PurchasesError error) {
                    Log.w(TAG, "STORE restore failed: " + describe(error));
                }
            });
        });
    }

    /**
     * The player is now `appUserId` (RevenueCat's logIn): their fresh list.
     */
    public static void identify(String appUserId) {
        main.post(() -> {
            if (!configured) {
                return;
            }
            wanted = appUserId;
            logInWanted();
        });
    }

    /**
     * Logs in as `wanted` while RevenueCat is another player, one logIn at a
     * time; as the player already, fetches the list (a logIn as the current
     * player answers from the cache, 11.7.0). A logIn that failed (no
     * internet) leaves `wanted` to the next resume or purchase. A logIn
     * copies the attribution ids only from an anonymous customer (11.7.0),
     * so the last ones are set again on the new one. Main thread only.
     */
    private static void logInWanted() {
        Purchases store = Purchases.getSharedInstance();
        if (wanted.equals(store.getAppUserID())) {
            fetchLedger();
            return;
        }
        if (loggingIn) {
            return;
        }
        loggingIn = true;
        String asked = wanted;
        store.logIn(asked, new LogInCallback() {
            @Override
            public void onReceived(CustomerInfo info, boolean created) {
                loggingIn = false;
                applyAttribution(Purchases.getSharedInstance());
                sendLedger(info, true);
                if (!wanted.equals(asked)) {
                    // The game asked for another player meanwhile.
                    logInWanted();
                }
            }

            @Override
            public void onError(PurchasesError error) {
                loggingIn = false;
                Log.w(TAG, "STORE logIn failed, tried again at the next resume: " + describe(error));
            }
        });
    }

    /**
     * With `devices` (the player's consent to attribution): Tenjin's install
     * id (`tenjin`, empty for none) and the device's identifiers, for
     * RevenueCat to send the purchases to Tenjin. Without it: the install
     * id and the device's identifiers erased from the customer (`ERASED`;
     * an earlier session may have set them).
     */
    public static void attribution(String tenjin, boolean devices) {
        main.post(() -> {
            tenjinId = tenjin;
            deviceIds = devices;
            attributionKnown = true;
            if (!configured) {
                return;
            }
            applyAttribution(Purchases.getSharedInstance());
        });
    }

    /**
     * The last attribution ids, on the current customer; nothing before the
     * game said them. An attribute set to null is deleted (RevenueCat's
     * "Deleting Attributes"). Main thread.
     */
    private static void applyAttribution(Purchases store) {
        if (!attributionKnown) {
            return;
        }
        if (deviceIds) {
            if (!tenjinId.isEmpty()) {
                store.setTenjinAnalyticsInstallationID(tenjinId);
            }
            store.collectDeviceIdentifiers();
            return;
        }
        Map<String, String> erased = new HashMap<>();
        for (String key : ERASED.split(",")) {
            erased.put(key, null);
        }
        store.setAttributes(erased);
    }

    /**
     * The purchases that are not subscriptions of `info`, to Rust. `fresh`
     * when the caller asked the server; a list RevenueCat built on the device
     * after a server error is never fresh.
     */
    private static void sendLedger(CustomerInfo info, boolean fresh) {
        if (fresh && info.getEntitlements().getVerification() == VerificationResult.VERIFIED_ON_DEVICE) {
            Log.w(TAG, "STORE list built on the device (server error): not fresh");
            fresh = false;
        }
        StringBuilder text = new StringBuilder();
        for (Transaction transaction : info.getNonSubscriptionTransactions()) {
            if (text.length() > 0) {
                text.append(RECORD);
            }
            text.append(transaction.getTransactionIdentifier()).append(FIELD)
                    .append(transaction.getProductIdentifier()).append(FIELD)
                    .append(transaction.getPurchaseDate().getTime());
        }
        nativeLedger(info.getOriginalAppUserId(), text.toString(), fresh);
    }

    private static String describe(PurchasesError error) {
        return error.getCode() + " (" + error.getCode().getCode() + "): " + error.getMessage();
    }

    private static native void nativeProducts(String products);

    private static native void nativeLedger(String user, String transactions, boolean fresh);

    private static native void nativeBought(String id, String product, long purchasedAtMs);

    private static native void nativeEnded(String product, int outcome, int code);
}
