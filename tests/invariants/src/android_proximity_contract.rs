//! Static contract of the Android proximity token (GitHub #682, phone side; ADR "[2026-12-12]
//! Android Proximity Token Service"; spec `AI/architect_spec_android_proximity_service.md`;
//! matrix PXA1–PXA6).
//!
//! The Android tree is not built on the development host: these checks pin what can be verified
//! statically (the UUIDs against the Rust contract, the permission allowlist, the component and
//! code shape, no logging); `ProximityTest` (JVM) pins the key conversion, the UUIDs and the
//! start/stop machine, and the `Android` CI job builds the app and runs it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use std::collections::BTreeSet;

use crate::android_twa_contract::{
    attr, elements, kotlin_main, main_sources, manifest, BUILD_SCRIPT, JVM_TESTS, KOTLIN_MAIN,
    PERMISSIONS, PROXIMITY_KOTLIN_FILES,
};
use crate::remote_companion_contract::{exists, read};

const GATT_RS: &str = "crates/proximity/src/gatt.rs";
const CONTRACT_KT: &str = "Proximity.kt";
const SERVICE_KT: &str = "ProximityService.kt";
const ACTIVITY_KT: &str = "ProximityActivity.kt";
const JVM_TEST: &str = "ProximityTest.kt";
const SHORTCUTS: &str = "android/app/src/main/res/xml/shortcuts.xml";
const PAIRING_DOC: &str = "Docs/PROXIMITY_PAIRING.md";
const COMPANION_DOC: &str = "Docs/REMOTE_COMPANION.md";
const ADR_TITLE: &str = "Android Proximity Token Service";
const WALKTHROUGH: &str = "AI/walkthroughs/412_android_proximity_service.md";
const SPEC: &str = "AI/architect_spec_android_proximity_service.md";

/// The four permissions the owner approved on GitHub #682 (2026-12-12).
const APPROVED: [&str; 4] = [
    "android.permission.BLUETOOTH_ADVERTISE",
    "android.permission.BLUETOOTH_CONNECT",
    "android.permission.FOREGROUND_SERVICE",
    "android.permission.FOREGROUND_SERVICE_CONNECTED_DEVICE",
];

/// The signature-level receiver permission androidx.core declares for the app itself (in the
/// APK allowlist, never in the source manifest).
const LIBRARY_PERMISSION: &str = "org.soos.remote.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION";

/// The value of `<prefix>"<value>"` in `text` (the first occurrence).
fn quoted_after(text: &str, prefix: &str) -> String {
    let start = text
        .find(prefix)
        .unwrap_or_else(|| panic!("`{prefix}` not found"))
        + prefix.len();
    let end = text[start..].find('"').expect("closing quote") + start;
    text[start..end].to_string()
}

/// The quoted entries of `readonly ALLOWED_PERMISSIONS=( ... )` in the build script.
fn script_allowlist() -> BTreeSet<String> {
    let script = read(BUILD_SCRIPT);
    let start = script
        .find("readonly ALLOWED_PERMISSIONS=(")
        .expect("ALLOWED_PERMISSIONS");
    let end = start + script[start..].find("\n)").expect("end of list");
    script[start..end]
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.trim_matches('"').to_string())
        .collect()
}

/// The proximity sources (the three of #682 and the two of the tap unlock of #684), concatenated.
fn proximity_sources() -> String {
    PROXIMITY_KOTLIN_FILES
        .iter()
        .map(|f| kotlin_main(f))
        .collect::<Vec<_>>()
        .join("\n")
}

