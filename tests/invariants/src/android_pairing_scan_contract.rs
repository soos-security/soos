//! Static contract of the pairing scan of the Android app (GitHub #899; owner decisions of
//! 2026-12-22; ADR "[2026-12-11] Android App as a Trusted Web Activity Shell With a One-QR
//! Install", amendment "the app scans the pairing QR code"; spec
//! `AI/architect_spec_phone_pairing_first_try.md`; matrix PPF4 to PPF12):
//!
//! - PPF9: one `CAMERA` permission, an optional camera feature, an unexported `ScanActivity`;
//! - PPF10: the scan screen uses camera2 preview frames only, releases the camera when it
//!   leaves the front, and never stores, logs or sends a frame;
//! - PPF6: a scanned enrollment code stays in process memory and reaches the page once;
//! - PPF4, PPF5, PPF7: the unpaired screen stores nothing and its rules are JVM-tested;
//! - PPF11: ZXing core is pinned to one exact version and verified by checksum;
//! - PPF12: documents;
//! - PPF14: the steady viewfinder of the scan screen, a guide only (the whole frame is decoded).
//!
//! The Android tree is not built by this crate: these checks pin what can be verified
//! statically; `PairingTest` (JVM) pins the pure rules and the `Android` CI job builds the app.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use crate::android_twa_contract::{
    attr, elements, kotlin_main, main_sources, manifest, strip_xml_comments, BUILD_SCRIPT,
    JVM_TESTS, MANIFEST, PAIRING_KOTLIN_FILES,
};
use crate::remote_companion_contract::{exists, read};

const SCAN_KT: &str = "ScanActivity.kt";
const RULES_KT: &str = "Pairing.kt";
const SCREEN_KT: &str = "PairingScreen.kt";
const LINK_KT: &str = "LinkActivity.kt";
const LAUNCHER_KT: &str = "Launcher.kt";
const JVM_TEST: &str = "PairingTest.kt";
const CATALOG: &str = "android/gradle/libs.versions.toml";
const APP_GRADLE: &str = "android/app/build.gradle.kts";
const METADATA: &str = "android/gradle/verification-metadata.xml";
const SHORTCUTS: &str = "android/app/src/main/res/xml/shortcuts.xml";
const COMPANION_DOC: &str = "Docs/REMOTE_COMPANION.md";
const DECISIONS: &str = "AI/DECISIONS.md";
const MATRIX: &str = "AI/VERIFICATION_MATRIX.md";
const SPEC: &str = "AI/architect_spec_phone_pairing_first_try.md";
const WALKTHROUGH: &str = "AI/walkthroughs/469_phone_pairing_first_try.md";
const VIEWFINDER_WALKTHROUGH: &str = "AI/walkthroughs/475_scan_viewfinder_frame.md";
const VIEWFINDER_WALKTHROUGH_NUMBER: &str = "walkthrough 475";

/// The pinned ZXing core release and the SHA-256 of its three verified artifacts, cross-checked
/// against Maven Central on 2026-12-22.
const ZXING_VERSION: &str = "3.5.4";
const ZXING_JAR_SHA256: &str = "71de5d89341b5fcf5dd89da7f44e84d825d0e084cdf3ec77c9abe26b0f0ceb13";
const ZXING_POM_SHA256: &str = "502c7368ae869f15428c020a2432eec9dde7436454f3edd1816e0d4b3d0609bf";
const ZXING_PARENT_POM_SHA256: &str =
    "9133f322d86101c5c478c08ea3d6734dc376423937ddab1aa2a06aae24fc85c9";

/// The three pairing sources, joined.
fn pairing_sources() -> String {
    PAIRING_KOTLIN_FILES
        .iter()
        .map(|file| kotlin_main(file))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `text` without its comment lines (`//`, `/**`, ` *`).
fn code_only(text: &str) -> String {
    text.lines()
        .filter(|line| {
            let t = line.trim_start();
            !(t.starts_with("//") || t.starts_with("/*") || t.starts_with('*'))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The source from `signature` to its matching closing brace.
fn block<'a>(code: &'a str, signature: &str) -> &'a str {
    let start = code
        .find(signature)
        .unwrap_or_else(|| panic!("`{signature}` not found"));
    let open = start + code[start..].find('{').expect("a body");
    let mut depth = 0usize;
    for (offset, ch) in code[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &code[start..=open + offset];
                }
            }
            _ => {}
        }
    }
    panic!("`{signature}` is closed");
}

