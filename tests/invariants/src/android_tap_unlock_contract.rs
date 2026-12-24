//! Static contract of the phone side of tap to unlock (GitHub #684; ADR 2026-12-19 "Proximity
//! Tap Unlock: Signed Challenge From the Paired Phone", amendment of 2026-12-20; spec
//! `AI/architect_spec_android_tap_unlock.md`; matrix PTA1–PTA10).
//!
//! The Android tree is not built on the development host: these checks pin what can be verified
//! statically (the Kotlin constants against `crates/proximity/src`, the shared test vector, the
//! Keystore key policy, the confirmation path, the notification, the manifest and the docs);
//! `ProximityTapTest` (JVM) pins the parser, the encoder, the DER conversion and the exchange
//! machine, `proximity_tap_phone_vector_tests` (daemon) verifies the vector with the PC verifier,
//! and the `Android` CI job builds the app.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use crate::android_twa_contract::{attr, elements, kotlin_main, manifest, JVM_TESTS};
use crate::remote_companion_contract::{exists, read};

const TAP_KT: &str = "ProximityTap.kt";
const TAP_ACTIVITY_KT: &str = "ProximityTapActivity.kt";
const SERVICE_KT: &str = "ProximityService.kt";
const JVM_TEST: &str = "ProximityTapTest.kt";
const DAEMON_VECTOR: &str = "crates/daemon/tests/it/proximity_tap_phone_vector_tests.rs";
const DOC: &str = "Docs/PROXIMITY_TAP_UNLOCK.md";
const ADR_TITLE: &str = "Proximity Tap Unlock: Signed Challenge From the Paired Phone";
const SPEC: &str = "AI/architect_spec_android_tap_unlock.md";
const WALKTHROUGH: &str = "AI/walkthroughs/465_android_tap_unlock.md";

/// The value of `<prefix>"<value>"` in `text` (the first occurrence).
fn quoted_after(text: &str, prefix: &str) -> String {
    let start = text
        .find(prefix)
        .unwrap_or_else(|| panic!("`{prefix}` not found"))
        + prefix.len();
    let end = text[start..].find('"').expect("closing quote") + start;
    text[start..end].to_string()
}

/// The text after `prefix` up to the end of its line.
fn line_after(text: &str, prefix: &str) -> String {
    let start = text
        .find(prefix)
        .unwrap_or_else(|| panic!("`{prefix}` not found"))
        + prefix.len();
    let end = text[start..].find('\n').expect("end of line") + start;
    text[start..end].trim().to_string()
}

/// The concatenated hex string literals of the Rust `concat!` or the Kotlin `+` chain that
/// starts at `prefix` and ends at the first line ending with `;` or `)` alone.
fn hex_literals(text: &str, prefix: &str, end: &str) -> String {
    let start = text
        .find(prefix)
        .unwrap_or_else(|| panic!("`{prefix}` not found"));
    let stop = text[start..].find(end).expect("end of literal") + start;
    text[start..stop]
        .split('"')
        .skip(1)
        .step_by(2)
        .collect::<Vec<_>>()
        .concat()
}

