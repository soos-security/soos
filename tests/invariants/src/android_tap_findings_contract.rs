//! GitHub #913 phone findings of the first real-hardware run of the tap unlock (spec
//! `AI/architect_spec_tap_unlock_hardware_findings.md` section 3; matrix THF5–THF9):
//!
//! - THF5: the tap shows no page: `ProximityTapActivity` is transparent, sets no content view
//!   before an outcome, finishes quietly on any failure and shows one short line when the answer
//!   was sent (or the key is missing); the notification stays after a cancelled prompt;
//! - THF6: the token resumes after an app update or a reboot only through the owner's stored
//!   choice (`TokenResume`, `ProximityResume`, one `startToken` with exactly two callers);
//! - THF7: the one manifest receiver (owner authorization of 2026-12-23);
//! - THF8: the JVM test of the new pure rules, every test pinned by name;
//! - THF9: docs, ADRs, matrix rows and walkthrough.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contract tests utilize direct assertions, panics, and indexing"
)]

use crate::android_twa_contract::{attr, elements, kotlin_main, main_sources, manifest, JVM_TESTS};
use crate::remote_companion_contract::{exists, read};

const TAP_ACTIVITY_KT: &str = "ProximityTapActivity.kt";
const SWITCH_KT: &str = "ProximityActivity.kt";
const SERVICE_KT: &str = "ProximityService.kt";
const TOKEN_KT: &str = "Proximity.kt";
const TAP_KT: &str = "ProximityTap.kt";
const STORE_KT: &str = "Store.kt";
const THEMES: &str = "android/app/src/main/res/values/themes.xml";
const JVM_TEST: &str = "ProximityResumeTest.kt";
const BOOT: &str = "android.intent.action.BOOT_COMPLETED";
const UPDATED: &str = "android.intent.action.MY_PACKAGE_REPLACED";

/// The body of the function that starts with `signature`, up to the next `\n    }` at its depth.
fn body<'a>(text: &'a str, signature: &str) -> &'a str {
    let start = text
        .find(signature)
        .unwrap_or_else(|| panic!("`{signature}` exists"));
    let end = text[start..].find("\n    }\n").expect("the function ends") + start;
    &text[start..end]
}

/// THF5: the tap activity is transparent and shows nothing but the system sheet before an
/// outcome; failures finish quietly; the sent answer shows one short line; the notification is
/// no longer auto-cancelled.
#[test]
fn test_thf5_tap_shows_only_the_fingerprint_sheet() {
    let xml = manifest();
    let activity = elements(&xml, "activity")
        .into_iter()
        .find(|(head, _)| {
            attr(head, "android:name").is_some_and(|n| n.ends_with(".ProximityTapActivity"))
        })
        .expect("ProximityTapActivity");
    assert_eq!(
        attr(&activity.0, "android:theme").as_deref(),
        Some("@style/Theme.Soos.Tap")
    );
    assert_eq!(
        attr(&activity.0, "android:excludeFromRecents").as_deref(),
        Some("true")
    );
    assert!(
        attr(&activity.0, "android:noHistory").is_none(),
        "no noHistory: an OEM credential activity must not finish the prompt"
    );
    let themes = read(THEMES);
    let theme = &themes[themes
        .find("<style name=\"Theme.Soos.Tap\"")
        .expect("Theme.Soos.Tap")..];
    let theme = &theme[..theme.find("</style>").unwrap()];
    for needle in [
        "parent=\"android:Theme.Translucent.NoTitleBar\"",
        "<item name=\"android:windowIsTranslucent\">true</item>",
        "<item name=\"android:windowBackground\">@android:color/transparent</item>",
        "<item name=\"android:backgroundDimEnabled\">false</item>",
        "<item name=\"android:windowAnimationStyle\">@null</item>",
    ] {
        assert!(
            theme.contains(needle),
            "{THEMES}: Theme.Soos.Tap needs {needle}"
        );
    }

    let tap = kotlin_main(TAP_ACTIVITY_KT);
    let on_create = body(&tap, "override fun onCreate(");
    assert!(
        !on_create.contains("setContentView"),
        "no page before an outcome"
    );
    assert!(!tap.contains("LinearLayout"), "the old page is gone");
    assert_eq!(
        tap.matches("setContentView(").count(),
        1,
        "only the short line"
    );
    let done = body(&tap, "private fun done(");
    for needle in [
        "if (outcome != SENT_TEXT && outcome != KEY_TEXT) return finish()",
        "TapLabel.sent(Store(context).origin)",
        "filterTouchesWhenObscured = true",
        "postDelayed({ finish() }, CLOSE_DELAY_MS)",
    ] {
        assert!(done.contains(needle), "done() needs {needle}");
    }
    assert!(tap.contains(
        "override fun onAuthenticationError(errorCode: Int, errString: CharSequence) = finish()"
    ));
    assert!(!tap.contains("CANCELLED_TEXT"));
    for forbidden in ["setAutoCancel", "FLAG_NOT_TOUCHABLE", "noHistory", "Toast"] {
        assert!(
            !tap.contains(forbidden),
            "{TAP_ACTIVITY_KT} must not use {forbidden}"
        );
    }
    // The success path is today's: the notification is removed in sign(), right after answer().
    let sign = body(&tap, "private fun sign(");
    let answer = sign.find("ProximityService.tap.answer(").unwrap();
    let cancel = sign.find("TapNotice.cancel(this)").unwrap();
    assert!(answer < cancel);
    assert!(kotlin_main(TAP_KT)
        .contains("fun sent(origin: String?): String = \"Unlock sent to ${pcName(origin)}.\""));
}

