# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/setup-tailscale-exposure`
- **Base (merge-base)**: `3c7c1b1c`
- **Reviewed-Diff-Fingerprint**: `0b6d71a65ad5823be88c44b82a508dfa4c088aaeaee56930fda3abd467e02a6a`
- **Audited Files**:
  - `AI/DECISIONS.md`
  - `AI/VERIFICATION_MATRIX.md`
  - `AI/architect_spec_one_command_setup.md`
  - `AI/research_funnel.md`
  - `AI/walkthroughs/432_setup_tailscale_exposure.md`
  - `Docs/PACKAGING_AND_PROVISIONING.md`
  - `Docs/REMOTE_COMPANION.md`
  - `README.md`
  - `crates/setup-tui/src/command.rs`
  - `crates/setup-tui/src/progress.rs`
  - `crates/setup-tui/tests/it/command_tests.rs`
  - `scripts/setup.sh`
  - `scripts/setup_exposure.sh`
  - `tests/invariants/src/lib.rs`
  - `tests/invariants/src/setup_deps_contract.rs`
  - `tests/invariants/src/setup_exposure_contract.rs`
  - `tests/invariants/src/setup_user_phase_contract.rs`

## 1. Executive Summary

This is the second review of the branch. It covers the full diff against `origin/main`, with
emphasis on the fixes in `bdcd621d` (tests) and `8e69362d` (code). The first review's MAJOR finding
is resolved:

- On Fedora, the verified key is installed at `<sysconfdir>/pki/rpm-gpg/RPM-GPG-KEY-tailscale`.
- `rpm --import` reads that root-owned copy.
- The install runs `dnf install -y --setopt=tailscale-stable.gpgkey=file://<copy> tailscale`.
- The repository file stays verbatim, as OD-Q1 requires.
- dnf therefore never fetches a key from the URL during the install that setup performs.

Every earlier MINOR finding is addressed:

- The probe and sign-in waits are bounded by elapsed time read from `/proc/uptime`, with the
  round count kept as a backstop.
- A failed `tailscale up` ends the sign-in poll at once, and only its exit code reaches a
  private temporary file.
- An N answer to the Funnel question writes `allow_funnel=false` and also turns off
  `camera_view_funnel`.
- An empty identity answer skips every Tailscale step.
- The ADR exit codes are corrected.
- The key fingerprint is recorded from three sources.
- Exit 8 maps to `FunnelUnverified` in `soos-setup`.
- The copy of the key file is capped at 64 KiB before gpg reads it.

One MINOR finding remains: an N answer is not persisted when the managed `remote.toml` is
already up to date (§4).

Test results:

| Command | Result |
| --- | --- |
| `cargo test --locked -p soos-invariants --all-features --lib setup` | 227 passed |
| `cargo test --locked -p soos-invariants --all-features --lib stx` | 25 passed |
| `cargo test --locked -p soos-setup-tui --all-features` | 60 passed |

## 2. Test Changes (mechanical listing from step 3, with justification per change)

All changes from the first review still apply: M6, M7, M15, M16 and M18 are narrow, M3 changes
only a message, and no escape hatch or inline test module was added. The fix commits change three
more assertions or set-ups:

- **STX-B14**
  - Old assertion: `uid=0 dnf install -y tailscale` is present.
  - New assertion: the `--setopt=tailscale-stable.gpgkey=file://…` form is present, **and** the
    bare form is absent.
  - Verdict: stronger, and it pins the MAJOR fix.
- **STX-B17**
  - Change: the prelude only declares `FEATURE_VALUE` and `FEATURE_NOTE`, which the new N branch
    writes.
  - Verdict: no assertion changed. A new check pins `allow_funnel=false` and
    `camera_view_funnel=false` after an N answer.
- **STX decision table**
  - Change: `COMPANION_DECLINED=false` is added to the base prelude, plus three new rows for the
    declined companion.
  - New check: `resolve_companion` sets `COMPANION_DECLINED=true` exactly twice.
  - Verdict: additive.
- **`soos-setup-tui`**
  - Change: a new `command_tests` case for exit 8.
  - Verdict: additive.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Sign-in.** The subshell writes `up`'s exit code, and only the code, to a private `mktemp -d`
  file.
  - A non-zero code stops the poll and prints `[FAIL]`.
  - Exit 0 clears the file and the poll continues until `Running` or the bound.
  - The temporary directory is removed after `wait`. PASS.
- **Probe.** Each round checks elapsed time before it starts.
  - The stuck rule accepts either the round count or at least two `tls_eof` results spanning
    `STUCK_SPAN_S`.
  - `eof_since` is reset on every new run of `tls_eof` results. PASS.
  - Worst case: the window, plus one round of about 50 s of DNS or 10 s of curl.
- **Declined companion.** `COMPANION_DECLINED` is set only when an identity prompt gets an empty
  answer. A non-interactive run without an identity keeps the install planned in ADR item (3).
  PASS.
- **Funnel N answer.** The finding is under §4.

### PAM Concurrency & Deadlines

N/A: no PAM, daemon or IPC change.

### Panic Safety & Fail-Closed

- The `setup-tui` match is exhaustive, with the new variant in `retry_makes_sense`, `summary`
  and `failure_step`.
- The shell fixes keep every `[SKIP]`/`[FAIL]` path and leave the root exit code unchanged.

PASS.

### Test Integrity & Anti-Weakening

See §2. Nothing is weakened, and the new checks would fail against the pre-fix code. PASS.

### Memory, Bounds & Secrets

- The key copy is read with `head -c 65537` and refused above 65536 bytes before gpg reads it.
- The sign-in link still goes only to the terminal. The rc file holds a number.
- Every wait is bounded by elapsed time.

PASS.

### Supply Chain & Automation

- **Fedora**: the pinned copy is both imported into rpmdb and given to dnf as the only `gpgkey`
  for this install. The repository's metadata key and its package key both come from the
  verified file. PASS.
- **Later updates**: `dnf upgrade` uses the URL from the verbatim repository file, as in
  Tailscale's own instructions. This is outside setup's install, and the owner chose it in OD-Q1.
- **Debian and Arch**: unchanged, PASS.

### English-Only Policy

PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** The Funnel N answer is not persisted when the managed `remote.toml` is already up
  to date.
  - **Where**: `scripts/setup.sh:2954-2966`, which sets the new values, and
    `run_companion_phase`, which writes the file.
  - **Cause**: `ask_exposure_questions` changes `FEATURE_VALUE[allow_funnel]` after
    `CONFIG_ACTION` has been computed. When the managed file was already identical, for example
    after an earlier `--no-tailscale` run with `allow_funnel = true`, the action stays
    `"already done"` and the file is not rewritten.
  - **Effect**: the new message "allow_funnel = false is saved" is then false, and a later
    `--yes` run turns Funnel on.
  - **Fix**: in the N branch, switch `CONFIG_ACTION` from `"already done"` to `rewrite` and clear
    `UNITS_CURRENT`, then add a decision-table row. Without the fix, the narrow case should be
    worded honestly.
  - **Why it does not block**: the scenario needs a pre-existing managed file with Funnel allowed
    but not exposed. `soos-remote` still enforces whatever the file says.

## 5. Final Verdict

**VERDICT: APPROVED**
