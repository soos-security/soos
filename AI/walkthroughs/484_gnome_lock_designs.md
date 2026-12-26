# Walkthrough 484 — Three lock-screen designs on GNOME (GitHub #924)

Branch `feat/gnome-lock-designs`. ADR 2026-12-26 "Three Lock-Screen Designs on GNOME". Spec
`AI/architect_spec_gnome_lock_designs.md`. Matrix LKD1–LKD12.

## 1. Problem

The GNOME lock screen showed one small card with a star. The owner took it for a stray badge and
asked for a real design. Three were drawn as mock-ups, revised twice, and all three were kept, with
a choice between them or none.

## 2. What changed

- **Setting** (`crates/lock-eyes/src/design.rs`): `~/.config/soos/lock-screen.toml`, one line
  `design = "curtain" | "banner" | "eyes" | "off"`. Reading and writing reuse the owner-checked code
  of `lock-eyes.toml`; the locked write moved into `write_locked`, shared by both.
- **Extension** (`packaging/gnome-shell/soos-lockscreen@soos/`): the card is gone. `readDesign`
  picks `CurtainDesign`, `BannerDesign`, `EyesDesign` or nothing at every lock. The bridge, the
  parser, the kill switch and the back-off are the same code as before. Still three files.
- **Notice**: "Remote camera view" belongs to the frame of the extension, not to a design, and shows
  with `off` too.
- **Exit**: when GNOME says that the session is unlocked, the design plays one short exit over the
  desktop, bounded by a timer.
- **Check** (`scripts/gnome_lockscreen_check.sh`): a real GNOME Shell in a sandbox, driven through
  every design and state.

## 3. Contracts that moved

The owner replaced the object that these contracts described, so they were carried over, not
relaxed. LKG6 names `_destroyDesign`. LKG8 mirrors the wordmark instead of the star, and the palette
swaps `PALE_4` for `SUCCESS` and `DANGER_TEXT`; veils are now limited to brand colours, which was not
checked before. LKG12 keeps the strict flag and the still notice, and ties it to the frame. LKG16
keeps `y_expand` with `y_align START`. All others are unchanged.

## 4. Verification

- `cargo test --locked -p soos-lock-eyes`: 38 tests.
- `cargo test --locked -p soos-invariants gnome`: LKG and LKD contracts, with `node`.
- `scripts/gnome_lockscreen_check.sh` on GNOME Shell 46, with one and with two monitors: 105 checks. Share of one
  processor core used by the shell at 2560 x 1600, headless: nothing is drawn at rest by the banner, the
  curtain and `off`; banner scanning about 5 %; curtain scanning 6 to 20 % on one monitor, up to
  25 % on two, for at most 4.8 s; eyes 4 to 10 % at rest and about 40 % while they look around during a scan
  (measured by the independent review on a busy PC; the core limits each look to 5.5 s, then pauses).

## 5. Found on the way

- `St` replaces the background colour by a gradient instead of drawing it on top: one band in three
  was almost black until its tint became an actor of its own.
- A full repaint of the eyes took about 14 ms in cairo, too much for the process that draws the
  whole desktop. The dark dots are now a layer painted once.

- The first independent review found that the notice of the remote view slid inside the banner, and
  that a design that could not be built took the notice away with it. The notice is now put in place
  without any transition, a failing design is replaced or dropped alone, and the sandbox check looks
  at the notice in every drawn frame and injects both faults. The second review found that a moment
  without any monitor removed the design until the next lock: it now waits, and the check plays it. The third review found
  that GNOME restarts the extension once for every ordinary extension enabled before it, at the first
  lock, and that the eyes were then drawn several times: the check now runs with three of them.

## 6. Left

The choice in the settings of the desktop app is part 3 of #924 and builds on the new interface.

The owner tried the designs at rest and their exits on the real lock screen on 2026-12-26 (GNOME 46,
Wayland). The only remark was the logo: thin lines on the squares between the two O. This branch takes
in `fix/logo-single-shape` (walkthrough 488), and the banner draws that one-shape logo with strokes
of a whole number of pixels, centred on the island. Still pending in LKD12: scanning, blink, not
recognized, remote view, two monitors and the battery use of the eyes.