/// THF6: the resume goes only through the owner's stored choice and every need of the switch;
/// the one start function has exactly two callers; an owner's stop stores "off".
#[test]
fn test_thf6_token_resumes_only_through_the_owner_choice() {
    let token = kotlin_main(TOKEN_KT);
    for needle in [
        "object TokenResume {",
        &format!("val ACTIONS = setOf(\"{BOOT}\", \"{UPDATED}\")"),
        "action in ACTIONS && choice == true && granted && bluetooth && screenLock",
    ] {
        assert!(token.contains(needle), "{TOKEN_KT} needs {needle}");
    }
    let switch = kotlin_main(SWITCH_KT);
    for needle in [
        "internal fun startToken(context: Context): Boolean = try {",
        "} catch (_: RuntimeException) { false }",
        "class ProximityResume : BroadcastReceiver() {",
        "ProximityPermissions.required(Build.VERSION.SDK_INT)",
        "context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED",
        "getSystemService(BluetoothManager::class.java)?.adapter?.isEnabled == true",
        "getSystemService(KeyguardManager::class.java)?.isDeviceSecure == true",
        "if (TokenResume.wanted(intent.action, Store(context).token, granted, bluetooth, secure)) startToken(context)",
        "if (startToken(this)) Store(this).token = true else note = FAILED_TEXT",
    ] {
        assert!(switch.contains(needle), "{SWITCH_KT} needs {needle}");
    }
    let callers: usize = main_sources()
        .iter()
        .map(|(_, text)| text.matches("startToken(").count())
        .sum();
    assert_eq!(
        callers, 3,
        "the definition plus two callers: the switch and the receiver"
    );
    assert_eq!(switch.matches("startToken(").count(), 3);
    let service = kotlin_main(SERVICE_KT);
    assert!(service.contains(
        "if (intent?.action == ACTION_START) start() else handle(ProximityEvent.USER_STOP).also { Store(this).token = false }"
    ));
    for forbidden in ["BOOT_COMPLETED", "MY_PACKAGE_REPLACED", "token = true"] {
        assert!(
            !service.contains(forbidden),
            "{SERVICE_KT} must not use {forbidden}"
        );
    }
    // The shell store keeps the choice without naming the proximity token, null until set.
    let store = kotlin_main(STORE_KT);
    for needle in [
        "var token: Boolean?",
        "if (prefs.contains(TOKEN)) prefs.getBoolean(TOKEN, false) else null",
        "const val TOKEN = \"token\"",
    ] {
        assert!(store.contains(needle), "{STORE_KT} needs {needle}");
    }
    // Only the switch writes "on"; only the owner's stop writes "off".
    let writes_on: usize = main_sources()
        .iter()
        .map(|(_, text)| text.matches(".token = true").count())
        .sum();
    assert_eq!(writes_on, 1);
}

