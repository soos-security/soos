# Architect Spec — New Interface of the soos App (`feat/gui-interface-rework`)

Phase 1 document, revision 2. GitHub #920 (umbrella #904) is the product contract (screens, texts, settings, budgets);
this file fixes the code: crates, modules, types, rules, test plan and the order of the work. ADR "[2026-12-25] New
Interface of the soos App". Normative look: `Docs/UI_DESIGN.md`. Normative motion: `Docs/UI_MOTION.md` section 13.
Matrix prefix: `DUI`.

## 1. What decides the architecture

1. `crates/gui` holds 17,037 of 20,000 lines (BL7). The drawings are pure arithmetic and go to their own crate.
2. No custom shader and no paint callback: the README pictures are made by a CPU rasteriser that only knows egui
   meshes, and `soos-gui` forbids `unsafe`. Everything is triangles with a colour per corner, or a small texture.
3. About fifteen contracts read the text of `crates/gui/src/app.rs`. The wiring stays there (constructor,
   `submit_task`, task outcomes, save paths, notices); drawing leaves it.
4. Truth first: a drawing never decides anything. It receives readings and states, and it shows them.

## 2. Crate `soos-scene` (`crates/scene`)

The pure drawings of the desktop interface: cascade, glass, opening, organ pipes, score relief, avatar head.

- `std` only, no dependency of any kind, `#![forbid(unsafe_code)]`, workspace lints, no clock, no I/O, no egui, no
  logging. Time and readings come from the caller. Only `soos-gui` depends on it.
- Reference: the prototype approved by the owner. Where this file and the prototype differ, this file wins.
- **Total**: every public function accepts any `f32` (NaN, infinities, negative sizes) and returns finite numbers.
- **No allocation after the first frame** for the functions marked *per frame*: buffers are kept and refilled.
- Colours are gamma-encoded sRGB in `0.0..=1.0` inside the crate and four 8-bit values **premultiplied by alpha** at
  its border, which is what egui paints.

### 2.1 `paint.rs`

```rust
/// One corner of a triangle. `x`, `y` in points, `u`, `v` in the light table (0 when there is no texture).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex { pub x: f32, pub y: f32, pub u: f32, pub v: f32, pub color: [u8; 4] }

/// Triangles in painting order. Kept from one frame to the next, so a frame allocates nothing.
#[derive(Clone, Debug, Default)]
pub struct Mesh { pub vertices: Vec<Vertex>, pub indices: Vec<u32> }
```

`Mesh::clear` keeps the capacity. The module also holds what every drawing shares, `pub(crate)`: `clamp01`, `mix`,
`mix3`, `seg`, `smooth`, `sm`, `heavy`, `glide`, `note`, `flick`, `Spring` (value, speed, `step(to, stiffness,
damping, dt)` with `dt` split so that it stays stable up to 0.1 s), `rgba(rgb, alpha) -> [u8; 4]`.

### 2.2 `bands.rs`: the cascade at rest

```rust
pub const FRAME: [f32; 2] = [2559.0, 1449.0];           // the design frame, in frame pixels

/// Where the design frame lands in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit { pub scale: f32, pub x: f32, pub y: f32 }
impl Fit {
    pub fn cover(width: f32, height: f32) -> Self;      // fills the window, centred, never distorted
    pub fn to_window(self, p: [f32; 2]) -> [f32; 2];
    pub fn to_frame(self, p: [f32; 2]) -> [f32; 2];
}

pub struct Bands { /* mesh, per-vertex constants, light of each step */ }
impl Bands {
    pub fn new() -> Self;
    pub fn place(&mut self, fit: Fit, pixel: f32);       // positions; `pixel` = one physical pixel in points
    pub fn rest(&mut self, t: f64);                      // per frame: colours at rest
    pub fn mesh(&self) -> &Mesh;
}
```

Geometry, gradient and light are those of the ticket, section 3. The outer edge of each band gets one more column,
one physical pixel wide, whose alpha falls to 0: egui does not smooth the edges of a raw mesh. `t` is `f64` and is
reduced to one period before any `f32` arithmetic, so the light is as smooth after a week as after a second.

### 2.3 `glass.rs`: the fill of the tiles

```rust
pub const GLASS_SIZE: [usize; 2] = [96, 54];
pub const GLASS_PALE: f32 = 0.75;                        // share of the pale in the mix
pub struct Glass { /* texels -> triangle and weights, blurred picture */ }
impl Glass {
    pub fn new(bands: &Bands) -> Self;
    pub fn of_opening(opening: &Opening) -> Self;        // the glass of the tiles that arrive
    pub fn update(&mut self, bands: &Bands);             // per frame, at rest: mixed with the pale
    pub fn follow(&mut self, opening: &Opening);         // per frame, during the opening: without the pale
    pub fn pixels(&self) -> &[[u8; 4]];                  // opaque, row by row from the top
    pub fn uv(fit: Fit, p: [f32; 2]) -> [f32; 2];        // window point -> picture, 0..=1
    pub fn bounds() -> ([u8; 3], [u8; 3]);               // darkest and brightest value at rest (after `update`)
}
```

