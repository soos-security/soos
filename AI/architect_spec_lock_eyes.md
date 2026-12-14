## Architect Spec — Lock-Screen Eyes Companion (GitHub #840, Linear SOOS-63), revision 1

Branch `feat/lock-eyes-companion` (from `origin/main` 6d691b4e). Phase 1 output for the
plan-evaluator, tester, auditor and developer agents. English only.

Inputs read: issue #840 and its two owner comments, the owner-approved interactive reference
`lock-eyes-reference.html` (version 22, kept outside the repository in the maintainer's handoff
folder; 2,477 lines: `EyeSim`, `Walker`, the brain, IK, springs, the rasteriser, props, giant
mode), `Docs/LOCKSCREEN_WIDGET.md` (§1–§13, the quickshell vignette of §12 in particular),
`crates/lockstatus`, `crates/lock-widget`, `crates/gui/src/intruder_switch.rs` and
`feature_control.rs`, `crates/companion-state`, `nix/package.nix`, `nix/module.nix`,
`scripts/install.sh`, `.github/workflows/ci.yml` and `browser.yml`, `AGENTS.md`,
`AI/DECISIONS.md` (lock-screen ADRs of 2026-10-13, 2026-10-15, 2026-12-10), the matrix prefixes
of `AI/VERIFICATION_MATRIX.md`.

---

## 0. Owner decisions (binding) and facts

### 0.1 Owner decisions

| # | Decision (date) | Where honoured |
|---|---|---|
| D1 | A soos component for the supported lockers, quickshell first, documented and reusable (2026-12-14) | §1, §5 |
| D2 | LED dots, fine density about 124 dots across, 160 and 200 as options | §5.3, §3.1 `density` |
| D3 | Inverted-trapezoid module flush with the top screen edge: flat wide top, straight slanted sides, narrower flat bottom with rounded corners | §5.3 geometry |
| D4 | Upright symmetrical capsule eyes, kept clear of the module edges, moving as a whole (spring shift and bounce, stretch, squash on blink, tilt) | §5.4 |
| D5 | Gaze random plus reactions to soos states (scanning, face recognised, wrong password, intruder alarm, others) | §4 |
| D6 | Scan sequence: background-only effects (laser sweep with afterglow, sonar rings, sparkles); the eyes are never hidden | §5.5, LEY9 |
| D7 | Poke escalation: jelly, dizzy, squeezed shut, then the module falls off | §5.6 (PR A up to squeeze), §6 (fall, PR B) |
| D8 | Fallen companion: dotted IK limbs, spring-blended poses, mood-driven brain (energy, annoyance, dizziness), non-repetitive library of about 50 animations incl. objects, reacts to pointer, clock and soos states, shake, throw, drag back to the top | §6 (PR B) |
| D9 | Giant easter egg: the LED wall fills the screen, only the eyes move | §7 (PR C) |
| D10 | Rests most of the time, never repetitive | §6.3 history penalty |
| D11 | **Opt-in: off by default; the owner can turn it off again at any time** (2026-12-14) | §3 |
| C1 | Fail-safe: never blocks, slows or hides the authentication UI; a crash or missing helper leaves the lock screen unchanged | §3.5, §8 |
| C2 | Reduced motion (`SOOS_REDUCE_MOTION`), photosensitivity (WCAG 2.3.1, no fast flashing) | §5.8, §5.9 |
| C3 | Bounded CPU/GPU on a locked idle machine, no busy loop | §5.10 |
| C4 | Easter eggs deterministic and testable (seeded randomness), **never audible**, nothing leaked to a bystander beyond what the lock screen already shows | §4.3, §8 |
| C5 | Reads no camera image, only states soos already exposes | §4 |

### 0.2 Facts established by reading the code

- F1. There is **no "recognized" lock-screen state** and there must not be one (ADR 2026-10-13
  "Read-Only Lock-Screen State Channel" item (2): the unlock is the success signal; an exact
  success signal would be an oracle). The four states are `idle`, `scanning`,
  `not_recognized`, `awaiting_intent` (`Docs/LOCKSCREEN_WIDGET.md` §2, §6). The eyes therefore
  never learn "face recognised" from soos; the happy reaction is driven by the **locker's own
  unlock** (§4.2), which the locker already knows.
- F2. "Wrong password" is not a soos state either: it is the locker's own PAM result. The
  locker forwards it through a function call without content (§4.2).
- F3. `soos-lockstatus --watch` already merges the daemon state, `--remote-view` and the
  intruder `--alarm` (the v2 signal through the owner-checked reader of §13.1) into one bounded
  JSON line per change, keys in a fixed order, at most 144 bytes today
  (`MAX_ALARM_JSON_LINE_BYTES`, `crates/lockstatus/src/lib.rs:63`). It is the single reader
  every adapter goes through (§13.1). The new feed reuses it (§4.1).
- F4. QML Canvas (`Context2D`) has an HTML5-like API (`beginPath`, `moveTo`, `lineTo`, `arc`,
  `arcTo`, `fill`, `stroke`, `fillRect`, `clearRect`, `save`, `restore`, `setTransform`,
  `globalAlpha`, `fillStyle`, `createRadialGradient`, `isPointInPath`) but **no `Path2D`**; in
  Qt 6 the `FramebufferObject` render target falls back to `Image`. QML imports ECMAScript
  modules (`import "core/index.mjs" as Core`, Qt ≥ 5.12), so one `.mjs` core can run in QML and
  in Node. The reference uses `Path2D`, `performance.now()`, `Math.random()`, `??`, object
  spread and DOM APIs: none of them may enter the core (§5.1).
- F5. Node 24 is on the owner's host (`/run/current-system/sw/bin/node`); the GitHub
  `ubuntu-latest` / `ubuntu-24.04` runner images ship Node ≥ 20. No CI workflow runs Node
  today except the advisory Playwright bench (Docker image). `node --test` needs no package
  and no lockfile.
- F6. `soos-companion-state::read_owned_file` requires mode `& 0o077 == 0` (secrets); a user
  preference written by hand with `umask 022` is 0644, so the setting reader needs its own,
  slightly wider rule (owner, not group/other **writable**) — §3.2.
- F7. `soos-gui` already depends on `soos-lockstatus` and has a per-user switch pattern
  (`FeatureAction::SetIntruderAlarm`, `intruder_switch.rs`, root refusal, off-UI-thread write).
