//! Static contract of the Android app as a Trusted Web Activity shell plus one native module,
//! the heartbeat (GitHub #735, PR 2; ADR "[2026-12-11] Android App as a Trusted Web Activity
//! Shell With a One-QR Install"; architect spec `AI/architect_spec_android_twa.md` §3.2–§3.4
//! and §4; matrix ATW2–ATW5).
//!
//! Replaces the retired native-app contracts `android_native_contract` (ANA*),
//! `android_tour_contract` (ATR*), `android_heartbeat_contract` (AHB*) and
//! `android_alerts_feedback_contract` (AAF*), owner-approved by item (6) of the ADR. The Android
//! tree cannot be built on the development host: these checks pin what can be verified
//! statically; the JVM unit tests (`android/app/src/test`) pin the origin and heartbeat rules and
//! the `Android` CI job builds the app.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::remote_companion_contract::{
    exists, read, remote_family_rust_files, rust_files, workspace_root,
};

const ANDROID: &str = "android";
pub(crate) const MANIFEST: &str = "android/app/src/main/AndroidManifest.xml";
const APP_GRADLE: &str = "android/app/build.gradle.kts";
const ROOT_GRADLE: &str = "android/build.gradle.kts";
const SETTINGS_GRADLE: &str = "android/settings.gradle.kts";
const CATALOG: &str = "android/gradle/libs.versions.toml";
const METADATA: &str = "android/gradle/verification-metadata.xml";
const GRADLE_PROPERTIES: &str = "android/gradle.properties";
const NETWORK_CONFIG: &str = "android/app/src/main/res/xml/network_security_config.xml";
const MAIN_SOURCES: &str = "android/app/src/main";
pub(crate) const KOTLIN_MAIN: &str = "android/app/src/main/java/org/soos/remote";
pub(crate) const JVM_TESTS: &str = "android/app/src/test/java/org/soos/remote";
pub(crate) const BUILD_SCRIPT: &str = "scripts/android_build.sh";
const SECRET_SCAN: &str = "scripts/secret_scan.sh";
const REMOTE_LIB: &str = "crates/remote/src/lib.rs";
const GUI_SRC: &str = "crates/gui/src";
const APP_JS: &str = "crates/remote/assets/app.js";

/// The application id (also `ANDROID_PACKAGE` of `setup.sh` and the built-in package of
/// `soos-remote`).
const PACKAGE: &str = "org.soos.remote";

/// The only permissions of the manifest: the four of the shell and its heartbeat (spec §3.2)
/// and the four of the proximity token approved by the owner on GitHub #682 (2026-12-12;
/// `BLUETOOTH_ADVERTISE`, `BLUETOOTH_CONNECT`, `FOREGROUND_SERVICE`,
/// `FOREGROUND_SERVICE_CONNECTED_DEVICE`; spec `AI/architect_spec_android_proximity_service.md`),
/// and `USE_BIOMETRIC` of the tap unlock approved by the owner on GitHub #684 (2026-12-20),
/// and `CAMERA` of the pairing scan approved by the owner on GitHub #899 (2026-12-22).
pub(crate) const PERMISSIONS: [&str; 10] = [
    "android.permission.ACCESS_NETWORK_STATE",
    "android.permission.INTERNET",
    "android.permission.POST_NOTIFICATIONS",
    "android.permission.RECEIVE_BOOT_COMPLETED",
    "android.permission.BLUETOOTH_ADVERTISE",
    "android.permission.BLUETOOTH_CONNECT",
    "android.permission.FOREGROUND_SERVICE",
    "android.permission.FOREGROUND_SERVICE_CONNECTED_DEVICE",
    "android.permission.USE_BIOMETRIC",
    "android.permission.CAMERA",
];

/// The four Kotlin sources of the shell (spec §3.2), at most.
const KOTLIN_FILES: [&str; 4] = ["Launcher.kt", "LinkActivity.kt", "Heartbeat.kt", "Store.kt"];

/// Upper bound (exclusive) of the shell's Kotlin main lines (spec §3.2 "under 400 Kotlin lines").
const MAX_KOTLIN_LINES: usize = 400;

/// The Kotlin sources of the proximity token, exactly: the three of GitHub #682 and the two of
/// its tap unlock (GitHub #684, owner decision of 2026-12-21); pinned by
/// `android_proximity_contract` and `android_tap_unlock_contract`.
pub(crate) const PROXIMITY_KOTLIN_FILES: [&str; 5] = [
    "Proximity.kt",
    "ProximityService.kt",
    "ProximityActivity.kt",
    "ProximityTap.kt",
    "ProximityTapActivity.kt",
];

/// Upper bound (exclusive) of the proximity token's Kotlin main lines (600 for the three files
/// of #682; the tap unlock of #684 adds its two files and two characteristics; 1,300 since the
/// findings of the first real-hardware run, GitHub #913, owner decision of 2026-12-23).
const MAX_PROXIMITY_KOTLIN_LINES: usize = 1_300;

/// The Kotlin sources of the pairing scan, exactly (GitHub #899, owner decision of 2026-12-22):
/// the pure rules, the unpaired screen and the scan screen; pinned by
/// `android_pairing_scan_contract`.
pub(crate) const PAIRING_KOTLIN_FILES: [&str; 3] =
    ["Pairing.kt", "PairingScreen.kt", "ScanActivity.kt"];

/// Upper bound (exclusive) of the pairing scan's Kotlin main lines (600 for the scan of #899;
/// 800 since the viewfinder of the scan screen, owner decision of 2026-12-23).
const MAX_PAIRING_KOTLIN_LINES: usize = 800;

/// The optional notification delegation service of android-browser-helper (spec §3.2, R3).
const DELEGATION_SERVICE: &str = "com.google.androidbrowserhelper.trusted.DelegationService";

/// The `<queries>` intent Chrome's Custom Tabs service answers (spec §3.2).
const CUSTOM_TABS_ACTION: &str = "android.support.customtabs.action.CustomTabsService";

/// The `group:name` of every catalog library (spec §3.2: android-browser-helper, `core-ktx`,
/// and JUnit for the JVM tests; since GitHub #899 the pure-Java ZXing core, the QR decoder of
/// the pairing scan the owner approved on 2026-12-22).
const LIBRARIES: [&str; 4] = [
    "androidx.core:core-ktx",
    "com.google.androidbrowserhelper:androidbrowserhelper",
    "com.google.zxing:core",
    "junit:junit",
];

// ---------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------

/// Every file under `android/` that git tracks or would add (ignored files excluded).
fn android_files() -> Vec<String> {
    let output = Command::new("git")
        .args([
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            ANDROID,
        ])
        .current_dir(workspace_root())
        .output()
        .expect("git ls-files");
    assert!(output.status.success(), "git ls-files failed");
    let text = String::from_utf8(output.stdout).expect("UTF-8 paths");
    let files: Vec<String> = text
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .filter(|path| exists(path))
        .collect();
    assert!(
        files.len() >= 8,
        "the android/ tree is present ({} files)",
        files.len()
    );
    files
}

/// Every regular file under `rel` (recursive), repo-relative.
fn files_under(rel: &str) -> Vec<String> {
    let root = workspace_root();
    let mut out = Vec::new();
    let mut stack = vec![root.join(rel)];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push(
                    path.strip_prefix(&root)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    out.sort();
    out
}

/// `xml` without its `<!-- ... -->` comments.
pub(crate) fn strip_xml_comments(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let end = rest[start..].find("-->").expect("unterminated XML comment") + start + 3;
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// The manifest, comments removed.
pub(crate) fn manifest() -> String {
    strip_xml_comments(&read(MANIFEST))
}

/// Every `<tag ...>` element of `xml`: the opening tag, and the whole element up to
/// `</tag>` when it is not self-closing.
pub(crate) fn elements(xml: &str, tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut from = 0;
    while let Some(found) = xml[from..].find(&open) {
        let at = from + found;
        let after = xml[at + open.len()..].chars().next().unwrap_or('>');
        if !(after.is_whitespace() || after == '>' || after == '/') {
            from = at + open.len();
            continue;
        }
        let head_end = at + xml[at..].find('>').expect("an opening tag ends") + 1;
        let head = xml[at..head_end].to_string();
        let whole = if head.ends_with("/>") {
            head.clone()
        } else {
            let end = head_end
                + xml[head_end..]
                    .find(&close)
                    .unwrap_or_else(|| panic!("<{tag}> is closed"))
                + close.len();
            xml[at..end].to_string()
        };
        from = at + whole.len().max(open.len());
        out.push((head, whole));
    }
    out
}

/// The value of `name="..."` in an opening tag.
pub(crate) fn attr(head: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let start = head.find(&needle)? + needle.len();
    let end = head[start..].find('"')? + start;
    Some(head[start..end].to_string())
}

/// A component name relative to the application package (`.Launcher` for both
/// `.Launcher` and `org.soos.remote.Launcher`).
pub(crate) fn relative_name(name: &str) -> String {
    name.strip_prefix(PACKAGE)
        .map_or_else(|| name.to_string(), str::to_string)
}

/// `[section]` of a TOML-like file: `key = value` lines (comments dropped).
fn toml_section(text: &str, section: &str) -> BTreeMap<String, String> {
    let header = format!("[{section}]");
    let mut out = BTreeMap::new();
    let mut inside = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            inside = trimmed == header;
            continue;
        }
        if !inside || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let (key, value) = trimmed.split_once('=').expect("key = value");
        out.insert(key.trim().to_string(), value.trim().to_string());
    }
    out
}