/// THF7: exactly one receiver, unexported, not direct-boot aware, with exactly the two
/// broadcasts; no new permission (RECEIVE_BOOT_COMPLETED was already declared).
#[test]
fn test_thf7_one_unexported_receiver_for_the_two_broadcasts() {
    let xml = manifest();
    let receivers = elements(&xml, "receiver");
    assert_eq!(receivers.len(), 1, "one receiver");
    let (head, whole) = &receivers[0];
    assert_eq!(
        attr(head, "android:name").as_deref(),
        Some(".ProximityResume")
    );
    assert_eq!(attr(head, "android:exported").as_deref(), Some("false"));
    assert!(attr(head, "android:directBootAware").is_none());
    assert!(attr(head, "android:permission").is_none());
    assert_eq!(whole.matches("<intent-filter").count(), 1);
    assert_eq!(whole.matches("<action ").count(), 2);
    for action in [BOOT, UPDATED] {
        assert!(whole.contains(&format!("<action android:name=\"{action}\" />")));
    }
    assert!(!whole.contains("<data") && !whole.contains("<category"));
    assert!(!xml.contains("LOCKED_BOOT_COMPLETED"));
    assert_eq!(
        xml.matches("<uses-permission ").count(),
        10,
        "no new permission"
    );
}

/// THF8: every JVM test of the new pure rules, pinned by name in file order.
#[test]
fn test_thf8_jvm_test_names_are_pinned() {
    let text = read(&format!("{JVM_TESTS}/{JVM_TEST}"));
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let names: Vec<&str> = lines
        .windows(2)
        .filter(|pair| pair[0] == "@Test")
        .map(|pair| {
            pair[1]
                .strip_prefix("fun ")
                .and_then(|rest| rest.split('(').next())
                .expect("`@Test` is followed by its `fun`")
        })
        .collect();
    assert_eq!(text.matches("@Test").count(), names.len());
    assert_eq!(
        names,
        [
            "bothBroadcastsResumeWhenTheOwnerLeftItOnAndEverythingIsThere",
            "eachMissingConditionAloneKeepsItOff",
            "noOtherBroadcastEverResumesIt",
            "aFirstInstallWithoutAStoredChoiceNeverResumes",
            "theConfirmationNamesThePcOrAFallback",
        ]
    );
    for forbidden in ["Ignore", "Assume", "assume"] {
        assert!(
            !text.contains(forbidden),
            "{JVM_TEST} must not use {forbidden}"
        );
    }
}

