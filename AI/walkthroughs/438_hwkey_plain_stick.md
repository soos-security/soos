# Walkthrough 438 — Physical security key: plain-stick I/O

- **Date**: 2026-12-18
- **Issue**: GitHub #817 (fourth PR) — **Branch**: `feat/hwkey-plain-stick`
- **Owner rules**: a plain USB stick is a second factor with the face only, never alone; a copy
  is detected after a rotation; an unreadable sysfs never locks
- **ADR**: 2026-12-18 "Physical Security Key Plain-Stick I/O" (amends item (10) and the PR 4
  line of item (14) of ADR 2026-12-12 "Physical Security Key Unlock (FIDO2) and Lock on
  Removal")
- **Spec**: `AI/architect_spec_hwkey_plain_stick.md`
- **Matrix criteria**: HWS1–HWS10

## 1. Context

PR 1 (walkthrough 410) shipped the pure rotating pad of the plain stick and its clone detection,
with no I/O. PRs 2 and 3 wired the FIDO2 key. This PR makes the plain stick usable: the pad file
on a real stick, its enrolment, and the daemon step that accepts it together with the face.

## 2. Change

- **Pure crate** (`soos-hwkey`): `VolumeId` (the filesystem UUID, never a path) binds a stick
  record (`CredentialRecord::plain_stick_on`, a new `volume` field in the store line; no stick
  record existed before, so nothing migrates); two active sticks never share a volume
  (`can_enroll_stick`, `enroll`); `sticks(user)`; `commit_stick(&PadProof) -> CommittedStick`,
  the only stick factor of `decide` (`PadProof::factor` is removed, as `UnlockProof::factor`
  was in PR 2); `PadSecret` is wiped on drop without a new dependency.
- **Adapter** (`soos-hwkey-adapter::stick`): `StickLocator` finds the mounted filesystem through
  the by-uuid link, the sysfs `dev` file and the daemon's own mountinfo, all bounded and
  read-only; nothing is mounted. `StickMount` reads and writes `.soos-hwkey-pad` with
  `O_NOFOLLOW`, on the volume's device only (`st_dev`), atomically, and reads the pad back.
  `unlock_with_stick` persists the verification (a detected copy included), writes the next pad,
  then commits. `enroll_stick` writes pad 0 first and the record second, and puts the old pad
  file back if the store then refuses.
- **Admin CLI**: `soos-admin key enroll-stick --user --label --uuid --accept-copy-risk` (root)
  always prints the copy warning and refuses without the acknowledgement.
- **Daemon**: `[hwkey] plain_stick` (off; a startup error outside `key_and_face`); in
  `key_and_face`, after a matched face, `KeyUnlock::run` tries a mounted stick of the account
  first (blocking I/O bounded by `connection_timeout`); a found stick decides, none found runs
  the FIDO2 relay unchanged. No PIN and no PAM conversation.

## 3. Decisions taken (safest option, recorded in the ADR)

1. The daemon never mounts: untrusted filesystems stay away from a root mount call.
2. A stick counts only after its rotation is confirmed on the stick, so a copy cannot be reused
   without a rotation.
3. A detected copy is persisted even though the attempt fails (the store update returns the
   verdict inside `Ok`, because a failed change writes nothing).
4. `plain_stick` outside `key_and_face` stops the daemon at startup instead of dropping the key
   unlock (which would have turned `key_only` into face-only).
5. A stick found and refused is final for that request; only "no stick mounted" goes on to the
   FIDO2 relay.

## 4. Test contract changes

- HWK6 `mode_tests::stick_proof`: old — returned the `PadProof` of `verify_stick`, used through
  `PadProof::factor`; new — commits it with `commit_stick` and returns the `CommittedStick`.
  Setup only; every assertion is unchanged.
- HWK29 harness (`hwkey_unlock_tests.rs`): new `plain_stick` and `stick_enrolled` options (both
  off for the existing tests), a `StickFixture`, and `KeyUnlock::with_stick_locator`. Setup only.

## 5. Verification

- `cargo test -p soos-hwkey` (HWS1–HWS2 and HWK1–HWK7), `-p soos-hwkey-adapter --all-features`
  (HWS3–HWS6), `-p soos-admin-cli --test it key_command` (HWS7), `-p soos-daemon --test it hws`
  and `hwk` (HWS8–HWS9, HWK29–HWK36 unchanged), `-p soos-invariants --lib hwk` / `hws` (HWS10,
  HWK13–HWK16, HWK30) and `daemon_doc`.
- The full workspace gate before the commit (fmt, clippy `-D warnings`, `cargo test --workspace
  --all-targets --all-features`).

## 6. Candid review of 2026-12-18 (CHANGES_REQUESTED) addressed

- **MAJOR-1** (concurrent rotations after a timeout): the blocking thread owns the daemon's
  stick guard for its whole life; `unlock_with_stick` and `enroll_stick` hold the new
  `CredentialStoreFile::stick_lock` (`.stick-lock`, `flock`, 2 s) from the pad read to the
  commit; `PadProof` carries the digest of its pending pad and `commit_stick` refuses another
  attempt's rotation (`PadError::Superseded`). Tests: `test_hws2_a_proof_commits_only_its_own_rotation`,
  `test_hws5_a_second_rotation_never_interleaves_with_a_stuck_one`,
  `test_hws6_enrolment_waits_for_a_running_rotation`, `test_hws9_a_running_rotation_refuses_a_retry`,
  `test_hws9_a_found_stick_refused_for_io_ends_the_request` (SUGGESTION-1).
- **MINOR-1 / SUGGESTION-2**: one pinned directory descriptor per read or write, `fstatat`
  before any open, `unlinkat` and `renameat`, opens through `/proc/self/fd/<fd>/`;
  `test_hws4_a_fifo_pad_is_never_opened`.
- **MINOR-2**: the ADR (item (8), and item (9) of the first hwkey ADR), `Docs/HWKEY_CRATE.md`,
  `Docs/DAEMON.md` and the enrolment warning now say that a plugged stick needs no action, so
  against the owner's own processes it adds nothing to the face, and that a FAT stick mounted
  for the owner can be read and copied by them.
- No existing assertion changed; HWS7 gained two warning needles, HWS10 new invariants.

## 7. Left for PR 5

The setup Advanced mode (with the clone warning) and the `ReadWritePaths` drop-in for the stick
mounts next to the hidraw one, `soos-admin status` and the GUI, the hardware check, and the
review MINORs of PR 3. The stick has no lock on removal.
