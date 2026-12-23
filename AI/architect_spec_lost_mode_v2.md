# Architect Spec — Lost Mode v2: Persistent Latch, Lock on Arming, Remote Unlock Refused, Lock-Screen Sign (GitHub #908)

Branch (PR 1): `feat/lost-mode-persistent-lock`. GitHub-only issue (no backlog id): not registered in
`scripts/sync_issue.py`; the commit carries `Refs #908` (PR 1) and `Closes #908` (last PR).

## 0. Owner decisions (2026-12-23, binding; posted on #908)

1. **Persistent latch.** The latch survives a reboot, on persistent root-owned storage; only
   `sudo soos-admin lost-mode clear` removes it. A daemon restart keeps it. Migration of the existing
   tests that pin the `/run/soos/lost-mode` location and "a reboot clears it" is authorized, strictly
   limited to this change, each migrated assertion at least as strict.
2. **Lock on arming.** Arming (phone, CLI, dead-man rule) locks the session(s) at once. A failed lock
   call never prevents the latch from arming.
3. **Remote unlock refused.** While the latch is armed the daemon refuses the remote unlock permit
   kinds 5 (`RemoteUnlockPermit`) and 8 (`RemoteUnlockGate`, PR #909). No new oracle: the companion
   reuses an existing refusal class and wording.
4. **Lock-screen sign, discreet by default** (PR 2, section 6).
5. Not coded: dead-man rule on by default; persisting the dead-man countdown across reboots.

## 1. Delivery split

- **PR 1** (this branch): sections 2–5 — persistence and upgrade path, lock on arming, remote unlock
  refusal, ADR amendment covering all five decisions, docs (REMOTE_COMPANION §2m, DAEMON `[lost_mode]`,
  recovery steps, "phone and PC both lost"), matrix rows LMV1–LMV16, walkthrough.
- **PR 2** (`feat/lost-mode-lock-screen-sign`): section 6 — the sign. It gets its own revision of
  section 6 and its own plan evaluation before its tests are written.

## 2. Persistent latch (decision 1)

### 2.1 Location

- New directory `/var/lib/soos/latch`, mode `0750`, owner `root`, group = the group of the daemon
  runtime directory (`/run/soos`, `root:soos` in production). Latch file `/var/lib/soos/latch/lost-mode`
  (same name `LOST_MODE_FLAG`, same creation mode constant `0640`, masked by the unit's `UMask=0077`).
- Why not `/etc/soos`: caveat G302-05 (the daemon never writes `/etc/soos`); pinned by
  `test_pphy02_lost_mode_does_not_reference_etc_soos` (unchanged).
- Why not directly in `/var/lib/soos` (`0755`): that would widen who can read the state from the
  `soos` group to every local account. Why not `/var/lib/soos/state` (`0700 root:root`): `soos-admin
  lost-mode status` without sudo (a `soos` member) must keep working.
- Unit sandbox: `/var/lib/soos` is already the daemon's `StateDirectory=` and in `ReadWritePaths=`
  of both `packaging/soos-daemon.service` and `nix/module.nix`; `/var/lib/soos/latch` is not under
  `ReadOnlyPaths=/var/lib/soos/models` nor any `InaccessiblePaths=`. **No unit directive changes and
  nothing is widened.** A new invariant ties the code constant to both unit definitions (LMV11).
- `RuntimeDirectoryPreserve=yes` stays: `/run/soos` still holds the dead-man stamp, the legacy latch
  of an upgrade and the status files.

### 2.2 `soos-presence-core::lost_mode` (pure probe + the one write; no new write primitive)

```rust
pub const LOST_MODE_STATE_DIR: &str = "/var/lib/soos/latch";
pub const LOST_MODE_STATE_DIR_MODE: u32 = 0o750;

pub struct LostMode { dir: PathBuf, state_dir: Option<PathBuf> }   // Debug, Clone
impl LostMode {
    pub const fn new(dir: PathBuf) -> Self;               // unchanged: runtime dir, state_dir None
    pub fn with_state_dir(self, dir: PathBuf) -> Self;    // production: LOST_MODE_STATE_DIR
    pub fn dir(&self) -> &Path;                           // unchanged: runtime dir (dead-man stamp)
    pub fn state_dir(&self) -> Option<&Path>;
    pub fn latch_dir(&self) -> &Path;                     // state_dir, else dir
    pub fn is_engaged(&self) -> bool;                     // see below
    pub fn arm(&self) -> Result<LostModeArm, PresenceError>; // create_new in latch_dir()
    pub fn adopt_runtime_latch(&self) -> Result<Option<LostModeArm>, PresenceError>;
}
pub struct LostModeLockEdge { .. }  // section 3.1
```

- `is_engaged`: `true` when `<state_dir>/lost-mode` **or** `<dir>/lost-mode` exists as any entry, or
  either `symlink_metadata` fails with anything other than `NotFound` (fail closed, PAM-02 rule; the
  body keeps `symlink_metadata` and `ErrorKind::NotFound` so `test_pam02_*` keeps holding). Without a
  state dir: exactly today's behaviour (every existing test keeps its meaning).
- `arm`: the single existing `OpenOptions` create-new block, on `latch_dir()` (the only write of the
  file, `test_pau_presence_code_never_writes` unchanged).
- `adopt_runtime_latch` (upgrade path): with a state dir and a runtime latch that probes engaged
  (same fail-closed probe), calls `arm()` and returns `Some(outcome)`; otherwise `Ok(None)`. The
  runtime latch is never removed by the daemon; `is_engaged` keeps honouring it until root clears
  it or the boot clears `/run`. So a latch armed under `/run` before the upgrade is never lost, even
  if the adoption write fails (then the daemon logs one `warn`).
- `PresenceSwitch::with_lost_mode(LostMode)` (new builder; `with_runtime_dir` kept for the existing
  tests): the presence stop clause probes the same latch object as the dispatcher.

### 2.3 `soos-daemon` — `lost_mode_guard` module (new file `crates/daemon/src/lost_mode_guard.rs`)

```rust
pub fn prepare_state_dir(state_dir: &Path, runtime_dir: &Path) -> Result<StateDirOutcome, ErrorKind>;
pub enum StateDirOutcome { Created, Repaired, Unchanged }
```
- `lstat(state_dir)`: `NotFound` → `DirBuilder` mode `0o750` (non-recursive: the parent
  `/var/lib/soos` is created by systemd), then the fix-up below. A symlink or a non-directory →
  `Err(InvalidInput)`; owner uid other than 0 when the daemon runs as root (`geteuid() == 0`), or
  other than `geteuid()` otherwise (harnesses) → `Err(PermissionDenied)`. Never follows a symlink
  (`symlink_metadata` before every `set_permissions`/`chown`; the parent is root-only).
- Fix-up: mode bits other than `0o750` → `set_permissions(0o750)`; group other than the gid of
  `runtime_dir` (when `runtime_dir` stats) → `std::os::unix::fs::chown(state_dir, None, Some(gid))`
  (a failed re-grouping is a warning, the directory stays root-only: never wider). Returns `Repaired`.
- Never fails the daemon start: `main.rs` logs one `warn` (error kind only, no path) and continues;
  the latch probe stays fail-closed per file.
- Lock task (section 3.2) lives in the same file.

`main.rs`: `prepare_state_dir(Path::new(LOST_MODE_STATE_DIR), &socket_dir)`, then
`LostMode::new(socket_dir).with_state_dir(PathBuf::from(LOST_MODE_STATE_DIR))`, then
`adopt_runtime_latch()` (`Some(Armed)` → one `warn` "Lost mode armed before this start kept on
persistent storage"; `Err` → one `warn`). The same object is handed to the dispatcher, the dead-man
rule, the presence switch (`with_lost_mode`), the tap unlock probe and the lock task.

Dead-man rule: unchanged code. Its stamp stays `<runtime dir>/dead-man-stamp` (`latch.dir()`), on
purpose: it holds `CLOCK_BOOTTIME` nanoseconds, meaningless after a reboot. It arms the persistent
latch through `LostMode::arm`. **Consequence (reported to the owner, decision 5 keeps it open):** the
countdown restarts at every boot exactly as today; once armed, the latch now survives the reboot.

### 2.4 `soos-admin lost-mode` (`crates/admin-cli/src/lost_mode.rs`, `args.rs`, `main.rs`)

- Existing single-directory functions (`is_armed`, `arm`, `clear`, `LostModeReport::probe`) and their
  tests are kept unchanged. New:
  `pub const DEFAULT_STATE_FLAG_DIR: &str = "/var/lib/soos/latch";` (equals the daemon constant, pinned
  by LMV10), `pub struct LatchDirs { runtime: PathBuf, state: PathBuf }`,
  `is_armed_any(&LatchDirs)`, `arm_persistent(&LatchDirs)` (creates the state dir when missing: mode
  `0750`, group of the runtime dir when it stats, else root's; refuses a symlinked or non-directory
  state dir; then the create-new latch), `clear_all(&LatchDirs)` (removes both latch files; `Removed`
  when either existed), `LostModeReport::probe_dirs(&LatchDirs)` (`path` = the state latch,
  new `legacy_path: Option<PathBuf>` serialized only when the runtime latch is present).
- `status|arm|clear` gain `--state-dir` (default `DEFAULT_STATE_FLAG_DIR`); `--runtime-dir` stays.
  `arm` message: "... suspended until 'sudo soos-admin lost-mode clear' (it survives a reboot)".
  The arm prints that the daemon locks the seat sessions within a second.

## 3. Lock on arming (decision 2)

### 3.1 Pure edge (`soos-presence-core::lost_mode::LostModeLockEdge`)

```rust
pub const LOST_MODE_LOCK_ATTEMPTS: u8 = 3;
impl LostModeLockEdge {
    pub const fn new(engaged_at_start: bool) -> Self;
    pub fn observe(&mut self, engaged: bool) -> bool;   // true = lock now
    pub fn lock_result(&mut self, locked: bool);
}
```
- A transition not-engaged → engaged requests a lock (`observe` → `true`) and arms
  `LOST_MODE_LOCK_ATTEMPTS` attempts; each failed attempt (`lock_result(false)`) lets the next
  `observe(true)` ask again until the attempts are spent; a success ends them. While engaged with no
  attempt left, `observe` is `false` (no lock loop: the owner may sign in with the password and work).
  `observe(false)` resets (a later re-arming locks again). `new(true)` (armed at daemon start, e.g. after
  a reboot or a restart) requests nothing: only a transition the running daemon observes locks.

### 3.2 Daemon task (`lost_mode_guard::spawn_lost_mode_lock`)

```rust
pub const LOST_MODE_POLL_INTERVAL_MS: u64 = 1_000;
pub const LOST_MODE_LOCK_TIMEOUT_MS: u64 = 3_000;
pub fn spawn_lost_mode_lock<L: SessionLocker>(latch: LostMode, dead_man: Option<Arc<DeadManRule>>,
    locker: L, interval: Duration) -> LostModeLockTask;   // Tokio task, `stop(self)` aborts
```
- Every `interval`: `engaged = dead_man.enforce() || latch.is_engaged()` (the rule now also runs
  eagerly, so a dead-man expiry arms and locks within a second even with presence off; this only ever
  arms earlier, never later). On `observe` → `true`: `SessionLocker::lock_seat_sessions()` bounded by
  `LOST_MODE_LOCK_TIMEOUT_MS`; `info!(sessions)` on success, `warn!(error)` (enum text only) on failure.
  The poll is a probe and the lock a bounded call; no unbounded wait.
- Three arming paths, one lock: the dispatcher (`RequestKind::LostMode`, phone and any local peer),
  `soos-admin lost-mode arm` (root writes the file, no daemon call) and the dead-man rule all end in the
  same latch file; the task watches the file, so all three lock the same way. Latency ≤ 1 s + the call.
- **Which sessions**: every seat session not already locked, through the existing
  `ZbusLogind::lock_seat_sessions` (`Manager.LockSession`, lock only, never unlock): the same action as
  the walk-away lock (ADR 2026-12-12 "Proximity Gate and Walk-Away Lock") and lock on key removal
  (#817). Justification: the latch is machine-wide (it stops face for every account, owner ruling of
  2026-12-03), so every open local session is in scope; remote (SSH) sessions have no screen and keep
  running (logind locks seat sessions only); the daemon's logind client is the pinned system bus
  already allowed by both units (no new bus call kind, no new unit directive).
- A lock failure never touches the latch (the latch was written before the task sees it).
- Wired in `main.rs` after READY=1 with `ZbusLogind::new()`; stopped with the other runners on shutdown.

## 4. Remote unlock refused (decision 3)

- Dispatcher helper `fn lost_mode_refuses(&self) -> bool { dead_man.enforce() || LostMode::is_engaged }`.
  `handle_remote_unlock_permit` (kind 5) and, after the rebase on PR #909, the kind-8 handler check it
  **first** (before the key mode and the shared limit; nothing is recorded): answer
  `Verdict::Unavailable` / `ReasonClass::PolicyRefused`, `debug!` only (no journal flood).
- `soos-remote` `unlock_permit.rs`: new `UnlockPermit::LostMode` for exactly
  `(Unavailable, PolicyRefused)` on both kinds; `unlock_flow` answers it with the existing
  `403 "unlock_disabled"` (same class and wording as the kill switch, the phone text unchanged) and
  records no interval and no caller failure. An older companion maps the pair to `Protocol` → `503
  unavailable` (fail closed). An older daemon never sends it.
- No new oracle: the companion runs as a `soos` member that can already read the latch; the phone
  sees a reason it already gets for the kill switch.
- Tap unlock (#684) and the key unlock already refuse in lost mode (unchanged).

## 5. Security invariants touched

- Only adds restrictions: arming, adopting and locking never disarm; no route clears; `clear` stays
  root-only (state dir `0750`, root-owned file, root-owned dir).
- Fail closed: unreadable/odd entry in either location counts as armed; an unsafe state dir is
  refused (warning), the probe still fails closed per file.
- No `unwrap`/`expect` in production; bounded: no file content is read (presence probe only).
- No sensitive log content: kinds and counts only; no session id, no path in daemon warnings.
- Worst state = password-only baseline; any `soos` member can arm for its own UID and it now lasts
  until root clears it (ADR states it).
- BL7: daemon `src/` grows by about 250 lines, to about 19,300 (under 20,000, about 700 left); the
  pure edge lives in presence-core. PR 2 must put its new logic outside the daemon (or split first).

## 6. Lock-screen sign (PR 2, decision 4) — outline, revised before PR 2 tests

- Daemon `[lost_mode] lock_screen_sign = false` (default: discreet, nothing shown) and
  `lock_screen_contact = ""` (0..=64 chars, printable, no control or bidi characters; hard config error
  naming the key otherwise).
- New read-only `RequestKind::LostModeSign` (next free discriminant after #909) answered next to the
  other read-only kinds: a dedicated response carrying `show: bool` and the bounded contact; `show` is
  `true` only when the latch is engaged **and** the sign is on; the contact is sent only when `show`.
  Same `SO_PEERCRED` rule and per-peer quota as `LockState`; no identity, no arming time, nothing
  about face or PAD.
- `soos-lockstatus`: new opt-in flag (`--watch --lost-mode` adds a `lost_mode` object; `--lost-mode-line`
  prints one line or nothing for hyprlock); no existing output changes when the flag is absent.
- `soos-lock-widget`: steady red frame + "Lost mode: password only" + optional contact line, never a
  strobe; no lights, no ring.
- `Docs/LOCKSCREEN_WIDGET.md` new section with the hyprlock snippet (pinned by an invariant).

## 7. Revision 1 (plan evaluation of 2026-12-23, findings 1–12, and the owner requirement of 2026-12-23 on the other routes)

1. **Arming never fails where it worked before** (finding 1). `LostMode::arm` writes the persistent
   latch; when that create fails for any reason other than "already exists" and a state directory is
   wired, it creates the runtime latch instead and returns the new `LostModeArm::ArmedUntilReboot`
   (the dispatcher and the dead-man rule log one `warn`: "a reboot clears it"). `adopt_runtime_latch`
   never falls back (it only ever writes the persistent latch). The CLI does the same:
   `arm_persistent_at(&LatchDirs) -> Result<ArmLocation, _>` (`Persistent` / `RuntimeOnly`, the
   latter printed as `[WARN] ... a reboot clears it`). The single create-new block of `lost_mode.rs`
   stays the file's only write (`create_latch`).
2. **A root clear of a dead-man latch sticks** (finding 2). `DeadManRule` remembers whether its last
   evaluation saw the latch armed (`seen_engaged`, initialised from the latch at `open`); an
   evaluation that finds it cleared after having seen it armed records an owner success first
   (`record_success`, the countdown restarts, one `info` line), so neither the 1 Hz lock task nor the
   next face request re-arms it. Clearing while the daemon is stopped is not observed (documented: clear
   while the daemon runs, which is the normal case). The arming-failure warning is logged once per
   failure streak (`arm_failure_logged`).
3. **Authorized migration** (finding 3, owner decision 1): `test_pphy02_cli_status_reports_not_armed_by_default`
   and `test_pphy02_cli_status_json_reports_armed_field` gain `--state-dir <the same temp dir>` and
   nothing else (assertions unchanged, so at least as strict; the host path is never probed). No other
   existing test is edited; test helpers `crates/remote/tests/common/{intruder,ring}.rs` only gain
   optional wiring (`lost_mode`, `unlock_permit`), with defaults that change nothing.
4. **Start state of the lock edge** (finding 7): read synchronously in `spawn_lost_mode_lock` (never
   through `enforce()`), and the task is spawned in `main.rs` right after the dead-man rule, before the
   socket serves. The CLI says "A running soos-daemon locks the seat sessions within about a second".
5. **Directory preparation through one descriptor** (finding 8): daemon and CLI open the state
   directory with `O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC`, check type and owner on the descriptor, and
   narrow mode (`fchmod`) and group (`fchown`) through it; the CLI sets `0750` explicitly despite the
   umask and takes the group of the runtime directory.
6. **Owner requirement (2026-12-23): lost mode refuses only what opens a session.** Ring start and
   stop, intruder alarm arming, locate, lock, the alerts and push, and the status never read the latch
   (they do not today, and stay so): LMV15 route tests compare them with and without lost mode armed,
   and check that the lock on arming (the session turning locked) neither stops a ring in progress
   nor disarms the alarm; LMV16 pins statically that only the unlock flow asks the permit and that
   the ring, intruder and locate handlers and the lock task never name lost mode, the ring or the alarm.
7. Docs and ADR (findings 6, 10, 11): the dead-man ADR item (4) "No timer task is added" and every
   "a reboot clears it" clause are amended by the new ADR; `Docs/DAEMON.md` `[lost_mode]`,
   `Docs/REMOTE_COMPANION.md` §2m (the phone shows the kill-switch text `unlock_disabled` in lost mode;
   ring, alarm, locate, lock keep working; "phone and PC both lost" procedure; recovery steps);
   packaging note: a Debian purge removes `/var/lib/soos` and with it the latch, a plain remove keeps it.

### 7.1 Test plan (matrix rows)

| Row | Criterion | Evidence |
|---|---|---|
| LMV1 | Persistent location `/var/lib/soos/latch` (`0750`), never `/run` or `/etc`; arming writes there; it survives a cleared runtime directory (reboot) and a restart | `crates/presence-core/tests/it/lost_mode_persistence_tests.rs::test_lmv1_*` |
| LMV2 | Either location armed counts; odd entries fail closed; arming falls back to the runtime latch; no state dir = unchanged behaviour; the presence switch sees the persistent latch | same file, `test_lmv2_*` |
| LMV3 | Upgrade: a runtime latch is adopted at start, idempotent, never removed; a failed adoption still reads armed | same file, `test_lmv3_*` |
| LMV4 | Lock edge: only an observed transition locks, at most 3 attempts, re-arming locks again (property test) | same file, `test_lmv4_*`, `prop_lmv4_*` |
| LMV5 | State directory created `0750` with the runtime group; wider mode narrowed; symlink/file refused and never followed | `crates/daemon/tests/it/lost_mode_guard_tests.rs::test_lmv5_*` |
| LMV6 | Lock on arming for the daemon and CLI paths and the dead-man rule; armed-at-start does not lock; failures bounded; a root clear of a dead-man latch sticks | same file, `test_lmv6_*` |
| LMV7 | Kinds 5 and 8 answer `Unavailable`/`PolicyRefused` while armed (either location, any key mode, odd entry) and are unchanged otherwise | same file, `test_lmv7_*` |
| LMV8 | Companion maps the pair to `UnlockPermit::LostMode`, answers `403 unlock_disabled`, no `UnlockSession`, no interval or lockout consumed | `crates/remote/tests/it/lost_mode_unlock_refusal_tests.rs::test_lmv8_*` |
| LMV9 | CLI: persistent arm (dir creation, group, fallback, symlink refusal), clear of both, report of both, non-root status, root needed for arm/clear | `crates/admin-cli/tests/it/lost_mode_persistence_cli_tests.rs::test_lmv9_*` |
| LMV10 | CLI default directories equal the daemon constants | same file, `test_lmv10_*` |
| LMV11 | Both unit definitions allow the persistent directory and nothing is widened | `tests/invariants/src/lost_mode_persistence_contract.rs::test_lmv11_*` |
| LMV12 | `main.rs` wiring: prepare, state dir, adoption, one latch object everywhere, lock task; the guard never unlocks or clears | same file, `test_lmv12_*` |
| LMV13 | Dispatcher: lost mode checked first in kinds 5 and 8, debug-only refusal | same file, `test_lmv13_*` |
| LMV14 | Companion reuses `403 unlock_disabled` | same file, `test_lmv14_*` |
| LMV15 | Ring, intruder alarm, locate, lock, alerts, push and status answer the same in lost mode; the lock on arming neither stops a ring nor disarms the alarm | `crates/remote/tests/it/lost_mode_other_routes_tests.rs::test_lmv15_*` |
| LMV16 | Only the unlock reads lost mode in the companion; the lock task never touches the ring or the alarm | `tests/invariants/src/lost_mode_persistence_contract.rs::test_lmv16_*` |

## 8. PR 2 — the lock-screen sign (revision of section 6; branch `feat/lost-mode-lock-screen-sign`)

- **Setting (root, daemon)**: `[lost_mode] lock_screen_sign = false` (default: discreet) and
  `lock_screen_contact = ""`, validated at load by `soos_protocol::types::lost_mode_contact_is_valid`
  (at most 64 characters and 256 bytes; no control character, no U+2028/2029, no bidirectional or
  invisible format character); a wrong type or value is a hard config error naming the key. The
  setting lives with the root-owned daemon configuration, so no user-level process can turn the
  sign on or change the contact line.
- **Wire**: `RequestKind::LostModeSign = 9`; answer `LostModeSignResponse { version, request_id,
  marker: u16 = 0x4C4D, show: bool, contact: String }`, at most 295 bytes. The marker's varint starts
  above `0x7F` where a `Response` holds its one-byte verdict, so the two never decode as each other.
  `is_current` requires the version, the marker, a valid contact and an empty contact unless `show`.
- **Daemon** (`handle_lost_mode_sign`, about 50 lines; the decision `LostModeSign::answer` is pure in
  `soos-presence-core`): after wire validation and `SO_PEERCRED`, the lock-screen quota shared with
  `LockState` (8/s per peer UID), then `show = sign_on && latch.is_engaged()`; the contact only when
  shown. Read-only: no dead-man evaluation, no arming, no lock, `debug` logs only. With the sign off
  the answer is the same bytes armed or not (no oracle for the lock screen).
- **`soos-lockstatus --lost-mode`**: a fifth mode (the clap mode group), one bounded exchange (250 ms),
  prints the sign (`Lost mode: password only`, then the contact line) or nothing; exit 0, quiet usage
  errors, nothing on stderr. The answer must be current and bound to the request; any failure shows
  nothing (fail-off: a display, not a decision).
- **`soos-lock-widget`**: a second poller thread (every 2 s) sends the lines on change; a change forces
  one full repaint; the frame and text are painted on full repaints and kept above the alarm
  vignette on partial ones. Steady: no timer of its own, no strobe. The bitmap font gains the
  glyphs of the fixed line, the digits and `+`; a contact line with any other character is left out
  of the widget (shown in full by hyprlock and quickshell).
- **Docs**: `Docs/LOCKSCREEN_WIDGET.md` §16 (setting, reader, quickshell snippet for the owner's
  `mono-lock`, hyprlock label, widget, limits: GNOME and KDE adapters do not show it yet),
  `Docs/IPC_PROTOCOL.md` §20 and the index table, `Docs/DAEMON.md` keys and §3 row, ADR amendment,
  matrix LMS1–LMS10, walkthrough 474.
- **Tests**: LMS1–LMS2 `crates/protocol/tests/lost_mode_sign_tests.rs`; LMS3–LMS5
  `crates/lockstatus/tests/lockstatus_lost_mode_tests.rs`; LMS6–LMS7
  `crates/daemon/tests/it/lost_mode_sign_tests.rs`; LMS8 `crates/lock-widget/tests/lock_widget_lost_sign_tests.rs`;
  LMS9–LMS10 `tests/invariants/src/lost_mode_sign_contract.rs`. No existing test edited.
- **Budget**: daemon `src/` grows by about 110 lines (config and handler), to about 19,430.
- **Revision 1 (plan evaluation of PR 2)**: the widget text moves to the top of the surface (the scan
  box sits at 78 % of the height; LMS8 pins that they never meet at the usual sizes, one and two
  lines), partial repaints damage only the bands and the text block, three failed polls in a row
  are needed to hide a shown sign; the contact check becomes an allow-list (printable ASCII minus
  `< > &` for Pango labels, Latin-1, Latin Extended-A/B, Greek, Cyrillic, dashes, quotes, bullet,
  ellipsis, currency signs); the widget font gains the ASCII letters and `. , @ - / ( ) ' ! ?`; a
  daemon test covers the quota.
