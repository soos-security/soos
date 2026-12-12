//! Repository-wide pins for security review 2026-11-10 batch 9 (GitHub #486): the fail-closed
//! disable-flag probe (PAM-02 / GitHub #559) and the PAM service alias table (PAM-03 /
//! GitHub #560) must be implemented identically — never `.exists()` — in every one of the
//! three crates that enforce a disable flag, and the new protocol enum discriminants and the
//! shipped elevation default must never silently move.
//!
//! Spec: `AI/architect_spec_face_service_scope.md`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set");
    Path::new(&manifest_dir)
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Source text before the first `#[cfg(test)]` item (unit tests excluded): production code
/// gets the fail-closed rule right, not merely a unit test that mentions it.
fn production(rel: &str) -> String {
    let src = read(rel);
    match src.find("\n#[cfg(test)]") {
        Some(end) => src[..end].to_owned(),
        None => src,
    }
}

/// Body of the item starting at `signature`, up to the next top-level item (mirrors
/// `pam_hygiene_contract::item_body`).
fn item_body(src: &str, signature: &str) -> String {
    let start = src
        .find(signature)
        .unwrap_or_else(|| panic!("`{signature}` not found"));
    let rest = &src[start..];
    let end = rest.find("\n}\n").map_or(rest.len(), |e| e + 3);
    rest[..end].to_owned()
}

/// The disable-flag-probing functions that must each use the fail-closed rule (security
/// review 2026-11-10, PAM-02 / GitHub #559), named precisely so the check does not also scan
/// unrelated `.exists()` calls in the same file (e.g. `crates/admin-cli/src/gdm.rs` also
/// checks for a PAM backup file, which has nothing to do with the kill switch). §2.5bis of
/// the spec explains why the rule is duplicated three times rather than shared through a new
/// dependency edge.
const FAIL_CLOSED_FLAG_PROBES: &[(&str, &str)] = &[
    ("crates/pam/src/config.rs", "pub fn flag_present("),
    (
        "crates/presence-core/src/switch.rs",
        "pub fn is_engaged(&self) -> bool {",
    ),
    (
        "crates/presence-core/src/lost_mode.rs",
        "pub fn is_engaged(&self) -> bool {",
    ),
    ("crates/admin-cli/src/gdm.rs", "fn flag_present("),
];

#[test]
fn test_pam02_no_flag_probe_uses_path_exists() {
    for (rel, signature) in FAIL_CLOSED_FLAG_PROBES {
        let src = production(rel);
        let body = item_body(&src, signature);
        assert!(
            !body.contains(".exists()"),
            "{rel}::{signature} probes a disable flag with `.exists()`, which returns false \
             on EACCES, ELOOP, ENOTDIR and EIO and therefore fails OPEN (PAM-02 / GitHub \
             #559); it must use `symlink_metadata` and treat every error other than \
             NotFound as present"
        );
    }
}

#[test]
fn test_pam02_every_flag_probe_contains_the_fail_closed_pair() {
    for (rel, signature) in FAIL_CLOSED_FLAG_PROBES {
        let src = production(rel);
        let body = item_body(&src, signature);
        assert!(
            body.contains("symlink_metadata"),
            "{rel}::{signature} must probe disable flags with symlink_metadata (dangling \
             symlinks and symlink loops must count as present)"
        );
        assert!(
            body.contains("ErrorKind::NotFound") || body.contains("io::ErrorKind::NotFound"),
            "{rel}::{signature} must distinguish NotFound (absent) from every other stat \
             error (present, fail closed) explicitly"
        );
    }
}

/// PAM-03 (GitHub #560): the alias table lives in `soos-protocol` (shared by the PAM module
/// and the daemon's elevation policy) and names exactly the three documented aliases.
#[test]
fn test_pam03_service_alias_table_is_shared_and_complete() {
    let src = read("crates/protocol/src/service.rs");
    assert!(src.contains("SERVICE_ALIASES"));
    assert!(src.contains("ELEVATION_SERVICES"));
    for pair in ["sudo-i", "su-l", "runuser-l"] {
        assert!(
            src.contains(pair),
            "alias `{pair}` must be named in the shared service-canonicalisation table"
        );
    }
}

