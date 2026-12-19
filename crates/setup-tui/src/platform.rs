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

/// True when a `daemon.toml` text sets `[presence] presence_intent = "double_blink"` (basic or
/// literal string; comments and blank lines ignored; the key in any other table does not count).
/// The interactive wizard asks the eye-state model question only then (GitHub #881); the text is
/// only read, never echoed.
pub fn double_blink_configured(text: &str) -> bool {
    let mut in_presence = false;
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') {
            in_presence = line == "[presence]";
            continue;
        }
        if !in_presence {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == "presence_intent" {
                let value = value.trim();
                return value == "\"double_blink\"" || value == "'double_blink'";
            }
        }
    }
    false
}

/// The effective uid: the second field of the `Uid:` line of `/proc/self/status`.
pub fn effective_uid_from_status(text: &str) -> Option<u32> {
    let line = text.lines().find_map(|l| l.strip_prefix("Uid:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}
