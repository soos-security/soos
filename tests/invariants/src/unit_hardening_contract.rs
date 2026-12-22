//! Static contracts of the unit sandboxing and core-dump protection batch (GitHub #492,
//! security review 2026-11-10 batch 15: #519 DRUN-01, #520 DRUN-02, #593 RCAMB-02, #596
//! RCFG-01, #598 RCFG-03; spec `AI/architect_spec_unit_hardening.md`; matrix UHD5, UHD7-UHD9,
//! UHD11):
//!
//! - UHD5 `soos-daemon` lowers `RLIMIT_CORE` before any key, template or frame exists;
//! - UHD7 `soos-remote` does it first thing in `main`, before the configuration is read;
//! - UHD8 the user unit carries the namespace-free hardening: `LimitCORE=0`,
//!   `MemorySwapMax=0`, `SystemCallFilter=@system-service`, `SystemCallErrorNumber=EPERM`,
//!   `RestrictNamespaces=yes`;
//! - UHD9 the user unit carries no directive that implies `PrivateUsers=` in a per-user
//!   manager (caveat `G302-02`: it would stop the camera view and fail with `226/NAMESPACE`
//!   where unprivileged user namespaces are refused);
//! - UHD11 documentation, ADR, matrix rows and walkthrough 270.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use crate::remote_companion_contract::{exists, production_part, read, strip_comments};

const DAEMON_MAIN: &str = "crates/daemon/src/main.rs";
const REMOTE_MAIN: &str = "crates/remote/src/main.rs";
const REMOTE_UNIT: &str = "packaging/soos-remote.service";
const ADR_TITLE: &str = "Unit Sandboxing and Core-Dump Protection";
const WALKTHROUGH: &str = "AI/walkthroughs/270_unit_hardening.md";

/// Active (non-comment, non-blank) lines of a unit file, trimmed.
fn active_lines(unit: &str) -> Vec<String> {
    unit.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with(';'))
        .map(str::to_string)
        .collect()
}

/// Byte offset of `needle` in `code`, panicking with `what` when absent.
fn offset(code: &str, needle: &str, what: &str) -> usize {
    code.find(needle)
        .unwrap_or_else(|| panic!("{what}: `{needle}` not found"))
}

#[test]
fn test_uhd5_daemon_disables_core_dumps_before_secrets() {
    let code = strip_comments(production_part(&read(DAEMON_MAIN)));
    let guard = offset(
        &code,
        "soos_daemon::mlock::disable_core_dumps()",
        DAEMON_MAIN,
    );
    let swap = offset(&code, "enable_swap_protection(", DAEMON_MAIN);
    let pipeline = offset(&code, "initialize_pipeline(&config.pipeline)", DAEMON_MAIN);
    assert!(
        guard < swap && guard < pipeline,
        "{DAEMON_MAIN} must disable core dumps before mlockall and before the pipeline loads keys and models"
    );
}

#[test]
fn test_uhd7_remote_disables_core_dumps_first() {
    let code = strip_comments(production_part(&read(REMOTE_MAIN)));
    let main = offset(&code, "fn main() -> ExitCode", REMOTE_MAIN);
    let body = &code[main..];
    let guard = offset(body, "process_guard::disable_core_dumps()", REMOTE_MAIN);
    for later in ["check_not_root(", "Args::try_parse()", "load_config("] {
        let at = offset(body, later, REMOTE_MAIN);
        assert!(
            guard < at,
            "{REMOTE_MAIN}: core dumps must be disabled before `{later}`"
        );
    }
}

