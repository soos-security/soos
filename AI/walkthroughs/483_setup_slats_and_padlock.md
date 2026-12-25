# Walkthrough 483 — Slats, pixel logo and walking padlock in `./setup.sh`

- **Date**: 2026-12-26
- **Issue**: GitHub #952 — **Branch**: `feat/setup-pixel-logo`
- **ADR**: 2026-12-26 "Slats, Pixel Logo and Walking Padlock in `./setup.sh`"
- **Matrix criteria**: SSC34 (replaced by the owner's decision), SSC35 to SSC37 (new); the other SSC rows still hold

## 1. Problem

The logo was drawn from the contours of the app. In a terminal its long diagonals kept a slight wave, and its smooth
version existed in one family of terminals only. The look of soos had moved on to the slats chosen
for the lock screen (in development on `feat/gnome-lock-designs`). The
progress bar mixed all the steps into one percentage, which was a guess.

## 2. Change

- `scripts/setup_slats.awk` (new) draws the band, with the logo in pixels, and plays the opening. The colours, the light and
  the timing are those of the lock screen ("Lames"): the slats rise one after the other from the centre. Here they stop at
  the top and become the band, and the logo rises with them.
- `setup.sh`: `load_art` keeps the band for a window size, `open_slats` plays the opening and watches the keys, `draw_bar`
  draws the line under the step that runs, `quarters` and `stroll` draw the padlock.
- `scripts/setup_logo.awk` is removed, with the detection of terminals that draw slanted characters.

## 3. How it was chosen

The owner chose among six pixel drawings, then asked for a still propeller and a much smaller and more organic padlock. It is
now the character of the lock screen, in one colour so that its body can stretch and squash at every half row.

The first film of the slats used another opening (a curtain that parts) and a bar made of blocks. The owner asked for the
opening chosen for the lock screen, and for a more refined and logical progress. A step without a count now says so with a
light that passes, instead of a percentage.

The slats were first drawn by bash: 5 pictures a second. The awk program takes 1.8 s for the whole opening with mawk
(Debian and Ubuntu), up to 2.0 s in a window of 60 x 220. busybox awk takes 2.4 s and gawk 2.0 s in 24 x 80.

## 4. A key that was lost

Two tests failed once in the full run, on a busy machine: the screen waited for a key that had been pressed. bash can
swallow a key that comes just when a timed `read` ends. The screen already read its keys that way, so a key was lost now and
then; the new step of 0.15 s fell together with the pause of the tests and made it frequent. Under the same load, 4 of 28
runs failed with the new step and none with the screen of `main`. The screen now reads a key only once it is there and
waits elsewhere: 36 runs passed, those of SSC20 included, which failed under load on `main` too. SSC1 forbids the old form.
The harness also waits for the line that names the keys before it presses Enter, as earlier keys are dropped on purpose.

## 5. Tests

SSC34 and SSC36 read the drawing as the colours of a window: twelve slats, the same logo at both sizes, a centre that opens
before the edges, an end that equals the band. SSC37 reads the line under each step. SSC35 reads where the padlock is
drawn. Each was seen to fail: slats that rise all at once, a key that does not end the opening, a line filled by the
percentage of the whole, a padlock drawn without room.

The welcome, password, progress, problem and last pages were filmed on a fake PC with the real engine of GNOME Terminal
(VTE 0.76), in several window sizes and with 256 colours. The page of the pairing code was drawn without its code. The
Tailscale page was not filmed.

## 6. What the review changed

The independent review approved the change and found eight small points. Fixed: Ctrl-Space at the wrong moment stopped a page
until the next key; the screen ended with an error when the
drawing went away between two window sizes; the band was drawn again next to the Tailscale link, in a write too long to be
whole; the padlock still shivered after "Skip"; a variable had the name of one of bash; the matrix check stopped at SSC34; the
documents did not say that the slats of the lock screen are not merged yet.

## 7. Limits

The text that `sudo` shows once to a new user can run over the padlock on the password page in the smallest window.

A window between 24 x 80 and 40 x 156 keeps the small logo: a pixel has no size in between. The complete setup was not run on
a real PC with this change.
