# soos — Shared Project Facts for Agent Skills

Single reference consumed by every skill under `.agents/skills/`. It records facts that
drifted in the past (see walkthroughs cited in brackets) so that agents stop re-deriving
them from stale prose.

**Precedence rule**: when prose (`AGENTS.md`, `AI/ARCHITECTURE.md`, a walkthrough) and code
disagree, the **code constant is the current truth** and the prose is drift. Do not silently
"fix" the code to match stale prose — report the drift in your deliverable and propose an
ADR entry in `AI/DECISIONS.md`. Re-check every value below with the listed `grep` before relying on it.

---

## 1. Workspace Map

| Crate dir | Package | Kind | `unsafe` policy |
|---|---|---|---|
| `crates/protocol` | `soos-protocol` | lib | `#![forbid(unsafe_code)]` |
| `crates/policy` | `soos-policy` | lib, zero I/O, clockless | `#![forbid(unsafe_code)]` |
| `crates/frame` | `soos-frame` | lib, pure `Frame`/`PixelFormat`/`SensorType` (re-exported by `soos-camera-v4l`; GitHub #367) | `#![forbid(unsafe_code)]` |
| `crates/vision` | `soos-vision` | lib (depends on `soos-frame`, never on `soos-camera-v4l`) | `#![forbid(unsafe_code)]` |
| `crates/intent` | `soos-intent` | lib, `std` only (no dependency, no I/O, no clock, no logging): deliberate eye-gesture state machine of the opt-in presence intent signal and the `presence_intent` value parser; only `soos-daemon` may depend on it (ADR 2026-12-12, GitHub #680) | `#![forbid(unsafe_code)]` |
| `crates/sonar` | `soos-sonar` | lib, `std` only (no dependency, no audio, file or network I/O, no clock, no logging): DSP of the experimental opt-in ultrasonic sonar presence sensing (chirp, matched-filter echo profile, empty-room calibration with an SNR gate, presence verdict, approach / leave trend); only `soos-sonar-helper` depends on it; its verdicts never unlock (ADR 2026-12-19, GitHub #819) | `#![forbid(unsafe_code)]` |
| `crates/sonar-helper` | `soos-sonar-helper` | lib + bin `soos-sonar-helper`: user-level audio helper of the experimental sonar (GitHub #819 PR 2): internal-speaker rule from read-only `pactl` queries, chirp playback and capture through fixed-path `pw-cat` only, pinned to its target with no reconnect and no fallback (never `pacat`, never `PATH`, cleared environment, deadlines, children reaped with their run), self-test and calibration over `soos-sonar`, wiped in-memory buffers, no audio on disk or in logs, the 8-byte verdict message of PR 3; `mock-audio` test seam; user unit shipped disabled, off by default | `#![forbid(unsafe_code)]` |
| `crates/inference-ort` | `soos-inference-ort` | lib (ORT CPU) | `#![forbid(unsafe_code)]` |
| `crates/biometric-store` | `soos-biometric-store` | lib | `#![forbid(unsafe_code)]` |
| `crates/evidence-store` | `soos-evidence-store` | lib, zero network | `#![forbid(unsafe_code)]` |
| `crates/enrollment-cli` | `soos-enrollment-cli` (`soos-enroll`) | lib + bin | `#![forbid(unsafe_code)]` |
| `crates/admin-cli` | `soos-admin-cli` (`soos-admin`) | lib + bin | `#![forbid(unsafe_code)]` |
| `crates/gui` | `soos-gui` | lib + bin `soos` (eframe/glow; `soos-gui` is a deprecated alias link, GitHub #832) | `#![forbid(unsafe_code)]` |
| `crates/brand-reveal` | `soos-brand-reveal` | lib, `std` only (no dependency, no I/O, no clock): timeline and geometry of the `soos-gui` start-up brand reveal V17; only `soos-gui` depends on it (ADR 2026-12-07, GitHub #709) | `#![forbid(unsafe_code)]` |
| `crates/remote` | `soos-remote` | lib + bin (current-thread Tokio, user-level, Unix socket only, zbus, in-house WebAuthn on RustCrypto `p256`; optional Tailscale Funnel; no other crate depends on it; its soos dependencies are `soos-protocol`, for the opt-in live camera view through the daemon preview channel, with its pure-Rust `jpeg-encoder` path now in `soos-preview-jpeg` (ADR 2026-10-07, GitHub #345; RMC-S4 migrated), `soos-push-protocol`, `soos-ring` (the find-my-PC ring, ADR 2026-12-03, GitHub #678) `soos-intruder` (the intruder alarm, ADR 2026-12-10, GitHub #743) `soos-web-crypto` (its web cryptography, extracted by GitHub #671), `soos-preview-jpeg` (its live-view JPEG path, extracted by GitHub #671), `soos-companion-http` (its HTTP/1.1 framing, extracted by GitHub #671), `soos-power-supply` (its battery reader, extracted by GitHub #671) `soos-companion-state` (its owner-checked state files, extracted by GitHub #671) `soos-password-alerts` (its failed-password alert parser and history, extracted by GitHub #671) `soos-push-core` (its Tokio-free Web Push domain, extracted by GitHub #671) and `soos-companion-credentials` (its passkey store, passkey-set watch, enrolment code file and web sessions, extracted by GitHub #671). GitHub #339) | `#![forbid(unsafe_code)]` |
| `crates/web-crypto` | `soos-web-crypto` | lib, leaf business crate extracted from `soos-remote` (PR 1 of the split, ADR 2026-12-12, GitHub #671; `Docs/WEB_CRYPTO_CRATE.md`): WebAuthn ES256 verification (`webauthn`), Web Push VAPID and RFC 8291 encryption (`webpush`), the CSPRNG seam (`random`, `getrandom::fill` only) and their 13 constants; no Tokio, no I/O besides `getrandom`, no logging; its only soos dependency is `soos-push-protocol`; test-only feature `soft-authenticator` (software passkeys) enabled only from `[dev-dependencies]`; only `soos-remote` depends on it | `#![forbid(unsafe_code)]` |
| `crates/preview-jpeg` | `soos-preview-jpeg` | lib, leaf business crate extracted from `soos-remote` (PR 2 of the split, ADR 2026-12-12 "Extraction of `soos-preview-jpeg`", GitHub #671; `Docs/PREVIEW_JPEG_CRATE.md`): the JPEG path of the live camera view (`camera_jpeg`: Grey/YUYV/RGB24 validation, conversion, 2x2 downscale, bounded zeroized sink, baseline encoding), `CameraWidth` and its 7 constants; no Tokio, no I/O, no logging, no decoder; its only soos dependency is `soos-protocol`; the only production manifest naming `jpeg-encoder` (`soos-daemon` keeps a test-only dev-dependency on it, RSH16); only `soos-remote` depends on it | `#![forbid(unsafe_code)]` |
| `crates/companion-http` | `soos-companion-http` | lib, leaf business crate extracted from `soos-remote` (PR 3 of the split, ADR 2026-12-12, GitHub #671; `Docs/COMPANION_HTTP_CRATE.md`): the bounded HTTP/1.1 request-head parser on `httparse`, the passkey body reader, the response, SSE and camera-stream encoders with the mandatory headers (`http`), and their 10 constants; Tokio for I/O traits, the Unix stream and deadlines only (never `process`), no logging, no soos dependency; only `soos-remote` depends on it | `#![forbid(unsafe_code)]` |
| `crates/power-supply` | `soos-power-supply` | lib, leaf business crate extracted from `soos-remote` (PR 4 of the split, ADR 2026-12-12, GitHub #671; `Docs/POWER_SUPPLY_CRATE.md`): the bounded read-only reader of `/sys/class/power_supply` and the single-flight battery runtime (`battery`) and their 8 constants; Tokio for timers and the blocking pool only, `nix`, `serde`; no logging, no write, no soos dependency; test-only feature `fake-sysfs` (fake class directory, scripted sources) enabled only from `[dev-dependencies]`; only `soos-remote` depends on it | `#![forbid(unsafe_code)]` |
| `crates/companion-state` | `soos-companion-state` | lib, leaf business crate extracted from `soos-remote` (PR 8 of the split, owner answer Q3, ADR 2026-12-12 "Extraction of `soos-companion-state`", GitHub #671; `Docs/COMPANION_STATE_CRATE.md`): the owner-checked state-file primitives (`read_owned_file*`, `check_parent_dir`, `write_atomic`, `try_lock_file`, `StoreLock`, `FileStamp`, `StateFileError`) and the `UnixClock`/`BoxFuture` aliases; closed public API pinned by SPL13; `nix` and `thiserror` only, no Tokio, no logging, no soos dependency; only `soos-remote` depends on it | `#![forbid(unsafe_code)]` |
| `crates/password-alerts` | `soos-password-alerts` | lib, leaf business crate extracted from `soos-remote` (PR 9 of the split, ADR 2026-12-12 "Extraction of `soos-password-alerts` From `soos-remote`", GitHub #671; `Docs/PASSWORD_ALERTS_CRATE.md`): the bounded system-journal parser and classifier, the follower seam, the bounded line reader, the attempt correlator, the bounded alert history and the acknowledgement file; closed top-level API pinned by SPL14; Tokio for `AsyncRead` only (no `process`), no logging; depends on `soos-companion-state` and the CSPRNG seam of `soos-web-crypto`; only `soos-remote` depends on it (the `journalctl` adapter, the alerts runtime and the follower stay there) | `#![forbid(unsafe_code)]` |
| `crates/push-core` | `soos-push-core` | lib, leaf business crate extracted from `soos-remote` (ADR 2026-12-12 "Extraction of `soos-push-core` From `soos-remote`", GitHub #671; `Docs/PUSH_CORE_CRATE.md`): the `0600` push subscription store, the coalescing scheduler, the Declarative Web Push payloads, the activity, alarm and back-online notices, the transport seam and the `GET /api/push` view types; closed top-level API pinned by SPL20; no Tokio, no logging; depends on `soos-companion-state`, `soos-password-alerts`, `soos-push-protocol` and `soos-web-crypto`; only `soos-remote` depends on it (the Unix-socket transport, the runtime and the dispatcher stay there) | `#![forbid(unsafe_code)]` |
| `crates/companion-credentials` | `soos-companion-credentials` | lib, leaf business crate extracted from `soos-remote` (ADR 2026-12-17 "Extraction of `soos-companion-credentials` From `soos-remote`", GitHub #671; `Docs/COMPANION_CREDENTIALS_CRATE.md`): the `0600` passkey credential store file and its cache (`credentials`), the passkey-set baseline watch (`passkey_watch`), the one-time enrolment code file (`enroll`) and the Funnel web sessions (`websession`), with their 16 constants; pinned by SPL22; tokio for the monotonic `Instant` only, no logging, no socket; depends on `soos-companion-state` and `soos-web-crypto`, plus `p256` and `sha2` that left `soos-remote` with it; only `soos-remote` depends on it (the passkey ceremonies, `auth`, `challenge` and the server stay there) | `#![forbid(unsafe_code)]` |
| `crates/ring` | `soos-ring` | lib, leaf crate (no Tokio, no network, no soos dependency; `thiserror`, `serde`, `serde_json`, `tracing` only): ring request bounds, generated siren tone, output routing, bounded spawn of `wpctl`/`pw-cat`/`pw-dump`/`pactl`/`pacat` from fixed absolute root-owned candidates, restore file, supervisor thread that owns the restore guarantee; feature `mock-audio` is test-only; only `soos-remote` depends on it (ADR 2026-12-03, GitHub #678) | `#![forbid(unsafe_code)]` |
| `crates/intruder` | `soos-intruder` | lib, leaf crate (no Tokio, no soos dependency; `serde`, `serde_json`, `thiserror`, `libc` flag constants only): intruder alarm `Threshold`, pure `IntruderMachine`, armed-state file `remote-intruder-alarm.json` codec (bounded `O_NOFOLLOW`/`O_NONBLOCK` read, atomic 0600 write), the phone-set threshold file `remote-intruder-threshold.json` codec and its precedence rule (GitHub #839), strobe timing; only `soos-remote`, `soos-gui` and `soos-lights` depend on it (ADR 2026-12-10, GitHub #743; `Docs/INTRUDER_CRATE.md`) | `#![forbid(unsafe_code)]` |
| `crates/lights` | `soos-lights` | lib + bin (user service, blocking, no Tokio; dependencies exactly `soos-intruder`, `serde`, `serde_json`, `thiserror`, `signal-hook`, `sha2`, `nix`, `libc`, `toml`, `soos-kbd-backlight`, all workspace): intruder alarm lights through the local OpenRGB SDK server (loopback only, listener-owner check over `/proc/net/tcp` and `tcp6`, protocol 3..=4, never `SAVEMODE`), strobe drivers from `soos_intruder::strobe::steps`, 0600 restore record `soos-lights-restore.json`, optional `lights.toml` overrides by `id_stable`; nothing depends on it (ADR 2026-12-12, GitHub #743; `Docs/LIGHTS_CRATE.md`); since Part 5 also the UPower keyboard backlight fallback with the durable 0600 record `lights-kbd.json` | `#![forbid(unsafe_code)]` |
| `crates/kbd-backlight` | `soos-kbd-backlight` | lib (blocking, no Tokio; dependencies exactly `thiserror` and `nix`, workspace; feature `fake-bus` dev-only): minimal D-Bus client (SASL `EXTERNAL`, five calls, `NO_AUTO_START`) on the pinned `/run/dbus/system_bus_socket`, bounded connect (`SO_SNDTIMEO`), absolute deadlines, unsolicited messages streamed without allocation, the `KbdBus` seam and a scripted fake bus; only `soos-lights` depends on it (ADR 2026-12-13, GitHub #743 Part 5; `Docs/KBD_BACKLIGHT_CRATE.md`) | `#![forbid(unsafe_code)]` |
| `crates/proximity` | `soos-proximity` | lib, `std` only (no dependency, no I/O, no clock, no logging): BLE proximity token logic of the epic #681 — bounded `PairedDevice` (address and key redacted in `Debug`), `RssiFilter` moving median, `ProximityMachine` `Near`/`Uncertain`/`Away` with hysteresis, dwell and absence timeout, `ProximityChallenge` wire format of #684, the gate decision `decide`, the `WalkAwayTimer` and the runtime status codec of #683, the per-phone `calibrate` and the v2 pairing record and phone-contract UUIDs of the pairing; only `soos-daemon` and `soos-admin-cli` depend on it and `soos-pam` never may (ADR 2026-12-12, GitHub #682, #683; `Docs/PROXIMITY_CRATE.md`) | `#![forbid(unsafe_code)]` |
| `crates/hwkey` | `soos-hwkey` | lib, pure (dependencies `p256`, `sha2`, `subtle` only; no I/O, clock, randomness or logging): physical security key logic of GitHub #817 — credential store rules and canonical codec, single-use challenges, FIDO2 ES256 assertion verification (touch and PIN required, counter checked), plain-stick rotating pad with clone detection, mode decision (off = face-only verdict, plain stick never alone), lock-on-removal watch; consumers `soos-hwkey-adapter` and `soos-admin-cli`, never `soos-pam` (ADR 2026-12-12 "Physical Security Key Unlock (FIDO2) and Lock on Removal"; `Docs/HWKEY_CRATE.md`) | `#![forbid(unsafe_code)]` |
| `crates/ctap-pin` | `soos-ctap-pin` | lib, pure (dependencies `p256`, `sha2`, `hmac`, `aes`, `zeroize` only; no I/O, clock, randomness or logging): the platform side of the CTAP2 PIN/UV auth protocols 1 and 2 — PIN bounds, P-256 ECDH, HKDF/HMAC-SHA-256, AES-256-CBC without padding, `pinHashEnc` and `pinUvAuthParam` of the PIN blind relay, every secret zeroized; consumers `soos-hwkey-adapter` (admin enrolment) and `soos-pam` (the relay of GitHub #817 PR 3), the only key crate `pam_soos.so` may link (ADR 2026-12-12 "Physical Security Key PIN Blind Relay and Unlock Modes"; `Docs/CTAP_PIN_CRATE.md`) | `#![forbid(unsafe_code)]` |
| `crates/hwkey-adapter` | `soos-hwkey-adapter` | lib (pure Rust, no libfido2, no FFI, no logging): `Authenticator` seam and the test-only `MockAuthenticator` (feature `mock`), CTAPHID framing and the poll-bounded hidraw transport, CTAP2 CBOR (`ciborium`), PIN/UV auth protocols 1 and 2, enrolment, FIDO hidraw discovery through sysfs with a stable device identity, the removal monitor, root-only `0600` credential store file under a bounded `flock`; consumers `soos-admin-cli` (`key enroll \| list \| revoke \| purge`) and `soos-daemon` (lock on removal only, `[hwkey] lock_on_removal`), never `soos-pam` (GitHub #817; `Docs/HWKEY_ADAPTER_CRATE.md`) | `#![forbid(unsafe_code)]` |
| `crates/bluez-pairing` | `soos-bluez-pairing` | lib: BlueZ bonding client of `soos-admin proximity pair | unpair` — the synchronous `PairingBluez` seam and `ZbusPairingBluez` (pinned system bus, every call bounded, one-shot `DisplayYesNo` agent served by hand with a sender check, GATT read, RSSI sampling, bond removal); only `soos-admin-cli` depends on it (ADR 2026-12-12 "Proximity Pairing, Calibration and the Phone Contract", GitHub #682; `Docs/BLUEZ_PAIRING_CRATE.md`) | `#![forbid(unsafe_code)]` |
| `crates/push-protocol` | `soos-push-protocol` | lib (pure Web Push wire contract shared by `soos-remote` and the sender: endpoint allowlist, public-address predicate, bounded frames, status classification; no I/O, no network crate) | `#![forbid(unsafe_code)]` |
| `crates/push-sender` | `soos-push-sender` | lib + bin (optional sandboxed system service `soos-push-sender@<uid>`, DynamicUser, socket-activated, ADR 2026-10-23; the user unit remains a root-free alternative; the only network-capable part of the companion: one outbound HTTPS Web Push request per framed Unix-socket request, `ureq` + rustls/ring, holds no key; ADR 2026-10-06) | `#![forbid(unsafe_code)]` |
| `crates/lockstatus` | `soos-lockstatus` | lib + bin (user-level lock-screen scan-state bridge: bounded blocking `LockState` client, one request per connection, per-user `flock` + 250 ms cache in `$XDG_RUNTIME_DIR/soos-lockstatus.lock`, `--once` for hyprlock, `--watch` JSON; reads the intruder alarm signal (`--watch --alarm`, `--alarm-frame`, plus the `--alarm-svg` set-up frames; GitHub #743); `--watch --eyes` adds the lock-screen eyes setting (GitHub #840); ADR 2026-10-15, GitHub #401) | `#![forbid(unsafe_code)]` |
| `crates/lock-eyes` | `soos-lock-eyes` | lib (the opt-in setting of the lock-screen eyes companion: `lock-eyes.toml` codec, owner-checked bounded read, `SettingWatcher`, atomic write under `<path>.lock` through `soos-companion-state`; ADR 2026-12-14, GitHub #840) | `#![forbid(unsafe_code)]` |
| `crates/lock-widget` | `soos-lock-widget` | lib + bin (swaylock-plugin wlr-layer-shell background: `smithay-client-toolkit` 0.20 `calloop` only, no seat, CPU rasterizer; ADR 2026-10-15, GitHub #401) | `#![forbid(unsafe_code)]` |
| `crates/setup-tui` | `soos-setup-tui` (`soos-setup`) | lib + bin (setup wizard engine of GitHub #707: strict answers file, decision and step catalogues, retry/skip/abort flow, and the full-screen wizard (`wizard`, `ui`, `progress`); the binary drives `scripts/setup.sh` without a shell and never as root; `serde`, `toml`, `thiserror`, plus `ratatui` and `signal-hook` for the full screen; no crate depends on it; ADR 2026-12-12) | `#![forbid(unsafe_code)]` |
| `crates/cli` | `soos-cli` (`soos-cli`) | lib + bin (terminal entry point of GitHub #832 PR 2: small ratatui menu and the `admin`/`enroll` subcommands, which `exec` the sibling `soos-admin`/`soos-enroll` of `/proc/self/exe` with the arguments unchanged; depends on `ratatui` and `signal-hook` only, no soos crate) | `#![forbid(unsafe_code)]` |
| `crates/pam` | `soos-pam` → `libpam_soos.so` | cdylib + rlib | adapter: `unsafe` allowed, `// SAFETY:` mandatory |
| `crates/camera-v4l` | `soos-camera-v4l` | lib, `mock-camera` feature | adapter: `unsafe` allowed, `// SAFETY:` mandatory |
| `crates/daemon` | `soos-daemon` | lib + bin (Tokio) | `main.rs` forbids; `lib.rs` only denies undocumented unsafe (`mlock.rs`) |
| `crates/admission` | `soos-admission` | lib, Tokio-free business crate extracted from `soos-daemon` (PR 5 of the split, ADR 2026-12-12 "Extraction of `soos-admission` From `soos-daemon`", GitHub #671; `Docs/ADMISSION_CRATE.md`): `session_policy`, `session`, `peer_origin`, `subordinate_ids`, `limits`, `event_gate`, `preview_peer`, `log_throttle`, the `PeerCredentials` type and `AdmissionConfigError` (mapped by the daemon to `DaemonError::Config` with the same message); depends on `soos-policy`, `soos-protocol`, `libc`, `tracing`, `thiserror` only; the daemon re-exports every module at its former path; only `soos-daemon` depends on it | `#![forbid(unsafe_code)]` |
| `crates/presence-core` | `soos-presence-core` | lib, Tokio-free business crate extracted from `soos-daemon` (PR 10 of the split, ADR 2026-12-12 "Extraction of `soos-presence-core` From `soos-daemon`", GitHub #671; `Docs/PRESENCE_CORE_CRATE.md`): `account`, `config`, `display`, `period`, `tracker`, the presence constants, the logind session types (`session_state`), `SkipReason`, the clock reading and `PresenceError` (mapped by the daemon to the same `DaemonError` variant and message); depends on `soos-admission`, `soos-policy`, `nix`, `libc`, `zeroize`, `thiserror` only; the daemon re-exports every module and constant at its former path; only `soos-daemon` depends on it | `#![forbid(unsafe_code)]` |
| `tests/invariants` | `soos-invariants` | static repo checks | — |
| `tests/fixtures` | `soos-test-fixtures` | dev-only fixture lib (`[lib] path = "mod.rs"`), never a normal dependency [129] | — |

- The authoritative forbid list is `test_business_crates_forbid_unsafe_code` in
  `tests/invariants/src/lib.rs` (42 crates, `remote` included since GitHub #339, `push-protocol` and `push-sender` since the Web Push ADR of 2026-10-06, `frame` since GitHub #367, `lockstatus` and `lock-widget` since GitHub #401, `ring` since GitHub #678, `brand-reveal` since GitHub #709, `intruder` since GitHub #743, `web-crypto` since GitHub #671, `proximity` since GitHub #682, `hwkey`, `hwkey-adapter` and `ctap-pin` since GitHub #817, `bluez-pairing` since GitHub #682, `setup-tui` since GitHub #707, `cli` since GitHub #832, `preview-jpeg` since GitHub #671, `companion-http` since GitHub #671, `intent` since GitHub #680, `power-supply` since GitHub #671, `admission` since GitHub #671, `companion-state` since GitHub #671, `password-alerts` since GitHub #671, `presence-core` since GitHub #671, `push-core` since GitHub #671, `companion-credentials` since GitHub #671, `lights` since GitHub #743, `locate` since GitHub #679, `kbd-backlight` since GitHub #743 Part 5, `lock-eyes` since GitHub #840, `sonar` since GitHub #819 and `sonar-helper` since its PR 2). `AGENTS.md` lists only 3 — that is a minimum, not the full set.
- Workspace-wide lints live in root `Cargo.toml` (`[workspace.lints]`); every crate declares
  `[lints] workspace = true` and `publish.workspace = true` (required by `deny.toml` private-crate exemption).
- Portable set shared with the macOS crates `crates/macos-*` of this repository (ADR 2026-10-13, superseded in
  part by ADR 2026-12-01 "macOS Port in This Repository", `Docs/MACOS_PORT.md`; isolation rules MSR1–MSR4): `soos-frame`,
  `soos-protocol`, `soos-policy`, `soos-push-protocol`, `soos-inference-ort`, `soos-vision`, `soos-biometric-store`.
  `portable_crates_contract::test_portable_crates_have_no_linux_only_dependencies` forbids v4l, Linux-PAM, zbus,
  Tokio, desktop stacks and the Linux-only workspace crates in their graphs; the non-required CI job
  `portable-macos` and `system-onnxruntime` (GitHub #375) are the advisory checks of `scripts/pr_loop.sh`
  (`scripts/pr_checks_gate.sh`); `system-onnxruntime` is required on push to `main` through `ci-success-main`.
- `cargo -p` takes the **package** name (`-p soos-pam`, never `-p pam`) [11].

## 2. Security & Latency Constants (verify: `grep -rn "pub const" crates/*/src`)

| Constant | Location | Value (2026-09-29) |
|---|---|---|
| `MAX_MESSAGE_SIZE` | `crates/protocol/src/types.rs` | 4096 bytes |
| `MAX_PREVIEW_MESSAGE_SIZE` | `crates/protocol/src/types.rs` | 2 MiB (preview frames only) |
| `MAX_SERVICE_LEN` | `crates/protocol/src/types.rs` | 64 bytes |
| `DEFAULT_TIMEOUT_MS` / `MIN_` / `MAX_` | `crates/pam/src/config.rs` | 1000 / 10 / 5000 ms (`timeout_ms=` is clamped) |
| `EVENT_TIMEOUT_MS` | `crates/pam/src/ipc.rs` | 20 ms (password-failed event) |
| `MAX_RESPONSE_FUTURE_SKEW_NS` | `crates/protocol/src/types.rs` (re-exported by `crates/pam/src/ipc.rs`) | 10 ms (tolerated lead of `Response::issued_monotonic_ns`; the PAM client enforces the response expiry, test daemons must stamp from CLOCK_MONOTONIC [148]) |
| `RESPONSE_VALIDITY_NS` | `crates/daemon/src/dispatcher.rs` | 2 s (`expires = issued + 2 s`) |
| `DECISION_BUDGET_MS` | `crates/daemon/src/pipeline.rs` | 900 ms |
| `MAX_FRAME_AGE_NS` | `crates/daemon/src/pipeline.rs` | 150 ms |
| `FRAME_POLL_INTERVAL_MS` | `crates/daemon/src/pipeline.rs` | 10 ms (consensus loop poll) |
| `MAX_CONCURRENT_INFERENCES` | `crates/daemon/src/inference.rs` | 1 (blocking-pool inference slots) |
| `RESPONSE_WRITE_MARGIN_MS` | `crates/daemon/src/inference.rs` | 50 ms (reserved before client and outer deadlines) |
| `DEFAULT_INFERENCE_ESTIMATE_MS` / `MAX_INFERENCE_ESTIMATE_MS` | `crates/daemon/src/inference.rs` | 80 / 1000 ms (initial / upper bound of the EMA admission estimate) |
| `WARMUP_PASSES` | `crates/daemon/src/inference.rs` | 2 (start-up warm-up passes; the estimate is seeded with the last one) |
| `DEFAULT_DAILY_CAP_TOTAL` | `crates/evidence-store/src/config.rs` | 100 evidence snapshots per day across all UIDs (`[pipeline.evidence] daily_cap_total`) |
| `DEFAULT_PAD_CONSENSUS_REQUIRED` / `_WINDOW` / `MAX_PAD_CONSENSUS_WINDOW` | `crates/policy/src/pad_consensus.rs` | 3 / 5 / 32 captures (Allow needs 3 consecutive; any spoof vetoes the request) |
| `RateLimitConfig::DEFAULT_MAX_ATTEMPTS` / `DEFAULT_WINDOW_DURATION_NS` | `crates/policy/src/rate_limit.rs` | 40 attempts / 60 s per UID, shared by every face request (`sudo` included) and presence scans (was 5 before GitHub #323 [175]) |
| `PRESENCE_RESERVED_ATTEMPTS` | `crates/presence-core/src/lib.rs` | 5 (presence never consumes the last 5 attempts of a window) |
| `[presence]` `scan_interval_ms` / `lock_grace_ms` | `crates/presence-core/src/config.rs` | 2000 / 3000 ms (each `1000..=60000`); presence auto-unlock is enabled by default [175] |
| `GDM_PAM_LINE` | `crates/admin-cli/src/gdm.rs` | `auth  [success=done default=ignore]  pam_soos.so timeout_ms=2500`, inside a managed block after every pre-credential gate [98]; omitted (and an existing block removed) when the delegated stack already reaches a primary `pam_soos.so` rule, GitHub #331; refused when the password path runs an enforcing auth rule after the anchor (`soos-admin pam check` reports the same skip per service), GitHub #574 |
| Debian primary soos control | `packaging/pam/debian/soos` (`Auth:`, `Auth-Initial:`) | `[success=end default=ignore]  pam_soos.so`, the symbolic end-of-profile marker `pam-auth-update` rewrites into a numeric jump onto the generated success block, so the face and password paths land on the same rule (ADR 2026-12-02 "The Debian Face Rule Jumps Onto the Generated Success Block", GitHub #574); `GDM_PAM_LINE` above and Fedora's `custom/soos` stay `done` |
| `ROOT_CONNECTIONS_PER_INVOKER` | `crates/admission/src/limits.rs` | `2`, not configurable: concurrent connections one unprivileged invoker may hold through setuid-root PAM hosts (real UID != 0, euid 0), resolved by `crates/admission/src/peer_origin.rs::classify_root_peer_origin` from a bounded `/proc/<pid>/status` read; a genuine root peer (real UID 0) or an unresolvable origin stays uncapped up to the global capacity (fail open, GitHub #558 `PAM-01`) |
| `MAX_PAM_STACK_READS` | `crates/admin-cli/src/pam_stack.rs` | 32 stack files opened per `gdm enable` / `gdm status` analysis (on top of `MAX_PAM_INCLUDE_DEPTH` = 4; the 33rd open refuses), GitHub #333 |
| `PRESENCE_WAKE_SETTLE_MS` | `crates/presence-core/src/lib.rs` | 1000 ms (presence-only settle; bound keyed on the scan wake and the camera stream start, GitHub #329/#331) |
| `SYSTEMCTL_SHOW_TIMEOUT_MS` | `crates/admin-cli/src/status.rs` | 1000 ms (`soos-admin status` kills and reaps a slow `systemctl show`, fields `unknown`) |
| admin-cli `DEFAULT_TIMEOUT_MS` | `crates/admin-cli/src/args.rs` | 250 ms |
| Match / PAD thresholds | `crates/vision/src/pipeline.rs`, policy | 0.50 / 0.85 (match default 0.50 since the SFace switch, GitHub #278 [162]; floor `MIN_MATCH_THRESHOLD` 0.40) |
| `DEFAULT_MINIFASNET_LIVE_CLASS_INDEX` | `crates/inference-ort/src/pad.rs` | 1 |
| network lock (`soos-admin network-lock`) | `crates/admin-cli/src/network_lock.rs` | ADR 2026-10-13 "Opt-In polkit Wi-Fi Lock and `soos-admin network-lock`" (GitHub #365): `NETWORK_LOCK_ACTION_IDS` (5 NetworkManager ids, rule `packaging/polkit/49-soos-network-lock.rules`, `AUTH_ADMIN` only), rfkill rule `packaging/udev/72-soos-network-lock-rfkill.rules` (opt-in `--rfkill`), both embedded with `include_str!`; `MAX_RULE_FILE_BYTES` 16 384, `MAX_PROC_ENTRIES` 65 536, `MAX_COMM_BYTES` 64, `MAX_SYSFS_DEV_BYTES` 32, `MAX_UDEV_DB_BYTES` 65 536, `MAX_UPTIME_BYTES` 64; installed only by an explicit administrator command, removed by `scripts/uninstall.sh` |
| `soos-remote` bounds | `crates/remote/src/lib.rs` (the HTTP framing constants `MAX_REQUEST_HEAD_BYTES`, `MAX_HEADERS`, `MAX_PATH_LEN`, `RESPONSE_WRITE_TIMEOUT_MS`, `MAX_AUTH_BODY_BYTES`, `BODY_READ_TIMEOUT_MS`, `MAX_BODY_CHUNKS`, `MAX_CHUNK_SIZE_DIGITS`, `CAMERA_STREAM_BOUNDARY`, `CAMERA_STREAM_CONTENT_TYPE` are defined in `crates/companion-http/src/lib.rs` and re-exported, GitHub #671) | `MAX_CONNECTIONS` 16, `MAX_SSE_STREAMS` 4, `MAX_REQUEST_HEAD_BYTES` 8192, `MAX_HEADERS` 32, `MAX_PATH_LEN` 256, `REQUEST_HEAD_TIMEOUT_MS` 5000, `RESPONSE_WRITE_TIMEOUT_MS` 2000, `SSE_KEEPALIVE_MS` 15 000, `MAX_SSE_STREAM_MS` 1 800 000, `MIN_LOCK_INTERVAL_MS` 2000, `SNAPSHOT_DEADLINE_MS` 1500, `LOCK_FLOW_DEADLINE_MS` 2000, `MIN_UNLOCK_INTERVAL_MS` 2000 / `UNLOCK_FLOW_DEADLINE_MS` 2000 (opt-in `allow_unlock`, ADR 2026-10-06), `DEFAULT_POLL_INTERVAL_MS` 1000 (250..=10 000), `MAX_ALLOWED_LOGINS` 8, `MAX_ALLOWED_HOSTS` 4, `EXIT_CONFIG` 78 / `EXIT_RUNTIME` 1 (GitHub #339; independent of the daemon presence constants of the same names) |
| `soos-remote` battery level | `crates/power-supply/src/lib.rs` (re-exported by `crates/remote/src/lib.rs`, GitHub #671) | ADR 2026-10-07 "Live Battery Level in `soos-remote`" (GitHub #346): `POWER_SUPPLY_ROOT` `/sys/class/power_supply` (the only `"/sys` literal), `MAX_POWER_SUPPLIES` 64, `MAX_BATTERIES` 8, `MAX_POWER_SUPPLY_NAME_LEN` 64, `MAX_SYSFS_VALUE_BYTES` 32, `MAX_SYSFS_MICRO_DIGITS` 19, `BATTERY_READ_TIMEOUT_MS` 500, `BATTERY_SAMPLE_INTERVAL_MS` 5000, `RUNTIME_SHUTDOWN_TIMEOUT_MS` 1000. Config key `battery_status` (default `true`) |
| `soos-remote` Funnel and passkey bounds | `crates/remote/src/lib.rs` (the WebAuthn and Web Push crypto constants `CHALLENGE_BYTES`, `COSE_ALG_ES256`, `ASSERTION_AUTH_DATA_LEN`, `MAX_SIGNATURE_BYTES`, `MAX_CREDENTIAL_ID_BYTES`, `MAX_CLIENT_DATA_JSON_BYTES`, `MAX_ATTESTATION_OBJECT_BYTES`, `USER_HANDLE_BYTES`, `MAX_PUSH_PLAINTEXT_BYTES`, `PUSH_RECORD_SIZE`, `VAPID_JWT_LIFETIME_S`, `VAPID_JWT_REUSE_S`, `MIN_PLAUSIBLE_UNIX_S` are defined in `crates/web-crypto/src/lib.rs` and re-exported, GitHub #671) | ADR 2026-10-06 "Tailscale Funnel Access and In-House Passkey Authentication for `soos-remote`" (walkthrough 187): `MAX_AUTH_BODY_BYTES` 8192, `BODY_READ_TIMEOUT_MS` 5000, `MAX_BODY_CHUNKS` 64, `MAX_CHUNK_SIZE_DIGITS` 8; capacity `MAX_FUNNEL_CONNECTIONS` 8 (of 16), `MAX_ANONYMOUS_FUNNEL_CONNECTIONS` 4 / `_PER_HINT` 2, `MAX_ANONYMOUS_BODY_READS` 2 / `_PER_HINT` 1, `MAX_FUNNEL_SSE_STREAMS` 2 (own cap, outside the 4 tailnet `MAX_SSE_STREAMS`), `MAX_CLIENT_HINTS` 64, `FUNNEL_REFUSAL_LINGER_MS` 100; challenges `CHALLENGE_BYTES` 32, `CHALLENGE_TTL_MS` = `WEBAUTHN_TIMEOUT_MS` 120 000, `MAX_PENDING_CHALLENGES` 4 per authenticated pool (Funnel unlock: per web session, `MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES` 16 in total), `MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES` 16 / `MAX_LOGIN_CHALLENGES_PER_HINT` 2; WebAuthn `COSE_ALG_ES256` -7, `ASSERTION_AUTH_DATA_LEN` 37, `MAX_SIGNATURE_BYTES` 72, `MAX_CREDENTIAL_ID_BYTES` 1023, `MAX_CLIENT_DATA_JSON_BYTES` 1024, `MAX_ATTESTATION_OBJECT_BYTES` 2048, `USER_HANDLE_BYTES` 16; store `MAX_PASSKEYS` 4, `MAX_CREDENTIAL_STORE_BYTES` 16 384, `CREDENTIALS_FILE_NAME` `remote-passkeys.json`, `STORE_LOCK_TIMEOUT_MS` 500; web sessions `MAX_WEB_SESSIONS` 4 (a login takes over the least recently used session of the same passkey idle for `WEB_SESSION_EVICT_IDLE_MS` 60 000), `WEB_SESSION_IDLE_MS` 900 000, `WEB_SESSION_ABSOLUTE_MS` 28 800 000, `SESSION_TOKEN_BYTES` 32, cookie `__Host-soos_session` (`Path=/; Secure; HttpOnly; SameSite=Strict`); limiters `MAX_OPTIONS_PER_WINDOW` 10 / `OPTIONS_WINDOW_MS` 60 000, `MAX_AUTH_FAILURES` 5 / `AUTH_FAILURE_WINDOW_MS` 300 000; enrollment `ENROLL_CODE_LEN` 10 (Crockford base32, 50 bits), `ENROLL_CODE_TTL_S` 300, `MAX_ENROLL_CODE_ATTEMPTS` 3. Config keys `rp_id`, `allow_funnel` (default `false`, requires `rp_id`), `credentials_path`; every unlock needs a fresh UV passkey assertion on every path |
| `soos-remote` find-my-PC ring | `crates/remote/src/lib.rs`, `crates/ring/src` | ADR 2026-12-03 "Find-My-PC Ring in `soos-remote` Through the New `soos-ring` Crate" (GitHub #678): volume 1..=100 (default 60 since GitHub #741), duration 5..=120 s (default 30), `START_DEADLINE_MS` 3000, `TOOL_DEADLINE_MS` 1500, `STOP_DEADLINE_MS` 2500, `REASSERT_INTERVAL_MS` 1000, `PLAYBACK_RESTARTS` 3, `RESTORE_ATTEMPTS` 3, `RECOVERY_MAX_AGE_S` 3600, `RESTORE_FILE_NAME` `soos-ring-restore.json` (0600 in `$XDG_RUNTIME_DIR`); no cooldown and no hourly cap since GitHub #739, `RING_SESSION_CHECK_MS` 1000, `RING_RESTORE_DEADLINE_MS` 4000, `MAX_PENDING_FUNNEL_RING_CHALLENGES` 16; actions `ring-options`/`ring-start`/`ring-stop`; config key `ring` (default `false`, requires `rp_id`); every start needs a fresh UV passkey assertion of purpose `Ring` |
| `soos-remote` offline history | `crates/remote/src/lib.rs` | ADR 2026-10-13 "Offline History and Back-Online Push Notifications in `soos-remote`" (GitHub #376): `NETWORK_STORE_FILE_NAME` `remote-network.json`, `MAX_NETWORK_STORE_BYTES` 8192, `MAX_OFFLINE_INTERVALS` 32, `OFFLINE_TICK_MS` 5000, `OFFLINE_MIN_INTERVAL_MS` 30 000, `OFFLINE_HEARTBEAT_MS` 60 000, `NETWORK_READ_DEADLINE_MS` 3000, `OFFLINE_SHUTDOWN_READ_MS` 1500, `OFFLINE_STOP_DEADLINE_MS` 3000, `OFFLINE_UNMONITORED_RELEASE_TICKS` 12, `OFFLINE_RETRY_DELAYS_MS` [5 000, 30 000, 120 000, 600 000], `PUSH_OFFLINE_TOPIC` `soosonline`. Config key `offline_alerts` (default `false`, requires `push_notifications`, exit 78 otherwise); read-only bus (`NameHasOwner` + `Properties.Get` only, no match), single builder `logind::connect_system_bus` |
| `soos-remote` live camera view | `crates/remote/src/lib.rs` (the JPEG path bounds `CAMERA_FULL_WIDTH`, `CAMERA_HALF_WIDTH`, `CAMERA_MIN_SOURCE_DIM`, `CAMERA_MAX_SOURCE_WIDTH`, `CAMERA_MAX_SOURCE_HEIGHT`, `CAMERA_MAX_SCRATCH_BYTES`, `MAX_CAMERA_JPEG_BYTES` are defined in `crates/preview-jpeg/src/lib.rs` and re-exported, GitHub #671), `crates/admission/src/preview_peer.rs` | ADR 2026-10-07 "Live Camera View in `soos-remote` Through the Daemon Preview Channel" (GitHub #345): `MAX_CAMERA_VIEWS` 1; `camera_max_view_s` default 120 (10..=300), `camera_fps` 5 (1..=10), `camera_width` 640 or 320, `camera_quality` 70 (50..=85); `CAMERA_MAX_SOURCE_WIDTH`/`_HEIGHT` 640/480, `CAMERA_MIN_SOURCE_DIM` 16, `CAMERA_MAX_SCRATCH_BYTES` 921 600, `MAX_CAMERA_JPEG_BYTES` 524 288; token `CAMERA_VIEW_TOKEN_BYTES` 32 (43 base64url chars), `CAMERA_VIEW_TOKEN_TTL_MS` 10 000; `CAMERA_VIEW_COOLDOWN_MS` 10 000, `CAMERA_FIRST_FRAME_TIMEOUT_MS` 5000, `CAMERA_STALL_TIMEOUT_MS` 5000, `CAMERA_SESSION_CHECK_MS` 5000, `CAMERA_MAX_BAD_FRAMES` 10, `CAMERA_REFUSED_AUDIT_MIN_INTERVAL_MS` 5000; daemon client `CAMERA_DAEMON_SOCKET_PATH` `/run/soos/daemon.sock`, `CAMERA_DAEMON_SERVICE` `soos-remote`, `CAMERA_DAEMON_CONNECT_TIMEOUT_MS` 500, `CAMERA_DAEMON_IO_TIMEOUT_MS` 3000, `CAMERA_DAEMON_RECONNECT_AFTER_MS` 25 000 (< daemon lifetime 30 000), `CAMERA_DAEMON_MAX_REQUESTS_PER_CONNECTION` 1000 (< 1024), `CAMERA_DAEMON_BACKOFF_MIN_MS`/`_MAX_MS` 200/2000, `CAMERA_RATE_LIMITED_BACKOFF_MS` 250, `CAMERA_DAEMON_CLOSE_WAIT_MS` 200, `CAMERA_DAEMON_IDLE_RETRIES` 1; `CAMERA_STREAM_BOUNDARY` `soosframe` (no camera Web Push or topic since M14), actions `camera-options`/`camera-view`/`camera-stream`/`camera-stop`; daemon `REMOTE_COMPANION_UNIT` `soos-remote.service`, `[preview] remote_view` default `false`; preview format codes `PREVIEW_FORMAT_*` live in `soos_protocol::types` only. Config keys `camera_view` (default `false`, requires `rp_id`), `camera_view_funnel` (default `false`, requires `camera_view` and `allow_funnel`); every view needs a fresh UV passkey assertion of purpose `CameraView` |

The fixed "200 to 250 ms" PAM deadline wording was removed from the normative documents (ADR 2026-09-30
"PAM Deadline Derived From Clamped `timeout_ms`", enforced by `tests/invariants/src/pam_deadline_contract.rs`).
The enforced invariant is **"every blocking PAM operation has an explicit deadline derived from the
clamped `timeout_ms`; nothing is ever unbounded"**, not the literal 250ms figure. The MiniFASNet live
class index is 1 everywhere since ADR 2026-09-29 (code, `AI/ARCHITECTURE.md`, matrix ASG1/PLC1–PLC3);
production never overrides it — `OrtPadDetector::new` only, enforced by the invariant
`test_no_pad_live_class_index_override_outside_tests` [79].

## 3. Runtime Paths & Modes

| Path | Mode | Owner |
|---|---|---|
| `/run/soos/` | 0750 | `root:soos` |
| `/run/soos/daemon.sock` | 0660 | `root:soos` (never 0666, never abstract namespace) |
| `/var/lib/soos/` | 0755 | `root:root` |
| `/var/lib/soos/biometrics/`, `/var/lib/soos/evidence/` | 0700 | `root:root` |
| `/var/lib/soos/models/` | 0755 (files 0644) | `root:root` |
| `/var/lib/soos/master.key` | 0600 | `root:root` |
| `/etc/soos/disabled`, `/etc/soos/gdm.disable`, `/etc/soos/<service>.disable` | flag files | PAM returns `PAM_IGNORE` immediately; the service is `service=` or else the `PAM_SERVICE` item [94] |
| `/etc/soos/presence.disable` (and the global `/etc/soos/disabled`) | flag files | presence auto-unlock stops within one tick (1 s), no restart; `gdm.disable` does **not** stop it [175] |

## 4. Model Contract (manifest `models/manifest.toml` v2.0.0)

| ID | File | Input | Normalization | Notes |
|---|---|---|---|---|
| `scrfd_500m_kps` | `scrfd_500m_kps.onnx` | 640×640 BGR, letterbox | `(x-127.5)/128` | 9 outputs (3 strides × score/bbox/kps); **scores are already sigmoided** [65] |
| `minifasnet_v2_pad` | `minifasnet_v2_80x80.onnx` | 80×80 BGR, 2.7× expanded bbox | raw `x` in `[0, 255]` (no `/255`, upstream `to_tensor`; ADR 2026-10-01 "PAD Input Range Matches Upstream (0-255)" [161]) | live class index **1** [72, 79]; `[PrintPhoto, Live, ScreenReplay]`, never overridden in production |
| `sface_2021dec` | `sface_2021dec.onnx` | 112×112 aligned, **NCHW** `data` `[1,3,112,112]`, fed **RGB** [162] | raw `x` in `[0, 255]` (the graph applies `(x-127.5)/128`; OpenCV `FaceRecognizerSF` recipe) | OpenCV Zoo **SFace 2021dec**, Apache-2.0, 38.7 MB, training data undocumented (owner-accepted); output `fc1` `[1,128]`, L2-normalized by the extractor; `SHIPPED_EMBEDDING_MODEL` (`crates/inference-ort/src/embedding.rs`) is the single source of the id and dimension; templates bind by id **and** dimension, no alias (`mobilefacenet` is Foreign); its ORT session logs at `Error` (`ERROR_ONLY_LOG_MODELS`, 174 initializer-as-input warnings); replaced the ArcFace ResNet34 `arcface_w600k_mbf` (NHWC, BGR `/127.5`, 512D, NOASSERTION), now only in `models/retired_models.toml` (evaluation only) [102, 145, 160, 162] |

Any change to channel order, layout, class index or normalization MUST be validated against the real
`.onnx` metadata (input/output shapes) — mocks alone hid four shipped bugs [65, 66, 68, 71].

`input_shape` is the logical `[N, C, H, W]` shape; `input_layout` (default `"NCHW"`; `"NHWC"` only for the
retired ArcFace entry) is the physical layout. `ModelRegistry::get_or_load_session` validates every
session's I/O shapes against the manifest (symbolic dims are wildcards) and fails closed with
`InferenceError::ModelShapeMismatch` [102]; an entry without `input_layout` (older installed manifest)
leaves the layout unspecified (either order accepted, dims still enforced, one-time warning). Never rename manifest ids or file names to "fix" a
description: `soos-daemon` and `soos-enroll` reference them. Real-model evidence targets:
`crates/inference-ort/tests/pad_real_model_tests.rs` [87] and `embedding_real_model_tests.rs` [102]
(skip cleanly without `/var/lib/soos/models`). MJPEG frames are bounded (`MAX_MJPEG_COMPRESSED_BYTES`
16 MiB, `MAX_MJPEG_DIMENSION` 4096) and the SOF header must equal the negotiated frame size [102].

## 5. Quality Commands (identical locally and in CI)

While iterating, build and test only the crates you touch (`AGENTS.md` "Fast Build and Test Loop",
GitHub #670): `cargo check --locked -p <package>`, then `cargo nextest run --locked -p <package>
--all-features` (or `cargo test --locked -p <package> --all-features`); local optimized builds use
`--profile release-fast` (GitHub #669, never packaged). Run the full gate below once, before the commit; one heavy build at a time; never
a short `timeout` around a build.

```bash
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test   --locked --workspace --all-targets --all-features
cargo deny --locked check                      # cargo-deny >= 0.20
./scripts/candid_review.sh                     # Layer 1 deterministic invariants
./scripts/candid_subagent.sh --prepare         # Layer 2: diff + fingerprint for the reviewer
./scripts/candid_subagent.sh                   # Layer 2 gate (fresh, fingerprint-bound report)
./run_tests.sh                                 # Dockerized PAM matrix T1–T15 (ubuntu)
```

Toolchain: `rust-toolchain.toml` pins Rust `1.98.1` (components `clippy`, `rustfmt`; user decision
2026-09-30). The sandbox Dockerfiles install the same release (`--default-toolchain 1.98.1`); bump
both together, never back to a floating `stable` channel.
The images install rustup only through `scripts/install_rustup.sh` (pinned rustup release, committed
`rustup-init` SHA-256 digests, never `curl | sh`) [139]; a rustup bump changes the version and both digests.
MSRV: `[workspace.package] rust-version = "1.92"` (inherited by every member; highest `rust-version`
of the locked dependencies, egui 0.35), proven by the `system-onnxruntime` CI job, which builds with
exactly 1.92.0 (ADR 2026-10-13 "Distribution Builds: System ONNX Runtime", GitHub #375). Distribution
build against the system ONNX Runtime: `ORT_SKIP_DOWNLOAD=1 cargo build --locked --offline --release
--workspace --no-default-features --features system-onnxruntime`; the default build keeps the
downloaded archive. CI and `save.sh` set `LIBONNXRUNTIME_NO_PKG_CONFIG=1` so `--all-features` gates
never consult pkg-config; do the same locally on a host with a distro ONNX Runtime.

Omitting `--all-features` locally was the root cause of several CI-only failures [65–75].
`cargo test --all-targets` does not run doctests; do not rely on doctests as acceptance evidence.

Release profile: `lto = "thin"`, `codegen-units = 16` (ADR 2026-12-02 "Release Profile: Thin LTO
and Parallel Codegen", GitHub #669; optimization settings, pinned with the security flags by
`build_perf_contract` BP1). `[profile.release]` in the root `Cargo.toml` MUST keep `panic = "unwind"`
(ADR 2026-09-29, review PAM-01 [78]). `cargo test` runs under `[profile.test]` and can never detect
an aborting release profile; only Docker case T10 (release-built `.so` + opt-in `fault-injection`
feature of `soos-pam`) proves `catch_unwind` on the shipped artifact. Never enable that feature in
packaging, install or CI build commands.

## 6. Traceability Conventions

- Walkthroughs: `AI/walkthroughs/NN_snake_case.md`, next number = highest existing + 1
  (`ls AI/walkthroughs | sort -n | tail -1`). Numbers 11 and 54 are duplicated historically — never reuse a number.
- Verification matrix status marker for new rows: `✅ Verified` (older rows use `☑ Validated`; do not rewrite them).
  Every backticked citation of a claimed row (`module::test_*`, `test_prefix_*`, `module::*`, repo
  paths, bare `*.rs`/`*.sh` names) must resolve — enforced by
  `soos-invariants::matrix_citations::test_matrix_claimed_rows_cite_only_existing_evidence` [104].
  Put historical names ("renamed from", "never existed") inside an italic `*( ... )*` annotation;
  a row without evidence is `⬜ Pending (<reason>)`, a replaced row is `⏹ Superseded (<rows>)`.
- Branch prefixes allowed by `AGENTS.md`: `feat/`, `fix/`, `test/`, `chore/` (not `refactor/` or `docs/`).
  `python3 scripts/sync_issue.py --check` rejects any other prefix in `BRANCH_TO_ISSUE` except the frozen,
  merged `LEGACY_BRANCHES` `refactor/remove-ort-landmark-detector`, `refactor/vision-pipeline-3-model`,
  `refactor/model-ids-nextgen`, `refactor/mock-backends-nextgen` and `docs/nextgen-model-documentation` [128].
- Root-level `*.py` and `temp_*.md` files are ignored by `.gitignore`: durable tooling lives under `scripts/` [128].
- Every topic branch that implements a backlog issue must be registered in `BRANCH_TO_ISSUE` in
  `scripts/sync_issue.py` (tooling-only `chore/` branches and GitHub-only review-finding branches
  without a backlog issue are not). `python3 scripts/sync_issue.py --check` must pass (enforced by
  `tests/invariants/src/sync_issue_contract.rs`); the soos-gui backlog work is `#51` (formerly a
  duplicate `#22`) and has no GitHub issue [105].
- Use repository-relative paths in all docs and skills (never `/home/<user>/...`).
