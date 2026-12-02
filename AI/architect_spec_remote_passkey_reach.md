# Architect Spec — What a Remote Passkey Reaches (security review 2026-11-10, batch 4)

- **Issue**: GitHub #481 (batch 4 of the review tracked in #477); findings #517 `DPRSB-01`,
  #563 `PINT-02`, #591 `RCAM-01`, #595 `RCAMC-01`, #607 `RUNL-01`, #613 `RUNLC-01`,
  #637 `XDOC-02`. Fix-design caveat #539 `G302-04`. No `AI/BACKLOG.md` id (review-finding branch,
  not registered in `scripts/sync_issue.py`).
- **Branch**: `fix/remote-passkey-reach`
- **Base**: `0cce947`
- **Crates**: `soos-remote` (config, server, auth, challenge, camera, alerts, routes, audit,
  assets), `soos-gui` (one sentence), `scripts/setup.sh` (one status line), `Docs/`,
  `tests/physical/`, `tests/invariants`.

## 1. Scope decision per finding

| Finding | Decision | Where |
|---|---|---|
| #517 DPRSB-01 (MEDIUM) | Fix the documented wlroots recipe: exact `pkill -x` hooks, a single-instance wrapper (`flock -n`) that clears `LockedHint` on every exit path (`trap ... EXIT` plus signal traps that `exit`), PAU21 checks, troubleshooting row. New invariant. | §2 |
| #613 RUNLC-01 (INFO) | Docs only: §8 residual "a forged `LockedHint=true` makes `POST /api/lock` answer `409 already_locked`" and the troubleshooting row. The code change "always call `LockSession`" is **deferred** (owner question): it contradicts the pinned contract `test_rmc_lock_flow_and_rate_limit` (`409 already_locked`, no lock call) and caveat G302-04 asks to keep the guard. | §3 |
| #607 RUNL-01 (LOW) | Off switch `allow_lock` (default `true`) and per-path gate `allow_lock_funnel` (default `true`); the 2 s lock gate keyed per caller (tailnet, each Funnel session) instead of one global gate; the unlock limiter key and the `(Funnel, Unlock)` challenge pool counted per web session (global cap kept); one audit line per accepted remote lock. | §4 |
| #595 RCAMC-01 (LOW) | `camera_view_unlocked` (default `false`): `POST /api/camera/start` answers `409 session_unlocked` unless the owner's selected logind session is locked; a running view ends at the next `CAMERA_SESSION_CHECK_MS` check after the session unlocks. The daemon-side mirror is **deferred** (needs a D-Bus `LockedHint` read in the dispatcher; L). | §5 |
| #637 XDOC-02 (LOW) | `soos-remote` honours `/etc/soos/disabled` (any entry counts, `lstat`, an error other than `ENOENT` fails closed, re-checked on every request) on unlock options, unlock (before the assertion and again right before `UnlockSession`), camera options and camera start. GUI and setup wording corrected. The account guard (faillock, shadow expiry) for remote unlock is **deferred**: the companion runs unprivileged and cannot read the tally or `/etc/shadow`; it would need a new daemon IPC request (not promised by any document). | §6 |
| #563 PINT-02 (LOW) | **Deferred, documented residual** (revision 1, §11): the first design (keep acknowledged entries in a separate list) contradicts the owner request of 2026-10-06 pinned by `remote_alerts_contract::test_rmc_s43_acknowledged_entries_are_not_kept` (RMC75: acknowledged entries are deleted, never kept). The alternative (a passkey assertion for a Funnel acknowledgement) changes the Android flow (#404) and the Funnel acknowledgement tests. Both need an owner decision; §8 of `Docs/REMOTE_COMPANION.md` records the residual. | §7 |
| #591 RCAM-01 (LOW, accepted residual) | Correct the §2f "Awareness" paragraph and ADR item: the LED tells nothing while presence keeps the camera awake. With #595 the view is limited to a locked session by default. The on-screen indicator is **deferred** (protocol `LockState` field, daemon, `soos-lockstatus`, `soos-lock-widget`; L). New invariant on the doc. | §8 |

## 2. wlroots recipe (#517, G302-04)

