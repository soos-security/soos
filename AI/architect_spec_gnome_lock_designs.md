# Architect Spec — GitHub #924: Three Lock-Screen Designs on GNOME and a Setting to Choose One

- **Date**: 2026-12-26 — **Branch**: `feat/gnome-lock-designs` — **Base**: `origin/main` `309fc5b8`
- **Issue**: GitHub #924 (GitHub-only: no `AI/BACKLOG.md` entry; the commit carries `Refs #924`)
- **Owner decisions of 2026-12-26** (prototype, three rounds): three designs, Curtain, Banner and
  Eyes; the curtain opens with "Lames" (bands rising one after the other from the centre); the
  island of the banner never changes size and the word takes the place of the logo; develop the
  three, with a choice of which one is shown, or none.
- **Amends** ADR 2026-10-17 "GNOME Shell Lock-Screen Extension": the card (ring, star, shake) is
  replaced. **Applies without change** ADR 2026-10-13 "Read-Only Lock-Screen State Channel", ADR
  2026-12-12 "On-Screen Remote View Indicator" (Q2 a: no option hides the notice), ADR 2026-12-14
  "Opt-In Lock-Screen Eyes Companion" (its spec names GNOME as a later target of the same core).
- **Out of scope**: PAM, daemon, protocol, `soos-lockstatus`, the installer, pointer games and the
  padlock companion on GNOME, other lockers, bundling Geist. The choice in the desktop interface
  is a second change on top of GitHub #922.

## 1. Files

| File | Change |
|---|---|
| `crates/lock-eyes/src/design.rs` | new module: the setting `lock-screen.toml` |
| `crates/lock-eyes/src/lib.rs` | `pub mod design;`, the locked write shared by both settings |
| `packaging/gnome-shell/soos-lockscreen@soos/extension.js`, `stylesheet.css` | the designs replace the card |
| `tests/invariants/src/lockscreen_gnome_contract.rs` | contracts of the card carried to the designs (section 7) |
| `tests/invariants/src/lockscreen_gnome_designs_contract.rs` | new contracts LKD1–LKD12 |

The extension stays three files (LKG1, LKI1): every source contract of LKG2–LKG6 therefore covers
all of its code, and no installer, package or uninstaller changes.

## 2. The setting

`$XDG_CONFIG_HOME/soos/lock-screen.toml`, else `~/.config/soos/lock-screen.toml`:

```toml
# soos lock screen on GNOME (Docs/LOCKSCREEN_WIDGET.md section 11): curtain, banner, eyes or off.
design = "banner"
```

- Grammar, identical in Rust and in the extension and checked with one list of cases on both
  sides: UTF-8, at most 512 bytes; blank lines and lines that start with `#` are skipped; exactly
  one other line, `design = "<word>"`, spaces allowed around `=` and at both ends. Anything else
  is invalid. It is a subset of TOML, so a TOML tool can write it.
- API (`soos_lock_eyes::design`): `Design::{Curtain, Banner, Eyes, Off}` with `ALL`, `word`,
  `from_word` and `Default` = `Banner`; `parse_design`, `encode_design`, `design_path`,
  `read_design(path, uid) -> Result<Option<Design>, OffReason>` (`Ok(None)`: no file),
  `set_design(path, uid, design, random) -> Result<(), WriteError>`.
- Reading and writing follow `lock-eyes.toml` exactly (`Docs/LOCK_EYES_CRATE.md` sections 4 and 5):
  same descriptor checks, same bound, same owner-checked lock, atomic 0600 write, root refused.
- The extension reads the file once per lock: regular file (a link is refused), owner = the user
  of the shell, not writable by group or others, size bound, bounded read. No file, an invalid or
  a refused file: `banner`. No path or content is logged.

## 3. Behaviour common to every design

- Life cycle, bridge, parser, kill switch and back-off of the extension are unchanged.
- Words unchanged: `Scanning`, `Not recognized`, `Blink twice to unlock`, `Remote camera view`.
- The notice "Remote camera view" is shown exactly while the last accepted line says so, in every
  design and with `off`. It never moves.
- Every movement is a Clutter `ease` (the shell sets its duration to 0 when `enable-animations` is
  off). One `GLib` timer (`_beatId`) asks a pending design for its next beat every `T_PENDING_MS`
  (1200 ms), at most `PENDING_LOOP_MAX_MS` (4800 ms) after the scan started, and never with reduced
  motion. At rest Curtain and Banner run no timer and no transition.
- Sizes follow the drawing of 2560 px: `k = clamp(monitor width / 2560, 0.5, 2)`, in physical px.

## 4. The designs

- **Banner** (default). In the shield group, above the shell's content, top centre of the primary
  monitor: an island of 753 x 94 k px drawn once with cairo (shape and wordmark of
  `crates/gui/src/brand.rs`), a word, and a line under them. The island actor is never resized,
  scaled or moved while the session is locked. A word fades the logo out and slides in by
  `SLIDE_PX`; idle brings the logo back. Line: a segment that goes from end to end (scanning), two
  segments that close twice (blink), full amber (not recognized, remote view). The notice is the
  word of the island when no state speaks, and a line under the island otherwise.
