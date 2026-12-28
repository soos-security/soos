# `soos-activity` Crate — History of Locks and Unlocks in Memory

## 1. Purpose

`soos-activity` (`crates/activity`) keeps the locks and unlocks of one session for the Activity page of the phone
companion (GitHub #921, ADR 2026-12-26 "History of Locks and Unlocks in Memory", spec
`AI/architect_spec_phone_activity.md` section 3). It answers three questions: since when is this PC open or locked,
when was it opened in the last 24 hours, and how, **when soos knows it**.

**Status:** `soos-remote` holds one history when `unlock_history = true` (step S3, `Docs/REMOTE_COMPANION.md` section
2s). The page and the row in the desktop app are the next steps of the spec (S4, S5).

## 2. Rules

- `#![forbid(unsafe_code)]`, `std` only: no dependency, no file, no clock, no log (ACT17). The caller passes every
  time.
- **Information, never proof.** Any program of the account can change logind `LockedHint`. Only `soos-remote` may
  depend on the crate (ACT18), so the daemon, the policy and the PAM module can never decide from it.
- The history says when a person was in front of the PC. `History`, `View` and `EventView` have no
  `Debug`.

## 3. How it works

| Item | Role |
|---|---|
| `History::observe` | takes one good reading of the lock, every 5 s |
| `History::note_own` | takes an unlock made by `soos-remote` itself |
| `History::take_question`, `History::answer` | one question to the daemon per unlock without a method, and its answer |
| `History::view` | the present state, "since", "watching since" and the events, newest first |

**What makes an event.** Only a change between two readings. The first reading makes none, because nobody saw the
change. A yes of soos makes none either: it proves that a check passed, not that the screen opened.

**Dates.** A lock is dated at the last reading that still said "open", an unlock at its yes, or else at the reading
that saw it. An unlock is never dated before a reading that still saw the PC locked. Times are kept on the boot clock
and converted for each view, so a change of the wall clock moves them all together.

**How an unlock gets its method.** A yes names the newest unlock only when all of this is true:

- it came after the first reading that saw the PC locked, so a yes of `doas` just before a lock, or one already used,
  names nothing;
- it did not come after the reading that saw the PC open;
- it is at most 10 s older than that reading, sleep included.

Otherwise the method is `None`. The words are `face`, `arrival`, `tap`, `security_key`, `usb_stick`, `phone` and
`phone_internet`. There is no word for a password.

**What empties the history.** More than 20 s awake without a good reading, a clock that goes back, nobody signed in,
or another session. So does a sleep with the PC open before and after it: many PCs lock for a sleep, and one opened
just after waking would otherwise look open all night. The present reading then starts a new watch.

**Limits.** 64 events. A period leaves 24 h after its end. The newest event never leaves, so "since" stays true for a
PC locked for a week.

## 4. Known limits

- Two changes between two readings are not seen: 5 s awake, up to 20 s when readings fail. On a locked PC, the same is
  true around a sleep.
- After a sleep with the PC open before and after it, the history of the day is gone. The page says since when it
  watches. A reading right after waking keeps the history of a PC still locked then, not of one that does
  not lock for a sleep, or that locks after that reading.
- A locker that never sets `LockedHint` gives no event.
- A yes at most 10 s old can name a later unlock, made with a password for example: when it opened nothing, or when the
  lock between the two was not seen.
- More than 32 openings in 24 h: the oldest leave, and nothing says so. The page must say it when it receives 64
  events (step S4).

```sh
cargo test --locked -p soos-activity --all-features
cargo test --locked -p soos-invariants --all-features phone_activity
```