/// `text` without its comment lines and with every whitespace run removed.
fn squash(text: &str) -> String {
    code_only(text)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// The string literals of `code` (comment lines dropped; no literal here holds an escaped quote).
fn string_literals(code: &str) -> Vec<String> {
    let code = code_only(code);
    let mut out = Vec::new();
    let mut rest = code.as_str();
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let end = after.find('"').expect("a closed string literal");
        out.push(after[..end].to_string());
        rest = &after[end + 1..];
    }
    out
}

/// PPF9: `CAMERA` is declared once and allowed once; the camera is an optional feature (a
/// phone without one still installs the app and types the address); `ScanActivity` is not
/// exported, has no intent filter, is portrait and is started by `LinkActivity` only.
#[test]
fn test_ppf9_manifest_camera_permission_and_scan_activity() {
    let xml = manifest();
    assert_eq!(
        xml.matches("\"android.permission.CAMERA\"").count(),
        1,
        "{MANIFEST}: CAMERA once"
    );
    let features: Vec<(String, String)> = elements(&xml, "uses-feature")
        .iter()
        .map(|(head, _)| {
            (
                attr(head, "android:name").expect("feature name"),
                attr(head, "android:required").expect("feature required"),
            )
        })
        .collect();
    assert_eq!(
        features,
        vec![
            ("android.hardware.camera".to_string(), "false".to_string()),
            (
                "android.hardware.camera.autofocus".to_string(),
                "false".to_string()
            ),
        ],
        "{MANIFEST}: the camera is optional"
    );
    let activities = elements(&xml, "activity");
    let scan = activities
        .iter()
        .find(|(head, _)| attr(head, "android:name").as_deref() == Some(".ScanActivity"))
        .expect("ScanActivity");
    assert_eq!(attr(&scan.0, "android:exported").as_deref(), Some("false"));
    assert_eq!(
        attr(&scan.0, "android:screenOrientation").as_deref(),
        Some("portrait")
    );
    assert_eq!(scan.0, scan.1, "ScanActivity has no child element");
    assert_eq!(
        scan.0.matches("android:").count(),
        3,
        "ScanActivity: name, exported and screenOrientation only: {}",
        scan.0
    );
    assert_eq!(
        xml.matches("android:exported=\"true\"").count(),
        2,
        "the exported components stay the launcher and the pair link"
    );
    assert!(
        !strip_xml_comments(&read(SHORTCUTS)).contains("ScanActivity"),
        "no shortcut opens the scan screen"
    );
    // One start site, for a result, in the pairing screen.
    for (path, text) in main_sources() {
        let starts = text.matches("ScanActivity::class.java").count();
        if path.ends_with(&format!("/{LINK_KT}")) {
            assert_eq!(starts, 1, "{path}: one start of the scan screen");
        } else {
            assert_eq!(starts, 0, "{path} must not start the scan screen");
        }
    }
    let link = kotlin_main(LINK_KT);
    assert!(squash(&link)
        .contains("startActivityForResult(Intent(this,ScanActivity::class.java),SCAN)"));
    let script = read(BUILD_SCRIPT);
    let start = script
        .find("readonly ALLOWED_PERMISSIONS=(")
        .expect("ALLOWED_PERMISSIONS");
    let allowlist = &script[start..start + script[start..].find("\n)").expect("end of list")];
    assert_eq!(
        allowlist.matches("\"android.permission.CAMERA\"").count(),
        1,
        "{BUILD_SCRIPT}: CAMERA once"
    );
}