- F8. hyprlock 0.9.5 has no sub-second animation path (whole-second `reload_time`, §13.3) and
  `soos-lock-widget` is a Rust rasteriser without a JavaScript engine; the GNOME Shell extension
  is GJS, which imports ES modules.
- F9. Last walkthrough on `origin/main` is **422**.

---

## 1. Delivery target and phasing

### 1.1 Targets

| Locker | Decision | Why |
|---|---|---|
| **quickshell** | **Target of PRs A–C.** A reusable QML module directory shipped in the repo and installed to `share/soos/quickshell/SoosLockEyes/` | the owner's locker; QML Canvas + ES modules run the shared core unchanged |
| GNOME Shell extension | **Possible later target (not scheduled)**: GJS imports the same `.mjs` core; a St drawing area replaces the QML Canvas | zero logic duplication; separate issue when the owner asks |
| `soos-lock-widget` (swaylock-plugin) | **Not now.** Would need a Rust port of the core; allowed only with golden frames exported by the Node suite so the two ports cannot drift | two sources of truth otherwise (AGENTS "one source of truth") |
| hyprlock | **Won't do.** | no sub-second animation path (F8); a 1 Hz image cannot animate eyes |
| KDE | follows the general KDE adapter plan, if any | — |

### 1.2 Pull requests (each shippable on its own)

| PR | Content | Ships |
|---|---|---|
| **A** `feat(lockscreen): opt-in lock-screen eyes on quickshell` | new crate `soos-lock-eyes` (setting codec, safe read, atomic write); `soos-lockstatus --watch --eyes`; `soos-gui` switch row; QML module `SoosLockEyes` (feed, controller, band); the shared JS core for the band (rng, math, geometry, eyes, scan fx, moods, poke 1–4, clock eggs, pacing, painter); Node test suite + CI step; Rust static invariants; docs §15, ADR, matrix LEY1–LEY19, walkthrough 423 | the band with eyes and every soos-state reaction, opt-in and kill switch |
| **B** `feat(lockscreen): the fallen eyes companion` | poke 5 → fall; `Walker` (states, IK, springs, gait), brain (mood, history), the library (§6.3) incl. the 15 props, shake/throw/drag back, keep-out rectangles, the `LockEyesBackdrop` layer and walker input; LEY20–LEY39 | the companion |
| **C** `feat(lockscreen): giant eyes easter egg and extras` | giant mode (§7), the last tricks that need the locker's clock/field rectangles (climb the clock, lean on the field, high five), host measurement checks; LEY40–LEY49 | everything of #840 |

Walkthrough numbers: next free on `origin/main` at each PR's merge (423 for PR A if nothing
lands first). Each PR refreshes Docs §15 and the matrix.

---

## 2. Scope and blast radius (PR A)

| Item | Kind | Change |
|---|---|---|
| `crates/lock-eyes` (package `soos-lock-eyes`) | **new** business crate, `#![forbid(unsafe_code)]` | setting constants, codec, path, reader, watcher, writer (§3) |
| `crates/lockstatus` | existing | `--eyes` flag of `--watch`, new key, new line bound (§4.1); depends on `soos-lock-eyes` |
| `crates/gui` | existing | `FeatureAction::SetLockEyes(bool)`, new `lock_eyes_switch.rs`, one row (§3.4) |
| `packaging/quickshell/SoosLockEyes/` | **new** | `qmldir`, `LockEyesFeed.qml`, `LockEyesController.qml`, `LockEyesBand.qml`, `core/*.mjs` (§5) |
| `tests/lock-eyes/*.test.mjs` | **new** | Node contract suite (§9.2) |
| `scripts/lock_eyes_tests.sh` | **new** | runs the suite; fails when Node < 20 or missing |
| `.github/workflows/ci.yml` | existing | one step in the Lint job (§9.4) |
| `scripts/save.sh` | existing | runs the script when `node` exists, else warns (like cargo-deny) |
| `tests/invariants/src/lock_eyes_contract.rs` | **new module** | static QML/JS rules, constant pins, packaging (§9.3) |
| `tests/invariants/src/lib.rs` | existing | `soos-lock-eyes` in `test_business_crates_forbid_unsafe_code`; `mod lock_eyes_contract` |
| `scripts/install.sh`, `scripts/uninstall.sh`, `nix/package.nix`, `packaging/**` lists | existing | install the QML directory 0755/0644 under `share/soos/quickshell/SoosLockEyes/` |
| `Cargo.toml` (root) | existing | member + `soos-lock-eyes = { path = "crates/lock-eyes" }` |
| Docs | existing/new | `Docs/LOCKSCREEN_WIDGET.md` §15 (new), `Docs/LOCK_EYES_CRATE.md` (new), `AGENTS.md` and `AI/ARCHITECTURE.md` workspace trees, `Docs/GUI.md` (or the page holding the switch rows) |

Unchanged and must stay so: `pam_soos.so`, the daemon, the protocol, `soos-lock-widget`, the
§12 vignette snippet, the GNOME extension (exact key set: `--eyes` is opt-in), every plain
`--watch` line byte for byte.

Consumers of changed public items: `soos_lockstatus::poll::WatchOptions` (add field `eyes`):
`crates/lockstatus/src/main.rs`, `crates/lockstatus/tests/*`, any construction in
`crates/lock-widget` or `crates/gui` (grep `WatchOptions` before editing; keep a constructor or
`Default` so existing call sites need only `..` or one field).

---

## 3. Opt-in and kill switch

### 3.1 Where the setting lives

`$XDG_CONFIG_HOME/soos/lock-eyes.toml` (else `$HOME/.config/soos/lock-eyes.toml`), next to the
existing user files `remote.toml` and `lights.toml`. A **user file**, not a NixOS or
home-manager option: the owner must toggle it at run time without a rebuild, and a declarative
option would make it read-only in the store. Fixed text written by the GUI:

```toml
# soos lock-screen eyes (Docs/LOCKSCREEN_WIDGET.md section 15). Off by default.
enabled = true
density = 124
```

| Key | Type | Bound | Missing |
|---|---|---|---|
| `enabled` | bool | — | file invalid → off |
| `density` | integer | exactly 124, 160 or 200 | 124 |

Sentinels: no file → **off** (default, D11). Empty file, invalid TOML, duplicate key, unknown
key, wrong type, density outside the set, non-UTF-8, larger than 512 bytes, unreadable,
insecure → **off**. No `"auto"`, no `0`. There is no other way to turn it on.

### 3.2 `soos-lock-eyes` API