The picture is built from the colours the bands hold at that moment (three corners and three weights per texel, found
once), blurred with the prototype's kernel (`exp(-f² / 22)`, 15 taps at 160 x 90) and mixed with the pale. `bounds`
feeds the contrast tests: the text of the app must stay readable on both ends.

### 2.4 `opening.rs`: the start-up "Orgue"

```rust
pub const OPENING_START_S: f32 = 6.5;                    // clock of the start-up: V17 plays before and behind it
pub const OPENING_END_S: f32 = 10.0;
pub const BAR_AT_S: f32 = 8.6;
pub const STATUS_AT_S: f32 = 9.4;

pub struct Arrival { pub glass: f32, pub text: f32, pub rise: f32, pub scale: f32 }
impl Arrival {
    pub fn layers(self) -> (f32, [u8; 4]);               // opacity of the picture, colour laid over it
    pub fn edge_light(self, light: f32, p: [f32; 2], out: [f32; 2], deep: f32) -> [u8; 4];
}
pub fn tile_light(at: f32) -> f32;                       // light the opening throws on the edges of the tiles
pub fn tile(at: f32, centre_x: f32) -> Arrival;          // `centre_x` in frame pixels
pub fn bar(at: f32) -> Arrival;
pub fn status_line(at: f32) -> f32;                      // 0.0..=1.0 of its length

pub struct Opening { /* small sky, mesh */ }
impl Opening {
    pub fn new() -> Self;
    pub fn place(&mut self, fit: Fit, pixel: f32);
    pub fn light(&mut self, at: f32, t: f64);            // per frame
    pub fn mesh(&self) -> &Mesh;
}
```

The sky (night, flame field, final gradient) is evaluated on a grid of 64 x 36 and the bands refract it corner by
corner, as the prototype's glass material does. At `OPENING_END_S` the picture is the one of `Bands::rest` at the same
`t`, within one step of 255 on every corner: nothing jumps when the drawing changes hands.

### 2.5 `pipes.rs`: the organ pipes

```rust
pub const PIPES: usize = 16;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage { Idle, Running { taken: u8 }, Refused, Done }

pub struct Pipes { /* springs, light, sheet, mesh */ }
impl Pipes {
    pub fn new() -> Self;
    /// `yaw` in degrees leans the highlight. `still` = reduced motion: the final state at once.
    pub fn step(&mut self, stage: Stage, yaw: f32, dt: f32, still: bool) -> bool;   // per frame; true = still moving
    pub fn draw(&mut self, width: f32, height: f32, pixel: f32) -> &Mesh;           // per frame; 0,0 = top left
    pub fn heights(&self) -> &[f32; PIPES];                                         // share of the picture height
}

/// One pipe of the Profiles page.
pub struct Tube { pub left: f32, pub right: f32, pub top: f32, pub bottom: f32, pub chosen: f32, pub old: bool }
pub fn tube(mesh: &mut Mesh, tube: &Tube, pixel: f32);
```

The drawing also darkens the two sides of the picture under the pipes and sends one sheet of light across it for each
sample or burst of samples, as in the prototype. `taken` is the number of samples the session really holds. The pipes follow it with their own clock, because four
samples can arrive within 0.13 s, and they never show more light than samples: `taken` pipes at most stand up.

### 2.6 `horizon.rs`: the relief of the score

```rust
pub struct Horizon { /* ring of 64 readings, spring, held figure, mesh */ }
impl Horizon {
    pub fn new() -> Self;
    /// Radius of the bottom right corner, in points; square until then.
    pub fn round(&mut self, radius: f32);
    /// One new reading of the analysis. `None`: there is nothing to compare; the relief empties at once.
    pub fn read(&mut self, reading: Option<Reading>);
    pub fn step(&mut self, dt: f32, still: bool) -> bool;                            // per frame; true = still moving
    pub fn draw(&mut self, width: f32, height: f32, pixel: f32) -> &Mesh;            // per frame
    pub fn figure(&self) -> Option<u8>;                                              // percent on screen
}
pub struct Reading { pub score: f32, pub threshold: f32, pub accepted: bool }
```

- The figure is always a real reading, rounded, at most 330 ms old, held while the reading moves by less than 0.8
  point. It is never an average and never the value of the spring.
- `accepted` comes from the pipeline. The crate never compares a score with a threshold.
- No reading: no relief, no figure, no trace of the previous person.
- No new reading for one second, or no painted frame for one second: what is on screen is no longer the last twelve
  seconds, so it goes too. The caller gives each reading once and keeps calling `step` while the analysis is silent.

### 2.7 `avatar.rs`: the head