/// PPF10: the scan screen asks for `CAMERA` at run time (the only place that names it), opens
/// the framework camera2 device for one repeating preview request, decodes the luma plane
/// through `QrFrame`, accepts only what `PairingInput.fromQr` accepts, and releases everything
/// when it leaves the front. No frame reaches a file, a bitmap, a log or the network; no Play
/// Services, ML Kit or CameraX.
#[test]
fn test_ppf10_scan_screen_uses_camera2_preview_frames_only() {
    let scan = kotlin_main(SCAN_KT);
    for needle in [
        "class ScanActivity : Activity()",
        "import android.hardware.camera2.CameraDevice",
        "import android.hardware.camera2.CameraManager",
        "CameraDevice.TEMPLATE_PREVIEW",
        "ImageReader.newInstance(width, height, ImageFormat.YUV_420_888, 2)",
        "QrFrame.copyLuma(",
        "QrFrame.decode(luma, width, height)",
        "val valid = PairingInput.fromQr(scanned) != null",
        "requestPermissions(arrayOf(Manifest.permission.CAMERA), REQUEST)",
        "checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED",
        "end(RESULT_DENIED, null)",
        "end(RESULT_FAILED, null)",
        "PairingText.NOT_PAIRING_CODE",
    ] {
        assert!(scan.contains(needle), "{SCAN_KT} needs {needle}");
    }
    assert_eq!(scan.matches("requestPermissions(").count(), 1);
    assert_eq!(scan.matches("createCaptureRequest(").count(), 1);
    assert_eq!(
        scan.matches("RESULT_OK").count(),
        1,
        "one success exit: {SCAN_KT}"
    );
    assert!(
        scan.contains(
            "if (valid) end(RESULT_OK, scanned) else status.text = PairingText.NOT_PAIRING_CODE"
        ),
        "only a valid pairing code ends the scan with a result"
    );

    // The camera follows the foreground: pause clears the flag before the camera is synced, the
    // sync opens only in front with the permission and a surface, and closing releases the
    // session, the device, the reader and the surface and wipes the frame buffer.
    let pause = squash(block(&scan, "override fun onPause()"));
    assert_eq!(
        pause, "overridefunonPause(){resumed=falsesync()super.onPause()}",
        "onPause releases the camera"
    );
    let sync = squash(block(&scan, "private fun sync()"));
    assert!(sync.contains("valwant=resumed&&!finished&&surfaceTexture!=null&&granted()"));
    assert!(sync.contains("handler.post(::close)"));
    let close = squash(block(&scan, "private fun close()"));
    for needle in [
        "live=false",
        "session?.close()",
        "camera?.close()",
        "reader?.close()",
        "surface?.release()",
        "luma.fill(0)",
    ] {
        assert!(close.contains(needle), "close() needs {needle}: {close}");
    }
    let opened = block(&scan, "override fun onOpened(opened: CameraDevice)");
    assert!(
        squash(opened).contains("if(!live){opened.close()"),
        "a camera that opens after the screen left the front is closed at once"
    );
    // The image goes back to the camera before the decoding.
    let frame = block(&scan, "private fun onFrame(source: ImageReader)");
    let closed = frame.find("image.close()").expect("the image is closed");
    let decoded = frame.find("QrFrame.decode(").expect("the frame is decoded");
    assert!(closed < decoded, "the image is closed before the decoding");

    // Only the scan screen names the camera permission.
    for (path, text) in main_sources() {
        if !path.ends_with(&format!("/{SCAN_KT}")) {
            assert!(
                !text.contains("permission.CAMERA") && !text.contains("camera2"),
                "{path} must not use the camera"
            );
        }
    }

    let sources = code_only(&pairing_sources());
    for forbidden in [
        "import android.hardware.Camera\n",
        "androidx.camera",
        "mlkit",
        "com.google.android.gms",
        "MultiFormatReader",
        "BarcodeFormat",
        "TEMPLATE_STILL_CAPTURE",
        "TEMPLATE_RECORD",
        "TEMPLATE_VIDEO_SNAPSHOT",
        "TEMPLATE_ZERO_SHUTTER_LAG",
        "TEMPLATE_MANUAL",
        "ImageFormat.JPEG",
        "MediaRecorder",
        "MediaStore",
        "android.graphics.Bitmap",
        "createBitmap",
        "getBitmap",
        "java.io",
        "File(",
        "FileOutputStream",
        "openFileOutput",
        "getExternalFilesDir",
        "cacheDir",
        "filesDir",
        "SharedPreferences",
        "getSharedPreferences",
        "Store(",
        "android.util.Log",
        "Log.",
        "println(",
        "printStackTrace",
        "java.net",
        "HttpURLConnection",
        "openConnection",
        "Socket",
        "Notification",
        "ClipboardManager",
        "Base64",
        "contentToString",
        "joinToString",
        "onSaveInstanceState",
    ] {
        assert!(
            !sources.contains(forbidden),
            "the pairing sources must not use {forbidden}"
        );
    }

    // QR codes only: the one reader is ZXing's QRCodeReader, imported by the pure rules file.
    let rules = kotlin_main(RULES_KT);
    assert_eq!(rules.matches("QRCodeReader()").count(), 1);
    for (path, text) in main_sources() {
        let imports: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with("import com.google.zxing."))
            .collect();
        if path.ends_with(&format!("/{RULES_KT}")) {
            assert_eq!(
                imports,
                vec![
                    "import com.google.zxing.BinaryBitmap",
                    "import com.google.zxing.PlanarYUVLuminanceSource",
                    "import com.google.zxing.ReaderException",
                    "import com.google.zxing.common.HybridBinarizer",
                    "import com.google.zxing.qrcode.QRCodeReader",
                ],
                "{path}: the ZXing classes of the QR decoder"
            );
        } else {
            assert!(imports.is_empty(), "{path} must not import ZXing");
            assert!(!text.contains("com.google.zxing"), "{path} names ZXing");
        }
    }
    let decode = block(
        &rules,
        "fun decode(luma: ByteArray, width: Int, height: Int): String?",
    );
    for needle in [
        "catch (_: ReaderException)",
        "catch (_: RuntimeException)",
        // Both polarities: a light terminal shows the code of the PC light on dark.
        "for (image in listOf(source, source.invert()))",
    ] {
        assert!(decode.contains(needle), "QrFrame.decode needs {needle}");
    }
    // No frame above the cap is ever requested: without a fitting size there is no scan.
    let geometry = block(&rules, "object ScanGeometry");
    assert!(
        geometry.contains(".filter { it.first in 1..MAX_WIDTH && it.second in 1..MAX_HEIGHT }")
            && !geometry.contains("minBy"),
        "ScanGeometry.pick never falls back to a larger size: {geometry}"
    );
    for needle in [
        "private const val MAX_WIDTH = 1280",
        "private const val MAX_HEIGHT = 960",
    ] {
        assert!(rules.contains(needle), "{RULES_KT} needs {needle}");
    }
    // The permission is asked in front, once per screen, and an interrupted request is not a
    // refusal.
    let resume = squash(block(&scan, "override fun onResume()"));
    assert!(
        resume.contains(
            "if(!finished&&!asked&&!granted()){asked=truerequestPermissions(arrayOf(Manifest.permission.CAMERA),REQUEST)}"
        ),
        "the camera permission is asked when the screen is in front: {resume}"
    );
    let answer = squash(block(&scan, "override fun onRequestPermissionsResult("));
    assert!(
        answer.contains(
            "when{granted()->sync()grantResults.isEmpty()&&!retried->{retried=trueasked=false}else->end(RESULT_DENIED,null)}"
        ),
        "a refusal, or a second interrupted request, ends the scan: {answer}"
    );
    // The pure rules import nothing from Android.
    assert!(
        !rules.contains("import android"),
        "{RULES_KT} is pure (JVM-tested)"
    );
}

