# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `feat/sonar-audio-helper`
- **Base (merge-base)**: `c8841510`
- **Reviewed-Diff-Fingerprint**: `f49e36120a4887dfa46c0bf710842048a298bee0a06c4b00ba60ba264e25f6a3`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/448_sonar_audio_helper.md`, `Cargo.lock`, `Cargo.toml`, `Docs/NIXOS.md`, `Docs/README.md`, `Docs/SONAR_CRATE.md`, `Docs/SONAR_HELPER_CRATE.md`, `crates/sonar-helper/Cargo.toml`, `crates/sonar-helper/src/audio.rs`, `crates/sonar-helper/src/buffer.rs`, `crates/sonar-helper/src/cli.rs`, `crates/sonar-helper/src/error.rs`, `crates/sonar-helper/src/flow.rs`, `crates/sonar-helper/src/lib.rs`, `crates/sonar-helper/src/main.rs`, `crates/sonar-helper/src/message.rs`, `crates/sonar-helper/src/mock.rs`, `crates/sonar-helper/src/route.rs`, `crates/sonar-helper/src/sync.rs`, `crates/sonar-helper/src/tools.rs`, `crates/sonar-helper/tests/it/cli_tests.rs`, `crates/sonar-helper/tests/it/flow_tests.rs`, `crates/sonar-helper/tests/it/main.rs`, `crates/sonar-helper/tests/it/message_tests.rs`, `crates/sonar-helper/tests/it/route_tests.rs`, `crates/sonar-helper/tests/it/sync_tests.rs`, `crates/sonar-helper/tests/it/tools_tests.rs`, `nix/module.nix`, `nix/package.nix`, `packaging/arch/PKGBUILD`, `packaging/debian/rules`, `packaging/rpm/soos.spec`, `packaging/soos-sonar-helper.service`, `scripts/install.sh`, `scripts/uninstall.sh`, `tests/invariants/src/lib.rs`, `tests/invariants/src/sonar_crate_contract.rs`, `tests/invariants/src/sonar_helper_contract.rs`

## 1. Executive Summary

GitHub #819 PR 2 adds `crates/sonar-helper` (package and binary `soos-sonar-helper`, dependencies
`soos-sonar` and `zeroize`), its user unit shipped disabled by every packaging path, the PR 2
amendment of ADR 2026-12-19, walkthrough 448, matrix SAH1–SAH20 and the SON17 migration. The
review read every production module (`tools`, `route`, `audio`, `flow`, `sync`, `buffer`,
`cli`, `main`), the unit, the packaging and Nix hunks, the installer hunks and the invariant
contracts. No CRITICAL or MAJOR defect was found: every emission is preceded by a route check
that only an accepted built-in speaker and microphone pass, streams target the named endpoints,
no volume, mute, port, profile or default is ever touched, tools come from fixed root-owned
paths with a cleared environment, children are killed and reaped on drop and every wait is
bounded. Three MINOR robustness findings and two SUGGESTIONS are recorded below.

Verification run (shared target `soos-wf/target`, under the build lock): `cargo test --locked -p
soos-sonar-helper` 36 passed; `cargo clippy --locked -p soos-sonar-helper --all-targets
--all-features -- -D warnings` clean; `cargo test --locked -p soos-invariants --lib -- sonar
business_crates` 12 passed (SON16–SON20, SAH15–SAH19, business-crate list); `bash -n` on
`scripts/install.sh` and `scripts/uninstall.sh` clean. No real audio was played or recorded: the
tool tests spawn only `/usr/bin/{env,printf,false,sleep,head,true}`.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Test files touched: the seven new files of `crates/sonar-helper/tests/it/`, the new
  `tests/invariants/src/sonar_helper_contract.rs`, `tests/invariants/src/lib.rs` (one entry added
  to `test_business_crates_forbid_unsafe_code`, one `mod` line) and
  `tests/invariants/src/sonar_crate_contract.rs` (SON17).
- Removed or changed assertions (`^-` with assert / test attributes): none.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Inline test modules changed: none.

SON17 migration: the PR 1 contract stated "no crate depends on `soos-sonar` yet (the audio adapter
and the presence integration come in later PRs, each amending this list)", so the change is the
planned amendment, and it is required (the helper must depend on the DSP). Only two paths are
exempted: the workspace dependency table of the root `Cargo.toml` (a virtual manifest) and
`crates/sonar-helper/Cargo.toml`; every other manifest, `crates/pam/Cargo.toml` included, is
still scanned and fails on a `soos-sonar` entry. The assertion itself is unchanged in strength
(only its message). SON18 (never unlocks) and the `soos-sonar` sources are untouched, so the
restrict-only rule is unchanged. Not a weakening.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Emission without a verified route: `SystemAudio::start` takes an `InternalRoute`, which only
  `classify_route` builds (`pub(crate) new`); `calibrate` and every monitor run call
  `internal_route` first; a refusal or a failing query returns before any spawn. PASS.
- Default device instead of named device: `pw-cat --target <name>` and `pacat --device=<name>`
  with the validated `EndpointName` (charset `[A-Za-z0-9._:-]`, never a leading `-`). A default
  sink switching to Bluetooth or HDMI while the internal sink still exists leaves the stream on the
  internal sink. PASS, with the start-time fallback caveat of MINOR-1.
- Port change mid-run (headphones in the jack of the same card keep the sink name): covered by the
  per-frame `Unknown(OutputChanged)` stop and the route re-check every 50 frames (2 s); the
  residual window is stated in ADR item (d). PASS.
- Route rule: headphones, headset, line, HDMI, DisplayPort, IEC958, S/PDIF, Bluetooth, USB,
  monitor sources and non-internal form factors are External; a PCI or `internal` card with a
  speaker / internal-mic port is required for Internal; anything unread is Unknown. More than 64
  endpoints or a duplicated name yields `NoDefault`. PASS (see MINOR-2 on duplicated keys).
- Sample budgets: warm-up + sync + skip (< period) + run_frames periods fits the budget of
  `run_once` and of the calibration ping run; `SystemCapture::read` refuses past it. PASS.
- Exit codes 0/1/2/78 and `RestartPreventExitStatus=2 78` consistent with `is_refusal`. PASS.

### PAM Concurrency & Deadlines
- Not a PAM change; the PAM crate gains no dependency (SON17 still scans it). Queries 1.5 s with
  kill and reap past the deadline; capture chunks wait at most 2 s via `recv_timeout` on a
  bounded `sync_channel` (the blocking pipe read is in a detached reader thread, ended by the
  kill closing the pipe). PASS.

### Panic Safety & Fail-Closed
- No `unwrap`, `expect`, `panic!`, `unreachable!` or slice indexing in `src/` (the only
  indexing is constant indexes into `[u8; 4]` in `message.rs`); clippy with workspace lints clean.
  Every audio or route error ends a run with the playback killed; five failed runs exit 1. PASS.

### Test Integrity & Anti-Weakening
- No test removed or weakened (section 2). Route tests cover ACP and UCM names and the refusals;
  flow tests check that a refused route starts no stream and that `OutputChanged` drops the
  capture; tools tests check the cleared environment, the output bound, the deadline and that
  children end with their run. PASS.

### Memory, Bounds & Secrets
- Query output bounded (16 KiB / 1 MiB, `take(max + 1)`), lines over 1 024 bytes skipped, 64
  endpoints, 32 ports. Capture memory bounded by 8 chunks of 4 KiB. Sample buffers are
  `Zeroizing<Vec<f32>>` of fixed length (no reallocation), wiped per frame and on drop; chunks are
  `Zeroizing` and `truncate` does not reallocate; the 4-byte word is `Zeroizing`. The DSP keeps
  only correlation bins. Child stderr is `Stdio::null()`; stdout lines carry classes and integer
  counts only; no file write, no logger (SAH16). Root refused (euid from `/proc/self`),
  `XDG_RUNTIME_DIR` must be an owned, non group/world writable directory. PASS.

### Supply Chain & Automation
- Only workspace dependencies (`zeroize`, `soos-sonar`); `proptest` and `tempfile` dev-only; the
  `mock-audio` feature is enabled only through the crate's own dev-dependency (resolver 2 does not
  unify it into release builds). Unit installed but never enabled: `install.sh` (no
  `systemctl`), PKGBUILD (no preset), RPM (no user scriptlet), Debian (`dh_installsystemduser
  --no-enable --no-start`, installed through `install.sh`), Nix (`services.soos.sonar.enable`
  default `false`, `wantedBy` only under it); `scripts/setup.sh` enables only companion units. The
  installer refuses a symlinked unit directory, rewrites only the `ExecStart=` program, and the
  uninstaller removes binary and unit. PASS.

### English-Only Policy
- All code, comments, docs, ADR text, unit comments and the walkthrough are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/sonar-helper/src/audio.rs:157` (and `:174` for `pacat`) — the stream
  properties set `node.dont-reconnect` but not `node.dont-fallback`. With WirePlumber (and
  `pipewire-pulse` for `pacat --device=`), a target that no longer exists when the stream starts
  (e.g. a card profile switch removing the analog sink between the route check and the spawn) is
  linked to the current default node instead of failing, so for that narrow race the ping train
  could start on a non-verified sink until alignment fails or the next check (at most about 0.6 s
  of warm-up and sync before the first estimator frame). Add `"node.dont-fallback": true` (and
  consider `target.object` in the same property object) so "named device or nothing" also holds
  at stream start; a release that rejects the property stays an audio error, never an emission.
