# Architect Spec — Plain-Stick I/O (PR 4 of #817)

- **Issue**: GitHub #817 — **Branch**: `feat/hwkey-plain-stick` — **Walkthrough**: 438
- **ADR**: 2026-12-18 "Physical Security Key Plain-Stick I/O" (amends item (10) and the plan of
  item (14) of ADR 2026-12-12 "Physical Security Key Unlock (FIDO2) and Lock on Removal")
- **Matrix**: HWS1–HWS10
- **Owner rules in force**: a plain USB stick (not FIDO2) is a second factor **with the face**
  only, never alone; a copy is detected after a rotation; an unreadable sysfs never locks.

## 1. Scope

1. Pure crate (`soos-hwkey`): the stick record is bound to the filesystem UUID of the stick
   (`VolumeId`); `CommittedStick`, the only stick factor `decide` takes, built only once the
   rotated pad is confirmed on the stick (`CredentialStore::commit_stick`); `PadProof::factor`
   is removed; `CredentialStore::sticks(user)`; `PadSecret` is wiped on drop.
2. Adapter (`soos-hwkey-adapter::stick`): `StickLocator` (filesystem UUID → block device →
   mount point, read-only lookups in `/dev/disk/by-uuid`, `/sys/class/block` and
   `/proc/self/mountinfo`, all bounded), `StickMount` (pad file read and atomic write with
   `O_NOFOLLOW` and a device identity check), `unlock_with_stick` (the two-phase rotation),
   `enroll_stick`.
3. `soos-admin key enroll-stick --user --label --uuid --accept-copy-risk` (root).
4. Daemon: `[hwkey] plain_stick` (boolean, off; a startup error outside `key_and_face`), and the
   stick step of `KeyUnlock::run` in `key_and_face` after a matched face.

Out of scope (PR 5): setup Advanced mode and its clone warning, the `ReadWritePaths` drop-in for
the stick mounts, GUI and `soos-admin status`, the hardware check, the PR 3 review MINORs. The
stick has no lock on removal.

## 2. Types

| Item | Rule |
|---|---|
| `VolumeId` | `[A-Za-z0-9][A-Za-z0-9-]{0,63}`; the filesystem UUID as `blkid` prints it; a locator, not a secret (a `dd` copy has the same UUID) |
| `CredentialRecord::plain_stick_on(key_id, user, label, volume, first)` | the stick record of production; `plain_stick` stays and builds an unbound record the daemon never uses |
| stick codec line | `stick <key-id> <user> <label> <status> <volume\|-> <generation> <current> <pending\|-> <history\|-> <ok\|compromised>` |
| `CredentialStore::enroll` | two active sticks never share a volume (`DuplicateCredential`) |
| `CredentialStore::sticks(user)` | active, not compromised, bound sticks of `user`: `(KeyId, VolumeId)` |
| `CredentialStore::commit_stick(&PadProof) -> Result<CommittedStick, PadError>` | confirms the pending rotation of the proof's key and user; the only source of a stick `KeyFactor` |
| `StickLocator::{system, new, locate}` | `NotPresent` when the UUID has no link, is not mounted, or the mount root is not `/`; mountinfo at most 1 MiB and 8192 lines, sysfs `dev` at most 32 bytes |
| `StickMount::{read_pad, write_pad, remove_pad}` | `<mount>/.soos-hwkey-pad`; `O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK`, regular file, `st_dev` equal to the volume's device, at most `MAX_PAD_FILE_LEN` bytes; write = stale temp unlinked, `create_new` temp, `sync_all`, `rename`, directory sync, read back |
| `unlock_with_stick(store, locator, user, next) -> StickOutcome` | `NotPlugged`, `Unlocked(CommittedStick)` or `Refused(StickRefusal)`; the verification result (clone included) is persisted before the stick is written, the confirmation only after the read back |
| `enroll_stick(store, locator, request) -> KeyId` | pad generation 0 written first, then the record; on a store failure the pad file is removed; nothing stored on any failure |

## 3. Audit constraints

1. No `unwrap`/`expect`/indexing panics in production code of the daemon path.
2. Every read is bounded before allocation (pad 256 bytes, mountinfo 1 MiB, sysfs 32 bytes).
3. The pad file and its temporary file are opened with `O_NOFOLLOW`; the opened file's `st_dev`
   must equal the volume's device; the daemon never mounts anything.
4. Pad bytes (file content, encoded text, read buffers) are zeroized; `PadSecret` is wiped on
   drop; nothing is logged in the crates; the daemon logs enums only (no UUID, key id, user).
5. A clone detection is persisted even though the attempt fails.
6. The stick step runs only with `plain_stick` (therefore `key_and_face`) after a matched face;
   `decide` takes only a `CommittedStick`.
7. The blocking stick I/O runs in `spawn_blocking` under `connection_timeout`; a timeout refuses.
8. (Review MAJOR-1) One rotation at a time: the blocking thread owns the daemon's stick guard,
   the adapter holds `stick_lock` from the pad read to the commit, and `commit_stick` confirms
   only the proof's own pending digest.
9. (Review MINOR-1) Entry operations relative to one pinned directory descriptor; `fstatat`
   before any open.

## 4. Tests (red first)

HWS1–HWS2 (`crates/hwkey/tests/it/stick_tests.rs`), HWS3–HWS6
(`crates/hwkey-adapter/tests/it/stick_tests.rs`), HWS7 (`key_command_tests`), HWS8–HWS9
(`crates/daemon/tests/it/hwkey_unlock_tests.rs`), HWS10
(`tests/invariants/src/hwkey_stick_contract.rs`).