```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose { pub yaw: f32, pub pitch: f32, pub roll: f32 }                      // degrees, as the analysis gives them
pub struct View { pub x: f32, pub y: f32, pub scale: f32, pub pixel: f32, pub built: f32 }

pub const LIGHT_SIZE: [usize; 2];                                                    // the table of lights
pub fn light_table() -> Vec<[u8; 4]>;                                                // opaque, made once
pub struct Avatar { /* mesh, smoothing, sorted triangles */ }
impl Avatar {
    pub fn new() -> Self;
    pub fn aim(&mut self, pose: Option<Pose>);                                       // None: nobody, faces front
    pub fn step(&mut self, dt: f32, still: bool) -> bool;                            // per frame; true = still moving
    pub fn draw(&mut self, view: &View) -> &Mesh;                                    // per frame; uses `u`, `v`
    pub fn pose(&self) -> Pose;                                                      // what is drawn
}
```

- The head comes from `assets/head.bin`, made by `tools/head.mjs` from signed distance functions; both are in the
  repository. The file is embedded, read with bounded, checked arithmetic, and a test proves it is well formed: every
  index in range, unit normals, closed parts, at most 5,000 corners and 9,000 triangles, at most 160 KiB.
- Shading: the light depends on the material and on the turned normal only, so it is computed once into a table of
  small spheres and each corner looks it up. Occlusion, cheeks and the shade of the hair go through the corner's colour.
- Back faces are dropped, triangles are sorted by depth, and each edge between a front and a back face gets a strip of
  one physical pixel that fades out, so the outline is smooth without multisampling.
- `built` (0 to 1) raises the head level by level during an enrolment; 1 draws it whole. Above the level only thin
  horizontal lines of the head show, and the level itself is a thin bright band.
- The instrument round the head is part of the drawing: a ring round the neck for the yaw, an arc on the right for the
  pitch, an arc over the head for the roll. Each is pale; the part between zero and the angle drawn is blue and ends
  with a tick. The far half of the ring passes behind the head.
- The eyes stay open and still: the app does not read them, so a blink would be a movement without a reading.

## 3. Crate `soos-settings` (`crates/settings`)

The catalogue of the Settings page and the list of changes that `soos-admin settings apply` accepts. Specified in its
own section of this file before the settings step starts (section 9), after the security audit of the write path.

## 4. `soos-gui`

| File | Contents |
|---|---|
| `app.rs` | wiring only: constructor, worker, tasks, outcomes, notices, save paths, which page is open |
| `theme.rs` | the new tokens beside the old ones; no old value changes |
| `interface/grid.rs` | the grid of the ticket for any window: `u`, tab pills, notch, tiles of each page (pure) |
| `interface/stage.rs` | textures and meshes of `soos-scene`, repaint rate, pause when hidden, reduced motion |
| `interface/glass.rs` | one tile: shadow, fill, rim |
| `interface/controls.rs` | button, switch, segments, stepper, menu, slider, field, tag, row: one look, one focus mark, one name each |
| `interface/icons.rs` | the line icons, as polylines |
| `interface/shell.rs` | background, bar, tabs, notch, status line, service menu, notices, messages, dialogs, Fondu |
| `interface/camera.rs` | why there is no picture: title, sentence, buttons, details, for every camera state |
| `interface/feed.rs` | the picture with its layers, the sentences over it, the card that replaces it |
| `interface/head.rs` | the avatar tile, shared by Live and Enrollment |
| `interface/dialogs.rs` | the question, the wait for the administrator password |
| `interface/live.rs`, `enrollment.rs`, `profiles.rs`, `settings.rs`, `tour.rs` | one file per page |
| `thresholds.rs` | the thresholds of the daemon for the preview |

Rules:

1. A page is a function of the state: it returns what the person asked for (`Vec`-free enum of requests) and `app.rs`
   carries it out. No page submits a task, reads a file or starts a thread.
2. The tile content keeps its size in the worst state of its own page: nothing moves when a state changes.
3. Warnings are painted at full strength on the first frame of a page, Fondu included.
4. `App::logic` drains the outcomes and asks the question before closing, so a hidden window still answers; a close
   request received while hidden is cancelled there and the window comes back with the question.
5. The camera only matters to Live and Enrollment. Profiles and Settings open without a frame.
6. Repaint: Live and Enrollment at the rate of the frames; the cascade alone at 20 per second at most with
   `request_repaint_after`; nothing when the window has not the focus (Wayland tells neither "minimised" nor "covered",
   but both take the focus away), or when motion is reduced. The score goes one second after the last new picture, and
   its tile says "No reading".
7. The picture uses one texture for its whole life (`TextureHandle::set`).
8. A warning that is known ends the start-up at once: remote camera view, alarm that went off, developer store, failed
   action, camera problem. A camera view that this account does not have is the usual case, not a problem. A stopped
   service does not end it: its sentence stands whole over the picture. The tour waits for the end of the start-up.
