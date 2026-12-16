//! What `Telemetry.java` must do that no Rust test can see: the trait has
//! one `user_id`, and the Java behind it feeds two Firebase services.

const JAVA: &str =
    include_str!("../android/src/main/java/br/com/whalecoderz/telemetry/Telemetry.java");

/// The body of the static method `name`, from its signature to the line that
/// closes it (four spaces and `}`, the class's indentation).
fn method_body<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let start = source.find(&format!("public static void {name}("))?;
    let rest = &source[start..];
    let end = rest.find("\n    }\n")?;
    Some(&rest[..end])
}

#[test]
fn the_user_id_goes_to_analytics_and_crashlytics() {
    let body = method_body(JAVA, "userId").expect("Telemetry.userId exists");
    assert!(body.contains("analytics.setUserId(id)"), "{body}");
    assert!(
        body.contains("crashlytics.setUserId(id)"),
        "a crash report must carry the player's id: {body}"
    );
}

#[test]
fn method_body_stops_at_the_method_end() {
    let source = "class A {\n    public static void a(int x) {\n        b();\n    }\n\n    public static void c() {\n        d();\n    }\n}\n";
    assert_eq!(
        method_body(source, "a"),
        Some("public static void a(int x) {\n        b();")
    );
    assert_eq!(method_body(source, "missing"), None);
}

const EXITS: &str =
    include_str!("../android/src/main/java/br/com/whalecoderz/telemetry/ExitReasons.java");

/// The body of the method whose signature starts with `signature`, as
/// `method_body` cuts it.
fn body_from<'a>(source: &'a str, signature: &str) -> Option<&'a str> {
    let start = source.find(signature)?;
    let rest = &source[start..];
    let end = rest.find("\n    }\n")?;
    Some(&rest[..end])
}

#[test]
fn the_previous_exit_carries_the_stage_its_process_reached() {
    // #987: the system's record, then "stage=" and the newest stage, or
    // "none" for a process that died before its first.
    let record = body_from(EXITS, "static String record(").expect("ExitReasons.record exists");
    assert!(record.contains("\"none\""), "{record}");
    assert!(record.contains("exit + \" stage=\" + reached"), "{record}");
    let tell = body_from(EXITS, "private static void tell(").expect("ExitReasons.tell exists");
    assert!(
        tell.contains("record(exit.toString(), exit.getProcessStateSummary())"),
        "{tell}"
    );
    // The logcat line is the report's own text: the device proof reads it.
    assert!(tell.contains("Log.i(TAG, \"EXIT \" + text)"), "{tell}");
    assert!(tell.contains("new PreviousExit(text)"), "{tell}");
}

#[test]
fn reach_keeps_the_stage_with_the_exit_and_logs_its_line() {
    let reach = method_body(EXITS, "reach").expect("ExitReasons.reach exists");
    assert!(reach.contains("setProcessStateSummary("), "{reach}");
    // The same line `stage_line` gives, which the device proof greps.
    assert_eq!(crate::stage_line("x"), "EXIT stage x");
    assert!(reach.contains("\"EXIT stage \" + stage"), "{reach}");
}
