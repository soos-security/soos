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
/// over the live challenge of the same central.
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
        ".setTimeoutAfter(remainingMs)",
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
    // The notification exists only while a challenge is live.
    let service = kotlin_main(SERVICE_KT);
    assert!(service.contains(
        "if (live == null || machine.state == ProximityState.STOPPED) return TapNotice.cancel(this)"
    ));
    assert!(service.contains("main.postDelayed(tapExpiry, live.expiresAt - now)"));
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
