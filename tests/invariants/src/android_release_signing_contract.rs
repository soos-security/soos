//! CI signing of the release APK (GitHub #735, owner decision of 2026-12-13 amending decision 2
//! of the ADR "[2026-12-11] Android App as a Trusted Web Activity Shell With a One-QR Install";
//! matrix ATW10–ATW12; walkthroughs 433 and 467).
//!
//! The `android-apk` job of `.github/workflows/release.yml` runs only on the owner's pushed `v*`
//! tag, builds the reproducible release APK of the verified commit exactly like
//! `.github/workflows/android.yml`, signs it with the release key of four environment secrets,
//! fails closed unless the signer certificate equals `BUILT_IN_ANDROID_CERT_FINGERPRINT`, and
//! attaches `soos-android.apk` and its `.sha256` to the draft. Without the secrets it skips with a
//! notice and attaches nothing.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contract tests utilize direct assertions, panics, and indexing"
)]

use std::fs;
use std::process::Command;

use crate::remote_companion_contract::{exists, read, workspace_root};

const RELEASE_WORKFLOW: &str = ".github/workflows/release.yml";
const ANDROID_WORKFLOW: &str = ".github/workflows/android.yml";
const FINGERPRINT_SCRIPT: &str = "scripts/android_release_fingerprint.sh";
const JOB: &str = "android-apk";
const SECRET_REF: &str = "${{ secrets.";
const PRESENT: &str = "if: steps.secrets.outputs.present == 'true'";
const SECRETS: [&str; 4] = [
    "SOOS_ANDROID_KEYSTORE_B64",
    "SOOS_ANDROID_KEYSTORE_PASSWORD",
    "SOOS_ANDROID_KEY_ALIAS",
    "SOOS_ANDROID_KEY_PASSWORD",
];

/// The text of one job of a workflow: from its `  <id>:` line under `jobs:` to the next job.
fn job(text: &str, id: &str) -> String {
    let jobs = text.split("\njobs:\n").nth(1).expect("jobs:");
    let mut out = Vec::new();
    let mut inside = false;
    for line in jobs.lines() {
        let is_key = line.len() > 3
            && line.starts_with("  ")
            && !line.starts_with("   ")
            && line.ends_with(':')
            && !line.trim_start().starts_with('#');
        if is_key {
            inside = line == format!("  {id}:");
        }
        if inside {
            out.push(line);
        }
    }
    assert!(!out.is_empty(), "job {id}");
    out.join("\n")
}

/// The steps of a job, each from its `      - ` line to the next one.
fn steps(job: &str) -> Vec<String> {
    let body = &job[job.find("\n    steps:\n").expect("steps:")..];
    body.split("\n      - ")
        .skip(1)
        .map(|s| format!("- {s}"))
        .collect()
}

fn step<'a>(steps: &'a [String], name: &str) -> (usize, &'a String) {
    steps
        .iter()
        .enumerate()
        .find(|(_, s)| s.contains(&format!("name: {name}")))
        .unwrap_or_else(|| panic!("step {name}"))
}

fn apk_job() -> String {
    job(&read(RELEASE_WORKFLOW), JOB)
}

/// ATW10: the job runs only on the owner's pushed `v*` tag, after the verified draft, in the
/// protected environment, and the workflow keeps its tag-only trigger (no pull request).
#[test]
fn test_atw10_apk_job_runs_only_on_the_owner_tag_push() {
    let wf = read(RELEASE_WORKFLOW);
    assert!(
        wf.contains("on:\n  push:\n    tags:\n      - \"v*\"\n\npermissions:"),
        "release.yml triggers only on pushed v* tags"
    );
    for forbidden in [
        "pull_request",
        "pull_request_target",
        "workflow_dispatch",
        "workflow_run",
        "workflow_call",
        "schedule:",
        "branches:",
    ] {
        assert!(
            !wf.contains(forbidden),
            "release.yml must not use {forbidden}"
        );
    }
    let j = apk_job();
    assert!(j.contains("name: \"Release: signed Android APK\""));
    assert!(
        j.contains("needs: [verify, draft]"),
        "after the verified draft"
    );
    assert!(
        j.contains(
            "if: github.repository == 'soos-security/soos' && github.event_name == 'push' \
             && startsWith(github.ref, 'refs/tags/v')"
        ),
        "the owner's repository and its tag push only: {j}"
    );
    assert!(j.contains("environment: release"));
    assert!(j.contains("    permissions:\n      contents: write\n"));
    assert!(
        j.contains("runs-on: ubuntu-24.04"),
        "the Android SDK image of android.yml"
    );
}

