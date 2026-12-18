# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/hwkey-setup-status`
- **Base (merge-base)**: `49579ea8`
- **Reviewed-Diff-Fingerprint**: `538467a913765381b0c31809b3529c310c82974c33bc82bfac837fb4bd4ee44c`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md,
  AI/walkthroughs/439_hwkey_sandbox_and_review_follow_ups.md, Cargo.lock, Docs/DAEMON.md,
  Docs/HWKEY_ADAPTER_CRATE.md, Docs/HWKEY_CRATE.md, Docs/PACKAGING_AND_PROVISIONING.md,
  crates/admin-cli/Cargo.toml, crates/admin-cli/src/hwkey.rs, crates/admin-cli/src/main.rs,
  crates/admin-cli/tests/it/key_command_tests.rs, crates/daemon/src/hwkey_unlock.rs,
  crates/daemon/tests/it/hwkey_unlock_tests.rs, crates/hwkey-adapter/Cargo.toml,
  crates/hwkey-adapter/src/stick.rs, crates/hwkey-adapter/src/store_file.rs,
  crates/hwkey-adapter/tests/it/stick_tests.rs, crates/hwkey/Cargo.toml, crates/hwkey/src/pad.rs,
  crates/hwkey/src/record.rs, packaging/hwkey/hwkey-fido2.conf, packaging/hwkey/hwkey-stick.conf,
  tests/invariants/src/hwkey_crate_contract.rs, tests/invariants/src/hwkey_sandbox_contract.rs,
  tests/invariants/src/hwkey_stick_contract.rs, tests/invariants/src/lib.rs

## 1. Executive Summary

GitHub #817 PR 5 (first part): per-stick daemon claim and per-stick rotation lock file, prune of
stale lock files from `soos-admin key purge`, a mount-root check (parent on another device plus
`mnt_id` of the open descriptor equal to the mount table line) in the production locator, a second
PIN-retries read right before the PIN hash reaches the key, the proof-less
`confirm_stick_written` gated behind `cfg(test)` / a dev-only `test-support` feature, two systemd
drop-ins shipped but not installed, and a `Key Removal Lock:` line in `soos-admin status`.

No path from an error to `Allow` was found, no panic in production paths, no secret in logs, and
the test-only feature does not reach any normal (release) build. Two MINOR robustness findings and
two SUGGESTIONS are recorded; none blocks.

Verification run (shared target, build lock held): `cargo test -p soos-hwkey --all-features`
(ok), `-p soos-hwkey-adapter --all-features` (76 ok), `-p soos-daemon --test it -- hw` (32 ok),
`-p soos-admin-cli --test it -- key_command status` (105 ok), `-p soos-invariants --lib hw`
(19 ok). `cargo tree -e features,normal -i soos-hwkey --workspace` shows no `test-support`; only
the `-e features` (dev edges included) tree of `soos-admin-cli` shows it, through its
`[dev-dependencies]`.

## 2. Test Changes

Mechanical listing (frozen patch):

- Test files touched: `crates/admin-cli/tests/it/key_command_tests.rs` (additions only),
  `crates/daemon/tests/it/hwkey_unlock_tests.rs`, `crates/hwkey-adapter/tests/it/stick_tests.rs`
  (additions), `tests/invariants/src/hwkey_crate_contract.rs`,
  `tests/invariants/src/hwkey_sandbox_contract.rs` (new), `tests/invariants/src/hwkey_stick_contract.rs`,
  `tests/invariants/src/lib.rs` (module registration).
- Removed/changed checks:
  - `hwkey_crate_contract.rs` (HWK14): `!manifest.contains("[features]")` replaced by an exact
    features table `["default = []", "test-support = []"]` plus a new, stricter check that no
    normal dependency line enables `test-support`. Justified: the review of PR 4 asked to make the
    proof-less confirmation test-only, which needs exactly this feature; the replacement is
    exact-match, not a loosening to "any features".
  - `hwkey_stick_contract.rs` (HWS10): `store.stick_lock()` anchors become
    `store.stick_lock(&key_id)` and the signature anchor `unlock_with_stick<G>(`. The ordering
    assertion (lock before pad read) is unchanged. Justified by the API change (per-stick lock).
  - `hwkey_unlock_tests.rs`: `h.store.stick_lock()` becomes `stick_lock(&stick_key_id())` (same
    held-lock scenario), and the harness gains two options whose defaults equal the old values
    (5000 ms connection timeout, adapter default lock timeout). Setup-only; assertions untouched.
