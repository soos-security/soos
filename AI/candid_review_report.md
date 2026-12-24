# Candid Review Report

- **Date**: 2026-12-24
- **Target Branch**: `feat/setup-single-screen`
- **Base (merge-base)**: `ee8c17b3`
- **Reviewed-Diff-Fingerprint**: `7ec0a4a9c01030cb20d4ef55650e67773b9d5270c45ff86750e57e8f7bff01a1`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_setup_single_screen.md`, `AI/walkthroughs/477_setup_single_screen.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/SETUP_TUI_CRATE.md`, `README.md`, `scripts/install.sh`, `scripts/pam_activate.sh`, `scripts/setup.sh`, `scripts/setup_logo.awk`, `scripts/wait_daemon_ready.sh`, `setup.sh`, `tests/docker/pam_rollback_test.sh`, `tests/invariants/src/lib.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/setup_screen_contract.rs`

## 1. Executive Summary

Re-review after a rebase. The five commits of GitHub #901 (`6e91a36b` to `4e6d9875`) were rebased onto `origin/main`
`ee8c17b3`; the only conflicts were the two per-PR report singletons. The two `main` commits in between (#914, #916) touch
no file of this change set except `tests/invariants/src/lib.rs` (a disjoint hunk). The fingerprint changed because the
review diff includes context lines; the added and removed lines are the same as in the tree approved before.

This review was done from the raw patch, with fresh eyes, before reading the previous report. The whole of `setup.sh`
(the new screen, 1,186 lines), the hunks of `scripts/setup.sh`, `scripts/pam_activate.sh`,
`scripts/wait_daemon_ready.sh`, `scripts/install.sh`, `scripts/setup_logo.awk`, the Docker and invariant test changes and
the ADR text were read, with the surrounding code of each hunk (escalation, signal traps, `phase_pam`, the template lookup
of `crates/daemon/src/dispatcher.rs`, the companion pairing and Tailscale sign-in gating, the status JSON fields of
`crates/admin-cli/src/status.rs`).

No CRITICAL or MAJOR defect was found. Two MINOR findings and two suggestions are listed in section 4; none affects the
fail-safe behaviour of the PAM stack.

## 2. Test Changes (mechanical listing)

Test files touched by the patch:

- `tests/docker/pam_rollback_test.sh`: additions only (+18). New scenario D8 runs `scripts/pam_activate.sh` with the real
  `pam-auth-update`, checks password login, uninstalls, and checks the baseline state again. No existing line changed.
- `tests/invariants/src/lib.rs`: one added line, `"scripts/pam_activate.sh"` in the list of strings the Docker rollback
  harness must contain. A stricter contract, nothing removed.
- `tests/invariants/src/setup_contract.rs` (+37 −1): the **one removed line** is a doc comment of the stub
  `STUB_PAM_AUTH_UPDATE`:
  `/// pam_unix argument (badunix), or writes nothing like on a locally modified stack (refuse);`
  It is replaced by two comment lines that also describe the two new stub modes (`real`, `badunix_usefirst`). It is not an
  assertion, `#[test]`, or test logic: the stub body only gains two lines, and every existing `PAU_MODE` branch is
  unchanged. `test_spa10_debian_enable_rollback_and_refusal` keeps all its earlier assertions and gains six table cases
  (three accepted `try_first_pass` shapes, three refused: a lost `nullok`, an added `use_first_pass`, a doubled
  `try_first_pass`) plus one `use_first_pass` refusal. **Legitimate change, no weakening.** The relaxation it covers is the
  amendment of ADR 2026-12-18 recorded in `AI/DECISIONS.md` and matrix row SPA10, which is extended, not reduced.
- `tests/invariants/src/setup_screen_contract.rs`: new file (SSC1–SSC34), child module of `setup_contract`.