- **Curtain**. One actor per monitor, in the unlock dialog between its background and its content
  (`lockDialogGroup` found by name in the shield group, its first child the dialog, whose first
  child is the background group): the clock and the prompt of GNOME stay above it. Twelve bands
  `BLUE`, each with a light (gradients to `PINK` then `PALE`) that is only translated. The word is
  a child of the curtain, at two thirds of the height: below the prompt, and behind the
  notifications of GNOME, which it can never cover. Scanning: the light rises from the centre
  outwards, one beat out of two. Blink: the light closes twice. Not recognized: `DANGER_TEXT`
  rises in the four centre bands. If the structure of the dialog is not the expected one: Banner.
- **Eyes**. The core of GitHub #840, `core/index.mjs`, loaded with `import()` from
  `/usr/share/soos/quickshell/SoosLockEyes/core/` or `/usr/local/share/...`, only when the directory
  and the file are owned by root and not writable by group or others. Band of
  `min(960 px, 44 % of the width)` by width / 7.6, 124 dots, the word under it. The next frame is
  asked from the repaint itself after `frameInterval`, so a screen that is off costs nothing; the
  watchdog of the core (`reportFrameCost`) stays in charge. No pointer, key or typing input. A core
  that is missing, refused, broken or faulted: Banner.
- **Off**. Nothing but the notice.

## 5. Leaving

When `Main.sessionMode.isLocked` turns false the bridge stops at once and the design may play one
exit, at most `LEAVE_MAX_MS` (1200 ms), then everything is destroyed by the end of the movement or
by a timer, whichever is first: the curtain moves to `uiGroup` and its bands rise from the centre
(600 ms, 60 ms apart); the banner turns its line `SUCCESS` and slides up with GNOME's own shield.
Nothing of the exit takes input: GNOME has already given the desktop back. A new lock, `disable()`
or reduced motion ends the exit at once. Nothing is ever drawn as unlocked while
`Main.sessionMode.isLocked` is true.

## 6. Security invariants

1. No unlock path, no input signal, every actor non-reactive and unfocusable (LKG3).
2. One spawn site, fixed argv, root-owned candidate (LKG4). The only other file executed is the
   eyes core, under the same ownership rule.
3. Nothing drawn above the prompt covers it: the curtain and its word are below the dialog's
   content, the other designs hang at the top edge and end above the prompt.
4. The setting is cosmetic, same-uid only, bounded, and cannot name a path or a program.
5. The remote view notice cannot be turned off by the setting.
6. A failure of a design never leaves the lock: `_sync` ends in `_stopAll`, Banner is the fallback
   once, never a loop.

## 7. Contracts that described the card

Owner decision of 2026-12-26: the card is replaced. LKG1–LKG7 and LKG13 stay word for word, except
the two names that no longer exist in LKG6 (`_destroyCard` becomes `_destroyDesign`). LKG8 keeps
the palette, token and wordmark mirrors (the star becomes the wordmark). LKG12 keeps the strict,
motionless notice and gains "in every design". LKG16 keeps `y_expand` for what hangs at the top.

## 8. Acceptance

| Row | Requirement |
|---|---|
| LKD1 | Setting codec: words, default, bounds, one list of cases with the same answers from `parse_design` and from the extension under `node` |
| LKD2 | Setting reader and writer: owner, mode, link, size, atomic 0600, lock held, root refused |
| LKD3 | The extension refuses a link, a foreign owner, a writable file and an oversized file, and falls back to `banner` without logging a path |
| LKD4 | Every design is a class with a constructor, `show`, `beat`, `leave`, `destroy`; the four words of the setting choose them; `off` builds no design and still starts the bridge |
| LKD5 | The notice shows in the four cases and never moves |
| LKD6 | The island is given its size once and is never resized, scaled or eased while locked |
| LKD7 | The curtain is inserted below the content of the dialog and never in front of it; unknown structure: Banner |
| LKD8 | The eyes core is loaded from the two fixed directories only, after the ownership check; any failure: Banner |
| LKD9 | The exit starts only when the session is no longer locked, is bounded by a timer and ends at a new lock |
| LKD10 | Reduced motion: no beat, no exit; loops bounded by `PENDING_LOOP_MAX_MS` |
| LKD11 | Isolated GNOME Shell 46 run: the four settings through lock, every state, unlock and a second lock; no warning of the extension, no actor left behind, the frame cost measured |
| LKD13 | The app chooses the design: the four words of the file, own at once, 0600, a refused file marks none and is written again, never by root |
| LKD12 | Owner hardware: scan, blink, not recognized, remote view, unlock, two monitors, battery |
