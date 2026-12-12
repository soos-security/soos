//! Host facts the wizard needs before it does anything: NixOS (where the imperative setup does
//! not apply) and the effective uid (the wizard never runs as root).

/// Platform family as far as the wizard is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// NixOS: configured through the flake module, not through `scripts/setup.sh`.
    NixOs,
    /// Any other distribution: `scripts/setup.sh` detects the family itself.
    Other,
}

/// Message printed on NixOS.
pub const NIXOS_HINT: &str = "This is NixOS: soos is configured through the flake module \
nix/module.nix (see Docs/NIXOS.md), not through scripts/setup.sh. Nothing was changed.";

fn unquote(value: &str) -> &str {
    let v = value.trim();
    v.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| v.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(v)
}

/// Reads `ID` and `ID_LIKE` of an os-release text.
pub fn platform_from_os_release(text: &str) -> Platform {
    for line in text.lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("ID=") {
            if unquote(value) == "nixos" {
                return Platform::NixOs;
            }
        } else if let Some(value) = line.strip_prefix("ID_LIKE=") {
            if unquote(value).split_whitespace().any(|id| id == "nixos") {
                return Platform::NixOs;
            }
        }
    }
    Platform::Other
}

/// The effective uid: the second field of the `Uid:` line of `/proc/self/status`.
pub fn effective_uid_from_status(text: &str) -> Option<u32> {
    let line = text.lines().find_map(|l| l.strip_prefix("Uid:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}