9. On Profiles and Settings the vision worker neither analyses nor asks for a picture (`WorkerSharedInput::camera_idle`), and the camera goes to standby in both modes (DUI111).
10. The preview judges with the thresholds of `daemon.toml` (`soos_enrollment_cli::read_enrollment_thresholds`, the
    reader of `soos-enroll`). When the file cannot be used, the built-in ones stand in and the analysis says so.
11. A normal user is never given a match score or word: the template is readable by root or in the developer store
    only. The score tile then shows the liveness, and "Compare with" says why (decision A of the ticket).

## 5. Security and truth invariants touched

| Invariant | How it is kept |
|---|---|
| One administrator prompt at a time | `submit_task` stays the only caller of `self.tasks.submit(` |
| Fail-closed camera rules | the decisions of `camera_mode` and `ipc_camera` are not edited; `camera_source` only gains "Try again", which asks the same question again and never changes its answer (DUI35, DUI36) |
| Remote camera view notice first on every page | `render_notices` stays in `app.rs` and calls `remote_view_notice(` first |
| Unknown daemon never looks active | `DaemonSwitch::present` is reused; the opening draws the status line from the same value |
| No new information leaves the daemon | the match score of a normal user is not added here (owner decision A of the ticket) |
| No biometric data kept longer | the new drawings receive numbers (score, pose), never a frame, a crop or an embedding; the last score and the last aligned face leave with their frame |
| A warning is never delayed | `Page::warning` paints without veil nor arrival; rule 8 of section 4; tests DUI72, DUI74 |
| Opening a page never asks for a password | the list of profiles is asked by "Show profiles" only |
| Nothing new runs as root | the settings writer is a separate pull request with its own audit |

## 6. Performance

Budget: section 9 of the ticket. Measured before the first change on `309fc5b8` (release-fast, private headless
display, window 2360 x 1500 points, simulated camera): interface thread 27 % of one core on Live and on Profiles, 150 MB
resident (54 MB private), first window 70 to 76 ms, program 38.5 MB.

## 7. Test plan

| Rows | What they prove |
|---|---|
| DUI1 to DUI9 | `soos-scene`: finite for any input, no allocation after the first frame, geometry and light equal to the reference formulas, opening ends on the state at rest, light period, bounds of the glass |
| DUI10 to DUI19 | pipes, relief and avatar: never more pipes than samples, the figure is a real reading, nothing left of the previous person, asset well formed, outline and depth order |
| DUI20 to DUI29 | crate rules: `std` only, forbids `unsafe`, registered, documented, only `soos-gui` depends on it |
| DUI30 to DUI49 | shell and pages: grid, contrast on both ends of the glass, focus, names, texts, states, Fondu, repaint policy, no camera needed for Profiles and Settings |
| DUI50 to DUI69 | settings: one row per catalogue entry, state read and not asked, search, every text and command of the old tour still present |
| DUI70 to DUI79 | opening: input held back, skip, reduced motion, hard cap, truth of the status line |

Each row has a test that fails before its code exists. Migrated contracts keep their old name when they can, and the
pull request lists the old and the new assertion side by side.

## 8. Order of the work

1. ADR, `Docs/UI_DESIGN.md`, `Docs/UI_MOTION.md`, this spec, its evaluation.
2. `soos-scene` and its contract.
3. Shell and Live, then Enrollment and Profiles, then Settings and tour, then the opening.
4. `soos-admin settings apply` and the checks of `soos-remote`, in their own pull request.
5. Phone tile, README pictures, measures, removal of the unused drawing code.

## 9. The code that links a phone (first part of #920.7)

Owner trial of 2026-12-27: the page sent people to "Settings, Phone", where nothing could link a phone. Owner choice of
the same day: the code is shown in the app, in this pull request. The drawn phone and the list came next (section 10).

**Path.** "Link another phone", button "Show the code" → a thread runs `soos-remote passkeys list`, then
`soos-remote phone`, reads the symbol and hands it to the window. Every two seconds it lists the passkeys again: a new
one means that the phone is linked. `soos-remote` is not changed: who may link a phone, the tailnet rule of the
registration, the five minutes and the three wrong tries are its own.

| | Rule | Test |
|---|---|---|
| L1 | Nothing runs before the click. The code is asked once per click, on a thread of its own | DUI127 |
| L2 | The code travels through the standard output of the child only: never an argument, the environment, a file, a log, the clipboard, a text on screen or the name of a control | DUI125, DUI127 |
| L3 | Output of at most 16 KiB, read into memory reserved beforehand (no copy is left behind by a buffer that grows) and wiped, as are the modules of the symbol. Their `Debug` says nothing | DUI125 |
| L4 | Only a whole symbol is drawn: square, odd side from 29 to 185, four light modules around it, the four half blocks only, followed by the address. Anything else is "could not be made" | DUI125 |
| L5 | The program is `<home of the account>/.local/bin/soos-remote`, the one of the user unit, with the home of the password database and not of `HOME`; never through a shell nor `PATH`. An app that runs as root never runs it | DUI126 |
| L6 | The picture leaves when the dialog closes, on a change of page, when a phone is linked and after five minutes, by the clock that never goes back and by the one of the wall, whichever comes first (a suspended PC), also while the window is not drawn | DUI126, DUI127 |
| L7 | Each run ends within ten seconds or is killed and reaped. The thread ends with the dialog, and a dialog that is closed before the code is asked has none made. Codes are made one after the other, so the one on screen is the last one, which is the one that the companion keeps | DUI126 |
| L8 | With four passkeys no code is asked: the companion would refuse the fifth | DUI126 |

