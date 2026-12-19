//! The opt-in eye-state model of the double blink in setup (GitHub #881; ADR 2026-12-19
//! "Eye-State Model for the Double-Blink Intent Signal", amendment "Setup download"; matrix
//! EMD1 and EMD10).
//!
//! EMD1 runs the real `scripts/download_models.sh --optional-only` on `file://` fixtures (no
//! network): it fetches and verifies only the named opt-in entry, never writes `manifest.toml`
//! and refuses any other file. EMD10 pins the static rules of the setup step: one model id
//! (the compiled one), the official HTTPS prefix, no network tool of its own, no `daemon.toml`
//! write, the phase order, and the documentation. The behaviour of `scripts/setup.sh` itself is
//! covered by the setup harness (`setup_contract`, EMD2-EMD6).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics and indexing"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const ADR_AMENDMENT: &str = "Setup download";
const URL_PREFIX: &str = "https://storage.googleapis.com/mediapipe-models/";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("soos_emd_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

fn sha256_hex(path: &Path) -> String {
    let out = Command::new("sha256sum")
        .arg(path)
        .output()
        .expect("sha256sum");
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .expect("digest")
        .to_string()
}

fn combined(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// The value of `readonly NAME="value"` in a shell script.
fn shell_const(script: &str, name: &str) -> String {
    let prefix = format!("readonly {name}=\"");
    script
        .lines()
        .find_map(|l| l.trim().strip_prefix(&prefix))
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or_else(|| panic!("readonly {name} in setup.sh"))
        .to_string()
}

/// The value of `pub const NAME: &str = "value";` in a Rust source.
fn rust_str_const(source: &str, name: &str) -> String {
    let prefix = format!("pub const {name}: &str = \"");
    source
        .lines()
        .find_map(|l| l.trim().strip_prefix(&prefix))
        .and_then(|rest| rest.strip_suffix("\";"))
        .unwrap_or_else(|| panic!("pub const {name}"))
        .to_string()
}

/// A model table in the manifest schema.
fn table(id: &str, file: &str, sha: &str, size: usize, url: &str) -> String {
    format!(
        "[models.{id}]\nid = \"{id}\"\nfilename = \"{file}\"\nsha256 = \"{sha}\"\n\
         size_bytes = {size}\nlicense = \"Apache-2.0\"\nsource_url = \"{url}\"\n\
         input_shape = [1, 3, 256, 256]\n\n"
    )
}

struct Fixture {
    work: PathBuf,
    main: PathBuf,
    optional: PathBuf,
    target: PathBuf,
}

const BUNDLE: &[u8] = b"eye-state bundle fixture bytes";
const SENTINEL: &str = "# deployed manifest, never written by --optional-only\n";

/// A main manifest (one model, never fetched), an optional file with `eye` (`eye_bytes` as its
/// source, pinned to [`BUNDLE`]) and `other`, and a target directory with a sentinel manifest.
fn fixture(tag: &str, eye_bytes: &[u8], eye_size: usize) -> Fixture {
    let work = scratch(tag);
    let pinned = work.join("pinned.task");
    fs::write(&pinned, BUNDLE).unwrap();
    let sha = sha256_hex(&pinned);
    let src = work.join("src.task");
    fs::write(&src, eye_bytes).unwrap();
    let main = work.join("manifest.toml");
    fs::write(
        &main,
        format!(
            "[manifest]\nversion = \"2.0.0\"\n\n{}",
            table(
                "main_model",
                "main.onnx",
                &sha,
                BUNDLE.len(),
                &format!("file://{}", work.join("main-missing.onnx").display())
            )
        ),
    )
    .unwrap();
    let optional = work.join("optional_models.toml");
    fs::write(
        &optional,
        format!(
            "[manifest]\nversion = \"2.0.0\"\n\n{}{}",
            table(
                "other",
                "other.onnx",
                &sha,
                BUNDLE.len(),
                &format!("file://{}", work.join("other-missing.onnx").display())
            ),
            table(
                "eye",
                "eye.task",
                &sha,
                eye_size,
                &format!("file://{}", src.display())
            )
        ),
    )
    .unwrap();
    let target = work.join("models");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("manifest.toml"), SENTINEL).unwrap();
    Fixture {
        work,
        main,
        optional,
        target,
    }
}

impl Fixture {
    fn run(&self, extra: &[&str]) -> Output {
        Command::new("bash")
            .arg(root().join("scripts/download_models.sh"))
            .arg("--manifest")
            .arg(&self.main)
            .arg("--optional-manifest")
            .arg(&self.optional)
            .arg("--target-dir")
            .arg(&self.target)
            .args(extra)
            .env_remove("SOOS_MODEL_MAX_BYTES")
            .env_remove("SOOS_MODELS_DIR")
            .output()
            .expect("run download_models.sh")
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.target)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn sentinel_kept(&self) -> bool {
        fs::read_to_string(self.target.join("manifest.toml")).unwrap() == SENTINEL
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.work);
    }
}

