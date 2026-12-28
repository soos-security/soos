//! Absolute paths of the helper programs `soos-admin` spawns (GitHub #646, XSUB-01).
//!
//! `soos-admin` runs as root, so a helper is never resolved through the inherited `PATH`
//! (a caller-controlled `PATH` kept by `su` or a sudoers file without `secure_path` would run a
//! planted binary as root). Same rule as `soos-gui` (GitHub #314) and `soos-remote`.
//! `nix/package.nix` rewrites these paths to the NixOS system profile.

/// `usermod` from shadow-utils. `/usr/sbin` holds it on Debian, Ubuntu, Fedora and openSUSE,
/// and is a symbolic link to `/usr/bin` on Arch Linux.
pub const USERMOD_PROGRAM: &str = "/usr/sbin/usermod";

/// `journalctl` (`/usr/bin` on every supported merged-`/usr` distribution).
pub const JOURNALCTL_PROGRAM: &str = "/usr/bin/journalctl";

/// `systemctl` (`/usr/bin` on every supported merged-`/usr` distribution).
pub const SYSTEMCTL_PROGRAM: &str = "/usr/bin/systemctl";

/// `soos-daemon`, only for `--check-config` before `settings apply` writes (GitHub #920.6). The path of
/// the unit file of the packages.
pub const SOOS_DAEMON_PROGRAM: &str = "/usr/libexec/soos/soos-daemon";

/// `soos-enroll`, for the arrival choice of an account (GitHub #920.6): its own rules and its own
/// trace apply.
pub const SOOS_ENROLL_PROGRAM: &str = "/usr/bin/soos-enroll";

/// `tailscale`, read-only `serve status --json` of `remote serve-check` (GitHub #586). The
/// official packages of every supported distribution install it in `/usr/bin`.
pub const TAILSCALE_PROGRAM: &str = "/usr/bin/tailscale";
