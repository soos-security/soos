# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/hwkey-plain-stick`
- **Base (merge-base)**: `a21a6256`
- **Reviewed-Diff-Fingerprint**: `5a7b270c272197f66beb39b7398597c3a034f8a851c686fbeae75cd77935f587`
- **Audited Files**: AI/DECISIONS.md, AI/MOCK_STRATEGY.md, AI/VERIFICATION_MATRIX.md,
  AI/architect_spec_hwkey_plain_stick.md, AI/walkthroughs/438_hwkey_plain_stick.md,
  Docs/DAEMON.md, Docs/HWKEY_ADAPTER_CRATE.md, Docs/HWKEY_CRATE.md, crates/admin-cli/src/args.rs,
  crates/admin-cli/src/hwkey.rs, crates/admin-cli/src/main.rs,
  crates/admin-cli/tests/it/key_command_tests.rs, crates/daemon/src/config.rs,
  crates/daemon/src/hwkey_unlock.rs, crates/daemon/src/main.rs,
  crates/daemon/tests/it/hwkey_unlock_tests.rs, crates/hwkey-adapter/src/lib.rs,
  crates/hwkey-adapter/src/stick.rs, crates/hwkey-adapter/src/store_file.rs,
  crates/hwkey-adapter/tests/it/main.rs, crates/hwkey-adapter/tests/it/stick_tests.rs,
  crates/hwkey/src/ids.rs, crates/hwkey/src/lib.rs, crates/hwkey/src/pad.rs,
  crates/hwkey/src/record.rs, crates/hwkey/tests/it/main.rs, crates/hwkey/tests/it/mode_tests.rs,
  crates/hwkey/tests/it/stick_tests.rs, tests/invariants/src/hwkey_stick_contract.rs,
  tests/invariants/src/lib.rs

## 0. Rebase and i686 Delta (third review pass)

The branch was rebased onto `origin/main` at `a21a6256`; the earlier report commit was
dropped by that rebase. `git range-diff 6dc08c13~1..e83e5f8d origin/main..eafe438e` lists both
code commits as identical: `6dc08c13 = 11a810b5` and `e83e5f8d = eafe438e`. The reviewed
content is therefore unchanged, apart from the new commit `430e65ab` reviewed here.

`430e65ab` touches only `crates/hwkey-adapter/src/stick.rs` (`PinnedDir::stat`). It replaces
the direct use of `stat.st_ino` and `stat.st_size` with
`let (inode, size) = (u64::from(stat.st_ino), i64::from(stat.st_size));`, under
`#[allow(clippy::useless_conversion, reason = ...)]`.

**Why it is safe:**
- Both conversions are lossless widenings: `u32`/`i32` on i686 and the identity on x86_64.
  There is no `as` cast and no truncation, so the type change cannot make two different inodes
  compare equal.
- On i686, the non-LFS `fstatat` of `nix` returns `EOVERFLOW` for an inode or a size that does
  not fit 32 bits. That error becomes `StickIoError::Io` and the stick is refused (fail
  closed), never treated as a match.
- When the value does fit, the widened `u32` equals the full inode reported by the `u64`
  `MetadataExt::ino()` of the opened file. The same-inode check therefore keeps its meaning.
- The `allow` is narrow, local and carries a stated reason.

**Verification:** `cargo test --locked -p soos-hwkey-adapter --all-features` gives 70 passed
(shared target, under the build lock). The developer reports clippy `-D warnings` on x86_64
and `cargo check --target i686-unknown-linux-gnu` for the four crates; CI re-runs both.

**Result:** → PASS. No new finding.

The review below (second pass, written against `e83e5f8d`, identical content) still applies
in full.

## 1. Executive Summary

This is the second review of the plain-stick slice of GitHub #817. It covers the full diff
against `origin/main`, including fix commit `e83e5f8d`. The first review (fingerprint `192deea8…`)
requested changes for one MAJOR (MAJOR-1: interleaved rotations after a timeout), two MINORs and
two SUGGESTIONs. All of them are addressed in production code:

- **Rotation lock (MAJOR-1).** An exclusive `.stick-lock` flock is held by the rotating thread
  from the pad read until the commit.
- **Daemon guard (MAJOR-1).** An owned `tokio` mutex guard is moved into the `spawn_blocking`
  closure, so a timed-out request cannot release it.
- **Bound commit (MAJOR-1).** `PadProof` carries the digest of the pad it asked to write.
  `commit_stick` refuses with `Superseded` when the stored pending digest differs.
- **Pinned directory (MINOR-1, SUGGESTION-2).** The mount point is pinned with an
  `O_DIRECTORY | O_NOFOLLOW` descriptor checked for `st_dev`. Every entry operation goes
  through it: `fstatat(AT_SYMLINK_NOFOLLOW)` before the open, `unlinkat`, `renameat`, opens
  through `/proc/self/fd/<fd>/<name>`, and a same-inode check after the open.
