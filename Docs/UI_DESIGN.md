# UI Design: the look of the soos app

Normative look of the desktop app (`soos`, package `soos-gui`, `crates/gui`) since ADR "[2026-12-25] New Interface
of the soos App" in `AI/DECISIONS.md` (GitHub #904, #920). Architect spec: `AI/architect_spec_desktop_interface.md`.
Motion: `Docs/UI_MOTION.md`, section 13. Approved prototype: `Docs/prototypes/desktop_interface_prototype.html` (open
it in any browser; no network request). Contracts: matrix rows `DUI1` to `DUI119`.

The phone page of `soos-remote` follows the same direction; its own values and rules are added here by GitHub #921.

## 1. Direction

1. **Truth first.** Every number is a real reading and every state was read. What is not known is written as not
   known: a dash, an empty ring, a dotted line, never a full dot, a zero or a guess. A drawing never decides anything.
2. **Calm.** One background that lives slowly, clear glass over it, few lines, much room. Nothing blinks, nothing
   bounces, nothing asks for attention that does not need it.
3. **One strict grid.** Tabs and tiles share their outer edges; the same gap everywhere; a state never moves anything.
4. **A warning is never decoration.** It is drawn at full strength on the first frame, at its place, and it does not
   wait for a movement, a change of page or the start-up.
5. **Light theme only.** The window looks the same on a dark desktop.

Never: a picture of a face used as decoration, a realistic head, emoji, a neon accent, a shader, a web font, a network
request, a progress that is not real, a tile inside a tile.

## 2. Units

The design frame is 2559 x 1449 pixels: a maximised window on a screen of 2560 x 1600, which has 1280 x 725 points at
two pixels per point and 2559 x 1449 points at one. One design pixel is `u` points (`interface/grid.rs`, `Unit`):

```
u    = clamp(min(width / 2559, height / 1240), 0.40, 1.0)       places and sizes
text = max(u, 0.46)                                              letters, and the lines that carry them
```

So the letters stay readable in the smallest window (900 x 600 points), and the interface follows the window up to its
own size: on a larger screen nothing is enlarged, the columns and the tabs get wider (section 5).

## 3. Colours

`crates/gui/src/theme.rs` is the single source. The four brand colours keep their values, and so does every older
token: the phone page, the lock screens and the motion prototype are tested against that file. New names stand beside
them.

| Token | Value | Use |
|---|---|---|
| `BLUE` | `#0047BB` | bar, titles, primary buttons, active tab letters, figure of the score |
| `PINK` | `#E59BDC` | star of the brand, second colour of the cascade |
| `PALE` | `#EDF1FF` | third colour of the cascade, active tab, box of a face without a verdict |
| `INK` | `#101820` | text on glass |
| `INK_SECOND` | `#2B3950` | second line of a row, units, sentences that explain |
| `INK_QUIET` | `#43516A` | off, not known, dash |
| `GOOD` | `#0F5A34` | "works", as text or dot on glass |
| `WATCH` | `#7A4300` | "works, with something to know", as text or dot on glass |
| `WINE`, `WINE_HOVER` | `#93243F`, `#B0325A` | refusal and danger, as text on glass and as a button |
| `LINE_ACTIVE` | `#0A9A29` | status line under the logo: the service runs |
| `LINE_PAUSED` | `#FFB020` | status line: the service is paused |
| `SWITCH_OFF`, `SWITCH_EDGE` | `#C3CBE0`, `#5B6B8A` | track and edge of a switch that is off |
| `FIELD` | `#EDF1FF` at 88 % | fill of a text field |
| `DARK` | `#101820` at 95 % | dark strips: sentence over the picture, notice, message, unsaved changes |
| `DOT_BAD`, `DOT_WATCH`, `MARK_DONE` | `#FF7EA2`, `#FFC24A`, `#7FE0A8` | marks on a dark strip |
| `SCORE_LABEL` | `#0B2A66` | name of the number of the score tile |
| `FACE_LIVE`, `FACE_SPOOF` | `#17D873`, `#D4335F` | box over the picture: live, refused; `DOT_WATCH` for each of several faces |

Colour never carries a meaning alone: a dot has its word, a box has its row in the analysis, the status line has its
text for assistive tools and in the service menu.

**Contrast.** Every text colour reaches 4.5:1 on the darkest and on the brightest value the glass can take
(`soos_scene::Glass::bounds`), and every mark 3:1 (matrix `DUI34`). This is why `INK_QUIET` and `WINE` are darker than
in the prototype (`#46546E` and `#9B2947` reach 4.4 and 4.3 at the darkest place).

## 4. Letters

Family names: the default proportional family is Geist 400 and `soos-medium` is Geist 500, both inside the program
(licence OFL 1.1, `LICENSES/Geist-OFL.txt`). The built-in fonts of egui stand behind them for a sign that Geist does not
have, Greek and Cyrillic among them; neither has Arabic, Hebrew, Indian or East Asian letters, which stay empty boxes. Every digit has the same width: a number that changes
does not move. `scripts/build_fonts.py` makes the files from the official release and refuses any other source.
Sizes, in design pixels: title 34, label and button 25, text 24, small text 22, figure of the score 112. Sentence case
everywhere, plain English, no abbreviation that a person outside the project would not know.

## 5. Grid

Values in design pixels (`interface/grid.rs`; matrix `DUI30` to `DUI32`).