/// EMD1: `--optional-only <id>` fetches and verifies that opt-in entry only (no main model, no
/// other opt-in entry), installs it 0644, never writes `manifest.toml`, and `--check-only`
/// verifies it in place.
#[test]
fn test_emd1_optional_only_fetches_one_model_and_never_writes_the_manifest() {
    let f = fixture("ok", BUNDLE, BUNDLE.len());
    let out = f.run(&["--optional-only", "eye"]);
    let t = combined(&out);
    assert!(out.status.success(), "{t}");
    assert_eq!(f.names(), ["eye.task", "manifest.toml"], "{t}");
    assert_eq!(fs::read(f.target.join("eye.task")).unwrap(), BUNDLE);
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(f.target.join("eye.task"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o644);
    assert!(f.sentinel_kept(), "manifest.toml is never written: {t}");
    assert!(t.contains("manifest.toml unchanged"), "{t}");

    let check = f.run(&["--check-only", "--optional-only", "eye"]);
    assert!(check.status.success(), "{}", combined(&check));
    fs::write(f.target.join("eye.task"), b"altered").unwrap();
    let check = f.run(&["--check-only", "--optional-only", "eye"]);
    assert!(!check.status.success(), "{}", combined(&check));
    assert!(f.sentinel_kept());
}

/// EMD1: any other file is refused and discarded (wrong bytes, wrong size), an unknown id, an
/// id of the main manifest or a malformed id is refused, and nothing is left behind.
#[test]
fn test_emd1_optional_only_refuses_any_other_file() {
    for (tag, bytes, size, needle) in [
        (
            "hash",
            &b"eye-state bundle fixture BYTES"[..],
            BUNDLE.len(),
            "CHECKSUM MISMATCH",
        ),
        ("size", BUNDLE, BUNDLE.len() + 1, "Size mismatch"),
    ] {
        let f = fixture(tag, bytes, size);
        let out = f.run(&["--optional-only", "eye"]);
        let t = combined(&out);
        assert!(!out.status.success(), "{tag}: {t}");
        assert!(t.contains(needle), "{tag}: {t}");
        assert_eq!(f.names(), ["manifest.toml"], "{tag}: nothing is left");
        assert!(f.sentinel_kept());
    }
    let f = fixture("ids", BUNDLE, BUNDLE.len());
    for id in ["main_model", "missing", "../eye", "eye.task", ""] {
        let out = f.run(&["--optional-only", id]);
        assert!(!out.status.success(), "{id}: {}", combined(&out));
        assert_eq!(f.names(), ["manifest.toml"], "{id}");
        assert!(f.sentinel_kept());
    }
    let out = f.run(&["--optional-only"]);
    assert!(!out.status.success());
}

/// EMD1 (review of GitHub #881): `--require-url-prefix` refuses a source outside the prefix
/// before anything is fetched, takes only an https:// prefix, and needs `--optional-only`.
#[test]
fn test_emd1_required_url_prefix_is_enforced() {
    let f = fixture("prefix", BUNDLE, BUNDLE.len());
    for extra in [
        vec!["--optional-only", "eye", "--require-url-prefix", URL_PREFIX],
        vec![
            "--optional-only",
            "eye",
            "--require-url-prefix",
            "http://example.invalid/",
        ],
        vec![
            "--optional-only",
            "eye",
            "--require-url-prefix",
            "https://a/../b/",
        ],
        vec!["--require-url-prefix", URL_PREFIX],
    ] {
        let out = f.run(&extra);
        assert!(!out.status.success(), "{extra:?}: {}", combined(&out));
        assert_eq!(f.names(), ["manifest.toml"], "{extra:?}");
        assert!(f.sentinel_kept());
    }
    let local = format!("file://{}/", f.work.display());
    let out = f.run(&["--optional-only", "eye", "--require-url-prefix", &local]);
    assert!(
        !out.status.success(),
        "only an https:// prefix: {}",
        combined(&out)
    );
}

/// EMD10: one model id (the compiled `FACE_LANDMARKER_MODEL_ID`, mirrored by `soos-admin`), the
/// official HTTPS prefix of the provenance rule, a pinned table under that prefix.
#[test]
fn test_emd10_one_model_id_and_the_official_https_prefix() {
    let setup = read("scripts/setup.sh");
    let id = shell_const(&setup, "EYE_MODEL_ID");
    assert_eq!(
        id,
        rust_str_const(
            &read("crates/inference-ort/src/eye_state_model.rs"),
            "FACE_LANDMARKER_MODEL_ID"
        )
    );
    assert_eq!(
        id,
        rust_str_const(
            &read("crates/admin-cli/src/presence_intent.rs"),
            "EYE_STATE_MODEL_ID"
        )
    );
    assert_eq!(shell_const(&setup, "EYE_MODEL_URL_PREFIX"), URL_PREFIX);
    assert!(
        read("tests/invariants/src/onnx_provenance_contract.rs")
            .contains(&format!("\"{URL_PREFIX}\"")),
        "the prefix is an official publisher of the provenance rule (OGP4)"
    );
    let optional = read("models/optional_models.toml");
    let start = optional
        .find(&format!("[models.{id}]"))
        .expect("opt-in table");
    let body = &optional[start..];
    let url = body
        .lines()
        .find_map(|l| l.strip_prefix("source_url = \""))
        .and_then(|r| r.strip_suffix('"'))
        .expect("source_url");
    assert!(url.starts_with(URL_PREFIX) && !url.contains(".."), "{url}");
    assert!(body.contains("\nsize_bytes = ") && body.contains("\nsha256 = \""));
    assert!(
        !read("models/manifest.toml").contains(&format!("[models.{id}]")),
        "the shipped manifest still never attests the opt-in model"
    );
}

/// The eye model section of `setup.sh`.
fn eye_section(setup: &str) -> &str {
    let start = setup
        .find("# --- Optional eye-state model of the double blink")
        .expect("eye model section");
    let rest = &setup[start..];
    let end = rest.find("# --- Security key unlock").expect("section end");
    &rest[..end]
}

/// EMD10: the step has no network tool of its own (only `download_models.sh`), never writes
/// `daemon.toml`, journals before it changes anything, runs after the key unlock step and
/// before the daemon check of a full run and inside `--only-phase presence`, and is bounded.
#[test]
fn test_emd10_setup_step_rules() {
    let setup = read("scripts/setup.sh");
    let section = eye_section(&setup);
    let code: Vec<&str> = section
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect();
    let code = code.join("\n");
    for banned in [
        "curl",
        "wget",
        "\"${ADMIN_BIN}\"",
        "--check-config",
        "eval ",
        "> \"${DAEMON_TOML}",
    ] {
        assert!(
            !code.contains(banned),
            "the eye model step never uses `{banned}`"
        );
    }
    assert!(code.contains("\"${SCRIPT_DIR}/download_models.sh\" \"${fetch[@]}\""));
    assert!(code.contains("--optional-only \"${EYE_MODEL_ID}\""));
    assert!(code.contains("--require-url-prefix \"${EYE_MODEL_URL_PREFIX}\""));
    assert!(code.contains("run_bounded \"${EYE_MODEL_DOWNLOAD_TIMEOUT_S}\""));
    let journal = code
        .find("JOURNAL+=(eye_model_changed)")
        .expect("journaled");
    let fetch = code.find("download_models.sh\" \"${fetch[@]}\"").unwrap();
    let replace = code.rfind("mv -f -- \"${tmp}\" \"${manifest}\"").unwrap();
    let verify = code
        .find("--manifest \"${tmp}\"")
        .expect("candidate verified");
    assert!(journal < fetch && fetch < verify && verify < replace);
    assert!(setup.contains("            eye_model_changed)\n                eye_model_restore\n"));
    for line in [
        "readonly EYE_MODEL_DOWNLOAD_TIMEOUT_S=960",
        "readonly EYE_MODEL_MAX_MANIFEST_BYTES=65536",
        "readonly EYE_MODEL_MAX_TABLE_LINES=128",
    ] {
        assert!(setup.lines().any(|l| l.trim() == line), "{line}");
    }

    let full = setup
        .split("run_system_phase() {")
        .nth(1)
        .expect("run_system_phase");
    let key = full.find("phase_key_unlock || fail_and_rollback").unwrap();
    let eye = full
        .find("phase_eye_model || fail_and_rollback \"eye model\"")
        .unwrap();
    let verify = full.find("if ! phase_verify; then").unwrap();
    assert!(key < eye && eye < verify);
    let only = setup
        .split("run_root_phase_only() {")
        .nth(1)
        .and_then(|s| s.split("\n}\n").next())
        .expect("run_root_phase_only");
    assert!(only.contains(
        "            phase_key_unlock || fail_and_rollback \"key unlock\"\n            phase_eye_model || fail_and_rollback \"eye model\"\n"
    ));
}

/// EMD10: the documentation, the ADR amendment, the matrix rows and the walkthrough.
#[test]
fn test_emd10_documentation_and_traceability() {
    let daemon = read("Docs/DAEMON.md");
    let section = daemon
        .split("### 6.5 Double-Blink Intent Gesture")
        .nth(1)
        .expect("DAEMON.md section 6.5");
    for needle in [
        "./scripts/setup.sh --eye-model on",
        "--optional-only",
        "managed block",
    ] {
        assert!(section.contains(needle), "DAEMON.md 6.5 names `{needle}`");
    }
    assert!(!section.contains("Neither `scripts/setup.sh` nor `soos-admin` downloads it yet"));
    for (rel, needle) in [
        ("Docs/SETUP_TUI_CRATE.md", "eye_model"),
        ("Docs/PACKAGING_AND_PROVISIONING.md", "--eye-model"),
        (
            "models/optional_models.toml",
            "scripts/setup.sh --eye-model on",
        ),
    ] {
        assert!(read(rel).contains(needle), "{rel} names `{needle}`");
    }
    let adr = read("AI/DECISIONS.md");
    assert!(
        adr.contains("Eye-State Model for the Double-Blink Intent Signal")
            && adr.contains(&format!("Amendment \"{ADR_AMENDMENT}\"")),
        "the ADR carries the amendment"
    );
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for n in 1..=12 {
        assert!(matrix.contains(&format!("| EMD{n} |")), "matrix row EMD{n}");
    }
    assert!(root()
        .join("AI/walkthroughs/456_setup_eye_model_download.md")
        .is_file());
}