/// PAM-03: `pam_soos::config::service_flag_names` and `soos_admin_cli::gdm::module_flag_names`
/// both consult the shared canonicalisation function, so an alias flag family can never drift
/// between the two crates that read `/etc/soos/<service>.disable`.
#[test]
fn test_pam03_both_flag_name_builders_consult_canonical_service() {
    let pam = production("crates/pam/src/config.rs");
    assert!(
        pam.contains("canonical_service"),
        "pam_soos::config::service_flag_names must consult soos_protocol::service::canonical_service"
    );
    let admin = production("crates/admin-cli/src/gdm.rs");
    assert!(
        admin.contains("canonical_service"),
        "soos_admin_cli::gdm::module_flag_names must consult soos_protocol::service::canonical_service"
    );
}

/// The wire-protocol enum discriminants this batch adds must never silently move: a shift
/// would desynchronize a PAM module and a daemon built from different commits (one of them
/// decoding `LostMode`/`PolicyRefused` as a different variant, or failing to decode at all).
#[test]
fn test_wire_discriminants_are_pinned() {
    let src = read("crates/protocol/src/types.rs");
    assert!(
        src.contains("LostMode = 4"),
        "RequestKind::LostMode must stay discriminant 4"
    );
    assert!(
        src.contains("PolicyRefused = 13"),
        "ReasonClass::PolicyRefused must stay discriminant 13"
    );
}

/// DIPC-04 / GitHub #512 (owner ruling of 2026-12-03, ADR "Face Is Opt-In For
/// Privilege-Granting Services"): the shipped default is `Deny`. Moving it back to `Allow` is a
/// security regression of attack chain CH-LOCAL-02 and must be a deliberate, reviewed change
/// documented in `AI/DECISIONS.md`, never an incidental refactor.
#[test]
fn test_dipc04_elevation_default_is_deny() {
    let src = production("crates/daemon/src/config.rs");
    assert!(
        src.contains(
            "pub const DEFAULT_ELEVATION_POLICY: ElevationPolicy = ElevationPolicy::Deny;"
        ),
        "DEFAULT_ELEVATION_POLICY must stay ElevationPolicy::Deny: privilege-granting services \
         are opt-in (GitHub #512, AI/DECISIONS.md ADR 2026-12-03)"
    );
    assert!(
        src.contains("#[default]\n    Deny,"),
        "ElevationPolicy::default() must be Deny too, it seeds AuthConfig defaults"
    );
}

/// PPHY-02 / GitHub #570: the lost-mode latch lives under the daemon's own runtime directory
/// (`/run/soos`), never under `/etc/soos` (fix-design caveat `G302-05`: the daemon must not
/// gain write access to `/etc/soos`).
#[test]
fn test_pphy02_lost_mode_does_not_reference_etc_soos() {
    let src = production("crates/presence-core/src/lost_mode.rs");
    // A doc comment may still explain *why* the latch avoids `/etc/soos` (backtick code
    // span, not a Rust string literal); only an actual path construction is forbidden.
    assert!(
        !src.contains("\"/etc/soos") && !src.contains("DEFAULT_FLAG_DIR"),
        "the lost-mode latch must never be written under /etc/soos (G302-05)"
    );
}

/// PPHY-02 / GitHub #570: the lost-mode latch lives in `/run/soos`, the daemon's
/// `RuntimeDirectory`. systemd deletes a runtime directory whenever its service stops unless
/// `RuntimeDirectoryPreserve=yes`, so without it a daemon crash (`Restart=on-failure`), a
/// package-upgrade restart or `systemctl restart soos-daemon` would silently disarm lost
/// mode — a fail-open. Only root (`soos-admin lost-mode clear`) or a reboot may clear it.
#[test]
fn test_pphy02_runtime_directory_survives_a_daemon_restart() {
    let unit = read("packaging/soos-daemon.service");
    let directives: Vec<&str> = unit
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .collect();
    assert!(
        directives.contains(&"RuntimeDirectory=soos"),
        "packaging/soos-daemon.service must still own /run/soos"
    );
    assert!(
        directives.contains(&"RuntimeDirectoryPreserve=yes"),
        "packaging/soos-daemon.service must set RuntimeDirectoryPreserve=yes, or a daemon \
         restart deletes /run/soos/lost-mode and disarms lost mode (PPHY-02)"
    );

    let module = read("nix/module.nix");
    assert!(
        module.contains("RuntimeDirectory = \"soos\";"),
        "nix/module.nix must still own /run/soos"
    );
    assert!(
        module.contains("RuntimeDirectoryPreserve = \"yes\";"),
        "nix/module.nix must set RuntimeDirectoryPreserve = \"yes\" like the packaged unit, \
         or a daemon restart disarms lost mode (PPHY-02)"
    );
}
