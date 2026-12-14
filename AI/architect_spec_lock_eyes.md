## Architect Spec — Lock-Screen Eyes Companion (GitHub #840, Linear SOOS-63), revision 2

Branch `feat/lock-eyes-companion` (from `origin/main` 6d691b4e). Phase 1 output for the
plan-evaluator, tester, auditor and developer agents. English only. Revision 2 (§14) resolves
every finding of `AI/plan_evaluator_report.md` (2026-12-14) and records the owner rulings of
2026-12-14 (§0.1 R1–R3); the body below is already revised.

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
| R1 | **Owner ruling 2026-12-14 (binding): the only toggles are the `soos-gui` switch and the config file.** No phone toggle, no NixOS option | §3.3 |
| R2 | **Owner ruling 2026-12-14 (binding): the eyes show on the main monitor only, the one with the password field** | §5.2 item 4 |
| R3 | **Owner ruling 2026-12-14 (binding): the sunglasses easter egg is dropped entirely** (no Konami, no long press) | §4.2, §5.6 |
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
  in Node. Verified on the owner's quickshell 0.3.1 / Qt 6.11.1 (plan evaluation): `.mjs` imports
  `.mjs`; `Float32Array`, `Map`, `**`, generators, template literals, array rest and `??` work;
  `Path2D` is undefined; **`async function` and object spread are syntax errors**. The reference
  uses `Path2D`, `performance.now()`, `Math.random()`, `??`, object spread and DOM APIs: none of
  them may enter the core (§5.1). An absolute-path QML import is invalid (a `file:` URL is
  needed), and a static import of a missing or broken module makes quickshell refuse the whole
  configuration (no lock screen at all): the component is therefore only ever loaded through a
  `Loader` (§5.2).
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
| **A** `feat(lockscreen): opt-in lock-screen eyes on quickshell` | new crate `soos-lock-eyes` (setting codec, safe read, atomic write); `soos-lockstatus --watch --eyes`; `soos-gui` switch row; QML module `SoosLockEyes` (feed, controller, band); the shared JS core for the band (rng, math, geometry, eyes, scan fx, moods, poke 1–4, clock eggs, pacing, painter); Node test suite + CI step; Rust static invariants; docs §14, ADR, matrix LEY0–LEY19, `AI/BACKLOG.md` entry, walkthrough 423 | the band with eyes and every soos-state reaction, opt-in and kill switch |
| **B** `feat(lockscreen): the fallen eyes companion` | poke 5 → fall; `Walker` (states, IK, springs, gait), brain (mood, history), the library (§6.3) incl. the 15 props, shake/throw/drag back, keep-out rectangles, the `LockEyesBackdrop` layer and walker input; LEY20–LEY39 | the companion |
| **C** `feat(lockscreen): giant eyes easter egg and extras` | giant mode (§7), the last tricks that need the locker's clock/field rectangles (climb the clock, lean on the field, high five), host measurement checks; LEY40–LEY49 | everything of #840 |

Walkthrough numbers: next free on `origin/main` at each PR's merge (423 for PR A if nothing
lands first). Each PR refreshes Docs §14 and the matrix.

---

## 2. Scope and blast radius (PR A)

| Item | Kind | Change |
|---|---|---|
| `crates/lock-eyes` (package `soos-lock-eyes`) | **new** business crate, `#![forbid(unsafe_code)]` | setting constants, codec, path, reader, watcher, writer (§3) |
| `crates/lockstatus` | existing | `--eyes` flag of `--watch`, new key, new line bound, **additive** `watch_with_eyes` (§4.1); depends on `soos-lock-eyes`; no existing test edited |
| `crates/gui` | existing | `FeatureAction::SetLockEyes(bool)`, new `lock_eyes_switch.rs`, one row (§3.4) |
| `packaging/quickshell/SoosLockEyes/` | **new** | `LockEyesFeed.qml`, `LockEyesEyes.qml` (controller + band, the only file the locker loads), `core/*.mjs` (§5) |
| `scripts/lock_eyes_qml_check.sh` | **new** | offscreen quickshell load probe of the module (§9.4); run by `./save.sh` when `quickshell` is present |
| `tests/lock-eyes/*.test.mjs` | **new** | Node contract suite (§9.2) |
| `scripts/lock_eyes_tests.sh` | **new** | runs the suite; fails when Node < 20 or missing |
| `.github/workflows/ci.yml` | existing | one step in the Lint job (§9.4) |
| `./save.sh` | existing | runs `scripts/lock_eyes_tests.sh` when `node` exists and `scripts/lock_eyes_qml_check.sh` when `quickshell` exists, else one warning each (like cargo-deny) |
| `tests/invariants/src/lock_eyes_contract.rs` | **new module** | static QML/JS rules, constant pins, packaging (§9.3) |
| `tests/invariants/src/lib.rs` | existing | `soos-lock-eyes` in `test_business_crates_forbid_unsafe_code`; `mod lock_eyes_contract` |
| `scripts/install.sh`, `scripts/uninstall.sh`, `scripts/setup.sh` (if it lists shared lock-screen files), `nix/package.nix`, `packaging/arch/PKGBUILD`, `packaging/rpm/soos.spec`, `packaging/debian/*` | existing | install the QML directory 0755/0644 under `share/soos/quickshell/SoosLockEyes/`, the same way `hyprlock-soos.conf` ships |
| `AI/BACKLOG.md` | existing | new section `## Lock-Screen Eyes Companion (GitHub #840)` (added with revision 2) |
| `Cargo.toml` (root) | existing | member + `soos-lock-eyes = { path = "crates/lock-eyes" }` |
| Docs | existing/new | `Docs/LOCKSCREEN_WIDGET.md` §14 (new; §13 is the last today), `Docs/LOCK_EYES_CRATE.md` (new), `AGENTS.md` and `AI/ARCHITECTURE.md` workspace trees, `Docs/GUI_APPLICATION.md` |