Wrapper (`Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5, `~/.local/bin/swaylock-presence`):

```sh
#!/bin/sh
exec 9>"${XDG_RUNTIME_DIR:?}/swaylock-presence.lock"
flock -n 9 || exit 0
hint() {
    busctl --system call org.freedesktop.login1 /org/freedesktop/login1/session/auto \
        org.freedesktop.login1.Session SetLockedHint b "$1"
}
trap 'hint false' EXIT
trap 'exit 1' HUP INT TERM USR1
hint true
swaylock
```

- A second `Lock` signal (a remote lock, `loginctl lock-session`) starts a second wrapper that
  exits at once without touching the hint (G302-04).
- `exit` from a signal trap runs the `EXIT` trap in dash and bash; a trapped signal is reset to
  its default in the locker (no inherited `SIG_IGN`).
- Hooks: `unlock 'pkill -x -USR1 swaylock'` (`-x swaylock-plugin`, `-x hyprlock` for the variants).
- Invariant `remote_reach_contract::test_wlroots_unlock_hooks_match_the_locker_exactly`: in
  `Docs/*.md` and `tests/physical/*.md`, every line holding `pkill` and `-USR1` together with
  `swaylock` or `hyprlock` carries `-x` (or `--exact`).
- Invariant `remote_reach_contract::test_locked_hint_wrapper_recipes_are_single_instance_and_trap_exit`:
  every fenced block holding `SetLockedHint b false`, or a `hint false` helper, also holds
  `flock -n`, `trap` with `EXIT`, and no `exec swaylock`/`exec hyprlock`.

## 3. Lock status truthfulness (#613)

Docs only (`Docs/REMOTE_COMPANION.md` §7 and §8): `LockedHint` is self-reported by the session;
anyone at the unlocked session can set it to `true`, which makes the page show `Locked` and
`POST /api/lock` answer `409 already_locked` without a lock call. Remote lock is no defence
against someone already at the unlocked desktop. Owner question recorded in the walkthrough.

## 4. Remote lock gates and per-session limits (#607)

New `RemoteConfig` field `gates: RemoteGates` (`Default`: `allow_lock = true`,
`allow_lock_funnel = true`, `camera_view_unlocked = false`), parsed from three new optional
top-level TOML booleans (`deny_unknown_fields` keeps refusing anything else; a non-boolean is
`ConfigError::Parse`). No cross-key requirement.

`Route::Lock` order: CSRF → `!allow_lock` → `403 lock_disabled` → Funnel and
`!allow_lock_funnel` → `403 lock_tailnet_only` → `lock_flow(caller)`.

`lock_flow` keeps its order and its `409`s; the gate becomes `Mutex<LockGates>`: at most
`MAX_WEB_SESSIONS + 1` `(LockCaller, Instant)` entries, `LockCaller::Tailnet` or
`LockCaller::FunnelSession([u8; 32])`; entries older than `MIN_LOCK_INTERVAL_MS` are pruned
before each check; when still full the oldest entry is replaced. The interval is recorded per
caller only when `lock_session` is called (unchanged rule). `audit::lock_requested()`
(`INFO remote lock requested`, no field) right before `lock_session`.

`LimitKey::FunnelSession([u8; 32])` (the session hash; `Debug` stays redacted). The
`Tailnet`/`FunnelSession` window maps are bounded: before inserting a new `FunnelSession` key,
windows that ended are dropped; if `MAX_WEB_SESSIONS` session keys still exist, the one with the
oldest window start is evicted (a key of a session that no longer exists cannot be presented
again: `login_required`).

`ChallengeStore::issue` for `(Funnel, Unlock, WebSession(h))`: refuse `PoolFull` when the
binding already holds `MAX_PENDING_CHALLENGES` entries, or the pool holds
`MAX_PENDING_CHALLENGES × MAX_WEB_SESSIONS` (16). Every other pool is unchanged (the camera
pool keeps its shared bound, pinned by `test_rlc_camera_view_challenge_pool`).

## 5. Camera only while locked (#595)

`camera_start`, after the slot pre-check and before any body byte: when
`!gates.camera_view_unlocked`, `fresh_read()` → `select_session(uid)`; snapshot error →
`503 unavailable`; no session → `409 no_session`; `!locked` → `409 session_unlocked`
(`audit_refused` on each; the challenge is not consumed). The view loop runs a check every
`CAMERA_SESSION_CHECK_MS` on both paths when the gate is on: the Funnel web session first
(`SessionExpired`), then the lock state (new `ViewEnd::SessionUnlocked`; a snapshot error or no
session also ends the view). Before the first frame `SessionUnlocked` answers
`409 session_unlocked`; after it, the trailer as for every other end. `SessionCheck` now yields
`Option<ViewEnd>` (`None` = keep going).

## 6. Kill switch (#637)

`ServerState::with_kill_switch_path(PathBuf)`; `None` by default (tests), `main` wires
`KILL_SWITCH_PATH = "/etc/soos/disabled"` (new `lib.rs` constant, the same path as the daemon
and PAM). `kill_switch_engaged(path) -> bool`: `symlink_metadata` `Ok` → engaged; `NotFound` →
not engaged; any other error → engaged. Checked:

- `unlock_options`, `unlock_route` (after `allow_unlock`, before the body): `403 unlock_disabled`;
- `unlock_flow`, after the snapshot and right before `UnlockSession`: `403 unlock_disabled`
  (no interval recorded, no audit line);
- `camera_options`, `camera_start` (after `camera_gates`): `403 camera_disabled`.

Lock, status, alerts and stop stay available (they never open the PC). Wording:
`crates/gui/src/onboarding.rs` Face unlock "Off" sentence and `scripts/setup.sh`
`presence_state` name phone unlock and the camera view; README kill-switch lines likewise.

## 7. Acknowledged alerts (#563) — deferred

Docs only: §8 of `Docs/REMOTE_COMPANION.md` states that a stolen Funnel session cookie can
acknowledge (delete from the page) the alerts without a passkey; push notifications and the
journal keep the attempts. Code change pending an owner decision (§11).

## 8. Awareness (#591)

`Docs/REMOTE_COMPANION.md` §2f "Awareness": the LED is also lit by presence scans while the
session is locked and the screen is on, so it does not show that a remote view runs; since
`camera_view_unlocked = false` is the default, views happen only while locked. Same correction
in the ADR. Invariant `remote_reach_contract::test_camera_awareness_names_presence_scans`.

## 9. ADR

New `AI/DECISIONS.md` entry "Remote Passkey Reach: Lock-Only Camera, Kill Switch, Per-Caller
Gates, Kept Acknowledged Alerts" amending ADR 2026-10-05 (lock), 2026-10-06 (unlock, Funnel
limiter keys item 7, alerts acknowledgement), 2026-10-07 (camera items 4 and 8).

## 10. Acceptance (tests written first, all failed before §4–§6 existed)

| Id | Test | Finding |
|---|---|---|
| RPR1 | `remote_reach_tests::test_rpr_lock_disabled_and_tailnet_only` | #607 |
| RPR2 | `remote_reach_tests::test_rpr_lock_gate_is_per_caller` | #607 |
| RPR3 | `remote_reach_tests::test_rpr_unlock_limiter_is_per_session` | #607 |
| RPR4 | `remote_reach_tests::test_rpr_unlock_pool_is_per_session` | #607 |
| RPR5 | `remote_reach_tests::test_rpr_camera_start_refused_while_unlocked` | #595 |
| RPR6 | `remote_reach_tests::test_rpr_camera_view_ends_when_session_unlocks` | #595 |
| RPR7 | `remote_reach_tests::test_rpr_kill_switch_refuses_unlock_and_camera` | #637 |
| RPR8 | `remote_reach_tests::test_rpr_config_gate_keys` | #607, #595 |
| RPR9 | `remote_reach_contract::*` (four invariants) | #517, #591, #595, #637 |
| RPR10 | PAU21 owner hardware check (manual) | #517 |

## 11. Revision 1 (developer phase)

Running the invariant suite against the first implementation showed that §7 as first written
(an acknowledged list and `GET /api/alerts/acknowledged`) breaks the owner-pinned contract
RMC75 (`test_rmc_s43_acknowledged_entries_are_not_kept`) and the motion contract of
`renderAlerts`. Changing either needs the owner, so the alerts code was withdrawn before
commit and #563 is deferred with the documented residual above. Owner questions:

1. #563: keep acknowledged entries readable (reverses the 2026-10-06 request), or require a
   passkey assertion for a Funnel acknowledgement (changes the Android flow), or accept the
   documented residual.
2. #613: drop the `409 already_locked` guard (always call `LockSession`) now that the
   documented wrapper is single-instance? This changes the pinned assertion of
   `server_tests::test_rmc_lock_flow_and_rate_limit`.
3. `ServerState::new` default: flip it to the safe `RemoteGates::default()`, which needs one
   setup line in `crates/remote/tests/common/camera.rs` (`with_gates(permissive)`) for the
   existing camera tests.