/// PXA1: the Kotlin UUID constants are byte-equal to the Rust contract of `gatt.rs`, and the JVM
/// test pins the same literals.
#[test]
fn test_pxa1_kotlin_uuids_equal_the_rust_contract() {
    let gatt = read(GATT_RS);
    let rust_service = quoted_after(&gatt, "pub const PROXIMITY_SERVICE_UUID: &str = \"");
    let rust_key = quoted_after(
        &gatt,
        "pub const PROXIMITY_KEY_CHARACTERISTIC_UUID: &str = \"",
    );
    let kotlin = kotlin_main(CONTRACT_KT);
    assert_eq!(
        quoted_after(&kotlin, "const val SERVICE_UUID = \""),
        rust_service,
        "{CONTRACT_KT} SERVICE_UUID equals {GATT_RS}"
    );
    assert_eq!(
        quoted_after(&kotlin, "const val KEY_CHARACTERISTIC_UUID = \""),
        rust_key,
        "{CONTRACT_KT} KEY_CHARACTERISTIC_UUID equals {GATT_RS}"
    );
    assert_eq!(
        quoted_after(&kotlin, "const val KEY_ALIAS = \""),
        "soos-proximity-v1"
    );
    // The two UUIDs appear once each in the app sources: every use goes through the constants.
    let sources: String = main_sources()
        .into_iter()
        .map(|(_, text)| text)
        .collect::<Vec<_>>()
        .join("\n");
    for uuid in [&rust_service, &rust_key] {
        assert_eq!(sources.matches(uuid.as_str()).count(), 1, "{uuid} literal");
    }
    let test = read(&format!("{JVM_TESTS}/{JVM_TEST}"));
    for needle in [
        rust_service.as_str(),
        rust_key.as_str(),
        "fun uuidsMatchTheRustContract",
        "fun knownX509KeyGivesItsUncompressedPoint",
        "fun generatedKeyRoundTrips",
        "fun anythingButAnUncompressedP256KeyIsRefused",
        "fun nothingButTheUserStartsIt",
        "fun everyStopEventStopsFromStartingOrRunning",
    ] {
        assert!(test.contains(needle), "{JVM_TEST} needs {needle}");
    }
}

/// PXA2: the manifest permissions are exactly the allowlist of the APK check (minus the androidx
/// signature permission, which only the merged manifest holds), and that allowlist is the four
/// permissions of #735 plus the four the owner approved on #682 plus `USE_BIOMETRIC` the owner
/// approved on #684 (PTA6); no scan, location or legacy Bluetooth permission anywhere.
#[test]
fn test_pxa2_manifest_permissions_are_exactly_the_allowlist() {
    let xml = manifest();
    let declared: BTreeSet<String> = elements(&xml, "uses-permission")
        .iter()
        .map(|(head, _)| attr(head, "android:name").expect("permission name"))
        .collect();
    let mut allowlist = script_allowlist();
    assert!(
        allowlist.remove(LIBRARY_PERMISSION),
        "{BUILD_SCRIPT} allows the androidx receiver permission"
    );
    assert_eq!(declared, allowlist, "manifest permissions == APK allowlist");
    let expected: BTreeSet<String> = PERMISSIONS.iter().map(|p| (*p).to_string()).collect();
    assert_eq!(declared, expected, "the nine permissions");
    for approved in APPROVED {
        assert!(declared.contains(approved), "{approved} is declared");
    }
    let script = read(BUILD_SCRIPT);
    for forbidden in [
        "BLUETOOTH_SCAN",
        "ACCESS_FINE_LOCATION",
        "ACCESS_COARSE_LOCATION",
        "ACCESS_BACKGROUND_LOCATION",
        "android.permission.BLUETOOTH\"",
        "BLUETOOTH_ADMIN",
        "BLUETOOTH_PRIVILEGED",
        "neverForLocation",
    ] {
        assert!(!xml.contains(forbidden), "manifest contains {forbidden}");
        assert!(
            !script.contains(forbidden),
            "{BUILD_SCRIPT} contains {forbidden}"
        );
    }
    // Run-time requests name only declared permissions.
    let contract = kotlin_main(CONTRACT_KT);
    for permission in [
        "android.permission.BLUETOOTH_ADVERTISE",
        "android.permission.BLUETOOTH_CONNECT",
        "android.permission.POST_NOTIFICATIONS",
    ] {
        assert!(contract.contains(permission), "{CONTRACT_KT}: {permission}");
        assert!(declared.contains(permission));
    }
    assert!(contract.contains("const val MIN_SDK = 31"), "Android 12+");
}