/// PTA1: the Kotlin contract constants equal the Rust contract of `soos-proximity`.
#[test]
fn test_pta1_kotlin_constants_equal_the_rust_contract() {
    let gatt = read("crates/proximity/src/gatt.rs");
    let challenge_rs = read("crates/proximity/src/challenge.rs");
    let tap_rs = read("crates/proximity/src/tap.rs");
    let kotlin = kotlin_main(TAP_KT);
    assert_eq!(
        quoted_after(&kotlin, "const val CHALLENGE_UUID = \""),
        quoted_after(
            &gatt,
            "pub const TAP_CHALLENGE_CHARACTERISTIC_UUID: &str = \""
        )
    );
    assert_eq!(
        quoted_after(&kotlin, "const val RESPONSE_UUID = \""),
        quoted_after(
            &gatt,
            "pub const TAP_RESPONSE_CHARACTERISTIC_UUID: &str = \""
        )
    );
    for (kt, rs, source) in [
        (
            "const val CHALLENGE_LEN = ",
            "pub const CHALLENGE_LEN: usize = ",
            &challenge_rs,
        ),
        (
            "const val RESPONSE_LEN = ",
            "pub const RESPONSE_LEN: usize = ",
            &tap_rs,
        ),
        (
            "const val SIGNATURE_LEN = ",
            "pub const SIGNATURE_LEN: usize = ",
            &challenge_rs,
        ),
    ] {
        assert_eq!(
            line_after(&kotlin, kt),
            line_after(source, rs).trim_end_matches(';'),
            "{kt}"
        );
    }
    assert_eq!(
        line_after(&kotlin, "const val MAX_LIFETIME_MS = "),
        "5_000L"
    );
    assert!(challenge_rs.contains("pub const MAX_CHALLENGE_LIFETIME_MS: u64 = 5_000;"));
    assert_eq!(
        quoted_after(&kotlin, "const val CHALLENGE_MAGIC = \""),
        "SOOSPX"
    );
    assert!(challenge_rs.contains("pub const CHALLENGE_MAGIC: [u8; 6] = *b\"SOOSPX\";"));
    assert_eq!(
        quoted_after(&kotlin, "const val RESPONSE_MAGIC = \""),
        "SOOSPR"
    );
    assert!(tap_rs.contains("pub const RESPONSE_MAGIC: [u8; 6] = *b\"SOOSPR\";"));
    assert_eq!(
        quoted_after(&kotlin, "const val SIGNING_DOMAIN = \""),
        "soos-proximity-challenge-v1\\u0000"
    );
    assert!(challenge_rs
        .contains("pub const SIGNING_DOMAIN: &[u8] = b\"soos-proximity-challenge-v1\\0\";"));
    assert_eq!(
        quoted_after(&kotlin, "const val SIGNING_KEY_ALIAS = \""),
        "soos-proximity-v2"
    );
    // The pure file stays pure.
    for forbidden in ["import android.", "import androidx."] {
        assert!(
            !kotlin.contains(forbidden),
            "{TAP_KT} must not use {forbidden}"
        );
    }
}

/// PTA5: the shared vector of the JVM test and of the daemon test is the same 207 bytes.
#[test]
fn test_pta5_shared_vector_is_byte_equal() {
    let jvm = read(&format!("{JVM_TESTS}/{JVM_TEST}"));
    let kotlin_hex = [
        "const val CHALLENGE_HEX = ",
        "const val POINT_HEX = ",
        "const val RAW_HEX = ",
    ]
    .iter()
    .map(|prefix| hex_literals(&jvm, prefix, "\n        const val"))
    .collect::<Vec<_>>();
    let kotlin_response = format!(
        "534f4f53505201{}{}{}",
        kotlin_hex[0], kotlin_hex[1], kotlin_hex[2]
    );
    assert!(jvm.contains(
        "const val RESPONSE_HEX = \"534f4f53505201\" + CHALLENGE_HEX + POINT_HEX + RAW_HEX"
    ));
    let daemon = read(DAEMON_VECTOR);
    let rust_response = hex_literals(&daemon, "const RESPONSE_HEX: &str = concat!(", ");");
    assert_eq!(rust_response.len(), 2 * 207);
    assert_eq!(kotlin_response, rust_response);
    assert!(daemon.contains("P256Verifier.verify("));
    assert!(
        read("crates/daemon/tests/it/main.rs").contains("mod proximity_tap_phone_vector_tests;")
    );
}

