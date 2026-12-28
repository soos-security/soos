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

/// The string literals of the array constant `name` of `crates/protocol/src/service.rs`.
fn service_list(name: &str) -> Vec<String> {
    let src = production("crates/protocol/src/service.rs");
    let start = src
        .find(&format!("pub const {name}: ["))
        .unwrap_or_else(|| panic!("`{name}` not found"));
    let body = src[start..].split_once("] = [").expect("array body").1;
    let body = body.split_once("];").expect("array end").0;
    body.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

/// EFS10 (GitHub #927): the default refusal is an allow list. A refusal built on the list of known
/// privilege tools lets the next tool through (`doas` did).
#[test]
fn test_efs10_the_default_refusal_is_an_allow_list() {
    let dispatcher = production("crates/daemon/src/dispatcher.rs");
    assert!(
        dispatcher.contains(
            "&& self.auth.elevation == ElevationPolicy::Deny\n            \
             && !self.auth.accepts_face(&req.service)"
        ),
        "dispatcher step 6f must refuse every service `accepts_face` does not know"
    );
    let config = production("crates/daemon/src/config.rs");
    let accepts = item_body(&config, "pub fn accepts_face(");
    assert!(accepts.contains("is_face_service(service)"));
    assert!(!accepts.contains("is_elevation_service"));
}

/// EFS10: the administrator's page and the protocol name the same services.
#[test]
fn test_efs10_daemon_docs_list_every_face_service() {
    let docs = read("Docs/DAEMON.md");
    let row = docs
        .lines()
        .find(|l| l.starts_with("**Services that may use the face by default**"))
        .expect("Docs/DAEMON.md must list the services that may use the face by default");
    let documented: Vec<&str> = row.split('`').skip(1).step_by(2).collect();
    assert_eq!(documented, service_list("FACE_SERVICES"));
    let refused = docs
        .lines()
        .find(|l| l.starts_with("| `extra_face_services` |"))
        .expect("Docs/DAEMON.md must document extra_face_services");
    for service in service_list("ELEVATION_SERVICES") {
        assert!(refused.contains(&format!("`{service}`")), "{service}");
    }
}

/// EFS11 (GitHub #927): the systemd harness runs the packaged `doas` against the real module and
/// the real daemon, with the opt-in as the control run.
#[test]
fn test_efs11_harness_drives_the_real_doas() {
    let dockerfile = read("tests/docker/Dockerfile.systemd");
    assert!(dockerfile.lines().any(|l| l.trim() == "opendoas \\"));
    let harness = read("tests/docker/systemd_unit_acceptance_test.sh");
    assert!(harness.contains("cargo build --locked --release -p soos-pam\n"));
    assert!(harness.contains(
        "        part6_reinstall_preserves_state\n        part7_doas_gets_no_face_by_default\n"
    ));
    let part7 = item_body(&harness, "part7_doas_gets_no_face_by_default() {");
    for needle in [
        "/etc/pam.d/doas",
        "'service=\"doas\"'",
        "'elevation = \"allow\"'",
        "'Target UID is not enrolled'",
    ] {
        assert!(part7.contains(needle), "part 7 must contain `{needle}`");
    }
    // The harness keys on these lines of the daemon.
    let dispatcher = production("crates/daemon/src/dispatcher.rs");
    assert!(dispatcher.contains("Target UID is not enrolled"));
    let one_line = dispatcher
        .replace("\\\n", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(one_line.contains(
        "refuses face authentication for a service that is not a known login or lock screen"
    ));
}

/// FBO19 (GitHub #925, #926): the systemd harness drives the real `ssh`, `cron` and `sudo` against
/// the real module and daemon, and keys on the line that the daemon writes.
#[test]
fn test_fbo19_harness_drives_the_real_ssh_cron_and_sudo() {
    let dockerfile = read("tests/docker/Dockerfile.systemd");
    for package in ["sudo \\", "openssh-server \\", "cron \\"] {
        assert!(dockerfile.lines().any(|l| l.trim() == package), "{package}");
    }
    let harness = read("tests/docker/systemd_unit_acceptance_test.sh");
    assert!(harness.contains(
        "        part7_doas_gets_no_face_by_default\n        \
         part8_only_a_real_password_ends_password_required\n"
    ));
    assert!(harness.contains("\nsource /workspace/tests/docker/password_report_case.sh\n"));
    let case = read("tests/docker/password_report_case.sh");
    let part8 = item_body(
        &case,
        "part8_only_a_real_password_ends_password_required() {",
    );
    // The case never runs on the host: this is its first statement.
    assert!(part8
        .lines()
        .nth(1)
        .is_some_and(|l| l.trim().starts_with("[[ -f /.dockerenv ]] || fail ")));
    let reset = "Face back-off reset after a password success from a root peer";
    let position = |needle: &str| {
        part8
            .find(needle)
            .unwrap_or_else(|| panic!("part 8 must contain `{needle}`"))
    };
    let (ssh, cron) = (position("timeout 30 ssh -i"), position("crontab -u"));
    let (untouched, sudo) = (
        position("was reported as a password"),
        position("sudo -S -k"),
    );
    assert!(ssh < untouched && cron < untouched && untouched < sudo);
    assert!(part8.contains(reset));
    assert!(production("crates/daemon/src/dispatcher.rs").contains(reset));
}

/// FBO20 (GitHub #926): the documentation promises no report from a host that cannot send one.
#[test]
fn test_fbo20_docs_do_not_promise_a_report_from_polkit() {
    let daemon = read("Docs/DAEMON.md");
    assert!(!daemon.contains("display managers and polkit helpers"));
    let row = |host: &str| {
        daemon
            .lines()
            .find(|l| l.starts_with(&format!("| {host}")))
            .unwrap_or_else(|| panic!("Docs/DAEMON.md must have a row for {host}"))
    };
    assert!(row("polkit |").contains("| no:"));
    assert!(row("A lock screen that runs as the user").contains("| no:"));
    assert!(row("`su` |").contains("not on Arch Linux"));

    let pam = read("Docs/PAM_MODULE.md");
    let report = pam
        .lines()
        .find(|l| l.contains("**Password-Success Report from `pam_sm_setcred`**"))
        .expect("the report is documented");
    assert!(report.contains("polkit never calls it"));
    assert!(report.contains("`PAM_REINITIALIZE_CRED`"));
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