Unchanged and must stay so: `pam_soos.so`, the daemon, the protocol, `soos-lock-widget`, the
§12 vignette snippet, the GNOME extension (exact key set: `--eyes` is opt-in), every plain
`--watch` line byte for byte.

Consumers of changed public items: **none**. `WatchOptions` and `watch_with_options` stay byte
for byte (they are built and called by the immutable `lockstatus_alarm_tests.rs:528-529, 721,
931`); the eyes feed is an additive function (§4.1) that only `main.rs` calls. No contract
migration is requested.

---

## 3. Opt-in and kill switch

### 3.1 Where the setting lives

`$XDG_CONFIG_HOME/soos/lock-eyes.toml` (else `$HOME/.config/soos/lock-eyes.toml`), next to the
existing user files `remote.toml` and `lights.toml`. A **user file**, not a NixOS or
home-manager option: the owner must toggle it at run time without a rebuild, and a declarative
option would make it read-only in the store. Fixed text written by the GUI:

```toml
# soos lock-screen eyes (Docs/LOCKSCREEN_WIDGET.md section 14). Off by default.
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

/// One open + fstat per poll; the owner and mode rules are re-checked on **every** fstat (a
/// `chmod g+w` or `chown` turns the eyes off at the next poll even when size and mtime keep);
/// the content is re-read only when (dev, ino, len, mtime, mtime_nsec, ctime, ctime_nsec,
/// mode, uid) changed or the file appeared or vanished.
pub struct SettingWatcher { /* path: Option<PathBuf>, uid, stamp, last: LockEyes */ }
impl SettingWatcher {
    pub fn new(path: Option<PathBuf>, uid: u32) -> Self;
    pub fn poll(&mut self) -> LockEyes;     // one open+fstat per call; read only on change
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WriteError { #[error("refused as root")] Root, #[error("insecure directory")] Insecure,
                      #[error("busy")] Locked, #[error("write failed")] Io }

/// Read-modify-write under `<path>.lock` (`try_lock_file`): the current file is read **under the
/// lock** to keep a valid density, then written atomically (0600, temp + fsync + rename + dir
/// fsync) through `soos_companion_state::write_atomic`; creates the last directory `soos` with 0700 when
/// missing (never recursively; the parent must exist, be owned by uid, not group/other
/// writable); a symbolic link at the path is replaced, never followed; uid 0 → `Root`.
/// `enabled` is the only input: the density is taken from the file read under the lock (or 124).
pub fn set_enabled<R, E>(path: &Path, uid: u32, enabled: bool, random: &R) -> Result<(), WriteError>
where R: Deref, R::Target: Fn(&mut [u8]) -> Result<(), E>;   // the `write_atomic` seam as is
```

Dependencies: `serde`, `toml` (workspace), `nix` (open flags), `thiserror`,
`soos-companion-state`. No Tokio, no logging. Nothing here logs.

### 3.3 Runtime toggle and kill paths

| Path | Effect | Latency |
|---|---|---|
| `soos-gui` switch "Lock-screen eyes" (§3.4) | writes `enabled` | next `--watch` tick: ≤ 500 ms + one QML frame, **on an open lock screen too** |
| `rm ~/.config/soos/lock-eyes.toml` (from anywhere, also SSH) | off | ≤ 500 ms |
| editing the file by hand | on/off/density | ≤ 500 ms (an invalid edit is off) |
| `SOOS_LOCK_EYES=0` in the locker environment | not a user toggle (R1): a locker-side safety gate of the `Loader` (§5.2); the module is never loaded and the feed never started | locker restart |
| removing the three QML lines from the locker | the component is gone | locker rebuild |

No restart of the locker is needed for the switch or the file. Owner ruling R1: the switch and
the file are the only toggles; no phone toggle and no NixOS option, in any PR.

### 3.4 `soos-gui` switch

- `crates/gui/src/lock_eyes_switch.rs` (`#![forbid(unsafe_code)]`): `probe_lock_eyes(paths) ->
  LockEyes` (bounded read, never a write), `set_lock_eyes(paths, enabled) -> Result<(), &'static str>` (through
  `soos_lock_eyes::set_enabled`, density read under the lock)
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
| no setting / invalid / insecure | `eyes: 0` → `Loader.active` false, nothing loaded |
| module directory missing, a QML or `.mjs` syntax error, an engine-rejected construct | the `Loader` reports `status === Loader.Error` and stays empty; the locker loads and works (verified behaviour, E-LEY0) |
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
- **Additive API** (finding 4): `WatchOptions` and `watch_with_options` are unchanged. New:
  ```rust
  pub struct EyesWatchOptions { pub remote_view: bool, pub alarm: bool }
  pub fn watch_with_eyes<W: Write>(source: &mut dyn ViewSource, out: &mut W,
      keep_running: &dyn Fn() -> bool, options: EyesWatchOptions,
      alarm: &dyn Fn() -> bool, eyes: &mut dyn FnMut() -> u16,
      clock: &mut dyn WatchClock) -> std::io::Result<()>;
  ```
  `main.rs` calls it only when `--eyes` is given (else `watch_with_options` exactly as today).
  `eyes` returns `LockEyes::wire_value()` of `SettingWatcher::poll`.