- No new `#[ignore]`, `should_panic`, tolerance or inline test module changes.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Two rotations of one stick interleaving in the daemon: the claim is taken inside the blocking
  thread after locate and held until `unlock_with_stick` returns; a timed-out request leaves the
  thread holding the claim; a retry on the same key id gets `Busy` -> `Unavailable/RateLimited`
  before any read. One record per volume (`can_enroll_stick` and `enroll` reject a duplicate
  volume), so inside the unlock path key id == physical stick. PASS.
- Enrolment vs unlock / enrolment vs enrolment of the same physical volume under different key
  ids: the lock is now keyed on the key id, and `enroll_stick` uses the new random key id, so it no
  longer serializes with an unlock of the old record of that volume or with a second concurrent
  enrolment of the same volume (the old global lock did). Traced outcomes: a losing concurrent
  enrolment's `restore(previous)` can put back an older pad over the winner's, or an in-flight
  unlock of a just-removed record can overwrite the new pad; the next unlock is a `Mismatch`
  refusal (availability only; commit still needs the record's own proof, the key id in the pad
  must match). FINDING MINOR-1.
- Prune vs rotation: stale = key id absent from the store (read under the store lock) or the legacy
  name; a held lock (zero-timeout `flock` fails) is kept. Classic unlink-while-locked race (a
  waiter on the unlinked inode and a newcomer on a fresh inode both "hold" the lock) only affects a
  key id that is absent from the store, i.e. a fresh enrolment's random id (no other contender) or
  a rotation of a purged key, which fails `UnknownKey` in phase 1 before any write. Benign.
  FINDING SUGGESTION-1 (document or re-check the inode after locking).
- Lock file name injection: the name is `.stick-lock-` + `KeyId::to_hex()` (32 lowercase hex
  digits); prune parses with `KeyId::parse` (exact 32 lowercase hex), skips non-files and
  non-UTF-8 names, bounds entries to 1024, in a root `0700` directory. PASS.
- Mount-root check: `..` via `fstatat` on the pinned fd must be on another device (or the same
  inode: namespace root), and the `mnt_id:` of `/proc/self/fdinfo/<fd>` (read bounded to 4096
  bytes with `O_NOFOLLOW` on the last component, canonical decimal) must equal the id of the
  mount table line whose root is `/`. A subdirectory has `..` on the same device; a mount swapped
  in after the lookup has another mount id; a bind mount of a subdirectory has a non-`/` root and is
  never selected. The daemon unit sets neither `ProcSubset=pid` nor `ProtectProc`, and `fdinfo`
  is per thread group, so the read works from a blocking thread. Any parse failure fails closed
  (`NotMountRoot`). PASS.
- PIN retries floor: the second read runs under the device lock right before
  `relay_pin_token`; below floor -> `Deny/PolicyRefused` after `forget(nonce)`; a read error maps
  through `OpenError::Key` -> `key_error`, same as the first read. `getPinRetries` does not
  regenerate the authenticator key agreement, so the relayed hash stays valid. PASS.
- Status line: `removal_summary_of` matches exact enum strings written by the daemon
  (`lock_on_removal=<state>\n`), anything else is "unknown (invalid status file)"; no content is
  echoed. PASS.
- Drop-ins: `DeviceAllow=char-hidraw rw` grants every hidraw node (keyboards and mice included:
  a compromised root daemon could read raw HID reports) because the cgroup device controller
  works per major number; no narrower static form exists, and the comment states it. The unit
  has no `PrivateDevices=`, so the drop-in is sufficient. `ReadWritePaths=-/run/media -/media`
  is the narrowest static form for the per-user automount directories, but `/media` is also used
  by some admins for fixed data disks. FINDING MINOR-2 / SUGGESTION-2 below.