/// PTA6: the key of the token is the per-use-authenticated v2 key; the retired v1 key is deleted.
#[test]
fn test_pta6_signing_key_requires_authentication_for_every_use() {
    let service = kotlin_main(SERVICE_KT);
    for needle in [
        "KeyGenParameterSpec.Builder(TapContract.SIGNING_KEY_ALIAS, KeyProperties.PURPOSE_SIGN)",
        ".setUserAuthenticationRequired(true)",
        ".setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL)",
        "store.getCertificate(TapContract.SIGNING_KEY_ALIAS)",
        "if (store.containsAlias(ProximityContract.KEY_ALIAS)) store.deleteEntry(ProximityContract.KEY_ALIAS)",
        "@RequiresApi(Build.VERSION_CODES.S)\nprivate object ProximityKey",
    ] {
        assert!(service.contains(needle), "{SERVICE_KT} needs {needle}");
    }
    assert!(
        !service.contains("KeyGenParameterSpec.Builder(ProximityContract.KEY_ALIAS"),
        "no new key under the v1 alias"
    );
    assert!(!service.contains("setUserAuthenticationValidityDurationSeconds"));
    assert!(!service.contains("setUserAuthenticationParameters(1"));
}

/// PTA7: the GATT routing: the challenge is taken only from a write with response to its
/// characteristic, the response is read through the exchange, everything else stays refused.
#[test]
fn test_pta7_gatt_routing() {
    let service = kotlin_main(SERVICE_KT);
    for needle in [
        "if (!responseNeeded) return",
        "if (characteristic.uuid != TapContract.CHALLENGE) {",
        "tap.write(device, offset, value, preparedWrite, SystemClock.elapsedRealtime())",
        "TapContract.RESPONSE -> tap.read(device, offset, SystemClock.elapsedRealtime())",
        "tap.execute(device, execute, SystemClock.elapsedRealtime())",
        "TapWrite.REFUSED -> respond(device, requestId, BluetoothGatt.GATT_FAILURE, null)",
        "val tap = TapExchange()",
        "tap.clear()",
        "TapNotice.cancel(this)",
    ] {
        assert!(service.contains(needle), "{SERVICE_KT} needs {needle}");
    }
    // The manifest: the tap activity is not exported and has no filter.
    let xml = manifest();
    let activity = elements(&xml, "activity")
        .into_iter()
        .find(|(head, _)| {
            attr(head, "android:name").is_some_and(|n| n.ends_with(".ProximityTapActivity"))
        })
        .expect("ProximityTapActivity");
    assert_eq!(
        attr(&activity.0, "android:exported").as_deref(),
        Some("false")
    );
    assert!(!activity.1.contains("<intent-filter"));
}

/// PTA8: nothing is signed without the owner's tap and a successful authentication: the signer
/// is the prompt's crypto object, `sign()` runs only from `onAuthenticationSucceeded`, and only
/// over the live challenge of the same central. The notification is one steady notification per
/// PC (GitHub #913, owner decision of 2026-12-23; was: removed at each challenge's expiry).
#[test]
fn test_pta8_sign_only_after_tap_and_authentication() {
    let activity = kotlin_main(TAP_ACTIVITY_KT);
    for needle in [
        "class ProximityTapActivity : Activity()",
        "BiometricPrompt.CryptoObject(signer)",
        ".setConfirmationRequired(true)",
        ".setAllowedAuthenticators(Authenticators.BIOMETRIC_STRONG or Authenticators.DEVICE_CREDENTIAL)",
        "val signer = result.cryptoObject?.signature ?: return done(FAILED_TEXT)",
        "?.takeIf { it.source == source } ?: return EXPIRED_TEXT",
        "signer.update(TapContract.message(live.challenge))",
        "filterTouchesWhenObscured = true",
        "PendingIntent.FLAG_IMMUTABLE",
        "NotificationManager.IMPORTANCE_LOW",
        "Notification.VISIBILITY_PRIVATE",
        ".setShowWhen(false)",
        "private object TapKey",
    ] {
        assert!(
            activity.contains(needle),
            "{TAP_ACTIVITY_KT} needs {needle}"
        );
    }
    assert_eq!(activity.matches(".sign()").count(), 1, "one signature call");
    assert_eq!(activity.matches("done(sign(").count(), 1);
    let succeeded = activity
        .find("override fun onAuthenticationSucceeded(")
        .unwrap();
    let error = activity
        .find("override fun onAuthenticationError(")
        .unwrap();
    let call = activity.find("done(sign(").unwrap();
    assert!(
        succeeded < call && call < error,
        "sign() is called from onAuthenticationSucceeded only"
    );
    for forbidden in [
        "setNegativeButton",
        "setDeviceCredentialAllowed",
        "android.util.Log",
        "Toast",
        "FLAG_MUTABLE",
        "IMPORTANCE_HIGH",
        "VISIBILITY_PUBLIC",
        "setFullScreenIntent",
    ] {
        assert!(
            !activity.contains(forbidden),
            "{TAP_ACTIVITY_KT} must not use {forbidden}"
        );
    }
    // One steady notification per PC (GitHub #913, owner decision of 2026-12-23): posted once
    // while challenges keep coming, removed 8 s after the last live one, on a sent answer, on a
    // stop or replaced for another PC; signing still needs the challenge live at that moment.
    let service = kotlin_main(SERVICE_KT);
    assert!(
        service.contains("val step = if (machine.state == ProximityState.STOPPED) rule.clear()")
    );
    assert!(service.contains("else rule.at(live?.source, live?.expiresAt ?: now, now)"));
    assert!(service.contains("main.postDelayed(tapExpiry, rule.delay(now))"));
    assert!(kotlin_main("ProximityTap.kt").contains("const val GRACE_MS = 8_000L"));
}

