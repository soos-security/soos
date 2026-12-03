## Architect Spec — Issue #678: ring the PC from the phone at a forced volume ("find my PC")

Phase 1 deliverable. English only. Branch `feat/remote-ring` (from `main` 11ac64c).
Owner decisions (issue comment 2026-12-03) are binding and are restated in section 0. **Amendment (owner, 2026-12-03, after the issue comment, supersedes answer 3 of the issue comment): prefer the internal speaker when the default sink is Bluetooth, USB or HDMI, but never fight the headphone jack.** It is specified in section 3.7 and reflected in sections 0, 3.2, 3.4, 4, 5, 6, 9, 10, 11, 12, 15 and 17.
Delivery is split in two pull requests; every item below is tagged **[PR1]** or **[PR2]**.
Anything tagged **[OWNER]** needs an owner decision and is collected in section 17.

---

### 0. Owner decisions and the scoping decision

| # | Decision | Consequence in this spec |
|---|---|---|
| 1 | Default volume 100 % | `DEFAULT_VOLUME_PERCENT = 100`; the slider still sends another value per ring |
| 2 | Works over Funnel, same requirements as remote unlock | start needs a logged-in web session on Funnel plus a fresh UV passkey assertion on both paths; no separate `ring_funnel` key (section 6) |
| 3 | ~~Default sink only, never force the internal speaker~~ **Superseded by the amendment of 2026-12-03**: when the default sink is positively external (Bluetooth, USB, HDMI/DisplayPort) and exactly one internal PCI analog sink exists, the ring plays on that internal sink by targeting the playback stream at it; otherwise it plays on the default sink. The default sink, ports, profiles and ALSA mixer are never changed. The phone is told which output was used as a two-value enum, never a device name | section 3.7; `RingOutput` enum in responses |
| 4 | Lock-screen notice: yes | **[PR2]** through `soos-lockstatus` / `soos-lock-widget`; **[PR1]** only ships the observer hook it will use |
| 5 | Ringing allowed locked or unlocked; an unlock still stops a ring | stop-on-unlock is an edge trigger (locked to unlocked observed during the ring), not a level trigger (section 8) |
| S | Session owner: two PRs | **PR 1** = crate `soos-ring`, route, rate limits, audit, web app button, ADR, docs, invariants. **PR 2** = lock-screen notice, Android button (#357) |

---

### 1. Scope and blast radius

**[PR1] New crate `crates/soos-ring`?** No: directory `crates/ring`, package `soos-ring` (the workspace convention is directory without prefix, package with prefix: `crates/remote` is `soos-remote`).

| Item | Change |
|---|---|
| `crates/ring/` (new, `soos-ring`) | lib only, no binary. Pure request type, state machine, supervisor thread, `AudioSink` trait, PipeWire and PulseAudio adapters, tone generator, tool resolver, restore file, mock sink (feature `mock-audio`). |
| `crates/remote` | new module `src/ring.rs` (route handlers, session watcher, rate gate; deliberately **not** added to `server.rs`, which is already 3,346 lines), `ChallengePurpose::Ring`, routes, `ACTION_RING_*`, audit lines, config keys, `main.rs` wiring (startup recovery, shutdown restore), `assets/app.js` + `index.html` + `style.css` (+ `sw.js` cache version if it pins one), one new dependency `soos-ring = { workspace = true }`. |
| root `Cargo.toml` | member `crates/ring`, workspace dependency `soos-ring`. |
| `tests/invariants` | new module `remote_ring_contract.rs` (new file, theme-grouped, runnable with a filter), edits to `remote_companion_contract.rs` (the "soos-protocol is the only soos crate" allow-list at line ~684 and the `remote_battery_contract.rs` / `remote_camera_contract.rs` dependency allow-lists), `test_business_crates_forbid_unsafe_code` (add `"ring"`), tour contract (`remote_tour_contract`, matrix PTR rows). |
| Docs | `Docs/RING_CRATE.md` (new), `Docs/REMOTE_COMPANION.md` (new section 2m, section 2k tour, section 6 HTTP surface, section 5 config, section 9 move), `AI/ARCHITECTURE.md` + `AGENTS.md` workspace trees, `AI/DECISIONS.md` ADR, `AI/VERIFICATION_MATRIX.md` rows `RNG*`, `AI/BACKLOG.md` entry, walkthrough `AI/walkthroughs/<next free number>_remote_ring.md` (278 is the last one today). |
| Packaging | **none**: no new binary, so `scripts/install.sh`, `uninstall.sh`, `packaging/**` are untouched. `packaging/soos-remote.service` is **unchanged** (section 9, verified). |

**Not touched, by invariant**: `crates/pam`, `crates/daemon`, `crates/policy`, `crates/protocol` get no dependency on `soos-ring` and no edit. `soos-ring` depends on no soos crate at all.

**Consumers of changed public items** (`grep -rn "ChallengePurpose" crates/ tests/`): `crates/remote/src/{challenge,server,auth}.rs` and the `camera_challenge_tests` / `auth_*_tests` that enumerate purposes; each match arm over `ChallengePurpose` (including `pool_of`) must gain `Ring`.

**Crate granularity (AGENTS.md)**: ring logic is a new domain with its own crate; `soos-remote` only adds the route and glue (about 600 lines in `ring.rs`). Dependency direction: `soos-remote -> soos-ring -> {thiserror, serde, serde_json, tracing}`; nothing points back. Expected `soos-ring` size 1,800 to 2,500 lines with tests, far below the 20,000-line split threshold. No Tokio, no network crate, no `nix`. **[PR1] The PR description must include `cargo build --timings` critical path before and after** (AGENTS.md rule for a PR that creates a crate; the crate is a leaf with four light dependencies, so the expected delta is under one second off the `soos-remote` critical path, to be measured, not assumed).

---

### 2. Facts established by reading the code and the host

1. **How remote unlock works** (`crates/remote/src/server.rs`): `POST /api/auth/unlock/options` issues a single-use challenge of purpose `Unlock` (`issue_options`); `POST /api/unlock` carries the assertion as the body. Gate order in `unlock`: CSRF (`check_unlock_csrf`, `X-Soos-Action: unlock`, Origin required) -> `allow_unlock` -> kill switch (`/etc/soos/disabled`, `KILL_SWITCH_PATH`) -> `rp_id` -> body present -> `rp_host_gate` -> `locked_out(unlock_key)` -> bounded body (`MAX_AUTH_BODY_BYTES` 8192) -> `decode_assertion` -> `check_assertion(.., ChallengePurpose::Unlock, &ctx.unlock_binding(), ..)` with UV -> counter persisted -> `unlock_flow` (gate mutex, `MIN_UNLOCK_INTERVAL_MS`, fresh logind read, `select_session`). Failures on the assertion go through `record_failure(unlock_key)`: that limiter (5 failures per 300 s, `MAX_AUTH_FAILURES`/`AUTH_FAILURE_WINDOW_MS`) is the "remote action budget" shared by unlock and camera. The key is per tailnet caller on the tailnet and per web session on Funnel (`unlock_key`, `unlock_binding`).
2. **The live camera view is the exact precedent** for a second passkey-gated, stateful, single-slot remote feature: own `ChallengePurpose::CameraView`, own options route, `camera_start`/`camera_stop`/`camera_view_response`, `CAMERA_VIEW_COOLDOWN_MS` 10 000, `camera_lock_gate`, a per-view `session_check` closure (kill switch, `session_still_valid`, lock gate) polled every `CAMERA_SESSION_CHECK_MS` 5000, `closing` watch for shutdown, `ViewGuard` Drop. The ring copies this shape.
3. **How the crate learns "unlocked"**: `SessionSource::own_sessions(uid)` (logind `LockedHint`), read through `Shared::fresh_read()` / `select_session`. No signal subscription exists; every feature polls. The ring watcher polls the same way (section 8).
4. **SIGTERM**: `main.rs::run` builds a `shutdown` future (`SIGTERM` or `ctrl_c`) handed to `serve`; `serve` raises `shared.closing`; after `serve` returns, `main` calls `runtime.shutdown_timeout(RUNTIME_SHUTDOWN_TIMEOUT_MS = 1000)`, which **abandons blocking tasks**. Therefore the ring restore must be awaited explicitly in `run()` after `serve` returns and before the runtime is dropped (section 8.4). Relying on `Drop` inside `spawn_blocking` is not enough.
5. **Unit sandbox** (`packaging/soos-remote.service`): `RestrictAddressFamilies=AF_UNIX`, `MemoryDenyWriteExecute=yes`, `RestrictRealtime=yes`, `SystemCallFilter=@system-service` (EPERM), `NoNewPrivileges`, `RestrictNamespaces`, `LockPersonality`, no `Protect*` / `Private*` / `*Paths=` (deliberately, GitHub #593/#596). No filesystem or device namespace restriction exists, so `$XDG_RUNTIME_DIR/pipewire-0` and the pulse socket are reachable and `/nix/store` or `/usr/bin` are executable.
6. **Empirical check on the owner's NixOS host (2026-12-03), under the unit's exact seccomp/MDWE/AF_UNIX/realtime properties** applied with `systemd-run --user -p MemoryDenyWriteExecute=yes -p SystemCallFilter=@system-service -p SystemCallErrorNumber=EPERM -p RestrictAddressFamilies=AF_UNIX -p RestrictRealtime=yes -p LockPersonality=yes -p NoNewPrivileges=yes -p RestrictNamespaces=yes -p RestrictSUIDSGID=yes -p SystemCallArchitectures=native`:
   - `/run/current-system/sw/bin/wpctl get-volume @DEFAULT_AUDIO_SINK@` -> exit 0, `Volume: 0.78`.
   - `wpctl inspect @DEFAULT_AUDIO_SINK@` -> exit 0; first line `id 89, type PipeWire:Interface:Node`, plus `node.name`, `node.description`, `node.nick`, `media.class = "Audio/Sink"`.
   - `pw-cat --playback --raw --rate 48000 --channels 2 --format s16 --volume 0 -` fed raw PCM on stdin -> exit 0, played for the PCM duration (stdin playback works, no file needed).
   - With `env -i XDG_RUNTIME_DIR=/run/user/<uid>` alone `wpctl` works; with a fully empty environment it fails cleanly with `Could not connect to PipeWire` (so the adapter must pass `XDG_RUNTIME_DIR`, and nothing else).
   - **`pactl`, `pacat`, `paplay` are absent on this host**; `wpctl` and `pw-cat` are present, only under `/run/current-system/sw/bin` (a symlink into `/nix/store`); `/usr/bin/wpctl` does not exist.
   - Not verifiable here: the PulseAudio family, other distributions, Bluetooth sinks.
7. **Drift found** (not fixed by this work): `crates/remote/src/journal.rs` hard-codes `/usr/bin/journalctl` (`JOURNALCTL_PATH`) and `config.rs` defaults to `/usr/bin/swaylock` etc.; none of them exist on NixOS. The ring must not copy that single-path pattern (section 7.1). A follow-up issue should reuse the candidate-list resolver for `journalctl`; not in this scope.
9. **Real property names (verified on the owner's host with `pw-dump` and `wpctl inspect`, 2026-12-03).** The default sink node `89` carries `media.class = "Audio/Sink"`, `node.name = "alsa_output.pci-0000_80_1f.3.analog-stereo"`, `device.bus = "pci"`, `device.profile.name = "analog-stereo"`, `device.id = 82`, `api.alsa.path = "front:1"`. **`device.form-factor` is absent** (it exists only when udev sets `SOUND_FORM_FACTOR`), so it can never be required. The discrete GPU HDMI audio function is **also `device.bus = "pci"`** (card `alsa_card.pci-0000_02_00.1`, routes `hdmi-output-0..3`), so `device.bus = pci` alone does **not** separate the internal speaker from HDMI; the discriminator is the profile (`analog-*` against `hdmi-*` / `iec958-*`). The internal card (device 82) lists routes `analog-output-speaker`, `analog-output-headphones`, `hdmi-output-0..` in `EnumRoute`: the headphone jack and the speakers are two **ports of the same sink**, so a sink-level choice can never tell them apart and, by the owner's amendment, never tries to. A virtual sink (`easyeffects_sink`, no `device.bus`) can be the default. `pw-dump` (JSON, about 284 KB for the whole graph on this host, node ids equal `wpctl` ids) ran under the unit's seccomp, MDWE and `AF_UNIX` properties (exit 0). Pulse equivalents (not verifiable on this host): `pactl list sinks` shows `Name:`, `Properties: device.bus = "pci"`, `device.profile.name = "analog-stereo"`, `device.form_factor = "internal"` (underscore in the Pulse naming) and `Ports: analog-output-speaker`.
8. `Docs/REMOTE_COMPANION.md` section 9 lists "audio" as out of scope, in the camera sentence ("any recording, snapshot or still image of the live camera view, audio, H.264/WebRTC..."). The ADR must narrow that bullet: audio **capture** and camera audio stay out of scope; audio **playback of one embedded alarm** moves in.

---

### 3. Public API of `soos-ring` [PR1]

`#![forbid(unsafe_code)]`, `[lints] workspace = true`, `publish.workspace = true`, `default = []`, feature `mock-audio` (never default; the invariant test forbids it in the production dependency line of `soos-remote`).

Module layout (each small, one concern): `request`, `machine`, `supervisor`, `sink` (traits and value types), `routing` (output selection, pure), `tools` (path resolution and bounded spawn), `pipewire` (wpctl + pw-cat adapter), `pulse` (pactl + pacat adapter), `tone` (PCM generator), `restore_file`, `mock` (feature-gated).

#### 3.1 Request, bounds, sentinels

```rust
pub const MIN_VOLUME_PERCENT: u8 = 1;
pub const MAX_VOLUME_PERCENT: u8 = 100;
pub const DEFAULT_VOLUME_PERCENT: u8 = 100;   // owner decision 1
pub const MIN_DURATION_S: u16 = 5;
pub const MAX_DURATION_S: u16 = 120;
pub const DEFAULT_DURATION_S: u16 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RingRequest { volume_percent: u8, duration: Duration }   // fields private

impl RingRequest {
    /// Both values are range-checked; nothing is clamped.
    pub fn new(volume_percent: u64, duration_s: u64) -> Result<Self, RequestError>;
    pub const fn default_request() -> Self;       // 100 %, 30 s
    pub fn volume_percent(&self) -> u8;
    pub fn duration(&self) -> Duration;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RequestError {
    #[error("volume out of range")]   VolumeOutOfRange,
    #[error("duration out of range")] DurationOutOfRange,
}
```

Sentinel semantics: `0` is out of range for both fields (never "default", never "off"); a field that is **absent** in the HTTP body means the default (100 / 30); a negative, fractional, string, `null`, NaN or over-`u64` JSON number never reaches `RingRequest::new` (rejected as `bad_request` by the strict serde struct, section 6). Over-range values are refused, never clamped: a clamped 200 would let the phone believe it rang at a volume it did not.

#### 3.2 Phases, reasons, outcomes

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    Stopped,          // the owner pressed Stop
    TimedOut,         // duration elapsed (the normal end)
    Unlocked,         // locked -> unlocked edge observed
    KillSwitch,       // /etc/soos/disabled appeared
    SessionRevoked,   // the web session or passkey that started it is gone
    PlaybackFailed,   // the playback child kept dying
    StartFailed,      // an override or playback step failed during start
    Shutdown,         // SIGTERM / SIGINT / handle dropped
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingPhase { Idle, Starting, Ringing { remaining: Duration }, Stopping(EndReason) }

pub struct RingStarted { pub output: RingOutput, pub volume_percent: u8, pub duration: Duration }

/// What the phone is told (amendment of 2026-12-03). Two values, no device name, no property.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RingOutput { InternalSpeaker, DefaultOutput }   // wire strings: "internal_speaker", "default_output"
```

No raw device name, description or property value ever leaves the process (owner amendment); `node.description` and sink names are used only inside the crate as `SinkId` arguments to tools and are never logged above `debug`.

#### 3.3 Errors

```rust
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RingError {
    #[error("a ring is already running")]          AlreadyRinging,
    #[error("the ring subsystem is busy")]         Busy,            // Starting or Stopping
    #[error("no usable audio tool")]               NoAudioTool,
    #[error("no default output")]                  NoDefaultSink,
    #[error("audio server unavailable")]           AudioUnavailable,
    #[error("previous volume not restored yet")]   RestorePending,
    #[error("ring supervisor stopped")]            SupervisorGone,
}
```

Mapping to HTTP (section 6.3): `AlreadyRinging`/`Busy` -> 409, `NoAudioTool`/`NoDefaultSink`/`AudioUnavailable`/`RestorePending`/`SupervisorGone` -> 503 with distinct `result` codes. No error variant carries a path, a command line or tool output (messages are fixed English text).

```rust
#[derive(Debug, thiserror::Error)]
pub enum AudioError { NotFound, Spawn, Timeout, Exit(i32), BadOutput, TooLarge, Gone }   // adapter-level, never shown to the phone
```

#### 3.4 The sink abstraction (the test seam)

```rust
pub struct SinkId(/* validated: [A-Za-z0-9._:-]{1,128}, never starts with '-' */);
pub struct SinkInfo { pub id: SinkId, pub handle: SinkHandle, pub class: SinkClass }
pub enum SinkHandle { PipeWire { node_id: u32, node_name: SinkId }, Pulse { name: SinkId } }
/// Classification used only to choose where to play; computed from bus and profile, never shown.
pub enum SinkClass { InternalAnalog, External /* bluetooth, usb, hdmi, displayport, iec958 */, Unknown /* virtual, unrecognised */ }
pub enum Level { Uniform { milli: u32 }, PerChannel(Vec<u32>) }   // milli: 1000 = 100 %; <= MAX_LEVEL_MILLI 4000; PerChannel <= 32 entries
pub struct SinkSnapshot { pub sink: SinkInfo, pub level: Level, pub muted: bool }

pub trait AudioSink: Send + 'static {
    fn default_sink(&mut self) -> Result<SinkInfo, AudioError>;
    /// Every sink the server lists (bounded to `MAX_SINKS`), classified. Used only by `routing::choose_sink`.
    fn list_sinks(&mut self) -> Result<Vec<SinkInfo>, AudioError>;
    fn snapshot(&mut self, sink: &SinkInfo) -> Result<SinkSnapshot, AudioError>;
    /// Unmute and set every channel to `volume_percent` of nominal (100 % = 1.000).
    fn force_level(&mut self, sink: &SinkInfo, volume_percent: u8) -> Result<(), AudioError>;
    fn read_level(&mut self, sink: &SinkInfo) -> Result<(Level, bool), AudioError>;     // re-assert check
    fn restore(&mut self, snapshot: &SinkSnapshot) -> Result<(), AudioError>;
    fn start_playback(&mut self, sink: &SinkInfo, tone: Tone) -> Result<Box<dyn Playback>, AudioError>;
}
pub trait Playback: Send {
    fn is_alive(&mut self) -> bool;
    fn stop(&mut self);              // idempotent, kills the child, joins the pump thread within PLAYBACK_STOP_JOIN_MS
}
```

`Playback` hides the pump thread (the adapter owns the child, a bounded stdin writer thread and the stop flag), so a blocked pipe write can never stall the supervisor's deadline.

#### 3.5 The supervisor (the thread that owns the guarantee)

```rust
pub trait RingControl: Send + Sync + 'static {            // what soos-remote holds (trait object, injectable)
    fn start(&self, request: RingRequest) -> Result<RingStarted, RingError>;     // blocks <= START_DEADLINE_MS
    fn stop(&self, reason: EndReason);                                           // non-blocking, queued
    fn phase(&self) -> RingPhase;
    fn current_output(&self) -> Result<RingOutput, RingError>;                   // pre-start probe for GET (cached `OUTPUT_PROBE_CACHE_MS`)
    fn shutdown(&self, deadline: Duration) -> bool;                              // true when idle and restored
}
pub struct RingSupervisor { /* command Sender, Arc<Mutex<RingPhase>>, JoinHandle */ }
impl RingSupervisor {
    pub fn spawn<S: AudioSink>(sink: S, observer: Box<dyn RingObserver>, restore: RestoreFile) -> Self;
}
impl Drop for RingSupervisor { /* sends Shutdown, joins within DROP_JOIN_MS */ }

pub trait RingObserver: Send + 'static {                  // [PR1] hook, [PR2] implementation (lock-screen notice)
    fn phase_changed(&mut self, phase: RingPhase);        // default no-op observer provided
}
```

The supervisor is one `std::thread` (no async). It owns the `AudioSink`, the saved `SinkSnapshot`, the monotonic deadline (`std::time::Instant`) and receives commands through an `mpsc` channel with `recv_timeout(min(next_tick, deadline - now))`. **The deadline is enforced here, not in `soos-remote`**: even if the Tokio runtime stalls or the phone disconnects, the thread ends the ring at `deadline`. `deadline = accepted_at + duration`, computed when the command is dequeued, **before** the (bounded) setup, so setup time counts against the owner's chosen duration and the total never exceeds `duration` plus the restore time.

Panic safety: the thread body runs under `std::panic::catch_unwind`; a `RestoreGuard` (Drop) holds the snapshot and attempts one best-effort restore if the thread unwinds or the loop exits abnormally (release profile is `panic = "unwind"`). `unwrap`/`expect`/`panic!` are denied by workspace lints.

#### 3.6 Tone generator [PR1]

```rust
pub const TONE_SAMPLE_RATE_HZ: u32 = 48_000;
pub const TONE_CHANNELS: u16 = 1;               // PipeWire/Pulse up-mix mono to every output channel
pub const TONE_CHUNK_MS: u32 = 100;
pub const TONE_FADE_IN_MS: u32 = 1_000;         // first second ramps 0 -> full
pub const TONE_PEAK: f32 = 0.89;                // about -1 dBFS, never clips
pub struct Tone { /* phase state */ }
impl Tone { pub fn new() -> Self; pub fn next_chunk(&mut self, out: &mut [i16]); }   // deterministic, infinite
```

Generated in code, `s16le`, mono, 48 kHz: a two-second siren cycle (sweep 700 to 1,500 Hz and back, plus a 3rd harmonic for presence in the low-mid band that small laptop speakers reproduce), fade-in over the first second. **Justification of generating instead of embedding a WAV**: (a) no binary blob in git and no licence question (AGPL tree, `licence_contract`); (b) no file on disk, hence no temp-file race and no file path that could ever come from the network; (c) the playback path is a pipe, so when `soos-remote` dies for any reason (SIGKILL, OOM) the pipe closes, the tool sees EOF and the sound stops within one buffer, which a file-based `paplay` loop would not do; (d) about 60 lines, fully unit-testable (peak, RMS, periodicity, fade-in monotonic). The fade-in is a safety measure against a 100 % blast in headphones; it is not configurable.

#### 3.7 Output selection (owner amendment of 2026-12-03) [PR1]

Pure function in `routing.rs` (no I/O, exhaustively tested with the mock):

```rust
pub fn choose_sink(default: &SinkInfo, all: &[SinkInfo]) -> (SinkInfo, RingOutput);
```

Rules, in order, fail-safe toward the default:

1. If `default.class != External` (it is `InternalAnalog` **or `Unknown`**) -> `(default, DefaultOutput)`. This covers the internal card with the headphone jack plugged (same sink, other port: never touched), a virtual default such as Easy Effects (not positively external), and any unrecognised sink.
2. Else (`default` is positively external: `device.bus` is `bluetooth` or `usb`, or the profile or name is HDMI, DisplayPort or IEC958): let `I` = the sinks with `class == InternalAnalog`.
   - `|I| == 1` -> `(that sink, InternalSpeaker)`.
   - `|I| == 0` (no internal sink, for example the card profile is off) or `|I| >= 2` (ambiguous, for example two PCI sound cards) -> `(default, DefaultOutput)`.
3. `InternalAnalog` = `Audio/Sink` with `device.bus == "pci"` **and** `device.profile.name` starting `analog-` (PipeWire), or, on the Pulse family, a sink whose properties give `device.bus = "pci"` and a profile or name containing `analog-`. `device.form-factor` is never required (absent on the owner's host) and `analog-output-speaker` ports are never read, because ports are exactly what the amendment forbids touching.
   `External` = `device.bus` in {`bluetooth`, `usb`} or profile or name starting or containing `hdmi-`, `hdmi`, `displayport`, `iec958`. A USB analog headset is therefore External; a PCI HDMI function (the discrete GPU on the owner's host, also `device.bus = pci`) is External because of its profile, not its bus.
4. The chosen sink is the **sink actually used**: the snapshot, the persisted restore record, `force_level`, the re-assert reads, `start_playback` (`pw-cat --target <node.name>` / `pacat --device=<name>`) and `restore` all take that one `SinkInfo`. The default sink, the default metadata, ports, profiles and the ALSA mixer are never modified; no `amixer`, no `wpctl set-default`, no `wpctl set-route`, no `pactl set-default-sink`, `set-sink-port` or `set-card-profile` (an invariant test greps the crate for these words).
5. Selection runs once per start inside `START_DEADLINE_MS`. The default is re-read on re-assert ticks only to detect that the used sink disappeared (then `PlaybackFailed` path and restore, never a re-route mid ring).

Documented limitation (docs and web app): with headphones plugged into the internal jack the ring plays in the headphones, because the jack and the speakers are two ports of one sink and the ring never changes a port, a profile or a mixer control; with a Bluetooth, USB or HDMI default, the internal speakers are used when exactly one internal analog card is detected. A hardware or ALSA auto-mute of the speakers when the jack is used is not handled.

---

### 4. Constants (single source of truth)

All in `soos-ring` unless marked `remote`. No literal copies elsewhere (tests import them).

| Constant | Value | Meaning |
|---|---|---|
| `MIN/MAX/DEFAULT_VOLUME_PERCENT` | 1 / 100 / 100 | request bounds |
| `MIN/MAX/DEFAULT_DURATION_S` | 5 / 120 / 30 | request bounds |
| `START_DEADLINE_MS` | 3000 | whole start (resolve, snapshot, persist, force, playback) |
| `TOOL_DEADLINE_MS` | 1500 | one spawned tool; killed and reaped past it |
| `MAX_TOOL_OUTPUT_BYTES` | 16 384 | stdout read bound for query tools (`wpctl inspect` is about 4 KiB) |
| `MAX_ENUM_OUTPUT_BYTES` | 1 048 576 | stdout bound of the enumeration tools (`pw-dump` is about 284 KB on the owner's host with a busy graph; `pactl list sinks` is smaller); over-size -> `AudioError::TooLarge` -> default sink |
| `MAX_SINKS` | 32 | sinks considered; more -> the extra are ignored, and the choice falls back to the default if `|I|` is then ambiguous |
| `OUTPUT_PROBE_CACHE_MS` | 5000 | cache of the pre-start output probe behind `GET /api/ring` (bounds tool spawns from GET polling) |
| `MAX_TOOL_LINE_BYTES` | 1 024 | per-line parse bound |
| `RESTORE_ATTEMPTS` / `RESTORE_RETRY_MS` | 3 / 250 | restore retries before `RestorePending` |
| `STOP_DEADLINE_MS` | 2500 | stop sequence: playback stop + restore (3 x 1500 would exceed; each retry uses the remaining budget) |
| `REASSERT_INTERVAL_MS` | 1000 | read-back and re-force while ringing **[OWNER]** (section 17) |
| `PLAYBACK_RESTARTS` | 3 | playback child restarts before `PlaybackFailed` |
| `PLAYBACK_STOP_JOIN_MS` | 300 | pump thread join |
| `DROP_JOIN_MS` | 2000 | `RingSupervisor::drop` bound |
| `MAX_CHANNELS` / `MAX_LEVEL_MILLI` | 32 / 4000 | parser bounds on levels |
| `RESTORE_FILE_NAME` | `soos-ring-restore.json` | in `$XDG_RUNTIME_DIR`, mode 0600 |
| `MAX_RESTORE_FILE_BYTES` | 4 096 | read bound |
| `RECOVERY_MAX_AGE_S` | 3600 | startup recovery restores only a file younger than this **[OWNER]** |
| `remote::RING_COOLDOWN_MS` | 10 000 | after any end, before a new start (equal to `CAMERA_VIEW_COOLDOWN_MS`) |
| `remote::MAX_RINGS_PER_HOUR` | 12 | per PC, sliding 3,600 s window **[OWNER]** |
| `remote::RING_SESSION_CHECK_MS` | 1000 | unlock edge poll (camera uses 5000; an unlock should silence faster) |
| `remote::RING_RESTORE_DEADLINE_MS` | 2500 | awaited on shutdown (below `systemd` default `TimeoutStopSec` 90 s; above `RUNTIME_SHUTDOWN_TIMEOUT_MS` 1000, which is why it is awaited **before** the runtime is dropped) |
| `remote::ACTION_RING_OPTIONS` / `ACTION_RING_START` / `ACTION_RING_STOP` | `ring-options` / `ring-start` / `ring-stop` | `X-Soos-Action` values |
| `remote::RING_PATH` etc. | section 6 | route paths |

---

### 5. State machine (pure, in `machine.rs`; executed by `supervisor.rs`)

States: `Idle`, `Starting`, `Ringing`, `Stopping(reason)`. Extra flag on `Idle`: `restore_pending: Option<SinkSnapshot>` (set when a restore failed).

| # | From | Event / guard | Actions (in order) | To |
|---|---|---|---|---|
| T1 | Idle, no pending | `Start(req)` | `default_sink`; `list_sinks`; `choose_sink` (section 3.7; a `list_sinks` error means default); `snapshot` **of the chosen sink**; **persist** snapshot to the restore file (write temp 0600, fsync, rename); `deadline = now + duration` | Starting |
| T1b | Idle, pending | `Start(req)` | retry `restore(pending)`; ok -> clear file, go to T1; fail -> reply `RestorePending` | Idle |
| T2 | Starting | override ok | `force_level`; `start_playback`; reply `RingStarted` | Ringing |
| T3 | Starting | any step fails or `START_DEADLINE_MS` passes | reply the error | Stopping(StartFailed) |
| T4 | Ringing | `Stop` command, `Unlocked`, `KillSwitch`, `SessionRevoked`, `Shutdown` (first one wins, later ones ignored) | `playback.stop()` **first** (silence before any volume change), then restore | Stopping(reason) |
| T5 | Ringing | `now >= deadline` | same as T4 | Stopping(TimedOut) |
| T6 | Ringing | playback child exited | restart up to `PLAYBACK_RESTARTS` times; then as T4 | Ringing / Stopping(PlaybackFailed) |
| T7 | Ringing | reassert tick | `read_level`; if volume or mute differ from the forced values, `force_level` again (a failure is counted, not fatal) | Ringing |
| T8 | Stopping | restore ok | delete restore file, `phase_changed(Idle)` | Idle |
| T9 | Stopping | restore fails | retry `RESTORE_ATTEMPTS` x `RESTORE_RETRY_MS` within `STOP_DEADLINE_MS`; still failing: keep the file, keep the snapshot in `restore_pending`, log at `warn` (fixed text) | Idle (pending) |
| T10 | Ringing | `Start` | reply `AlreadyRinging` | Ringing |
| T11 | Starting / Stopping | `Start` | reply `Busy` | unchanged |
| T12 | Idle / Stopping | `Stop` | no-op | unchanged |
| T13 | any | handle dropped, thread unwinds | `RestoreGuard` best-effort restore | gone |

**Restore guarantee (the central invariant, RNG-S1)**: the previous level and mute are written to the restore file **before** the first mutation (T1), restored on every path into `Stopping` (T4, T5, T3, T13), retried (T9), and recovered after a crash (section 8.5). The one thing that can still skip a restore is SIGKILL, power loss, or a PipeWire server that refuses all writes; the first is covered by startup recovery, the other two are reported by `RestorePending` and by `warn!`, never silent. Silence precedes restore (T4) so a restoring volume never makes a transient blast. The saved snapshot is never overwritten while `restore_pending` is set (T1b), so a failed restore cannot cause the loud state to be remembered as "previous".

---

### 6. Route contract [PR1]

Deviation from the issue text, deliberately: the issue sketches one `POST /api/ring` with `{"action":"start"|"stop"}`. The repo's CSRF model binds one `X-Soos-Action` value to one route and stop must work without a passkey and without a body, exactly as `camera_stop`. The contract is therefore four routes (same shape as the camera family) and the Android app (#357) calls the same four:

| Route | Method | Purpose |
|---|---|---|
| `/api/ring` | `GET`, `HEAD` | state, reachability, bounds, and (when idle) the current output kind and name so the phone can warn before starting |
| `/api/auth/ring/options` | `POST` | issue a `ChallengePurpose::Ring` challenge (CSRF: `X-Soos-Action: ring-options`, Origin required, as `camera_options`) |
| `/api/ring/start` | `POST` | start (CSRF: `ring-start`, Origin required) |
| `/api/ring/stop` | `POST` | stop (CSRF: `ring-stop`, custom header, Origin optional, as `check_camera_csrf`) |

Funnel: `/api/ring` (GET), `/api/auth/ring/options`, `/api/ring/start` and `/api/ring/stop` are **not Funnel-public** (they require a valid web session on Funnel, like unlock and camera); a Funnel request without a session never reaches them. Reachability on Funnel follows `allow_funnel` and nothing else (owner decision 2; no `ring_funnel` key, unlike `camera_view_funnel`, because owner decision 2 equates ring with unlock).

#### 6.1 Start

Request body (strict, `deny_unknown_fields`, at most `MAX_AUTH_BODY_BYTES`):

```json
{ "volume_percent": 100, "duration_s": 30,
  "assertion": { "id": "...", "client_data_json": "...", "authenticator_data": "...", "signature": "...", "user_handle": "..." } }
