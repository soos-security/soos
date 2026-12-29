//! Opt-in TPM2 sealing of the store keys (security review 2026-11-10 batch 17 part B, GitHub
//! #501; spec AI/architect_spec_key_sealing.md; rows KSL15-KSL17): static checks of the
//! `systemd-creds` adapter, the sealed-first key loads, the unit, purge and scan lists, the
//! documentation and the ADR.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::remote_companion_contract::{read, workspace_root};

/// Body of the Rust function `name` in `src` (from its signature to the next top-level `}`).
fn fn_body<'a>(src: &'a str, name: &str) -> &'a str {
    let start = src
        .find(&format!("fn {name}("))
        .unwrap_or_else(|| panic!("fn {name} not found"));
    let rest = &src[start..];
    let end = rest
        .find("\n}\n")
        .map_or(rest.len(), |i| i.saturating_add(3));
    &rest[..end]
}

#[test]
fn test_ksl15_adapter_is_bounded_and_every_key_holder_loads_the_sealed_key_first() {
    let sealing = read("crates/biometric-store/src/sealing.rs");
    for needle in [
        "\"--with-key=host+tpm2\"",
        "\"--tpm2-pcrs=\"",
        "\"/usr/bin/systemd-creds\"",
        "\"/usr/bin/systemd-analyze\"",
        ".env_clear()",
        "Stdio::null()",
        ".take(limit)",
        "child.kill()",
        "Zeroizing",
        "tpm2-pcr-public-key.pem",
    ] {
        assert!(sealing.contains(needle), "sealing.rs: {needle}");
    }
    assert!(
        !sealing.contains("unsafe"),
        "no unsafe in the sealing module"
    );
    assert!(
        !sealing.contains("\"sh\"") && !sealing.contains("\"-c\""),
        "systemd-creds is run with argv only, never through a shell"
    );
    assert!(
        !sealing.contains("log::") && !sealing.contains("tracing::"),
        "the sealing module logs nothing"
    );
    assert!(
        read("crates/biometric-store/src/lib.rs").contains("#![forbid(unsafe_code)]"),
        "the business crate keeps forbid(unsafe_code)"
    );

    // Daemon: the sealed key first, then the unchanged part A literals (KPR17, SORT-S4).
    let pipeline = read("crates/daemon/src/pipeline.rs");
    let init = fn_body(&pipeline, "initialize_pipeline");
    assert_eq!(
        init.matches("unseal_key_if_sealed(").count(),
        2,
        "the master key and the evidence key are both read sealed-first"
    );
    let sealed = init.find("unseal_key_if_sealed(").unwrap();
    let guard = init.find("refuse_mint_over_data(").unwrap();
    let lock = init.find("acquire_daemon_key_lock(").unwrap();
    assert!(
        lock < sealed && sealed < guard,
        "lock, sealed key, then the plain guard"
    );

    let service = read("crates/enrollment-cli/src/service.rs");
    for name in ["open_store_for_write", "build_full_service_with_notes"] {
        let body = fn_body(&service, name);
        assert!(
            body.contains("sealed_store_key("),
            "{name} reads a sealed key before the plain path"
        );
    }
    let gui = read("crates/gui/src/store_mode.rs");
    assert!(fn_body(&gui, "resolve_gui_store").contains("unseal_key_if_sealed("));

    let keys = read("crates/biometric-store/src/keys.rs");
    assert!(
        fn_body(&keys, "rotation_pending").contains("sealed_key_path("),
        "a staged credential is an unfinished rotation"
    );

    let unit = read("packaging/soos-daemon.service");
    assert!(unit.contains("\nDeviceAllow=/dev/tpmrm0 rw\n"));
    assert!(
        !unit.contains("DeviceAllow=/dev/tpm0"),
        "never the raw TPM node"
    );
    assert!(
        !unit.contains("\nLoadCredentialEncrypted="),
        "the ADR chose the bounded child over LoadCredentialEncrypted="
    );
    assert!(
        unit.contains("-/run/systemd/io.systemd.Credentials"),
        "the credentials varlink socket stays inaccessible"
    );
}