/// ATW10: every action is pinned by a full commit SHA, the checkout keeps no token and is the
/// verified commit, and the APK is built exactly like `android.yml` (same pinned JDK and SDK
/// packages, the `ci` build then the clean `release` rebuild with the same SHA-256).
#[test]
fn test_atw10_apk_job_pins_actions_and_builds_like_the_android_workflow() {
    let j = apk_job();
    for line in j.lines().filter(|l| l.contains("uses:")) {
        let sha: String = line
            .split('@')
            .nth(1)
            .unwrap_or("")
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .collect();
        assert_eq!(sha.len(), 40, "action pinned by full SHA: {line}");
    }
    assert_eq!(
        j.matches("uses: actions/checkout@").count(),
        j.matches("persist-credentials: false").count()
    );
    assert!(j.contains("ref: ${{ github.sha }}"));
    assert!(
        j.contains("VERIFIED_COMMIT: ${{ needs.verify.outputs.commit }}")
            && j.contains("\"$(git rev-parse HEAD)\" != \"$VERIFIED_COMMIT\""),
        "the job refuses another commit than the verified one"
    );
    let android = job(&read(ANDROID_WORKFLOW), "android-release");
    for needle in [
        "uses: actions/setup-java@",
        "java-version: ",
        "--licenses > /dev/null",
        "--install \"platforms;",
        "run: ./scripts/android_build.sh ci",
    ] {
        let line = android
            .lines()
            .find(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("android.yml: {needle}"));
        assert!(
            j.lines().any(|l| l.trim() == line.trim()),
            "the release job builds like android.yml: {line}"
        );
    }
    let first = j.find("run: ./scripts/android_build.sh ci").unwrap();
    let guard = j
        .find("test -n \"$APK_SHA256\"")
        .expect("empty hash refused");
    let second = j
        .find("./scripts/android_build.sh release \"$APK_SHA256\"")
        .expect("clean rebuild compared with the first hash");
    assert!(first < guard && guard < second);
    assert!(j.contains("APK_SHA256: ${{ steps.build.outputs.apk_sha256 }}"));
}

/// ATW10: missing secrets skip the APK with a notice; the check never fails the job, and every
/// later step except the always() cleanup runs only when the four secrets are present.
#[test]
fn test_atw10_missing_secrets_skip_the_apk_with_a_notice() {
    let s = steps(&apk_job());
    let (first, check) = (0, &s[0]);
    assert!(
        check.contains("name: Check that the Android signing secrets are set")
            && check.contains("id: secrets"),
        "the secret check is the first step: {check}"
    );
    for name in SECRETS {
        assert!(
            check.contains(&format!("${{{{ secrets.{name} }}}}")),
            "{name}"
        );
    }
    assert!(check.contains("::notice::") && check.contains("present=false"));
    assert!(check.contains("present=true"));
    assert!(!check.contains("exit 1") && !check.contains("::error::"));
    for (i, st) in s.iter().enumerate().skip(first + 1) {
        let cleanup = st.contains("name: Remove the keystore");
        assert!(
            st.contains(PRESENT) != cleanup,
            "step {i} must be gated on the secrets (cleanup excepted): {st}"
        );
    }
}

/// ATW10: the keystore is decoded only into `$RUNNER_TEMP` with mode 0600 and removed in an
/// `always()` step after signing.
#[test]
fn test_atw10_keystore_lives_in_runner_temp_and_is_removed_always() {
    let s = steps(&apk_job());
    let (sign_at, sign) = step(
        &s,
        "Sign the APK and check its certificate against the built-in fingerprint",
    );
    assert!(sign.contains("keystore=\"$RUNNER_TEMP/soos-android.jks\""));
    assert!(
        sign.contains("(umask 077 && printf '%s' \"$KEYSTORE_B64\" | base64 -d > \"$keystore\")")
    );
    assert!(sign.contains("chmod 0600 \"$keystore\""));
    let (clean_at, clean) = step(&s, "Remove the keystore");
    assert!(clean.contains("if: always()"));
    assert!(clean.contains("rm -f \"$RUNNER_TEMP/soos-android.jks\""));
    assert!(sign_at < clean_at, "the cleanup follows the signing step");
    // The keystore path never appears anywhere else (no copy, upload or cache).
    let j = apk_job();
    assert_eq!(j.matches("soos-android.jks").count(), 2, "{j}");
    for forbidden in [
        "upload-artifact",
        "actions/cache",
        "--clobber",
        "gh release edit",
    ] {
        assert!(!j.contains(forbidden), "{forbidden}");
    }
}