| Element | Place |
|---|---|
| Bar | the full width, 72.8 high; tab pills 345.9 x 39, two on the left and two on the right of the notch |
| Notch | 751.4 wide, 93.1 high, in the middle; it carries the logo (316.4 x 39) and the status line (343 x 6) |
| Tiles | left and right margin 71.4, top 122, bottom margin 53, gap 23.1 |
| Right column | 715 wide |
| Live | picture; on the right analysis 504.2, score 211.7, avatar 511.9 |
| Enrollment | picture; on the right form 739, avatar 511.9 |
| Profiles | list; on the right details 739, faces on this PC 511.9 |
| Settings | list of the sections 715, page |

In a window that is wider in proportion than 2559 x 1240, or larger than the design, margins and gaps keep their size;
the right column and the list of the settings keep their share of the width (715 of 2416.2). Each pair of tabs is as
wide as the column under it, or a little shorter in a window as narrow as 900 points, where the notch leaves less room.
The heights of the right column follow the window, but never go under what their lines need: the avatar
gets shorter first, then leaves under 250 design pixels. Notices take their own row above the tiles, which get shorter;
nothing is covered. The picture of the camera is always whole, never cut and never stretched.

## 6. Background and glass

- **Cascade** (`soos_scene::Bands`): six mirrored bands and one centre column that pour from the top and spread at the
  bottom, blue then pink then pale, over a sky that goes the other way. A slow light runs down each band. The formulas
  are in the ticket and in the module. Flat bands with one bright edge: no volume, no gloss.
- **Glass** (`soos_scene::Glass`, `interface/glass.rs`): the cascade blurred into 96 x 54 pixels and mixed with 75 %
  pale, one soft shadow, one white rim of 3 design pixels that is brighter towards the top left. Corner 12.5 design
  pixels. A tile lies on the background, never on another tile.
- Neither may use a shader or a paint callback: everything is triangles with a colour per corner, or one small
  texture, so the pictures of the README and the tests are drawn by the same code without a screen.

## 7. Shell

| Element | Rule |
|---|---|
| Tabs | "Live", "Enrollment", "Profiles", "Settings", each with its icon; when a name no longer fits, its icon leaves first. Selected or not is also said to assistive tools |
| Status line under the logo | full and green: the service runs; amber: paused; pale and dotted: not known yet. It follows `DaemonMonitor` and nothing else |
| Service menu | opens under the logo: the state, one or two sentences that were read, Pause or Resume. While an administrator prompt is open there is no button |
| Notices, in this order | the camera is being viewed remotely (first, on every page, cannot be closed); the alarm went off; the developer store is in use; the last action failed (until it is closed or succeeds) |
| Message | one dark strip at the bottom, 3.6 s, only after an action really succeeded. A failure is never a message |
| Dialog | a tile in the middle over a veil. In a dialog that erases, locks or cuts, the first focus is on "Cancel". Escape and a click outside cancel; "Waiting for your password" offers no false Cancel |

## 8. Controls

One look, one keyboard mark and one name each (`interface/controls.rs`).

- **Button**: 58 high, corner 12.5, blue border at 40 %; one primary button at most in a tile. Kinds: plain, primary,
  danger, quiet, and two for dark strips. A button that cannot be used is drawn at 45 %, and its row says why.
- **Switch**: 84 x 46. It shows the state that was read. While a change is waiting for its answer it stays where it
  is; when the state is not known there is no switch but a word and the actions that remain possible.
- **Segments, stepper, menu, field, chip**: same corner, same border, same letters.
- **Tag**: a dot and a word. Good, to watch and refused have a full dot; off and not known have an empty ring.
- **Keyboard mark**: a white line and a blue line round the control, only while the keyboard is in use. Every control
  can be reached with Tab; arrows move inside a group; Escape closes.
- **Name**: every control and every drawing says what it is to assistive tools. The names are ready and tested; eframe
  is still built without `accesskit`, so no screen reader hears them yet.

## 9. Drawings that carry a reading

| Drawing | What it shows | What it never does |
|---|---|---|
| Layers over the picture | the detection of the frame on screen, at once | it is never smoothed nor kept |
| Score relief (`Horizon`) | three reliefs: the reading, the mean of 2 s, the mean of 5 s. The figure is a real reading, rounded, at most 330 ms old | it is never an average; nothing is left when the face goes, or one second after the last new picture |
| Pipes (`Pipes`) | one standing pipe per sample the session holds, 16 in all | never more pipes than samples; never over the face |
| Avatar (`Avatar`) | the pose the analysis measured, on a stylised head, with a gauge for each of its three angles | never a likeness of the person; its eyes stay open and still, because the app does not read them |
| Pipes of Profiles (`tube`) | one per profile, the newest the tallest | no other meaning is given to their height |

## 10. Words

The words of every state are final and are pinned by the tests of their page. A state has a short word, a sentence that
says what it means, and, when something can be done, one button or one command. A sentence never promises what the
program does not check. A command is shown whole, in the font of the terminal. A sheet of commands has one "Copy" for each step, never one for
all of them: a step can be a check to read first, or the opposite of the one above.

## 11. Changing this page

A change of a value here comes with its test. A new screen follows sections 1 to 10 and adds its row to section 9 when
it draws a reading. A new token is added beside the others, with its contrast.