/// PTA9: the JVM test covers the parser, the encoder, the DER conversion and the machine.
#[test]
fn test_pta9_jvm_test_coverage() {
    let jvm = read(&format!("{JVM_TESTS}/{JVM_TEST}"));
    for needle in [
        "fun contractMatchesTheRustCrate",
        "fun onlyAWellFormedChallengeParses",
        "fun everyMalformedChallengeIsRefused",
        "fun derSignatureBecomesRawRS",
        "fun malformedDerIsRefused",
        "fun sharedVectorEncodesAndVerifies",
        "fun freshKeySignatureRoundTripsThroughRaw",
        "fun aChallengeLivesForItsOwnLifetimeFromReceipt",
        "fun aNewChallengeReplacesTheOldOneAndMalformedWritesChangeNothing",
        "fun aLongWriteIsBufferedInOrderPerCentral",
        "fun theResponseReadsEmptyWithoutAnAnswer",
        "fun anAnswerIsServedForExactlyOneRead",
        "fun anAnswerExpiresWithItsChallenge",
    ] {
        assert!(jvm.contains(needle), "{JVM_TEST} needs {needle}");
    }
}

/// PTA10: docs, ADR amendment, spec, matrix rows and walkthrough.
#[test]
fn test_pta10_docs_adr_matrix_walkthrough() {
    let doc = read(DOC);
    for needle in [
        "USE_BIOMETRIC",
        "soos-proximity-v2",
        "pair the phone again",
        "BiometricPrompt",
        "Unlock <PC name>?",
        "accepted the relay residual",
    ] {
        assert!(doc.contains(needle), "{DOC} must cover `{needle}`");
    }
    let not_built = &doc[doc.find("## 6. Not built yet").expect("section 6")..];
    assert!(
        !not_built.contains("**The phone app.**"),
        "the phone app is built"
    );
    assert!(not_built.contains("activity notice") && not_built.contains("Hardware validation"));
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE))
        .expect("the tap unlock ADR");
    for needle in [
        "Amendment 2026-12-20",
        "USE_BIOMETRIC",
        "soos-proximity-v2",
        "BiometricPrompt",
    ] {
        assert!(adr.contains(needle), "the ADR must cover `{needle}`");
    }
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in 1..=10 {
        assert_eq!(
            matrix.matches(&format!("| PTA{row} |")).count(),
            1,
            "AI/VERIFICATION_MATRIX.md has row PTA{row} once"
        );
    }
    assert!(exists(SPEC), "{SPEC}");
    assert!(exists(WALKTHROUGH), "{WALKTHROUGH}");
}

// ---------------------------------------------------------------------------------------
// PTA11–PTA13: the minor review follow-ups of the phone side (review of #896, walkthrough 472)
// ---------------------------------------------------------------------------------------

