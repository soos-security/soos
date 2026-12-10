# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/reason-class-oracle`
- **Base (merge-base)**: `356419f`
- **Reviewed-Diff-Fingerprint**: `49e8c550721f36711a3cc4f0ffcb46bb7501d28306b5f5277e42ce54cda270a8`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/302_reason_disclosure.md, Docs/IPC_PROTOCOL.md, crates/daemon/src/dispatcher.rs, crates/daemon/tests/{daemon_followups_tests,lock_state_dispatcher_tests,pad_evidence_tests,pipeline_integration_tests,reason_disclosure_tests}.rs, crates/protocol/src/types.rs

## 1. Executive Summary
GitHub #573 (PROT-01): the daemon sent the detailed `ReasonClass` to every same-UID peer, giving a PAD-versus-match
oracle. The change adds `ReasonDisclosure` (`RootOnly` default, `AllPeers` test hook) and `disclosed_reason`, applied in
the single `build_response` choke point; `PadFailed` becomes `ScoreBelowThreshold` for non-root peers. No finding at
CRITICAL or MAJOR level. Two MINOR items and one SUGGESTION.

## 2. Test Changes (mechanical listing)
- Test files touched: `daemon_followups_tests.rs`, `lock_state_dispatcher_tests.rs`, `pad_evidence_tests.rs`,
  `pipeline_integration_tests.rs` (modified), `reason_disclosure_tests.rs` (new).
- Removed/changed assertion lines (`^-.*assert`): none. New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Modified lines are fixture setup only: the `with_pipeline(...)` construction re-indented and chained with
  `.with_reason_disclosure(ReasonDisclosure::AllPeers)` (daemon_followups, pad_evidence), the same chained call after
  `with_lock_state_board` (lock_state_dispatcher), imports, and in pipeline_integration the `new_with_format` fixture now
  delegates to a `build(...)` taking the policy (`AllPeers`) plus a new `new_with_disclosure`. No test name, assertion or
  expected value changed. Justified by the ADR 2026-12-10 item 3 (owner-approved migration); it only preserves the
  detailed-reason visibility those tests relied on.

## 3. Deep Reasoning Audit
### Logic & Architecture
- Scenario: a response path bypassing the policy. `stamp_response` is only called from `build_response`; every
  `build_response` call and `refuse_preview` in `handle_request`, lost-mode, lock-state and preview handlers now passes
  `peer_uid` (grep of the diff and of the file: no call without it). PASS.
- Scenario: peer UID source. `handle_request` receives `peer.uid` from the connection handler (SO_PEERCRED via peercred),
  never `req.uid_hint`; inside, `peer_uid` is not shadowed except in log pattern bindings of `UidMismatch`. PASS.
- Scenario: other reasons that still separate PAD from match. The only producer of `PadFailed` on the wire is the
  SpoofVetoed branch (`ConsensusDecision::SpoofVetoed`); VPADB-01 (#634) already collapses `Pending(Passing)`. Remaining
  reasons (`NoFace`, `StaleFrame`, `Unavailable`) do not depend on PAD outcome. The verdict stays `Deny` in both cases.
  Residual timing channel is bounded by the denial-floor hold (#631). PASS.
- Scenario: root peer with non-root real UID (setuid sudo/su/polkit helper, ROOT_CONNECTIONS_PER_INVOKER). Such a peer is
  `peer_uid == 0` and receives the detail. This is consistent with the issue ("non-root peers"; the recommendation keys on
  `getuid()==0` / peer UID) and with every other root-peer privilege in the dispatcher. The reply goes to the setuid
  binary, not to the invoking user: the only such clients are the PAM module (ignores `ReasonClass`, shows one neutral
  text per verdict, `crates/pam/src/lib.rs:119-123`) and system binaries that do not print it. An attacker cannot make
  those binaries print the reason, and a user able to run arbitrary code as euid 0 is out of scope. Acceptable. SUGGESTION
  below: record this in the ADR.
- `ReasonDisclosure` is only reachable via `with_reason_disclosure`; no config key, daemon binary never calls it
  (grep). PASS.
### PAM Concurrency & Deadlines
- No `crates/pam` change; no async, no new blocking call. PASS.
### Panic Safety & Fail-Closed
- `disclosed_reason` is a pure total match; no unwrap/indexing added. The change can only turn `PadFailed` into
  `ScoreBelowThreshold`, both on `Deny`; verdict is never altered, no path to `Allow`. PASS.
### Test Integrity & Anti-Weakening
- New unit tests cover all 14 variants x 4 UIDs including `u32::MAX`, root, default policy; they fail against an
  implementation that leaves `PadFailed` through or collapses other reasons. The end-to-end test fails if
  `build_response` stops applying the policy (PAD veto reply under `RootOnly`). PASS (see MINOR findings).
### Memory, Bounds & Secrets
- No allocation changes. The withheld reason is logged at `debug` with peer UID only: no frame, embedding or credential.
  PASS.
### Supply Chain & Automation
- No Cargo, CI or script change. PASS.
### English-Only Policy
- Code, ADR, matrix, walkthrough and docs are English. PASS.

## 4. Detailed Findings & Action Items
- **[MINOR]** `crates/daemon/tests/pipeline_integration_tests.rs:1046` — the comment claims the spoof reply is
  "byte-for-byte the reply of a face that simply did not match", but the test only compares the `reason_class` of a spoof
  reply, never against a real non-match reply; the trailing `disclosed_reason(.., 0, ..)` check at :1047-1052 is a unit
  assertion duplicating RDS2. Either soften the comment or add a genuine non-match request and compare verdict and reason.
- **[MINOR]** `crates/daemon/tests/pipeline_integration_tests.rs:1028` — the e2e test silently returns when the runner is
  root (e.g. a Docker CI job), so RDS3 can pass vacuously there. Prefer an explicit skip message, or inject a non-root
  peer UID, so that the criterion is not reported verified when it did not run.
- **[SUGGESTION]** `crates/daemon/src/dispatcher.rs:2457-2464` — `disclosed_reason` is evaluated twice; compute once and
  log when it differs. Also add one sentence to ADR 2026-12-10 recording the setuid-root (sudo/su) peer analysis above.

## 5. Final Verdict
Gate status observed: the five touched daemon test suites pass (16, 15, 6, 17, 3 tests); `cargo clippy -p soos-daemon
--lib --bins -D warnings` clean; `soos-invariants` shows failures only in setup/install script contracts (NixOS host,
files untouched by this diff), none in the new or touched contracts.

**VERDICT: APPROVED**