/// ATW10: the signer certificate is compared with the pinned built-in fingerprint (read by the
/// script, failing closed on the placeholder) before anything is attached; only the signed
/// `soos-android.apk` and its `.sha256` are attached, never the unsigned or a debug APK.
#[test]
fn test_atw10_fingerprint_is_checked_before_the_upload() {
    let s = steps(&apk_job());
    let (fp_at, fp) = step(&s, "Read the built-in Android certificate fingerprint");
    assert!(fp.contains("fingerprint=\"$(scripts/android_release_fingerprint.sh)\""));
    assert!(fp.contains("id: fingerprint"));
    let (build_at, _) = step(
        &s,
        "Unit tests, lint, release APK and its checks (permissions, not debuggable, version)",
    );
    assert!(fp_at < build_at, "the placeholder fails before any build");
    let (sign_at, sign) = step(
        &s,
        "Sign the APK and check its certificate against the built-in fingerprint",
    );
    assert!(sign.contains("EXPECTED_FINGERPRINT: ${{ steps.fingerprint.outputs.sha256 }}"));
    assert!(sign.contains("[[ \"$EXPECTED_FINGERPRINT\" =~ ^[0-9a-f]{64}$ ]]"));
    assert!(
        sign.contains("[[ \"$(sha256sum \"$unsigned\" | cut -d' ' -f1)\" == \"$APK_SHA256\" ]]"),
        "only the reproducible APK is signed"
    );
    let verify = sign
        .find("verify --print-certs \"$signed\"")
        .expect("apksigner verify");
    let compare = sign
        .find("\"$digests\" != \"$EXPECTED_FINGERPRINT\"")
        .expect("digest comparison");
    let refuse = sign[compare..].find("exit 1").expect("fail closed") + compare;
    assert!(verify < compare && compare < refuse);
    assert!(
        sign.contains("grep -c . <<< \"$digests\")\" != 1"),
        "exactly one signer"
    );
    let (tag_at, _) = step(&s, "Check that the tag was not replaced since verification");
    let (up_at, up) = step(
        &s,
        "Attach soos-android.apk and its SHA-256 to the draft release",
    );
    assert!(
        sign_at < tag_at && tag_at < up_at,
        "fingerprint check, tag check, then upload"
    );
    assert!(up.contains(
        "gh release upload \"$TAG\" soos-android.apk soos-android.apk.sha256 --repo \"$GITHUB_REPOSITORY\""
    ));
    assert!(up.contains("sha256sum soos-android.apk > soos-android.apk.sha256"));
    assert!(up.contains("GH_TOKEN: ${{ github.token }}"));
    let j = apk_job();
    assert_eq!(j.matches("gh release upload").count(), 1);
    assert_eq!(
        j.matches("GH_TOKEN:").count(),
        1,
        "the token reaches the upload step only"
    );
    for forbidden in ["assembledebug", "app-debug", "debug.apk", "/apk/debug"] {
        assert!(!j.to_ascii_lowercase().contains(forbidden), "{forbidden}");
    }
}

/// ATW10: no secret is echoed: secrets enter only through `env:` of the check and signing steps,
/// passwords reach `apksigner` through its environment, and no line prints a secret variable.
#[test]
fn test_atw10_no_secret_is_echoed() {
    let wf = read(RELEASE_WORKFLOW);
    let j = apk_job();
    // Secrets appear only in the android-apk job, only the four names, only in env: lines.
    assert_eq!(
        wf.matches(SECRET_REF).count(),
        j.matches(SECRET_REF).count()
    );
    assert_eq!(
        j.matches(SECRET_REF).count(),
        8,
        "four secrets in two steps"
    );
    for line in j.lines().filter(|l| l.contains(SECRET_REF)) {
        let t = line.trim();
        assert!(
            SECRETS
                .iter()
                .any(|n| t.ends_with(&format!(": ${{{{ secrets.{n} }}}}"))),
            "a secret only as an env value: {line}"
        );
    }
    let s = steps(&j);
    for st in &s {
        let check = st.contains("id: secrets");
        let sign = st.contains("name: Sign the APK");
        assert_eq!(
            st.contains(SECRET_REF),
            check || sign,
            "only the check and signing steps receive secrets: {st}"
        );
    }
    let (_, sign) = step(
        &s,
        "Sign the APK and check its certificate against the built-in fingerprint",
    );
    assert!(sign.contains("--ks-pass env:KS_PASS --key-pass env:KEY_PASS"));
    for forbidden in [
        "pass:",
        "--ks-pass \"$",
        "--key-pass \"$",
        "set -x",
        "xtrace",
    ] {
        assert!(!j.contains(forbidden), "{forbidden}");
    }
    for line in j.lines() {
        let t = line.trim_start();
        let prints = t.starts_with("echo ")
            || t.starts_with("printf ")
            || t.starts_with("cat ")
            || t.starts_with("(umask");
        if !prints {
            continue;
        }
        for var in [
            "$KEYSTORE_B64",
            "$KS_PASS",
            "$KEY_PASS",
            "$KEY_ALIAS",
            "$keystore",
        ] {
            if line.contains(var) {
                assert_eq!(
                    t, "(umask 077 && printf '%s' \"$KEYSTORE_B64\" | base64 -d > \"$keystore\")",
                    "a secret is only ever piped into base64 -d: {line}"
                );
            }
        }
    }
}

