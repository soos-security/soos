# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `fix/hwkey-stick-and-protocol`
- **Base (merge-base)**: `039ea053`
- **Reviewed-Diff-Fingerprint**: `5ce03ffd5e6bab4652f0abd00048516031cfa53ebf87b0a231fb55dc64742ccb`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/519_hwkey_stick_and_pin_protocol.md`, `Docs/DAEMON.md`, `Docs/DIY_SECURITY_KEY.md`, `Docs/HWKEY_ADAPTER_CRATE.md`, `crates/admin-cli/src/{hwkey,main}.rs`, `crates/admin-cli/tests/it/key_command_tests.rs`, `crates/daemon/src/hwkey_unlock.rs`, `crates/daemon/tests/it/hwkey_unlock_tests.rs`, `crates/hwkey-adapter/src/{authenticator,enroll,lib,mock,relay,stick}.rs`, `crates/hwkey-adapter/tests/it/{enroll,stick}_tests.rs`

## 1. Executive Summary

The diff makes the daemon accept an enrolled stick that its mount table lists more than once (#930), and makes
`soos-admin key enroll` announce a key that can never unlock and require one verified silent answer before it
stores a key (#931). I tried to pass the mount check with something other than the root of the stick's filesystem,
on the real kernel, and could not. I found no CRITICAL or MAJOR defect; two MINOR findings and two suggestions stand.

Second pass, after the merge of main `039ea053` (setup carry-over of `soos-remote` options, its contracts and documents): the added and removed lines are identical to those reviewed on `3aa31918`, and nothing in that merge touches the security key or stick code, its command or its drop-ins; no test was run again.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `enroll_tests.rs`, `stick_tests.rs`, `key_command_tests.rs`, `hwkey_unlock_tests.rs`.
- Removed lines in `crates/*/tests`: only three `use` lines, rewritten to import more names. No assertion was
  removed or changed. The other matches of the "removed checks" pattern are prose lines of two ADR entries and one
  documentation row that contain the word "assertion".
- No `#[ignore]`, `should_panic`, tolerance or disabled module was added. `test_hwp10_*` returns early where
  unprivileged namespaces are forbidden (MINOR-2).
- `MockAuthenticator::set_silent_refused` is an addition that is off by default.

## 3. Deep Reasoning Audit

### Logic & Architecture

Mounts made for real in a private user and mount namespace, read through the production check:

- A subdirectory of the stick bound over its mount point: `NotMountRoot`, for a new lookup and for one made before
  the bind; the same with the subdirectory also bound elsewhere.
- Another filesystem over the path, the stick's root bound at a second place: the second place is used.
- That second place detached and replaced by a foreign mount between lookup and open: `WrongDevice`.
- A mount id reused after the lookup: the descriptor is opened first and holds its mount, then the table is read
  again and must list the id with the stick's device and root `/` (test HWP9, and a mutation, see below).
- A link as last component is refused by `O_NOFOLLOW`; for a link earlier in the path the id and device decide.
- Anything that passed before and is refused now: only a first line that the second read no longer lists, which is
  the intent. More lines than a bound: a stick found before the bound is used as before.
- Unprivileged mounts: mounts of a user namespace do not reach the table of the daemon, so a user cannot fill the 16
  entries. One attempt opens at most 16 directories and reads the table once more for the one line whose id matches.
  A pad is only ever read or written on the device of the enrolled volume.

Enrolment: `holds_credential` is the probe of every unlock, run with the same store content (counter of the
creation), so a key it refuses could not have completed the unlock probe right after enrolment either. The store
still refuses duplicates. PASS.

### PAM Concurrency & Deadlines

`crates/pam` is untouched. The stick work stays in the bounded blocking task behind the per-stick claim. The silent
assertion of enrolment uses the existing 60 s deadline. PASS.

### Panic Safety & Fail-Closed

No `unwrap`, `expect` or indexing in the new production code. `NoPinRelay` falls in the default arm of
`key_error` (`Unavailable` / `InternalError`), the answer that `Protocol` had. No error leads to `Allow`. PASS.

### Test Integrity & Anti-Weakening

Mutations applied to a copy of the tree, `it` suite of `soos-hwkey-adapter`:

| Mutation | Result |
|---|---|
| no second table read | HWP9 fails |
| only the first line kept | HWP9, HWP10 fail |
| root `/` not required | HWP9, HWS3 fail |
| mount id not compared | HWP2, HWP9 fail |
| 17 mounts kept instead of 16 | HWP9 fails |
| silent assertion removed, or made after the store write | HWK51 fails |
| `KeyUse` always `Unlock` | HWK50 fails |
| `..` check disabled | nothing fails (older check, now redundant with the id check) |
| device check of the opened directory disabled | nothing fails (older check, now redundant with the id check) |

HWK50 to HWK53, HWP9 and HWP10 pass here, and HWP10 really ran (not skipped). PASS with MINOR-2.

### Memory, Bounds & Secrets

The table is read up to 1 MiB, 8192 lines, 16 mounts. The new journal text is fixed: no credential id, key id, PIN
or path. The CLI prints key id, label and user as before. PASS.

### Supply Chain & Automation

No manifest, lock file, workflow or script changed. PASS.

### English-Only Policy

All added text is English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/admin-cli/src/hwkey.rs:395` — write errors of the warning are ignored. `println!` used to
  panic before the touch when stdout was closed; now, with stdout closed (a pipe whose reader ended), a protocol 1
  key that is touched is stored with exit status 0 and the owner never sees `LOCK_ONLY_WARNING`. Correction: print
  the warning on stderr as `enroll-stick` does, or refuse when it cannot be written.
- **[MINOR]** `crates/hwkey-adapter/tests/it/stick_tests.rs:959` — the skip message of `test_hwp10_*` is captured
  by the test harness for a passing test, so where unprivileged namespaces are restricted the run shows only "ok".
  The matrix row says "skipped with a message". The logic stays covered by HWP9. Correction: say in the row that the
  message needs `--nocapture`, or make the CI job allow the namespace.
- **[SUGGESTION]** `crates/hwkey-adapter/src/stick.rs:374` — the choice of a mount looks at reachability only. With
  the stick mounted at `/mnt/x` (read-only for the daemon under `ProtectSystem=strict`) and then under
  `/run/media`, the first is chosen and the write ends in `Io(ReadOnlyFilesystem)` although the second is
  writable (reproduced in a namespace). It fails closed and behaved the same before; add it to the limits.
- **[SUGGESTION]** `crates/admin-cli/src/main.rs:575` — no test ties the command to `enroll_and_report`; going back
  to `enroll_with` and an `[OK]` line there would pass every test.

Not checked: a real key or stick, a real systemd with the drop-in, kernels other than the one of this PC, clippy,
`cargo deny` and the full workspace suite.

## 5. Final Verdict

**VERDICT: APPROVED**

## 6. Second Independent Review

- **Second-Review-Fingerprint**: `5ce03ffd5e6bab4652f0abd00048516031cfa53ebf87b0a231fb55dc64742ccb`

The reader coordinates this work and wrote the brief of the change, not its code; it knows nothing of the first
reader's notes. This pass is a reading of the whole production diff; nothing was executed.

Scenarios attempted:

- Stick listed twice, the hidden original first: the first line opens the visible mount, whose id differs, and is
  refused; the second line passes the same checks as before (device, `..`, mount id).
- A directory of the stick bound elsewhere: its table root is not `/`, so it is never kept. Another filesystem mounted
  over the path: `st_dev` differs. A link as the last component: `O_NOFOLLOW`.
- Mount id reused between the lookup and the open: the table is read again while the descriptor holds the mount, and
  the id must still belong to the stick's device with root `/`.
- Two mounts of the stick at two places: both are the same filesystem, so the pad read and the pad written are the same
  file whichever is used.
- Cost: at most 16 mounts, each with one bounded table read. More table lines than the bound is still an error when no
  mount of the stick was found.
- Enrolment: the silent assertion is verified against a store that holds only the new record, before the store file is
  opened. A refusal stores nothing. The use of the key is decided by the function the daemon applies at each unlock.
- The warning is printed inside the callback that asks for the touch, so before it, and the last line is `[WARN]`.
- Daemon: one error value changes; it has a fixed text without identifier, path or key material, and the answer to PAM
  does not depend on it.
- No existing assertion changed; the removed test lines are imports.

Findings:

- **[MINOR]** `crates/hwkey-adapter/tests/it/stick_tests.rs`: HWP10, the test with real mounts, skips itself where
  unprivileged namespaces are forbidden, so a green CI run does not prove it ran.
- **[MINOR]** `crates/hwkey-adapter/src/enroll.rs`: a key whose signature counter does not grow on a silent assertion is
  refused with advice about an "always ask for the PIN" option, which is not its cause. The unlock already refused such
  a key, so nothing that worked is lost.

After the merge of main at `039ea053` (setup scripts, their tests and documents): the 839 added and removed lines are the
ones read before, compared line by line, and nothing in main touches the security key.

**SECOND_VERDICT: APPROVED**