/// PXA3: the service is a non-exported `connectedDevice` foreground service that only the app's
/// own switch starts; it is never restarted by the system or at boot; its notification is
/// "soos active", ongoing, with a Stop action; the switch is reached by a static shortcut, not
/// by a second launcher entry or an exported component.
#[test]
fn test_pxa3_service_is_started_only_by_the_owner() {
    let service = kotlin_main(SERVICE_KT);
    for needle in [
        "class ProximityService : Service()",
        "START_NOT_STICKY",
        "startForeground(",
        "FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE",
        "const val NOTIFICATION_TITLE = \"soos active\"",
        "setOngoing(true)",
        "setAction(ACTION_STOP)",
        "PendingIntent.FLAG_IMMUTABLE",
        "intent?.action == ACTION_START",
        "ProximityEvent.BLUETOOTH_OFF",
        "RECEIVER_NOT_EXPORTED",
    ] {
        assert!(service.contains(needle), "{SERVICE_KT} needs {needle}");
    }
    for forbidden in [
        "START_STICKY",
        "START_REDELIVER_INTENT",
        "BOOT_COMPLETED",
        "JobScheduler",
        "AlarmManager",
        "RECEIVER_EXPORTED",
    ] {
        assert!(
            !service.contains(forbidden),
            "{SERVICE_KT} must not use {forbidden}"
        );
    }
    // Only the switch starts the service; the shell files never name it.
    let activity = kotlin_main(ACTIVITY_KT);
    assert!(activity.contains("startForegroundService("));
    assert!(activity.contains("ProximityService.ACTION_START"));
    assert!(activity.contains("ProximityService.ACTION_STOP"));
    assert!(activity.contains("filterTouchesWhenObscured = true"));
    for (path, text) in main_sources() {
        let file = path.rsplit('/').next().unwrap();
        if PROXIMITY_KOTLIN_FILES.contains(&file) {
            continue;
        }
        assert!(
            !text.contains("Proximity"),
            "{path} never names the proximity token"
        );
    }
    assert_eq!(
        proximity_sources()
            .matches("setAction(ProximityService.ACTION_START)")
            .count(),
        1,
        "one start call site (the switch)"
    );

    // The shortcut opens the unexported switch; the launcher carries it as meta-data.
    let xml = manifest();
    let launcher = elements(&xml, "activity")
        .into_iter()
        .find(|(head, _)| attr(head, "android:name").is_some_and(|n| n.ends_with(".Launcher")))
        .expect("Launcher");
    assert!(launcher
        .1
        .contains("android:name=\"android.app.shortcuts\""));
    assert!(launcher.1.contains("android:resource=\"@xml/shortcuts\""));
    let shortcuts = read(SHORTCUTS);
    assert_eq!(
        shortcuts.matches("android:shortcutId=").count(),
        1,
        "one shortcut"
    );
    assert!(shortcuts.contains("android:targetClass=\"org.soos.remote.ProximityActivity\""));
    assert!(shortcuts.contains("android:targetPackage=\"org.soos.remote\""));
    assert!(
        !shortcuts.contains("android:data"),
        "the shortcut carries no data"
    );
}

