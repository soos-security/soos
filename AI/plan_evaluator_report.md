# Plan Evaluation Report
- **Date**: 2026-12-26
- **Issue**: Three lock-screen designs on GNOME and a setting to choose one (GitHub #924)
- **Branch**: `feat/gnome-lock-designs`
- **Base commit**: `309fc5b8`
- **Spec**: `AI/architect_spec_gnome_lock_designs.md`

## 1. Coverage Matrix
| Acceptance line / issue item | Spec element | Status |
|---|---|---|
| Part 1: setting, owner-checked read, atomic write | section 2; LKD1, LKD2, LKD3 | OK |
| Part 2: three designs | sections 3 to 5; LKD4 to LKD11 | OK after F1 |
| Part 3: choice in the desktop interface | separate change on top of GitHub #922 | Deferred, named in the spec header |
| Part 4: owner hardware check | LKD12 | OK (cannot be automated) |
| "Remote camera view" stays, Off included | section 3, invariant 5; LKD5 | OK |
| Any failure falls back to Banner | section 4, invariant 6; LKD3, LKD7, LKD8 | OK |
| Nothing moves at rest in Curtain and Banner | section 3; LKD10 | OK |

## 2. Facts Verified Against Code
| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| Extension ships exactly three files | `lockscreen_gnome_contract.rs` LKG1, `lockscreen_installer_contract.rs` LKI1 | pinned | yes |
| The eyes core is installed by every package | `scripts/install.sh`, `packaging/arch/PKGBUILD`, `packaging/rpm/soos.spec` | `<prefix>/share/soos/quickshell/SoosLockEyes/core/*.mjs`, 0644 | yes |
| Unlock keeps the extension enabled | `metadata.json` `session-modes` | `user` and `unlock-dialog` | yes; measured in an isolated GNOME Shell 46 |
| GNOME gives the input back before the exit ends | GNOME 46 `screenShield.js` `_continueDeactivate` | `popMode`, then `popModal`, then a 250 ms slide | yes; measured under 60 ms |
| The dialog exists when `updated` fires | `screenShield.js` `activate` | `_ensureUnlockDialog` before `pushMode` | yes |
| First child of the dialog is its background group | `unlockDialog.js` 540 | `_backgroundGroup` added first | yes on 46; other versions are not checked, so the structure is tested at run time |
| Motion bounds | `Docs/UI_MOTION.md`, `crates/lockstatus/src/motion.rs` | 180, 260, 1200 ms, 8 px, 4800 ms | yes |
| Pace of the eyes | `core/pacing.mjs` | 33, 50, 100 ms, 0 in deep sleep | yes |

## 3. Pillar Analysis
### Pillar 1 — Architecture and threat model
- Failure scenario: a user-writable file decides what the shell runs. Excluded: the setting is one of four words, and the core path is one of two constants under a root-ownership check.
### Pillar 2 — PAM deadline and concurrency
- Not touched. The setting is read synchronously once per lock, after GNOME has taken the input and with a regular-file check first, so a FIFO cannot hold the shell.
### Pillar 3 — Panic safety and fail-closed
- Failure scenario: a design throws while it is built. `_sync` catches it, everything is destroyed, the stock dialog stays.
- Failure scenario: an exit that never ends leaves an opaque curtain on the desktop. Excluded by the timer of section 5.
### Pillar 4 — Dependencies
- None added.
### Pillar 5 — Data confidentiality
- The words on the screen are the four existing ones; nothing is logged.
### Pillar 6 — Test integrity
- Contract migration: LKG6 (one name), LKG8 (star to wordmark, rules of the card), LKG12 (where the notice sits), LKG16 (which actor hangs at the top). All follow the owner decision of 2026-12-26 that replaces the card. LKG1 to LKG5, LKG7 and LKG13 are untouched.

## 4. Findings
| # | Severity | Finding | Resolution |
|---|---|---|---|
| F1 | MAJOR | The word of the curtain, drawn in the shield group at two thirds of the height, could cover the notifications of GNOME | The word is a child of the curtain, behind the content of the dialog |
| F2 | MINOR | `LKG3` allows three signals only, so a new monitor plugged in while locked cannot be followed | Accepted: it shows the stock background until the next lock; written in the documentation |
| F3 | MINOR | Text comparison of the setting could differ between Rust (TOML) and JavaScript | One small grammar and one list of cases for both |
| F4 | MINOR | A full cairo paint of the eyes costs about 14 ms in the thread of the shell | The still dots are painted once; LKD11 measures the result |

## 5. Verdict
VALIDATION_VERDICT: APPROVED