Mechanical greps over `target/candid_diff.patch`: no removed line containing `assert`, `#[test]`, `proptest!` or
`#[should_panic]`; no added `#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance or epsilon; no `mod tests` change. The
only other removed lines are in docs (one ADR paragraph amended, matrix row SPA10 extended, README and packaging text) and
in production scripts (reviewed below).

## 3. Deep Reasoning Audit

### Logic & Architecture

- `setup.sh` is a front end only: every change goes through `scripts/setup.sh --yes --progress` or
  `scripts/setup_exposure.sh`; no PAM path, PAM tool, `eval`, `sudo -S` or download in it. PASS.
- Debian post-check relaxation (`scripts/pam_activate.sh:532`): tried `found nullok` → `found nullok try_first_pass`
  (accepted), empty args → `found try_first_pass` (accepted, `${UNIX_BEFORE% }` strips the trailing space of
  `printf 'found %s'`), `nullok` → `try_first_pass` (refused), an added `use_first_pass` (refused), a doubled
  `try_first_pass` (refused, only the first is removed), and the same shape on Arch or Fedora (refused, family-gated).
  `try_first_pass` still prompts when no earlier module set a password, and `pam_soos.so` never sets one. PASS.
- `phase_pam` without a face template under `--progress` (`scripts/setup.sh:5298`): verified in
  `crates/daemon/src/dispatcher.rs` (step 8d) that a missing template answers `Unavailable` before any camera wake, so
  the module falls back to the password at once. Owner decision recorded in ADR 2026-12-23 item (4). PASS, see MINOR 1
  on the coupling of this rule to a progress flag.
- `wait_daemon_ready.sh --optional-camera`: the status JSON has exactly three health booleans (`socket_ready`,
  `camera_ready`, `models_verified`); the new rule needs the first and last true and only the camera false, on an exit 1
  attempt. The end-of-wait branch reads the last attempt (`rc`, `report` of the final loop iteration), never an older
  answer. Tried: models not verified (not ready), socket not ready (not ready), a `video*` node present (waits the full
  timeout, then ready with a warning). PASS, see MINOR 2 for `install.sh`.
- Package step: one `apt-get update` / `dnf makecache --refresh` and one retry on debian/fedora, bounded apt lock wait,
  never on Arch; `trap 'exit 130' INT` prevents a retry after Ctrl-C and is cleared on success. In the user half no
  earlier INT trap exists there, so `trap - INT` loses nothing. PASS.
- Rebase: `AI/walkthroughs/477_setup_single_screen.md` keeps a unique number next to `main`'s 478. PASS.

### PAM Concurrency & Deadlines

No change to `crates/pam`, the IPC, or `timeout_ms`. The added PAM-stack path (no template) returns before the camera, so
it adds no latency to `login`, `sudo` or a locker. PASS.

### Panic Safety & Fail-Closed

No Rust production code changes. For the shell fail-safe paths:

- `pam_activate.sh`: `trap 'exit 3' HUP INT QUIT TERM` until the restoring traps; `fail` and the Debian unchanged-stack
  path now ignore further signals (`trap ''`) so a second Ctrl-C cannot stop the restore. PASS.
- `scripts/setup.sh:5316`: signals are deferred while the helper runs (`PAM_EDITING`), the helper is `exec`ed in the
  command substitution, and only exits 0–3, or a signal exit with no output (before the first change), count as a proven
  state; anything else sets `PAM_RESTORE_OK=false` and ignores later signals. Tried: helper killed with SIGKILL after an
  edit (137 → not restored, alarm raised), Ctrl-C before the first change (exit 3, no alarm), Ctrl-C after the edit
  (helper restores, exit 1, run continues with the deferred signal handled). Conservative in every case. PASS.
- `setup.sh`: a failed restore marker leads to `login_at_risk` (no retry, never ready, sudo ticket kept for the repair).
  PASS.

### Test Integrity & Anti-Weakening

See section 2: the one removed line is a comment; every existing assertion stays; new cases include refusals that a
plausible wrong implementation (strip every `try_first_pass`, or accept `use_first_pass`) would fail. D8 exercises the real
tool in CI. PASS.

### Memory, Bounds & Secrets

- Log: `rm -f` then a `noclobber` create under `umask 077` (0600; a link at the path is removed, never followed).
- `sudo -v -p` reads the password itself; `get_password` never sees it. The prompt string holds no `%` escape.
- The Tailscale login link and pairing code: the engine runs with `--yes` and its stdout in the log, so
  `TS_SIGN_IN=yes` (needs `-t 1`) and `show_phone_pairing` (needs `INTERACTIVE`, false under `--yes`) never print them to
  the log; the screen sends them straight to the terminal.
- Log text shown on the screen passes `plain_text` (printable ASCII only, backslashes replaced), so a log line cannot
  inject terminal sequences; the painter's buffer is capped at `MAX_REST`.
- No personal path, user name or credential in the patch. PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml` or `.github/` change. `setup_logo.awk` is plain awk, no new tool. The full Arch upgrade
(`pacman -Syu`) runs only after an explicit choice. The kept `sudo` ticket during the build is the accepted risk of ADR
2026-12-23 item (6); see SUGGESTION 1. `bash -n` passes on every changed shell file; `shellcheck` is not installed on this
machine (not run locally, it runs in CI). `setup_logo.awk` produces `16 * rows + 3 * (rows + 2)` lines for `rows=1`. PASS.

### English-Only Policy

All code, comments, user-facing strings, docs, matrix rows, ADR text and walkthrough are English. PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `scripts/setup.sh:5298` — the internal `--progress` flag carries three meanings: cargo's progress counter,
   `sudo -n`/`doas -n` escalation, and the relaxed `pam` precondition (no face template needed). A display option that
   silently changes a PAM precondition is easy to misuse later. Fail-safe as it stands (no template → `Unavailable` →
   password), documented in `--help` and ADR 2026-12-23 item (4). Suggested follow-up: a separate internal flag for the
   precondition. No change required for this PR.
2. **[MINOR]** `scripts/install.sh:1518` — `--optional-camera /dev` is passed unconditionally, so a standalone
   `scripts/install.sh` now ends with exit 0 and a warning where a daemon whose camera fails to start used to give exit 70.
   The ADR describes the rule through `wait_daemon_ready.sh` but does not name the `install.sh` exit-code change. Fail-safe
   (no camera → face never succeeds → password). Suggested: one sentence in `Docs/PACKAGING_AND_PROVISIONING.md` or the ADR.
3. **[SUGGESTION]** `setup.sh:819` — the ADR justifies the kept `sudo` ticket during the build by the code being linked into
   the root daemon anyway; build scripts and proc-macros of build dependencies are not all linked there. The real
   mitigation is the pinned `Cargo.lock` plus `cargo deny`. Wording only.
4. **[SUGGESTION]** carried over from the previous review and still true: `VTE_VERSION` inherited by a non-VTE terminal
   only affects the logo's look (`setup.sh:179`); repeated signals during the early `exit 3` of `pam_activate.sh` can leave
   an empty `.pam-activate.*` directory.

Not verified locally: the invariant suite (`cargo test -p soos-invariants setup`) and the Docker PAM matrix (D8) were not
run in this re-review; they ran green in CI on the pre-rebase tree and CI runs them again on this one.

## 5. Final Verdict

**VERDICT: APPROVED**