### PAM Concurrency & Deadlines
- No change in `crates/pam`. The daemon stick step stays bounded by `timeout(bound, task)`; the
  extra retries read is bounded by the same `step_timeout` deadline. PASS.

### Panic Safety & Fail-Closed
- `StickClaim::take` returns `None` on a poisoned mutex (refusal); `Drop` uses `into_inner`, no
  panic. No `unwrap`/`expect`/indexing added in production code. `purge` ignores
  `prune_stick_locks` errors only after the purge itself succeeded (an empty file left behind).
  Every new error (`Busy`, `NotMountRoot`, `LowRetries`) maps to `Unavailable` or `Deny`. PASS.

### Test Integrity & Anti-Weakening
- See section 2. HWP tests can fail against plausible wrong implementations (claim before locate:
  HWP5 asserts an unmounted account reaches FIDO2 while a stick hangs; mount-root check off in
  `system()`: HWP7 static contract plus HWP2 runtime tests with a real mount line). PASS.

### Memory, Bounds & Secrets
- `fdinfo` read bounded (4096), status file bounded (64), prune bounded (1024 entries), claim set
  bounded by enrolled sticks. Logs carry constants only (`min_retries`), no key id, path, PIN
  hash or pad. PASS.
- Feature leak: `test-support` is enabled only from `[dev-dependencies]` (hwkey self, adapter,
  admin-cli); resolver 2 keeps dev-dependency features out of `cargo build --release --workspace`
  (the build of `scripts/install.sh` and the package scripts), confirmed with `cargo tree -e
  features,normal`. A `--all-targets` build would unify it, but no release path uses that, and
  HWK14 now rejects any normal dependency line that names the feature. PASS.

### Supply Chain & Automation
- `Cargo.lock` gains only the self dev-dependency edge of `soos-hwkey`. No new crate. PASS.

### English-Only Policy
- All code, comments, docs and drop-in comments are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/hwkey-adapter/src/stick.rs:724` — `enroll_stick` locks the new random key
  id, and `unlock_with_stick` (`stick.rs:655` onward) locks the record's key id: the rotation lock
  is no longer keyed on the physical stick, so two concurrent enrolments of the same volume, or an
  enrolment racing an in-flight unlock of a just-removed record of that volume, can overwrite each
  other's pad (the loser's `restore(previous)` included). Outcome is availability only (the next
  unlock is a `Mismatch` refusal; the owner re-enrols), never an `Allow`. Correction for a
  follow-up: key the cross-process rotation lock on the volume (e.g. a digest of `VolumeId` in
  the file name) or also take the volume lock in `enroll_stick`.
- **[MINOR]** `packaging/hwkey/hwkey-stick.conf:12` — `ReadWritePaths=-/run/media -/media` also
  makes fixed disks an admin mounted under `/media` writable to the root daemon. Acceptable since
  the daemon writes only the checked pad file, but the installer slice should consider
  per-user paths (`/run/media/<user>`, `/media/<user>`) generated for the enrolled users when the
  drop-in is installed.
- **[SUGGESTION]** `crates/hwkey-adapter/src/store_file.rs:232` — unlink of a locked lock file
  lets a waiter that opened the old inode and a newcomer on a fresh inode both hold "the" lock.
  Benign today (only key ids absent from the store are pruned), but `lock_named` could compare the
  locked fd's inode with the path's after locking and retry on mismatch, making the lock robust
  regardless of what prune removes.
- **[SUGGESTION]** `packaging/hwkey/hwkey-fido2.conf:11` — `char-hidraw rw` exposes every HID
  device to the daemon; documented as unavoidable with `DeviceAllow=`. A future hardening could
  add a udev rule giving FIDO hidraw nodes a dedicated group so the daemon's access path is
  auditable.

## 5. Final Verdict

**VERDICT: APPROVED**