fn fingerprint_script(lib: &str) -> std::process::Output {
    let dir = workspace_root()
        .join("target")
        .join("android_release_signing_contract")
        .join(format!("{}_{}", std::process::id(), lib.len()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("lib.rs");
    fs::write(&file, lib).unwrap();
    let out = Command::new("bash")
        .arg(workspace_root().join(FINGERPRINT_SCRIPT))
        .arg(&file)
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
    out
}

const DECL: &str = "pub const BUILT_IN_ANDROID_CERT_FINGERPRINT: [u8; 32] = ";

fn byte_list(bytes: &[&str]) -> String {
    let mut s = format!("//! x\n{DECL}[\n");
    for chunk in bytes.chunks(8) {
        s.push_str(&format!("    {},\n", chunk.join(", ")));
    }
    s.push_str("];\n");
    s
}

/// ATW11: the fingerprint script prints the pinned digest as 64 lower-case hex digits, fails
/// closed (exit 1) on the all-zero placeholder and refuses anything else (exit 2).
#[test]
fn test_atw11_fingerprint_script_prints_the_pin_and_refuses_the_placeholder() {
    let mut bytes: Vec<String> = (0..32).map(|i| format!("0x{:02X}", i * 7 % 256)).collect();
    bytes[0] = "0xAB".into();
    let refs: Vec<&str> = bytes.iter().map(String::as_str).collect();
    let out = fingerprint_script(&byte_list(&refs));
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let expected: String = bytes.iter().map(|b| b[2..].to_ascii_lowercase()).collect();
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("{expected}\n")
    );

    let placeholder = fingerprint_script(&format!("{DECL}[0; 32];\n"));
    assert_eq!(placeholder.status.code(), Some(1), "{placeholder:?}");
    assert!(placeholder.stdout.is_empty());
    let zeros = fingerprint_script(&byte_list(&["0x00"; 32]));
    assert_eq!(zeros.status.code(), Some(1), "{zeros:?}");

    for bad in [
        byte_list(&refs[..31]),
        format!("{DECL}[0; 32];\n{DECL}[0; 32];\n"),
        "pub const OTHER: u8 = 0;\n".to_string(),
        byte_list(&[&["0xGG"][..], &refs[1..]].concat()),
    ] {
        let out = fingerprint_script(&bad);
        assert_eq!(out.status.code(), Some(2), "{bad}: {out:?}");
        assert!(out.stdout.is_empty());
    }
    // The real constant is always readable: pinned (0) or still the placeholder (1).
    let real = Command::new("bash")
        .arg(workspace_root().join(FINGERPRINT_SCRIPT))
        .output()
        .unwrap();
    assert!(matches!(real.status.code(), Some(0 | 1)), "{real:?}");
    let script: String = read(FINGERPRINT_SCRIPT)
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    for forbidden in ["keytool", "apksigner", "secrets", ".jks"] {
        assert!(
            !script.contains(forbidden),
            "the script never reads a key: {forbidden}"
        );
    }
}

/// SHA-256 of the owner's release signing certificate (owner decision of 2026-12-22 on #735).
const OWNER_RELEASE_CERT_SHA256: &str =
    "c6f055c6fb07ae6c043d19ea5396d5e7a3898b4a59a32b1cc2226ee254e80f1d";

/// ATW12 (owner decision of 2026-12-22 on #735): the fingerprint script reads the real checkout
/// as pinned to the owner's release key (exit 0, the 64 hex digits CI compares with the signer).
#[test]
fn test_atw12_fingerprint_script_prints_the_owner_release_key() {
    let real = Command::new("bash")
        .arg(workspace_root().join(FINGERPRINT_SCRIPT))
        .output()
        .unwrap();
    assert_eq!(real.status.code(), Some(0), "{real:?}");
    assert_eq!(
        String::from_utf8(real.stdout).unwrap(),
        format!("{OWNER_RELEASE_CERT_SHA256}\n")
    );
}

/// ATW12: the owner guide, the ADR amendment, the matrix row and walkthrough 467 record that the
/// release key is pinned; no document still calls the constant a placeholder pending the owner.
#[test]
fn test_atw12_pinned_key_is_documented() {
    let doc = read("Docs/RELEASING.md");
    let section = &doc[doc
        .find("### 2.7 Android app APK (signed by CI)")
        .expect("RELEASING.md section 2.7")..];
    let section = &section[..section.find("\n## ").unwrap_or(section.len())];
    assert!(
        section.contains(OWNER_RELEASE_CERT_SHA256),
        "RELEASING.md §2.7 names the pinned fingerprint"
    );
    assert!(
        !section.contains("Until the owner pins the key"),
        "RELEASING.md §2.7 no longer calls the constant a placeholder"
    );
    let checklist = &doc[doc.find("## 3. Owner-only Checklist").unwrap()..];
    let item = checklist
        .lines()
        .find(|l| l.starts_with("| 8 |"))
        .expect("owner checklist item 8");
    assert!(
        item.contains("2026-12-22") && !item.contains("until then the constant is an all-zero"),
        "{item}"
    );
    let adr = read("AI/DECISIONS.md");
    let line = adr
        .lines()
        .find(|l| {
            l.starts_with(
                "* **[2026-12-11] Android App as a Trusted Web Activity Shell With a One-QR Install",
            )
        })
        .unwrap();
    for needle in ["2026-12-22", OWNER_RELEASE_CERT_SHA256, "ATW12"] {
        assert!(line.contains(needle), "the ADR amendment needs {needle}");
    }
    assert!(read("AI/VERIFICATION_MATRIX.md").contains("| ATW12 |"));
    assert!(exists("AI/walkthroughs/467_android_release_fingerprint.md"));
    for page in [
        "Docs/REMOTE_COMPANION.md",
        "Docs/PACKAGING_AND_PROVISIONING.md",
    ] {
        let text = read(page);
        assert!(
            !text.contains("Until the owner sets the built-in fingerprint"),
            "{page} no longer calls the fingerprint pending"
        );
    }
    let lib = read("crates/remote/src/lib.rs");
    assert!(!lib.contains("OWNER DECISION PENDING"));
}

/// ATW11: the owner guide gives the one-time steps (key, four environment secrets, backup) and
/// what to do when the key does not match the built-in fingerprint; the ADR, the matrix and
/// walkthrough 433 record the decision.
#[test]
fn test_atw11_owner_guide_adr_matrix_and_walkthrough() {
    let doc = read("Docs/RELEASING.md");
    let section = &doc[doc
        .find("### 2.7 Android app APK (signed by CI)")
        .expect("RELEASING.md section 2.7")..];
    let section = &section[..section.find("\n## ").unwrap_or(section.len())];
    for needle in [
        "keytool -genkeypair",
        "base64 -w0 ~/soos-android.jks | gh secret set SOOS_ANDROID_KEYSTORE_B64 --env release",
        "gh secret set SOOS_ANDROID_KEYSTORE_PASSWORD --env release",
        "gh secret set SOOS_ANDROID_KEY_ALIAS --env release",
        "gh secret set SOOS_ANDROID_KEY_PASSWORD --env release",
        "scripts/android_release_fingerprint.sh",
        "backup",
        "reuse",
        "separate pull request",
        "soos-android.apk.sha256",
        "Release: signed Android APK",
        "never printed",
        "no APK",
    ] {
        assert!(section.contains(needle), "RELEASING.md §2.7 needs {needle}");
    }
    let adr = read("AI/DECISIONS.md");
    let line = adr
        .lines()
        .find(|l| {
            l.starts_with(
                "* **[2026-12-11] Android App as a Trusted Web Activity Shell With a One-QR Install",
            )
        })
        .unwrap();
    for needle in [
        "2026-12-13",
        "CI signs the release APK",
        "android-apk",
        "ATW10",
    ] {
        assert!(line.contains(needle), "the ADR amendment needs {needle}");
    }
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in ["| ATW10 |", "| ATW11 |"] {
        assert!(matrix.contains(row), "matrix row {row}");
    }
    assert!(exists("AI/walkthroughs/433_android_ci_release_signing.md"));
    let ci = read("Docs/CI_CD_AND_SECURITY.md");
    assert!(
        ci.contains("android-apk"),
        "the CI page names the signing job"
    );
}