/// PPF6: the enrollment code of a scanned QR code is kept in memory only. `LinkActivity` parses
/// the scan result again and hands the code to `PendingEnroll` on the Pair tap; `Launcher`
/// appends it once to the validated stored origin. Nothing else names it: not `Store`, not the
/// heartbeat, not an intent extra towards the launcher, not a saved-state bundle.
#[test]
fn test_ppf6_enrollment_code_stays_in_memory() {
    let link = kotlin_main(LINK_KT);
    let launcher = kotlin_main(LAUNCHER_KT);
    let scan = kotlin_main(SCAN_KT);
    let rules = kotlin_main(RULES_KT);

    let result = squash(block(&link, "override fun onActivityResult("));
    assert!(
        result.contains("valscanned=ScanHandOff.take()?.let(PairingInput::fromQr)"),
        "the scan result comes through process memory and is parsed again: {result}"
    );
    assert!(result.contains("if(requestCode!=SCAN)returnscanning=false"));
    // One scan screen at a time: a double tap must not produce a second, empty result.
    assert!(squash(&link).contains(
        "if(!scanning)startActivityForResult(Intent(this,ScanActivity::class.java),SCAN)scanning=true"
    ));
    let confirm = block(&link, "private fun confirm(next: PairingTarget)");
    let tap = &confirm[confirm.find("setOnClickListener {").expect("the Pair tap")..];
    for needle in [
        "store.origin = next.origin",
        "PendingEnroll.put(next.code, SystemClock.elapsedRealtime())",
    ] {
        assert!(tap.contains(needle), "the Pair tap needs {needle}");
    }
    assert!(
        confirm.contains("OriginPolicy.pairQuestion(next.origin)"),
        "the host is shown before the Pair tap"
    );
    assert!(
        link.contains("override fun onRetainNonConfigurationInstance(): Any? = target"),
        "the pending target survives a rotation in memory"
    );
    for forbidden in [
        "onSaveInstanceState",
        "putExtra(",
        "getStringExtra",
        "putString(",
        "Bundle(",
    ] {
        assert!(
            !link.contains(forbidden),
            "{LINK_KT} must not use {forbidden}"
        );
    }

    assert!(
        squash(&launcher).contains(
            "privatevalurlbylazy{Uri.parse(origin.orEmpty()+PendingEnroll.take(SystemClock.elapsedRealtime()))}"
        ),
        "the launching URL is the validated origin plus the pending code, once"
    );
    assert!(launcher.contains("override fun getLaunchingUrl(): Uri = url"));
    for forbidden in ["getStringExtra", "extras", "getExtra", "PairingTarget"] {
        assert!(
            !launcher.contains(forbidden),
            "{LAUNCHER_KT} must not use {forbidden}"
        );
    }

    // One put (the Pair tap), one take (the launcher); the fragment is built in one place.
    let mut puts = 0;
    let mut takes = 0;
    for (path, text) in main_sources() {
        puts += text.matches("PendingEnroll.put(").count();
        takes += text.matches("PendingEnroll.take(").count();
        if !path.ends_with(&format!("/{RULES_KT}")) {
            assert!(
                !text.contains("#enroll="),
                "{path} builds no enrollment URL"
            );
        }
    }
    assert_eq!((puts, takes), (1, 1), "one put and one take");
    for file in ["Store.kt", "Heartbeat.kt"] {
        let text = kotlin_main(file);
        for forbidden in ["PendingEnroll", "PairingTarget", "enroll", ".code"] {
            assert!(
                !text.contains(forbidden),
                "{file} must not name {forbidden}"
            );
        }
    }
    let pending = block(&rules, "object PendingEnroll");
    for needle in [
        "const val TTL_MS = 60_000L",
        "code = value?.takeIf(PairingInput::validCode)",
        "code = null",
        "nowMs - putAt in 0..TTL_MS",
    ] {
        assert!(pending.contains(needle), "PendingEnroll needs {needle}");
    }
    assert_eq!(pending.matches("@Synchronized").count(), 2);

    // The scanned text (it may hold the code) crosses from the scan screen to the pairing screen
    // through process memory: one put, one take, no intent, no extra, a bare result code.
    let mut hand_puts = 0;
    let mut hand_takes = 0;
    for (path, text) in main_sources() {
        let puts = text.matches("ScanHandOff.put(").count();
        let takes = text.matches("ScanHandOff.take(").count();
        hand_puts += puts;
        hand_takes += takes;
        assert!(
            puts == 0 || path.ends_with(&format!("/{SCAN_KT}")),
            "{path} must not fill the hand-off"
        );
        assert!(
            takes == 0 || path.ends_with(&format!("/{LINK_KT}")),
            "{path} must not empty the hand-off"
        );
    }
    assert_eq!((hand_puts, hand_takes), (1, 1), "one hand-off");
    let end = squash(block(&scan, "private fun end(result: Int, text: String?)"));
    assert!(
        end.contains("ScanHandOff.put(text)setResult(result)"),
        "the result intent carries nothing: {end}"
    );
    for forbidden in ["Intent(", "putExtra(", "EXTRA", "startActivity("] {
        assert!(
            !scan.contains(forbidden),
            "{SCAN_KT} must not use {forbidden}"
        );
    }
    let hand_off = block(&rules, "object ScanHandOff");
    assert!(hand_off.contains("fun take(): String? = text.also { text = null }"));
    assert_eq!(hand_off.matches("@Synchronized").count(), 2);
}