- **Own deadline** (finding 6): the setting read has its own 500 ms deadline
  (`EYES_WATCH_POLL_MS`) in the wake computation whatever `--alarm`, `--interval-ms` or the
  daemon back-off; with `--alarm` the two reads share the tick. A change of `eyes` alone writes
  a line.
- **No daemon polling while off** (finding 10): while `eyes` is 0 the function never polls the
  daemon (no `LockState` request, no shared-cache lock); it writes the unavailable view
  (`"state":"idle","available":false,"sequence":0`, `remote_view` false, `alarm` from the file)
  with `"eyes":0`. Polling starts on the first tick that reads a density and stops on the first
  tick that reads 0. With the setting off (the default) the cost per lock is one
  `soos-lockstatus` process and one `open` + `fstat` (plus the alarm file read) every 500 ms.
- `MAX_EYES_JSON_LINE_BYTES: usize = 160` (worst case with every key today is **123** bytes
  with the newline; 160 keeps the margin of the existing bounds).
- Plain `--watch`, `--watch --remote-view`, `--watch --alarm` and their combination are
  unchanged byte for byte.

The QML runs exactly
`[lockstatusPath, "--watch", "--remote-view", "--alarm", "--eyes"]` (no shell); a lockstatus
test in the LMF5 style (`lockstatus_cli_tests.rs`) extracts that argv from `LockEyesFeed.qml` and
asserts `try_parse_checked` accepts it (LEY4).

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
Owner ruling R3: the sunglasses egg (Konami in the reference) is **dropped entirely**: no
`shades` expression, no `GLINT`/`LENS` classes, no long press.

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
| `eyes.mjs` | `createEyes(opts)`, `stepEyes(sim, input, nowMs, dt)`, `eyeShapes(sim, nowMs)`, `classifyDot(x, y, eyes)` → `OFF, ON, HEART, EYE_DARK, HALO_DIM` (reference `EyeSim` without DOM and without the shades) |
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
- dialect = **ES2016 plus the features verified on Qt 6.11.1** (F4: typed arrays, `Map`, `**`,
  generators, template literals, array rest/spread, classes, arrow functions, `let`/`const`).
  Banned: `async`, `await`, `for await`, object rest/spread (`{...x}`, `{a, ...r} =`), `?.`, `??`
  (works on 6.11 but not needed; banned to keep one rule), class fields, `#private`, BigInt,
  regex lookbehind and named groups, top-level `await`, `import.meta`, dynamic `import(`. The
  real engine is checked by the offscreen load probe (§9.4) and host check E-LEY0;
- time is always the `nowMs` argument (QML passes a monotonic-ish clock: the controller's
  accumulated `elapsedMs` from timer ticks, never the wall clock); randomness is always the
  controller's `rng`;
- every array that grows has a cap (§5.10).

### 5.2 The QML module (thin) and the Loader plugging (finding 1)

`packaging/quickshell/SoosLockEyes/`:

```
LockEyesFeed.qml   the feed; copied into, or loaded by, the locker (no import of the module)
LockEyesEyes.qml   controller + band (+ PR B/C layers' shared state), the only file the
                   Loader loads; imports "core/index.mjs" relatively
core/*.mjs         §5.1
```

No `qmldir`, and the locker never writes `import "SoosLockEyes"`: a static import of a missing
or broken module makes quickshell refuse the whole configuration (F4). Plugging:

```qml
// Part A, at the shell root: the feed, behind its own Loader (constant file: URL).
readonly property bool soosEyesAllowed: Quickshell.env("SOOS_LOCK_EYES") !== "0"
Loader {
    id: soosEyesFeedLoader
    active: root.soosEyesAllowed && (root.active || root.preview)
    source: "file:///run/current-system/sw/share/soos/quickshell/SoosLockEyes/LockEyesFeed.qml"
}
readonly property int soosEyes: soosEyesFeedLoader.status === Loader.Ready && soosEyesFeedLoader.item ? soosEyesFeedLoader.item.eyes : 0

// Part B, the last child of the WlSessionLockSurface of the main monitor only (R2):
Loader {
    id: soosEyesLoader
    anchors.fill: parent
    active: root.soosEyesAllowed && root.soosEyes > 0 && surf.screen === Quickshell.screens[0]
    source: "file:///run/current-system/sw/share/soos/quickshell/SoosLockEyes/LockEyesEyes.qml"
    onLoaded: item.feed = soosEyesFeedLoader.item
}
// Locker hooks (optional, guarded): if (soosEyesLoader.item) soosEyesLoader.item.passwordRejected()
//   ... .unlocking(), ... .keystroke()
```

- The URL is a **constant `file:` URL** (the install prefix: `file:///usr/share/...` for
  packages, the profile path above or a store path interpolated by home-manager on NixOS).
  A missing file, a syntax error or an engine-rejected construct only sets `status` to
  `Loader.Error`; the locker keeps working (E-LEY0).
