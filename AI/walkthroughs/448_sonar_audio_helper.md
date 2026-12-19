# Walkthrough 448 — Experimental ultrasonic sonar: the user-level audio helper (GitHub #819 PR 2)

- **Date**: 2026-12-19
- **Issue**: GitHub #819 (PR 2 of 5) — **Branch**: `feat/sonar-audio-helper`
- **ADR**: 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", amendment "PR 2"
- **Matrix criteria**: SAH1–SAH19 verified, SAH20 (hardware) pending; SON17 amended
- **Behaviour**: unchanged for every installed system. A new crate and binary
  `soos-sonar-helper` and a user unit that is shipped disabled, off by default; nothing turns it
  on and nothing consumes its verdicts yet (PR 3)

## 1. Context

PR 1 delivered the pure DSP (`soos-sonar`). PR 2 is the audio adapter of ADR item (4): a helper
in the owner's user session that plays the chirp, records the echo and hands the frames to the
DSP, without root, without storing or logging any audio, and only on the built-in speaker.

## 2. Decisions (ADR amendment "PR 2")

1. **Crate** `crates/sonar-helper` (`soos-sonar-helper`, binary of the same name), the name of the
   ADR plan; dependencies `soos-sonar` (now a workspace dependency) and `zeroize` only.
2. **Internal-speaker rule** from four read-only `pactl` queries: PCI or `internal` card, no
   external word, and the **active port** must be a speaker (output) or the internal or
   digital-array microphone (input). Checking the port is stricter than the ring's sink class,
   because headphones in the jack of the built-in card keep the same sink. Anything unknown, a
   missing or ambiguous default, or a failing query plays nothing.
3. **Streams** through `pw-cat` only (see section 2a) from the ring's fixed path list, cleared environment,
   raw mono `f32` at 48 kHz on the named device, `node.dont-reconnect` on PipeWire, and no
   volume, mute, port, profile or default argument anywhere.
4. **Alignment**: playback and capture are separate processes, so each run reads one period plus
   one frame, finds the strongest direct path with the DSP analyser, and cuts every later period
   with the direct path 128 samples in.
5. **Bounds**: run sample budgets, 2 s read deadlines, 60 s runs (children reaped, route
   re-checked, run realigned), a route check every 2 s, and an `Unknown(OutputChanged)` frame
   ends the run at once.
6. **Privacy**: samples only in `zeroize`d buffers and chunks; no file write, no logger, printing
   only classes in the command line.
7. **Message for PR 3**: `SonarReport`, 8 bytes, verdict only (ADR item (4): no score crosses).
8. **Unit**: namespace-free hardening, `RestrictAddressFamilies=AF_UNIX`, `IPAddressDeny=any`;
   `ProtectSystem=strict` and `PrivateNetwork=yes` are impossible in a user unit without
   `PrivateUsers=` (ADR 2026-11-20), which amends the "no writable path" of item (4); the
   no-write rule is a code contract (SAH16). Shipped disabled by every package and the NixOS
   option `services.soos.sonar.enable` (default `false`).
9. **Baseline**: kept in memory only; the monitor calibrates at every start. Persisting it is a
   PR 3 / PR 4 decision.

## 2a. Review follow-up (three MINOR findings on the emit-only-on-the-built-in-speaker guarantee)

1. **No fallback at link time.** `node.dont-reconnect` stops a move after the target goes away,
   but not a fallback to the default device when the target is missing when the stream links
   (about 0.6 s of pings on an unverified sink). Every stream now also sets `node.dont-fallback`
   (`STREAM_PROPERTIES`). `pacat` has no equivalent, so the `pacat` path is removed: a
   PulseAudio-only system plays nothing (the safest option; recorded in the ADR).
2. **Duplicated keys.** The parser kept the first value of a key, so a newline inside a property
   value could inject `device.bus = "pci"` or an `Active Port:` line. Any key the rule reads seen
   twice in a block, an active port listed twice, or an active port missing from `Ports:` now
   makes the endpoint unknown (`test_sah1_duplicated_or_unlisted_keys_are_refused`).
3. **Re-check before the ping run.** The calibration checked the route once, then recorded the
   silent run and started the ping run. The route is now checked again right before the ping run
   (and must name the same devices), and every 2 s inside it like the monitor, whose in-run check
   now also requires the same devices (`test_sah8_route_change_before_the_ping_run_emits_nothing`,
   `test_sah8_route_change_during_the_ping_run_stops_it`).

Also: `test_son17_no_dependent_yet` is renamed `test_son17_only_the_helper_depends_on_it`
(assertion unchanged), and the docs tell the owner to start the unit by hand after leaving the
desk, since `--monitor` calibrates at start.

## 3. The crate

| Module | Content |
|---|---|
| `route` | `classify`, `find_endpoint`, `read_route`, `Route`, `RouteRefusal`, `InternalRoute` |
| `tools` | `candidates`, `resolve`, `run_query`, `QueryRunner`, `StreamChildren` |
| `audio` | `AudioBackend`, `Capture`, `Emission`, `PingTrain`, `stream_args`, `SystemAudio` |
| `sync` | `find_direct_offset`, `FrameCutter` |
| `flow` | `calibrate`, `CalibrationPlan`, `monitor`, `MonitorLimits` |
| `message` | `SonarReport`, `ReportVerdict`, `ReportUnknown` |
| `buffer` | `SampleBuf` |
| `error` | `AudioError`, `SyncError`, `HelperError` |
| `cli` | `parse_args`, `run`, exit codes |
| `mock` | `ScriptedRunner`, `MockAudio`, `MockRoom` (feature `mock-audio`) |

`InternalRoute` can only be built by the rule (or the test seam), and `AudioBackend::start`
takes one, so no stream can start before the rule accepted the route.

## 4. Tests

- `crates/sonar-helper/tests/it` (one binary, SAH1–SAH13): recorded `pactl` texts for the rule,
  coreutils programs for the process layer (never an audio tool), and the simulated room of the
  `mock-audio` seam (latency, direct path, reflectors, a person, a muted output mid-run) for the
  alignment, calibration, monitor and command line. No sound device is opened.
- `soos-invariants::sonar_helper_contract` (SAH15–SAH19): registration, no audio on disk or in
  logs, fixed tool paths and no mixer change, the unit hardened and off by default in every
  package, restrict-only code and the ADR amendment. SON17 now allows the helper as the only
  dependent of `soos-sonar`.

## 5. Checks

`cargo test -p soos-sonar-helper --all-features`, the `sonar_helper_contract`,
`sonar_crate_contract` and `matrix_citations` filters, the whole invariants library once,
`cargo fmt --all -- --check`, workspace clippy with `-D warnings`, the i686 check of the new
crate, `bash -n` of the changed scripts. `tempfile` (dev) and `zeroize` were already in the lock
file, so no crate entered the graph. Build cost: a leaf crate; the `cargo build --timings`
critical path is unchanged.

## 6. Next

PR 3 presence integration (the message over the daemon socket with its peer check, the hybrid
scheduler, staleness), PR 4 setup, admin and GUI switch, PR 5 hardware validation (SON21, SAH20).
