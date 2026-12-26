# Walkthrough 492 — last way of opening, in the memory of `soos-daemon` (GitHub #921, P2 step S2)

Branch `feat/last-unlock-method`, on top of `feat/activity-history`. ADR 2026-12-26 "Last Way of Opening, Kept in the
Memory of the Daemon". Spec `AI/architect_spec_phone_activity.md` sections 4, 5 and 15. Matrix ACT6–ACT11, and the
daemon parts of ACT17 and ACT18.

## 1. Goal

The Activity page of the phone will say how the PC was opened: face, arrival, tap, security key or USB stick. Only the
daemon knows it. This step lets it say so, for 30 seconds, to the account itself. **No program asks yet**: `soos-remote`
starts to in step S3.

## 2. Architect

- `soos-protocol`: `RequestKind::LastUnlock` (index 10), `UnlockMethod`, `UnlockGrant`, `LastUnlockResponse`.
- `soos-admission`: `UnlockGrants`, one slot per account. The daemon crate is close to its size limit, and the table has
  no I/O.
- `soos-daemon`: one place that notes a face, a key or a stick, one for an arrival, one for a tap, and one handler.

One change from the spec: `KeyUnlock::run` names its factor through a `&mut Option<UnlockMethod>` instead of a third
value in some twenty `return` lines.

## 3. Tester

Written first against empty functions: eight of the ten daemon tests and both table tests failed. The two that passed
check that nothing is noted, which only means something once the code exists. The first run also showed that a kind that
is not routed falls into the face check and gets its verdict; a contract now pins the routing.

## 4. Auditor

The table of risks is section 15 of the spec. The rules that matter most: the note comes after the answer, so PAM never
waits for it; the table is read at one place only, the answer; the answer is never `Allow`.

## 5. Developer

132 lines in `crates/daemon/src` (19,862 now, limit 20,000), about 60 in `soos-admission`. No dependency, no setting, no
log above `debug`. One helper line of an existing test passes the new argument; no assertion changed.

## 6. Independent review

Approved, with five minor points, all corrected. Two were rare wrong answers of the table, never of a verdict: a tap whose
`UnlockSession` call timed out could replace a newer face, and a reader that had read its clock just before a yes was
noted erased it. Their test was added first and failed. The others: inexact line counts, two key modes missing from the
ACT10 test, and one case missing from the exclusivity test.

## 7. Checks

The results of the defect tests and of the full gate are in the pull request.

## 8. Not in this step

The client, the probes to an older daemon and the route (S3), the page (S4), the row in the desktop app (S5), the check
on real hardware (S6). Whether GNOME asks the daemon from inside the session, and so whether a face unlock has a method
there, is only known on real hardware.
