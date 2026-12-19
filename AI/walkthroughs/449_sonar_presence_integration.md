# Walkthrough 449 — Experimental ultrasonic sonar: presence integration (GitHub #819 PR 3)

- **Date**: 2026-12-19
- **Issue**: GitHub #819 (PR 3 of 5) — **Branch**: `feat/sonar-presence-integration`
- **ADR**: 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", amendment "PR 3"
- **Matrix criteria**: SPI1–SPI12 verified
- **Behaviour**: unchanged for every installed system. The sonar is off by default
  (`[presence] sonar_enabled = false`); off, the daemon refuses every sonar report and the
  absence watch is the camera-only #811 watch

## 1. Context

PR 1 delivered the DSP (`soos-sonar`), PR 2 the user-level helper (`soos-sonar-helper`), which
only printed its verdicts. PR 3 connects the helper to the root daemon and lets the verdict
restrict when the camera of the absence watch (#811) has to sample, never more.

## 2. Decisions (ADR amendment "PR 3")

1. **Transport on the existing socket.** A one-way 13-byte frame: length `9`, the 8-byte body
   of PR 2, tag `0xA4` (`soos_protocol::sonar`, `Docs/IPC_PROTOCOL.md` §16). Like the PIN relay
   messages it is not a `ClientMessage` (an existing test matches that enum exhaustively, and the
   classifier's contract for other tags stays unchanged); the dispatcher decodes a payload ending
   with `0xA4` with `decode_sonar_report`. A fuzz target `decode_sonar_report` joins the nightly
   matrix.
2. **Admission.** Sonar on; not root, not a subordinate account; the clocks read; 8 reports per
   second per UID; the `SO_PEERCRED` UID owns a local seat session; the sequence grows on the
   connection. Any refusal drops the connection. The report is kept under the peer UID and the
   watch reads only its owner's UID.
3. **Pure scheduler** in `soos-presence-core::sonar`: `CameraPlan::StayOff` only for a fresh
   (3 s) `Present` with a camera match of the owner within `sonar_max_unconfirmed_s`; everything
   else samples. The verdict never becomes a watch sample, so the sonar never unlocks and never
   locks; the delay of the watch still counts from the last camera match (strictest reading).
4. **Clock** `CLOCK_BOOTTIME` for the receive time and the confirmation (suspend counts).
5. **Configuration** `sonar_enabled` (default `false`, needs `absence_lock = "on"`) and
   `sonar_max_unconfirmed_s` (`10..=300`, default 60); any other `sonar` key is a startup error.
6. **Helper** `--monitor` keeps printing and also sends through a sender thread (change at once,
   at most every 250 ms; heartbeat every second), one connection per report (connect, write,
   close), so it never holds one of the owner's two per-UID daemon connections; the connect and
   the write are bounded (250 ms each) and the stop waits at most 1 s. Its normal
   dependencies are unchanged (`soos-protocol` is a dev-dependency for the parity test).

7. **Review follow-up** (candid review, four MINOR findings). The sonar is asked inside the
   camera sample, after every non-camera check (opt-in, template, account, closed lid, PAM
   priority, camera trust), so it can only replace the capture itself: a closed lid with a steady
   `Present` locks tick for tick like the camera-only watch (new SPI8 test). The helper connects
   per report with a bounded connect and a bounded stop (above). A report refused because the
   sonar is off or the peer is root or subordinate logs a throttled `warn` (no report content).

## 3. Files

- `crates/protocol/src/sonar.rs`, `src/lib.rs`, `tests/sonar_report_tests.rs`,
  `fuzz/fuzz_targets/decode_sonar_report.rs`, `fuzz/Cargo.toml`, `fuzz/README.md`,
  `.github/workflows/fuzz.yml`.
- `crates/presence-core/src/sonar.rs`, `src/skip_reason.rs` (`SonarCameraOff`), `src/lib.rs`,
  `tests/it/sonar_scheduler_tests.rs`.
- `crates/daemon/src/sonar_report.rs` (board, intake, sequence rule), `src/dispatcher.rs`
  (decode and admission path), `src/config.rs` (keys), `src/presence/worker.rs` and
  `src/presence/worker/{absence_lock,sonar}.rs` (the consult point), `src/main.rs` (wiring),
  `tests/it/presence_sonar_tests.rs`, `tests/it/sonar_intake_tests.rs`.
- `crates/sonar-helper/src/link.rs`, `src/cli.rs` (`run_forwarding`), `src/main.rs`,
  `tests/it/link_tests.rs`.
- `tests/invariants/src/sonar_presence_contract.rs` (SPI11–SPI12).
- Docs: `Docs/DAEMON.md` (keys, §6.7), `Docs/IPC_PROTOCOL.md` §16, `Docs/SONAR_CRATE.md`,
  `Docs/SONAR_HELPER_CRATE.md`, `Docs/PRESENCE_CORE_CRATE.md`, `AI/MOCK_STRATEGY.md`,
  `AI/VERIFICATION_MATRIX.md`, `AI/DECISIONS.md`.

## 4. Verification

No audio was played or recorded. Per-crate tests of `soos-protocol`, `soos-presence-core`,
`soos-sonar-helper` and the `soos-daemon` sonar, presence and dispatcher suites; the invariant
contracts; format, workspace clippy and the i686 check of the touched crates.

## 5. Open points

- Owner answers of 2026-12-19, recorded in the ADR: the 60 s default of `sonar_max_unconfirmed_s`
  is confirmed, the first camera miss after a sonar-covered stretch locks at once, and
  `sonar_enabled = true` without the absence lock stays a startup error.
- PR 4: the baseline kept between starts, `soos-admin status`, the setup question, the GUI row.
- PR 5: hardware validation.
