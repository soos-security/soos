//! Key protection at rest and the rekey path (security review 2026-11-10 batch 17, GitHub
//! #494: #501 docs side, #572, #635; spec AI/architect_spec_key_protection.md; rows
//! KPR15-KPR19): honest documentation, the `delete` message, page locking in the root CLIs,
//! key-lock wiring, purge of staged keys and the ADR.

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
fn test_kpr15_docs_state_what_encryption_at_rest_and_mlockall_do_not_protect() {
    for doc in [
        "Docs/BIOMETRIC_STORE_CRATE.md",
        "Docs/EVIDENCE_STORE_CRATE.md",
    ] {
        let text = read(doc);
        assert!(
            text.contains("What encryption at rest does not protect"),
            "{doc} lacks the 'does not protect' section (#501)"
        );
        assert!(text.contains("full-disk encryption"), "{doc}");
        assert!(text.contains("backup"), "{doc}");
        assert!(text.contains("soos-enroll rekey"), "{doc}");
    }
    let packaging = read("Docs/PACKAGING_AND_PROVISIONING.md");
    assert!(packaging.contains("What encryption at rest does not protect"));

    let cli = read("Docs/ENROLLMENT_CLI.md");
    assert!(cli.contains("### `soos-enroll rekey`"));
    assert!(cli.contains("all-or-nothing"));
    assert!(
        cli.contains("does not protect a backup taken before"),
        "rekey must not be presented as protecting earlier backups (#635)"
    );

    let memory = read("Docs/MEMORY_PROTECTION_AND_SWAP.md");
    assert!(
        memory.contains("`mlockall` does not protect against hibernation"),
        "#572: the hibernation exposure must be stated next to the mlockall layer"
    );
    assert!(memory.contains("encrypted swap"));
    assert!(memory.contains("soos-enroll") && memory.contains("soos-gui"));
}

#[test]
fn test_kpr16_delete_message_and_root_cli_page_locking_are_wired() {
    let main = read("crates/enrollment-cli/src/main.rs");
    assert!(main.contains("DELETE_SUCCESS_MESSAGE"));
    assert!(
        !main.contains("stay encrypted under the master key"),
        "#501: the delete message must not imply residual copies are protected"
    );
    let run = fn_body(&main, "run");
    let lock = run
        .find("lock_process_memory_best_effort()")
        .expect("soos-enroll locks its memory (#572)");
    let privileges = run.find("check_privileges(true)").expect("root check");
    let dispatch = run.find("match &cli.command").expect("dispatch");
    assert!(
        privileges < lock && lock < dispatch,
        "locked before any key is loaded"
    );
    assert!(run.contains("MEMORY_LOCK_REFUSED_WARNING"));

    let memory = read("crates/enrollment-cli/src/memory.rs");
    assert!(memory.contains("nix::sys::mman::mlockall"));
    assert!(memory.contains("MCL_CURRENT") && memory.contains("MCL_FUTURE"));
    assert!(!memory.contains("unsafe"), "safe wrapper only");

    let gui = read("crates/gui/src/store_mode.rs");
    let resolve = fn_body(&gui, "resolve_gui_store");
    assert!(resolve.contains("lock_process_memory_best_effort()"));
    assert!(resolve.contains("load_or_create_for_store("));
    assert!(resolve.contains("with_key_lock("));
}

/// The guard and the lock must precede every key load. SORT-S4
/// (`system_onnxruntime_contract`) requires the literal `MasterKey::load_or_create(` after the
/// CPU-provider check in these bodies, so the contract here is the order: shared key lock,
/// then `refuse_mint_over_data`, then the load.
fn assert_guarded_load(body: &str, what: &str, lock_call: &str) {
    let lock = body
        .find(lock_call)
        .unwrap_or_else(|| panic!("{what} takes the shared key lock ({lock_call})"));
    let guard = body
        .find("refuse_mint_over_data(")
        .unwrap_or_else(|| panic!("{what} refuses to mint a key over existing data"));
    let load = body
        .find("MasterKey::load_or_create(")
        .unwrap_or_else(|| panic!("{what} loads the key"));
    assert!(
        lock < guard && guard < load,
        "{what}: lock, then guard, then load"
    );
    assert!(
        body.contains("with_key_lock("),
        "{what} keeps the lock with the store"
    );
}

#[test]
fn test_kpr17_daemon_and_cli_never_mint_over_data_and_hold_the_key_lock() {
    let pipeline = read("crates/daemon/src/pipeline.rs");
    let init = fn_body(&pipeline, "initialize_pipeline");
    assert_guarded_load(init, "initialize_pipeline", "acquire_daemon_key_lock(");
    assert_eq!(
        init.matches("refuse_mint_over_data(").count(),
        2,
        "both the master key and the evidence key are guarded"
    );
    assert!(pipeline.contains("DAEMON_KEY_LOCK_WAIT"));

    let service = read("crates/enrollment-cli/src/service.rs");
    let full = fn_body(&service, "build_full_service_with_notes");
    assert_guarded_load(
        full,
        "build_full_service_with_notes",
        "acquire_store_key_lock(",
    );
    let open = fn_body(&service, "open_store_for_write");
    assert_guarded_load(open, "open_store_for_write", "acquire_store_key_lock(");
    let store_only = fn_body(&service, "build_store_only");
    assert!(store_only.contains("open_store_for_write("));
    assert!(!store_only.contains("MasterKey::load_or_create("));

    let unit = read("packaging/soos-daemon.service");
    assert!(
        unit.contains("ReadWritePaths=/var/lib/soos /run/soos"),
        "the key lock and staged keys live under /var/lib/soos"
    );
}

#[test]
fn test_kpr18_purge_and_scans_cover_staged_keys() {
    let uninstall = read("scripts/uninstall.sh");
    let destroy = uninstall
        .find("destroy_keys() {")
        .expect("destroy_keys in uninstall.sh");
    let body = &uninstall[destroy..destroy + uninstall[destroy..].find("\n}\n").unwrap()];
    for name in ["master.key.next", "evidence.key.next"] {
        assert!(
            body.contains(name),
            "uninstall --purge-data destroys {name}"
        );
    }
    let postrm = read("packaging/debian/postrm");
    for name in ["master.key.next", "evidence.key.next"] {
        assert!(postrm.contains(name), "dpkg --purge destroys {name}");
    }
    for hint in ["packaging/rpm/soos.spec", "packaging/arch/soos.install"] {
        assert!(
            read(hint).contains("*.key.next"),
            "{hint} names the staged keys"
        );
    }
    assert!(read("scripts/secret_scan.sh").contains("*.key.next"));
}

#[test]
fn test_kpr19_adr_records_the_owner_decisions() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| l.contains("Key Rotation") && l.contains("#494"))
        .expect("ADR for batch 17");
    for needle in [
        "host+tpm2",
        "opt-in",
        "follow-up",
        "soos-enroll rekey",
        "Biometric Template Erasure Model",
        "Swap Protection Is `mlockall` Only",
        "hibernation",
    ] {
        assert!(adr.contains(needle), "ADR mentions {needle}");
    }
}