/// PXA4: the GATT and advertising contract of `Docs/PROXIMITY_PAIRING.md` and the key rules:
/// one primary service, one read-only key characteristic behind an encrypted, authenticated link;
/// connectable advertising of the service UUID only, without a name; no bond API (the owner
/// compares the code in Android's own dialog); a P-256 signing key in StrongBox when present.
/// Since the tap unlock (GitHub #684, `Docs/PROXIMITY_TAP_UNLOCK.md` section 3; PTA7, PTA8) the
/// service holds exactly two more characteristics on the same link, the write-with-response
/// challenge and the read-only response, both MITM; the private half is used only by
/// `ProximityTapActivity.kt` (one `getKey(`, handed to `Signature.initSign`), and the only
/// deletion is the retired v1 key.
#[test]
fn test_pxa4_gatt_advertising_and_key_contract() {
    let service = kotlin_main(SERVICE_KT);
    for needle in [
        "SERVICE_TYPE_PRIMARY",
        "BluetoothGattCharacteristic.PROPERTY_READ,",
        "BluetoothGattCharacteristic.PERMISSION_READ_ENCRYPTED_MITM,",
        "GATT_READ_NOT_PERMITTED",
        "GATT_REQUEST_NOT_SUPPORTED",
        "GATT_INVALID_OFFSET",
        "ProximityContract.readSlice(",
        "setConnectable(true)",
        "setIncludeDeviceName(false)",
        "setIncludeTxPowerLevel(false)",
        "ADVERTISE_MODE_BALANCED",
        "ADVERTISE_TX_POWER_MEDIUM",
        "addServiceUuid(ParcelUuid(ProximityContract.SERVICE))",
        "TapContract.CHALLENGE,\n                    BluetoothGattCharacteristic.PROPERTY_WRITE,\n                    BluetoothGattCharacteristic.PERMISSION_WRITE_ENCRYPTED_MITM,",
        "TapContract.RESPONSE,\n                    BluetoothGattCharacteristic.PROPERTY_READ,\n                    BluetoothGattCharacteristic.PERMISSION_READ_ENCRYPTED_MITM,",
        "\"AndroidKeyStore\"",
        "KeyProperties.PURPOSE_SIGN)",
        "KeyProperties.DIGEST_SHA256",
        "ECGenParameterSpec(\"secp256r1\")",
        "generate(strongBox = true)",
        "StrongBoxUnavailableException",
        "setIsStrongBoxBacked(strongBox)",
        "Sec1.uncompressedPoint(certificate.publicKey.encoded)",
    ] {
        assert!(service.contains(needle), "{SERVICE_KT} needs {needle}");
    }
    let sources = proximity_sources();
    for forbidden in [
        "PROPERTY_WRITE_NO_RESPONSE",
        "PROPERTY_SIGNED_WRITE",
        "PROPERTY_NOTIFY",
        "PROPERTY_INDICATE",
        "PROPERTY_BROADCAST",
        "PERMISSION_WRITE,",
        "PERMISSION_WRITE_ENCRYPTED,",
        "PERMISSION_WRITE_SIGNED",
        "PERMISSION_READ,",
        "PERMISSION_READ_ENCRYPTED,",
        "addManufacturerData",
        "addServiceData",
        "setIncludeDeviceName(true)",
        "setName(",
        "createBond",
        "setPairingConfirmation",
        "setPin(",
        "BluetoothLeScanner",
        "startDiscovery",
        ".privateKey",
        ".private",
        "getEntry(",
        "PURPOSE_ENCRYPT",
        "PURPOSE_DECRYPT",
        "PURPOSE_AGREE_KEY",
        "PURPOSE_WRAP_KEY",
    ] {
        assert!(
            !sources.contains(forbidden),
            "the proximity sources must not use {forbidden}"
        );
    }
    // One writable characteristic (the challenge), MITM only.
    assert_eq!(sources.matches("PROPERTY_WRITE").count(), 1);
    assert_eq!(sources.matches("PERMISSION_WRITE").count(), 1);
    assert_eq!(
        sources
            .matches("BluetoothGattCharacteristic.PERMISSION_WRITE_ENCRYPTED_MITM,")
            .count(),
        1
    );
    // The private key: only the tap activity's signer touches it, once; the only deletion is
    // the retired v1 key without per-use authentication.
    let tap_activity = kotlin_main("ProximityTapActivity.kt");
    for (needle, count) in [("getKey(", 1), ("PrivateKey", 2)] {
        assert_eq!(sources.matches(needle).count(), count, "{needle}");
        assert_eq!(tap_activity.matches(needle).count(), count, "{needle}");
    }
    assert_eq!(sources.matches("deleteEntry").count(), 1);
    assert!(service.contains("store.deleteEntry(ProximityContract.KEY_ALIAS)"));
    assert_eq!(
        service.matches("addCharacteristic(").count(),
        3,
        "exactly three characteristics: the key, the tap challenge and the tap response"
    );
    assert_eq!(service.matches("PROPERTY_READ,").count(), 2);
    assert_eq!(
        service.matches("PERMISSION_READ_ENCRYPTED_MITM,").count(),
        2
    );
    assert_eq!(
        service.matches("addService(").count(),
        1,
        "exactly one service"
    );
    // The SEC1 conversion is the strict fixed-prefix form, never a lenient parser.
    let contract = kotlin_main(CONTRACT_KT);
    assert!(contract.contains("\"3059301306072a8648ce3d020106082a8648ce3d030107034200\""));
    assert!(contract.contains("const val POINT_LENGTH = 65"));
}

/// PXA5: nothing is logged, printed or shown: no logging API, no Bluetooth address, and the
/// switch never reads the key.
#[test]
fn test_pxa5_no_address_or_key_is_logged_or_shown() {
    let sources = proximity_sources();
    for forbidden in [
        "android.util.Log",
        "Log.",
        "println(",
        "printStackTrace",
        "Toast",
        ".address",
        "getAddress",
        "device.name",
        "contentToString",
        "joinToString",
        "Base64",
        "SharedPreferences",
        "getSharedPreferences",
        "openFileOutput",
    ] {
        assert!(
            !sources.contains(forbidden),
            "the proximity sources must not use {forbidden}"
        );
    }
    let activity = kotlin_main(ACTIVITY_KT);
    for forbidden in ["Sec1", "ProximityKey", "publicPoint", "KeyStore"] {
        assert!(
            !activity.contains(forbidden),
            "{ACTIVITY_KT} must not use {forbidden}"
        );
    }
    let service = kotlin_main(SERVICE_KT);
    assert!(
        service.contains("private object ProximityKey"),
        "the key helper is private to the service file"
    );
    for file in PROXIMITY_KOTLIN_FILES {
        assert!(exists(&format!("{KOTLIN_MAIN}/{file}")), "{file} exists");
    }
}