/// The JVM test of the proximity token (GitHub #682); it gains the screen lock stop event.
const TOKEN_JVM_TEST: &str = "ProximityTest.kt";
const TOKEN_KT: &str = "Proximity.kt";
const SWITCH_KT: &str = "ProximityActivity.kt";
const PAIRING_DOC: &str = "Docs/PROXIMITY_PAIRING.md";
const FOLLOW_UP_WALKTHROUGH: &str = "AI/walkthroughs/472_android_tap_unlock_follow_ups.md";

/// Every `@Test` function of `ProximityTapTest.kt`, in file order.
const TAP_JVM_TEST_NAMES: [&str; 33] = [
    "contractMatchesTheRustCrate",
    "onlyAWellFormedChallengeParses",
    "everyMalformedChallengeIsRefused",
    "derSignatureBecomesRawRS",
    "malformedDerIsRefused",
    "sharedVectorEncodesAndVerifies",
    "freshKeySignatureRoundTripsThroughRaw",
    "answerEncodingRefusesBadInputs",
    "pcNameIsTheFirstHostLabelOrAFallback",
    "aChallengeLivesForItsOwnLifetimeFromReceipt",
    "aNewChallengeReplacesTheOldOneAndMalformedWritesChangeNothing",
    "aLongWriteIsBufferedInOrderPerCentral",
    "theResponseReadsEmptyWithoutAnAnswer",
    "anAnswerIsServedForExactlyOneRead",
    "onlyTheCentralThatWroteTheChallengeTakesTheAnswer",
    "anAnswerExpiresWithItsChallenge",
    "anAnswerSurvivesANewerChallengeButNeverAForeignLive",
    "clearForgetsEverything",
    "aConsumedAnswerReadsEmptyAtEveryOffset",
    "aRequestOutsideTheLongReadConsumesTheAnswer",
    "anotherCentralsReadLeavesTheLongReadAlone",
    "aLongReadWithLargerStepsStillCompletes",
    "anAnswerThatFitsOneResponseIsConsumedByThatRead",
    "theStepOfALongReadFollowsTheReportedMtuOfThatLink",
    "aLinkChangeEndsTheLongReadTheLongWriteAndTheMtuOfThatCentral",
    "eachCentralHasItsOwnLongWriteBuffer",
    "theStateKeptPerCentralIsBoundedAndTheOldestGoesFirst",
    "clearForgetsTheLongWritesTheLongReadAndTheReportedMtus",
    "aCancelledLongWriteOfAWholeChallengeChangesNothing",
    "anMtuUnderTheAttMinimumCountsAsTheDefault",
    "resetForgetsTheChallengeTheAnswersAndTheLongWritesButKeepsTheMtus",
    "anAnswerThatFitsOneResponseHasNoNextPart",
    "aLongReadThatWasEndedRefusesEvenItsNextPart",
];

/// Every `@Test` function of `ProximityTest.kt`, in file order.
const TOKEN_JVM_TEST_NAMES: [&str; 10] = [
    "uuidsMatchTheRustContract",
    "knownX509KeyGivesItsUncompressedPoint",
    "generatedKeyRoundTrips",
    "anythingButAnUncompressedP256KeyIsRefused",
    "longReadSlices",
    "permissionsNeedAndroid12",
    "startThenAdvertisingRuns",
    "everyStopEventStopsFromStartingOrRunning",
    "nothingButTheUserStartsIt",
    "aMissingScreenLockStopsTheStartAndIsTheReasonKept",
];

/// The names of the `@Test` functions of the JVM test `file`, in file order. Every `@Test` must
/// stand alone on the line right before its `fun`, so that none escapes the listing.
fn jvm_test_names(file: &str) -> Vec<String> {
    let text = read(&format!("{JVM_TESTS}/{file}"));
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let names: Vec<String> = lines
        .windows(2)
        .filter(|pair| pair[0] == "@Test")
        .map(|pair| {
            let rest = pair[1]
                .strip_prefix("fun ")
                .unwrap_or_else(|| panic!("{file}: `@Test` is followed by `{}`", pair[1]));
            rest.split('(').next().unwrap().to_string()
        })
        .collect();
    assert_eq!(
        text.matches("@Test").count(),
        names.len(),
        "{file}: every `@Test` stands alone on the line before its `fun`"
    );
    names
}