/// PPF4, PPF5 and PPF7: the unpaired screen replaces the one-line text. It offers the scan and
/// the typed address; both go through the pure rules and reach `Store` only through the Pair
/// tap of the confirmation. Every text it shows is a `PairingText` constant, and the command
/// `soos-remote phone` is named once, as today's way.
#[test]
fn test_ppf7_unpaired_screen_stores_nothing_and_uses_fixed_texts() {
    let link = kotlin_main(LINK_KT);
    let screen = kotlin_main(SCREEN_KT);
    let scan = kotlin_main(SCAN_KT);
    let rules = kotlin_main(RULES_KT);
    let squashed = squash(&link);
    assert!(squashed
        .contains("if(kept!=null)confirm(kept)elseunpaired(if(link==null)nullelseINVALID_TEXT)"));
    assert!(squashed.contains("PairingScreen.show(this,layout,note,scan,::confirm)"));
    for needle in [
        "resultCode == ScanActivity.RESULT_DENIED -> unpaired(PairingText.CAMERA_DENIED)",
        "resultCode == ScanActivity.RESULT_FAILED -> unpaired(PairingText.CAMERA_FAILED)",
        "resultCode == RESULT_OK -> unpaired(null)",
    ] {
        assert!(link.contains(needle), "{LINK_KT} needs {needle}");
    }
    // One write of the origin in the whole app: the Pair tap.
    let mut writes = 0;
    for (path, text) in main_sources() {
        let count = text.matches(".origin = ").count();
        writes += count;
        if count > 0 {
            assert!(
                path.ends_with(&format!("/{LINK_KT}")),
                "{path} writes the origin"
            );
        }
    }
    assert_eq!(writes, 1, "one write of the stored origin");
    assert!(link.contains("store.origin = next.origin"));

    for needle in [
        "PairingInput.fromTyped(address.text.toString())",
        "message.text = PairingText.ADDRESS_INVALID",
        "onTarget(PairingTarget(origin, null))",
        "InputFilter.LengthFilter(2 * PairingInput.MAX_TYPED)",
        "filterTouchesWhenObscured = true",
        "layout.addView(line(PairingText.STEPS, 18f))",
        "layout.addView(button(PairingText.SCAN, onScan))",
    ] {
        assert!(screen.contains(needle), "{SCREEN_KT} needs {needle}");
    }
    // The two Android files of the group show fixed texts only: no sentence literal of their own.
    for (file, text) in [(SCREEN_KT, &screen), (SCAN_KT, &scan)] {
        for literal in string_literals(text) {
            assert!(
                !literal.contains(' '),
                "{file}: the text `{literal}` belongs to PairingText"
            );
        }
    }
    for (path, text) in main_sources() {
        assert!(
            !text.contains("Scan the QR code shown by soos-remote phone on your PC"),
            "{path}: the one-line unpaired text is gone"
        );
        let named = text.matches("soos-remote").count();
        if path.ends_with(&format!("/{RULES_KT}")) {
            assert_eq!(named, 1, "{path}: the command is named once");
        } else {
            assert_eq!(named, 0, "{path} names no command");
        }
    }
    assert!(rules.contains("(today: run soos-remote phone in a terminal)"));

    let test = read(&format!("{JVM_TESTS}/{JVM_TEST}"));
    for needle in [
        "fun enrollQrGivesTheOriginAndTheCode",
        "fun originQrAndPairLinkQrGiveTheOriginWithoutACode",
        "fun everythingElseIsNotAPairingCode",
        "fun qrTextIsBounded",
        "fun typedAddressAcceptsAHostOrAnHttpsOrigin",
        "fun typedAddressRefusesEverythingElse",
        "fun validCodeMatchesTheWebPattern",
        "fun pendingEnrollIsTakenOnceWithinSixtySeconds",
        "fun stepsAreNumberedAndNameTheCommandOnlyAsTodaysWay",
        "fun sizePickPrefersTheLargestWithinTheCap",
        "fun cropKeepsTheAspectRatio",
        "fun decodesAQrCodeFrame",
        "fun ignoresOtherBarcodesNoiseAndBadSizes",
        "fun copiesTheLumaPlaneRowByRow",
        "fun decodesALightOnDarkQrCodeFrame",
        "fun scanHandOffIsTakenOnce",
    ] {
        assert!(test.contains(needle), "{JVM_TEST} needs {needle}");
    }
    assert!(!test.contains("@Ignore"), "{JVM_TEST} skips no test");
}

