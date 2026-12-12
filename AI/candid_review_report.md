# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `chore/extract-admission`
- **Base (merge-base)**: `db22d690`
- **Reviewed-Diff-Fingerprint**: `ecee50074a5384ea4f747f756136f1ac95cfde1e2f51694b017a291dfb48509c`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`,
  `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/373_extract_admission.md`, `Cargo.lock`,
  `Cargo.toml`, `Docs/ADMISSION_CRATE.md`, `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`, `Docs/README.md`,
  `crates/admission/{Cargo.toml, src/*.rs, tests/*.rs}`, `crates/daemon/{Cargo.toml, src/error.rs, src/lib.rs,
  src/peercred.rs}` plus the eight moved `crates/daemon/src/*.rs` and three moved `crates/daemon/tests/*.rs`,
  `tests/invariants/src/{crate_split_contract, daemon_docs_contract, daemon_unsafe_contract,
  embedding_model_docs_contract, install_gdm_followups_contract, lib, presence_defaults_contract,
  presence_unlock_contract, proximity_adapter_contract, remote_camera_contract, remote_companion_contract,
  remote_security_hardening_contract, vision_threshold_contract}.rs`

## 1. Executive Summary

PR 5 of the GitHub #671 split: eight admission modules and the `PeerCredentials` value type move from
`crates/daemon` into the new Tokio-free business crate `soos-admission`; `soos-daemon` re-exports every
moved path. A second commit makes PXY21 scan the daemon family. Verified mechanically against
`origin/main`: `event_gate.rs`, `log_throttle.rs`, `peer_origin.rs`, `preview_peer.rs`, `session.rs` and
`subordinate_ids.rs` are byte-identical (`cmp`); `session_policy.rs` differs only by `pub(crate)` -> `pub` on
`non_empty` and `is_valid_session_id` (used by the daemon's `presence/logind.rs`); `limits.rs` differs only by
the error type (`DaemonError::Config` -> `AdmissionConfigError`, six messages unchanged, same order of checks).
`PeerCredentials` is field-for-field identical. No admission check was dropped, reordered or weakened.
No CRITICAL or MAJOR finding.

## 2. Test Changes

Mechanical listing (`target/candid_diff.patch`): every `-` assertion hit belongs to a whole-file removal
of a moved file (the patch is not rename-aware); `git diff -M` shows the moves as renames.

| Change | Justification |
|---|---|
| `crates/daemon/tests/{event_gate,subordinate_ids,session_followups}_tests.rs` -> `crates/admission/tests/` | Only `use soos_daemon::…` -> `use soos_admission::…` lines changed; `#[test]` counts 8/6/6 before and after |
| `peer_origin.rs` inline `mod tests` (20 tests) | Moves with the file, byte-identical (20 -> 20) |
| New `crates/admission/tests/admission_config_error_tests.rs` | Pins all six `validate` messages byte for byte and `Display` = message; strengthens the contract |
| `crates/daemon/tests/peer_limits_tests.rs` | Untouched; uses `.is_err()`/`.expect`, compatible with the new error type |
| Invariant path migrations (`remote_security_hardening_contract`, `daemon_docs_contract`, RLC-S7) | Same assertions on the new file path; RLC-S7 adds `pub mod preview_peer;` on the admission lib plus the daemon re-export (stronger) |
| Directory scans (PAU x5, PDC, DUS2, PXY21, vision threshold, retired models, IGF) | Each now scans `crates/daemon/src` **and** `crates/admission/src` with the unchanged predicate; `family_rust_files_under` is the same recursive walk as the former `rust_files`, and its exclusion list holds remote-only files |
| `crate_split_contract` SPL2/SPL4/SPL7/SPL15 additions | New checks; nothing removed or relaxed |

No `#[ignore]`, `should_panic`, tolerance or epsilon was added. No assertion was weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: a moved module calling a daemon-only item -> none; every `crate::` path in `crates/admission/src`
  resolves inside the crate (`peercred`, `session`, `session_policy`, `limits`, `peer_origin`,
  `subordinate_ids`). PASS.
- Tried: `validate` callers losing the `Config` variant -> `crates/daemon/src/config.rs:954` and `:1274` use
  `?` in a `DaemonError` context; `From<AdmissionConfigError> for DaemonError` yields
  `DaemonError::Config(error.0)`, so messages are byte-identical. PASS.
- Tried: dependency cycle / extra consumer -> SPL2 asserts only `soos-daemon` depends on `soos-admission`;
  the admission manifest depends on `soos-policy`, `soos-protocol`, `libc`, `tracing`, `thiserror`. PASS.
- Log target change `soos_daemon::…` -> `soos_admission::…`: the daemon's `init_logging` uses a level-only
  `EnvFilter` default and `with_target(false)`, so output is unchanged; the `RUST_LOG` caveat is documented
  in `Docs/ADMISSION_CRATE.md` and the ADR item (3). PASS.
- Registration (AGENTS.md Crate Granularity): `Docs/ADMISSION_CRATE.md`, `Docs/README.md`, trees in
  `AGENTS.md` and `AI/ARCHITECTURE.md`, `#![forbid(unsafe_code)]`, `admission` in
  `test_business_crates_forbid_unsafe_code`, timings section in walkthrough 373. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` is not touched. SPL15 asserts no `tokio`, `nix`, `zbus` dependency and no `tokio` token in
  the crate's code. The moved blocking `std::fs` readers are called from the daemon exactly as before. PASS.

### Panic Safety & Fail-Closed
- `EventGate::admit` order (non-PasswordFailed -> remote service -> foreign UID -> quota -> seat session),
  `LocalSessionPolicy`, `classify_root_peer_origin`, `classify_preview_peer_cgroup`, `SubordinateIdRanges`
  and `PeerConnectionLimiter` are byte-identical; no new `unwrap`/`expect`/indexing in production code. PASS.

### Test Integrity & Anti-Weakening
- See section 2; counts equal, bodies unchanged, no scan narrowed. SPL4 adds a fixture proving a pattern
  planted in `crates/admission/src` is caught by the daemon-family scan. PASS.

### Memory, Bounds & Secrets
- Bounded readers (`read_bounded`, `O_NOFOLLOW` `/proc/<pid>/status`, bounded `/etc/subuid`) unchanged.
  `libc` is used for the `O_NOFOLLOW | O_CLOEXEC` constants only, so `#![forbid(unsafe_code)]` holds
  without exception; DUS2 now scans the admission sources too. No new logging of credentials. PASS.

### Supply Chain & Automation
- No new third-party dependency; `Cargo.lock` adds only the workspace package entry. No CI or script change. PASS.

### English-Only Policy
- Code, comments, docs, walkthrough and commit messages are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `tests/invariants/src/crate_split_contract.rs:590` — the SPL4 coverage heuristic detects a
  daemon directory scan only through the exact literal `"crates/daemon/src"`; a future scan written as
  `join("crates").join("daemon").join("src")` or `"crates/daemon/src/"` would escape it. No such scan exists
  today (checked: the only other daemon directory scans target `crates/daemon/src/presence`, which stays in
  the daemon). Optional hardening in a later PR.

## 5. Final Verdict

**VERDICT: APPROVED**