#[test]
fn test_uhd8_remote_unit_namespace_free_hardening() {
    let lines = active_lines(&read(REMOTE_UNIT));
    for required in [
        "LimitCORE=0",
        "MemorySwapMax=0",
        "SystemCallFilter=@system-service",
        "SystemCallErrorNumber=EPERM",
        "RestrictNamespaces=yes",
        // Kept from the earlier sandbox.
        "NoNewPrivileges=yes",
        // AF_NETLINK for the getifaddrs of the self-origin check (GitHub #898).
        "RestrictAddressFamilies=AF_UNIX AF_NETLINK",
        "MemoryDenyWriteExecute=yes",
    ] {
        assert!(
            lines.iter().any(|l| l == required),
            "{REMOTE_UNIT} must contain `{required}`"
        );
    }
    let filters: Vec<&String> = lines
        .iter()
        .filter(|l| l.starts_with("SystemCallFilter="))
        .collect();
    assert_eq!(
        filters,
        vec!["SystemCallFilter=@system-service"],
        "one allow-list filter only: a deny list could remove execve (journalctl), prctl or setrlimit"
    );
}

#[test]
fn test_uhd9_remote_unit_never_implies_private_users() {
    let lines = active_lines(&read(REMOTE_UNIT));
    for forbidden in [
        "PrivateUsers=",
        "ProtectSystem=",
        "ProtectHome=",
        "ProtectProc=",
        "ProcSubset=",
        "ProtectClock=",
        "ProtectHostname=",
        "ProtectKernelTunables=",
        "ProtectKernelModules=",
        "ProtectKernelLogs=",
        "ProtectControlGroups=",
        "PrivateTmp=",
        "PrivateDevices=",
        "PrivateIPC=",
        "PrivateNetwork=",
        "PrivateMounts=",
        "NetworkNamespacePath=",
        "IPCNamespacePath=",
        "ReadWritePaths=",
        "ReadOnlyPaths=",
        "InaccessiblePaths=",
        "ExecPaths=",
        "NoExecPaths=",
        "BindPaths=",
        "BindReadOnlyPaths=",
        "TemporaryFileSystem=",
        "RootDirectory=",
        "RootImage=",
        "MountFlags=",
        "CapabilityBoundingSet=",
    ] {
        assert!(
            !lines.iter().any(|l| l.starts_with(forbidden)),
            "{REMOTE_UNIT} must not contain `{forbidden}`: it implies PrivateUsers= in a user manager (caveat G302-02)"
        );
    }
}

#[test]
fn test_uhd11_docs_adr_walkthrough() {
    let memory = read("Docs/MEMORY_PROTECTION_AND_SWAP.md");
    for needle in [
        "LimitCORE=0",
        "RLIMIT_CORE",
        "PR_SET_DUMPABLE",
        "disable_core_dumps",
        "hibernation",
    ] {
        assert!(
            memory.contains(needle),
            "Docs/MEMORY_PROTECTION_AND_SWAP.md must name {needle}"
        );
    }
    let packaging = read("Docs/PACKAGING_AND_PROVISIONING.md");
    for needle in [
        "InaccessiblePaths=",
        "/run/systemd/private",
        "LimitCORE=0",
        "does not contain a compromised daemon",
    ] {
        assert!(
            packaging.contains(needle),
            "Docs/PACKAGING_AND_PROVISIONING.md §8.1 must name {needle}"
        );
    }
    let remote = read("Docs/REMOTE_COMPANION.md");
    for needle in [
        "MemorySwapMax=0",
        "LimitCORE=0",
        "SystemCallFilter=@system-service",
        "group/world-writable",
    ] {
        assert!(
            remote.contains(needle),
            "Docs/REMOTE_COMPANION.md must name {needle}"
        );
    }
    assert!(
        read("AI/DECISIONS.md").contains(ADR_TITLE),
        "AI/DECISIONS.md must record the ADR \"{ADR_TITLE}\""
    );
    assert!(exists(WALKTHROUGH), "{WALKTHROUGH} must exist");
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in 1..=12 {
        assert!(
            matrix.contains(&format!("| UHD{row} |")),
            "AI/VERIFICATION_MATRIX.md must carry row UHD{row}"
        );
    }
}
