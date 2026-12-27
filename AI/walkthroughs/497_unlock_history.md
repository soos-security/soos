# Walkthrough 497 — history of locks and unlocks in `soos-remote` (GitHub #921, P2 step S3)

Branch `feat/unlock-history`, on top of `feat/last-unlock-method`. ADR 2026-12-26 "`soos-remote` Reads the Lock Every
Five Seconds When the Owner Asks for a History". Spec `AI/architect_spec_phone_activity.md` sections 6 and 16. Matrix
ACT12–ACT19, ACT24, ACT25.

## 1. Goal

A signed-in phone can ask since when the PC is open or locked, when it was opened in the last 24 hours and how. This
step brings the readings, the switch and the route. The page that shows it is step S4.

## 2. Architect

- `unlock_grant.rs`: the client of the daemon's question, on the model of the tap notice.
- `unlock_history.rs`: the history of the running service, the probes, the pause that sees a sleep, the JSON.
- `server/activity_handlers.rs`: the task and `GET /api/activity`.
- `unlock_history` in `remote.toml`, off by default.

Two changes from the spec. The reading after waking uses a kernel timer instead of a logind signal (ADR item (4)). The
branch starts from S2, not from the new page of #923: it has no code of the page.

## 3. Tester

19 tests of the service and 4 contracts, written before the code. Two of my own expectations were wrong and were corrected
against the rules of S1 before any test was accepted: a lock has the time of the last reading that saw the PC open, and a
yes counts only strictly after the reading that saw it locked.

## 4. Auditor

The table of risks is section 16 of the spec. The rules that matter most: a web session on both paths, never extended;
nothing in the journal, not even in the one of an older daemon; the unlock from the phone never waits for the history and
never reads it.

## 5. Developer

About 500 lines in `crates/remote/src` (about 18,260 now, limit 20,000). One edge to the crate `soos-activity`, no new external
dependency, no `unsafe`.

## 6. Cost, measured

A private copy of the service (profile `release-fast`, its own folder and socket, no phone), 10 minutes with the switch
off, then 10 minutes with it on, on the laptop of the owner while other work was running:

| | Off | On | Difference |
|---|---|---|---|
| `soos-remote`, processor time | 0 ms | 49 ms | 49 ms |
| `systemd-logind`, processor time | 123 ms | 138 ms | 15 ms |
| `soos-remote`, resident memory | 7,144 KiB | 7,656 KiB | 512 KiB (the bus connection included) |

64 ms in all for 600 s, about 0.01 % of one core. The limit of the spec is 600 ms.

## 7. Not in this step

The page (S4), the row in the desktop app (S5), the check on real hardware (S6): a real sleep and waking, and whether a
face unlock gets its method on the desktop of the owner.