- `screens[0]` is the documented default for "the main monitor"; a locker whose field lives on
  another output replaces that comparison with its own (R2: one monitor, the field's).
- Invariant LEY15 pins this form: the documented snippet in `Docs/LOCKSCREEN_WIDGET.md` §14 has
  no `import` of `SoosLockEyes`, two `Loader`s with constant `file:` URLs, and `active` gated on
  `SOOS_LOCK_EYES` (and `soosEyes > 0` for part B). Inside the module, no `Loader` at all.

1. `LockEyesFeed.qml`: `Process` with the fixed argv of §4.1, `stdout: SplitParser` →
   `Core.parseFeedLine`; restart back-off §3.5; exposes `state`, `remoteView`, `alarm`, `eyes`
   (0 until the first valid line). Stderr is discarded.
2. `LockEyesEyes.qml`: owns the core controller; `running = feed && feed.eyes > 0 && !faulted
   && visible`; one frame `Timer` drives `tick` + `requestPaint` at `pacing.frameIntervalMs`;
   a 1 s wall-clock `Timer` runs only while not in deep sleep (§5.10). Not running → both timers
   stopped, core state dropped.
3. The band: a `Canvas` (`renderStrategy: Canvas.Cooperative`, `renderTarget: Canvas.Image`)
   anchored top centre, width `0.44 × surface width` (clamped 280–960 px), height
   `width / 7.6`, `y: 0`; `onPaint` calls `Core.paintBand(...)` in `try/catch` → `faulted`.
4. One monitor only (R2).

### 5.3 Geometry and rasteriser

Port of reference `pillPath` + `resize` + `classify`: `step = W / density`,
`rows = clamp(round(H / step), 3, 32)`, `dotR = 0.4 × min(step, H / rows)`; a dot is kept when
its centre and its two horizontal inset points (± 0.6 dotR) are inside the module. Drawing order
and colours as the reference `render` (dim `rgba(255,255,255,0.09)`, glow levels 1–5, halo,
lit `#ffffff` or alarm `#ff5c5c`, heart `#ff5b88`; module fill `#111113`, 1 px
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
or recoloured by an effect (LEY9; tested by painting the same frame with fx on and off, §9.2). Reduced motion: no sweep, ripples or sparks; wide pupils only.

### 5.6 Interactions in PR A

- Follow: the pointer over the surface steers the gaze for 2.5 s (HoverHandler, passive).
- Poke (tap on the module, counted within 4 s, at most 5 kept): 1–2 jelly wobble + glance at the
  pointer; 3 dizzy (opposite pupil spins); 4 squeeze `> <` with a shiver; 5 → **PR A: squeeze
  again** and the core sets `fallRequested` (ignored until PR B; reduced motion: always squeeze).
- Cross-eyed (≥ 7 `keystroke()` in 1.2 s), derp (rare idle), pi orbit (03:14, once per 15 s),
  valentine heart pupils (14 February), night owl lids 0.38 and yawns (00:00–05:00).

### 5.7 Input never steals focus (C1, security)

- The only input items are: one `HoverHandler` on the band's parent (passive, `acceptedButtons`
  none) inside the loaded item and one `MouseArea` exactly covering the module (`acceptedButtons: Qt.LeftButton`,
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

### 5.9 Photosensitivity (C2; metric per WCAG 2.3.1, finding 9)

- **Metric** (`core/flash.mjs`, used only by the tests): a *flash* is a pair of opposing
  changes in relative luminance (sRGB → linear, `L = 0.2126 R + 0.7152 G + 0.0722 B`) of
  ≥ 0.10 where the darker state is < 0.80, evaluated per analysis window. The window is the
  WCAG 10° visual field: 341 × 256 px scaled by `screen width / 1024`, slid in half-window steps
  over the surface (band frames are composited at their screen position on a 1920 × 1080
  surface). A window counts as flashing when the flashing pixels exceed **25 %** of its area.
  **Pass**: no window has more than **3 flashes in any 1 s**, and no saturated-red transition
  (WCAG red flash: R/(R+G+B) ≥ 0.8) flashes in any window at all.
- **Confirmed on the reference timings**: a blink is 190 ms (420 ms reduced), a double blink
  queues the second at +280 ms, the next one comes ≥ 1.8 s later → at most 2 flashes per second
  even if an eye counted; an eye covers ≈ 2.3 k px against a 25 % threshold of ≈ 77 k px on a
  1080p surface, so blinks never count. The `intent` double blink every 2.5 s → 2 flashes in a
  window at most. The alarm red is steady (no red transition); its halo breathes at 0.42 Hz.
- PR C giant: eyes may cover the threshold; blinks there stay ≤ 2 per second and the dim is one
  monotonic ramp of ≥ 1.5 s each way, so it passes by construction; T-FLASH covers it in PR C.

### 5.10 Cost and bounds (C3)

| Item | Bound |
|---|---|
| frame interval | 33 ms (30 fps) during reactions, scan, alarm, pokes and pointer follow; **50 ms (20 fps) awake idle** (breathing, saccades); 100 ms (10 fps) in `sleep`; **no timer** in deep sleep (300 s without input or feed change) until the next input or feed change, and the 1 s wall-clock timer is stopped in deep sleep too (clock eggs never wake it); no timer while not running |
| dots | ≤ 200 × 32 = 6,400 grid positions; glow `Float32Array` of the dot count |
| ripples | ≤ 8; sparks per frame ≤ 39; "z" ≤ 6; pokes ≤ 5; badStreak ≤ 3 |
| `dt` | clamped to `[0, 0.05]` s; non-finite → 0 (no state change) |
| pointer | non-finite → ignored; clamped to the surface |
| painter | ≤ 16 `fill` calls per frame (one path per class), one `arc` per drawn dot plus one per halo |
| step + paint | the Node bench (V8) is informative only: it does not represent Qt's engine (a QV4 probe took ≈ 3 ms of JS per frame for 6,400 dots before rasterising, and `Canvas.Image` rasterises in software). **Merge gate of PR A: host check E-LEY3 measured on QV4**: quickshell CPU over eyes off ≤ +3 % of one core awake idle (20 fps) and ≤ +1 % asleep (10 fps), density 124, 5 min each; if awake idle misses, the developer lowers the awake-idle rate to 15 fps and re-measures before merging |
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
- Layer: `LockEyesBackdrop.qml`, loaded by a third locker-side `Loader` (constant `file:` URL,
  same gating as part B, `onLoaded: item.eyes = soosEyesLoader.item`) placed **below** the
  locker's auth content, above its background, so the field and clock always draw over the
  companion; walker input through one `MouseArea` in `LockEyesEyes.qml` following its hit box
  (no focus). LEY15's snippet invariant extends to the third `Loader`.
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
- The module's QML: no `XMLHttpRequest`, `Qt.openUrlExternally`, `FileView` write (`setText`),
  `Process` other than the fixed argv, `Qt.createQmlObject`, `Loader` (none inside the module),
  sound (`QtMultimedia`, `SoundEffect`, `MediaPlayer`, `Audio`), `Quickshell.execDetached`. The
  locker-side plugging uses exactly two `Loader`s with constant `file:` URLs (§5.2).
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
- `test_ley2_watcher_rereads_only_on_stamp_change` (read counter spy), `..._appear_vanish`,
  `..._chmod_group_writable_turns_off_without_mtime_change`.
- `test_ley3_write_atomic_0600`, `..._creates_soos_dir_0700_once`,
  `..._parent_group_writable_refused`, `..._replaces_symlink_never_follows`,
  `..._root_refused_writes_nothing`, `..._preserves_density_on_off`,
  `..._density_read_under_the_lock` (a second holder of `<path>.lock` → `Locked`, nothing written).

`crates/lockstatus/tests/it` (or the existing alarm test file pattern):
- `test_ley4_eyes_requires_watch_quiet_usage` (with `--once`: exit 0 empty; alone: exit 2).
- `test_ley4_eyes_key_last_and_values` — 0 / 124 / 160 / 200 with every flag combination; key
  order; line ≤ 160 bytes (worst case with `u64::MAX` sequence and `awaiting_intent`).
- `test_ley4_plain_watch_lines_unchanged` — byte-identical without `--eyes` while the setting
  is on.
- `test_ley4_setting_change_alone_writes_one_line` and `..._no_extra_daemon_poll` (poll spy).
- `test_ley4_eyes_tick_without_alarm_flag` — with `--interval-ms 2000` and the daemon in 4 s
  back-off, an `eyes` change is written within 500 ms of the clock.
- `test_ley4_no_daemon_poll_while_off` — `eyes` 0 → zero `ViewSource` polls; turning on →
  polls start on the next tick; turning off → they stop.
- `test_ley4_feed_argv_accepted` — LMF5 style: the argv extracted from `LockEyesFeed.qml` passes
  `try_parse_checked`.
- All new tests live in new files; no existing lockstatus test file is edited.

`crates/gui`:
- `test_ley5_probe_off_on_invalid`, `test_ley5_set_on_keeps_density`, `..._set_off_writes_false`,
  `..._root_refusal_fixed_text`, `..._ui_strings_fixed` (no OS error text).

### 9.2 Node contract suite (`tests/lock-eyes/*.test.mjs`, `node --test`, no dependencies)

| Test | Asserts |
|---|---|
| T-STATIC (LEY15) | the banned APIs and syntax of §5.1 (incl. `async`, `await`, `for await`, object rest/spread) are absent from every `core/*.mjs`; imports are relative inside `core/` |
| T-RNG (LEY7) | same seed → identical 60 s frame-hash sequence (60 Hz, scripted inputs); different seed → different |
| T-FEED (LEY6) | valid lines; > 160 bytes, invalid JSON, wrong types, `eyes` ∉ {0,124,160,200} → `eyes: 0`; unknown `state` → idle |
| T-GEOM (LEY8) | every dot inside the trapezoid with inset; top row at the top edge; flat top full width, bottom between 0.165 W and 0.835 W; rows ∈ [3, 32]; dot count monotonic in density |
| T-EYES (LEY8) | eyes upright (`ry > rx`); no `ON` dot within one dot of the outline over 60 s of random input per density, rasterised at 10 Hz samples; pupil ≤ 0.55 rx; an eye crossing the middle is classified whole |
| T-MOODS (LEY9) | priority table; durations of §4.3; eye roll on the 3rd `bad`; streak reset; sleep after 20 s / 8 s at night; wake on pointer, keystroke, feed change; intent double blink cadence |
| T-SCAN (LEY9) | for sampled frames of a scan run, the same simulation frame classified with the fx layer **on** and **off** gives the identical set of eye-class dots (`ON`, `HEART`, `EYE_DARK`), and no eye-class dot carries glow > 0; reduced → glow all zero |
| T-POKE (LEY10) | 1–2 jelly, 3 dizzy, 4 squeeze, 5 squeeze + `fallRequested`; 4 s window; ≤ 5 kept; no `shades` expression exists (R3) |
| T-RM (LEY11) | reduced: stretch = shake = hop = 0, no ripples/sweep/sparks, eye centre speed bounded by the k = 5 approach, `fallRequested` never set |
| T-FLASH (LEY12) | the §5.9 WCAG metric over 20 s of each mood incl. alarm and intent, frames at 60 Hz, both motion settings, plus a scripted double-blink burst |
| T-BOUNDS (LEY13) | caps of §5.10 under 10 simulated minutes of random input storms incl. NaN/Infinity/negative `dt` and pointers; the storm **steps** the simulation without rasterising (one rasterised frame per simulated second) |
| T-PACE (LEY13) | 33 / 50 / 100 / none intervals; deep sleep after 300 s stops the clock timer too; wake rules; watchdog: 5 slow frames → 10 fps, 5 more → faulted |
| T-PAINT (LEY14) | `paintBand` on a recording fake `Context2D` that throws on any member outside the whitelist (`beginPath, closePath, moveTo, lineTo, arc, arcTo, fill, stroke, fillRect, clearRect, save, restore, setTransform, fillStyle, strokeStyle, lineWidth, globalAlpha`); ≤ 16 fills; no `fillText`, no `Path2D` |
| T-CLOCK (LEY9) | night lids; pi orbit at 03:14 only; valentine hearts on 14 February only |
| T-BENCH (informative, not failing) | prints the median step + paint time at density 200 (V8; not a QV4 figure) |

**Runtime budget**: the whole suite ≤ 90 s on the CI runner (the Lint job has
`timeout-minutes: 10` and also runs the candid review); the tester measures it locally and
shortens simulated durations or sampling before exceeding 45 s on the owner's host.

### 9.3 Rust static invariants (`tests/invariants/src/lock_eyes_contract.rs`)

- `test_ley15_qml_never_takes_focus_or_keys` — no `focus: true`, `activeFocusOnTab: true`,
  `forceActiveFocus`, `Keys.`, `TextInput`, `TextField`, `Shortcut` in `SoosLockEyes/*.qml`.
- `test_ley15_qml_no_network_sound_write_or_dynamic_code` — §8 token list.
- `test_ley15_qml_process_argv_is_fixed` — the only `command:` is the §4.1 argv.
- `test_ley15_plugging_snippet_uses_loaders` — §5.2 form in `Docs/LOCKSCREEN_WIDGET.md` §14:
  no `import` of `SoosLockEyes`, constant `file:` URLs, `active` gated on `SOOS_LOCK_EYES` and,
  for part B, `soosEyes > 0`; no `Loader` inside the module.
- `test_ley16_densities_pinned` — `DENSITIES` of `core/constants.mjs` equals
  `soos_lock_eyes::DENSITIES`; `MAX_FEED_LINE` equals `MAX_EYES_JSON_LINE_BYTES`.
- `test_ley16_packaged_everywhere` — every file of the QML directory is installed by
  `scripts/install.sh`, removed by `scripts/uninstall.sh`, and shipped by `nix/package.nix`,
  `packaging/arch/PKGBUILD`, `packaging/rpm/soos.spec` and the Debian packaging (wherever
  `hyprlock-soos.conf` is listed today).
- `test_ley16_ci_runs_node_suite` — `ci.yml` Lint job runs `scripts/lock_eyes_tests.sh`; the
  script expands `tests/lock-eyes/*.test.mjs` and refuses an empty list.
- `test_business_crates_forbid_unsafe_code` gains `crates/lock-eyes`.

### 9.4 CI and local loop

`scripts/lock_eyes_tests.sh`: `node --version` major ≥ 20 else exit 1 with an English message
(the floor both the runner image and the owner's Node 24 satisfy); collect
`tests/lock-eyes/*.test.mjs` with a shell glob (`nullglob`), exit 1 when the list is empty, then
`node --test "${files[@]}"` (a directory argument fails on Node ≥ 22). CI: a step "Lock-screen
eyes core (node --test)" in the Lint job (required, part of CI Success; no `setup-node`, no npm,
nothing downloaded). `./save.sh`: runs it when `node` is present, else a warning.

`scripts/lock_eyes_qml_check.sh` (finding 2): when `quickshell` is on `PATH`, writes a probe
`shell.qml` into a temporary directory that loads `LockEyesEyes.qml` through a `Loader` with a
fake feed, runs `QT_QPA_PLATFORM=offscreen quickshell -p <probe>/shell.qml` for at most 10 s,
and fails unless the probe prints a fixed `soos-lock-eyes-probe: ready` line (the `Loader`
reached `Ready` and one `paintBand` call returned); without `quickshell` it prints a warning and
exits 0. Run by `./save.sh`; CI has no quickshell, so each PR also records the probe result as
host check E-LEY0.

### 9.5 Host checks (owner, recorded pending in the matrix, LEY17–LEY19)

E-LEY0 (every PR): `scripts/lock_eyes_qml_check.sh` passes on the owner's host, and a
deliberately broken module (a syntax error in `core/index.mjs`, then a missing directory) behind
the §5.2 `Loader`s leaves the mono-lock preview loading and the password field working. E-LEY1
look on the owner's mono-lock (band flush with the top, dots, reactions to a real scan,
alarm via the §12.3 dry check, wrong password). E-LEY2 the password field keeps focus after
pokes; typing works throughout. E-LEY3 CPU while locked idle (eyes on vs off,
`pidstat` on the quickshell process, 5 min awake idle and 5 min asleep; merge gate of PR A, §5.10). E-LEY4 switch off in `soos-gui` while a lock preview
runs → eyes vanish within 1 s. **No check plays sound.**

---

## 10. Matrix rows (new prefix `LEY`)

| Row | Criterion | PR |
|---|---|---|
| LEY0 | Loader plugging survives a missing or broken module (E-LEY0, offscreen probe) | A |
| LEY1 | setting codec, densities, path rules | A |
| LEY2 | setting reader safety and watcher | A |
| LEY3 | setting writer (atomic 0600, dir 0700, symlink, root) | A |
| LEY4 | `--watch --eyes` (additive `watch_with_eyes`): key, order, bound, own 500 ms tick, no daemon poll while off, unchanged plain lines, feed argv accepted | A |
| LEY5 | `soos-gui` switch | A |
| LEY6 | feed parser fail-off | A |
| LEY7 | determinism (seeded rng, injected time) | A |
| LEY8 | geometry and eye rasterisation | A |
| LEY9 | moods, priorities, scan never hides the eyes, clock eggs | A |
| LEY10 | poke escalation | A |
| LEY11 | reduced motion | A |
| LEY12 | photosensitivity | A |
| LEY13 | bounds and pacing, watchdog | A |
| LEY14 | painter API subset | A |
| LEY15 | QML/JS static safety (focus, keys, network, sound, writes, argv, dialect, Loader plugging) | A |
| LEY16 | constant pins, packaging, CI step | A |
| LEY17–LEY19 | host checks E-LEY1/2, E-LEY3, E-LEY4 (pending owner) | A |
| LEY20–LEY39 | companion (§6) | B |
| LEY40–LEY49 | giant and extras (§7) | C |

## 11. Docs

- `Docs/LOCKSCREEN_WIDGET.md` **§14 "Lock-screen eyes (quickshell, opt-in)"**: what it is, opt-in
  file and GUI switch, kill paths (§3.3), the `Loader` plugging of §5.2 and hooks, the owner's
  mono-lock steps (like §12.3), reduced motion, photosensitivity statement (no flashing), cost,
  limits (one surface, no recognised state, hyprlock/swaylock status), dry check
  (`printf 'enabled = true\n' > ~/.config/soos/lock-eyes.toml` then the preview). Add the eyes
  to the §1 table and an `--eyes` row in the §6 options table; §10 security notes line.
- `Docs/LOCK_EYES_CRATE.md` (new crate page), workspace trees in `AGENTS.md` and
  `AI/ARCHITECTURE.md` (`lock-eyes/  # soos-lock-eyes opt-in setting of the lock-screen eyes
  companion: codec, owner-checked read, atomic write (GitHub #840)`), `Docs/GUI_APPLICATION.md`
  for the row.
- No NixOS option: `nix/package.nix` installs the QML directory; the owner's home-manager config
  interpolates the store path into the two constant `file:` URLs (documented in §14).

## 12. ADR (draft for `AI/DECISIONS.md`)

**[2026-12-14] Opt-In Lock-Screen Eyes Companion (GitHub #840; owner decisions of 2026-12-14;
spec `AI/architect_spec_lock_eyes.md`)**: (1) A playful companion on the lock screen, **off by
default**; the per-user file `$XDG_CONFIG_HOME/soos/lock-eyes.toml` (`enabled`, `density` ∈
{124, 160, 200}) is the only way to turn it on; any error reads as off. It is toggled at run time
by the `soos-gui` switch or by removing the file, within 500 ms, without restarting the locker;
owner ruling of 2026-12-14: the switch and the file are the only toggles (no phone toggle, no
NixOS option); `SOOS_LOCK_EYES=0` only gates the locker's `Loader`s. The eyes show on the main
monitor only (owner ruling of 2026-12-14); the sunglasses easter egg is dropped (owner ruling of
2026-12-14). (2) quickshell first: QML files in `packaging/quickshell/SoosLockEyes/`, loaded only through
`Loader`s with constant `file:` URLs (a static import of a broken module takes the whole locker
down), drive one shared, dependency-free core (ES2016 plus features verified on Qt 6.11)
(`core/*.mjs`, seeded randomness, injected time, no I/O) that QML imports and Node tests in CI
(`node --test`, no npm). GNOME may reuse the core later; the swaylock-plugin widget only through
a Rust port checked against golden frames; hyprlock is not supported (no sub-second animation).
(3) State feed: `soos-lockstatus --watch --remote-view --alarm --eyes`, the existing single
reader, gains an `eyes` key (0 or the density) through an additive function, and polls no daemon while
the setting is off; no new lock-screen state. There is still no
"recognized" state: the happy reaction follows the locker's own unlock, the frown its own failed
password, through content-free function calls; the component never sees key values or text.
(4) Fail-safe: never blocks, delays, focuses or covers the authentication UI; the giant mode and
the companion draw below the locker's auth content; any failure removes the eyes for the rest of
the lock. Silent always; reduced motion removes the fall and the giant; no element flashes
per WCAG 2.3.1. (5) New crate `soos-lock-eyes` (setting only); matrix prefix `LEY`.

## 13. Owner questions

None. Remaining defaults the owner may still overrule without reworking PR A:
`not_recognized` gets a milder reaction than a wrong password; the intent prompt makes the eyes
demonstrate the double blink.

## 14. Revision 2 (2026-12-14): plan-evaluator findings and owner rulings

| Finding | Resolution |
|---|---|
| 1 MAJOR static import can take the locker down | §5.2 `Loader` plugging with constant `file:` URLs gated on `SOOS_LOCK_EYES` and `eyes > 0`; no `qmldir` import; §3.5 row; §8 ban narrowed; LEY0, E-LEY0, `test_ley15_plugging_snippet_uses_loaders` |
| 2 MAJOR dialect | F4 verified facts; §5.1 "ES2016 plus verified features", bans `async`/`await`/`for await`/object rest-spread; `scripts/lock_eyes_qml_check.sh` offscreen probe + E-LEY0 per PR |
| 3 MAJOR node invocation and runtime | §9.4 shell glob + non-empty guard, Node ≥ 20 floor; §9.2 budget ≤ 90 s, cheaper T-EYES/T-BOUNDS/T-FLASH |
| 4 MAJOR immutable lockstatus tests | §4.1 additive `watch_with_eyes`; `WatchOptions`/`watch_with_options` untouched; no migration |
| 5 MAJOR T-SCAN | same frame with fx on vs off (§9.2) |
| 6 MINOR tick without `--alarm` | §4.1 own 500 ms deadline; `test_ley4_eyes_tick_without_alarm_flag` |
| 7 MINOR 123 bytes | §4.1 |
| 8 MINOR watcher and writer | §3.2 per-poll owner/mode check, wider stamp; `set_enabled` reads under the lock; `write_atomic` seam signature |
| 9 MINOR T-FLASH vs WCAG | §5.9 WCAG metric (pairs, 10° window, 25 % area, red rule), reference timings confirmed |
| 10 MINOR cost | §5.10 20 fps awake idle, clock timer stopped in deep sleep, E-LEY3 on QV4 as PR A merge gate; §4.1 no daemon polling while off, documented idle cost |
| 11 MINOR paths and coverage | `./save.sh`; Docs §14; `Docs/GUI_APPLICATION.md`; arch/rpm/deb packaging; LMF5-style argv test; `AI/BACKLOG.md` entry added |
| Owner rulings 2026-12-14 | R1 toggles = switch + file only; R2 main monitor only; R3 sunglasses dropped (§0.1, §3.3, §4.2, §5.2, §5.6, ADR) |

### Revision log — Phase 4 (2026-12-14)

| Change | Why |
|---|---|
| Owner-authorized migration (2026-12-14): `soos-lock-eyes` added to `lockscreen_adapters_contract::test_lka12_dependency_allow_lists` (the `soos-lockstatus` `[dependencies]` set) and to the dependents skip list of `crate_split_contract::test_spl13_companion_state_api_is_closed` (`crates/lock-eyes/Cargo.toml`); `crates/lock-eyes` registered in `test_business_crates_forbid_unsafe_code` (AGENTS.md rule, §9.3). Nothing else in those tests changed | §2 and §3.2 dependencies; auditor constraints list (`AI/auditor_constraints_lock_eyes_a.md`) |
| The `soos-gui` row is drawn under the intruder alarm row above the tab content (the place of the existing per-user switch), not inside the features tour | §3.4 asks for one row; the tour's `Feature` set is a closed contract of other tests |
| E-LEY3 failed on the owner's host (eyes off about 5.5 %, on 35 % to 84 % of one core, asleep included). Offscreen measurement (scale 2, three runs, eyes off 0.0 %): before 100.7 % awake and 66.9 % asleep; after 4.9 % awake and 1.1 % asleep. Cause: a whole-band repaint per step (software rasterisation of every antialiased dot). Fix: incremental painting (`Core.planPaint`, `Core.paintPartial`: no paint for an unchanged frame, pixel-aligned strips around the changed dots, "z" hops every 500 ms, calm moods coalesce changes of at most 8 dots for 500 ms and paint at most every 100 ms) and a bounded dot classification in `frame()`; simulation frame intervals (§5.10, T-PACE) unchanged | §5.10 cost bound; walkthrough 423 §11; host re-measurement owed before the merge |

### Revision log — successor spec (2026-12-14)

| Change | Why |
|---|---|
| §6 (PR B outline) and §7 (PR C outline) are **superseded** by `AI/architect_spec_lock_eyes_mascot.md` (PRs B1, B2, B3, C; matrix LEY20–LEY56). Nothing else of this spec changes | owner rulings of 2026-12-14 on the padlock mascot and giant mode (incl. giant covering the field, with safeguards) |
