# Walkthrough 335 — `soos-enroll` applies the daemon thresholds

- **Date**: 2026-12-11
- **Issue**: GitHub #525 (review finding ENRL-02, severity LOW, tracking #477; no backlog id) — **Branch**: `fix/enroll-daemon-thresholds`
- **Decision**: owner decisions of 2026-12-10, #525 Q1-Q6 (bold options accepted); ADR 2026-12-11 "CLI Enrollment and Verification Apply the Daemon Thresholds"
- **Matrix criteria**: ETH1–ETH23

## 1. Context

`soos-enroll enroll` and `soos-enroll verify` always built `VisionPipelineConfig::default()`. An operator who raised
`[pipeline.thresholds] pad_threshold` or `match_threshold` in `daemon.toml` (validated and applied by `soos-daemon`)
was ignored: `enroll` accepted frames the daemon would call spoofs, and `verify` printed a verdict against the default
match threshold. A comment claimed the CLI used "exactly the authentication thresholds". The finding also noted that the
CLI has no consecutive-live rule; that half is the accepted design of ADR #228 and the owner kept it (Q1 = a).

## 2. Change

- `crates/policy/src/threshold_file.rs` (new, Q4 = a): `ThresholdConfigFile` (serde, the two optional keys),
  `ThresholdConfigFile::apply_with_security_floor(base)` and `pipeline_thresholds_from_toml(text)`. String in, no I/O.
  Absent section: `None`; present: merged over the defaults and validated with `build_with_security_floor`; anything
  else is a `ThresholdFileError` whose text never echoes a file line. `soos-policy` gains `serde` and `toml`.
- `crates/daemon/src/config.rs`: the private `ThresholdConfigFile` is now a `#[serde(transparent)]` wrapper of the
  policy type, and the merge goes through `apply_with_security_floor`. Same error text, same behaviour.
- `crates/camera-v4l/src/daemon_config.rs`: `parse_daemon_camera_config(text)`, the parsing half of
  `read_daemon_camera_config` (which now calls it).
- `crates/enrollment-cli/src/thresholds.rs` (new): `ThresholdSource`, `EnrollmentThresholds`,
  `read_enrollment_thresholds`, `enrollment_thresholds_from_read`, `enrollment_pipeline_config`. A missing file means
  the built-in defaults; a present file that cannot be read or whose section cannot be applied is
  `EnrollmentCliError::InvalidDaemonThresholds` (Q3 = a, fail closed).
- `crates/enrollment-cli/src/service.rs`: `build_full_service_with_notes` reads `daemon.toml` once with
  `read_daemon_config_text`, takes the camera settings and the thresholds from that text, reports the camera notes as
  before, validates the device path, then refuses invalid thresholds before the key, the store, the models and the
  camera. Both the mock and the real pipelines use `enrollment_pipeline_config`. `EnrollmentSummary` gains
  `match_threshold`, `pad_threshold` and `threshold_source`; `DiagnosticVerificationReport` gains `threshold_source`;
  `EnrollmentService::with_threshold_source` (default `Caller`). The false comment is replaced.
- `crates/enrollment-cli/src/main.rs` (Q5 = a): the enrollment summary prints the two thresholds and their source; the
  verification report prints the source.
- Docs: `Docs/DAEMON.md`, `Docs/ENROLLMENT_CLI.md`, `Docs/POLICY_CRATE.md`; ADR in `AI/DECISIONS.md`.

## 3. Tests

- `crates/policy/tests/threshold_file_tests.rs` (ETH1–ETH8).
- `crates/camera-v4l/tests/daemon_config_text_parse_tests.rs` (ETH9).
- `crates/enrollment-cli/tests/daemon_thresholds_tests.rs` (ETH10–ETH20), including the two regression tests the issue
  asked for: `pad_threshold = 0.95` with a mock PAD score of 0.9 makes `enroll` fail with the PAD error and store
  nothing, and makes `verify` report `SPOOF`.
- `tests/invariants/src/enroll_thresholds_contract.rs` (ETH21–ETH23).

No existing test changed. The `*ConfigFile` documentation contract of the daemon still counts twelve structs because the
daemon keeps a named wrapper; its two keys are documented in `Docs/DAEMON.md` as before.

## 4. Residuals

- `soos-gui` still builds `VisionPipelineConfig::default()` for its own capture paths; it is not part of #525.
- Unknown keys of `[pipeline.thresholds]` (a misspelled key) stay ignored, as the daemon has always ignored them.
- The liveness rule of the CLI is unchanged (ADR #228, owner Q1 = a); `LivenessPolicy::strict()` stays GUI-only.
