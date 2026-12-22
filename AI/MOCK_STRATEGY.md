# Mocking & Simulation Strategy (Development Environment)

Access to `/dev/video0` (webcam) is not always available in headless environments (CI pipelines, Docker containers, laptops without webcams). To enable smooth development and automated testing without hardware friction, the project implements a comprehensive mocking architecture.

## 1. Cargo Feature Flag
The camera crate (`camera-v4l`) exposes a conditional compilation feature in its `Cargo.toml`:
`[features] mock-camera = []`

## 2. The "Dummy Camera Driver"
When the `mock-camera` feature is enabled:
- The daemon bypasses kernel `v4l` device binding.
- It instantiates a `MockCameraManager` struct that:
  - Generates static test frames (e.g. 640x480 pixel arrays) simulating live video capture.
  - Slices frames with simulated monotonic timestamps to validate latency constraints (< 150ms).
  - Can simulate device disconnections, frame corruption, or starvation.

## 3. Vision Test Fixtures
Shared, generated (never recorded) fixtures live in the dev-only workspace crate
`soos-test-fixtures` (`tests/fixtures/Cargo.toml`, library root `tests/fixtures/mod.rs`,
GitHub #241). It contains no facial image, no serialized tensor and no embedding:
- `synthetic`: solid RGB24, YUYV and Grey frames of any size;
- `pad`: synthetic live-face, printed-photo and screen-replay presentations for the PAD tests;
- `onnx`: `minimal_identity_model()`, a hand-encoded ONNX `Identity` graph so the ORT wiring
  of the daemon and enrollment CLI runs in CI without a model file.

Every test consumes `soos-test-fixtures` through `[dev-dependencies]`; it is never a normal
dependency. No `#[path]` include of `tests/fixtures/mod.rs` remains: the legacy list
`LEGACY_PATH_INCLUDES` in `tests/invariants/src/fixtures_contract.rs` is empty and any new
include fails that invariant. Face embeddings have the dimension of the shipped model
(`soos_inference_ort::EMBEDDING_DIMENSION`, SFace, `AI/DECISIONS.md`; `MockEmbeddingExtractor`
defaults to it); embedding tests build their vectors locally. Real face captures
(detection, alignment, matching accuracy) are covered only by the physical suite (`tests/physical/`).

Face detection (SCRFD), 112x112 alignment, MiniFASNetV2 PAD and SFace embeddings are exercised
through the mock backends above. Real-model evidence lives in
`crates/inference-ort/tests/pad_real_model_tests.rs` and `embedding_real_model_tests.rs`, which skip
cleanly when `/var/lib/soos/models` is absent.

## Presence Auto-Unlock Doubles (GitHub #323)
The presence worker (`soos_daemon::presence::worker::PresenceWorker`) is generic over its
logind access, display probe and account guard, so every contract test runs without D-Bus,
without a real lock screen and without reading `/etc` or `/run`
(`crates/daemon/tests/common/mod.rs`):
- `MockPresenceLogind`: implements `PresenceLogind` with a scripted `seat_sessions` snapshot,
  one-shot `session_state` replies, settable `lid_closed` / `unlock_session` results,
  never-resolving calls (`hang_*`, to prove the 500 ms call bound), per-call counters, the
  recorded `unlock_session` and `session_state` IDs, and hooks that shift the test clock or
  inject faults between the `Allow` and the unlock;
- `TestDisplay` (settable `DisplayState`) instead of `SysfsDisplayProbe`;
- `StaticAccountGuard` / `ScriptedAccountGuard` (per-call answers, blocking delays, call
  counter) instead of `SystemAccountGuard`, which is itself tested on tempdir trees
  (`faillock.conf`, `pam.d/`, byte-built `struct tally` files, `shadow`) with an injected
  wall clock;
- `SpyCamera` over `MockCameraManager` (counts `notify_activity` and captures, can stay not
  ready, re-stamps frames with the test clock) and `CountingExtractor` over the mock vision
  backends (counts inferences, runs a hook that registers PAM demand or panics);
- `PresenceWorker::tick()` with `with_clock_fn` (a `fn` pointer over `CLOCK_MONOTONIC` plus a
  static offset) drives grace, interval and backoff deterministically.
- `MockEyeStateEstimator` (`soos-inference-ort`, GitHub #680) stands in for the pending eye-state
  model of the double-blink intent burst: a constant value (open, closed, or a non-finite score
  to prove the burst fails closed), a wall-time timeline of open and closed phases from its first
  call (a double blink or a single blink keeps its shape whatever the frame rate), the same
  timeline on a manual clock moved only by `advance` (phase boundaries checked without real
  sleeps, so a slow runner cannot flake them), and an injected failure. `CountingExtractor::other_identity` switches the embedding to another identity in the
  middle of a burst (`presence_intent_tests.rs`).
The production `ZbusLogind` is exercised only on hardware (`tests/physical/`); its pure reply
mapping `session_state_from_properties` is tested with hand-built `zbus::OwnedVariant` maps.

## Remote Companion Doubles (GitHub #339)
`soos-remote` is generic over its logind access (`soos_remote::logind::SessionSource`) and
takes its Unix clock through `ServerState::with_unix_clock`, so the whole end-to-end suite
(`crates/remote/tests/server_tests.rs`) runs without D-Bus, without Tailscale and without a
real socket directory:
- `MockSource`: implements `SessionSource` with a settable `own_sessions` answer (snapshotted
  when a call starts, which models a slow read), settable `lock_session` and `unlock_session`
  results, `hold_next(n)` / `hold_lock_next(n)` / `hold_unlock_next(n)` gates that block the
  next calls until `release()` (to prove the 1500 ms snapshot and the 2000 ms lock- and
  unlock-flow deadlines), per-call counters and the recorded `lock_session` /
  `unlock_session` ids and uids; `Options { allow_unlock: true, .. }` starts the harness with
  the remote unlock enabled (ADR 2026-10-06);
- `TestClock`: the paused tokio clock plus a settable offset, injected as the `checked_unix_ms`
  source (R3-1), with `shift_ms(-3_600_000)` for the backward-clock test;
- `FrozenClock`: one live `spawn_blocking` task that inhibits tokio's auto-advance, so virtual
  time moves only through `tokio::time::advance` and the 5 s head timer, the 15 s keep-alive
  and the 30 min stream lifetime fire exactly when the test says;
- `LogCapture`: a `tracing_subscriber::fmt` writer at `TRACE` that proves no identity, `Host`,
  path, header value or session id is ever logged;
- the HTTP client is raw bytes over `tokio::net::UnixStream` against a listener bound in a
  `tempfile::TempDir`.
The production `ZbusSessionSource` is exercised only on the owner's host; its pure reply
mapping `session_props_from_properties` is tested with hand-built `zbus::OwnedVariant` maps,
and the socket helpers over `TempDir` (symlink, regular file and foreign-uid cases).

### Battery level doubles (ADR 2026-10-07 "Live Battery Level in `soos-remote`", GitHub #346)
`soos_power_supply::fake_sysfs` (`crates/power-supply/src/fake_sysfs.rs`, test-only feature
`fake-sysfs` enabled only from `[dev-dependencies]`, GitHub #671; re-exported by
`crates/remote/tests/common/battery.rs`) tests the battery level without the real `/sys`:
- **`FakeSysfs`**: a `tempfile::TempDir` standing for `/sys/class/power_supply` (one plain
  directory per supply, one file per attribute), with helpers for FIFOs, directory and symlink
  attributes, raw-byte entry names and an unreadable root; the production `SysfsBattery::new`
  reads it. `SysfsBattery::kernel()` is only constructed in tests, never read.
- **`ScriptedBattery`**: a `BatterySource` returning a settable view and counting calls, in four
  modes (immediate, delayed by a real-time duration, gated until a `GateRelease` guard drops, to
  model a hung driver, and panicking); `Tracked<S>` / `Probe` count started and finished reads
  so a test waits in real time for the blocking pool before it moves the paused clock.
- `battery_server_tests.rs` injects either through `ServerState::with_battery` and moves virtual
  time only with `tokio::time::advance`.

### Funnel and passkey doubles (ADR 2026-10-06 "Tailscale Funnel Access and In-House Passkey Authentication for `soos-remote`")
The Funnel path and the WebAuthn ceremonies are tested without Tailscale, without an iPhone and
without a platform authenticator. The shared harness moved to `crates/remote/tests/common/`
(`harness.rs`, `passkey.rs`) and is used by `server_tests.rs`, `auth_server_tests.rs` and
`auth_capacity_tests.rs`:
- **Fixture authenticator** (`passkey.rs`, `Authenticator`): P-256 keys derived from fixed seeds
  (`p256` dev-dependency, deterministic RFC 6979 signatures), `owner()` (synced, `BE|BS`,
  counter `0/0`) and `device(seed, id)` (device-bound, increasing counter); it builds CBOR
  `none` attestation objects and COSE keys (`ciborium`), client data JSON, authenticator data
  with any flag combination (`UP`, `UV`, `BE`, `BS`, `AT`, `ED`), DER signatures and their
  high-S complement (`s_complement`), and the registration / assertion JSON bodies. The verbatim
  WebAuthn L3 §16.2 vector is kept as a negative fixture (no UV). Store JSON and the
  enrollment-code line are written by hand, never by the code under test.
- **Funnel requests** (`harness.rs`, `Via::Funnel { ip, cookie }`): built byte for byte as
  `tailscaled` forwards them (`Host: localhost`, `X-Forwarded-Host`, `X-Forwarded-Proto: https`,
  `Tailscale-Funnel-Request: ?1`, one `X-Forwarded-For`, optional session cookie); `Via::Tailnet`
  carries the allowed `Tailscale-User-Login`. `Options::passkeys()` starts the server with `rp_id` set,
  `allow_unlock = true` and the owner's passkey stored, `Options::funnel()` adds
  `allow_funnel = true`.
- **Injected seams** on `ServerState`: `with_random(RandomSource)` (scripted or failing random
  source, to prove the `503` fail-closed path and to remember every issued challenge as a log
  needle), `with_credentials_path(PathBuf)` (a store in the test `TempDir`) and
  `with_file_owner_uid(u32)` (the uid that must own the store and code files, because the harness
  logind uid differs from the CI runner uid). The production wiring in `main.rs` calls only
  `with_credentials_path` (the resolved store path), never `with_random`, `with_file_owner_uid`
  or `with_unix_clock` (invariant `remote_passkey_contract::test_rmc_s22_production_wiring_has_no_test_hooks`).
- **Held connections** (`Held`): heads and partial bodies left open on the socket to fill the
  Funnel, anonymous and body-read capacity classes under the frozen clock.
Real-hardware evidence (Funnel reachability on 4G, registration, Face ID login and unlock on the
owner's iPhone) is matrix rows RMC40 and RMC42–RMC44, verified by the owner on 2026-10-06.

## Proximity Token Doubles (GitHub #682, ADR 2026-12-12 "BLE Proximity Token Foundation")

The BLE proximity token is tested without a phone, an adapter or BlueZ:

- **`soos-proximity` needs no double.** The crate is pure (`std` only, no I/O, no clock): the
  tests drive `ProximityMachine` with scripted `(monotonic ms, RSSI dBm)` samples, `tick`,
  `adapter_unavailable` and `adapter_ready` calls, and `proptest` generates noisy sample streams
  around the thresholds and arbitrary challenge bytes (`crates/proximity/tests/it`).
- **The time source is the caller's.** Every method takes the monotonic time in milliseconds, so a
  dwell, the absence timeout or a clock step back is a number in the test, never a sleep.
- **BlueZ adapter (`MockBluez`).** The daemon adapter sits behind the `BluezAdapter` trait
  (`soos_daemon::proximity`). The test double `MockBluez` (`crates/daemon/tests/it/proximity_tests.rs`)
  scripts, per call kind (`connect`, `start_discovery`, `device_rssi`), an RSSI reading, silence
  (`Ok(None)`), a `BluezError` (bus unavailable, adapter missing, powered off, malformed, call
  failure) or a call that never answers. The tests of a call past its deadline assert `Uncertain`
  with cause `AdapterUnavailable` within a few deadlines, never a hang. Nothing in a test talks to
  the real system bus; `ZbusBluez` is checked statically (pinned address, timeouts, PXY21).
- **Pairing store.** `PairingStore::new(dir)` takes a temporary directory; the tests plant
  symlinks, loose modes, directories in place of the record, oversized and malformed records.
- **Gate and walk-away lock (GitHub #683, `PhoneDouble`, `LockerDouble`).**
  `crates/daemon/tests/it/proximity_gate_tests.rs` drives the `ProximityRunner` with `PhoneDouble`,
  a steady-state `BluezAdapter` whose every call answers the current mode (phone seen at an RSSI,
  silent, a `BluezError`, or never answering), and `LockerDouble`, a counting `SessionLocker` that
  can fail or hang instead of calling logind `LockSession`. Time is the `now_ms` passed to
  `step`, so the 10 s away dwell, the 15 s absence timeout and the walk-away delay are numbers. The
  "ignore when Bluetooth is off or broken" path is asserted through the `HealthNotice` of each step
  (exactly one per change, the log line follows it), the status file through a temporary runtime
  directory, and the dispatcher and presence paths through a `ProximityGate` set by hand over the
  shared `SpyCamera` pipeline (zero wakes and captures on a refusal).
- **Tap unlock (GitHub #684, `PhoneGatt`, `Seat`).** `crates/daemon/tests/it/proximity_tap_unlock_tests.rs`
  drives `TapUnlockDriver::step` with `PhoneGatt`, a `TapTransport` double that records every
  challenge written and serves a scripted answer signed with a real P-256 `SigningKey`, and `Seat`, a
  `TapSessions` double that scripts the candidate session and records `UnlockSession` calls. The
  pure `TapUnlock` is tested with a scripted `SignatureVerifier` (`crates/proximity/tests/it/tap_tests.rs`);
  times are numbers passed to `step` / `verify`. The production `ZbusBluez` GATT calls are checked
  statically (bounded, PTU22) and on hardware only.
- **Tap unlock activity notice (GitHub #684, matrix PTN4–PTN11).** The daemon side
  (`crates/daemon/tests/it/tap_unlock_notice_tests.rs`) carries its own copies of `PhoneGatt` and
  `Seat`; this `Seat` scripts the result of `UnlockSession` and records what the `TapNoticeBoard`
  showed at the moment of the call, and the dispatcher is reached over a socket in a temporary
  directory with an injected monotonic clock for the quota. The companion side
  (`crates/remote/tests/it/tap_notice_tests.rs`) replaces the daemon by a fake on a socket in a
  temporary directory for the client, and by a scripted `TapNoticeSource` (which records the
  virtual time of every poll) for the service, on the paused clock and the Web Push transport spy
  of the existing harness. No Bluetooth, logind, daemon or network is involved.
- **Pairing (GitHub #682, `MockBluez` of the admin CLI, `ScriptedUi`).** `soos-admin proximity
  pair | unpair` drive the synchronous `soos_bluez_pairing::PairingBluez` seam.
  `crates/admin-cli/tests/it/proximity_pair_tests.rs` scripts each step (adapter check, scan, bond
  with a confirmation code, Just Works or a failure, identity address, public-key read, RSSI
  samples, bond removal) and records the calls, the timeouts and the removed bonds; `ScriptedUi`
  accepts or refuses the code and records what it was shown. The tests assert that every failure
  stores nothing and removes a bond `pair` created. The production `ZbusPairingBluez` (agent
  served by hand, pinned bus, timeouts) is checked statically (PXY39); bonding a real phone is
  hardware validation.

## Physical Security Key Doubles (GitHub #817, ADR 2026-12-12 "Physical Security Key Unlock (FIDO2) and Lock on Removal")

The physical key is tested without a security key, a USB port or `/sys`:

- **`soos-hwkey` needs no double.** The crate is pure (no I/O, clock or randomness): its tests
  sign assertions with a deterministic software P-256 key (`crates/hwkey/tests/it/support.rs`)
  exactly as a CTAP2 authenticator builds them, and pass time and random bytes explicitly.
- **`MockAuthenticator`** (`soos-hwkey-adapter`, feature `mock`, enabled only from
  `[dev-dependencies]`) implements the `Authenticator` seam: a PIN with a retry counter that
  blocks at zero, a touch that can be withheld (`Touch::Never`), a signature counter that can be
  rewound (a cloned key), flags that can be cleared (a key lying about UP or UV), unplugging,
  and the deadline. It produces the opaque `pinUvAuthParam` the PIN holder would compute, so the
  daemon side never sees a PIN.
- **sysfs** is a temporary directory shaped like `/sys/class/hidraw/hidrawN/device/report_descriptor`
  with real FIDO and keyboard descriptors (`crates/hwkey-adapter/tests/it/hidraw_tests.rs`).
- **The store file** lives in a temporary directory owned by the test user (the owner check uses
  the effective uid, root in production).
- **`SoftCtap` and `FakeHid`** (`crates/hwkey-adapter/tests/it/fake_key.rs`, ADR 2026-12-12
  "Physical Security Key Transport and Enrolment"): a software CTAP2 authenticator (getInfo,
  clientPIN protocols 1 and 2 with a real ECDH, makeCredential with a COSE key and `credProtect`,
  getAssertion signed with P-256) behind a scripted 64-byte report device that can answer INIT
  for another nonce first, send keepalives, stay silent, inject raw or foreign-channel reports and
  disappear mid-request. The transport, enrolment and the removal monitor run against it through
  the same `HidDevice` seam as `/dev/hidrawN`; a `socketpair` checks the poll-bounded file I/O.
- **The plain stick** (GitHub #817 PR 4, ADR 2026-12-18 "Physical Security Key Plain-Stick
  I/O") needs no device double: a temporary directory holds a fake `/dev/disk/by-uuid` link, a
  fake `/sys/class/block/<name>/dev` and a fake mountinfo that "mount" a real directory of the
  test file system with its real device numbers, so `StickLocator` and the `st_dev` check of
  `StickMount` run unchanged (`crates/hwkey-adapter/tests/it/stick_tests.rs`, the daemon's
  `StickFixture` in `hwkey_unlock_tests.rs`); a `dd` copy is a saved copy of the pad file.
  Only a real stick can confirm automounted FAT/exFAT behaviour and the unit's mount view.
- **The daemon runner** is tested with a scripted `RemovalStepper` and a counting
  `SessionLocker` (`crates/daemon/tests/it/hwkey_removal_tests.rs`): no system bus, no device.
- Only real hardware can confirm a YubiKey and a Pico 2 with pico-fido end to end (HWK17): INIT,
  keepalive and cancel timing, PIN protocols against real firmware, `credProtect`, the sysfs
  identity on hotplug, the hidraw sandbox drop-in and the logind lock.

## Sonar Audio Helper Doubles (GitHub #819 PR 2, ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing")

The sonar helper is tested without a speaker, a microphone or a sound server; no test plays or
records audio:

- **`soos-sonar` needs no double.** The DSP is pure; its own tests render synthetic echoes
  (`crates/sonar/tests/it/sim.rs`).
- **`ScriptedRunner`** (`soos-sonar-helper`, feature `mock-audio`, enabled only from
  `[dev-dependencies]`) implements the `QueryRunner` seam: it answers the four read-only `pactl`
  queries of the internal-speaker rule from recorded C-locale texts (built-in speaker and
  microphone, UCM `[Out] Speaker` / `[In] Mic1`, headphones, HDMI, Bluetooth, USB, a monitor
  source, a headset microphone) and records every call, so the tests prove that nothing but
  those queries runs.
- **`MockAudio` and `MockRoom`** implement the `AudioBackend` seam: a scripted route sequence
  and a simulated room per run (a playback-to-capture latency, the direct path, reflectors, a
  person, uniform noise, changes at a given sample such as a muted output) built from the very
  ping period the helper would play. They record every run (with or without emission), the
  samples read against the run budget, and the pauses, so the tests show that a refused route
  plays nothing, that an output change stops the run at once, and that every run is bounded.
- **`MemoryStore`** (GitHub #819 PR 4, feature `mock-audio`) implements the `BaselineStore` seam
  in memory: what `--calibrate` saved, how many saves, an optional save error;
  `MemoryStore::calibrated()` holds a baseline calibrated on the mock route in an empty
  simulated room. The real `FileStore` is tested on temporary directories (0600 file, 0700
  directory, links, group bits, another owner, the size bound).
- **The process layer** (`tools.rs`) is tested with harmless coreutils programs (`env`,
  `printf`, `false`, `sleep`, `head`, `true`): the cleared environment, the output bound, the
  deadline, end of stream and the reaping of both children; never an audio tool.
- Only real laptops can confirm the band response, `pw-cat --properties` (`node.dont-fallback`
  included) and the `pactl` port names of each driver (matrix SAH20, GitHub #819 PR 5).
- **Mock sonar of the daemon (GitHub #819 PR 3).** The daemon's hybrid tests need no helper:
  they write verdicts with a chosen receive time straight into the shared `SonarBoard` that the
  presence worker reads (`crates/daemon/tests/it/presence_sonar_tests.rs`), next to the mock
  camera and `MockPresenceLogind`; the socket intake tests send real 13-byte frames on a test
  socket (`sonar_intake_tests.rs`), and the helper's link tests use a `UnixListener` in a
  temporary directory (`crates/sonar-helper/tests/it/link_tests.rs`). The pure scheduler is
  tested alone (`crates/presence-core/tests/it/sonar_scheduler_tests.rs`).

## Eye-State Model Download Doubles (GitHub #881, ADR 2026-12-19 "Eye-State Model for the Double-Blink Intent Signal", amendment "Setup download")

No test downloads the MediaPipe bundle or reaches the network.

- **Real `download_models.sh` on `file://` fixtures.** `--optional-only` is exercised with a
  generated optional models file whose sources are local files: the right bytes, wrong bytes
  of the same size, a wrong size, unknown and malformed ids
  (`tests/invariants/src/eye_model_setup_contract.rs`, EMD1).
- **Fake downloader of the setup harness.** `tests/invariants/src/setup_contract.rs`
  (`STUB_MODELS_SH`) stands for `download_models.sh`: `--optional-only` writes a fake bundle or,
  with `STUB_EYE_DL_RC`, prints the checksum mismatch and leaves no file; `--check-only` fails
  while a checked manifest attests the model without its file, or with `STUB_EYE_CHECK_RC`
  (EMD2–EMD6). The pin check itself is the real script's (EMD1).
- **The real bundle** is checked once by hand against its pin from a copy downloaded earlier,
  never by the test suite (walkthrough 456).