/// PPF11: ZXing core is one catalog library with an exact version, used once by the app, and
/// its three artifacts (jar, pom, parent pom) are verified by SHA-256; no other ZXing module
/// and no scanner wrapper library.
#[test]
fn test_ppf11_zxing_core_is_pinned_and_verified() {
    let catalog = read(CATALOG);
    assert_eq!(
        catalog
            .lines()
            .filter(|line| *line == format!("zxing = \"{ZXING_VERSION}\""))
            .count(),
        1,
        "{CATALOG}: zxing = \"{ZXING_VERSION}\""
    );
    assert_eq!(
        catalog
            .lines()
            .filter(|line| {
                *line
                    == "zxing-core = { group = \"com.google.zxing\", name = \"core\", version.ref = \"zxing\" }"
            })
            .count(),
        1,
        "{CATALOG}: the zxing-core library"
    );
    assert_eq!(
        catalog.matches("zxing").count(),
        4,
        "{CATALOG}: nothing else"
    );
    let app = read(APP_GRADLE);
    assert_eq!(app.matches("zxing").count(), 1);
    assert!(app.contains("    implementation(libs.zxing.core)\n"));

    let metadata = read(METADATA);
    let components: Vec<String> = elements(&metadata, "component")
        .into_iter()
        .filter(|(head, _)| attr(head, "group").as_deref() == Some("com.google.zxing"))
        .map(|(head, whole)| {
            format!(
                "{}:{} {}",
                attr(&head, "name").unwrap(),
                attr(&head, "version").unwrap(),
                elements(&whole, "sha256")
                    .iter()
                    .map(|(sha, _)| attr(sha, "value").unwrap())
                    .collect::<Vec<_>>()
                    .join(",")
            )
        })
        .collect();
    assert_eq!(
        components,
        vec![
            format!("core:{ZXING_VERSION} {ZXING_JAR_SHA256},{ZXING_POM_SHA256}"),
            format!("zxing-parent:{ZXING_VERSION} {ZXING_PARENT_POM_SHA256}"),
        ],
        "{METADATA}: exactly the verified ZXing artifacts"
    );
    assert_eq!(
        metadata.matches("zxing").count(),
        4,
        "{METADATA}: nothing else"
    );
    for forbidden in [
        "journeyapps",
        "zxing-android-embedded",
        "android-integration",
        "group=\"androidx.camera\"",
        "group=\"com.google.mlkit\"",
    ] {
        assert!(
            !metadata.contains(forbidden),
            "{METADATA} contains {forbidden}"
        );
    }
}