/// PXA6: the ADR records the owner decision and the four permissions; the pairing page no
/// longer says the phone side is missing and documents the app side; the companion guide, the
/// matrix rows, the spec and walkthrough 412 exist.
#[test]
fn test_pxa6_docs_adr_matrix_and_walkthrough() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE))
        .expect("AI/DECISIONS.md records the Android proximity ADR");
    for needle in APPROVED
        .iter()
        .map(|p| p.trim_start_matches("android.permission."))
        .chain([
            "#682",
            "owner",
            "POST_NOTIFICATIONS",
            "connectedDevice",
            "Android 12",
            "StrongBox",
            "soos active",
        ])
    {
        assert!(
            adr.contains(needle),
            "the Android proximity ADR must cover `{needle}`"
        );
    }
    let pairing = read(PAIRING_DOC);
    for needle in [
        "ProximityService",
        "Proximity token",
        "Android 12",
        "POST_NOTIFICATIONS",
        "soos active",
    ] {
        assert!(pairing.contains(needle), "{PAIRING_DOC}: `{needle}`");
    }
    for stale in ["**not built yet**", "Until that ships"] {
        assert!(!pairing.contains(stale), "{PAIRING_DOC} still says {stale}");
    }
    let companion = read(COMPANION_DOC);
    assert!(
        companion.contains("Proximity token") && companion.contains("BLUETOOTH_ADVERTISE"),
        "{COMPANION_DOC} describes the proximity token and its permissions"
    );
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in ["PXA1", "PXA2", "PXA3", "PXA4", "PXA5", "PXA6"] {
        assert_eq!(
            matrix.matches(&format!("| {row} |")).count(),
            1,
            "AI/VERIFICATION_MATRIX.md has row {row} once"
        );
    }
    assert!(exists(WALKTHROUGH), "{WALKTHROUGH}");
    assert!(exists(SPEC), "{SPEC}");
}

/// PXA7 (review of #824, GitHub #682 last code slice): a failed typed `startForeground` falls back
/// to the plain call below Android 14 and otherwise stops cleanly (never a "did not call
/// startForeground" crash path without an answer); the first Keystore key generation runs on a
/// background executor, and the GATT server opens on the main thread once it is done.
#[test]
fn test_pxa7_foreground_fallback_and_key_off_the_main_thread() {
    let service = kotlin_main(SERVICE_KT);
    for needle in [
        "private fun enterForeground(): Boolean",
        "startForeground(NOTIFICATION_ID, note, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)",
        "Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE",
        "startForeground(NOTIFICATION_ID, note)",
        "if (!enterForeground())",
        "Executors.newSingleThreadExecutor()",
        "keys.shutdownNow()",
        "main.post { serve(key) }",
        "private fun serve(key: ByteArray?)",
    ] {
        assert!(service.contains(needle), "{SERVICE_KT} needs {needle}");
    }
    // The key is read once, inside the executor block; the GATT server opens only in `serve`.
    assert_eq!(service.matches("ProximityKey.publicPoint()").count(), 1);
    let block = service.find("keys.execute {").expect("executor block");
    let read = service.find("ProximityKey.publicPoint()").unwrap();
    let posted = service.find("main.post { serve(key) }").unwrap();
    assert!(
        block < read && read < posted,
        "the key is read on the executor"
    );
    assert_eq!(service.matches("openGattServer(").count(), 1);
    let serve = service.find("private fun serve(").unwrap();
    let open = service.find("openGattServer(").unwrap();
    assert!(open > serve, "the GATT server opens in serve()");
    // A result after a stop or after onDestroy is dropped.
    assert!(service.contains("if (destroyed || machine.state != ProximityState.STARTING) return"));
}

/// PXA8 (candid review of the last code slice of #682): a result of an earlier start that is
/// still queued after a stop and a new start never opens a second GATT server, and any
/// `Throwable` of the key task (an `Error` included) posts a clean stop.
#[test]
fn test_pxa8_stale_key_result_and_throwable() {
    let service = kotlin_main(SERVICE_KT);
    assert!(service.contains("catch (_: Throwable) { null }"));
    assert!(!service.contains("catch (_: Exception) { null }"));
    let serve = service.find("private fun serve(").unwrap();
    let guard = service[serve..]
        .find("if (server != null) return")
        .expect("serve() returns when a server is already open")
        + serve;
    let open = service.find("openGattServer(").unwrap();
    assert!(guard < open, "the guard precedes openGattServer");
}
