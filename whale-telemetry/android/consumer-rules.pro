# Rust calls Telemetry's and ExitReasons' static methods by name (start,
# event, property, userId, consent, crashLog, crashKey, panic, through
# whale_android::with_class), and the game's Java calls lifecycle,
# gameClosed and report: R8 must keep them.
-keep class br.com.whalecoderz.telemetry.** { *; }