/// PPF12: the companion guide, the ADR amendment (with the authorized test migrations), the
/// matrix rows, the spec and walkthrough 469.
#[test]
fn test_ppf12_android_docs_adr_matrix_walkthrough() {
    let doc = read(COMPANION_DOC);
    let heading = "\n## 2o. Android app (Trusted Web Activity)\n";
    let section = &doc[doc.find(heading).expect("section 2o")..];
    let section = &section[..section[3..].find("\n## ").map_or(section.len(), |i| i + 3)];
    for needle in [
        "**Scan the QR code**",
        "`android.permission.CAMERA`",
        "pc-name.tailnet-name.ts.net",
        "`com.google.zxing:core`",
        "kept in memory",
        "camera app",
        "GitHub #899",
    ] {
        assert!(
            section.contains(needle),
            "{COMPANION_DOC} §2o needs {needle}"
        );
    }
    let decisions = read(DECISIONS);
    let adr = decisions
        .lines()
        .find(|line| {
            line.starts_with(
                "* **[2026-12-11] Android App as a Trusted Web Activity Shell With a One-QR Install",
            )
        })
        .expect("the TWA ADR");
    let amendment = &adr[adr
        .find("**Amendment 2026-12-22: the app scans the pairing QR code")
        .expect("the #899 amendment")..];
    for needle in [
        "GitHub #899",
        "`android.permission.CAMERA`",
        "`com.google.zxing:core`",
        ZXING_VERSION,
        "`android.hardware.camera2`",
        "`PERMISSIONS`",
        "`LIBRARIES`",
        "`test_atw2_kotlin_sources_are_four_small_files`",
        "`test_atw2_manifest_components_are_the_shell_and_the_heartbeat`",
        "PPF1–PPF12",
        "walkthrough 469",
        "`crates/gui`",
    ] {
        assert!(
            amendment.contains(needle),
            "the ADR amendment needs {needle}"
        );
    }
    let matrix = read(MATRIX);
    for row in 1..=12 {
        assert!(
            matrix.contains(&format!("\n| PPF{row} | ")),
            "{MATRIX} needs row PPF{row}"
        );
    }
    assert!(exists(SPEC), "{SPEC}");
    let walkthrough = read(WALKTHROUGH);
    for needle in ["#899", "ScanActivity", "PendingEnroll", "3.5.4", "PPF"] {
        assert!(walkthrough.contains(needle), "{WALKTHROUGH} needs {needle}");
    }
}

