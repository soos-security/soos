# Walkthrough 388: CI Wall Time, Part 3: `cargo nextest run` for the CI Test Phase

## Context

GitHub #789 measured the `test` job at 6.6–7.9 min on 2026-12-12. Most of it is the run phase:
`cargo test` ran 453 test binaries one after another for ~4.5 min (`soos_invariants` alone 105 s,
the `soos-remote` and `soos-daemon` `tests/it` binaries 31 s and 24 s). The runner has 4 vCPUs.

Item (4) of ADR 2026-12-12 "CI Wall Time" (spec `AI/architect_spec_ci_wall_time.md`, section C4)
was first deferred (owner Q2). The owner approved it on 2026-12-12. It amends item (4) of
ADR 2026-12-02 "Release Profile: Thin LTO and Parallel Codegen" ("CI keeps `cargo test` as the
reference command").

## Change

- `.github/workflows/ci.yml`, job `test`:
  - The build step `cargo test --locked --workspace --all-targets --all-features --no-run` stays.
    It is still the first build after the ONNX Runtime cache restore (AFC4), and nextest reuses
    its binaries.
  - A new step installs `cargo-nextest@0.9.151` through
    `taiki-e/install-action@43dc658ea8a4fa76c68a84c0acd17c34169b6e2a # v2.90.12`, the pin that
    the `security` job already uses for cargo-deny. The action's manifest at that commit pins the
    SHA-256 of the release archive, and the action checks it before installing.
  - The run step `cargo test --locked --workspace --all-targets --all-features` becomes
    `cargo nextest run --locked --workspace --all-targets --all-features`: the same selection, no
    `--profile`, no filter, no retry.
  - A new step runs the doctests with `cargo test --locked --workspace --all-features --doc`,
    because nextest does not run them. The workspace has none today (every fenced block in a doc
    comment is `text` or `toml`), so the step only keeps a future doctest running.
  - The single-threaded latency step is unchanged, so BP4 still derives the serial group from it.
  - The header line of the job list states the new runner.
- `.config/nextest.toml`: the header comment changes (CI now reads the file, and it must never
  gain a retry or a default filter), and so does the filter of the denial-timing override, which
  now selects the suite inside the consolidated `tests/it` binary (see Contracts).
- Both `taiki-e/install-action` steps (cargo-nextest and the existing cargo-deny one) set
  `fallback: none`: a version missing from the pinned manifest fails the step instead of falling
  back to cargo-binstall with the workflow token.
- `AGENTS.md`, `Docs/DEVELOPMENT_WORKFLOW.md`, `Docs/CI_CD_AND_SECURITY.md`: CI runs the test
  phase with nextest and the doctests with `cargo test --doc`; the local gate (`save.sh`) keeps
  `cargo test`.
- `AI/DECISIONS.md`: item (4) of "CI Wall Time" is Accepted, and item (4) of ADR 2026-12-02 points
  at the amendment.

## Contracts

New, in `tests/invariants/src/ci_wall_time_contract.rs` (matrix CIW4):

- `test_ciw4_ci_test_phase_runs_pinned_nextest_without_losing_a_test`: the pinned installer
  with an exact `X.Y.Z` tool version, `fallback: none` on every install-action step of `ci.yml`
  (cargo-deny included), and no unverified download in the job; the order ORT
  restore, build step, install, nextest run, doctests, latency lines; the exact run line, once;
  the serial `cargo test` run step gone; both latency lines unchanged; `test` still a
  `CI Success` dependency; no `retries` or `default-filter` in `.config/nextest.toml`; the
  header, the docs and both ADRs.
- `test_ciw4_nextest_version_pin_is_exact`: the version check refuses `latest`, ranges and partial
  versions.

Red before the change: the first test failed on the missing installer step.

One existing assertion changes (BP4, `test_bp4_nextest_runs_the_ci_single_threaded_suites_in_a_serial_group`),
because the configuration it pinned no longer parsed:

- old: `package(soos-daemon) and binary(denial_timing_oracle_tests)`
- new: `package(soos-daemon) and binary(it) and test(/^denial_timing_oracle_tests::/)`

GitHub #780 moved `denial_timing_oracle_tests` into the consolidated `tests/it` binary of
soos-daemon. A `binary()` that matches no test binary makes nextest reject the whole
`.config/nextest.toml` (`cargo nextest list` exited 96), so every workspace nextest run, and this
CI step, would have failed. The new filter selects the same tests, still with
`threads-required = "num-test-threads"`, so the assertion is no weaker. The `.config/nextest.toml`
override and the BP4 matrix row follow it.

No other assertion changes. AFC4 still finds `run: cargo test` (the `--no-run` build step)
after the ORT restore; BP4 still reads the two `--test-threads=1` lines; BP8 sees no `--profile`;
CDF4 still sees `test:` right after the `clippy` job; CIW1, CIW-S1 and CIW-S2 hold (no new cache
writer, no token); BL2 and BP6 keep their `AGENTS.md` and `Docs/DEVELOPMENT_WORKFLOW.md` needles.

## Risks

- **Process per test**: nextest runs every test in its own process. A test that relies on state
  another test of the same binary left behind passes under `cargo test` and fails under nextest,
  so CI catches it. The reverse case is a test disturbed by another test's process-global state
  (an environment variable, the current directory, a panic hook, a global logger): it passes in
  CI, where it runs alone, and fails under the local `cargo test` gate, so it still fails
  locally, not silently. nextest has been the developer loop since GitHub #669.
- **More load**: binaries now run beside each other. A timing-sensitive suite that turns flaky
  gets a serial-group override in `.config/nextest.toml`, never a weakened assertion and never a
  retry.

## Local Verification

On the branch head, with the shared target: `cargo nextest list --workspace --all-targets
--all-features --run-ignored all` lists 6,351 tests and `cargo test --workspace --all-targets
--all-features -- --list` lists 6,351 (6,345 run by default, 6 ignored), so nextest selects every
test `cargo test` selects. `cargo test --workspace --all-features --doc` passes over 34 library
doc targets with 0 doctests.

## Expected Effect and Acceptance

- Run phase ~4.5 → ~2–2.5 min; `test` job ~6.8 → ~4.5–5 min. A pull request's `CI Success` is
  then bounded by `package-deploy`.
- Acceptance, on the first CI runs: the nextest summary count is at least the sum of `cargo test`
  "passed + ignored" on the same commit, minus doctests (zero today); and the job time is read
  from `gh run view <id> --json jobs`.