- **Disclosure (MINOR-2).** The ADRs, the docs and `STICK_COPY_WARNING` now say that a plugged
  plain stick needs no touch and no PIN, so against programs of the user's own session it is no
  stronger than face only.

No path lets the stick authenticate without a matched face. A stale or copied pad never
authenticates, and every error, `Busy` and `Superseded` included, is a non-`Allow` verdict.
Only MINOR robustness points and SUGGESTIONs remain. **VERDICT: APPROVED.**

Scoped tests run on `e83e5f8d` (shared target, under the build lock, sources touched first):

| Test target | Passed |
|---|---|
| `soos-hwkey` | 56 |
| `soos-hwkey-adapter` | 70 |
| `soos-daemon --test it -- hwkey` | 30 |
| `soos-admin-cli --test it -- key_command` | 11 |
| `soos-invariants --lib hwkey` | 14 |

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch` (merge-base to working tree):
- **Removed assertion-pattern lines:** one hit, in `AI/DECISIONS.md`, which is ADR prose. No
  test file loses an assertion relative to `origin/main`.
- **New escape hatches** (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- **`crates/hwkey/tests/it/mode_tests.rs`:** `stick_proof()` now returns `CommittedStick`
  (verify, then `commit_stick`). This is a setup-only migration that follows the removal of
  `PadProof::factor`; the HWK5/HWK6 assertions are unchanged. Justified.
- **`crates/daemon/tests/it/hwkey_unlock_tests.rs`:** the harness is parameterised with
  `plain_stick` and a stick locator. Only the old constructor call was removed. Justified.
- **Within this branch, fix commit `e83e5f8d`:**
  - `tests/invariants/src/hwkey_stick_contract.rs` drops `assert!(stick.contains("fn on_device("))`.
    The helper no longer exists, and stronger structural checks replace the assertion:
    `PinnedDir`, `fstatat(`, `unlinkat(`, `renameat(`, `/proc/self/fd/`, no `fs::remove_file(` or
    `fs::rename(`, and the rotation lock taken before the pad read. `StickIoError::WrongDevice`
    is still asserted. The contract was authored on this unmerged branch and was tightened, not
    weakened. Justified.
  - `crates/admin-cli/tests/it/key_command_tests.rs` extends the warning needle list
    (additive).
- **New tests:**
  - HWS2: a proof commits only its own rotation (`Superseded`).
  - HWS4: a FIFO pad is never opened.
  - HWS5: a second rotation is refused `Busy` while one is in progress, leaves the store and
    the stick untouched, and the genuine stick is not compromised afterwards.
  - HWS6: enrolment waits for a running rotation.
  - HWS9: a stick found but refused for I/O ends the request without FIDO2, and a running
    rotation makes a retry `Unavailable`/`RateLimited`.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **Stick without the face:** `stick_step` is reached only with `plain_stick` and a
  daemon-derived `FaceOutcome::Matched`. `decide` takes `PlainStick` only in `KeyAndFace` with
  a matched face. `plain_stick` outside `key_and_face` is a startup error. → PASS
- **`PadProof::factor` bypass:** `CommittedStick` has private fields, no `Clone`, and is built
  only by `commit_stick`, which now also requires the proof's own pending digest. A cloned
  `PadProof` cannot commit twice: after the first commit the pending digest is `None`, so the
  second gets `NoPendingRotation`. → PASS
- **MAJOR-1 replay, the interleaving of the first review:**
  - A holds `.stick-lock` while its write hangs.
  - Retry B: the daemon `try_lock_owned` fails, giving `Unavailable`/`RateLimited` before
    anything is read.
  - Another process, or a test without the daemon guard: `stick_lock` waits at most 2 s and
    returns `Busy`, giving `Unavailable`/`RateLimited`.
  - The pad is read only under the lock, so no second verify can retire A's pending digest.
  - Even without the lock, a commit for a superseded rotation now gets `Superseded`, which is
    refused (HWS2).
  - → PASS
- **Lock ordering:**
  - `unlock_with_stick` calls `store.load()` (no lock) and `locate` before `stick_lock`, then
    takes the store `.lock` inside `update` while holding `.stick-lock`.
  - `enroll_stick` takes `.stick-lock`, then `load` and `update`, in the same order.
  - No code path takes `.lock` and then `.stick-lock`. Both flocks have a bounded 2 s wait, so
    even a mistaken inversion could not deadlock forever.
  - flock is per open file description, so two threads of the daemon exclude each other (HWS5
    exercises this in-process).
  - → PASS
- **Guard lifetime:**
  - The owned guard lives in the closure. It is dropped when the closure returns, on unwind,
    and when the runtime drops a not-yet-started blocking task.
  - It can be held "forever" only by a thread stuck in the kernel. In that case every
    plain-stick request is refused, which fails closed (ADR item (8) already lists the hung
    thread). See MINOR-1 for the cross-account effect.
  - → PASS (fail-closed)
- **Does `Busy` or `Superseded` become success?**
  - `Store(Busy)` gives `Unavailable`/`RateLimited`.
  - `Pad(Superseded)` falls into the generic `Pad(error)` arm, giving `Deny`/`PolicyRefused`.
  - Neither reaches `decide`.
  - → PASS

### PAM Concurrency & Deadlines
- `crates/pam` is untouched. The stick step stays under `timeout(connection_timeout)`. The
  flock waits run inside the blocking thread, so the request is still bounded.
  `try_lock_owned` never waits. → PASS

### Panic Safety & Fail-Closed
- The new code has no `unwrap`, `expect`, `panic!` or unchecked indexing.
  `u64::try_from(entry.size).unwrap_or(u64::MAX)` is total and maps a negative size to "too
  large".
- A missing `/proc` makes the open fail, so the stick is refused. → PASS

### Test Integrity & Anti-Weakening
- Section 2. The new tests would fail against the pre-fix code:
  - HWS5 needs `Busy`.
  - HWS2 needs `Superseded`.
  - The FIFO test needs the pre-open `fstatat`: before the fix, an `O_NONBLOCK` open of a FIFO
    would succeed and then fail as `WrongType`, so it also guards the order through the
    invariant.
- The daemon's owned-guard path (a real timeout while the thread still runs) is only covered
  through the adapter lock (SUGGESTION-1).

### Memory, Bounds & Secrets
- **`/proc/self/fd/<fd>/<name>` safety:**
  - The `/proc/self/fd/<fd>` magic link resolves to the pinned directory itself, not to its
    path, so a renamed parent or a swapped mount point is not re-resolved.
  - The last component is opened with `O_NOFOLLOW`, so a symlink there gives `ELOOP`, which
    maps to `Symlink`. `<name>` is a fixed constant.
  - `/proc/self` is the thread-group leader, whose descriptor table is shared by the
    `spawn_blocking` thread.
  - Between `fstatat` and the open, the entry could be swapped. The descriptor is then checked
    for a regular file, the same inode and the volume's device, and the read stays bounded (an
    `O_NONBLOCK` FIFO open cannot block). Device nodes are covered by `nodev` automounts and
    `DevicePolicy=closed`.
  - → PASS
- **Writes:** `unlinkat` and `renameat` operate relative to the pinned descriptor, and
  `create_new` with `O_NOFOLLOW` goes through procfs. The read-back uses the same pinned
  descriptor. → PASS
- **Secrets:** the `PadProof` `Debug` output redacts `pending` (asserted by HWS2). Logs remain
  fixed classes. → PASS

### Supply Chain & Automation
- No manifest, `deny.toml`, CI or script change. → PASS

### English-Only Policy
- Everything is in English. → PASS

## 4. Detailed Findings & Action Items

- **[MINOR-1]** `crates/daemon/src/hwkey_unlock.rs` (`stick_step`, `try_lock_owned` on
  `stick_busy`): the guard is global and is taken before `locate`.
  - While any plain-stick rotation runs, normally for milliseconds but indefinitely if a stick
    write hangs in the kernel, a concurrent key request of *another* account is refused with
    `Unavailable`/`RateLimited`.
  - That refusal happens even when that account has no stick mounted and would have used its
    FIDO2 key.
  - It fails closed (password prompt) and never grants access, but a hung stick of one user
    blocks the FIDO2 unlock of every user.
  - Suggested follow-up: key the guard by stick (`KeyId`), or check that the requesting
    account has a mounted stick before taking it, and document the hung-thread effect in ADR
    item (8).
- **[MINOR-2]** `crates/hwkey-adapter/src/stick.rs` (`PinnedDir::open`): the pinned directory is
  checked for the volume's device, but not for being the filesystem root.
  - A swapped intermediate component of a user-writable mount path (an fstab `user` mount)
    could pin a sub-directory of the same stick.
  - This gives no elevation, because whoever can do that controls the stick's content anyway.
  - Suggested hardening: compare the descriptor's inode with that of the root of the mount,
    or open the mount point through its parent's descriptor.
- **[SUGGESTION-1]** `crates/daemon/tests/it/hwkey_unlock_tests.rs`: add a test where the stick
  step really times out (a short `connection_timeout` with a blocked rotation) and a retry
  arrives while the thread still holds `stick_busy`. The current HWS9 test holds only the
  adapter lock.
- **[SUGGESTION-2]** `crates/hwkey/src/record.rs` (`confirm_stick_written`): the unbound
  confirm API (`PadState::confirm`) is still public and used only by tests. Consider making it
  `#[doc(hidden)]` or test-only, so that production code cannot reintroduce an unbound commit.

## 5. Final Verdict

**VERDICT: APPROVED**