```rust
#![forbid(unsafe_code)]
//! The opt-in setting of the lock-screen eyes companion (GitHub #840).

pub const SETTING_DIR_NAME: &str = "soos";
pub const SETTING_FILE_NAME: &str = "lock-eyes.toml";
pub const MAX_SETTING_BYTES: usize = 512;
/// Dots across the module; the only accepted `density` values. Pinned to the JS core.
pub const DENSITIES: [u16; 3] = [124, 160, 200];
pub const DEFAULT_DENSITY: u16 = 124;
/// Re-read period of the setting in `--watch --eyes` (the alarm tick).
pub const EYES_WATCH_POLL_MS: u64 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Density(u16);                    // invariant: value ∈ DENSITIES
impl Density {
    pub const DEFAULT: Self;                // 124
    pub fn new(value: u16) -> Option<Self>; // None outside DENSITIES
    pub fn get(self) -> u16;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setting { pub enabled: bool, pub density: Density }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffReason { NotConfigured, Disabled, NoConfigDir, Invalid, Insecure, TooLarge, Unreadable }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockEyes { Off(OffReason), On(Density) }
impl LockEyes {
    /// 0 when off, else the density: the `eyes` value of `--watch --eyes`.
    pub fn wire_value(self) -> u16;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ParseError { #[error("not UTF-8")] Utf8, #[error("invalid")] Invalid }

pub fn parse_setting(bytes: &[u8]) -> Result<Setting, ParseError>;   // serde deny_unknown_fields
pub fn encode_setting(setting: Setting) -> String;                   // the fixed text of §3.1
/// `xdg_config_home` is used only when absolute and non-empty; else `home` (absolute) + ".config".
pub fn setting_path(xdg_config_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf>;
/// Bounded owner-checked read: O_RDONLY|O_NOFOLLOW|O_NONBLOCK|O_CLOEXEC, fstat on the same
/// descriptor: regular file, owner == uid, mode & 0o022 == 0, len ≤ MAX_SETTING_BYTES.
pub fn read_setting(path: &Path, uid: u32) -> (LockEyes, Option<SettingStamp>);

/// Re-reads only when (dev, ino, len, mtime, mtime_nsec) changed or the file appeared/vanished.
pub struct SettingWatcher { /* path: Option<PathBuf>, uid, stamp, last: LockEyes */ }
impl SettingWatcher {
    pub fn new(path: Option<PathBuf>, uid: u32) -> Self;
    pub fn poll(&mut self) -> LockEyes;     // one open+fstat per call; read only on change
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WriteError { #[error("refused as root")] Root, #[error("insecure directory")] Insecure,
                      #[error("busy")] Locked, #[error("write failed")] Io }

/// Atomic 0600 write (temp + fsync + rename + dir fsync, under `<path>.lock`) through
/// `soos_companion_state::write_atomic`; creates the last directory `soos` with 0700 when
/// missing (never recursively; the parent must exist, be owned by uid, not group/other
/// writable); a symbolic link at the path is replaced, never followed; uid 0 → `Root`.
pub fn write_setting<R>(path: &Path, uid: u32, setting: Setting, random: R) -> Result<(), WriteError>
where R: FnMut(&mut [u8]) -> Result<(), ()>;
```

Dependencies: `serde`, `toml` (workspace), `nix` (open flags), `thiserror`,
`soos-companion-state`. No Tokio, no logging. Nothing here logs.

### 3.3 Runtime toggle and kill paths

| Path | Effect | Latency |
|---|---|---|
| `soos-gui` switch "Lock-screen eyes" (§3.4) | writes `enabled` | next `--watch` tick: ≤ 500 ms + one QML frame, **on an open lock screen too** |
| `rm ~/.config/soos/lock-eyes.toml` (from anywhere, also SSH) | off | ≤ 500 ms |
| editing the file by hand | on/off/density | ≤ 500 ms (an invalid edit is off) |
| `SOOS_LOCK_EYES=0` in the locker environment | **hard kill**: the QML never starts the feed and never instantiates the band | locker restart |
| removing the three QML lines from the locker | the component is gone | locker rebuild |

No restart of the locker is needed for the switch or the file. Phone toggle (`soos-remote`):
**not in A–C** (it would add a write route to the companion for a cosmetic setting); the
lock-screen kill paths above cover "at any time". Can be a later small PR if the owner asks.

### 3.4 `soos-gui` switch

- `crates/gui/src/lock_eyes_switch.rs` (`#![forbid(unsafe_code)]`): `probe_lock_eyes(paths) ->
  LockEyes` (bounded read, never a write), `set_lock_eyes(paths, enabled) -> Result<(), &'static str>`
  run off the UI thread by `FeatureRunner` as `FeatureAction::SetLockEyes(bool)`.
- Row title `Lock-screen eyes`; subtitle `Animated eyes on the quickshell lock screen. Off by
  default.`; an invalid or insecure file shows the switch **off** with the detail line
  `The settings file is invalid; turning the eyes on rewrites it.`
- Turning on keeps a valid existing density, else 124; turning off writes `enabled = false`
  (keeps the density).
- As root: refused with `Run soos-gui as your own user to change the lock-screen eyes.`, writes
  nothing. Fixed English strings, no path or error text from the OS in the UI.

### 3.5 Fail-safe (C1)

Every failure ends with **no eyes and the lock screen exactly as without the component**:

| Failure | Result |
|---|---|
| no setting / invalid / insecure | `eyes: 0` → band not instantiated |
| `soos-lockstatus` missing, killed, crashed, exits | feed `eyes = 0`; restart with back-off 1, 2, 4, 8, 16, 30 s (cap) while locked |
| a feed line longer than 160 bytes, bad JSON, wrong types | that line → `eyes = 0` |
| an exception in the core or the painter | controller `faulted = true` for the rest of this lock: band hidden, timers stopped; reset on the next lock |
| 5 consecutive frames over 50 ms (step + paint) | pacing drops to 10 fps; 5 more → `faulted` |
| daemon down (`available: false`) | eyes idle (same as the adapters: idle hides transport errors) |
| unlock | the component never delays the locker's unlock; it only reacts if the locker keeps its surface during its own exit animation |

---

## 4. State feed

### 4.1 `soos-lockstatus --watch --eyes`

- New flag `--eyes` (requires `--watch`; any other use is a usage error with the existing quiet
  rules: exit 0 empty for `--once`/`--alarm-frame` command lines, else exit 2). Add a row to the
  "Options by mode" table.
