# Architect Spec — GitHub #1008: the Three Lock-Screen Designs on KDE, quickshell, swaylock-plugin and hyprlock

- **Date**: 2026-12-26 — **Branch**: `feat/lock-designs-everywhere` — **Base**: `feat/gnome-lock-designs` (#1000)
- **Issue**: GitHub #1008 (GitHub-only: no `AI/BACKLOG.md` entry; commits carry `Refs #1008`)
- **Owner decision of 2026-12-26**: bring the designs of #924 to every supported platform, as far as
  each allows; the ring and the star of KDE and swaylock-plugin are replaced.
- **Extends** ADR 2026-12-26 "Three Lock-Screen Designs on GNOME". **Amends** the drawing part of ADR
  2026-10-15 "Lock-Screen Adapters for swaylock-plugin and hyprlock" and ADR 2026-12-18 "KDE Plasma 6
  Lock-Screen Adapter as a Wallpaper Plugin". Their state channel, polling, crash guard and memory
  bounds stay.
- **Out of scope**: PAM, daemon, protocol; the eyes in Rust; the user's picture behind Banner on KDE
  and swaylock-plugin; the text of the choice in the desktop app.

## 1. Files

| File | Change |
|---|---|
| `crates/lockstatus/src/args.rs`, `main.rs` | mode `--design` |
| `packaging/quickshell/SoosLockDesigns/` | new QML module: `SoosDesigns.qml` (picks), `Curtain.qml`, `Banner.qml`, `Eyes.qml`, `DesignsFeed.qml` and `designs.js` (quickshell only) |
| `packaging/kde/org.soos.lockscreen/contents/ui/` | `SoosCard.qml` loads the module, `SoosFeed.qml` and `once.js` read the setting; same five files |
| `crates/lock-widget/src/` | the designs replace the ring and star in `scene.rs`, `render.rs`, `layout.rs`, `raster.rs`, `palette.rs`; `shapes.rs` (island and wordmark) is new |
| `packaging/lockscreen/soos-banner.{svg,png}`, `hyprlock-soos.conf` | the island as a picture (the PNG ships, the SVG is its source) and the state under it |
| installer, uninstaller, `packaging/{arch,rpm}`, `nix/package.nix` | the new files |

## 2. The setting

The file, grammar and default of #924 section 2. `soos-lockstatus --design` prints `curtain`,
`banner`, `eyes` or `off` without a newline and always exits 0: no file, a refused or invalid file, no
home directory, a usage error with another mode or a panic print `banner` (a usage error prints
nothing, like `--once`). It contacts no daemon, takes no lock and never writes to stderr. It is read
once per lock by every adapter. `soos-lock-widget` calls the same function in process.

A design an adapter cannot draw is `banner`: `eyes` on swaylock-plugin, any QML part that does not
load or stops.

## 3. The QML module

- Only `QtQuick`, except `DesignsFeed.qml` (Quickshell). Loaded through a `Loader` with a constant
  URL: from KDE by the path between the two installed folders (`<prefix>/share/`), from quickshell by
  the snippet. A file that does not load leaves the plain background.
- `SoosDesigns`: inputs `design`, `shown`, `remoteView`, `reduced`, `primary`, `ground`, `topTaken`;
  one item behind the locker's own content. It holds the notice "Remote camera view" (always shown
  while true, never moved), the beat timer (1200 ms, at most four beats per scan, none with
  `reduced`), and the fallback to Banner. The whole subtree is `enabled: false`.
- `leave()` plays the exit and returns how long the locker should keep its surface (0 with `reduced`).
- Drawing: the numbers of `extension.js` (bands, light levels, island, line). The island and the
  wordmark are painted once on a `Canvas`; everything else is rectangles and gradients.
- `ground: true` paints what is behind the design: `INK` for Banner, `BLUE` otherwise.
- `topTaken: true` (the eyes companion of #840 is on): Banner and Eyes are not drawn.

## 4. swaylock-plugin

- Pure scene: `Scene::update(view, now)` and `frame(now)`; a frame is a plain value (levels of the six
  places, refusal level, line, words, notice, `animating`). No clock, no I/O.
- Painting per band and per row: a row of a band has one colour, so a curtain frame is row fills.
- Unchanged: one buffer per output and a second only when needed, 30 frames per second at most, no
  frame at rest, no seat, the alarm vignette under the design, the lost-mode sign.

## 5. hyprlock

An `image` block with the island and the logo (`soos-banner.png`, never reloaded) and the existing
`label` block right under it. The label keeps printing the star while idle: hyprlock keeps the last
text when a command prints nothing. A PNG, because no page of hyprlock promises SVG. The setting has
no effect: the blocks are the choice.

## 6. Security invariants

1. No adapter takes input, unlocks, starts a scan or wakes the camera.
2. KDE runs two fixed absolute commands without shell characters, the new one once per lock.
3. The setting is cosmetic, owner-checked and bounded; its content is never printed or logged except
   as one of the four words.
4. No setting hides the notice of a remote view.
5. A failure ends in the plain background and the stock lock screen, never in a broken locker.

## 7. Contracts that described the ring and the star

Owner decision of 2026-12-26. Rows about the state channel, input, memory, polling, kill switch and
crash guard stay word for word. Rows that pinned the ring, the star, the shake and their geometry
(LKA8–LKA10, LKK4–LKK6, LKK8, RVI, DBI22) are carried to the designs with the same strictness: same
words (the banner fades them, 180 ms out and 180 ms in, as on GNOME), same loop bound, same "unavailable looks like Idle", same "nothing outside the damaged box".

## 8. Acceptance

| Row | Requirement |
|---|---|
| LDE1 | `--design` prints the word of the file; no file, invalid, foreign, writable, link: `banner`; exit 0, nothing on stderr, no socket opened |
| LDE2 | The QML module imports only `QtQuick` (`DesignsFeed.qml`: Quickshell), takes no input, logs nothing |
| LDE3 | Colours, wordmark, bands, levels and timings of the QML and of the Rust widget equal those of `extension.js`, `theme.rs` and `brand.rs` |
| LDE4 | The notice shows with the four settings and never moves |
| LDE5 | Beats: at most four per scan, none at rest or with reduced motion |
| LDE6 | A part that fails falls back to Banner once; Banner failing leaves the notice |
| LDE7 | KDE: the fixed commands, the setting read once per lock, the module missing: background and notice |
| LDE8 | quickshell: the parser accepts exactly the four keys; with the companion on, Banner and Eyes are not drawn |
| LDE9 | Widget: scene rules, `eyes` is Banner, `off` is background and notice, nothing painted outside the damaged box |
| LDE10 | hyprlock: the picture is the island and wordmark of the other lockers; the snippet still polls at 2 Hz or slower |
| LDE11 | Every package and the installer ship the module and the picture, and the uninstaller removes them |
| LDE12 | Widget in a headless sway and QML offscreen: every design and state drawn, cost measured |
| LDE13 | A person on real Plasma 6, quickshell, swaylock-plugin and hyprlock (pending) |
