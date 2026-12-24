# Walkthrough 478 — GNOME lock-screen card back at the top of the screen

- **Date**: 2026-12-24
- **Issue**: owner report of 2026-12-24 (no backlog id, no GitHub issue) — **Branch**: `fix/gnome-lock-card-position`
- **Matrix criteria**: LKG16 (new)

## 1. Context & Objectives

On Ubuntu GNOME 46 the soos card (the blue square with the ring and the star) showed in the middle of the lock
screen, just under the date. The spec, `Docs/LOCKSCREEN_WIDGET.md` §11 and LKG9 put it at the top centre, below the
top bar. The middle is where GNOME puts the clock and the password prompt.

## 2. Architect Design

`Clutter.BinLayout` honours a child's `y_align` only when the child expands on that axis; otherwise it centres it. The
child of the full-monitor frame asked for `y_align START` without `y_expand`, so the request was ignored.
Horizontally the same fallback gives the wanted result. The amendment of 2026-12-24 in
`AI/architect_spec_lockscreen_gnome.md` §4.3 requires `y_expand: true`. Invariants S1 to S9 are untouched.

## 3. Plan Evaluation

APPROVED (`AI/plan_evaluator_report.md`), with two MINOR notes: the contract is static, and GNOME 46 is the only
version measured.

## 4. Tester Contract

`test_lkg16_card_is_anchored_to_the_top_of_the_monitor` → LKG16. Red evidence, before the fix: "a BinLayout child
without y_expand is centred, whatever its y_align". Migrated tests: none.

## 5. Auditor Constraints

| # | Constraint | Verified by |
|---|---|---|
| 1 | The moved column takes no input, wherever it is drawn | `reactive: false` unchanged, LKG3 |
| 2 | No new signal, source, process or log line | diff: one property and one comment; LKG4, LKG6 |
| 3 | PAM, daemon, protocol and `soos-lockstatus` untouched | LKG7 |
| 4 | The frame keeps covering exactly the primary monitor | measurement below |

Pre-existing violations: none found. Clearance: CLEARED.

## 6. Implementation

- `packaging/gnome-shell/soos-lockscreen@soos/extension.js`: `y_expand: true` on the column, with its reason.
- `tests/invariants/src/lockscreen_gnome_contract.rs`: LKG16.
- `Docs/LOCKSCREEN_WIDGET.md` §11: a troubleshooting row for an older installed copy.

## 7. Candid Review

See `AI/candid_review_report.md`, bound to the fingerprint of this diff.

## 8. Verification Results

The extension's own `_buildCard()` ran in a headless GNOME Shell 46.0 with a 2560x1600 virtual monitor, on private
session and system buses with its own home directory, so the real session was never locked. Positions are `y` in pixels:

| Actor | Before | After |
|---|---|---|
| Frame | 0 to 1600 | 0 to 1600 |
| Card, without the "Remote camera view" line | 791 to 857 | 48 to 114 |
| Card, with the line | 768 to 834 | 48 to 114 |
| The line, when shown | 842 to 880 | 122 to 160 |
| Top panel | 0 to 32 | 0 to 32 |

A second virtual monitor (1920x1080) gives the same values on the primary one. `node --check` passes. The workspace
gate is run by `save.sh` before the commit.

The invariants suite needs `umask 022`: under `umask 002`, 7 installer and setup tests fail because the fixtures get
mode 775 directories; the same 7 pass under `umask 022`.

## 9. Known Limitations / Follow-ups

- LKG9 stays pending: the owner checks the real lock screen after installing the update and logging in again.
- GNOME 45 and 47 to 51 were not measured.