**Accepted.** A dialog that is closed while the code is being made leaves a code that nobody saw: it ends by itself, and
only its hash is in a file. The window cannot know that a code was refused three times or replaced from a terminal, so it
says "at most" beside the time that is left. Closing the dialog does not take the code back: the phone may be making its passkey at that moment. It
stays usable until its five minutes are over, once, from the tailnet. What the graphics library copied of the symbol is
not wiped: the same lasts for any text on screen.

**Phone nearby.** "Bluetooth pairing" is on the page with its commands (decision D: `soos-admin proximity pair` needs the
administrator and a comparison of two screens). It says what `/run/soos/proximity-status` says, or "Unknown" (DUI128).

## 10. The list of the phones, the drawn phone, and what `main` gained meanwhile (#920.7 without the battery)

Owner request of 2026-12-27: see the devices that are linked and manage their access, or allow one at a time; bring back
the small phone of the approved prototype; and check that everything merged since the prototype has its place. The list
with removal is built: one phone only is obtained by unlinking the others, and a new phone can be linked before the old
one leaves.

**Path.** While the companion runs, the reader of the settings runs `soos-remote passkeys list` and `push list`.
`FeatureAction::Phone` runs `passkeys remove N`, `push remove N` or `sessions revoke-all` on the worker of the features.
`soos-remote` is not changed. Removing a passkey already ends the sessions that it opened.

| | Rule | Test |
|---|---|---|
| P1 | A list is read whole or it is not known: one line that is not understood hides the whole list, never one phone | DUI129 |
| P2 | A phone is known by the fingerprint that the companion prints, a device by its date. The number is looked up again just before the removal; none: nothing is removed; two: refused | DUI130 |
| P3 | Success is said only when the list, read again, no longer has it | DUI130 |
| P4 | Same program as L5, never by root, at most 3 s per run (10 s for the code) and 16 KiB. Nothing runs while the companion is off | DUI131 |
| P5 | Unlinking asks first, and says what a phone can still do from the tailnet. With several phones the question names the fingerprint | DUI130 |
| P6 | The drawn phone says only what was read, makes its changes through the same `Ask` and the same questions as Settings, and answers nothing under a dialog, during a change or while it leaves | DUI132 |
| P7 | A code on the drawn phone leaves with it. Modules smaller than four pixels: the dialog shows it | DUI133 |

**Accepted.** Between the look-up of P2 and the removal, some milliseconds, a removal made in a terminal could shift the
numbers. P3 then says that the phone is still there. A passkey in a cloud account belongs to every device of that account:
unlinking removes it for all of them.

**Rows shown now, as commands to copy** (no new privileged code): "Lost mode" with the state of its two latch files,
"Your security keys", "Configuration file". "Use my face for administrator actions" names
`[auth] extra_face_services`. Still absent, because nothing behind them exists yet: "Restore the recommended thresholds"
and "Diagnostic report". `unlock_history` waits for the phone page that shows it.

**Lock screen design.** The row works on every desktop (LKD13): GNOME and KDE while Scan status is on, quickshell and
swaylock-plugin always; hyprlock keeps its still island.

## 11. The person's own settings, changed by the app (part D6 of GitHub #920, step 1)

Owner decisions: 2026-12-26 (option A: `soos-remote` checks the new file before it takes the place of the
old one) and 2026-12-28 (the app makes the change itself in place of showing a command to copy; the
warning before a sensitive change stays). Step 2, the settings of the administrator, has its own section
and its own audit. This step never asks for a password, never runs anything as root and refuses to work as root.

### 11.1 What changes

| Row | Before | Now |
|---|---|---|
| every key of `remote.toml` that the catalogue has | off in the app for five switches, a command to copy for the rest | changed by the app |
| `lights.keyboard_backlight.*`, `lock-eyes.density` | shown only | changed by the app |
| `unit.soos-lights` | shown only | started or stopped by the app, like the phone companion |
| "Reach this PC from anywhere" | commands of Tailscale, then a line to write by hand | the commands of Tailscale stay (another program, a public address); the last step is a button |