#[test]
fn test_ksl16_purge_hints_and_scans_cover_sealed_keys() {
    let uninstall = read("scripts/uninstall.sh");
    let destroy = uninstall
        .find("destroy_keys() {")
        .expect("destroy_keys in uninstall.sh");
    let body = &uninstall[destroy..destroy + uninstall[destroy..].find("\n}\n").unwrap()];
    let postrm = read("packaging/debian/postrm");
    for name in [
        "master.key.cred",
        "evidence.key.cred",
        "master.key.cred.next",
        "evidence.key.cred.next",
        "master.key.unseal.tmp",
        "evidence.key.unseal.tmp",
    ] {
        assert!(
            body.contains(name),
            "uninstall --purge-data destroys {name}"
        );
        assert!(postrm.contains(name), "dpkg --purge destroys {name}");
    }
    for hint in ["packaging/rpm/soos.spec", "packaging/arch/soos.install"] {
        assert!(
            read(hint).contains("*.key.cred"),
            "{hint} names the sealed keys"
        );
    }
    let scan = read("scripts/secret_scan.sh");
    for pattern in ["*.key.cred", "*.key.cred.next", "*.key.unseal.tmp"] {
        assert!(scan.contains(pattern), "secret_scan.sh flags {pattern}");
    }
}

#[test]
fn test_ksl17_docs_warn_about_tpm_clear_and_the_adr_records_the_mechanism() {
    for doc in [
        "Docs/BIOMETRIC_STORE_CRATE.md",
        "Docs/EVIDENCE_STORE_CRATE.md",
        "Docs/PACKAGING_AND_PROVISIONING.md",
        "Docs/ENROLLMENT_CLI.md",
    ] {
        let text = read(doc);
        assert!(
            text.contains("keys seal --tpm2"),
            "{doc} documents the opt-in"
        );
        assert!(
            text.contains("TPM2 clear"),
            "{doc} carries the TPM-clear data-loss warning"
        );
        assert!(text.contains("mainboard"), "{doc}");
    }
    let packaging = read("Docs/PACKAGING_AND_PROVISIONING.md");
    assert!(packaging.contains("LoadCredentialEncrypted="));
    assert!(packaging.contains("DeviceAllow=/dev/tpmrm0 rw"));

    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| l.contains("Opt-in TPM2 Sealing of the Store Keys") && l.contains("#501"))
        .expect("ADR for batch 17 part B");
    for needle in [
        "host+tpm2",
        "no PCR binding",
        "LoadCredentialEncrypted=",
        "DeviceAllow=/dev/tpmrm0 rw",
        "RotationKeyCustody",
        "TPM2 clear",
        "KeySealIncomplete",
        "owner-approved test amendment",
        "systemd-analyze has-tpm2",
    ] {
        assert!(adr.contains(needle), "ADR mentions {needle}");
    }

    let vision = read("Docs/VISION_CRATE.md");
    assert!(
        vision.contains("perfectly uniform frame") && vision.contains("CRR23"),
        "the CRR23 exception is stated next to the content-modality rule"
    );
}

