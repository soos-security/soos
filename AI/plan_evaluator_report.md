# Plan Evaluation Report
- **Date**: 2026-12-24
- **Issue**: the GNOME lock-screen card is drawn in the middle of the screen (owner report of 2026-12-24; no backlog id, no GitHub issue)
- **Branch**: `fix/gnome-lock-card-position`
- **Base commit**: `bd01204a`
- **Spec evaluated**: `AI/architect_spec_lockscreen_gnome.md` section 4.3, amendment 2026-12-24
- **Evaluator**: the main session, not an independent agent; the independent pass is the candid review.

## 1. Coverage Matrix
| Acceptance line | Spec element | Status |
|---|---|---|
| LKG9: the card shows at the top centre of the primary monitor | `y_expand: true` on the frame's child | Covered; LKG16 pins it, LKG9 stays an owner hardware check |
| Spec 4.3: below the top panel, above the clock and prompt stack | 48 px `margin-top` of `.soos-lock-card` | Covered by LKG16 |
| S1 to S9: no unlock path, no input, no new process | one layout property only | Covered by LKG3 to LKG7, unchanged |

## 2. Facts Verified
| Fact cited by plan | Evidence | Actual value | Match |
|---|---|---|---|
| The card is centred today | isolated headless GNOME Shell 46.0, 2560x1600 | card at y = 791; column 743 to 857, centre 800 | Yes |
| `y_expand: true` moves it to the top | same measurement | column at y = 0, card at y = 48 | Yes |
| The panel is above the card | `panelBox` | 0 to 32 | Yes |
| GNOME's prompt stack is below the card | `UnlockDialogLayout.vfunc_allocate` (GNOME 46) | starts at a third of the height at most: 533 of 1600; card ends at 114, remote view line at 160 | Yes |

## 3. Pillar Analysis
- **Architecture and threat model**: the moved column could catch the pointer. Excluded: the frame, the column and the card are all `reactive: false` (LKG3). PASS.
- **PAM deadline, panic safety, dependencies, confidentiality**: no Rust production code, PAM, daemon, IPC, dependency or logging change. PASS.
- **Layout side effects**: `y_expand` propagates to the frame, whose allocation is fixed by its `MonitorConstraint`; measured unchanged at 0,0 2560x1600, with one and with two monitors. PASS.
- **Test integrity**: LKG16 is new and fails on the current file; no existing test changes. PASS.

## 4. Findings
- **[MINOR]** LKG16 is static, because CI has no gnome-shell: it pins the property, not the pixels. Accepted, as for LKG1 to LKG13; the walkthrough records the measured positions.
- **[MINOR]** The measurement covers GNOME 46 only, while `shell-version` lists 45 to 51. Accepted: `y_expand` is a stock `Clutter.Actor` property.

## 5. Verdict
VALIDATION_VERDICT: APPROVED