- Every line gains a last key `eyes`: `0` when the setting is off, else the density. Key order:
  `state`, `available`, `sequence`, [`remote_view`], [`alarm`], [`eyes`].
- The setting is polled through `SettingWatcher::poll` on the alarm tick
  (`EYES_WATCH_POLL_MS` = 500), independent of the daemon and of `available`; it never adds a
  daemon poll. A change of `eyes` alone writes a line.
- `MAX_EYES_JSON_LINE_BYTES: usize = 160` (worst case with every key today is 122 bytes; the margin matches the existing bounds).
- Plain `--watch`, `--watch --remote-view`, `--watch --alarm` and their combination are
  unchanged byte for byte.

The QML runs exactly
`[lockstatusPath, "--watch", "--remote-view", "--alarm", "--eyes"]` (no shell).

### 4.2 Inputs of the core (and nothing else)

| Input | Source | Meaning in the core |
|---|---|---|
| `state` ∈ {idle, scanning, not_recognized, awaiting_intent}; anything else → idle | feed | mood |
| `available` | feed | ignored for display (F1: transport errors look idle) |
| `remote_view` bool | feed | occasional upward glance towards the camera (already shown by every adapter, §2.1) |
| `alarm` bool | feed | alarm mood |
| `eyes` ∈ {0,124,160,200} | feed | 0 → component off; else density |
| `passwordRejected()` | locker (its PAM conversation failed) | `bad` reaction; 3rd in a row → eye roll |
| `unlocking()` | locker (optional; only if it keeps its surface for an exit animation) | `ok` reaction; never awaited |
| `keystroke()` | locker (optional; **no key value, no length**) | wake; ≥ 7 within 1.2 s → cross-eyed |
| pointer position/press/release | QML handlers on the component's own items (§5.7) | follow, poke, (B) drag |
| local wall time `{month, day, hour, minute}` | QML `Date` read once per second | night owl, pi time, valentine, minute tick |
| `reduced` | `SOOS_REDUCE_MOTION === "1"` | §5.8 |
| `seed` | `Date.now()` at controller creation (tests: fixed) | rng |

The core never sees a key value, text, the password length, an image, a user name or a path.
The Konami code of the reference needs key values typed into the password field: **dropped**;
the sunglasses egg moves to a 1.5 s long press on the module (§5.6).

### 4.3 Mood mapping and priority (one source: `core/moods.mjs`)

Priority (highest first): `alarm` > `scan` (`scanning`) = `intent` (`awaiting_intent`) >
`bad` (locker) > `miss` (`not_recognized`) > `ok` (locker) > `sleep` > `idle`.

| Mood | Reaction (reference `EyeSim.update`) | Ends |
|---|---|---|
| idle | random saccades (900–3,700 ms; night 2,600–6,600 ms), 14 % look down at the clock, 3 % derp, blinks every 1.8–6 s (15 % double) | — |
| scan | eyes forward, wide pupils (1.3 ± 0.1), crisp; background sweep/ripples/sparkles (§5.5) | state change |
| intent | eyes forward, a slow deliberate double blink every 2.5 s (each blink 420 ms) — a demonstration of the gesture; no fx sweep | state change |
| miss | slant 0.6, look down 1.2 s, no head shake (distinct from the password) | 1.6 s |
| bad | look down at the field, frown, shake "no" (reference timings 380/1300/1900 ms); `badStreak` 3 → eye roll over the top with heavy lids (2.2 s); streak resets on `ok` or after 60 s | 1.9 s / 2.2 s |
| ok | hop, smile arcs, wink at 900–1400 ms, burst ring | 2.6 s |
| alarm | red eyes, pupil 0.6, widen 1.12, darting saccades 220–600 ms with jitter; halo breathes with a 2.4 s period; **nothing flashes** | alarm false |
| sleep | after 20 s without input (8 s at night): lids close, sink, dotted "z" rise (§5.4) | any input or state change wakes with a blink |
| remote_view (overlay on idle/sleep) | a 600 ms upward glance every 4–8 s | flag false |

