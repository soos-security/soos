# Candid Review Report

- **Date**: 2026-12-26 (sixth review; replaces the one of `4235b39d…`)
- **Target Branch**: `feat/gnome-lock-designs`
- **Base (merge-base)**: `7dbaf82b`, the head of `fix/logo-single-shape` (`CANDID_BASE_REF=fix/logo-single-shape`)
- **Reviewed-Diff-Fingerprint**: `e2d9d42c8fbfdaf4272becfee04951f47d39fc800e49947dd136f3aaee2f0006`
- **Audited Files**: the whole diff at `934da679` against that base (23 files): the extension and its style sheet, the module
  `design` of `soos-lock-eyes` and its tests, `scripts/gnome_lockscreen_check.{sh,js}`, the GNOME contracts, the documents

## 1. Executive Summary

The card of the GNOME lock screen becomes three designs and a setting. No path to unlock, no input and no new process was
added; the notice of a remote camera view stays in every case; a design that fails leaves the banner or the notice. The
extension was read in full and played in a real, isolated GNOME Shell 46. One MINOR finding: the written cost of the eyes
leaves out their most expensive moment. Two suggestions about documents.

## 2. Test Changes

- LKG6: `_destroyDesign` instead of `_destroyCard`. LKG12: the notice belongs to the frame; the shake is gone with the card.
  LKG16: the same anchoring, on `_buildFrame`; the margin of 48 px is now checked on the notice in LKG12.
- LKG8: the wordmark, number by number against `brand.rs`, instead of the star; every style must have a rule and veils must be
  of brand colours, which was not checked before.
- These contracts described the card that the owner replaced (spec section 7). Nothing is ignored or loosened beyond it.
- New: LKD1 to LKD10, with the parser and the reader run under `node`, and the tests of the crate.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Isolated GNOME Shell 46, one and two monitors: 105 checks each, RESULT ok; the pictures looked at are right → PASS.
- Exit: starts only when `isLocked` is false, timer armed first, longest movement 0.9 s of 1.2 s; a new lock, `disable()` and an
  error end it → PASS.
- An import of the eyes that ends late is dropped by an object unique to each build → PASS.
- Rust and JavaScript give the same answer to the shared cases. More were tried on the JavaScript side in `gjs` (byte order
  mark, NUL, no-break space, two carriage returns): all refused, as the Rust code does → PASS.
- Merge: equal to the automatic merge of both parents → PASS.
### PAM Concurrency & Deadlines
- Not touched → PASS.
### Panic Safety & Fail-Closed
- Every callback is guarded. Injected faults leave the banner and the notice; without a place for the curtain the banner shows;
  the fallback runs once, never in a loop → PASS.
### Test Integrity & Anti-Weakening
- See section 2 → PASS.
### Memory, Bounds & Secrets
- Setting: owner, mode, link and size checked, bounded read, atomic 0600 write under the lock, root refused, no path logged. It
  only names one of four words → PASS.
- The eyes core is loaded from two fixed directories, when directory and entry belong to root and nobody else can write
  them → PASS.
### Supply Chain & Automation
- No dependency. The check script runs in bubblewrap without network, system bus or the real home → PASS.
### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `AI/walkthroughs/484_gnome_lock_designs.md:42` says "eyes 4 to 10 %" of a core, and
   `Docs/LOCKSCREEN_WIDGET.md:479` "about 20 frames per second". While the core plays its scan look, the sweep lights many
   background dots, `_litDots` keeps them all, and the shell draws 30 frames per second for about 40 % of a core (five
   measurements of one second: 40, 40, 43, 38, 22 %; 6 to 8 % at rest in the same runs). The core limits it to 5.5 s per look,
   with a pause of 12 s that doubles. Concrete effect: whoever judges the battery use of the eyes (LKD12) starts from a figure
   four times too low. Write the real figure.
2. **[SUGGESTION]** `Docs/LOCK_EYES_CRATE.md:82` and `:102`: two sections 6.
3. **[SUGGESTION]** `AI/walkthroughs/488_logo_single_shape.md`, section 5: the banner's own copy of the logo is still listed as
   left to do; this branch does it.

The measurements were made on a busy PC (load 30 to 40), headless. Not checked: any cargo command (the author runs the
tests); GNOME 45 and 47 to 51; X11; HiDPI and fractional scaling; a real lock screen (LKD12); `cargo deny`; `shellcheck`.

## 5. Final Verdict

**VERDICT: APPROVED**
