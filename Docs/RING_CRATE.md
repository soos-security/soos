# `soos-ring` Crate — Find-My-PC Ring

## 1. Purpose

`soos-ring` (`crates/ring`) lets `soos-remote` make the PC play one fixed alarm at a chosen volume so that the owner
finds it (GitHub #678, ADR 2026-12-03 "Find-My-PC Ring in `soos-remote` Through the New `soos-ring` Crate", matrix
RNG1 to RNG18, user-facing description `Docs/REMOTE_COMPANION.md` section 2m).

It is a leaf business crate: `#![forbid(unsafe_code)]`, no Tokio, no network, no soos dependency. Its four normal
dependencies are `thiserror`, `serde`, `serde_json` and `tracing`. Only `soos-remote` depends on it; `pam_soos.so`,
the daemon, `soos-policy` and `soos-protocol` never do. The crate name `soos-ring` has nothing to do with the
cryptography crate `ring`, which the passkey and push code deliberately avoid (exact-name checks only).

## 2. Modules

| Module | Role |
|---|---|
| `request` | `RingRequest::new(volume, duration)`: volume 1..=100 (default 60 since GitHub #741), duration 5..=120 s (default 30); nothing is clamped, `0` is out of range |
| `tone` | `Tone`: the alarm, generated in code (mono `s16le`, 48 kHz, the P1 call: a 70 ms steady "pi" at 1600 Hz, a 25 ms gap, a 320 ms "biiiiu" falling from 2300 to 1750 Hz (`x^0.6`), a 45 ms gap, repeating every `TONE_PERIOD_MS` 460 ms; one voice with partials 1 / 0.22 / 0.14 / 0.06, 4 ms attack and release per tone, no jitter and no subharmonic; normalised once per process on the peak of one cycle to 0.89; one second of fade-in; GitHub #743, spec `AI/architect_spec_ring_tone_p1.md`, replacing the PASS-style tone of #737); sequential and deterministic, with the phase reset at each cycle start and frozen during the gaps, so a 120 s ring loses no precision and the stream does not depend on the chunk size |
| `sink` | `AudioSink` and `Playback` traits (the test seam), `SinkId` (`[A-Za-z0-9._:-]{1,128}`, never a leading `-`), `SinkInfo`, `SinkClass`, `Level`, `SinkSnapshot`, `RingOutput` |
| `routing` | `choose_sink(default, all)`: the default output, except that a positively external default (Bluetooth, USB, HDMI, DisplayPort) is replaced by the one internal analog output when exactly one exists |
| `tools` | the only module that spawns a process: fixed absolute candidate lists, root-owned and not group or world writable, cleared environment holding only `XDG_RUNTIME_DIR`, cwd `/`, a deadline and an output bound; the pump of the alarm into a player |
| `pipewire`, `pulse` | the two adapters (`wpctl`, `pw-cat`, `pw-dump`; `pactl`, `pacat`): bounded, fail-closed parsers and argv builders, a name check before every write; only level and mute of the chosen output are ever written |
| `system` | `SystemSink`: PipeWire when `wpctl` and `pw-cat` resolve, else PulseAudio, chosen again at every start |
| `restore_file` | `RestoreFile`: the record (backend, output name, level, mute, wall time) written before the first change and replayed at startup after an unclean stop; `std` only, mode 0600 in `$XDG_RUNTIME_DIR` |
| `supervisor` | `RingSupervisor`: one thread that owns the sink, the snapshot and the deadline; `RingControl` (what `soos-remote` holds), `Clock`/`SystemClock` and the manual clock of the tests, `RingObserver` hook for the later lock-screen notice |
| `mock` (feature `mock-audio`) | scripted in-memory sink and manual clock of the tests; never in a production build |

## 3. The restore guarantee

The previous level and mute of the output actually used are written to `$XDG_RUNTIME_DIR/soos-ring-restore.json`
before the first change. The `supervisor` silences the playback first and then restores, with the same snapshot, on
every end (stop, timeout, unlock, kill switch, revoked session, vanished session, playback failure, failed start,
shutdown), when the handle is dropped, and when the supervisor thread panics. A restore that keeps failing is retried
three times and then kept: the next start answers `RestorePending` instead of overwriting the original with the loud
state. After a crash the record is replayed by `RestoreFile::recover` at the next start of `soos-remote`: it finds the
output again by its name (never the volatile numeric id), refuses a record that is too old, too new, loose, foreign or
malformed, and writes nothing when the output is gone.

The supervisor alone enforces the duration, on its own `Clock`: a stalled Tokio runtime or a phone that disconnected
cannot extend a ring. Every wait of the supervisor is bounded by an absolute instant of that clock
(`Clock::wait_signal_until`, the next re-assert tick or the deadline): a clock move between the supervisor's last
reading and the start of its wait only shortens the wait, it can never carry the wake-up past the tick or the deadline
(walkthrough 398). A start is abort-aware at every setup step; a stop that arrives while starting ends the ring as
`Aborted`, and a stop on an idle PC never poisons the next start. A start still queued when its caller timed out
never rings later (the caller's abandonment is checked before the first change), concurrent stale output probes run
the tools at most once, and a leftover record is restored through the backend that wrote it.

## 4. Security properties

- Tools are run only by absolute path from the fixed candidate lists, never through a shell and never by name; the
  environment is cleared, the arguments are separate values built from validated types, an output name can only be
  passed as a `SinkId`.
- Everything read from a tool (`pw-dump`, `pactl list sinks`) is bounded and parsed fail-closed; an output whose name
  fails validation is dropped, a duplicated name or id is dropped, never first-wins.
- No log, audit line or answer carries a volume, a duration, an output name or a tool output.
- The crate never names a lock or unlock call, never changes the default output, a port, a profile or a mixer control.

## 5. Tests

`crates/ring/tests` (every test runs on the manual clock and the mock sink; the spawn tests use scripts in a temporary
directory), the integration tests of `crates/remote/tests/ring_server_tests.rs` and `crates/remote/tests/it/ring_*`, and the invariants of
`tests/invariants/src/remote_ring_contract.rs`. The PulseAudio adapter is covered by recorded outputs only and is
unverified against a live server.