Bystander rule (C4): every reaction mirrors a state the lock screen already shows (scan state,
alarm vignette, remote-view line, the locker's own failure/unlock) or the clock it shows. No
reaction depends on anything else.

---

## 5. Where the logic lives (PR A)

### 5.1 The shared core: dependency-free ES modules

`packaging/quickshell/SoosLockEyes/core/`, ES2017 modules imported by QML and by Node:

| Module | Content |
|---|---|
| `constants.mjs` | `DENSITIES = [124, 160, 200]`, colours, every timing of §4.3, every bound of §5.10, `MAX_FEED_LINE = 160` |
| `rng.mjs` | `createRng(seed)` (mulberry32, `next() ∈ [0,1)`, `range(a,b)`, `pick(weighted, history)` with the reference history penalty ×0.08) |
| `math.mjs` | `clamp`, `ease`, `lerp`, `approach`, `springStep` (sub-steps ≤ 8 ms), `noise`, `segDist`, `inHeart`, `backOut`, `wrapAngle` |
| `geometry.mjs` | module outline `moduleShape(W, H)` (flat top y=0, slanted sides to x = 0.165 W / 0.835 W at y = H, bottom corner radius 0.42 H), `insideModule(x, y, shape)` analytic (replaces `isPointInPath`), `dotGrid(W, H, density)` (reference `resize`, inset 0.6 r) |
| `eyes.mjs` | `createEyes(opts)`, `stepEyes(sim, input, nowMs, dt)`, `eyeShapes(sim, nowMs)`, `classifyDot(x, y, eyes, shades)` → `OFF, ON, HEART, GLINT, LENS, EYE_DARK, HALO_DIM` (reference `EyeSim` without DOM) |
| `fx.mjs` | scan afterglow, sweep, ripples, sparks, burst ring (reference `fx`) |
| `moods.mjs` | §4.3 priority and transitions, poke escalation, clock eggs |
| `feed.mjs` | `parseFeedLine(text) → {state, remoteView, alarm, eyes}` fail-off rules (§3.5) |
| `pacing.mjs` | `frameIntervalMs(sim, flags)` (§5.10), watchdog counters |
| `painter.mjs` | `paintBand(ctx, frame)`: the only drawing code; uses only the whitelisted `Context2D` subset (§9.2 T-PAINT) |
| `index.mjs` | the public surface: `createController({seed, reduced, density, W, H})`, `tick(ctrl, nowMs, input)`, `frame(ctrl, nowMs)`, `paintBand` |

Rules (enforced by the static test of §9.2 T-STATIC):
- no `Math.random`, `Date`, `performance`, `setTimeout`, `setInterval`, `requestAnimationFrame`,
  `Path2D`, `document`, `window`, `fetch`, `XMLHttpRequest`, `WebSocket`, `eval`, `Function(`,
  `import(`, `console`; every `import` is a relative path inside `core/`;
- ES2017 syntax subset for the Qt V4 engine: no `?.`, no `??`, no object spread or rest in object
  literals, no class fields, no `#private`, no BigInt, no regex lookbehind, no top-level await;
- time is always the `nowMs` argument (QML passes a monotonic-ish clock: the controller's
  accumulated `elapsedMs` from timer ticks, never the wall clock); randomness is always the
  controller's `rng`;
- every array that grows has a cap (§5.10).

### 5.2 The QML module (thin)

`packaging/quickshell/SoosLockEyes/`:

```
qmldir                  module SoosLockEyes; LockEyesFeed, LockEyesController, LockEyesBand
LockEyesFeed.qml        one per locker process, at the shell root
LockEyesController.qml  one per lock surface that shows the eyes
LockEyesBand.qml        the top module, last child of the surface
core/*.mjs              §5.1
```

Plugging in (mirrors the §12 vignette parts):

```qml
import "SoosLockEyes"                         // or an absolute path to share/soos/quickshell/SoosLockEyes

// Part A, at the shell root:
LockEyesFeed { id: soosEyesFeed; running: root.active || root.preview
               lockstatusPath: "soos-lockstatus" }
// Part B, inside each WlSessionLockSurface (one surface recommended, §5.2.4):
LockEyesController { id: soosEyes; feed: soosEyesFeed; surface: surf; showHere: true }
// Part C, the last child of that surface, after the clock and the password field:
LockEyesBand { controller: soosEyes }
// Locker hooks (optional): soosEyes.passwordRejected(), soosEyes.unlocking(), soosEyes.keystroke()
```

1. `LockEyesFeed`: `Process` with the fixed argv of §4.1, `stdout: SplitParser` →
   `Core.parseFeedLine`; `running` only while locked and `Quickshell.env("SOOS_LOCK_EYES") !== "0"`;
   restart back-off §3.5; exposes `state`, `remoteView`, `alarm`, `eyes` (0 until the first
   valid line). Stderr is discarded.
2. `LockEyesController` (`QtObject` + `Timer`s): owns the core controller; `active =
   feed.eyes > 0 && showHere && !faulted && surface visible`; a single `Timer` drives
   `tick` + `requestPaint` at `pacing.frameIntervalMs`; a 1 s `Timer` reads the wall clock.
   `active` false → both timers stopped, core state dropped (fresh on the next activation).
3. `LockEyesBand`: a `Canvas` (`renderStrategy: Canvas.Cooperative`, `renderTarget:
   Canvas.Image`) anchored top centre, width `0.44 × surface width` (clamped 280–960 px),
   height `width / 7.6`, `y: 0` (flush with the top edge); `onPaint` calls
   `Core.paintBand(getContext("2d"), controller.frame)` in `try/catch` → `faulted`.
4. Multi-monitor: the locker places the controller and band on **one** surface (recommended: the
   one with the password field; `showHere` binding). Several instances are allowed but each has
   its own brain and cost.

### 5.3 Geometry and rasteriser

Port of reference `pillPath` + `resize` + `classify`: `step = W / density`,
`rows = clamp(round(H / step), 3, 32)`, `dotR = 0.4 × min(step, H / rows)`; a dot is kept when
its centre and its two horizontal inset points (± 0.6 dotR) are inside the module. Drawing order
and colours as the reference `render` (dim `rgba(255,255,255,0.09)`, glow levels 1–5, halo,
lit `#ffffff` or alarm `#ff5c5c`, heart `#ff5b88`, glint, lens; module fill `#111113`, 1 px
outline `rgba(255,255,255,0.08)`). The "z" of sleep and every sign are **dot glyphs** (reference
`GLYPHS` 3×5 table), never `fillText` (no font dependency).

### 5.4 Eyes

Port of `EyeSim.update` / `eyes` / `classifyEye` with the reference constants: capsule
`rx = min(0.17 H × max(sx, 0.95), 0.2 H)`, `ry = min(0.27 H × sy, 0.31 H)`, centre
`W/2 ± 0.62 H`, body offset clamped to ±0.35 H × ±0.05 H, pupil `≤ 0.55 rx`, lids with slant,
happy arcs, wink, stretch on saccades (≤ 0.28), squash on blink, near-eye perspective ≤ +6 %,
breathing ±1.8 % H, per-eye damped springs (K 150/120, C 12; reduced K 40, C 26).

### 5.5 Scan effects (D6)

Afterglow decay `exp(-4.2 dt)`, sweep `x = W(0.5 − 0.5 cos(πt/950))` width 1.8 step, ripples
every 800 ms from both eyes (1,200 ms, radius 0.55 W), sparks `round(0.006 n)` per frame, burst
ring on `ok`. **Glow applies only to dots classified `OFF`**: an eye dot is never dimmed, hidden
or recoloured by an effect (LEY9). Reduced motion: no sweep, ripples or sparks; wide pupils only.

### 5.6 Interactions in PR A

- Follow: the pointer over the surface steers the gaze for 2.5 s (HoverHandler, passive).
- Poke (tap on the module, counted within 4 s, at most 5 kept): 1–2 jelly wobble + glance at the
  pointer; 3 dizzy (opposite pupil spins); 4 squeeze `> <` with a shiver; 5 → **PR A: squeeze
  again** and the core sets `fallRequested` (ignored until PR B; reduced motion: always squeeze).
- Long press 1.5 s on the module → sunglasses for 5 s (replaces Konami).
- Cross-eyed (≥ 7 `keystroke()` in 1.2 s), derp (rare idle), pi orbit (03:14, once per 15 s),
  valentine heart pupils (14 February), night owl lids 0.38 and yawns (00:00–05:00).

### 5.7 Input never steals focus (C1, security)

- The only input items are: one `HoverHandler` on the band's parent (passive, `acceptedButtons`
  none) and one `MouseArea` exactly covering the module (`acceptedButtons: Qt.LeftButton`,
  `preventStealing: false`, `hoverEnabled: false`). PR B adds one `MouseArea` that follows the
  walker's hit box. Nothing else takes pointer input; outside these rectangles events reach the
  locker unchanged.