/// PPF14 (GitHub #899 follow-up, owner feedback of 2026-12-23): the scan screen draws a steady
/// viewfinder over the preview, a centred rounded square with the outside dimmed and one short
/// line under it. The square comes from the pure, JVM-tested `ScanGeometry.viewfinder` and is
/// recomputed from the view size at every draw (portrait, landscape, a foldable's resize). It
/// is a guide only: the decoder still reads the whole frame, in both polarities.
#[test]
fn test_ppf14_scan_screen_draws_a_steady_viewfinder_and_decodes_the_whole_frame() {
    let scan = kotlin_main(SCAN_KT);
    let rules = kotlin_main(RULES_KT);
    for needle in [
        "private class ViewfinderView(context: Context) : View(context)",
        "override fun onDraw(canvas: Canvas)",
        "ScanGeometry.viewfinder(width, height)",
        "Path.FillType.EVEN_ODD",
        "canvas.drawRoundRect(",
        "canvas.drawText(PairingText.SCAN_PROMPT,",
        "ScanGeometry.hintSize(",
        "contentDescription = PairingText.SCAN_PROMPT",
        "text = PairingText.SCAN\n",
    ] {
        assert!(scan.contains(needle), "{SCAN_KT} needs {needle}");
    }
    // The preview and the viewfinder share one frame layout of the same size.
    let create = squash(block(&scan, "override fun onCreate("));
    for needle in [
        "valstage=FrameLayout(this)",
        // A trailing comma may close either call.
        "stage.addView(preview,FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT,FrameLayout.LayoutParams.MATCH_PARENT)",
        "stage.addView(ViewfinderView(this),FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT,FrameLayout.LayoutParams.MATCH_PARENT)",
        "layout.addView(stage,LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT,0,1f))",
    ] {
        assert!(create.contains(needle), "onCreate needs {needle}: {create}");
    }
    // Steady: no animation, no timer, no redraw loop.
    let view = code_only(block(&scan, "private class ViewfinderView"));
    for forbidden in [
        "Animator",
        "animate(",
        "Animation",
        "postInvalidate",
        "postDelayed",
        "postOnAnimation",
        "invalidate()",
        "Choreographer",
        "Handler",
    ] {
        assert!(
            !view.contains(forbidden),
            "the viewfinder must not use {forbidden}"
        );
    }
    // A guide only: the frame path never names the viewfinder, and the decoder reads the whole
    // luma plane in both polarities.
    let frame = block(&scan, "private fun onFrame(source: ImageReader)");
    let decode = block(
        &rules,
        "fun decode(luma: ByteArray, width: Int, height: Int): String?",
    );
    for text in [frame, decode, block(&rules, "fun copyLuma(")] {
        for forbidden in ["viewfinder", "Viewfinder", "hintSize", "crop("] {
            assert!(!text.contains(forbidden), "{text} must not use {forbidden}");
        }
    }
    assert!(decode
        .contains("PlanarYUVLuminanceSource(luma, width, height, 0, 0, width, height, false)"));
    assert!(decode.contains("for (image in listOf(source, source.invert()))"));
    // The geometry is pure and bounded.
    let geometry = block(
        &rules,
        "fun viewfinder(viewWidth: Int, viewHeight: Int): Viewfinder?",
    );
    assert!(
        geometry.contains("MAX_VIEW"),
        "the view size is bounded: {geometry}"
    );
    assert!(rules.contains("private const val MAX_VIEW = 16_384"));
    let test = read(&format!("{JVM_TESTS}/{JVM_TEST}"));
    for needle in [
        "fun viewfinderIsACentredSquareOfTwoThirdsOfTheShorterSide",
        "fun hintSizeFitsTheWidthAndTheBandBelowTheSquare",
        "fun scanHintIsOneShortLine",
    ] {
        assert!(test.contains(needle), "{JVM_TEST} needs {needle}");
    }

    // Documents: the owner's hardware check is recorded, the frame has its row, the cap
    // decision is in the ADR, and the walkthrough exists.
    let matrix = read(MATRIX);
    let ppf13 = matrix
        .lines()
        .find(|line| line.starts_with("| PPF13 | "))
        .expect("row PPF13");
    assert!(
        ppf13.contains('✅') && ppf13.contains("2026-12-23") && ppf13.contains("OnePlus Open"),
        "PPF13 records the owner's check: {ppf13}"
    );
    let ppf14 = matrix
        .lines()
        .find(|line| line.starts_with("| PPF14 | "))
        .expect("row PPF14");
    assert!(ppf14
        .contains("test_ppf14_scan_screen_draws_a_steady_viewfinder_and_decodes_the_whole_frame"));
    let decisions = read(DECISIONS);
    let amendment = &decisions[decisions
        .find("**Amendment 2026-12-23: a viewfinder on the scan screen")
        .expect("the viewfinder amendment")..];
    for needle in [
        "`MAX_PAIRING_KOTLIN_LINES`",
        "600",
        "800",
        "PPF14",
        VIEWFINDER_WALKTHROUGH_NUMBER,
    ] {
        assert!(amendment.contains(needle), "the amendment needs {needle}");
    }
    let doc = read(COMPANION_DOC);
    assert!(
        doc.contains("viewfinder"),
        "{COMPANION_DOC} names the viewfinder"
    );
    let walkthrough = read(VIEWFINDER_WALKTHROUGH);
    for needle in [
        "#899",
        "ViewfinderView",
        "ScanGeometry.viewfinder",
        "PPF14",
        "800",
    ] {
        assert!(
            walkthrough.contains(needle),
            "{VIEWFINDER_WALKTHROUGH} needs {needle}"
        );
    }
}