/// `name = "value"` inside an inline table.
fn inline_field(table: &str, name: &str) -> Option<String> {
    let needle = format!("{name} = \"");
    let start = table.find(&needle)? + needle.len();
    let end = table[start..].find('"')? + start;
    Some(table[start..end].to_string())
}

/// The brace-balanced body following the first `signature` in `code`.
fn block_of(code: &str, signature: &str) -> String {
    let at = code
        .find(signature)
        .unwrap_or_else(|| panic!("{signature} not found"));
    let open = at + code[at..].find('{').expect("a body");
    let mut depth = 0usize;
    for (i, c) in code[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return code[open + 1..open + i].to_string();
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced body of {signature}");
}

/// The Kotlin and Java main sources, as `(file name, text)`.
pub(crate) fn main_sources() -> Vec<(String, String)> {
    files_under(MAIN_SOURCES)
        .into_iter()
        .filter(|p| p.ends_with(".kt") || p.ends_with(".java"))
        .map(|p| {
            let text = read(&p);
            (p, text)
        })
        .collect()
}

/// The Kotlin main source named `file` (one of [`KOTLIN_FILES`]).
pub(crate) fn kotlin_main(file: &str) -> String {
    read(&format!("{KOTLIN_MAIN}/{file}"))
}

// ---------------------------------------------------------------------------------------
// ATW2: manifest
// ---------------------------------------------------------------------------------------

/// ATW2 (spec §3.2): exactly `ACCESS_NETWORK_STATE` (the heartbeat's validated-network check),
/// `INTERNET`, `POST_NOTIFICATIONS` and `RECEIVE_BOOT_COMPLETED`, plus the four permissions of
/// the proximity token the owner approved on GitHub #682 (PXA2), plus `USE_BIOMETRIC` of the tap
/// unlock the owner approved on GitHub #684, plus `CAMERA` of the pairing scan the owner approved
/// on GitHub #899 (ten in all; the test keeps its name); no other permission form, no declared
/// permission and no other credential permission.
#[test]
fn test_atw2_manifest_permissions_are_exactly_eight() {
    let xml = manifest();
    let declared: BTreeSet<String> = elements(&xml, "uses-permission")
        .iter()
        .map(|(head, _)| attr(head, "android:name").expect("permission name"))
        .collect();
    let expected: BTreeSet<String> = PERMISSIONS.iter().map(|p| (*p).to_string()).collect();
    assert_eq!(declared, expected, "{MANIFEST} permissions");
    assert_eq!(
        elements(&xml, "uses-permission").len(),
        PERMISSIONS.len(),
        "each permission once"
    );
    for forbidden in [
        "<uses-permission-sdk-23",
        "<permission ",
        "<permission-group",
        "USE_FINGERPRINT",
        "USE_CREDENTIALS",
    ] {
        assert!(!xml.contains(forbidden), "{MANIFEST} contains {forbidden}");
    }
    // The APK check of the build script allows no credential permission any more.
    let script = read(BUILD_SCRIPT);
    let start = script
        .find("readonly ALLOWED_PERMISSIONS=(")
        .expect("ALLOWED_PERMISSIONS");
    let block = &script[start..start + script[start..].find("\n)").expect("end of list")];
    for permission in PERMISSIONS {
        assert!(
            block.contains(permission),
            "{BUILD_SCRIPT} allows {permission}"
        );
    }
    for removed in ["USE_FINGERPRINT", "USE_CREDENTIALS"] {
        assert!(
            !block.contains(removed),
            "{BUILD_SCRIPT} no longer allows {removed} (Credential Manager is gone)"
        );
    }
    // USE_BIOMETRIC is back for the tap unlock's BiometricPrompt only (owner decision on #684):
    // exactly once in the manifest and once in the allowlist.
    assert_eq!(xml.matches("android.permission.USE_BIOMETRIC").count(), 1);
    assert_eq!(
        block
            .matches("\"android.permission.USE_BIOMETRIC\"")
            .count(),
        1
    );
    // CAMERA is the pairing scan's only permission (owner decision on #899): exactly once in
    // the manifest and once in the allowlist.
    assert_eq!(xml.matches("android.permission.CAMERA").count(), 1);
    assert_eq!(block.matches("\"android.permission.CAMERA\"").count(), 1);
}

/// ATW2 (spec §3.2): the components are exactly `Launcher` (the launcher activity extending
/// android-browser-helper's `LauncherActivity`), `LinkActivity` (`soos://pair`, `BROWSABLE`),
/// one guarded `JobService`, and optionally the library's notification `DelegationService`;
/// since GitHub #682 also the proximity token's non-exported `ProximityActivity` and
/// non-exported `connectedDevice` foreground `ProximityService` (PXA3), and since GitHub #684 the
/// non-exported, filterless `ProximityTapActivity` of the tap unlock (PTA7), and since GitHub
/// #899 the non-exported, filterless `ScanActivity` of the pairing scan (PPF9), which add no
/// exported component and no launcher entry; since GitHub #913 exactly one non-exported receiver,
/// `ProximityResume`, for `BOOT_COMPLETED` and `MY_PACKAGE_REPLACED` (THF7).
#[test]
fn test_atw2_manifest_components_are_the_shell_and_the_heartbeat() {
    let xml = manifest();
    let activities = elements(&xml, "activity");
    let names: BTreeSet<String> = activities
        .iter()
        .map(|(head, _)| relative_name(&attr(head, "android:name").expect("activity name")))
        .collect();
    assert_eq!(
        names,
        BTreeSet::from([
            ".Launcher".to_string(),
            ".LinkActivity".to_string(),
            ".ProximityActivity".to_string(),
            ".ProximityTapActivity".to_string(),
            ".ScanActivity".to_string()
        ]),
        "{MANIFEST} activities"
    );
    for unexported in [
        ".ProximityActivity",
        ".ProximityTapActivity",
        ".ScanActivity",
    ] {
        let proximity = activities
            .iter()
            .find(|(head, _)| attr(head, "android:name").is_some_and(|n| n.ends_with(unexported)))
            .unwrap();
        assert_eq!(
            attr(&proximity.0, "android:exported").as_deref(),
            Some("false"),
            "{unexported} is not exported"
        );
        assert!(
            !proximity.1.contains("<intent-filter"),
            "{unexported} has no filter"
        );
    }
    // Exactly one receiver since GitHub #913 (owner authorization of 2026-12-23): the
    // unexported `ProximityResume` for the two system broadcasts that resume the token.
    let receivers = elements(&xml, "receiver");
    assert_eq!(
        receivers.len(),
        1,
        "{MANIFEST} declares exactly one <receiver>"
    );
    let (receiver_head, receiver) = &receivers[0];
    assert_eq!(
        attr(receiver_head, "android:name").as_deref(),
        Some(".ProximityResume")
    );
    assert_eq!(
        attr(receiver_head, "android:exported").as_deref(),
        Some("false")
    );
    assert_eq!(receiver.matches("<action ").count(), 2);
    assert!(receiver.contains("android.intent.action.BOOT_COMPLETED"));
    assert!(receiver.contains("android.intent.action.MY_PACKAGE_REPLACED"));
    for tag in ["provider", "activity-alias", "uses-library", "property"] {
        assert!(
            elements(&xml, tag).is_empty(),
            "{MANIFEST} declares no <{tag}>"
        );
    }

    // Launcher: the only MAIN/LAUNCHER entry.
    let launcher = activities
        .iter()
        .find(|(head, _)| attr(head, "android:name").is_some_and(|n| n.ends_with(".Launcher")))
        .unwrap();
    assert_eq!(
        attr(&launcher.0, "android:exported").as_deref(),
        Some("true")
    );
    assert!(launcher.1.contains("android.intent.action.MAIN"));
    assert!(launcher.1.contains("android.intent.category.LAUNCHER"));
    assert_eq!(xml.matches("android.intent.category.LAUNCHER").count(), 1);
    assert!(
        !launcher.1.contains("android:scheme"),
        "the launcher claims no link"
    );
    let launcher_kt = kotlin_main("Launcher.kt");
    assert!(
        launcher_kt.contains(": LauncherActivity()"),
        "Launcher extends android-browser-helper's LauncherActivity"
    );
    assert!(
        launcher_kt.contains("getLaunchingUrl"),
        "Launcher overrides getLaunchingUrl with the stored origin"
    );

    // Services: one guarded job service, plus the optional delegation service.
    let services = elements(&xml, "service");
    let mut jobs = 0;
    for (head, whole) in &services {
        let name = attr(head, "android:name").expect("service name");
        if name == DELEGATION_SERVICE {
            assert!(
                whole.contains("android.support.customtabs.trusted.TRUSTED_WEB_ACTIVITY_SERVICE"),
                "the delegation service answers only the TWA service action"
            );
            continue;
        }
        if relative_name(&name) == ".ProximityService" {
            assert_eq!(attr(head, "android:exported").as_deref(), Some("false"));
            assert_eq!(
                attr(head, "android:foregroundServiceType").as_deref(),
                Some("connectedDevice")
            );
            assert!(!whole.contains("<intent-filter"), "{name} has no filter");
            continue;
        }
        jobs += 1;
        assert!(
            relative_name(&name).starts_with('.'),
            "{name}: the job service is the app's own class"
        );
        assert_eq!(attr(head, "android:exported").as_deref(), Some("false"));
        assert_eq!(
            attr(head, "android:permission").as_deref(),
            Some("android.permission.BIND_JOB_SERVICE"),
            "only the system scheduler binds the heartbeat job"
        );
        assert!(!whole.contains("<intent-filter"), "{name} has no filter");
    }
    assert_eq!(jobs, 1, "exactly one heartbeat job service");
    assert!(
        services.len() <= 3,
        "at most the job, proximity and delegation services"
    );
    assert_eq!(
        services
            .iter()
            .filter(|(head, _)| attr(head, "android:name")
                .is_some_and(|n| relative_name(&n) == ".ProximityService"))
            .count(),
        1,
        "exactly one proximity service"
    );

    // Exactly two exported components (the two activities, plus the optional delegation
    // service).
    let exported = xml.matches("android:exported=\"true\"").count();
    let delegation = usize::from(xml.contains(DELEGATION_SERVICE));
    assert_eq!(exported, 2 + delegation, "exported components");

    // `<queries>` names the Custom Tabs service so the TWA finds Chrome on API 30+.
    let queries = elements(&xml, "queries");
    assert_eq!(queries.len(), 1, "one <queries> block");
    assert!(queries[0].1.contains(CUSTOM_TABS_ACTION));
}

/// ATW2 / ATW3 (spec §3.1 step 4): `LinkActivity` answers exactly `soos://pair` as a
/// `BROWSABLE` view intent and claims no https App Link.
#[test]
fn test_atw3_link_activity_answers_only_soos_pair() {
    let xml = manifest();
    let activities = elements(&xml, "activity");
    let link = activities
        .iter()
        .find(|(head, _)| attr(head, "android:name").is_some_and(|n| n.ends_with(".LinkActivity")))
        .expect("LinkActivity");
    assert_eq!(attr(&link.0, "android:exported").as_deref(), Some("true"));
    let filters = elements(&link.1, "intent-filter");
    assert_eq!(filters.len(), 1, "one intent filter");
    let filter = &filters[0].1;
    for needle in [
        "android.intent.action.VIEW",
        "android.intent.category.DEFAULT",
        "android.intent.category.BROWSABLE",
        "android:scheme=\"soos\"",
        "android:host=\"pair\"",
    ] {
        assert!(
            filter.contains(needle),
            "LinkActivity filter needs {needle}"
        );
    }
    for forbidden in [
        "android:scheme=\"https\"",
        "android:scheme=\"http\"",
        "android:autoVerify",
        "android:pathPrefix",
        "android:pathPattern",
        "android:port",
    ] {
        assert!(!xml.contains(forbidden), "{MANIFEST} contains {forbidden}");
    }
    assert_eq!(
        xml.matches("android:scheme=").count(),
        1,
        "the soos scheme is the only link the app claims"
    );
    // The confirmation screen stores the origin only after the user taps Pair.
    let link_kt = kotlin_main("LinkActivity.kt");
    assert!(
        link_kt.contains("OriginPolicy"),
        "LinkActivity validates through OriginPolicy"
    );
    assert!(exists(&format!("{JVM_TESTS}/OriginPolicyTest.kt")));
}

/// ATW2 (spec §3.2): no backup, cleartext off, system CAs only.
#[test]
fn test_atw2_manifest_hardening() {
    let xml = manifest();
    let application = elements(&xml, "application");
    assert_eq!(application.len(), 1);
    let head = &application[0].0;
    assert_eq!(attr(head, "android:allowBackup").as_deref(), Some("false"));
    assert_eq!(
        attr(head, "android:usesCleartextTraffic").as_deref(),
        Some("false")
    );
    assert_eq!(
        attr(head, "android:networkSecurityConfig").as_deref(),
        Some("@xml/network_security_config")
    );
    assert!(
        !xml.contains("android:debuggable"),
        "no debuggable flag in the manifest"
    );
    let network = strip_xml_comments(&read(NETWORK_CONFIG));
    assert!(network.contains("cleartextTrafficPermitted=\"false\""));
    assert!(network.contains("<certificates src=\"system\" />"));
    assert!(!network.contains("src=\"user\""), "never user-added CAs");
    assert!(
        !network.contains("<domain-config"),
        "no per-domain exception"
    );
}

// ---------------------------------------------------------------------------------------
// ATW2: build, dependencies, secrets
// ---------------------------------------------------------------------------------------

/// ATW2 (spec §3.2): `minSdk` 29, `targetSdk` 36 unchanged, the application id, no Compose.
#[test]
fn test_atw2_min_sdk_29_and_application_id() {
    let gradle = read(APP_GRADLE);
    let lines: Vec<&str> = gradle.lines().map(str::trim).collect();
    for expected in [
        "minSdk = 29",
        "targetSdk = 36",
        "applicationId = \"org.soos.remote\"",
        "namespace = \"org.soos.remote\"",
    ] {
        assert!(lines.contains(&expected), "{APP_GRADLE} needs `{expected}`");
    }
    assert!(
        !gradle.contains("compose = true"),
        "{APP_GRADLE}: no Compose build feature"
    );
}

/// ATW2 (spec §3.2, §3.6): the release build type is not debuggable and not minified.
#[test]
fn test_atw2_release_build_type_is_not_debuggable() {
    let gradle = read(APP_GRADLE);
    let build_types = block_of(&gradle, "buildTypes {");
    let release = block_of(&build_types, "release {");
    let lines: Vec<&str> = release.lines().map(str::trim).collect();
    assert!(
        lines.contains(&"isDebuggable = false"),
        "release {{ isDebuggable = false }}: {release}"
    );
    assert!(lines.contains(&"isMinifyEnabled = false"), "{release}");
    assert!(
        !gradle.contains("isDebuggable = true"),
        "{APP_GRADLE} never makes a build type debuggable"
    );
}

/// ATW2 (spec §3.2): the dependencies are android-browser-helper, `core-ktx` and JUnit, all
/// exact pins from the catalog; no Compose, Credential Manager, coroutines, WebView, Firebase
/// or Play Services declared or used by the app (androidx libraries may still pull coroutines
/// into the verified transitive set).
#[test]
fn test_atw2_no_forbidden_dependency() {
    let catalog = read(CATALOG);
    let versions = toml_section(&catalog, "versions");
    for (key, value) in &versions {
        let bare = value.trim_matches('"');
        assert!(
            !bare.is_empty() && bare.chars().all(|c| c.is_ascii_digit() || c == '.'),
            "[versions] {key}: exact numeric version only: {value}"
        );
    }
    let libraries: BTreeSet<String> = toml_section(&catalog, "libraries")
        .values()
        .map(|table| {
            assert!(
                table.contains("version.ref"),
                "{table}: pinned in the catalog"
            );
            format!(
                "{}:{}",
                inline_field(table, "group").expect("group"),
                inline_field(table, "name").expect("name")
            )
        })
        .collect();
    let expected: BTreeSet<String> = LIBRARIES.iter().map(|l| (*l).to_string()).collect();
    assert_eq!(libraries, expected, "{CATALOG} libraries");
    let plugins: BTreeSet<String> = toml_section(&catalog, "plugins")
        .values()
        .map(|table| inline_field(table, "id").expect("plugin id"))
        .collect();
    assert_eq!(
        plugins,
        BTreeSet::from([
            "com.android.application".to_string(),
            "org.jetbrains.kotlin.android".to_string()
        ]),
        "{CATALOG} plugins (no Compose compiler plugin)"
    );
    let app = read(APP_GRADLE);
    for line in app.lines().map(str::trim_start).filter(|t| {
        t.starts_with("implementation(")
            || t.starts_with("testImplementation(")
            || t.starts_with("api(")
    }) {
        assert!(
            line.contains("(libs."),
            "dependencies come from the catalog only: {line}"
        );
    }
    let settings = read(SETTINGS_GRADLE);
    assert!(settings.contains("RepositoriesMode.FAIL_ON_PROJECT_REPOS"));
    for forbidden in ["mavenLocal", "jitpack", "maven(\"", "maven {"] {
        assert!(!settings.contains(forbidden), "settings: {forbidden}");
    }

    // Nothing in the app tree names a removed or forbidden library.
    for path in android_files() {
        if path == METADATA {
            continue;
        }
        let lower = read(&path).to_ascii_lowercase();
        for forbidden in [
            "compose",
            "androidx.credentials",
            "credentialmanager",
            "kotlinx-coroutines",
            "kotlinx.coroutines",
            "webview",
            "firebase",
            "google-services",
            "play-services",
            "com.google.android.gms",
            "crashlytics",
            "analytics",
        ] {
            assert!(!lower.contains(forbidden), "{path} mentions {forbidden}");
        }
    }
    for path in [APP_GRADLE, ROOT_GRADLE] {
        assert!(
            !read(path).contains("kotlin.compose"),
            "{path}: no Compose plugin"
        );
    }

    // Dependency verification stays on and never trusts by rule; the verified set holds no
    // Firebase, Play Services or Credential Manager artifact.
    let metadata = read(METADATA);
    assert!(metadata.contains("<verify-metadata>true</verify-metadata>"));
    for forbidden in [
        "<trusted-artifacts>",
        "<trust ",
        "<trust>",
        "<ignored-keys>",
        "group=\"com.google.firebase\"",
        "group=\"com.google.android.gms\"",
        "group=\"androidx.credentials\"",
        "group=\"androidx.compose",
    ] {
        assert!(
            !metadata.contains(forbidden),
            "{METADATA} contains {forbidden}"
        );
    }
    assert!(
        !read(GRADLE_PROPERTIES).contains("org.gradle.dependency.verification"),
        "verification mode is never relaxed"
    );
}

/// ATW2 (spec §3.6, D2): no keystore, signing password, Firebase file, SDK path, APK or wrapper
/// binary under `android/`; the owner signs outside the repository.
#[test]
fn test_atw2_no_secret_files_under_android() {
    for path in android_files() {
        let name = path.rsplit('/').next().unwrap().to_ascii_lowercase();
        for suffix in [
            ".jks",
            ".keystore",
            ".p12",
            ".pfx",
            ".pem",
            ".key",
            ".apk",
            ".aab",
            ".jar",
            ".idsig",
        ] {
            assert!(!name.ends_with(suffix), "{path} must not be committed");
        }
        for forbidden in [
            "keystore.properties",
            "signing.properties",
            "local.properties",
            "google-services.json",
            "gradlew",
            "gradlew.bat",
        ] {
            assert_ne!(name, forbidden, "{path} must not be committed");
        }
        let text = read(&path);
        for needle in [
            "PRIVATE KEY",
            "storePassword",
            "keyPassword",
            "signingConfigs",
            "signingConfig =",
            "sdk.dir",
        ] {
            assert!(!text.contains(needle), "{path} contains {needle}");
        }
    }
    let ignore = read(".gitignore");
    for pattern in [
        "*.jks",
        "*.keystore",
        "*.p12",
        "keystore.properties",
        "local.properties",
        "google-services.json",
        "*.apk",
        "*.aab",
    ] {
        assert!(
            ignore.lines().any(|l| l.trim() == pattern),
            ".gitignore must cover {pattern}"
        );
    }
    let scan = read(SECRET_SCAN);
    assert!(
        scan.contains("*.jks|*.keystore|"),
        "secret_scan rejects keystores"
    );
}

/// ATW2 (spec §3.2): at most four Kotlin main sources of the shell, named as the spec lists
/// them, under 400 lines in total, plus exactly the five sources of the proximity token
/// (three of GitHub #682, two of its tap unlock, GitHub #684) under 1,200 lines in total, plus
/// exactly the three sources of the pairing scan (GitHub #899) under 600 lines in total; no Java
/// source; the old native packages are gone.
#[test]
fn test_atw2_kotlin_sources_are_four_small_files() {
    let sources = main_sources();
    let shell_count = sources
        .iter()
        .filter(|(p, _)| KOTLIN_FILES.iter().any(|f| p.ends_with(&format!("/{f}"))))
        .count();
    assert!(
        (1..=KOTLIN_FILES.len()).contains(&shell_count),
        "1 to {} Kotlin main sources of the shell, found {:?}",
        KOTLIN_FILES.len(),
        sources.iter().map(|(p, _)| p).collect::<Vec<_>>()
    );
    assert_eq!(
        sources.len(),
        shell_count + PROXIMITY_KOTLIN_FILES.len() + PAIRING_KOTLIN_FILES.len(),
        "the shell sources plus exactly {PROXIMITY_KOTLIN_FILES:?} and {PAIRING_KOTLIN_FILES:?}, \
         found {:?}",
        sources.iter().map(|(p, _)| p).collect::<Vec<_>>()
    );
    let mut lines = 0;
    let mut proximity_lines = 0;
    let mut pairing_lines = 0;
    for (path, text) in &sources {
        let file = Path::new(path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(
            KOTLIN_FILES.contains(&file.as_str())
                || PROXIMITY_KOTLIN_FILES.contains(&file.as_str())
                || PAIRING_KOTLIN_FILES.contains(&file.as_str()),
            "{path} is not one of {KOTLIN_FILES:?}, {PROXIMITY_KOTLIN_FILES:?} or \
             {PAIRING_KOTLIN_FILES:?}"
        );
        assert_eq!(
            path,
            &format!("{KOTLIN_MAIN}/{file}"),
            "the sources sit in the app package directory"
        );
        if KOTLIN_FILES.contains(&file.as_str()) {
            lines += text.lines().count();
        } else if PROXIMITY_KOTLIN_FILES.contains(&file.as_str()) {
            proximity_lines += text.lines().count();
        } else {
            pairing_lines += text.lines().count();
        }
    }
    assert!(
        lines < MAX_KOTLIN_LINES,
        "Kotlin main sources of the shell have {lines} lines (spec: under {MAX_KOTLIN_LINES})"
    );
    assert!(
        proximity_lines < MAX_PROXIMITY_KOTLIN_LINES,
        "Kotlin main sources of the proximity token have {proximity_lines} lines (under \
         {MAX_PROXIMITY_KOTLIN_LINES})"
    );
    assert!(
        pairing_lines < MAX_PAIRING_KOTLIN_LINES,
        "Kotlin main sources of the pairing scan have {pairing_lines} lines (under \
         {MAX_PAIRING_KOTLIN_LINES})"
    );
    for file in PAIRING_KOTLIN_FILES {
        assert!(
            exists(&format!("{KOTLIN_MAIN}/{file}")),
            "{KOTLIN_MAIN}/{file} exists"
        );
    }
    for file in ["Launcher.kt", "LinkActivity.kt", "Heartbeat.kt"] {
        assert!(
            exists(&format!("{KOTLIN_MAIN}/{file}")),
            "{KOTLIN_MAIN}/{file} exists"
        );
    }
    for (path, text) in &sources {
        for forbidden in [
            "android.webkit",
            "androidx.compose",
            "androidx.credentials",
            "kotlinx.coroutines",
            "Log.d(",
            "Log.i(",
            "Log.v(",
            "println(",
        ] {
            assert!(!text.contains(forbidden), "{path} contains {forbidden}");
        }
    }
}

/// ATW4 (spec §3.2 `Heartbeat.kt`): a persisted 15-minute job that skips without notifications
/// (the validated-network skip is pinned by the JVM tests of `ReachabilityTracker.shouldProbe`),
/// probes `GET <origin>/api/status` with a 5 s timeout, no redirect and
/// no cookie; its reachability rule lives in a pure class pinned by JVM tests.
#[test]
fn test_atw4_heartbeat_job_shape() {
    let heartbeat = kotlin_main("Heartbeat.kt");
    for needle in [
        "JobService",
        "setPersisted(true)",
        "areNotificationsEnabled()",
        "/api/status",
        "instanceFollowRedirects = false",
        "ReachabilityTracker",
    ] {
        assert!(heartbeat.contains(needle), "Heartbeat.kt needs {needle}");
    }
    assert!(
        ["900_000", "15 * 60 * 1000", "TimeUnit.MINUTES.toMillis(15)",]
            .iter()
            .any(|period| heartbeat.contains(period)),
        "Heartbeat.kt schedules every 15 minutes"
    );
    assert!(
        heartbeat.contains("5_000") || heartbeat.contains("5000"),
        "Heartbeat.kt uses a 5 s timeout"
    );
    for forbidden in [
        "Cookie",
        "CookieManager",
        "setRequiresCharging",
        "TrustManager",
        "HostnameVerifier",
        "http://",
    ] {
        assert!(
            !heartbeat.contains(forbidden),
            "Heartbeat.kt must not use {forbidden}"
        );
    }
    assert!(exists(&format!("{JVM_TESTS}/ReachabilityTrackerTest.kt")));
}

// ---------------------------------------------------------------------------------------
// ATW5: server side of the shell
// ---------------------------------------------------------------------------------------

/// ATW5 (spec §3.4): the Digital Asset Links statement uses
/// `delegate_permission/common.handle_all_urls`, and `get_login_creds` is gone.
#[test]
fn test_atw5_asset_links_relation_is_handle_all_urls() {
    let lib = read(REMOTE_LIB);
    assert!(
        lib.contains(
            "pub const ASSET_LINKS_RELATION: &str = \"delegate_permission/common.handle_all_urls\";"
        ),
        "{REMOTE_LIB}: ASSET_LINKS_RELATION is handle_all_urls"
    );
    for (path, text) in remote_family_rust_files() {
        assert!(
            !text.contains("get_login_creds"),
            "{path} still names get_login_creds"
        );
    }
}

/// ATW5 (spec §3.4): no `android:apk-key-hash` login origin is left in `soos-remote`, and the
/// `[android]` table carries no Funnel or `rp_id` requirement anywhere (server, GUI, web app).
#[test]
fn test_atw5_no_apk_key_hash_origin_left() {
    for (path, text) in remote_family_rust_files() {
        for forbidden in [
            "apk-key-hash",
            "ANDROID_ORIGIN_PREFIX",
            "WebOrAndroidApp",
            "ClientOrigin::AndroidApp",
            "androidPackageName",
            "AndroidRequiresFunnel",
            "AndroidRequiresRpId",
        ] {
            assert!(
                !text.contains(forbidden),
                "{path} still contains {forbidden}"
            );
        }
    }
    for (path, text) in [GUI_SRC, "crates/gui-onboarding/src"]
        .into_iter()
        .flat_map(rust_files)
    {
        for forbidden in [
            "FunnelRequiredByAndroid",
            "FUNNEL_ANDROID_NOTE",
            "requires allow_funnel = true for the Android app",
        ] {
            assert!(
                !text.contains(forbidden),
                "{path} still contains {forbidden}"
            );
        }
    }
    let app = read(APP_JS);
    assert!(
        !app.contains("[android]"),
        "{APP_JS}: the tour no longer asks to remove the [android] table"
    );
    assert!(!app.contains("apk-key-hash"));
}

// ---------------------------------------------------------------------------------------
// ATW3: web app side of the pairing
// ---------------------------------------------------------------------------------------

/// ATW3 (spec §3.1 steps 2 and 3, §3.6): `app.js` names the stable APK download of the latest
/// release (the fallback of the intent link, read by the Playwright bench through `appText`),
/// the fixed link and hint texts, the package of the intent and `history.replaceState`; the
/// intent link carries no code (the bench `pairing.spec.mjs` pins the exact `href`).
///
/// Owner-approved contract migration (2026-12-25, GitHub #921 section 12). Before: the hint
/// "Connect Tailscale on this phone, then scan again" set by the script. Now: the sentence of the
/// screen "Link this phone" over the Internet, in the markup.
#[test]
fn test_atw3_app_js_pairing_constants() {
    let app = read(APP_JS);
    for needle in [
        "const ANDROID_APK_URL = \"https://github.com/soos-security/soos/releases/latest/download/soos-android.apk\";",
        "Open in the soos app",
        "intent://pair?origin=",
        "#Intent;scheme=soos;package=org.soos.remote;S.browser_fallback_url=",
        "history.replaceState(",
        "#enroll=",
    ] {
        assert!(app.contains(needle), "{APP_JS} needs {needle}");
    }
    let index = read("crates/remote/assets/index.html");
    assert!(
        index.contains("connect Tailscale on it, with Tailscale DNS on, then scan the code again."),
        "the page says how to link the phone"
    );
    assert_eq!(
        app.matches("intent://").count(),
        1,
        "one intent link builder"
    );
    assert!(
        exists("tests/browser/specs/pairing.spec.mjs"),
        "the bench pins the #enroll= landing"
    );
}

// ---------------------------------------------------------------------------------------
// Audit follow-ups (AI/auditor_report_android_twa.md, tester gaps T3–T7 and T10)
// ---------------------------------------------------------------------------------------

/// T3 (auditor C15–C16): the probe sets both timeouts, no cache, no redirect, and never reads
/// the response body (the status code alone decides reachability).
#[test]
fn test_atw4_heartbeat_probe_hygiene() {
    let heartbeat = kotlin_main("Heartbeat.kt");
    for needle in [
        "connectTimeout",
        "readTimeout",
        "useCaches = false",
        "instanceFollowRedirects = false",
        "responseCode",
        "disconnect()",
    ] {
        assert!(heartbeat.contains(needle), "Heartbeat.kt needs {needle}");
    }
    for forbidden in [
        "inputStream",
        "errorStream",
        "readBytes",
        "readText",
        "Authorization",
        "CookieHandler",
        "SSLSocketFactory",
    ] {
        assert!(
            !heartbeat.contains(forbidden),
            "Heartbeat.kt must not use {forbidden}"
        );
    }
}

/// T4 / T5 (auditor C6, C17): the heartbeat and the launcher re-validate the stored origin
/// through `OriginPolicy`; the launcher never falls back to the library's default URL or to
/// the launching intent's data.
#[test]
fn test_atw3_stored_origin_is_revalidated() {
    let heartbeat = kotlin_main("Heartbeat.kt");
    assert!(
        heartbeat.contains("OriginPolicy.parse("),
        "Heartbeat.kt re-validates the stored origin"
    );
    let launcher = kotlin_main("Launcher.kt");
    assert!(
        launcher.contains("OriginPolicy.parse("),
        "Launcher.kt re-validates the stored origin"
    );
    for forbidden in [
        "super.getLaunchingUrl",
        "intent.data",
        "intent?.data",
        "getData()",
    ] {
        assert!(
            !launcher.contains(forbidden),
            "Launcher.kt must not use {forbidden}"
        );
    }
}

/// T6 (auditor C5): pairing (also a re-pair to the same origin) starts the heartbeat state
/// fresh, through a new or reset `ReachabilityTracker` (pinned by `ReachabilityTrackerTest`).
#[test]
fn test_atw4_pairing_resets_the_heartbeat_state() {
    let link = kotlin_main("LinkActivity.kt");
    assert!(
        link.contains("ReachabilityTracker()") || link.contains(".reset()"),
        "LinkActivity.kt resets the heartbeat state when the user taps Pair"
    );
}

/// T7 (auditor, old ANA9 pin): next to `allowBackup="false"`, the data extraction rules exclude
/// every domain from cloud backup and device transfer.
#[test]
fn test_atw2_data_extraction_rules_exclude_everything() {
    let xml = manifest();
    let application = elements(&xml, "application");
    assert_eq!(
        attr(&application[0].0, "android:dataExtractionRules").as_deref(),
        Some("@xml/data_extraction_rules")
    );
    let rules = strip_xml_comments(&read(
        "android/app/src/main/res/xml/data_extraction_rules.xml",
    ));
    for section in ["cloud-backup", "device-transfer"] {
        let blocks = elements(&rules, section);
        assert_eq!(blocks.len(), 1, "one <{section}>");
        for domain in ["root", "file", "database", "sharedpref", "external"] {
            assert!(
                blocks[0]
                    .1
                    .contains(&format!("<exclude domain=\"{domain}\" />")),
                "<{section}> excludes {domain}"
            );
        }
        assert!(
            !blocks[0].1.contains("<include"),
            "<{section}> includes nothing"
        );
    }
}

/// T10 (auditor C21): every `PendingIntent` is immutable.
#[test]
fn test_atw4_pending_intents_are_immutable() {
    let heartbeat = kotlin_main("Heartbeat.kt");
    assert!(
        heartbeat.contains("FLAG_IMMUTABLE"),
        "Heartbeat.kt notification PendingIntent is FLAG_IMMUTABLE"
    );
    for (path, text) in main_sources() {
        assert!(!text.contains("FLAG_MUTABLE"), "{path} uses FLAG_MUTABLE");
        if text.contains("PendingIntent.get") {
            assert!(
                text.contains("FLAG_IMMUTABLE"),
                "{path}: immutable PendingIntent"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// ATW6: `soos-remote phone` (GitHub #735 PR 3, spec §3.5)
// ---------------------------------------------------------------------------------------

/// ATW6 (spec §3.5): the QR crate is the single pure-Rust `qrcodegen`, pinned exactly in the
/// workspace with `default-features = false`, used only by `soos-remote` through the workspace
/// entry; `Cargo.lock` holds one `qrcodegen` package without dependencies.
#[test]
fn test_atw6_qr_crate_is_pinned_without_default_features() {
    let workspace = read("Cargo.toml");
    let lines: Vec<&str> = workspace
        .lines()
        .filter(|l| l.trim_start().starts_with("qrcodegen"))
        .collect();
    assert_eq!(
        lines,
        ["qrcodegen = { version = \"=1.8.0\", default-features = false }"],
        "one exact workspace pin without default features"
    );
    for qr in ["qrcode ", "qrcode=", "qr_code", "fast_qr", "qrencode"] {
        assert!(
            !workspace.contains(&format!("\n{qr}")),
            "no second QR crate ({qr})"
        );
    }
    let remote = read("crates/remote/Cargo.toml");
    assert!(remote.contains("\nqrcodegen = { workspace = true }\n"));
    let lock = read("Cargo.lock");
    let package = lock
        .split("[[package]]")
        .find(|p| p.contains("\nname = \"qrcodegen\"\n"))
        .expect("qrcodegen in Cargo.lock");
    assert!(package.contains("\nversion = \"1.8.0\"\n"));
    assert!(
        !package.contains("dependencies"),
        "qrcodegen has no dependency"
    );
    assert_eq!(lock.matches("\nname = \"qrcodegen\"\n").count(), 1);
    for crate_dir in ["crates", "tests"] {
        for entry in fs::read_dir(workspace_root().join(crate_dir)).unwrap() {
            let manifest = entry.unwrap().path().join("Cargo.toml");
            if manifest.ends_with("remote/Cargo.toml") || !manifest.exists() {
                continue;
            }
            let text = fs::read_to_string(&manifest).unwrap();
            assert!(
                !text.contains("qrcodegen"),
                "{} must not depend on the QR crate",
                manifest.display()
            );
        }
    }
}

/// ATW6 (spec §3.5): `phone` is a subcommand of `soos-remote` that reuses the enrollment-code
/// issuance of `enroll-code` and exits `EXIT_PHONE_NO_RP_ID` without `rp_id`; the QR rendering
/// lives in the library module `phone.rs`, which reads no clock, environment or file.
#[test]
fn test_atw6_phone_command_wiring() {
    let main = read("crates/remote/src/main.rs");
    for needle in [
        "Some(Command::Phone) =>",
        "EXIT_PHONE_NO_RP_ID",
        "phone_lines(",
    ] {
        assert!(main.contains(needle), "main.rs needs {needle}");
    }
    let phone = read("crates/remote/src/phone.rs");
    assert!(phone.contains("qrcodegen::"));
    for forbidden in [
        "std::env",
        "std::fs",
        "SystemTime",
        "Instant",
        "println!",
        "eprintln!",
        "tracing::",
        ".unwrap()",
        ".expect(",
        "unsafe",
    ] {
        assert!(
            !phone.contains(forbidden),
            "phone.rs must not use {forbidden}"
        );
    }
}

// ---------------------------------------------------------------------------------------
// ATW7: release APK, reproducibility, owner signing (GitHub #735 PR 4, spec §3.6; closes #498)
// ---------------------------------------------------------------------------------------

const ANDROID_WORKFLOW: &str = ".github/workflows/android.yml";
const RELEASE_WORKFLOW: &str = ".github/workflows/release.yml";
const RELEASING: &str = "Docs/RELEASING.md";
const COMPANION_DOC: &str = "Docs/REMOTE_COMPANION.md";
const UNSIGNED_APK: &str = "app/build/outputs/apk/release/app-release-unsigned.apk";

/// The script without its comment-only lines.
fn code_lines(text: &str) -> String {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// ATW7 (spec §3.6, #498): the build script builds, checks and hashes only the unsigned
/// release APK; it never builds the debug APK, never reads a key and never signs.
#[test]
fn test_atw7_build_script_builds_only_the_unsigned_release_apk() {
    let script = read(BUILD_SCRIPT);
    let code = code_lines(&script);
    assert!(
        code.contains("readonly TASKS=(testDebugUnitTest lintDebug assembleRelease)"),
        "{BUILD_SCRIPT}: unit tests, lint and the release APK"
    );
    assert!(
        code.contains(&format!("readonly APK=\"${{ANDROID_DIR}}/{UNSIGNED_APK}\"")),
        "{BUILD_SCRIPT}: the checked APK is the unsigned release build"
    );
    for forbidden in [
        "assembleDebug",
        "app-debug.apk",
        "apksigner",
        "keytool",
        "signingConfig",
        "keystore",
        ".jks",
        "secrets.",
    ] {
        assert!(
            !code.contains(forbidden),
            "{BUILD_SCRIPT} must not use {forbidden}"
        );
    }
    let release_check = block_of(&code, "check_release_apk() {");
    for needle in [
        "dump badging",
        "application-debuggable",
        "fail \"the release APK is debuggable\"",
        "versionCode='${VERSION_CODE}' versionName='${VERSION_NAME}'",
        "${APP_ID}",
    ] {
        assert!(
            release_check.contains(needle),
            "check_release_apk needs {needle}"
        );
    }
    assert!(code.contains("readonly APP_ID=\"org.soos.remote\""));
    let rebuild = block_of(&code, "run_release() {");
    for needle in [
        "--dependency-verification strict",
        "--rerun-tasks",
        "clean assembleRelease",
        "\"${GRADLE_VERSION_ARGS[@]}\"",
    ] {
        assert!(rebuild.contains(needle), "run_release needs {needle}");
    }
    for function in ["run_strict() {", "run_bootstrap() {"] {
        assert!(
            block_of(&code, function).contains("\"${GRADLE_VERSION_ARGS[@]}\""),
            "{function} passes the version"
        );
    }
    // Both the ci and the release modes run every APK check and hash the APK; only the release
    // mode compares with an expected SHA-256.
    let ci = &code[code.rfind("    ci)").expect("ci mode")..];
    let ci = &ci[..ci.find(";;").expect("end of ci mode")];
    let release = &code[code.rfind("    release)").expect("release mode")..];
    let release = &release[..release.find(";;").expect("end of release mode")];
    for body in [ci, release] {
        for needle in ["check_permissions", "check_release_apk", "apk_sha256"] {
            assert!(body.contains(needle), "mode needs {needle}: {body}");
        }
    }
    assert!(ci.contains("apk_sha256=${SUM}") && ci.contains("GITHUB_OUTPUT"));
    assert!(release.contains("run_release") && release.contains("GITHUB_STEP_SUMMARY"));
    assert!(
        release.contains("[[ \"$SUM\" == \"$EXPECTED_SHA\" ]]")
            && release.contains("is not reproducible"),
        "the release mode fails on a different SHA-256"
    );
    assert!(
        code.contains("^[0-9a-f]{64}$"),
        "the expected SHA-256 is validated"
    );
}

/// Copies the build script into a scratch tree with this `[workspace.package] version` and runs
/// its `version` mode (no JDK, SDK or network needed).
fn version_mode(tag: &str, version: &str) -> (Option<i32>, String) {
    let dir = std::env::temp_dir().join(format!("soos_atw7_version_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("scripts")).unwrap();
    fs::copy(
        workspace_root().join(BUILD_SCRIPT),
        dir.join("scripts/android_build.sh"),
    )
    .unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[workspace]\nmembers = []\n\n[workspace.dependencies]\nversion = \"9.9.9\"\n\n[workspace.package]\nedition = \"2021\"\nversion = \"{version}\"\n\n[profile.release]\n"
        ),
    )
    .unwrap();
    let out = Command::new("bash")
        .arg(dir.join("scripts/android_build.sh"))
        .arg("version")
        .env_remove("ANDROID_HOME")
        .output()
        .expect("run android_build.sh version");
    let _ = fs::remove_dir_all(&dir);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.code(), text)
}

/// ATW7 (review MINOR-1): an expected SHA-256 passed explicitly to the `release` mode must be
/// 64 lower-case hex digits; an empty or invalid one exits 2 before Gradle runs. A stub Gradle
/// in the distribution cache records every run; a valid hash reaches it (positive control).
#[test]
fn test_atw7_release_refuses_an_empty_expected_hash_before_gradle() {
    let sha = "0".repeat(64);
    let dir = std::env::temp_dir().join(format!("soos_atw7_release_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("scripts")).unwrap();
    fs::create_dir_all(dir.join("android/gradle/wrapper")).unwrap();
    fs::copy(
        workspace_root().join(BUILD_SCRIPT),
        dir.join("scripts/android_build.sh"),
    )
    .unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[workspace.package]\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("android/gradle/wrapper/gradle-wrapper.properties"),
        format!(
            "distributionUrl=https\\://services.gradle.org/distributions/gradle-8.14.5-bin.zip\ndistributionSha256Sum={sha}\n"
        ),
    )
    .unwrap();
    let cache = dir.join("cache");
    let bin = cache.join(&sha).join("gradle-8.14.5/bin");
    fs::create_dir_all(&bin).unwrap();
    let marker = dir.join("gradle-ran");
    let stub = bin.join("gradle");
    fs::write(
        &stub,
        format!("#!/bin/sh\necho \"$*\" >> '{}'\nexit 1\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let run = |args: &[&str]| {
        Command::new("bash")
            .arg(dir.join("scripts/android_build.sh"))
            .args(args)
            .env("SOOS_ANDROID_CACHE", &cache)
            .env_remove("ANDROID_HOME")
            .env_remove("GITHUB_OUTPUT")
            .env_remove("GITHUB_STEP_SUMMARY")
            .output()
            .unwrap()
    };
    let upper = "A".repeat(64);
    for bad in ["", "abc", upper.as_str()] {
        let out = run(&["release", bad]);
        assert_eq!(out.status.code(), Some(2), "release {bad:?}: {out:?}");
        assert!(!marker.exists(), "release {bad:?} must not reach Gradle");
    }
    let out = run(&["release", &sha]);
    assert_eq!(out.status.code(), Some(1), "the stub Gradle fails: {out:?}");
    let ran = fs::read_to_string(&marker).expect("a valid hash reaches Gradle");
    assert!(ran.contains("clean assembleRelease"), "{ran}");
    let _ = fs::remove_dir_all(&dir);
}

/// ATW7 (spec §3.6): `versionCode = major * 10000 + minor * 100 + patch` of
/// `[workspace.package] version`, `versionName` that version; a part above 99, a pre-release,
/// a missing part or `0.0.0` is refused.
#[test]
fn test_atw7_version_comes_from_the_workspace_version() {
    for (version, code) in [
        ("0.1.0", "100"),
        ("1.2.3", "10203"),
        ("0.99.99", "9999"),
        ("99.99.99", "999999"),
        ("0.0.1", "1"),
    ] {
        let (status, text) = version_mode(&version.replace('.', "_"), version);
        assert_eq!(status, Some(0), "{version}: {text}");
        assert_eq!(
            text.trim(),
            format!("versionName={version} versionCode={code}"),
            "{version}"
        );
    }
    for (tag, version) in [
        ("minor", "0.100.0"),
        ("patch", "0.1.100"),
        ("major", "100.0.0"),
        ("zero", "0.0.0"),
        ("pre", "0.1.0-rc.1"),
        ("short", "0.1"),
        ("lead", "0.01.0"),
    ] {
        let (status, text) = version_mode(tag, version);
        assert_eq!(status, Some(1), "{version} is refused: {text}");
        assert!(text.contains("[FAIL]"), "{version}: {text}");
    }
    // The real workspace version is accepted.
    let out = Command::new("bash")
        .arg(workspace_root().join(BUILD_SCRIPT))
        .arg("version")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    for (mode, args) in [("usage", &["bogus"][..]), ("sha", &["release", "ABC"][..])] {
        let out = Command::new("bash")
            .arg(workspace_root().join(BUILD_SCRIPT))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{mode}: {out:?}");
    }
}

/// ATW7 (spec §3.6): the release build type is unsigned, not debuggable, not minified and
/// byte-reproducible (no VCS information, no dependency report, no baseline profile); the
/// version comes only from the build script.
#[test]
fn test_atw7_gradle_release_is_unsigned_and_reproducible() {
    let gradle = read(APP_GRADLE);
    let code = gradle
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    for forbidden in [
        "signingConfig",
        "storeFile",
        "storePassword",
        "keyPassword",
        "versionCode = 1",
        "versionName = \"",
    ] {
        assert!(
            !code.contains(forbidden),
            "{APP_GRADLE} must not contain {forbidden}"
        );
    }
    for needle in [
        "providers.gradleProperty(\"soos.versionName\")",
        "providers.gradleProperty(\"soos.versionCode\")",
        "versionCode = soosVersionCode",
        "versionName = soosVersionName",
        "includeInApk = false",
        "includeInBundle = false",
    ] {
        assert!(code.contains(needle), "{APP_GRADLE} needs {needle}");
    }
    let release = block_of(&block_of(&code, "buildTypes {"), "release {");
    assert!(
        release
            .lines()
            .map(str::trim)
            .any(|l| l == "vcsInfo.include = false"),
        "release {{ vcsInfo.include = false }}: {release}"
    );
    let art = block_of(&code, "tasks.configureEach {");
    assert!(
        art.contains("name.contains(\"ArtProfile\")") && art.contains("enabled = false"),
        "the baseline (ART) profile tasks are disabled: {art}"
    );
}

/// The YAML block of one job of a workflow (up to the next key at job indentation).
fn workflow_job(workflow: &str, id: &str) -> String {
    let start = workflow
        .find(&format!("\n  {id}:\n"))
        .unwrap_or_else(|| panic!("job {id}"))
        + 1;
    let mut job = String::new();
    for (i, line) in workflow[start..].lines().enumerate() {
        let next_key =
            line.starts_with("  ") && !line.starts_with("   ") && !line.starts_with("  #");
        if i > 0 && next_key {
            break;
        }
        job.push_str(line);
        job.push('\n');
    }
    job
}

/// ATW7 (spec §3.6): the Android workflow builds the unsigned release APK twice (the `ci`
/// build, then a clean `release` rebuild that must hash the same), also on `v*` tags; it keeps
/// least privilege and SHA-pinned actions and never uploads the APK.
#[test]
fn test_atw7_workflow_builds_twice_and_compares() {
    let workflow = read(ANDROID_WORKFLOW);
    let job = workflow_job(&workflow, "android-release");
    assert!(job.contains("name: \"Android (release build)\""), "{job}");
    assert!(
        !workflow.contains("android-debug") && !workflow.contains("(debug build)"),
        "the debug job is gone"
    );
    let push = &workflow[workflow.find("\n  push:\n").expect("push trigger")..];
    let push = &push[..push.find("\n  workflow_dispatch:").expect("dispatch")];
    assert!(push.contains("tags: [\"v*\"]"), "{push}");
    assert!(!workflow.contains("pull_request_target"));
    assert!(!workflow.contains("secrets."), "no secret");
    assert!(
        workflow.contains("\npermissions:\n  contents: read\n"),
        "read-only token"
    );
    assert_eq!(
        workflow.matches("permissions:").count(),
        1,
        "no job widens the token"
    );
    for line in workflow
        .lines()
        .filter(|l| l.trim_start().starts_with("- uses:") || l.trim_start().starts_with("uses:"))
    {
        let reference = line.split('@').nth(1).unwrap_or("");
        let sha: String = reference
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .collect();
        assert_eq!(sha.len(), 40, "action pinned by full SHA: {line}");
    }
    assert!(job.contains("persist-credentials: false"));
    let first = job
        .find("run: ./scripts/android_build.sh ci")
        .expect("ci build");
    let guard = job
        .find("run: |\n          test -n \"$APK_SHA256\"\n")
        .expect("the rebuild step refuses an empty first hash");
    let second = job
        .find("          ./scripts/android_build.sh release \"$APK_SHA256\"\n")
        .expect("release rebuild compared with the first hash");
    assert!(
        first < guard && guard < second,
        "the rebuild follows the first build"
    );
    assert!(job.contains("id: build"));
    assert!(
        job.contains("APK_SHA256: ${{ steps.build.outputs.apk_sha256 }}"),
        "the first hash reaches the rebuild through the environment, not the script text"
    );
    for upload in job.match_indices("actions/upload-artifact@") {
        let rest = &job[upload.0..];
        let rest = &rest[..rest.find("\n      - ").unwrap_or(rest.len())];
        assert!(
            rest.contains("path: android/gradle/verification-metadata.xml")
                && !rest.contains(".apk"),
            "only the bootstrap metadata is ever uploaded: {rest}"
        );
    }
    assert!(
        !job.contains(".apk\n"),
        "no APK path is uploaded or attached"
    );
    // Amended by the owner decision of 2026-12-13 on GitHub #735 (CI signs the release APK):
    // only the android-apk job of release.yml builds, signs and attaches the APK
    // (android_release_signing_contract); no other job of it mentions the APK.
    let release = read(RELEASE_WORKFLOW);
    let apk_job = &release[release
        .find("\n  android-apk:\n")
        .expect("the android-apk job of release.yml")..];
    let other_jobs = release.replace(apk_job, "").to_ascii_lowercase();
    let other_jobs = code_lines(&other_jobs);
    for forbidden in ["android", ".apk", "apksigner"] {
        assert!(
            !other_jobs.contains(forbidden),
            "only the android-apk job of {RELEASE_WORKFLOW} may mention {forbidden}"
        );
    }
}

/// ATW7 (spec §3.6, R4; amended by the owner decision of 2026-12-13 on #735): CI signs and
/// attaches the APK under the fixed name, and the manual rebuild, compare, sign and attach stays
/// documented as the fallback; the built-in fingerprint is the owner's key and stays a marked
/// placeholder until the owner sets it.
#[test]
fn test_atw7_owner_signing_step_is_documented() {
    let doc = read(RELEASING);
    let section = &doc[doc
        .find("### 2.7 Android app APK (signed by CI)")
        .expect("RELEASING.md section 2.7")..];
    let section = &section[..section.find("\n## ").unwrap_or(section.len())];
    for needle in [
        "scripts/android_build.sh release <sha256>",
        "nix develop .#android",
        "apksigner sign",
        "apksigner verify --print-certs",
        "soos-android.apk",
        "https://github.com/soos-security/soos/releases/latest/download/soos-android.apk",
        "BUILT_IN_ANDROID_CERT_FINGERPRINT",
        "dedicated",
        "never in the repository",
        "losing it",
        "Temurin 17.0.16+8",
    ] {
        assert!(section.contains(needle), "RELEASING.md §2.7 needs {needle}");
    }
    let steps = &doc[doc.find("### 2.6 Steps for one release").unwrap()..];
    let steps = &steps[..steps.find("\n## ").unwrap()];
    assert!(
        steps.contains("soos-android.apk") && steps.contains("section 2.7"),
        "the release steps attach the APK before publishing"
    );
    let checklist = &doc[doc.find("## 3. Owner-only Checklist").unwrap()..];
    assert!(
        checklist.contains("Android signing key")
            && checklist.contains("BUILT_IN_ANDROID_CERT_FINGERPRINT"),
        "the owner checklist names the Android key and fingerprint"
    );
    let lib = read(REMOTE_LIB);
    let at = lib
        .find("pub const BUILT_IN_ANDROID_CERT_FINGERPRINT: [u8; 32]")
        .expect("the built-in fingerprint");
    let comment = &lib[lib[..at].rfind("\n\n").unwrap_or(0)..at];
    assert!(
        comment.contains("OWNER DECISION") && comment.contains("Docs/RELEASING.md"),
        "the placeholder is marked and points to the owner step: {comment}"
    );
}

// ---------------------------------------------------------------------------------------
// ATW8: install guide and removed Android scaffolding (GitHub #735 PR 4, spec §3.6)
// ---------------------------------------------------------------------------------------

/// ATW8 (spec §3.4, §3.6): no Android package group, no `java`/`unzip` setup tools, and
/// `setup.sh` neither renders nor reads an `[android]` table.
#[test]
fn test_atw8_android_scaffolding_removed_from_setup() {
    let deps = code_lines(&read("scripts/check_build_deps.sh"));
    for forbidden in ["_ANDROID=(", "android)", "|android", "android -"] {
        assert!(
            !deps.contains(forbidden),
            "check_build_deps.sh must not contain {forbidden}"
        );
    }
    let out = Command::new("bash")
        .arg(workspace_root().join("scripts/check_build_deps.sh"))
        .args(["--distro", "arch", "--print-packages", "android"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "the android group is gone");
    let setup = read("scripts/setup.sh");
    let code = code_lines(&setup);
    for forbidden in [
        "=android",
        "ANDROID_PACKAGE",
        "MAX_ANDROID_CERT_FINGERPRINTS",
        "FILE_ANDROID_FPS",
        "parse_android_fps",
        "USER_ANDROID_DROPPED",
        "[android]",
        "needs Funnel",
    ] {
        assert!(
            !code.contains(forbidden),
            "scripts/setup.sh must not contain {forbidden}"
        );
    }
    assert!(
        !setup.contains("a valid trailing [android] table"),
        "the help no longer promises to keep [android]"
    );
    assert!(
        !exists("scripts/setup_android.sh"),
        "scripts/setup_android.sh was never written"
    );
}

/// ATW8 (spec §3.6): the Android section of the companion guide is the three-step install of
/// the released APK; the duplicate `2j` heading is gone; nothing documents the debug APK.
#[test]
fn test_atw8_install_guide_has_three_steps() {
    let doc = read(COMPANION_DOC);
    assert_eq!(doc.matches("\n## 2j. ").count(), 1, "one section 2j");
    assert!(doc.contains("\n## 2j. Offline history and back-online notifications"));
    let heading = "\n## 2o. Android app (Trusted Web Activity)\n";
    assert_eq!(doc.matches(heading).count(), 1, "one Android app section");
    let section = &doc[doc.find(heading).unwrap() + 1..];
    let section = &section[..section[3..].find("\n## ").map_or(section.len(), |i| i + 3)];
    let install = &section[section.find("**Install.**").expect("install steps")..];
    let install = &install[..install.find("\n\n**").unwrap_or(install.len())];
    let numbered: Vec<&str> = install
        .lines()
        .filter(|l| {
            l.split_once(". ")
                .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        })
        .collect();
    assert_eq!(numbered.len(), 3, "three install steps: {numbered:?}");
    for (i, line) in numbered.iter().enumerate() {
        assert!(line.starts_with(&format!("{}. ", i + 1)), "{line}");
    }
    for needle in [
        "scripts/setup.sh",
        "Tailscale",
        "soos-remote phone",
        "Open in the soos app",
    ] {
        assert!(install.contains(needle), "the install steps name {needle}");
    }
    for needle in [
        "soos-android.apk",
        "not debuggable",
        "scripts/android_build.sh release",
        "[android]",
        "sha256_cert_fingerprints",
        "Custom Tab",
        "PC unreachable",
    ] {
        assert!(section.contains(needle), "§2o needs {needle}");
    }
    for (rel, text) in [
        (COMPANION_DOC, doc.as_str()),
        ("README.md", read("README.md").as_str()),
        ("Docs/NIXOS.md", read("Docs/NIXOS.md").as_str()),
        (
            "Docs/PACKAGING_AND_PROVISIONING.md",
            read("Docs/PACKAGING_AND_PROVISIONING.md").as_str(),
        ),
    ] {
        for stale in [
            "app-debug.apk",
            "debug APK is debuggable",
            "Android (debug build)",
            "section 2j \"Native Android app\"",
            "§2j \"Native Android app\"",
            "setup.sh --android",
        ] {
            assert!(!text.contains(stale), "{rel} must not say {stale}");
        }
    }
}
