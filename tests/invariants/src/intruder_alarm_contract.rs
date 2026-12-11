//! Static contracts of the intruder alarm (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md`; ADR draft "Intruder Alarm").
//!
//! - `ia1a` (Part 1a, §1a.4 and §1a.5, matrix ITA3): the NixOS module exposes the stable
//!   root-owned lock-screen path `/etc/soos/lock-screen/<name>` through
//!   `services.soos.remote.lockScreenPrograms`, with the name assertion. CI has no `nix`, so
//!   this static check is the CI gate of the option; the module evaluation itself is host
//!   evidence (E4), not a `cargo test`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

/// Part 1a: `journalctl` on NixOS and a stable lock-screen path.
mod ia1a {
    use crate::remote_companion_contract::read;

    const MODULE_NIX: &str = "nix/module.nix";

    /// The module text without `#` comment lines (a needle in a comment does not count).
    fn module_code() -> String {
        read(MODULE_NIX)
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// ITA3: `lockScreenPrograms` (an attribute set of paths), the `/etc` entry
    /// `soos/lock-screen/<name>` and the name assertion regex are present in the module.
    #[test]
    fn test_ia1a_nix_module_exposes_stable_lock_screen_path() {
        let module = module_code();
        for needle in [
            "lockScreenPrograms",
            "lib.types.attrsOf lib.types.path",
            "\"soos/lock-screen/${name}\"",
            "builtins.match \"[a-z0-9][a-z0-9-]{0,31}\"",
        ] {
            assert!(
                module.contains(needle),
                "{MODULE_NIX} must contain {needle} (spec §1a.4)"
            );
        }
    }

    /// ITA3: the option never manages the kill switch `/etc/soos/disabled`.
    #[test]
    fn test_ia1a_nix_module_never_manages_the_kill_switch() {
        let module = module_code();
        assert!(
            !module.contains("\"soos/disabled\""),
            "{MODULE_NIX} must never manage /etc/soos/disabled"
        );
    }
}
