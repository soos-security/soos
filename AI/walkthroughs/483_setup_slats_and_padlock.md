# Walkthrough 483 — Slats, pixel logo and walking padlock in `./setup.sh`

- **Date**: 2026-12-26
- **Issue**: GitHub #952 — **Branch**: `feat/setup-pixel-logo`
- **ADR**: 2026-12-26 "Slats, Pixel Logo and Walking Padlock in `./setup.sh`"
- **Matrix criteria**: SSC34 (replaced by the owner's decision), SSC35 to SSC38 (new); the other SSC rows still hold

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
  draws the line under the step that runs, `quarters` and `draw_lock` draw the padlock, `live` moves it, `stroll` and `escort` say what it
  does at a question and on the progress line, and `COMES_OUT`, `JOY` and `ASLEEP` are its longest scenes.
- `scripts/setup_logo.awk` is removed, with the detection of terminals that draw slanted characters.

## 3. How it was chosen

The owner chose among six pixel drawings, then asked for a still propeller and a much smaller and more organic padlock,
which became the character of the lock screen.

That padlock walked at random at the bottom of the window. After a first run on their PC, the owner did not find it
endearing, and chose among four mascots (the padlock that runs, a cat, a drop, a padlock with its key) the padlock that runs
after the progress line, with eyes that look at something.

In the terminal that one (6 x 4 cells) was still too large and not endearing enough: the owner asked for a smaller and simpler
one, close to the mascot of Claude Code. A first drawing of 5 x 3 cells was too close: a flat pink block with side arms and
four legs. The owner liked its size and its scenes, not its shape. It is now drawn in the colours of soos, round and blue, with
white eyes, a pink keyhole and a pink shackle; without legs, it hops. Its life comes from short
scenes instead of single poses: it comes out of the ground and waves, looks where it goes before it goes, sits down to wait
for the count, hops when a key moves the choice, nods off before it sleeps. A scene is a list of drawings, so a new one is one
line of `setup.sh`.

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
before the edges, an end that equals the band. SSC37 reads the line under each step. SSC35 and SSC38 read where the
padlock is drawn: below the page, or on the line that it follows. Each was seen to fail: slats that rise all at once, a key that does not end the opening, a line filled by the
percentage of the whole, a padlock at the bottom of the window, on
the page of a login at risk, that does not follow the line, or that does not jump.

The welcome, password, progress, problem and last pages were filmed on a fake PC with the real engine of GNOME Terminal
(VTE 0.76), in several window sizes and with 256 colours. The page of the pairing code was drawn without its code. The
Tailscale page was not filmed.

## 6. What the review changed

The independent review approved the change and found eight small points. Fixed: Ctrl-Space at the wrong moment stopped a page
until the next key; the screen ended with an error when the
drawing went away between two window sizes; the band was drawn again next to the Tailscale link, in a write too long to be
whole; the padlock still shivered after "Skip"; a variable had the name of one of bash; the matrix check stopped at SSC34; the
documents did not say that the slats of the lock screen are not merged yet.

The review of the padlock that runs asked for changes, all made: at a question it could stand still for a long time, as a
walk was left to chance and often cut by the left edge (now a look and a walk in turn, away from a near edge); the drawing of
the progress took 0.75 s of processor time in 8 s (then 0.31 s, and 0.2 to 0.5 s with the small one that hops, more when the count moves: the line has at most 16 colours to compose, and the wait
starts no process). Loaded runs then showed that the screen read the whole log again after a step, which is slow for a long
build: it now reads the lines that `track` can know. A test that fails closes its screen.

## 7. Limits

The text that `sudo` shows once to a new user used to run over the padlock on the password page, up to a window of 24 x 80. It
now scrolls between the band and the padlock, and pushes the text of the page away when it needs the rows. In a window
narrower than that text, the end of a wrapped row can keep the colour of the terminal.

A window between 24 x 80 and 40 x 156 keeps the small logo: a pixel has no size in between. The complete setup was not run on
a real PC with this change.
