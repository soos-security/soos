# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `chore/remote-shared-origin-docs`
- **Base (merge-base)**: `cd0b2887` (second review: after the fix commit `94da5a36`; the first review, on
  fingerprint `5a1adb6e…`, was APPROVED with three MINOR findings, all addressed)
- **Reviewed-Diff-Fingerprint**: `e446d262dc0d9448c6a53701cc97db64f687323d86e156c9b259184c6bc7a95a`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/376_remote_serve_check.md`,
  `Docs/REMOTE_COMPANION.md`, `crates/admin-cli/src/args.rs`, `crates/admin-cli/src/lib.rs`,
  `crates/admin-cli/src/main.rs`, `crates/admin-cli/src/programs.rs`, `crates/admin-cli/src/serve_check.rs`,
  `crates/admin-cli/tests/remote_serve_check_tests.rs`, `nix/package.nix`, `scripts/setup.sh`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/remote_serve_check_contract.rs`

## 1. Executive Summary

GitHub #586 item 2: a read-only `soos-admin remote serve-check` that runs `/usr/bin/tailscale serve status
--json` and classifies the node name as dedicated, not published, shared or unknown. The subprocess runner
is sound (fixed argv, no shell, cleared environment, null stdin/stderr, stdout drained on a helper thread
under a `take(MAX+1)` bound, child polled to a deadline then killed and reaped). Every read or parse failure
is `unknown` (exit 2), never `dedicated`. The fix commit closes the three MINOR findings of the first review:
`TCP` entries are typed (`TcpPortHandler`) and anything but plain HTTPS on 443 is the `NonHttpsOn443`
finding (TSV11); a `SPAWN_LOCK` serializes stub write and spawn; the branch name in the records is correct.
No CRITICAL or MAJOR finding.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Test files touched: `crates/admin-cli/tests/remote_serve_check_tests.rs` (new),
  `tests/invariants/src/remote_serve_check_contract.rs` (new), `tests/invariants/src/lib.rs` (one `mod` line).
- Removed or changed assertions: none. New escape hatches: none. Inline test modules: none.
- Within the branch, the fix commit adds only a `SPAWN_LOCK` guard at the start of TSV8 and TSV9 (setup, no
  assertion touched) and the new TSV11. No existing test of the repository is modified.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Scenarios: dedicated config; `{}`; `--set-path /dash`; ports 8443/10000/TCP 22; `/` to `http://`; foreground
  `/fg`; `Services`; `Web` key without `:port`; port 70000; IPv6-style key; 443 `Web` with no handlers. PASS.
- Fix: `TCP["443"]` as `TCPForward`, `TerminateTLS`, both, `HTTPS`+`TCPForward`, `HTTP` → `NonHttpsOn443`,
  alone, next to the companion handler, and in a foreground session (TSV11). `{"443":{}}` (no flag) is not
  plain HTTPS → finding (fail-closed). A `null` or wrong-typed field fails deserialization → `Malformed` →
  `unknown`. The setup-generated `{"HTTPS":true}` stays dedicated. PASS.

### PAM Concurrency & Deadlines
- No change in `crates/pam`. CLI deadline: overflow treated as expired, poll sleeps `min(left, 20 ms)`,
  `recv_timeout(remaining())` bounds the reader; a grandchild holding the pipe yields `Timeout`. PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/indexing/`panic!` in `serve_check.rs`; every `ServeStatusError` maps to exit 2;
  top-level array rejected; oversize checked before the exit status. PASS.

### Test Integrity & Anti-Weakening
- Only stub scripts in a tempdir or a missing path; never the real `tailscale`. TSV8 covers argv, failure,
  hang killed under 5 s, flood, missing program; TSV11 would fail against the previous key-only parsing.
  `SPAWN_LOCK` (poison-tolerant) removes the ETXTBSY race. PASS.

### Memory, Bounds & Secrets
- 256 KiB + 1 read bound; 256 entries counted before work; paths printable ASCII, at most 64 chars + `...`.
  Printed: ports, sanitized handler paths, fixed strings; node name, socket path, proxy and forward targets
  never printed; no logging. PASS.

### Supply Chain & Automation
- No `Cargo.*` change. `nix/package.nix` adds one `--replace-fail` (TSV10). `scripts/setup.sh` only prints a
  line in both publication branches. PASS.

### English-Only Policy
- All code, docs and records in English; branch name now `chore/remote-shared-origin-docs` in the matrix
  and walkthrough. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/admin-cli/src/serve_check.rs` (`recv_timeout(remaining())` after the child exits) —
  a short grace period would avoid a spurious `unknown` when the child finishes at the very end of the
  deadline. Fail-closed as is.

## 5. Final Verdict

**VERDICT: APPROVED**
