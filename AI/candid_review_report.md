# Candid Review Report

- **Date**: 2026-12-22
- **Target Branch**: `fix/remote-netlink-self-origin`
- **Base (merge-base)**: `0ee19f87`
- **Reviewed-Diff-Fingerprint**: `8815eeac31d24ae9ab5a71aebff48eb2ef449e6a8b87dced5e387ae005470489`
- **Audited Files**: `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/468_remote_netlink_self_origin.md` (new), `Docs/LIGHTS_CRATE.md`,
  `Docs/REMOTE_COMPANION.md`, `nix/module.nix`, `packaging/soos-remote.service`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/lights_contract.rs`,
  `tests/invariants/src/remote_alerts_contract.rs`, `tests/invariants/src/remote_companion_contract.rs`,
  `tests/invariants/src/remote_offline_contract.rs`, `tests/invariants/src/remote_passkey_contract.rs`,
  `tests/invariants/src/remote_push_contract.rs`, `tests/invariants/src/remote_ring_contract.rs`,
  `tests/invariants/src/remote_self_origin_unit_contract.rs` (new),
  `tests/invariants/src/unit_hardening_contract.rs`

## 1. Executive Summary

The diff fixes GitHub #898: `self_origin::system_self_addresses` calls `nix::ifaddrs::getifaddrs()`
(verified at `crates/remote/src/self_origin.rs:58`), which glibc implements with a `NETLINK_ROUTE`
socket; under `RestrictAddressFamilies=AF_UNIX` it fails with `EAFNOSUPPORT`, the self-origin check
fails closed and every forwarded tailnet request is answered `503`. The change widens exactly the
`soos-remote` user unit (packaged and NixOS) to `AF_UNIX AF_NETLINK`, keeps the fail-closed path, and
migrates the tests that pinned `AF_UNIX` for that unit to the new exact value under the owner decision
of 2026-12-22 (recorded in the new ADR and walkthrough 468). No production Rust code changes. No other
unit is widened, and a new contract (RSO8) forbids `AF_NETLINK` elsewhere and IP/packet families here.

## 2. Test Changes (mechanical listing)

Test files touched: `lights_contract.rs`, `remote_alerts_contract.rs`, `remote_companion_contract.rs`,
`remote_offline_contract.rs`, `remote_passkey_contract.rs`, `remote_push_contract.rs`,
`remote_ring_contract.rs`, `unit_hardening_contract.rs`, `lib.rs` (module registration), new
`remote_self_origin_unit_contract.rs`. No `#[ignore]`, `should_panic`, tolerance or inline test module
change.

Removed/changed assertions, each an owner-authorized migration (ADR 2026-12-22 item (4)), each still
an exact pin and none weaker in what it forbids:
- ITA42 `test_lights_remote_stays_af_unix_only`: exact single-line equality `AF_UNIX` → `AF_UNIX AF_NETLINK`; NixOS block substring updated equivalently.
- RMC-S26 `test_rmc_s26_unit_unchanged_for_alerts`: exact single-line equality migrated.
- RMC-S5/S11: required exact trimmed line migrated (it was already an exact line match against `lines`).
- RMC-S7: required documentation substring migrated (docs updated accordingly).
- ROA-S1: exact single-line equality migrated; the "no AF_INET/AF_INET6 in source" half unchanged.
- RMC-S19: substring `contains("RestrictAddressFamilies=AF_UNIX")` → exact trimmed line equality (stricter: the old substring would have accepted `AF_UNIX AF_INET`).
- RMC-S35: exact single-line equality migrated.
- RNG-S17, UHD8: required property line migrated.
Pins of other units (daemon `crates/daemon/tests/*`, `sonar_helper_contract`, `presence_unlock_contract`, Docker `systemd_unit_acceptance_test.sh` for `soos-daemon`) are untouched, as verified by grep.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Scenario: is `AF_NETLINK` actually the only family `getifaddrs` needs? glibc `getifaddrs` opens `socket(AF_NETLINK, SOCK_RAW, NETLINK_ROUTE)` and nothing else; IPv4/IPv6 addresses come through the netlink dump. PASS.
- Scenario: unit and NixOS diverge. RSO8 pins both to the exact same set and the NixOS block is located by `systemd.user.services.soos-remote = ` and closed at `\n    };\n`; verified the test passes on the real module. PASS.
- Scenario: another unit quietly gains `AF_NETLINK`. RSO8 scans every top-level `packaging/*.service` (all unit files live there, verified with `find`) and every non-comment line of `nix/module.nix`. PASS.
- Scenario: the source stops using `getifaddrs` and the widening becomes unjustified. RSO8 ties to `nix::ifaddrs::getifaddrs()`. PASS.
- Fail-closed `503` on enumeration failure is kept (no Rust change). PASS.

### PAM Concurrency & Deadlines
- Not touched (no `crates/pam` change). PASS.

### Panic Safety & Fail-Closed
- No production code change; no new path to `Allow`/`PAM_SUCCESS`; the self-origin refusal stays fail-closed. PASS.

### Test Integrity & Anti-Weakening
- Every migrated assertion still requires an exact value and still excludes `AF_INET`/`AF_INET6`; RMC-S19 is strictly tightened. The migration is owner-authorized and recorded in ADR item (4) and walkthrough 468 §5. RSO8 would fail against plausible wrong fixes (adding `AF_INET`, widening only one definition, widening another unit). Ran `cargo test -p soos-invariants`: all 21 tests matching the touched contracts and RSO8/RSO9 pass; the 124 failures of the full run are all shell-harness tests (`setup_*`, `install_*`, `ci_*`, `arch_faillock_ci`, `daemon_check_config`, `packaging_ownership`) that need `/usr/bin/bash`, absent on this NixOS host, none in a touched module. PASS.

### Memory, Bounds & Secrets
- No allocation, logging or secret-handling change. Residual risk (netlink read of interface/route state, no `CAP_NET_ADMIN` in a user unit, no off-host traffic) is stated in the ADR and docs and is accurate. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. PASS.

### English-Only Policy
- All added text is English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `tests/invariants/src/remote_self_origin_unit_contract.rs` — the packaging scan is non-recursive; fine today (all units are top-level) but a future unit in a subdirectory would escape the `AF_NETLINK` ban.
- **[SUGGESTION]** GitHub #898 carries no comment recording the owner decision of 2026-12-22; consider quoting it in the PR body so the migration authority is traceable outside the ADR.
- Note (not this diff): `cargo clippy -p soos-invariants --all-targets` locally reports `nonminimal_bool` at `tests/invariants/src/setup_contract.rs:4483`, a file the diff does not touch (pre-existing or toolchain-dependent); `cargo fmt --check -p soos-invariants` is clean.

## 5. Final Verdict

**VERDICT: APPROVED**