/// THF10 (owner addition of 2026-12-23): one steady notification. The rule is pure and pinned by
/// its JVM sequence tests; the service only asks it; the notification no longer times out with one
/// challenge and shows no time.
#[test]
fn test_thf10_one_steady_notification_per_pc() {
    let tap = kotlin_main(TAP_KT);
    for needle in [
        "enum class TapNoticeStep { POST, KEEP, CANCEL, NONE }",
        "class TapNoticeRule {",
        "const val GRACE_MS = 8_000L",
        "if (shown == source) return TapNoticeStep.KEEP",
        "now - lastLive < GRACE_MS -> TapNoticeStep.KEEP",
    ] {
        assert!(tap.contains(needle), "{TAP_KT} needs {needle}");
    }
    let service = kotlin_main(SERVICE_KT);
    let changed = body(&service, "private fun tapChanged()");
    for needle in [
        "val rule = TapNotice.rule",
        "rule.clear()",
        "rule.at(live?.source, live?.expiresAt ?: now, now)",
        "if (step == TapNoticeStep.POST) TapNotice.show(this, TapLabel.title(Store(this).origin))",
        "if (step == TapNoticeStep.CANCEL) TapNotice.cancel(this)",
        "main.postDelayed(tapExpiry, rule.delay(now))",
    ] {
        assert!(changed.contains(needle), "tapChanged() needs {needle}");
    }
    assert_eq!(
        service.matches("TapNotice.show(").count(),
        1,
        "one post site"
    );
    let activity = kotlin_main(TAP_ACTIVITY_KT);
    let notice = &activity[activity.find("object TapNotice {").unwrap()..];
    for needle in [
        "val rule = TapNoticeRule()",
        ".setWhen(0)",
        ".setShowWhen(false)",
        ".setOnlyAlertOnce(true)",
        "rule.clear()",
    ] {
        assert!(notice.contains(needle), "TapNotice needs {needle}");
    }
    assert!(!notice.contains("setTimeoutAfter"));
    let text = read(&format!("{JVM_TESTS}/TapNoticeRuleTest.kt"));
    let names: Vec<&str> = text
        .lines()
        .map(str::trim)
        .collect::<Vec<_>>()
        .windows(2)
        .filter(|pair| pair[0] == "@Test")
        .map(|pair| {
            pair[1]
                .strip_prefix("fun ")
                .unwrap()
                .split('(')
                .next()
                .unwrap()
        })
        .collect();
    assert_eq!(text.matches("@Test").count(), names.len());
    assert_eq!(
        names,
        [
            "challengesEveryTwoSecondsForAMinutePostOnceAndNeverCancel",
            "nineSecondsWithoutALiveChallengeCancelOnceThenANewChallengePostsOnce",
            "theGracePeriodKeepsTheNotificationAfterTheLastChallengeExpires",
            "anotherCentralReplacesTheNotification",
            "clearCancelsOnceAndALaterChallengePostsAgain",
            "theNextCheckIsTheExpiryWhileLiveThenTheEndOfTheGrace",
        ]
    );
}

/// THF9: documents.
#[test]
fn test_thf9_docs_adr_matrix_walkthrough() {
    let tap_doc = read("Docs/PROXIMITY_TAP_UNLOCK.md");
    let app = &tap_doc
        [tap_doc.find("### The app").unwrap()..tap_doc.find("## 4. Relay residual").unwrap()];
    for needle in ["Unlock sent to <PC name>.", "transparent", "fails quietly"] {
        assert!(app.contains(needle), "the app section covers `{needle}`");
    }
    let pairing = read("Docs/PROXIMITY_PAIRING.md");
    for needle in [
        "MY_PACKAGE_REPLACED",
        "BOOT_COMPLETED",
        "ForegroundServiceStartNotAllowedException",
    ] {
        assert!(
            pairing.contains(needle),
            "Docs/PROXIMITY_PAIRING.md covers `{needle}`"
        );
    }
    let decisions = read("AI/DECISIONS.md");
    let tap_adr = decisions
        .split("\n* **[")
        .find(|e| e.contains("Proximity Tap Unlock: Signed Challenge From the Paired Phone"))
        .unwrap();
    assert!(tap_adr.contains("(18) **Amendment 2026-12-23: the phone findings"));
    let token_adr = decisions
        .split("\n* **[")
        .find(|e| e.starts_with("2026-12-12] Android Proximity Token Service"))
        .unwrap();
    assert!(token_adr.contains("(12) **Amendment 2026-12-23"));
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in 5..=10 {
        assert_eq!(
            matrix.matches(&format!("| THF{row} |")).count(),
            1,
            "row THF{row}"
        );
    }
    assert!(exists("AI/walkthroughs/479_android_tap_findings.md"));
}