/// Panics unless every one of `needles` occurs in `text`, each after the end of the previous one.
fn in_order(text: &str, needles: &[&str]) {
    let mut from = 0;
    for needle in needles {
        let at = text[from..]
            .find(needle)
            .unwrap_or_else(|| panic!("`{needle}` is missing or out of order"));
        from += at + needle.len();
    }
}

/// PTA11 (review of #896, finding 5): every JVM test of the tap unlock and of the proximity
/// token is pinned by name, in file order, so that none can vanish, be renamed or lose its
/// `@Test` unnoticed (PTA9 names 13 of them and PXA1 six).
#[test]
fn test_pta11_every_jvm_test_name_is_pinned() {
    assert_eq!(jvm_test_names(JVM_TEST), TAP_JVM_TEST_NAMES, "{JVM_TEST}");
    assert_eq!(
        jvm_test_names(TOKEN_JVM_TEST),
        TOKEN_JVM_TEST_NAMES,
        "{TOKEN_JVM_TEST}"
    );
    // No test is switched off: neither JUnit's `Ignore` (short or fully qualified) nor an
    // assumption appears anywhere in the two files.
    for file in [JVM_TEST, TOKEN_JVM_TEST] {
        let text = read(&format!("{JVM_TESTS}/{file}"));
        for forbidden in ["Ignore", "Assume", "assume"] {
            assert!(!text.contains(forbidden), "{file} must not use {forbidden}");
        }
    }
}

/// PTA12 (review of #896, findings 1 to 4): the code shape the JVM tests cannot see.
/// (1) The exchange follows each link (up, down, its ATT MTU) so that a consumed answer reads
/// empty; (2) an unexpected `RuntimeException` while the signer or the prompt is prepared signs
/// nothing, clears the exchange and shows the plain failure text; (3) the service checks for a
/// secure screen lock before any key work and the switch says "set a screen lock"; (4) the
/// long write buffers are kept per central and bounded.
#[test]
fn test_pta12_review_follow_ups_code_shape() {
    let tap = kotlin_main(TAP_KT);
    for needle in [
        "private val prepared = LinkedHashMap<Any, ByteArray>()",
        "private val mtus = LinkedHashMap<Any, Int>()",
        "const val DEFAULT_MTU = 23",
        "const val MAX_MTU = 517",
        "const val MAX_CENTRALS = 4",
        "fun mtu(source: Any, value: Int) = keep(mtus, source, value.coerceIn(DEFAULT_MTU, MAX_MTU))",
        "fun link(source: Any) {",
        "if (map.size >= MAX_CENTRALS) map.remove(map.keys.first())",
        "val part = now < current.third && offset in cursor + step..size",
        "if (!part || size - offset < step) serving = null",
    ] {
        assert!(tap.contains(needle), "{TAP_KT} needs {needle}");
    }
    assert!(
        !tap.contains("Pair<Any, ByteArray>"),
        "{TAP_KT}: no long write slot shared by the centrals"
    );
    // The service reports every link change and MTU to the exchange.
    let service = kotlin_main(SERVICE_KT);
    for needle in [
        "override fun onConnectionStateChange(device: BluetoothDevice, status: Int, newState: Int) = tap.link(device)",
        "override fun onMtuChanged(device: BluetoothDevice, mtu: Int) = tap.mtu(device, mtu)",
        "import android.app.KeyguardManager",
    ] {
        assert!(service.contains(needle), "{SERVICE_KT} needs {needle}");
    }
    // (3) In start(): the screen lock check, then (and only then) the key work.
    let start = &service[service.find("private fun start()").expect("start()")..];
    in_order(
        start,
        &[
            "val secure = getSystemService(KeyguardManager::class.java)?.isDeviceSecure == true",
            "if (!secure) return handle(ProximityEvent.NO_SCREEN_LOCK)",
            "keys.execute {",
            "ProximityKey.publicPoint()",
        ],
    );
    assert_eq!(service.matches("keys.execute {").count(), 1);
    let token = kotlin_main(TOKEN_KT);
    assert!(token.contains("BLUETOOTH_OFF, NO_SCREEN_LOCK }"));
    assert!(token.contains("ProximityEvent.NO_SCREEN_LOCK ->"));
    let switch = kotlin_main(SWITCH_KT);
    assert!(switch.contains(
        "ProximityService.stoppedBy == ProximityEvent.NO_SCREEN_LOCK -> SCREEN_LOCK_TEXT"
    ));
    assert!(
        quoted_after(&switch, "const val SCREEN_LOCK_TEXT = \"").contains("set a screen lock"),
        "{SWITCH_KT}: the message says what to do"
    );
    // (2) The signer and the prompt are prepared inside one `try`; the unexpected failure
    // clears the exchange and never reaches a signature.
    let activity = kotlin_main(TAP_ACTIVITY_KT);
    assert_eq!(activity.matches("TapKey.signer()").count(), 1);
    let prompt = &activity[activity.find("private fun prompt(").expect("prompt()")
        ..activity.find("private fun callback(").expect("callback()")];
    in_order(
        prompt,
        &[
            "try {",
            "val signer = TapKey.signer()",
            "BiometricPrompt.CryptoObject(signer)",
            "} catch (_: GeneralSecurityException) {",
            "done(KEY_TEXT)",
            "} catch (_: RuntimeException) {",
            "ProximityService.tap.reset()",
            "TapNotice.cancel(this)",
            "done(FAILED_TEXT)",
        ],
    );
    // The tap screen clears the exchange but not what the service knows of its links (the
    // MTUs); only the service's stop (`tap.clear()`, PTA7) forgets those too.
    assert!(!activity.contains("tap.clear()"));
    in_order(
        &tap,
        &[
            "fun reset() {",
            "prepared.clear()",
            "fun clear() {",
            "reset()",
            "mtus.clear()",
        ],
    );
    assert_eq!(tap.matches("mtus.clear()").count(), 1);
    assert_eq!(prompt.matches("try {").count(), 1);
    for forbidden in [".sign()", "tap.answer(", "signer.update("] {
        assert!(
            !prompt.contains(forbidden),
            "prompt() must not use {forbidden}"
        );
    }
}