- **[MINOR]** `crates/sonar-helper/src/route.rs:318-326` — the first occurrence of
  `Active Port:`, `device.bus`, `device.form_factor`, `device.profile.name` and
  `device.class` wins. A property value containing a newline (device descriptions come partly from
  hardware strings) could inject an earlier line such as `device.bus = "pci"` or an
  `Active Port:` line before the real one. The `Name:` and profile word checks still catch the
  usual USB, Bluetooth and HDMI node names, so this is defence in depth: treat a key seen twice in
  one block as ambiguous (`Unknown`) instead of keeping the first value, and add a route test.
- **[MINOR]** `crates/sonar-helper/src/flow.rs:138,157` — the calibration checks the route once,
  then records the emission-free run (warm-up plus up to 16 frames) before starting the ping run
  without a second check; the calibration ping run itself has no in-run route check (it relies on
  the calibrator rejecting an unstable direct path). Re-check the route just before the ping run
  so the window between check and emission is the same as in `run_once`.
- **[SUGGESTION]** `tests/invariants/src/sonar_crate_contract.rs:172` — the test name
  `test_son17_no_dependent_yet` no longer matches the amended rule; a rename (with the matrix row)
  would avoid confusion in PR 3, which amends it again.
- **[SUGGESTION]** `crates/sonar-helper/src/cli.rs:148` / `packaging/soos-sonar-helper.service` —
  `--monitor` calibrates at every start, and the unit starts at login, when the owner is usually at
  the desk (ADR item (i) says "the owner must be away"). Until PR 3/PR 4 settle baseline keeping,
  the docs could tell the owner to start the unit by hand after leaving the desk.

## 5. Final Verdict

No CRITICAL or MAJOR finding after the search above; the MINOR items are robustness hardening
that do not open an unverified emission path in the normal flow.

**VERDICT: APPROVED**
