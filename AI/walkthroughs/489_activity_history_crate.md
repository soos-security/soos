# Walkthrough 489 — `soos-activity`: history of locks and unlocks in memory (GitHub #921, P2 step S1)

Branch `feat/activity-history`. ADR 2026-12-26 "History of Locks and Unlocks in Memory". Spec
`AI/architect_spec_phone_activity.md`. Matrix ACT1–ACT5, ACT17 and ACT18 for the crate.

## 1. Goal

The Activity page of the phone knows the wrong passwords, but not since when the PC is open or locked, nor how it was
opened. The owner chose a history **in memory only**. This first step adds the pure part. **Nothing uses it yet**, so
no program of soos behaves differently.

## 2. Architect

One new crate, `crates/activity`, `std` only, one file. A new domain gets its own crate (`AGENTS.md` "Crate
Granularity"). The types follow section 3.1 of the spec, and `EventView` lost its `Debug` in the review.

## 3. Tester

`crates/activity/tests/history_tests.rs` was first written against empty functions: five of its seven tests failed. The other
two were the fixed words, and the property test, which accepts an empty history and only gains its value with the code.
`tests/invariants/src/phone_activity_contract.rs` pins that the crate is pure and that only `soos-remote` may use it.

## 4. Auditor

| Risk | Answer |
|---|---|
| The page claims an unlock that nobody saw | Only a change between two readings makes an event |
| The page says "open since yesterday" although the PC was locked for the night | A sleep with the PC open before and after it starts a new watch |
| A yes for `doas`, or an old one, names a password unlock as a face | Window: after the first locked reading, not after the open one, at most 10 s old, sleep included. What remains is written as a limit |
| A yes used twice | The next unlock needs a yes from after the next lock |
| Unbounded memory | 64 events, 24 h, one session id bounded by the caller |
| Presence data in a log or on the disk | No log, no file, no `Debug` on the history, its view or its events |
| Something decides from it | Only `soos-remote` may depend on it |
| Panic or overflow | No index, no `unwrap`; every subtraction saturates |

## 5. Developer

About 330 lines. Deliberate defects were put in the code one at a time. The last ones that survived changed no result:
they removed a second guard against a yes that the window already refuses. The code was made simpler there.

## 6. Independent review

The first review asked for changes. Its main finding was real: a PC that locks for a sleep and is opened just after
waking looked open all night, because both readings said "open". A test was added first and failed; then the rule of the
sleep was added. The review also asked for the constants and a watch that starts locked to be tested, for no `Debug` on
the events, and for more exact limits in the documents.

## 7. Checks

The results of the full gate are in the pull request.

## 8. Not in this step

The question to the daemon (S2), the reading by `soos-remote` and its route (S3), the page (S4) and the row in the
desktop app (S5).
