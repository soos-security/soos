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

use crate::remote_companion_contract::read;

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
