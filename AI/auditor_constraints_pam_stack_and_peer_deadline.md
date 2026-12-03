# Audit Constraints — GitHub #574 `[PSTK-01]` and #558 `[PAM-01]` (parents #487/#489, Part of #477)

- **Date**: 2026-12-02
- **Branch**: `fix/pam-stack-and-peer-deadline-v2`
- **Audited**: `AI/architect_spec_pam_stack_and_peer_deadline.md`, `AI/plan_evaluator_report.md`
  (APPROVED), and the current Red-phase test diff (9 files changed, 5 new files, confirmed via
  `git diff --stat`). No production code exists yet for either finding.

## Pre-check results against the current diff (tests only)

| Check | Result |
|---|---|
| `unsafe` in `crates/daemon/src/peer_origin.rs` | None — only the doc comment "No `unsafe`." |
| `.unwrap()/.expect()/panic!/todo!/unimplemented!` in production code | None found outside `#[cfg(test)]` fixture helpers (all 13 hits in `peer_origin.rs` are inside the test module, building fixture directories/files — permitted under the tester-agent clippy allow-list) |
| `crates/pam/**` diff | Empty — confirmed untouched |
| `packaging/pam/fedora/**`, `packaging/pam/arch/**`, `crates/admin-cli/src/gdm.rs` diff | Empty — confirmed untouched |
| `packaging/pam/debian/soos` diff | Empty (developer has not run yet — expected) |
| `Cargo.lock` diff | One line: `soos-pam` added as a dependency of the existing `soos-daemon` entry. No new external crate version introduced |
| `cargo tree -p soos-daemon --edges normal,dev` | Resolves cleanly; `soos-pam` (workspace path crate) appears once, no cycle reported |
| `deny.toml` | `multiple-versions = "deny"` already enforced workspace-wide; unaffected by a zero-new-version edge |