- No item of the module has `focus: true`, `activeFocusOnTab: true`, `Keys.*`,
  `forceActiveFocus`, `TextInput`/`TextField`, or a `Shortcut`. The locker's field keeps the
  keyboard focus whatever is clicked or dragged (host check E-LEY2).
- The module occupies the top 0.44 W × W/7.6 strip; it never overlaps the locker's field and
  clock in the owner's layout (host check E-LEY1); the band is drawn last (`z` above) only in that
  strip.

### 5.8 Reduced motion (C2)

`SOOS_REDUCE_MOTION=1`: gaze approach k = 5, no stretch, shake, hop, jelly, sweep, ripples,
sparks, darting or jitter; blinks last 420 ms; dizzy turns at 0.3×; **never falls (PR B) and no
giant (PR C)**; "z" static. `SOOS_REDUCE_MOTION=0` or absent → full motion. The portal setting is
not read (same as §8 of the widget doc).

### 5.9 Photosensitivity (C2)

- No element alternates luminance faster than 3 times per second over more than a small area:
  the band's mean luminance and each tile of a 4×2 split of the band never show more than 3
  opposing transitions of ≥ 10 % of full scale within any 1 s window (measured on the core's
  frames at 60 Hz, §9.2 T-FLASH). The alarm red is steady; its halo breathes at 0.42 Hz.
- Scan sweep: a moving band of a few dots, no full-band flash. Burst ring: one per `ok`.
- PR C giant dim: one monotonic ramp of ≥ 1.5 s each way.

### 5.10 Cost and bounds (C3)

| Item | Bound |
|---|---|
| frame interval | 33 ms (30 fps) while anything moves; 100 ms (10 fps) in `sleep`; **no timer** in deep sleep (300 s without input, feed change or clock egg) until the next input or feed change; no timer while inactive |
| dots | ≤ 200 × 32 = 6,400 grid positions; glow `Float32Array` of the dot count |
| ripples | ≤ 8; sparks per frame ≤ 39; "z" ≤ 6; pokes ≤ 5; badStreak ≤ 3 |
| `dt` | clamped to `[0, 0.05]` s; non-finite → 0 (no state change) |
| pointer | non-finite → ignored; clamped to the surface |
| painter | ≤ 16 `fill` calls per frame (one path per class), one `arc` per drawn dot plus one per halo |
| step + paint | advisory: ≤ 2 ms median per band step at density 200 in Node on CI; host E-LEY3: quickshell CPU with the eyes idle ≤ +3 % of one core over eyes off |
| audio | none: no sound module, element or call anywhere (C4, owner rule) |

---

## 6. PR B outline — the fallen companion

- `core/walker.mjs`, `core/brain.mjs`, `core/ik.mjs` (two-bone `ik` of the reference),
  `core/props.mjs` (the 15 props with duration ranges), `core/glyphs.mjs`; `walkerFrame` +
  `paintWalker` in `painter.mjs`.
- States: wobble → fall (gravity 3.2 sH/s², edge bounce) → impact → stunned → grow (5 phases) →
  live; held, fly (throw), landFeet/landSit/crash with reactions, home (flight back, tuck limbs),
  stagger when dizzy.
- §6.3 library (≈ 50, each a pure function of `(walker, at, dt, rng)`): rest — stand, sit (swing,
  doze), sleepLie, meditate, yawn, sigh, rock; fidgets — scratch, lookHand, kick (pebble), tap,
  look, sneeze, hiccup, stretch, think; moves — walk, tiptoe, run, moonwalk, airplane, stagger,
  peek, slide, skate, curious, flee; tricks — wave, jump, dance, spin, cartwheel, backflip,
  juggle, boxing, jacks, robot, floss, music; props — umbrella, book, mug, balloon, flag,
  magnifier, plane, guitar, broom, sign, wand, can, rod, icecream, brush; reactions — getup
  (grumble/brush/laugh), playDead, sulk, oofStay, laughSit, grumpy, shrug, happy, stare; soos
  reactions — lookUp (scan), cheer + run home (ok), facepalm/stomp (bad), panic then sigh
  (alarm), pointClock (minute tick). Weights as `nextBehaviour`; history penalty on the last 2
  behaviours and last 3 props.
- Mood: energy, annoyance (decay 0.025/s), dizziness (decay 0.16/s, 0.05/s held).
- Bounds: particles ≤ 64, decor ≤ 16, reactions history ≤ 4, behaviour duration ≤ 15 s, walker
  fully inside the surface; **keep-out rectangles** (`fieldRect`, `clockRect`, given by the
  locker, optional): the walker's bounding box never intersects them (LEY).
- Layer: `LockEyesBackdrop { controller: soosEyes }` placed **below** the locker's auth content,
  above its background, so the field and clock always draw over the companion; walker input
  through one `MouseArea` following its hit box (no focus).
- Reduced motion: no fall (5th poke squeezes); an open lock that switches to reduced motion sends
  the walker home at once.
- Tests (outline): fall trigger, deterministic 10-minute runs per seed (hash), no behaviour
  repeated 3 times in a row over 10,000 picks, rest share ≥ 50 % of time (D10), IK reach and
  joint continuity, feet planted while walking (foot slip ≤ 0.1 dot per step), keep-out never
  violated, bounds hold under random pointer storms, throw landing classification, drag back
  within the top 15 % → home, photosensitivity on walker frames.

## 7. PR C outline — giant and extras

- `core/giant.mjs`: the reference `startGiant`/`giantState`/`renderGiant` (zoom 1.5 s, search
  10–14 s random holds and double-takes, three knocks with ripples and fog, found → smile + wink,
  shrink 2 s), LED wall pitch `max(6, sW/112)` with total wall dots ≤ 12,000 (pitch raised to
  fit), outline morph trapezoid → screen.
- Drawn in `LockEyesBackdrop` (**below** the auth content): the field and clock stay visible and
  usable; the giant takes no input.
- Triggers: brain pick (`onFor > 25 s`, weight 0.012) or ≥ 5 min quiet; never while scan, intent,
  alarm, bad, within 30 s of a `keystroke()`, or in reduced motion; at most one per 10 min;
  aborted at once (shrink 400 ms) by any keystroke, pointer press, feed change or unlock.
- Extras needing locker rectangles: climb onto the clock, lean against the field, high five.
- Host checks: E-LEY3 CPU in giant ≤ 15 % of one core during the 20 s run; E-LEY4 look.

---

## 8. Security and robustness summary