A row whose need is not met stays closed and says what it needs: `soos-remote` refuses such a file.
`intruder_alarm = true` stays a line to write by hand (ITA17, question E of #920).

### 11.2 Rules

- **O1. One writer.** The app puts what the person asked in one queue. One worker takes everything that is
  in it and writes it at once. From the end of a write to the next one at least 3 s pass: with the way back of O6,
  which lasts 2 s or more, systemd does not see more than 5 starts in 10 s.
- **O2. A small edit.** The file is edited, not rendered: comments, order, unknown keys and the
  `[android]` table stay. A new key goes above the first table. The new text is parsed again and nothing is
  written unless exactly the asked keys have exactly the asked values and nothing else moved. Only a value that
  the catalogue offers is written (`Entry::written`).
- **O3. What the page showed.** Each change carries the value that the page showed. When the file holds
  another one by then, nothing of the batch is written, the page is read again and says so.
- **O4. What goes with it.** `Known::follows` adds what cannot stay on without the row, in the same write.
  Nothing is ever turned on besides what the person asked.
- **O5. Checked first.** The new text goes to a file of its own beside the old one (0600, never a link), and
  `soos-remote --config <that file> check-config` reads it: same rules as at its start, no store, no socket,
  no network. (`soos-remote-config: refused` tells a refusal from an older program.) Only the exact answer `soos-remote-config: accepted` lets the file take the place of the
  old one. Any other answer changes nothing. An older `soos-remote` does not know the command: the row says
  that soos must be updated.
- **O6. Way back.** The companion restarts once if it was running, and the app looks whether it stays up. If
  it stopped: when the batch lowered a protection, or changed none, the previous text is put back (only if
  the file is still the one that was written) and the companion restarts. When the batch only raised protections, the
  new file stays: putting the old one back would open again what the person has just closed. The app says which.
  A restart that was not confirmed is not a failure: the file stays and the rows say "Unknown" (GitHub #549).
- **O7. A stopped companion stays stopped.** A change never starts it.
- **O8. Truth.** A switch shows what was read. A switch whose change is on its way says "Turning on..." or "Turning off..." and is closed;
  the other rows stay usable. A stepper or a slider shows the number that is being saved, with "Saving...".
- **O9. The window.** Closing it while a change is on its way waits for the end of it, at most 15 s.
- **O10. Questions.** Every change for which `Entry::lowers` is true asks first, "No" by default, on the
  drawn phone too: with the question of the catalogue, else with the general one of the page. A number asks
  once while the window is open, not at each step. Turning
  something off that protects nothing asks nothing. The alarm itself is the exception: disarming it is undone by one click, and
  the person who comes back to a ringing PC must not meet a question.
- **O11. The setup keeps it.** `scripts/setup.sh` knows every key that the page writes, in the exact form in which
  it writes them, so that its next run neither drops one nor takes the file for one of the person's.

### 11.3 Shape

| Where | What |
|---|---|
| `soos_settings::edit` | pure: `edit(text, &[Change]) -> Result<String, EditError>`, with `toml_edit` (already in the lock file, below `toml`) |
| `soos_gui_onboarding::own_settings` | `Waiting` (in the window, one change for each row, no shared state), `edited`, and the writer: O1 to O7 |
| `FeatureAction::SaveOwn(Vec<Asked>)`, `SetLights`, `SetEyesDensity` | carried by the one `FeatureRunner`; each `Asked` holds the row, the value shown and the new one |
| `Turn::Own` of `settings_state` | a row asks for a value; the page puts it in the queue |
| `soos-remote check-config` | returns after its two reads, before any store |
| `soos-gui-onboarding` | takes `camera_mode`, `camera_source` and `ipc_camera` of `soos-gui`, unchanged, so that `soos-gui` stays under BL7 |

### 11.4 Security audit

| # | Threat | Answer |
|---|---|---|
| S1 | A program of the account writes `remote.toml` or puts words in the queue | It already can write the file and link a phone (accepted, `Docs/REMOTE_COMPANION.md`). The queue is in the memory of the app only. The questions protect from a mistake, not from a program; nothing here says otherwise |
| S2 | Root: `sudo soos` writes in the folder of a person, or runs their program | Refused before anything is read (O1 worker and page), also when only the effective uid is 0 |
| S3 | A link or a file of someone else in place of `remote.toml` | Owner, mode, type and size are checked on the open descriptor, as `soos-remote` does; the write is a rename in the same folder, which must belong to the person and not be writable by others |
| S4 | Two writers: a second window, the setup, an editor | Lock on `remote.toml.bak-app.lock`, for the windows of the app, the value shown (O3), and the same text again just before the rename. A writer without the lock in the microseconds before the rename is accepted: same account, same rights |
| S5 | The check runs another program | `soos-remote` of the home of the account, as for the codes (section 9), never through `PATH` |
| S6 | A failed start leaves less protection than before | O6: never the old file after a change that only raises protections |
| S7 | A failed start leaves the phone without lock, alerts or alarm | O6 in the other case, and a message that says it |
| S8 | A question is skipped by the drawn phone, by the tour or by a fast double click | One function decides (`SoosApp::turn`), used by all three; the queue takes only answered changes |
| S9 | A key of the file, a login or an address in a log | Messages name rows of the catalogue and error kinds only; `check-config` prints one fixed line |
| S10 | A change takes away a sign-in unseen | A restart ends every web session and a running camera view. The page says it once, above the rows of the companion |
| S11 | The number of wrong passwords starts again at each restart (alarm, rate limits) | Any program of the account can restart it today. O1 bounds what the app adds |
| S12 | Copies of the settings that stay | The candidate file is removed on every path; its name is one that `install_remote.sh --uninstall --purge` removes (`remote.toml.bak-*`) |

### 11.5 Contracts that change

Section 11 of #920 approved: `onboarding_feature_tests.rs` (phone features on by a command), ADR 2026-10-13
item (3). Added here: the five switches leave the narrow editor `disable_remote_keys` for O2, so its tests go to
the new editor with the same cases (`[android]` byte for byte, no key added when off by
absence is enough; another table is now left as it is in place of refused, since the edit no longer works on lines); "Saved" after a failed restart holds only for O6, second case.
SPL13 lets `soos-gui-onboarding` use the lock and the folder check of `soos-companion-state`. CWD2 and CWD3 said that the app
has no switch for the failed-password alerts.
RMC-S5 to S11, the passkey rules, the CSP and the address of the companion do not change.

## 12. The settings of the PC, saved together (part D6 of GitHub #920, step 2)

Owner decisions of 2026-12-28: change what you want, then one "Save" and one administrator password; the
settings before come back when the service does not start with the new ones; security audit before the code.
Section 6 of #920 ("One Save, one password") holds the rules; this section says how each is met, and where
the code of today made another choice necessary (12.5).

### 12.1 What the person sees

- A row of the administrator takes the new value at once and says "Not saved yet". Nothing is written, nothing asks.
- A bar at the bottom of Settings counts the changes, with "Discard" and "Save".
- "Save" shows every change in words, from and to. What protects less stands first, with its question. "Cancel" is the
  answer that is ready. Then the administrator password is asked once.
- The answer is one sentence: saved; saved, applies when the service is resumed; nothing changed, and why; put back,
  and why. Closing the window with changes that are not saved asks first.
- Face unlock, arrival and the Wi-Fi rule follow the same way in Settings. In the tour each switch still acts at once.
- Lost mode is armed and ended by the app, at once, after its question and with the password.

Rows that stay with a command: turning the ultrasonic sensing on (question E of #920, and it must be calibrated), a camera
chosen by name, the notice on the lock screen (question E), the list of the security keys, pairing a phone over Bluetooth, the
login file of GNOME and the location service (files of other programs), and what the owner kept in the terminal.

### 12.2 Rules

- **T1. One request.** `pkexec /usr/bin/soos-admin settings apply [--lower-protection]`, the list on standard input: TOML,
  at most 16 KiB, 64 changes and 10 s; each change has a name, the value shown and the new one. An unknown
  name, field or value, or a name twice, refuses the whole. No path, account or program is ever in the list.
- **T2. The account** is `PKEXEC_UID`, or `SUDO_UID` in a terminal; never 0. The camera view, the tap and the arrival are
  for that account only; the other accounts of the file stay.
- **T3. What was shown.** Each value shown is compared with the PC under the lock. Another one refuses the whole.
- **T4. What protects less** is worked out by the command from what it read itself. Without the extra word on its
  command line it refuses, so polkit and the journal hold that word.
- **T5. The edit.** Free keys as in section 11 (O2). The six keys of the marked blocks through the functions of
  `soos-admin absence-lock`, `sonar` and `key-unlock`, always in the order that they need. The blocks are first taken out,
  so a free key never lands in one or behind one. If a key written by hand would move or go with a block, nothing is written.
- **T6. Checked first.** The candidate stands beside `daemon.toml` (0600, exclusive name); `soos-daemon --check-config` reads
  it, by its fixed path, with an empty environment and a time limit. Exit 0 only.
- **T7. Order.** What protects more, then the file with its drop-ins and one restart, then, once the service runs, what
  protects less. `reset-failed` before each restart, the one of the way back included.
- **T8. Way back.** When a step fails or the service is not `active`, everything that was touched goes back in reverse, each
  only if it still is what the command wrote, then one more restart. The answer says whether all of it is back.
- **T9. Paused stays paused.** A service that is `inactive`, `failed` or `deactivating` is not started; the file is written and
  applies later. Any other state restarts it, and a state that cannot be read saves nothing.
- **T10. To the end.** The command leaves the session of the app (`setsid`), so closing the app does not stop it half way. Typed by
  hand in a terminal it may keep that terminal, and Ctrl+C then stops it. A second one is refused while the lock is held.
- **T11. Trace.** One line of the journal for each change: name, old value, new value, account. For the contact only
  "changed".
- **T12. Files.** `/etc/soos` and `daemon.toml` must belong to root and not be writable by others; a link is
  refused (NixOS). A missing folder is made, 0755.

### 12.3 Shape

| Where | What |
|---|---|
| `soos_settings::request` | the list: `Asked`, `encode`, `decode`; `savable(entry, to)` is the closed list, used by both sides |
| `soos_settings::edit_daemon` | free keys and the three rows that are more than one key |
| `soos_settings::Known::put` | a value on top of what was read: the page shows a draft as if it were saved |
| `soos-admin` `settings_text` | pure: T5, blocks included |
| `soos-admin` `settings_apply` | T2 to T12, over a folder, an owner and a runner, so that every fault is tested without root |
| `soos_gui_onboarding::draft` | the changes that are not saved, `Reading::planned` |
| `FeatureAction::SaveSystem`, `SetLostMode` | the one door to `pkexec`, one at a time |

### 12.4 Security audit

| # | Threat | Answer |
|---|---|---|
| R1 | A program of the account builds its own list | It needs the administrator password, and the window of polkit names soos. The list is closed (T1): it can do nothing that the page cannot, and no path, account or program is taken from it |
| R2 | A lie about what protects less | T4: worked out from the files; the mark of the app is never read |
| R3 | The person types the password for something else than what they saw | T3, and the names and values of the journal (T11). A program that shows a false window of its own can lie; polkit names the program, which is all that this design can give |
| R4 | A link, a file or a folder of someone else below `/etc/soos` | T12, `O_NOFOLLOW`, exclusive names, identity looked at again before each rename |
| R5 | A bad file stops the service: no face, no lock by the camera, no lost mode | T6 before, T8 after; the password always works, since the PAM module gives way |
| R6 | The way back opens what the person closed | It gives the state from before, and the answer says it. Keeping half of the changes would leave a state that nobody chose |
| R7 | Killed in the middle | T10 for the app and the terminal. After a power cut: each file is whole (rename, sync), what protects more is there first, and the page shows what was read |
| R8 | The start limit (5 in 320 s) blocks the service after several saves | `reset-failed` before each; crashes in between still count |
| R9 | Text in the contact, in an error of the service | TOML library, `lost_mode_contact_is_valid`, control characters replaced, one line of 300 bytes at most, never in the journal |
| R10 | Face unlock for administrator actions makes the password window open by itself | The row says so and asks; it protects less, so it needs T4. With it on, a program could save while the person sits there: written in the row since #922 |
| R11 | Lost mode by itself locks at once (F6: an old time of last use) | The question of the row and of the save says that the PC can lock when it is turned on after a long time |
| R12 | A key mode without a registered key leaves only the password | The command looks at the store itself and refuses; the page cannot see it. A plain stick counts only where the new file accepts it, and not accepting it any more is looked at too |
| R13 | A second writer (`soos-admin absence-lock`, setup, an editor) | The lock covers this command; the others are seen by the identity check before the rename. The microseconds after it are accepted, as today |
| R14 | Other programs run by root | Fixed paths, empty environment, time limit: `systemctl`, `soos-daemon`, `soos-enroll` |

### 12.5 Where this differs from the text of #920

- The warnings of `--check-config` are only counted by the service; the page says the two that a person can act on
  (face checks too few for the pause between two looks) before Save.
- "The previous file is kept until the service has started once" has no program that could end it. A paused
  service gets a file that was checked, and the answer says that it applies on resume.
- Taking a block out forgets its delay, as `soos-admin absence-lock off` does. Turned on again, the wait is the usual 8 s.
- The command does not take a lock in the other writers.
- The page does not look for a registered key nor for `50-soos-hwkey-fido2.conf` before it offers a mode that needs the key: only
  root can read the first, and saving writes the second. It still asks for a login file with `key_pin`, which it can read.
- With another `--prefix` than `/usr`, `soos-admin` does not find `soos-daemon` at its fixed path: nothing is saved, and
  the answer says so. The commands of the terminal stay.

### 12.6 The page

- **T13. One place.** A row of the administrator is drawn from `Reading::planned`: what was read with the draft on top. The rows of
  the person and the words of the list of sections stay what is so now.
- **T14. A warning is not hidden** by "Not saved yet": a row that cannot work with the draft says why.
- **T15. A row with a half in the service** (the camera view of the phone) writes the half of the person after its question and
  puts the other in the draft; the page Settings opens, so that what waits is seen.
- **T16. The phone at the corner stays down** while the bar is there: it would rise over "Save".
- **T17. After a save** the draft goes once the PC was read again; after a failure it stays. A second save is not offered
  in between.
- **T18. The mask of root.** The command sets its own file mask (022): `pkexec` keeps the one of the program that calls it.
- **T19. Nothing dropped in silence.** A change that the file cannot hold beside the others refuses the list; the page takes the two
  waits of the absence lock and of the ultrasonic sensing out of the draft when their switch goes off.