```

`volume_percent` and `duration_s` optional (defaults 100 / 30); `assertion` required and decoded by the existing `decode_assertion` shape (new `decode_ring_start` in `ring.rs` deserializes the nested `AssertionBody`).

Gate order (mirrors `camera_start` and `unlock`; **every refusal before the passkey check consumes nothing and counts no failure**):

1. CSRF (`ring-start`) -> `403 forbidden`
2. `ring` config on -> `403 ring_disabled`; Funnel class and `!allow_funnel` -> `403 ring_tailnet_only`
3. kill switch engaged -> `403 ring_disabled`
4. `rp_id` configured -> `403 passkeys_not_configured`; body present -> `403 passkey_required`; `rp_host_gate` -> `421 misdirected_request`
5. `locked_out(unlock_key)` (the shared passkey-failure limiter) -> `429 rate_limited`
6. ring gate pre-check (cooldown, hourly cap, busy) -> `429 ring_cooldown` (body includes `retry_after_s`), `429 ring_hourly_cap`, `409 already_ringing` (no body bytes read yet)
7. logind snapshot (`fresh_read`): source error -> `503 unavailable`; no owner session -> `409 no_session`. The locked flag is passed to the watcher as the initial observation (section 8.2). **No `session_unlocked` refusal**: ringing is allowed in both states (owner decision 5).
8. bounded body read (`read_request_body`; `BodyOutcome` refusals reuse the camera mapping and count a failure when `counted`)
9. strict JSON decode -> `400 bad_request` (counts one failure, like camera, since the body is attacker-shaped)
10. `RingRequest::new` -> `400 invalid_volume` / `400 invalid_duration` (no failure counted: a legitimate client bug; the challenge stays unconsumed and expires)
11. `check_assertion(.., ChallengePurpose::Ring, &ctx.unlock_binding(), ..)` with user verification, single-use challenge, counter -> `403 passkey_rejected` (counts a failure), `503 store_unavailable`; `persist_counter`
12. `audit::ring_requested(class, credential_hash)`; `RingControl::start` on `spawn_blocking` under `START_DEADLINE_MS`; errors map as in 6.3
13. record the start in the ring gate (cooldown anchor and hourly window), spawn the watcher (section 8), reply

Success: `200`

```json
{ "result": "ringing", "volume_percent": 100, "duration_s": 30,
  "output": "internal_speaker" }