- No new socket, network, D-Bus, privilege, daemon or PAM change. `soos-lockstatus` reads one
  more user file (bounded, owner-checked, never written by it). Only `soos-gui` (as the user)
  writes the setting.
- The QML: no `XMLHttpRequest`, `Qt.openUrlExternally`, `FileView` write (`setText`), `Process`
  other than the fixed argv, `Qt.createQmlObject`, `Loader { source: <url> }`, sound
  (`QtMultimedia`, `SoundEffect`, `MediaPlayer`, `Audio`), `Quickshell.execDetached`.
- Untrusted input: the feed line (bounded, typed, fail-off), the setting (bounded,
  owner-checked, fail-off), pointer coordinates (finite, clamped). A same-uid program can turn the
  eyes on or off or fake states (cosmetic only; it can already do worse as that user).
- Authentication: the locker's PAM flow and field are untouched; the component never awaits,
  delays, focuses or covers them (§5.7, §7).

---

## 9. Test plan

### 9.1 Rust (PR A red list; one `tests/it` target per crate)

`crates/lock-eyes/tests/it/`:
- `test_ley1_parse_enabled_default_density` — `enabled = true` → `On(124)`.
- `test_ley1_parse_each_density` — 124/160/200 accepted; 0, 123, 201, −1, 1e3 → `Invalid`.
- `test_ley1_parse_rejects_unknown_key_duplicate_wrong_type_empty_non_utf8`.
- `test_ley1_encode_roundtrip_fixed_text` — exact bytes of §3.1.
- `test_ley1_path_rules` — absolute XDG wins; relative or empty XDG → HOME; relative HOME → None.
- `test_ley2_read_missing_is_not_configured`, `..._disabled`, `..._oversize_is_too_large`
  (513 bytes), `..._symlink_is_insecure`, `..._group_writable_is_insecure`,
  `..._other_uid_is_insecure` (uid parameter mismatch), `..._fifo_never_blocks` (returns within
  100 ms), `..._directory_is_insecure`, `..._0644_is_accepted`.
- `test_ley2_watcher_rereads_only_on_stamp_change` (read counter spy), `..._appear_vanish`.
- `test_ley3_write_atomic_0600`, `..._creates_soos_dir_0700_once`,
  `..._parent_group_writable_refused`, `..._replaces_symlink_never_follows`,
  `..._root_refused_writes_nothing`, `..._preserves_density_on_off`.

`crates/lockstatus/tests/it` (or the existing alarm test file pattern):
- `test_ley4_eyes_requires_watch_quiet_usage` (with `--once`: exit 0 empty; alone: exit 2).
- `test_ley4_eyes_key_last_and_values` — 0 / 124 / 160 / 200 with every flag combination; key
  order; line ≤ 160 bytes (worst case with `u64::MAX` sequence and `awaiting_intent`).
- `test_ley4_plain_watch_lines_unchanged` — byte-identical without `--eyes` while the setting
  is on.
- `test_ley4_setting_change_alone_writes_one_line` and `..._no_extra_daemon_poll` (poll spy).

`crates/gui`:
- `test_ley5_probe_off_on_invalid`, `test_ley5_set_on_keeps_density`, `..._set_off_writes_false`,
  `..._root_refusal_fixed_text`, `..._ui_strings_fixed` (no OS error text).

### 9.2 Node contract suite (`tests/lock-eyes/*.test.mjs`, `node --test`, no dependencies)

| Test | Asserts |
|---|---|
| T-STATIC (LEY15) | the banned APIs and syntax of §5.1 are absent from every `core/*.mjs`; imports are relative inside `core/` |
| T-RNG (LEY7) | same seed → identical 60 s frame-hash sequence (60 Hz, scripted inputs); different seed → different |
| T-FEED (LEY6) | valid lines; > 160 bytes, invalid JSON, wrong types, `eyes` ∉ {0,124,160,200} → `eyes: 0`; unknown `state` → idle |
| T-GEOM (LEY8) | every dot inside the trapezoid with inset; top row at the top edge; flat top full width, bottom between 0.165 W and 0.835 W; rows ∈ [3, 32]; dot count monotonic in density |
| T-EYES (LEY8) | eyes upright (`ry > rx`); no `ON` dot within one dot of the outline over 120 s of random input per density; pupil ≤ 0.55 rx; an eye crossing the middle is classified whole |
| T-MOODS (LEY9) | priority table; durations of §4.3; eye roll on the 3rd `bad`; streak reset; sleep after 20 s / 8 s at night; wake on pointer, keystroke, feed change; intent double blink cadence |
| T-SCAN (LEY9) | while scanning the set and count of eye `ON` dots equals the idle eyes at the same gaze ± 0 (glow never on an eye dot); reduced → no glow |
| T-POKE (LEY10) | 1–2 jelly, 3 dizzy, 4 squeeze, 5 squeeze + `fallRequested`; 4 s window; ≤ 5 kept; long press 1.5 s → shades 5 s |
| T-RM (LEY11) | reduced: stretch = shake = hop = 0, no ripples/sweep/sparks, eye centre speed bounded by the k = 5 approach, `fallRequested` never set |
| T-FLASH (LEY12) | §5.9 rule over 60 s of each mood, incl. alarm, at 60 Hz, both motion settings |
| T-BOUNDS (LEY13) | caps of §5.10 under 10 minutes of random input storms incl. NaN/Infinity/negative `dt` and pointers |
| T-PACE (LEY13) | 33 / 100 / none intervals; deep sleep after 300 s; wake rules; watchdog: 5 slow frames → 10 fps, 5 more → faulted |
| T-PAINT (LEY14) | `paintBand` on a recording fake `Context2D` that throws on any member outside the whitelist (`beginPath, closePath, moveTo, lineTo, arc, arcTo, fill, stroke, fillRect, clearRect, save, restore, setTransform, fillStyle, strokeStyle, lineWidth, globalAlpha`); ≤ 16 fills; no `fillText`, no `Path2D` |
| T-CLOCK (LEY9) | night lids; pi orbit at 03:14 only; valentine hearts on 14 February only |
| T-BENCH (advisory, not failing) | prints the median step + paint time at density 200 |

### 9.3 Rust static invariants (`tests/invariants/src/lock_eyes_contract.rs`)

- `test_ley15_qml_never_takes_focus_or_keys` — no `focus: true`, `activeFocusOnTab: true`,
  `forceActiveFocus`, `Keys.`, `TextInput`, `TextField`, `Shortcut` in `SoosLockEyes/*.qml`.