/// Scratch directory of one key provisioning case, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("soos_ksl_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("biometrics")).unwrap();
        Self(dir)
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }

    /// Runs the real helper on this directory; returns (success, stdout, stderr).
    fn provision(&self) -> (bool, String, String) {
        let helper = workspace_root().join("scripts/provision_master_key.sh");
        let out = Command::new("sh")
            .arg(helper)
            .arg("--state-dir")
            .arg(&self.0)
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    /// No plain key, not even an unpublished temporary one.
    fn assert_no_plain_key(&self, case: &str) {
        assert!(!self.path("master.key").exists(), "{case}: a key was made");
        let leftover = fs::read_dir(&self.0)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains(".key.tmp"));
        assert!(!leftover, "{case}: a temporary key was left");
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::set_permissions(self.path("biometrics"), fs::Permissions::from_mode(0o700));
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// KSL20 (GitHub #933): beside a sealed or staged form of the key, dangling symbolic links
/// included, the helper exits 0 and creates nothing.
#[test]
fn test_ksl20_helper_mints_no_key_beside_another_form_of_it() {
    for form in ["master.key.cred", "master.key.cred.next", "master.key.next"] {
        let s = Scratch::new("form");
        fs::write(s.path(form), b"the real key").unwrap();
        let (ok, stdout, stderr) = s.provision();
        assert!(ok, "{form}: {stderr}");
        s.assert_no_plain_key(form);
        assert_eq!(fs::read(s.path(form)).unwrap(), b"the real key");
        assert!(stdout.contains(form), "{form}: the form is named: {stdout}");

        let s = Scratch::new("dangling");
        symlink(s.path("nowhere"), s.path(form)).unwrap();
        let (ok, _, stderr) = s.provision();
        assert!(ok, "dangling {form}: {stderr}");
        s.assert_no_plain_key(form);
        assert!(!s.path("nowhere").exists());
    }
}

/// KSL21 (GitHub #933): templates without any key, or a biometrics directory that cannot be
/// examined, get a warning, exit 0 and no key.
#[test]
fn test_ksl21_helper_mints_no_key_over_templates() {
    let refused = |s: &Scratch, case: &str| {
        let (ok, _, stderr) = s.provision();
        assert!(ok, "{case}: a package transaction must not fail: {stderr}");
        s.assert_no_plain_key(case);
        assert!(stderr.contains("WARNING"), "{case}: {stderr}");
    };

    let s = Scratch::new("template");
    fs::write(s.path("biometrics/1000.cbor.enc"), b"x").unwrap();
    refused(&s, "template");

    let s = Scratch::new("notdir");
    fs::remove_dir(s.path("biometrics")).unwrap();
    fs::write(s.path("biometrics"), b"x").unwrap();
    refused(&s, "not a directory");

    let s = Scratch::new("biolink");
    fs::remove_dir(s.path("biometrics")).unwrap();
    symlink(s.path("nowhere"), s.path("biometrics")).unwrap();
    refused(&s, "dangling biometrics link");

    // Unreadable, then readable but not searchable (root reads both: nothing to check there).
    for mode in [0o000, 0o400] {
        let s = Scratch::new("unreadable");
        fs::set_permissions(s.path("biometrics"), fs::Permissions::from_mode(mode)).unwrap();
        if fs::metadata(s.path("biometrics/.")).is_err() {
            refused(&s, "unreadable");
        }
    }
}

/// KSL22 (GitHub #933): what is neither a key nor a template does not block the first key (the
/// rule of `store_may_hold_templates`), nor does the leftover of a helper that was killed; a
/// plain key beside templates is kept.
#[test]
fn test_ksl22_helper_still_mints_on_a_host_without_templates() {
    let s = Scratch::new("empty");
    fs::write(s.path("biometrics/README"), b"x").unwrap();
    fs::create_dir(s.path("biometrics/1000.cbor.enc")).unwrap();
    symlink(s.path("nowhere"), s.path("biometrics/1001.cbor.enc")).unwrap();
    fs::write(s.path("master.key.tmp.1"), b"half").unwrap();
    fs::write(s.path("evidence.key.cred"), b"x").unwrap();
    let (ok, _, stderr) = s.provision();
    assert!(ok, "{stderr}");
    let key = fs::read(s.path("master.key")).unwrap();
    assert_eq!(key.len(), 32);
    let mode = fs::metadata(s.path("master.key"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);

    fs::write(s.path("biometrics/1002.cbor.enc"), b"x").unwrap();
    let (ok, _, stderr) = s.provision();
    assert!(ok && stderr.is_empty(), "{stderr}");
    assert_eq!(fs::read(s.path("master.key")).unwrap(), key);
}

/// Runs the key step of install.sh alone, with the helper of `scripts` on the state directory
/// of `s`; returns (exit code, output, journaled files).
fn run_install_key_step(s: &Scratch, scripts: &Path) -> (Option<i32>, String, String) {
    let install = read("scripts/install.sh");
    let start = install.find("\n# 3. Provision Master Key").unwrap();
    let end = install.find("\n# 4. Install Binaries").unwrap();
    let step = &install[start..end];
    let journal = s.path("journal");
    let out = Command::new("bash")
        .arg("-c")
        .arg(format!(
            "set -euo pipefail\n\
             info() {{ echo \"[INFO] $*\"; }}\nsuccess() {{ echo \"[OK] $*\"; }}\n\
             warn() {{ echo \"[WARN] $*\"; }}\n\
             LIVE_INSTALL=true JOURNAL_FILES=()\n\
             trap 'printf \"%s\\n\" \"${{JOURNAL_FILES[@]}}\" > \"${{JOURNAL}}\"' EXIT\n\
             {step}"
        ))
        .env("SCRIPT_DIR", scripts)
        .env("TARGET_STATE_DIR", &s.0)
        .env("JOURNAL", &journal)
        .output()
        .unwrap();
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    let journaled = fs::read_to_string(journal).unwrap().trim().to_owned();
    (out.status.code(), text, journaled)
}

/// KSL23 (GitHub #933): install.sh journals only a key that the helper created in this run, and
/// announces a plain key only when there is one.
#[test]
fn test_ksl23_install_sh_journals_and_announces_only_a_real_plain_key() {
    const ANNOUNCED: &str = "Master key provisioned at";
    let scripts = workspace_root().join("scripts");

    let s = Scratch::new("inst_sealed");
    fs::write(s.path("master.key.cred"), b"the real key").unwrap();
    let (code, text, journaled) = run_install_key_step(&s, &scripts);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(journaled, "", "sealed");
    assert!(!text.contains(ANNOUNCED), "sealed: {text}");
    s.assert_no_plain_key("install.sh, sealed");

    let s = Scratch::new("inst_templates");
    fs::write(s.path("biometrics/1000.cbor.enc"), b"x").unwrap();
    let (code, text, journaled) = run_install_key_step(&s, &scripts);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(journaled, "", "templates");
    assert!(!text.contains(ANNOUNCED), "templates: {text}");
    assert!(text.contains("WARNING"), "{text}");

    // Empty host: created, journaled and announced; second run: kept, not journaled.
    let s = Scratch::new("inst_empty");
    let key = s.path("master.key");
    let (code, text, journaled) = run_install_key_step(&s, &scripts);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(journaled, key.display().to_string());
    assert!(text.contains(ANNOUNCED), "{text}");
    let (code, text, journaled) = run_install_key_step(&s, &scripts);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(journaled, "", "an existing key is never journaled");
    assert!(text.contains(ANNOUNCED), "{text}");

    // A key that another process published while the helper ran, and a helper that fails.
    let s = Scratch::new("inst_race");
    let stubs = s.path("scripts");
    fs::create_dir(&stubs).unwrap();
    let real = read("scripts/provision_master_key.sh");
    let raced = real.replacen(
        "umask 077\n",
        "umask 077\nprintf other > \"${KEY_FILE}\"\n",
        1,
    );
    assert_ne!(raced, real);
    fs::write(stubs.join("provision_master_key.sh"), raced).unwrap();
    let (code, text, journaled) = run_install_key_step(&s, &stubs);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("appeared concurrently"), "{text}");
    assert_eq!(journaled, "", "a key of another process is never removed");
    fs::write(stubs.join("provision_master_key.sh"), "exit 3\n").unwrap();
    let (code, text, journaled) = run_install_key_step(&s, &stubs);
    assert_eq!(code, Some(3), "{text}");
    assert_eq!(journaled, "");
}

/// KSL26 (GitHub #933): the documents say what an upgrade does on a sealed store.
#[test]
fn test_ksl26_docs_describe_an_upgrade_of_a_sealed_store() {
    let packaging = read("Docs/PACKAGING_AND_PROVISIONING.md");
    let section = |from: &str, to: &str| {
        let start = packaging.find(from).unwrap();
        let len = packaging[start..].find(to).unwrap();
        packaging[start..start + len].to_owned()
    };
    let packages = section("### 7.3 ", "### 7.3.1 ");
    for needle in ["master.key.cred", "templates", "MissingKeyWithData"] {
        assert!(packages.contains(needle), "section 7.3: {needle}");
    }
    let sealing = section("### 7.3.1 ", "### 7.4 ");
    for needle in ["GitHub #933", "SealedKeyMismatch", "move"] {
        assert!(sealing.contains(needle), "section 7.3.1: {needle}");
    }
}