```

(`200`, not `202`: the ring is running when the response is sent, unlike lock/unlock which are asynchronous requests.)

#### 6.2 Stop

`POST /api/ring/stop`, no body, no passkey (stopping never needs strong auth, as camera stop; section 13 notes the cost). Any authenticated caller (tailnet allowed login or valid web session). `200 {"result":"stopped"}` when a ring was running (queued `EndReason::Stopped`, and the handler waits up to `STOP_DEADLINE_MS` for `Idle`; on timeout still `200 stopped` plus `"restored": false`), `200 {"result":"not_ringing"}` otherwise. `403 forbidden` on CSRF, `403 ring_disabled` when the feature is off. Stop does **not** shorten the cooldown and does not count against the hourly cap again.

#### 6.3 Status and error table

`GET /api/ring` -> `200 {"enabled":bool,"reachable":bool,"state":"idle|starting|ringing|stopping","remaining_s":n|null,"min_volume_percent":1,"max_volume_percent":100,"default_volume_percent":100,"min_duration_s":5,"max_duration_s":120,"default_duration_s":30,"output":"internal_speaker"|"default_output"|null,"cooldown_s":n}`. `output` is the output the ring **would** use when idle (computed by `choose_sink`, cached `OUTPUT_PROBE_CACHE_MS`), the output in use while ringing, and `null` when unknown. Never a device name, tool path, property or error text.

Refusals of start, complete:

| Status | `result` | Cause |
|---|---|---|
| 400 | `bad_request` | malformed JSON, unknown field, wrong type, nested assertion malformed |
| 400 | `invalid_volume` / `invalid_duration` | out of range |
| 403 | `forbidden` | CSRF |
| 403 | `ring_disabled` | config off, kill switch |
| 403 | `ring_tailnet_only` | Funnel without `allow_funnel` |
| 403 | `passkeys_not_configured` / `passkey_required` / `passkey_rejected` | passkey gates |
| 409 | `already_ringing` / `ring_busy` | `AlreadyRinging` / `Busy` |
| 409 | `no_session` | no owner logind session |
| 413 / 408 / 400 | per `read_request_body` | body bounds, as camera |
| 421 | `misdirected_request` | wrong host |
| 429 | `rate_limited` / `ring_cooldown` / `ring_hourly_cap` | section 7 |
| 503 | `unavailable` | logind unreadable |
| 503 | `audio_unavailable` | `NoAudioTool`, `NoDefaultSink`, `AudioUnavailable`, `SupervisorGone` |
| 503 | `restore_pending` | previous volume could not be restored yet; start refused so the original is never lost |
| 503 | `store_unavailable` | credential store |

Every response body is a fixed `{"result": "<code>"}` (plus the numeric fields above). No refusal echoes a request value.

---

### 7. Rate-limit design [PR1]

"Shared with the existing remote action budget" is made precise as three layers:

1. **Passkey failure lockout, shared**: the ring uses `ctx.unlock_key()` and `record_failure`/`locked_out` exactly as unlock and camera (5 failures per 300 s per tailnet caller or per web session). A caller locked out by wrong unlock assertions cannot ring and vice versa. This is the budget against a stolen cookie guessing.
2. **Single slot + cooldown**: one `RingGate` (`Mutex` in `ring.rs`, same style as `unlock_gate`): `last_end: Option<Instant>`; a start within `RING_COOLDOWN_MS` of the previous **end** (any reason) answers `429 ring_cooldown` with `retry_after_s`. Rationale: stops a pulse-train harassment pattern (start, stop, start); an owner who stops and wants a different volume waits at most 10 s. The cooldown is anchored on the end, so a 120 s ring followed by a start is not blocked by its own length.
3. **Hourly cap**: `VecDeque<Instant>` of starts, pruned at 3,600 s, bounded at `MAX_RINGS_PER_HOUR` entries; the 13th start answers `429 ring_hourly_cap`. Worst-case noise per hour is `12 x 120 s` = 24 minutes, reachable only by the owner's own biometric-verified passkey (section 11); a total-seconds budget was considered and rejected as extra state for no extra threat coverage **[OWNER may disagree]**.
4. The cooldown and cap are counted **at the successful start** (not at the attempt), so refused or failed starts never burn the owner's budget; a start that fails after the audio override (T3) still records the cooldown anchor (it made noise or changed the volume).
5. Connection capacity is unchanged: the routes are short, share the existing class permits and `MAX_CONNECTIONS`; no new long-lived stream (the phone polls `GET /api/ring` once per second only while a ring is displayed, a few bytes).

All counters are in memory, reset on restart (a restart does not reset the audio state, which the restore file covers).

---

### 8. Mechanics inside `soos-remote` [PR1]

#### 8.1 Wiring

`ServerState::with_ring(settings: RingSettings, control: Arc<dyn RingControl>)`; `Shared` gets `ring: Option<Arc<RingRuntime>>` (`RingRuntime` = `control`, `RingGate`, watcher handle slot). Production wiring in `main.rs` mirrors `camera`/`offline_wiring`: `config.ring.enabled.then(|| RingSupervisor::spawn(PipewireOrPulseSink::new(runtime_dir), NoopObserver, RestoreFile::in_dir(runtime_dir)))`. `runtime_dir` is `/run/user/<uid>` derived from the validated `XDG_RUNTIME_DIR` of the socket path logic (`prepare_socket_dir` already requires an absolute runtime dir); if absent the ring is unavailable (`audio_unavailable`), not defaulted to `/tmp`.

#### 8.2 Stop on unlock (edge trigger)

On a successful start the handler spawns one watcher task (`tokio::spawn`, owns `Arc<Shared>`, subscribes to `shared.closing`), initial observation `locked_at_start` from step 7 of the gate. Every `RING_SESSION_CHECK_MS` while `control.phase()` is `Ringing`:

- `fresh_read()` + `select_session`: if the previous observation was `locked == true` and the new one is `locked == false` -> `control.stop(EndReason::Unlocked)`, watcher exits. A ring that started **unlocked** keeps ringing until the session locks and then unlocks again, or it times out (owner decision 5; documented sentence: "an unlock stops the ring"). Read errors keep the previous observation and never stop the ring (bounded by `duration` anyway) and never count as "unlocked".
- kill switch engaged -> `stop(KillSwitch)`.
- the starting web session (Funnel) no longer validates (`session_still_valid`: logout, passkey revoked, expiry) -> `stop(SessionRevoked)`. Tailnet starts have no web session; they are stopped by none of this (the kill switch and the unlock edge still apply). **[OWNER]** whether idle-expiry of a Funnel session during a ring (at most 15 minutes idle, a ring is at most 120 s) should also stop it; the spec chooses "yes, same as camera" for consistency.
- `closing` fired -> `stop(Shutdown)`.

The watcher ends by itself when the phase leaves `Ringing`.

#### 8.3 Phone disconnects

Nothing ties the ring to the HTTP connection or an SSE stream; the supervisor deadline ends it. Acceptance criterion "never longer than `duration_s` even if the phone disconnects" is a supervisor property, tested without any `soos-remote` code.

#### 8.4 SIGTERM and shutdown (verified against `main.rs`)

`serve(listener, state, shutdown)` returns after `closing`. New step in `run()` **between `serve` and the `ExitCode` return**: `ring.shutdown(Duration::from_millis(RING_RESTORE_DEADLINE_MS))` executed through `tokio::task::spawn_blocking(...).await` under `tokio::time::timeout`, so the restore completes before `runtime.shutdown_timeout(1000)` abandons blocking tasks. `RingSupervisor::drop` repeats it best-effort as a second net. Test: the integration test drives `serve` with a shutdown future, asserts the mock sink received `restore` and the process-level ordering (restore before `serve` future completion).

#### 8.5 Crash recovery

At startup (before binding the listener, after the config is valid), `RestoreFile::recover(&mut sink, now_unix_s)` (bounded to `START_DEADLINE_MS`): file absent -> nothing; present, valid JSON, version 1, size `<= MAX_RESTORE_FILE_BYTES`, owned by the current uid, mode 0600, age `<= RECOVERY_MAX_AGE_S` -> `restore`, delete, `info!("previous audio level restored after an unclean stop")` (fixed text); too old or malformed -> delete without restoring, `warn!`. A restore failure keeps the file (the next start refuses `RestorePending`, T1b). The file contains only: version, backend, sink id, level, mute, saved time. It is written under `$XDG_RUNTIME_DIR` (tmpfs, `0700` dir, removed at logout) with `OpenOptions::mode(0o600)` + `O_NOFOLLOW` via `custom_flags`? (`libc` constants are unavailable without a new dependency, so the writer instead creates a temp name with `create_new(true)` then `rename`, and the reader refuses a symlink through `symlink_metadata`). No `unsafe`.

#### 8.6 Config (`remote.toml`) [PR1]

| Key | Default | Rule |
|---|---|---|
| `ring` | `false` | requires `rp_id`; otherwise exit 78 (like `camera_view`) |

No `ring_funnel`, no volume or duration keys (the hard bounds are code constants, the defaults are request defaults). Funnel follows `allow_funnel`. **[OWNER]** whether `scripts/install_remote.sh` / `setup.sh` writes `ring = true` (section 17).

---

### 9. Audio mechanics, exact commands, sandbox [PR1]

#### 9.1 Tool resolution (works on NixOS, reuses the repo rule of absolute paths, avoids the single-path trap of `JOURNALCTL_PATH`)

`tools.rs` holds fixed, ordered **absolute** candidate lists per tool (no `PATH` lookup, no environment, no user-supplied value):

```
wpctl : /usr/bin/wpctl, /run/current-system/sw/bin/wpctl, /usr/local/bin/wpctl
pw-cat: /usr/bin/pw-cat, /run/current-system/sw/bin/pw-cat, /usr/local/bin/pw-cat
pw-dump: /usr/bin/pw-dump, /run/current-system/sw/bin/pw-dump, /usr/local/bin/pw-dump
pactl : /usr/bin/pactl, /run/current-system/sw/bin/pactl, /usr/local/bin/pactl
pacat : /usr/bin/pacat, /run/current-system/sw/bin/pacat, /usr/local/bin/pacat
```

(`/bin` is a symlink to `/usr/bin` on every target distribution, `/usr/sbin` holds none of these; verified `wpctl`/`pw-cat` at the NixOS path above. A home-manager or per-user profile path is deliberately not searched: it is writable by the user, which is the same trust class as the unit itself, but adds no value for an owner-installed system audio stack.)

A candidate is accepted only if `std::fs::metadata` (follows symlinks, so `/run/current-system/sw/bin/x -> /nix/store/...` resolves) shows a regular file, owner uid 0, no group or other write bit, and an execute bit. First accepted wins. Resolution happens at each start (cheap `stat`s) and the result is never cached across a failed start.

Backend selection: **PipeWire family** when `wpctl`, `pw-cat` and `pw-dump` resolve (`pw-dump` ships in the same package as `pw-cat` on Arch, Fedora and Debian; if only `pw-dump` is missing the family still works and `list_sinks` returns an error, i.e. the default sink is used); else **PulseAudio family** when both `pactl` and `pacat` resolve; else `RingError::NoAudioTool` -> `503 audio_unavailable` (fail closed, nothing is attempted). A family is never mixed.

Spawn helper (single place, like `spawn_journalctl`): `std::process::Command::new(<abs path>)` (first argument is never a bare name; an invariant test greps `Command::new(` in the crate and requires it to be fed only from `tools::resolve`), `.env_clear()`, `.env("XDG_RUNTIME_DIR", <validated absolute runtime dir>)` as the only variable (verified above: that alone is enough for `wpctl`), `.current_dir("/")`, `.stdin(null)` (pw-cat/pacat: `piped`), `.stderr(null)`, `.stdout(piped)` for queries, `kill_on_drop`-equivalent via explicit `kill` + `wait` in all paths, bounded by `TOOL_DEADLINE_MS` with a 10 ms `try_wait` poll (std only), stdout read through `take(MAX_TOOL_OUTPUT_BYTES + 1)` on a helper thread (over-size -> `AudioError::TooLarge`). Arguments are built from validated types only (`SinkId` regex, numbers formatted by the crate); an id starting with `-` is rejected so a hostile device name cannot become an option.

#### 9.2 PipeWire family (primary; verified on the owner's host)

| Step | Command (absolute path implied) | Parse |
|---|---|---|
| enumerate sinks | `pw-dump` (no argument; JSON array parsed with `serde_json` into a minimal struct, bounded by `MAX_ENUM_OUTPUT_BYTES`) | objects with `type` ending `Interface:Node`, `info.props.media.class == "Audio/Sink"`; read `id`, `info.props.node.name`, `device.bus`, `device.profile.name`; classification per section 3.7 |
| default sink | `wpctl inspect @DEFAULT_AUDIO_SINK@` | first line `id <u32>, type PipeWire:Interface:Node`; `node.name = "..."`, `node.description = "..."`, `media.class = "Audio/Sink"` (anything else -> `NoDefaultSink`) |
| snapshot | `wpctl get-volume <id>` | `Volume: <f32>` optional ` [MUTED]`; finite, `0.0..=4.0` -> `Level::Uniform{milli}` |
| force | `wpctl set-mute <id> 0` then `wpctl set-volume <id> <vol>` where `<vol>` = `volume_percent/100` formatted `%.2f`, e.g. `1.00` | exit 0 |
| read-back | `wpctl get-volume <id>` | compare to forced values (re-assert, T7) |
| playback | `pw-cat --playback --raw --rate 48000 --channels 1 --format s16 --media-role Alarm --latency 100ms --volume 1.0 --target <node.name> -` with PCM chunks written to stdin by the pump thread | the child lives until killed |
| restore | `wpctl set-volume <id> <saved>` then `wpctl set-mute <id> <0|1>` | exit 0 |

Pinning `--target <node.name>` of the **chosen** sink (section 3.7) is what sends the ring to the internal speaker without changing the default sink, and keeps the snapshotted and forced sink the same one that plays (no race with a hot-plugged default sink). The `pw-cat --target` behaviour with a node name was checked against `pw-cat --help` ("node serial or name"); playing to a non-default sink on a live Bluetooth default is **not** verifiable on a machine without Bluetooth audio (risk R9). `--media-role Alarm` is a hint to the session manager (ignored if unsupported). Limits stated in the docs: PipeWire per-channel balance is flattened to one value on restore (`wpctl get-volume` reports one number); the Pulse backend keeps per-channel levels.

#### 9.3 PulseAudio family (fallback; **not verifiable on the owner's host, no `pactl`**)

| Step | Command | Parse |
|---|---|---|
| enumerate sinks | `pactl list sinks` | text blocks `Sink #N`, `Name:`, `Properties:` (`device.bus`, `device.profile.name`), bounded by `MAX_ENUM_OUTPUT_BYTES`, at most `MAX_SINKS` blocks |
| default sink | `pactl get-default-sink` | one line, validated as `SinkId` |
| snapshot | `pactl get-sink-volume <sink>` and `pactl get-sink-mute <sink>` | `Volume: front-left: 36044 /  55% / -15.43 dB, front-right: ...` -> raw ints before ` /` (`<= MAX_CHANNELS`); `Mute: yes|no` |
| force | `pactl set-sink-mute <sink> 0`, `pactl set-sink-volume <sink> <percent>%` | exit 0 |
| playback | `pacat --playback --raw --rate=48000 --channels=1 --format=s16le --device=<sink> --volume=65536 --latency-msec=100` fed on stdin | |
| restore | `pactl set-sink-volume <sink> <v1> <v2> ...` (raw per channel) then `pactl set-sink-mute <sink> <0|1>` | |

The Pulse parsers are covered by fixture tests (recorded real outputs checked into `crates/ring/tests/fixtures/` as text), but the adapter is **unverified against a live server** in this environment. See risk R2 and **[OWNER]** question Q2: ship it in PR 1 behind the fixtures, or defer it to a follow-up.

#### 9.4 Sandbox changes

**None required, none proposed.** `packaging/soos-remote.service` already permits everything the adapters need and the empirical run in section 2 item 6 used its exact seccomp, MDWE, `AF_UNIX`-only and realtime settings. Costs that remain, stated honestly:
- Children inherit the unit's seccomp and `MemoryDenyWriteExecute`; `RestrictRealtime=yes` makes PipeWire's realtime-thread request fail silently (the client falls back to normal priority; at 100 ms latency this is inaudible). Verified: playback ran clean.
- `MemoryDenyWriteExecute` could break a distribution build of `wpctl` that uses libffi closures with writable-executable trampolines; **not observed on NixOS (wireplumber 0.5.14)**, unverified on Arch/Fedora/Debian/Ubuntu builds (risk R1). Mitigation without weakening the unit: the PulseAudio family does not use GLib/libffi, and `pw-cat` does not either; a failing `wpctl` (exit non-zero or signal) makes `start` fail closed with `audio_unavailable`, and the failure leaves a `debug!` line naming only the tool class.
- The soos-remote process gains no new capability; it already reaches the user's D-Bus and the runtime dir. The new exec surface is four fixed root-owned binaries with fixed argument shapes and no network.
- Playing sound from a user unit while the screen is locked is allowed by PipeWire (no logind seat gating on the user's own socket); confirmed by the issue's research and consistent with the host test (the unit user owns the socket). To be re-verified on the physical machine with the lid locked (acceptance evidence for the walkthrough).

---

### 10. Web app [PR1]

`crates/remote/assets/app.js`, `index.html`, `style.css` (no inline style, CSP unchanged; any new element id is added the way the camera card was):

- A **Find my PC** card: a volume slider (`min=1 max=100 value=100`), a duration select (5, 15, 30, 60, 120 s; default 30), **Ring** and **Stop** buttons, a live line "Ringing on the PC speakers, 24 s left" or "Ringing on the current output, 24 s left" (fixed strings chosen from the `output` enum, polled once per second only while `state != idle`), and a fixed note under the card: "With headphones plugged into the PC, the ring plays in the headphones." No device name is ever displayed. Ring is disabled when `enabled` is false, when passkeys are unsupported in the browser (the same `browserCapabilities().webauthn` check as unlock), or during cooldown (`cooldown_s`).
- Start runs the existing passkey ceremony helper with purpose `ring` (options route `/api/auth/ring/options`), then `POST /api/ring/start` with the nested body; refusal codes get fixed English strings in the existing result table (`ring_cooldown`, `ring_hourly_cap`, `audio_unavailable`, `restore_pending`, `already_ringing`, `ring_disabled`).
- Feature tour (section 2k, `remote_tour_contract`, matrix rows PTR*): a new step **Find my PC** between Remote lock and unlock and Internet access, text: what it does, that it plays one alarm on the default output at the chosen volume and restores the previous volume afterwards, that an unlock stops it, and the exact off switch (`ring = false`). It is a phone-only step: the six PC-tour-parity titles in `crates/gui/src/onboarding.rs` are not affected, so `soos-gui` is untouched. The Android tour gets the same step in PR 2.
- `sw.js`: bump the cache name if it pins the asset list.

---

### 11. Threat model

| Threat | Assessment | Control |
|---|---|---|
| **Harassment of the owner** (someone with a stolen web cookie or a tailnet foothold rings the PC) | needs the owner's UV passkey assertion on every start on both paths; a stolen cookie alone cannot start | fresh UV assertion with purpose `Ring` (an unlock or camera challenge cannot start a ring, pools are separate), shared failure lockout, cooldown, hourly cap, audit line per start, kill switch |
| **Owner's own phone is the attacker** (compromised phone with passkey) | can already unlock if `allow_unlock`; ring is strictly lower privilege (noise, no data) | same gates; push "activity" notice is **not** added (PR 1 does not push for rings; **[OWNER]** to add `Funnel ring` to activity notices like Funnel unlock) |
| **Thief with the PC** | can power off, close the lid, mute at hardware level, plug headphones, or kill the user unit; ring helps find a nearby PC and draws attention, it is **not a theft deterrent or recovery tool**; the docs say so | re-assert (T7) beats software volume keys and mute toggles, nothing beats power-off; an unlock (the thief cannot, the owner can) silences it |
| **Thief silences the ring through the web** | needs an authenticated session; stop needs no passkey (as camera stop) | accepted: a thief holding the owner's authenticated phone has bigger levers (lock/unlock). Cost: a stolen session can stop a ring started by the owner. |
| **Funnel exposure** | ring routes are not Funnel-public; reachable only with a valid web session, same as unlock; without `allow_funnel` they answer `ring_tailnet_only` | per-session limiter key, per-session challenge pools |
| **Hearing damage** (100 % default with headphones on) | real, owner chose 100 %; the amendment moves a Bluetooth or USB default **away** from the user's headset onto the speakers, but a headphone **jack** still receives the ring | 1 s fade-in, fixed jack note on the card, 120 s cap, owner can lower the slider; a hard ceiling below 100 % was not chosen because it contradicts owner decision 1 **[OWNER]** |
| **Argument/command injection through a hostile device name** | a USB or Bluetooth device name and properties are attacker-influenced, and `pw-dump` / `pactl list sinks` output is now parsed | `SinkId` charset `[A-Za-z0-9._:-]`, 1..128 bytes, no leading `-`; JSON parsed with `serde_json` into a minimal typed struct, text parsed line by line with a per-line bound; a sink whose name fails validation is dropped from the candidate list (never classified `InternalAnalog`); nothing from the enumeration is displayed or logged above `debug` |
| **Binary planting** | `PATH` hijack | absolute candidate lists, root-owned, not group/world writable, `env_clear` |
| **State loss** (volume stuck at 100 %) | SIGKILL, OOM, crash, power | restore file before the first mutation, recovery at startup, `RestorePending` refuses new rings |
| **Information leak** | audio device name goes to the owner's phone | owner's own data; bounded; nothing is logged at info; no embeddings, frames, credentials involved |
| **Network exfiltration** | none | `soos-ring` has no network or async dependency; the unit's `RestrictAddressFamilies=AF_UNIX` also applies to the tools |
| **PAM / auth path** | not touched | ring never locks, unlocks or authorizes; `soos-ring` and `ring.rs` never name `SetLockedHint`, `UnlockSession` or `Unlock` signal (RMC-S3 extended) |

---

### 12. Invariants and the test that pins each

Matrix prefix **`RNG`** (unused today; verified against the prefix list of `AI/VERIFICATION_MATRIX.md`). Test names are the contract the tester agent writes first (TDD red). `RNG-S*` are invariants, `RNG-F*` functional.

| ID | Invariant | Pinned by |
|---|---|---|
| RNG-S1 | previous level and mute restored on stop, timeout, unlock, kill switch, session revoked, shutdown/SIGTERM, drop, start failure, supervisor panic | `soos-ring::supervisor_tests::test_rng_restore_on_every_end_reason` (table over all 8 `EndReason`s with the mock sink asserting the restore call and final state), `::test_rng_restore_when_start_fails_after_force`, `::test_rng_restore_on_supervisor_drop`, `::test_rng_restore_when_sink_call_panics` |
| RNG-S2 | a ring never outlasts `duration`, phone connection irrelevant | `soos-ring::supervisor_tests::test_rng_duration_enforced_by_supervisor_alone` (no caller ticks; paused clock via injected `Clock` trait, or real 5 s min with margin) and `test_rng_deadline_includes_setup_time` |
| RNG-S3 | snapshot persisted before the first mutation; recovery at startup | `soos-ring::restore_file_tests::test_rng_file_written_before_force_level` (mock records call order), `::test_rng_recover_restores_fresh_file`, `::test_rng_recover_discards_old_or_malformed_file`, `::test_rng_file_is_0600_and_refuses_symlink` |
| RNG-S4 | a failed restore is never overwritten by a new ring | `soos-ring::machine_tests::test_rng_restore_pending_blocks_start_and_keeps_original` |
| RNG-S5 | tools by absolute root-owned path, cleared environment, validated args | `soos-ring::tools_tests::test_rng_resolver_rejects_relative_writable_foreign_owned_and_missing`, `::test_rng_spawn_clears_environment_and_sets_only_runtime_dir` (spawns a test helper script via an injected candidate list), `::test_rng_sink_id_rejects_leading_dash_and_bad_charset`; invariant `remote_ring_contract::test_rng_s5_no_bare_command_name` (every `Command::new(` in `crates/ring/src` is fed by `tools::`, no string literal without a leading `/`, no `PATH`, no `which`) |
| RNG-S6 | crate: forbid unsafe, no Tokio/network/async, bounded deps | `tests/invariants` `test_business_crates_forbid_unsafe_code` (add `ring`), `remote_ring_contract::test_rng_s6_dependency_allowlist` (`thiserror`, `serde`, `serde_json`, `tracing` only; no `tokio`, `zbus`, `nix`, `reqwest`/`ureq`, `soos-*`) |
| RNG-S7 | no dependency added to `pam_soos.so` or the daemon | `remote_ring_contract::test_rng_s7_only_remote_depends_on_ring` (every other `Cargo.toml` lacks `soos-ring`; `cargo tree -p soos-pam` / `-p soos-daemon` text check by reading manifests, no build) |
| RNG-S8 | start needs a fresh UV `Ring` assertion on tailnet and Funnel; other purposes cannot start; stop needs none | `soos-remote::ring_server_tests::{test_rng_start_without_assertion_refused, test_rng_start_with_unlock_challenge_refused, test_rng_start_without_uv_refused, test_rng_start_replayed_assertion_refused, test_rng_funnel_start_needs_web_session, test_rng_stop_needs_no_passkey}`; `soos-remote::challenge_tests::test_rng_ring_pools_are_separate` |
| RNG-S9 | bounds, strict body, no clamping | `soos-ring::request_tests::{test_rng_bounds_table, prop_rng_request_never_panics_and_never_clamps}`; `soos-remote::ring_routes_tests::test_rng_body_rejects_unknown_fields_negative_float_string_null` |
| RNG-S10 | single slot, cooldown, hourly cap, shared lockout | `soos-remote::ring_server_tests::{test_rng_second_start_while_ringing_409, test_rng_cooldown_after_end_429, test_rng_cooldown_not_shortened_by_stop, test_rng_hourly_cap_13th_start_429, test_rng_failed_passkeys_lock_out_ring_and_unlock_together, test_rng_refused_start_does_not_burn_budget}` |
| RNG-S11 | audit lines exist, carry no volume, sink name or secret | `soos-remote::ring_server_tests::test_rng_audit_lines` (captures `tracing`), `remote_ring_contract::test_rng_s11_audit_fns_exist` (`audit::ring_requested/started/ended/refused`) |
| RNG-S12 | kill switch refuses start and stops a running ring | `soos-remote::ring_server_tests::{test_rng_kill_switch_refuses_start, test_rng_kill_switch_stops_running_ring}` |
| RNG-S13 | stop on unlock edge; unlocked start is not stopped immediately; read errors do not stop | `soos-remote::ring_server_tests::{test_rng_unlock_edge_stops_and_restores, test_rng_ring_started_unlocked_keeps_ringing, test_rng_logind_error_does_not_stop_ring}` |
| RNG-S14 | SIGTERM path restores before runtime teardown | `soos-remote::ring_server_tests::test_rng_shutdown_restores_before_serve_returns`; `remote_ring_contract::test_rng_s14_main_awaits_ring_shutdown_before_runtime_drop` (source order check in `main.rs`) |
| RNG-S15 | never names lock/unlock D-Bus calls | extend RMC-S3 scan (`remote_companion_contract`) to `crates/ring/src` and `crates/remote/src/ring.rs` |
| RNG-S16 | crate registered per AGENTS.md | `remote_ring_contract::test_rng_s16_crate_registered` (workspace member and dependency, `Docs/RING_CRATE.md`, entries in `AGENTS.md` and `AI/ARCHITECTURE.md` trees, forbid list) |
| RNG-S17 | unit file unchanged in sandbox properties | `remote_ring_contract::test_rng_s17_unit_keeps_hardening` (the existing unit contract keeps passing; asserts the ring needs no relaxed property) |
| RNG-S18 | section 9 audio sentence moved | `remote_ring_contract::test_rng_s18_audio_moved_out_of_out_of_scope` |
| RNG-F1 | tone: bounded peak, non-silent, periodic, fade-in monotonic, deterministic | `soos-ring::tone_tests::*` |
| RNG-F2 | PipeWire/Pulse parsers and argv builders, bounded and fail-closed | `soos-ring::pipewire_tests::*`, `::pulse_tests::*` (fixtures: `wpctl inspect` of the host, muted and unmuted `get-volume`, multi-channel pulse volume, garbage, oversize) |
| RNG-F3 | response and status carry only the `RingOutput` enum, never a name | `soos-remote::ring_server_tests::test_rng_start_response_has_output_enum_only`, `::test_rng_status_output_enum_only`; invariant `remote_ring_contract::test_rng_f3_no_device_name_in_responses` |
| RNG-F9 | output selection (amendment): Bluetooth default plus one internal analog sink -> internal; USB default plus internal -> internal; HDMI default (also `device.bus = pci`) plus internal -> internal; internal default (jack or speaker, same sink) -> default; no internal sink -> default; two internal candidates (ambiguous) -> default; virtual or unknown default -> default; `list_sinks` error or oversize -> default; hostile sink name dropped | `soos-ring::routing_tests::{test_rng_bluetooth_default_with_internal_uses_internal, test_rng_usb_default_with_internal_uses_internal, test_rng_hdmi_pci_default_with_internal_uses_internal, test_rng_internal_default_with_jack_uses_default, test_rng_no_internal_uses_default, test_rng_two_internal_candidates_use_default, test_rng_unknown_default_uses_default, test_rng_list_error_uses_default, test_rng_hostile_sink_name_dropped}` (pure, fixtures from the real `pw-dump` of the owner's host trimmed to the sink nodes) |
| RNG-F10 | override, re-assert, playback target and restore all apply to the sink actually used; the default sink is never modified | `soos-ring::supervisor_tests::{test_rng_override_and_restore_target_the_chosen_sink, test_rng_playback_targets_chosen_sink_not_default, test_rng_default_sink_never_modified_by_ring}` (mock records every call with its `SinkInfo`; asserts that no call names the default sink when `InternalSpeaker` was chosen, and that no `set_default`/port/profile operation exists on the trait); invariant `remote_ring_contract::test_rng_f10_no_port_profile_default_or_mixer_commands` (the crate sources contain none of `amixer`, `set-default`, `set-sink-port`, `set-card-profile`, `set-route`, `set-profile`) |
| RNG-F4 | `GET /api/ring` shape and pre-start output | `soos-remote::ring_routes_tests::*` |
| RNG-F5 | web app: Ring/Stop/slider/tour step, no inline style, strings fixed | `remote_ring_contract::test_rng_f5_web_app_*`, `remote_tour_contract` rows updated |
| RNG-F6 | docs: section 2m limits (hardware mute, headphones/Bluetooth, offline/suspended PC), `RING_CRATE.md` | `remote_ring_contract::test_rng_f6_docs_state_limits` |
| RNG-F7 | PlaybackFailed after repeated child death; restart works | `soos-ring::supervisor_tests::test_rng_playback_restart_then_fail` |
| RNG-F8 | re-assert corrects a lowered volume or mute while ringing | `soos-ring::supervisor_tests::test_rng_reassert_corrects_tampering` |

PAM requirement ("every PAM pathway needs a `PAM_IGNORE` fallback test"): not applicable, no PAM pathway is touched; RNG-S7 pins that.

---

### 13. Acceptance criteria to test mapping (PR 1)

| Issue acceptance line | Covered by |
|---|---|
| ADR records feature, bounds, volume override, interaction with lost mode #570, moves "ring" out of section 9 | section 15 ADR; RNG-S18; ADR text states ring is independent of #570 and shares its "Lost or stolen PC" section |
| `POST /api/ring` refuses no session / no fresh passkey / out of range / Funnel policy, tests per refusal | section 6.1 gate table; RNG-S8, RNG-S9, RNG-F4 (one test per row of the refusal table; the Funnel policy is decided: allowed with the unlock requirements) |
| Previous volume and mute restored after stop, timeout, unlock, SIGTERM; mock sink asserts each | RNG-S1, RNG-S13, RNG-S14 |
| Never longer than `duration_s` even if the phone disconnects | RNG-S2 |
| Tools by absolute path with cleared environment; invariant forbids a bare name | RNG-S5 |
| No new dependency on `pam_soos.so` or the daemon | RNG-S7 |
| Web app (and Android app) get Ring button with Start/Stop and volume slider; tour mentions it | web: RNG-F5 **[PR1]**; Android and its tour: **[PR2]** |
| `Docs/REMOTE_COMPANION.md` gains a section with the limits (hardware mute, jack, Bluetooth/HDMI default, offline PC) | RNG-F6 |

Candid-review target for the PR body: AGENTS.md "Autonomous Loop" and the owner's PR rule (ultra-complete, self-sufficient for a fresh agent, no Claude footer in the body beyond the session attribution lines the harness requires).

---

### 14. Files

**Create [PR1]**
- `crates/ring/Cargo.toml`, `src/{lib,request,machine,supervisor,sink,routing,tools,pipewire,pulse,tone,restore_file,mock}.rs`
- `crates/ring/tests/{request_tests,machine_tests,routing_tests,supervisor_tests,tone_tests,tools_tests,pipewire_tests,pulse_tests,restore_file_tests}.rs`, `crates/ring/tests/fixtures/*.txt`
- `crates/remote/src/ring.rs`; `crates/remote/tests/{ring_routes_tests,ring_server_tests}.rs`
- `tests/invariants/src/remote_ring_contract.rs`
- `Docs/RING_CRATE.md`; `AI/walkthroughs/<n>_remote_ring.md`

**Modify [PR1]**
- `Cargo.toml` (member, `[workspace.dependencies] soos-ring`), `Cargo.lock`
- `crates/remote/Cargo.toml` (`soos-ring`; dev-dep with `mock-audio`), `src/{lib.rs (constants, ACTION_RING_*), routes.rs (4 routes, `check_ring_csrf`), challenge.rs (Ring purpose and pools), server.rs (dispatch arms only, `with_ring`), audit.rs, config.rs, main.rs}`, `assets/{app.js,index.html,style.css,sw.js}`
- `tests/invariants/src/{lib.rs, remote_companion_contract.rs, remote_battery_contract.rs, remote_camera_contract.rs, remote_tour_contract.rs}` (allow-lists and tour)
- `Docs/REMOTE_COMPANION.md`, `AGENTS.md` and `AI/ARCHITECTURE.md` trees, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/BACKLOG.md`, `.claude/skills/dev-workflow/references/project-facts.md` (workspace map, forbid list count 15 -> 16, soos-remote bounds row)

**Not modified**: `packaging/**`, `scripts/**` (except the **[OWNER]** question on the installer), `crates/{pam,daemon,policy,protocol,gui}`.

---

### 15. Proposed matrix rows (`AI/VERIFICATION_MATRIX.md`, prefix `RNG`)

```
| RNG1 | Request bounds: volume 1..=100 (default 100), duration 5..=120 s (default 30), nothing clamped, 0 refused | soos-ring::request_tests::* | pending |
| RNG2 | Restore guarantee: previous level and mute restored on all eight end reasons, on drop and on supervisor panic; never longer than duration | soos-ring::supervisor_tests::* | pending |
| RNG3 | Crash safety: restore file before the first mutation, startup recovery, RestorePending blocks a new ring | soos-ring::restore_file_tests::*, machine_tests::* | pending |
| RNG4 | Tool execution: absolute root-owned candidates, cleared environment, validated sink ids, bounded output and time | soos-ring::tools_tests::*, remote_ring_contract::test_rng_s5_* | pending |
| RNG5 | Adapters: wpctl/pw-cat/pw-dump and pactl/pacat parsers and argv, fail closed | soos-ring::pipewire_tests::*, pulse_tests::* | pending |
| RNG6 | Tone: deterministic, bounded peak, fade-in | soos-ring::tone_tests::* | pending |
| RNG7 | Route gates: fresh UV Ring assertion, separate challenge pools, Funnel needs web session, stop needs none | soos-remote::ring_server_tests::*, challenge_tests::* | pending |
| RNG8 | Rate limits: single slot, cooldown, hourly cap, shared lockout, budget not burned by refusals | soos-remote::ring_server_tests::* | pending |
| RNG9 | Stop triggers: unlock edge, kill switch, revoked session, SIGTERM restore before runtime teardown | soos-remote::ring_server_tests::* | pending |
| RNG10 | Crate hygiene: forbid unsafe, dependency allow-list, only remote depends on it, registered everywhere | remote_ring_contract::* | pending |
| RNG11 | Web app and docs: card, tour step, limits section (including the jack limitation), section 9 moved | remote_ring_contract::test_rng_f5_*, f6_*, s18_*; remote_tour_contract | pending |
| RNG12 | Output selection: internal speaker preferred over a Bluetooth, USB or HDMI default when exactly one internal analog sink exists, otherwise the default; the default sink, ports, profiles and mixer never touched; only an enum reported | soos-ring::routing_tests::*, supervisor_tests::test_rng_*chosen*, remote_ring_contract::test_rng_f3_*, f10_* | pending |
```

ADR text draft (`AI/DECISIONS.md`, appended, same bold-title style as the register):

> **[2026-12-03] Find-My-PC Ring in `soos-remote` Through the New `soos-ring` Crate (GitHub #678; matrix RNG1–RNG11) — Status: Accepted (owner decisions of 2026-12-03: default volume 100 %, Funnel allowed with the unlock requirements, lock-screen notice, locked or unlocked, and the amendment on output: internal speaker preferred over a Bluetooth, USB or HDMI default, never the headphone jack's ports).** *Decision*: the owner can make the PC play one fixed alarm on the default audio output from the phone web app (the Android app follows in a later PR), at a chosen volume (1 to 100 %, default 100) for a chosen duration (5 to 120 s, default 30). A start needs the same proof as a remote unlock: an allowed tailnet identity, or a logged-in web session on Funnel, plus a fresh user-verified passkey assertion of its own purpose `Ring`; stop needs only an authenticated caller. New crate `soos-ring` (no Tokio, no network, `#![forbid(unsafe_code)]`) owns the request bounds, the state machine, a supervisor thread that alone enforces the deadline and always restores the previous sink volume and mute (stop, timeout, unlock, kill switch, revoked session, SIGTERM, drop, start failure, panic), a restore file in `$XDG_RUNTIME_DIR` written before the first change and replayed at startup after a crash, an `AudioSink` trait with a PipeWire (`wpctl`, `pw-cat`) and a PulseAudio (`pactl`, `pacat`) adapter, and a tone generated in code and streamed through a pipe (no embedded binary, no temp file). *Output*: the ring plays on the default sink, except that when the default sink is positively external (`device.bus` bluetooth or usb, or an HDMI, DisplayPort or IEC958 profile) and exactly one internal PCI analog sink exists, the playback stream is targeted at that sink without changing the default sink; the volume and mute override, the restore record and the restore use the sink actually used; ports, profiles and ALSA mixer controls are never touched, so headphones in the jack still hear the ring; any ambiguity falls back to the default sink; the phone is told `internal_speaker` or `default_output`, never a device name. External tools (`wpctl`, `pw-cat`, `pw-dump`, `pactl`, `pacat`) are resolved from fixed absolute candidate lists (root-owned, not group or world writable, so NixOS `/run/current-system/sw/bin` works), run with a cleared environment holding only `XDG_RUNTIME_DIR`, under a deadline and a stdout bound. `soos-remote` adds routes `GET /api/ring`, `POST /api/auth/ring/options`, `POST /api/ring/start`, `POST /api/ring/stop` in its own module, a one-per-second unlock-edge watcher, rate limits (the shared passkey-failure lockout, one ring at a time, 10 s cooldown after any end, 12 rings per hour) and audit lines. The unit sandbox is unchanged (verified with the unit's seccomp, MDWE and `AF_UNIX` settings). *Interaction with lost mode (#570)*: independent; both belong to the "Lost or stolen PC" story and share the revocation section; ringing never locks or unlocks. *Section 9*: "audio" in the camera out-of-scope bullet is narrowed to audio capture and camera audio; playback of the one embedded alarm is in scope, any phone-chosen sound, text-to-speech and remote volume control stay out. *Limits recorded*: hardware mute, headphones and Bluetooth sinks can make it inaudible, a suspended or offline PC cannot ring (#359), ringing is not a theft deterrent, PipeWire balance is flattened on restore, SIGKILL is recovered at the next start. *Consequences*: `soos-remote` gains one soos dependency (`soos-ring`); the allow-lists of `remote_companion_contract`, `remote_camera_contract` and `remote_battery_contract` are updated; forbid-unsafe list 15 -> 16.

---

### 16. PR 2 (later; not implemented in this branch)

1. **Lock-screen notice** ("This PC is being located by its owner"), decision 4. Design proposal, to be re-specced by the architect when PR 2 starts:
   - The `RingObserver` hook from PR 1 gets a real implementation `RingStateFile` in `soos-ring` (atomic write of `$XDG_RUNTIME_DIR/soos-ring-state.json`, 0600, `{ "ringing": true, "until_unix_s": n }`, removed on every end path and at startup).
   - `soos-lockstatus` (`--watch` JSON and `--once`, user-level, same uid, `flock` + 250 ms cache already exist) reads that file (bounded 256 bytes, owner and mode checked, stale `until` ignored) and adds a field to its output; `soos-lock-widget` (swaylock-plugin) draws the fixed string. No change to the root daemon, the IPC protocol or `LockState` (the daemon neither knows nor needs to know about the ring; this keeps `soos-protocol` frozen and honours "no dependency added to pam or daemon"). `hyprlock` `--once` consumers get the same text through the format module.
   - Alternative rejected: carrying ring state through the daemon `LockState` request (root daemon would trust a user-level claim, cross-crate protocol change).
   - Tests: `lockstatus` format and poll tests, `lock_state_contract` / `lockscreen_*_contract` updates, `RingStateFile` tests; English-only fixed strings; no user data on the lock screen (so a thief sees only the fixed sentence).
2. **Android app button** (#357, `android/`): Ring card with slider, duration, Start (uses the app's passkey path as for unlock) and Stop against the four routes; tour step; `android_native_contract` and tour contract updates; activity notice parity if the owner asks for one.
3. Optional follow-ups noted by this spec: reuse the candidate-list resolver for `journalctl` and the lock-screen programs (NixOS drift, section 2 item 7); a `Funnel ring` push activity notice.

PR 2 must not change the PR 1 route contract; it only consumes it.

---

### 17. Open risks and owner questions

**Owner answers (2026-12-03, asked in the session that drives this branch):** Q1 yes (the installer writes `ring = true` only when passkeys are configured, and says so); Q2 (a), the PulseAudio adapter ships in PR 1, fixture-tested and documented as unverified on hardware; Q3 keep the 1 s re-assert; Q6 yes, a Funnel ring sends an activity push like a Funnel unlock (#478), now in PR 1 scope. Q4, Q5, Q7 and Q8 were not asked separately: the session took the recommendations below and told the owner, who did not object.

**Questions as originally asked (kept for the record):**

- **Q1 Default of `ring` and the installer.** Code default is `ring = false` (a feature that plays a 100 % siren must not be on by surprise, and it needs `rp_id`). Should `scripts/install_remote.sh` / `setup.sh` write `ring = true` the way it enables unlock? Recommendation: yes, only when passkeys are configured, and say so in the setup output.
- **Q2 PulseAudio adapter in PR 1?** It covers Ubuntu 22.04 LTS and PulseAudio-only systems, but cannot be verified on the owner's NixOS host (no `pactl`). Options: (a) include with fixture-tested parsers and a clear "unverified on hardware" note, (b) PR 1 ships PipeWire only and a follow-up adds Pulse. Recommendation: (a), because without it Ubuntu 22.04 answers `audio_unavailable`.
- **Q3 Re-assert (T7).** The ring fights a thief or owner who lowers the volume or unmutes during the ring (1 s read-back). It costs one `wpctl get-volume` per second (120 spawns per max ring). Recommendation: keep it; say no and the ring is a plain "set once".
- **Q4 Numbers**: cooldown 10 s, 12 rings per hour, restore recovery age 3600 s, Funnel idle-expiry stopping a ring. All are constants in one place; confirm or change.
- **Q5 Route split** (four routes instead of one `POST /api/ring` with `action`), justified in section 6; the Android contract (#357) is built on it.
- **Q6 Activity push for a Funnel ring** (like Funnel unlock, #478): not in this spec; say yes to add it.
- **Q7 Hearing safety**: the 1 s fade-in and the fixed jack note are added without asking; no lower hard ceiling than 100 % (decision 1).
- **Q8 Classification rule of the amendment.** The spec classifies "internal" as `device.bus = pci` plus an `analog-*` profile, because `device.form-factor` is absent on the owner's host and the discrete GPU HDMI function is also `pci`. Consequence: a desktop whose only analog PCI output feeds external speakers counts as "internal", and two PCI analog cards count as ambiguous (default sink). Confirm that is the intended meaning, or require the `analog-output-speaker` route (readable through `pw-dump` `EnumRoute`, but it excludes desktops and adds parsing).

**Residual technical risks (honest):**

- **R1 `MemoryDenyWriteExecute` on other distributions.** Verified only for NixOS `wireplumber 0.5.14` / `pipewire 1.6.6`. A distribution `wpctl` linked against a libffi that needs writable-executable trampolines would crash under the unit's MDWE; the failure is fail-closed (`audio_unavailable`) and visible in `debug!`, but the feature would not work there. Evidence needed before merge from at least one of Arch/Fedora/Debian/Ubuntu (a `systemd-run --user` command with the unit's properties is given in section 2 item 6). The unit is **not** to be relaxed to compensate; if a distribution fails, the answer is the Pulse family or documentation.
- **R2 Pulse adapter unverified** (Q2).
- **R3 Restore granularity.** PipeWire per-channel balance flattens on restore; a system with different left and right volume loses the balance. Documented. The Pulse family restores per channel.
- **R4 Hardware and policy limits**: a hardware mute handled in firmware, an ALSA auto-mute of the speakers when the jack is used, or a suspended/offline PC cannot be overridden or reached; headphones in the jack receive the ring (same sink, other port; the amendment forbids touching ports). A default sink that changes mid-ring leaves the ring on the pinned sink; documented, not "fixed".
- **R9 Cross-sink playback unverified on a live Bluetooth default.** The owner's host has no Bluetooth audio sink or HDMI sink active, so the "default is Bluetooth/HDMI, ring goes to the internal sink" path is verified only by the mock, by fixtures built from the real `pw-dump` of the internal card, and by `pw-cat --target` documentation. Physical evidence is required before merge: pair a Bluetooth sink or enable the HDMI profile, make it default, run the ring, check the speakers sound, the default is unchanged and the volume of both sinks is as before. `pw-dump` output size (284 KB here) is bounded at 1 MiB; a graph larger than that falls back to the default sink.
- **R5 Unlock detection granularity**: polling at 1 s, so up to about 1 s of siren after an unlock; logind `LockedHint` depends on the locker setting it (all supported lockers do, as the camera gate already assumes).
- **R6 Phone-side state**: after a stop is queued but restore fails (T9), the phone gets `stopped` with `restored:false`; it must show a warning; the next start is refused with `restore_pending` until a retry succeeds.
- **R7 Test determinism**: the supervisor uses `Instant`; tests need an injected `Clock` trait (or a 5 s minimum duration with generous margins). The tester must prefer the injected clock to avoid flaky CI (matches the repo's flaky-test history).
- **R8 `Cargo.lock` / `cargo deny`**: all four dependencies are already in the lock file; no new crate, no duplicate version.

---

### 18. Spec exit check

Every acceptance line of #678 maps to a type, constant or behaviour above (section 13); every numeric field has a stated bound and out-of-range behaviour (sections 3.1, 4, 6); every error path ends in a refusal or a restore, never a silent success; the latency-budget section does not apply (the authentication path, PAM and the daemon are untouched).
