# `soos-scene` Crate: the drawings of the desktop interface

## 1. Purpose

`soos-scene` (`crates/scene`) turns numbers into triangles. It holds every drawing of the desktop app that is more than
a rectangle, a line or a letter: the calm cascade behind the window, the glass of the tiles, the start-up "Orgue", the
organ pipes of the enrolment, the relief of the score and the avatar head. The look is normative in `Docs/UI_DESIGN.md`,
the movement in `Docs/UI_MOTION.md` section 13, the approved picture in
`Docs/prototypes/desktop_interface_prototype.html`; architect spec `AI/architect_spec_desktop_interface.md` section 2
(ADR 2026-12-25, GitHub #920).

It is a crate of its own because these drawings are pure arithmetic: they build and are tested in seconds without egui,
and `soos-gui` stays under the size limit of `AGENTS.md` "Crate Granularity".

It is a business crate: `#![forbid(unsafe_code)]`, workspace lints, `std` only (no dependency of any kind), no clock,
no I/O, no thread, no logging, no egui. Only `soos-gui` depends on it (matrix DUI20 to DUI25,
`tests/invariants/src/scene_crate_contract.rs`).

## 2. Rules

- **A drawing decides nothing.** It receives a reading, a state or a time and shows it. It never compares a score with a
  threshold and never invents a sample.
- **No frame, no face crop, no embedding, no name** ever enters the crate: only scores, angles, counts and times.
- **Total.** Every public function accepts any number (NaN, infinities, negative sizes) and returns finite ones.
- **Nothing is allocated after the first frame** by the functions called for each frame.
- Lengths are in points, angles in degrees. Colours leave the crate as four 8-bit values **premultiplied by their
  alpha**, which is what egui paints; a colour may be stronger than its alpha, which adds light.
- Edges are smoothed by a strip one physical pixel wide that fades out, because egui does not smooth a raw mesh. That is
  why the drawings ask for `pixel`, the size of a physical pixel in points.

## 3. Public API

| Item | What it draws |
|---|---|
| `Mesh`, `Vertex` | triangles in painting order; kept from one frame to the next |
| `Bands`, `Fit`, `FRAME` | the cascade at rest: `place` on a resize, `rest(t)` for each frame. `Fit` lays the design frame (2559 x 1449) over the window, centred, never distorted |
| `Glass`, `GLASS_SIZE`, `GLASS_PALE` | the cascade blurred into 96 x 54 pixels and mixed with 75 % pale: the fill of every tile. `of_opening` and `follow` do the same for the start-up. `bounds` gives the darkest and the brightest colour of the glass at rest, for the contrast tests |
| `Opening`, `Arrival`, `tile`, `bar`, `status_line`, `OPENING_START_S`, `OPENING_END_S`, `BAR_AT_S`, `STATUS_AT_S` | the start-up "Orgue" from 6.5 s to 10 s and when each piece of the interface arrives on it. At its end it is the cascade at rest, so nothing jumps |
| `Pipes`, `Stage`, `PIPES` | the 16 organ pipes over the picture of the enrolment: one standing pipe per sample the session holds, never more |
| `tube`, `Tube` | one pipe of the Profiles page |
| `Horizon`, `Reading` | the relief of the score: the reading, its mean over 2 s and over 5 s. `figure` is always a real reading; everything goes with the face, or one second after the last new reading |
| `Avatar`, `Pose`, `View`, `light_table`, `LIGHT_SIZE` | the stylised head turned to the measured pose, with one gauge per angle. The light is a small table looked up by the turned normal |

## 4. The head

The head is our own work: `tools/head.mjs` builds it from signed distance functions and writes `assets/head.bin`; both
are in the repository and no model comes from outside. The file is embedded in the program, read with bounded, checked
arithmetic, and a test proves that it is well formed (every index in range, unit normals, closed parts, bounded size).
Run `node crates/scene/tools/head.mjs` to make it again; the result is the same byte for byte.

## 5. Use in `soos-gui`

`crates/gui/src/interface/stage.rs` owns the background and the start-up, `glass.rs` fills the tiles, `feed.rs` and the
page files own the other drawings. They copy a `Mesh` into an egui mesh at a place of the window. There is no shader and
no paint callback, so the pictures of the README and the page tests go through the same code without a screen.

The crate is optimised in debug builds too (`[profile.dev.package.soos-scene]` in `Cargo.toml`): the tests of the window
draw thousands of frames.

## 6. Tests

- `crates/scene/tests/`: the drawings against the values of the approved prototype, any number accepted, nothing
  allocated after the first frame, the light without a visible loop, the end of the start-up equal to the page, never
  more pipes than samples, the figure always a real reading, nothing left of the previous face, the head well formed.
- `tests/invariants/src/scene_crate_contract.rs`: the rules of section 1.

## 7. Verification matrix

`DUI1` to `DUI9` cascade, glass and start-up; `DUI10` to `DUI19` pipes, relief and avatar; `DUI20` to `DUI25` crate rules.