/// PTA13: the follow-ups are documented: the app section, the pairing page, the ADR amendment,
/// the matrix rows and walkthrough 472.
#[test]
fn test_pta13_follow_up_docs_adr_matrix_walkthrough() {
    let doc = read(DOC);
    let app = &doc[doc.find("### The app").expect("the app section")
        ..doc.find("## 4. Relay residual").expect("section 4")];
    for needle in [
        "reads empty at every offset",
        "onMtuChanged",
        "at most four centrals",
        "set a screen lock",
        "Not unlocked: signing failed.",
        "PTA1–PTA13",
    ] {
        assert!(app.contains(needle), "{DOC} must cover `{needle}`");
    }
    let pairing = read(PAIRING_DOC);
    assert!(
        pairing.contains("set a screen lock"),
        "{PAIRING_DOC} names the message"
    );
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE))
        .expect("the tap unlock ADR");
    in_order(
        adr,
        &[
            "(13) **Amendment 2026-12-20",
            "(14) **Amendment 2026-12-22",
            "walkthrough 472",
        ],
    );
    let amendment = &adr[adr.find("(14) **Amendment 2026-12-22").unwrap()..];
    for needle in [
        "onMtuChanged",
        "NO_SCREEN_LOCK",
        "RuntimeException",
        "per central",
        "PTA11",
    ] {
        assert!(
            amendment.contains(needle),
            "ADR item (14) must cover `{needle}`"
        );
    }
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in 11..=13 {
        assert_eq!(
            matrix.matches(&format!("| PTA{row} |")).count(),
            1,
            "AI/VERIFICATION_MATRIX.md has row PTA{row} once"
        );
    }
    assert!(exists(FOLLOW_UP_WALKTHROUGH), "{FOLLOW_UP_WALKTHROUGH}");
}