## Constraints the developer must satisfy

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| 1 | `packaging/pam/debian/soos` changes **only** the two control fields (`Auth:` and `Auth-Initial:` blocks), from `[success=done default=ignore]` to `[success=end default=ignore]`. No other line, field, or the `soos-notify` file changes. | `packaging/pam/debian/soos` | `test_debian_notify_profile_sits_between_pam_unix_and_pam_deny`, `test_pam_config_ordering_matches_spec` (PSK12, already Red) |
| 2 | Zero diff in `packaging/pam/fedora/**`, `packaging/pam/arch/**`, and `crates/admin-cli/src/gdm.rs` / `src/pam_check.rs`. | packaging, admin-cli | `git diff --stat` re-checked at candid-review time; CI `pam_rollback_test.sh` Fedora/Arch legs (F1, A-series) must stay green untouched |
| 3 | `crates/pam/**` has zero diff — the write-before-conversation reorder from #663 is not touched, re-tested, or re-justified by timing in this change. | `crates/pam/src/*` | `git diff --stat`; `DAL20`'s textual check that `ipc.rs` still writes before `on_connected`; `DAL21` (already green) |
| 4 | `peer_origin.rs` production code contains **no `unsafe`** block. All I/O goes through `std::fs`/`std::io` only. | `crates/daemon/src/peer_origin.rs` | `grep -rn 'unsafe' crates/daemon/src/peer_origin.rs` → empty; workspace clippy lints |
| 5 | The `/proc/<pid>/status` read is capped at `MAX_PROC_STATUS_BYTES = 4096` bytes **structurally** (the read call itself is bounded — e.g. `Read::take(cap)` or an explicit buffer of that size with `read()` loop bounded by remaining budget, not a convention comment), opened with `O_NOFOLLOW` (`OpenOptions::custom_flags(libc::O_NOFOLLOW)` or equivalent), and truncates to the last complete newline inside the cap so a line cut by the boundary is never parsed as data. | `peer_origin.rs::ProcPeerUidSource::process_uids`, `read_complete_lines` | DAL17 (`test_dal17_*` — cap respected, truncated line not parsed, symlink refused) |
| 6 | `parse_status_uids` never panics on arbitrary input (no indexing without bounds checks, no unchecked numeric parse) and returns `PeerOriginError::Malformed` for every malformed case (not `::MissingPid`/`::Unreadable`, which are reserved for I/O-layer failures). | `peer_origin.rs::parse_status_uids` | DAL17 fuzz-style loop over varied byte slices; `#![forbid(unsafe_code)]`-equivalent discipline via clippy `indexing_slicing` deny |
| 7 | **No error path in `classify_root_peer_origin` or `try_acquire_root` may ever produce an authentication success.** Every `PeerOriginError` variant classifies the peer as `RootPeerOrigin::Unknown`, which is admitted *exactly* like `RootPeerOrigin::Root` (uncapped by the new per-invoker limit, unchanged from today's status quo) — never silently promoted to an `Allow`/`PAM_SUCCESS` verdict, and never silently denied in a way that could be confused with a face-match success downstream. A refusal from `try_acquire_root` (`ConnectionRejection::RootInvokerCap` or `::GlobalCapacity`) closes the connection before any request is read, so `pam_soos.so` observes EOF and returns `PAM_IGNORE` — the same fail path every existing admission refusal already takes. | `peer_origin.rs::classify_root_peer_origin`, `limits.rs::try_acquire_root`, `dispatcher.rs` admission branch | DAL18 (all 6 classification outcomes), DAL19 (refused peer sees EOF, no response written), the repo-wide hard invariant "no error path returns PAM_SUCCESS" (`tests/invariants`) |
| 8 | The per-invoker cap counter (`LimiterState.root_per_invoker: HashMap<u32, usize>`) uses `saturating_add`/`saturating_sub` only; no bare `+`/`-` on the counts. The map removes a key when its count reaches 0 (no unbounded growth — bounded by `capacity / ROOT_CONNECTIONS_PER_INVOKER` live entries, itself bounded by the global `capacity`). | `limits.rs::try_acquire_root`, `PeerConnectionPermit::drop` | DAL18 (permit drop removes the entry at zero); clippy `arithmetic_side_effects` deny |
| 9 | `ROOT_CONNECTIONS_PER_INVOKER` is a compile-time `pub const`, **not** read from `[peer_limits]` config — no new config key, no new `validate()` branch beyond what already exists. | `limits.rs` | grep: no occurrence of `root_connections_per_invoker` (snake_case config key) in `config.rs`; rejected-alternative R4 in the spec |
| 10 | The new `debug`-level diagnostic log line for a `RootPeerOrigin::Unknown` classification carries only `peer_uid`, `peer_pid`, and the fixed `PeerOriginError` reason string (`Display`, e.g. `"peer status malformed"`) — never raw file content, never a path with user-controlled bytes beyond the fixed `/proc/<pid>/status` template. | `dispatcher.rs` admission branch | Manual review at candid-review time; repo-wide log-keyword invariant audit (`password`/`frame`/etc. banned words) stays green; grep for `{content}`/`{status}` interpolation into any `warn!`/`debug!` call in the new code — must be absent |
| 11 | `PeerConnectionPermit`'s internal representation (`PermitBucket` enum or the `key`+`invoker` pair, developer's choice per spec §4.2) is released via an **exhaustive** `match` in `Drop` with no wildcard arm, so a future added variant fails to compile rather than silently skipping a decrement. | `limits.rs::PeerConnectionPermit` (`Drop` impl) | code review; clippy `match_wildcard_for_single_variants`/exhaustiveness is structural, not test-driven — auditor/candid-reviewer confirm by reading the `Drop` impl directly |
| 12 | `classify_root_peer_origin` and the `/proc/<pid>/status` read run synchronously on the Tokio worker (not `spawn_blocking`), consistent with the existing `classify_preview_peer` precedent, and add no new await point before permit acquisition that could reorder the admission check relative to the existing `SO_PEERCRED` lookup. | `dispatcher.rs` admission branch | DAL19; latency-budget note in spec §4.7 (no change to `ROOT_FIRST_REQUEST_TIMEOUT_MS`/`AUTH_RESERVE_FIRST_REQUEST_TIMEOUT_MS`) |
| 13 | No new external dependency is introduced. The only Cargo graph change is the already-present-in-lockfile `soos-pam` workspace path crate becoming a `[dev-dependencies]` edge of `soos-daemon`, mirroring the identical precedent already accepted for `soos-admin-cli` (PR #650). `cargo-deny check` (bans/licenses/sources/advisories) must stay clean — this runs in CI only in this sandbox (cargo-deny not installed locally); do not claim a local pass. | `crates/daemon/Cargo.toml`, `Cargo.lock` | CI `cargo-deny` job; `cargo tree -p soos-daemon --edges normal,dev` shows no cycle (already confirmed in this audit) |
| 14 | `fmt`/`clippy -D warnings` clean on every touched crate (`soos-daemon`, `soos-invariants`) at the exact CI command (`--locked --all-features`), with the pre-existing, documented `clippy::arithmetic-side-effects` finding at `crates/daemon/tests/status_memory_locked_tests.rs:69` (raised only by local rustc 1.95.0, not by this change) recorded separately and not conflated with a new finding. | workspace | `cargo clippy --locked --all-features --workspace -- -D warnings` with `--keep-going`, diffed against the clean-main baseline |

## Pre-existing violations found (not introduced by this change)

- `crates/daemon/tests/status_memory_locked_tests.rs:69` — pre-existing `clippy::arithmetic-side-effects`
  finding raised only by local rustc 1.95.0 (CI pins 1.98.1 and is clean there). Documented in
  `Docs/NIXOS.md`; not in scope for this change, must not be fixed or touched incidentally.
- `cargo test -p soos-invariants --lib`: 75 pre-existing FHS-dependent failures on this NixOS host,
  documented in `Docs/NIXOS.md`, verified via the prescribed differential run against the merge
  base. Not in scope.

## Clearance

**Clearance: CLEARED.**

The developer may proceed to Phase 4 subject to the 14 constraints above. Constraint 11
(exhaustive `Drop` match) and constraint 10 (log line content) require explicit code-review
confirmation at candid-review time, not just a passing test, since they are structural/content
properties a test can under-specify.