- `test_ley15_qml_no_network_sound_write_or_dynamic_code` — §8 token list.
- `test_ley15_qml_process_argv_is_fixed` — the only `command:` is the §4.1 argv.
- `test_ley16_densities_pinned` — `DENSITIES` of `core/constants.mjs` equals
  `soos_lock_eyes::DENSITIES`; `MAX_FEED_LINE` equals `MAX_EYES_JSON_LINE_BYTES`.
- `test_ley16_packaged_everywhere` — every file of the QML directory is installed by
  `scripts/install.sh`, removed by `scripts/uninstall.sh`, installed by `nix/package.nix`.
- `test_ley16_ci_runs_node_suite` — `ci.yml` Lint job runs `scripts/lock_eyes_tests.sh`.
- `test_business_crates_forbid_unsafe_code` gains `crates/lock-eyes`.

### 9.4 CI and local loop

`scripts/lock_eyes_tests.sh`: `node --version` major ≥ 20 else exit 1 with an English message;
`node --test tests/lock-eyes/`. CI: a step "Lock-screen eyes core (node --test)" in the Lint
job (required, part of CI Success; the runner image provides Node, no `setup-node` action, no
npm, nothing downloaded). `save.sh`: runs it when `node` is present, else a warning.

### 9.5 Host checks (owner, recorded pending in the matrix, LEY17–LEY19)

E-LEY1 look on the owner's mono-lock (band flush with the top, dots, reactions to a real scan,
alarm via the §12.3 dry check, wrong password). E-LEY2 the password field keeps focus after
pokes and long presses; typing works throughout. E-LEY3 CPU while locked idle (eyes on vs off,
`pidstat` on the quickshell process, 5 min). E-LEY4 switch off in `soos-gui` while a lock preview
runs → eyes vanish within 1 s. **No check plays sound.**

---

## 10. Matrix rows (new prefix `LEY`)

| Row | Criterion | PR |
|---|---|---|
| LEY1 | setting codec, densities, path rules | A |
| LEY2 | setting reader safety and watcher | A |
| LEY3 | setting writer (atomic 0600, dir 0700, symlink, root) | A |
| LEY4 | `--watch --eyes` key, order, bound, unchanged plain lines, no extra daemon poll | A |
| LEY5 | `soos-gui` switch | A |
| LEY6 | feed parser fail-off | A |
| LEY7 | determinism (seeded rng, injected time) | A |
| LEY8 | geometry and eye rasterisation | A |
| LEY9 | moods, priorities, scan never hides the eyes, clock eggs | A |
| LEY10 | poke escalation and long press | A |
| LEY11 | reduced motion | A |
| LEY12 | photosensitivity | A |
| LEY13 | bounds and pacing, watchdog | A |
| LEY14 | painter API subset | A |
| LEY15 | QML/JS static safety (focus, keys, network, sound, writes, argv) | A |
| LEY16 | constant pins, packaging, CI step | A |
| LEY17–LEY19 | host checks E-LEY1/2, E-LEY3, E-LEY4 (pending owner) | A |
| LEY20–LEY39 | companion (§6) | B |
| LEY40–LEY49 | giant and extras (§7) | C |

## 11. Docs

- `Docs/LOCKSCREEN_WIDGET.md` **§15 "Lock-screen eyes (quickshell, opt-in)"**: what it is, opt-in
  file and GUI switch, kill paths (§3.3), the three plugging parts and hooks, the owner's
  mono-lock steps (like §12.3), reduced motion, photosensitivity statement (no flashing), cost,
  limits (one surface, no recognised state, hyprlock/swaylock status), dry check
  (`printf 'enabled = true\n' > ~/.config/soos/lock-eyes.toml` then the preview). Add the eyes
  to the §1 table and an `--eyes` row in the §6 options table; §10 security notes line.
- `Docs/LOCK_EYES_CRATE.md` (new crate page), workspace trees in `AGENTS.md` and
  `AI/ARCHITECTURE.md` (`lock-eyes/  # soos-lock-eyes opt-in setting of the lock-screen eyes
  companion: codec, owner-checked read, atomic write (GitHub #840)`), the GUI page for the row.
- No NixOS option: `nix/package.nix` installs the QML directory; the owner's home-manager config
  copies or references `${pkgs.soos}/share/soos/quickshell/SoosLockEyes` (documented in §15).

## 12. ADR (draft for `AI/DECISIONS.md`)

**[2026-12-14] Opt-In Lock-Screen Eyes Companion (GitHub #840; owner decisions of 2026-12-14;
spec `AI/architect_spec_lock_eyes.md`)**: (1) A playful companion on the lock screen, **off by
default**; the per-user file `$XDG_CONFIG_HOME/soos/lock-eyes.toml` (`enabled`, `density` ∈
{124, 160, 200}) is the only way to turn it on; any error reads as off. It is toggled at run time
by the `soos-gui` switch or by removing the file, within 500 ms, without restarting the locker;
`SOOS_LOCK_EYES=0` in the locker environment is a hard kill. No NixOS option (a store file
cannot be toggled at run time); no phone toggle for now. (2) quickshell first: a QML module
`SoosLockEyes` in `packaging/quickshell/` drives one shared, dependency-free ES2017 core
(`core/*.mjs`, seeded randomness, injected time, no I/O) that QML imports and Node tests in CI
(`node --test`, no npm). GNOME may reuse the core later; the swaylock-plugin widget only through
a Rust port checked against golden frames; hyprlock is not supported (no sub-second animation).
(3) State feed: `soos-lockstatus --watch --remote-view --alarm --eyes`, the existing single
reader, gains an `eyes` key (0 or the density); no new lock-screen state. There is still no
"recognized" state: the happy reaction follows the locker's own unlock, the frown its own failed
password, through content-free function calls; the component never sees key values or text.
(4) Fail-safe: never blocks, delays, focuses or covers the authentication UI; the giant mode and
the companion draw below the locker's auth content; any failure removes the eyes for the rest of
the lock. Silent always; reduced motion removes the fall and the giant; no element flashes
faster than 3 Hz. (5) New crate `soos-lock-eyes` (setting only); matrix prefix `LEY`.

## 13. Owner questions

None blocking. Decisions taken that the owner may overrule without reworking PR A: eyes on one
surface (the field's), no phone toggle, Konami replaced by a long press, `not_recognized` gets a
milder reaction than a wrong password, the intent prompt makes the eyes demonstrate the double
blink.
