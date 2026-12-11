# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `fix/install-setup-p1-batch` (GitHub #597 RCFG-02, #557 INST-02, #606 RPSHC-01)
- **Base (merge-base)**: `5a986f64`
- **Reviewed-Diff-Fingerprint**: `5f071492c346eee2e3134cb0d481346f343be0d413411a11380294a9e2f9ab3b`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_install_lifecycle.md`, `AI/walkthroughs/324_setup_pin_allowed_hosts.md`,
  `AI/walkthroughs/325_uninstall_remove_companion.md`,
  `AI/walkthroughs/326_install_restart_push_sender.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`,
  `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/REMOTE_COMPANION.md`, `README.md`,
  `crates/remote/src/config.rs`, `crates/remote/tests/config_tests.rs`,
  `crates/remote/tests/setup_render_tests.rs`, `scripts/install.sh`, `scripts/install_remote.sh`,
  `scripts/setup.sh`, `scripts/uninstall.sh`, `tests/fixtures/setup/remote_carried_push.toml`,
  `tests/invariants/src/install_lifecycle_contract.rs`, `tests/invariants/src/lib.rs`,
  `tests/invariants/src/push_sender_system_contract.rs`,
  `tests/invariants/src/setup_deps_contract.rs`,
  `tests/invariants/src/uninstall_companion_contract.rs`

## 1. Executive Summary

Three P1 fixes, each matching the bold owner recommendation of 2026-12-10:

- **#597** (Q1/Q2 b, Q3 a): `parse_config_with_android` defaults an *absent* `allowed_hosts` to
  `[rp_id]` once `rp_id` is validated; an explicit list (empty included) is kept as written.
  `setup.sh` now carries `vapid_subject` and `poll_interval_ms` through a strict grammar
  (`carry_subject_ok`, bare integer 250..=10000), rendered after the existing carried keys.
- **#557** (Q1 b, Q2 a, Q3 a, Q4 a, Q5 a): `uninstall.sh --remove-companion` runs
  `scripts/install_remote.sh --uninstall [--purge]` as each companion owner through
  `runuser -u <user> -- env -i ...`, live system only; `--purge` only with `--purge-data`;
  Tailscale commands are printed, never run; a companion left behind still exits 2.
- **#606** (Q1 a, Q2 a, Q3 a): a live `install.sh` run try-restarts every enabled
  `soos-push-sender@<digits>` instance, bounded by `timeout`, non-fatal, after the step 8
  daemon-reload and before the step 9 readiness wait.

No CRITICAL or MAJOR finding. Two MINOR robustness notes and one SUGGESTION. No cargo build or
test was run by this reviewer (instructed); behavioural claims rest on reading the code and the
contract tests.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Test files touched: `crates/remote/tests/config_tests.rs` (add only, RMC89),
`crates/remote/tests/setup_render_tests.rs` (add only, SRD10),
`tests/fixtures/setup/remote_carried_push.toml` (new), `tests/invariants/src/lib.rs` (module
registration), `tests/invariants/src/uninstall_companion_contract.rs` (new, UCR1-UCR6), and three
modified existing contracts:

1. `push_sender_system_contract.rs` PSS11: the two removed `assert!` ("install.sh never runs
   systemctl on the push sender", "never names an instance") are replaced by a narrower rule:
   any executed line naming both is a `timeout`-bounded `systemctl try-restart
   "soos-push-sender@${instance}.service"`, no enable/start/stop/disable/restart verb, and only
   the digit-filtered `${instance}` is substituted. **Authorized** by owner decision #606 Q1 a
   (rewrite of PSS11 and of the ILC10 assertion). The exemption for `info/warn/error/success`
   lines only covers printed hints. Not a weakening beyond what was authorized.
2. `install_lifecycle_contract.rs` ILC10: `!install.contains(SENDER_RESTART)` flipped to
   `install.contains(SENDER_RESTART)`. **Authorized** by the same decision (#606 Q1 a), and
   strengthened by the new behavioural test (ordering, guard needles, stubbed `systemctl` with a
   digit filter covering `abc`, `1;x`, empty and foreign names).
3. `install_lifecycle_contract.rs` ILC5 static half: one exemption for `runuser`, limited to the
   `command -v runuser` probe and the exact `runuser -u "${user}" -- env -i ...
   "${COMPANION_UNINSTALLER}" --uninstall` call; `systemctl --user` and `tailscale ` remain
   forbidden. **Authorized** by #557 Q2 a (runuser as the user) and Q3 a (no Tailscale).
4. `setup_deps_contract.rs` SDP9 and SRD6: input-only change; the `vapid_subject` sentinel gets
   a space (` x`) and SDP9's `poll_interval_ms` becomes `50`, so the values fall outside the new
   carry grammar and the existing "dropped and named" assertions still bind unchanged.
   **Justified** by #597 Q3 a (valid values are now carried, so the old inputs would no longer
   exercise the drop path); assertions untouched, and SRD10 adds the carry and edge cases.

No `#[ignore]`, `should_panic`, tolerance or `mod tests` changes were found.

## 3. Deep Reasoning Audit

### Logic & Architecture
- RMC89 semantics: `hosts_absent` is captured before `unwrap_or_default`; `validate_rp_id` still
  runs against the (empty) list, then `rp_id` (already lowercased and `*.ts.net`-checked) is
  pushed. Explicit `[]` stays "any `*.ts.net`" as documented. Tried: uppercase `rp_id`
  (lowercased before push, RMC89 covers it), `rp_id` absent (list stays empty), explicit list not
  containing `rp_id` (still `InvalidRpId`, unchanged). PASS.
- Only consumer of `allowed_hosts` is `check_host` (`server.rs:1611`); server tests build
  `RemoteConfig` directly with `Vec::new()`, so they are unaffected. Parse-based tests that set
  `rp_id` use that name as the Host. PASS (not executed).
- setup carry: `vapid_subject` regexes forbid quote, backslash, space, `?`, `#`, so `printf
  '"%s"'` cannot break out of the TOML string; `poll_interval_ms` rejects leading zero, sign,
  quotes and out-of-range values before arithmetic (no octal surprise). `classify_remote_config`
  accepts the rendered spelling so the next run stays "already done". PASS.
- install.sh 8b: guard requires the sender artifact, `LIVE_INSTALL`, no `--skip-systemd`,
  `UNIT_ENABLED` (daemon-reload ran), `/run/systemd/system` and `systemctl`. Unmatched glob is
  skipped by the `-e || -L` test; non-digit names never reach `systemctl`. PASS, see MINOR 2.

### PAM Concurrency & Deadlines
No change under `crates/pam`. The `runuser` invocation targets the `runuser` PAM service, not a
soos stack, and runs after the PAM rollback step. PASS.

### Panic Safety & Fail-Closed
- `remove_companion_as_user` refuses an invalid name, non-numeric or zero uid (`00` also
  evaluates to 0), a relative home, a missing or symlinked uninstaller, and a missing `runuser`,
  all before running anything; it is called in an `if` so `set -e` does not abort the loop.
- After the user's uninstaller, the markers are re-checked; any remaining marker falls through
  to the existing report and exit 2. With `--destdir`, nothing is run and the warning is printed.
- `install_remote.sh` still refuses root (`EUID` check), so a mis-resolved uid 0 could not
  operate as root even if the guard were bypassed. `--uninstall` argument parsing rejects extra
  or unknown arguments (exit 2).
- Scenario tried: repository checkout writable by another local user. No new boundary: the same
  checkout already provides `uninstall.sh`, which root executes.
- PASS, see MINOR 1.

### Test Integrity & Anti-Weakening
See section 2: every changed existing assertion maps to an explicit owner decision; the input
migration of SDP9/SRD6 keeps the assertions. New tests can fail against plausible wrong
implementations (explicit empty list widened/narrowed, non-digit instance restarted, purge without
`--purge-data`, `runuser` with inherited environment, sender restart before daemon-reload). PASS.

### Memory, Bounds & Secrets
- `purge_stores` refuses a symlinked config directory, deletes only regular files and links at
  depth 1 matching `remote.toml`, `remote.toml.bak-*`, `remote-*.json*`, never follows a link,
  and runs as the user. Store values (VAPID private key, passkeys) are never printed; setup
  never prints the carried values (SRD10 asserts it). `runuser` gets `env -i` with an explicit
  `PATH`, so no root `CARGO_*`, `LD_*` or `XDG_CONFIG_HOME` leaks into the user process. PASS.

### Supply Chain & Automation
No `Cargo.*`, `deny.toml`, `.github/` or hook change. Shell: all expansions quoted;
`${purge_flag:+"${purge_flag}"}` is safe under `set -u`; `timeout --kill-after=5 30` bounds
each sender restart. PASS.

### English-Only Policy
No non-English text in the added lines (checked for accented characters); comments, docs and
walkthroughs are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `scripts/uninstall.sh:968` — success of `--remove-companion` is judged only by
  the file markers. `install_remote.sh --uninstall` swallows a failed `systemctl --user stop`
  (`|| true`), so if the user manager is reachable but the stop fails or times out, the files
  are gone, `uninstall.sh` prints "Removed the remote companion" and may exit 0 while a
  `soos-remote` process keeps serving until that user's manager stops. Consider a
  `systemctl --user is-active` check in the user's uninstaller (as the user) and reporting it.
- **[MINOR]** `scripts/install.sh:168` — the enabled instances are enumerated under
  `${SYSCONFDIR}/systemd/system/sockets.target.wants`, while `systemctl enable` always writes to
  `/etc/systemd/system`. A live install with a non-default `--sysconfdir` finds no instance and
  silently skips the restart (no failure, stale sender binary). Same pattern as `setup.sh:2972`;
  either use `/etc` on a live install, as the packages do, or print the manual restart hint when
  `SYSCONFDIR` is not `/etc`.
- **[SUGGESTION]** `scripts/uninstall.sh:920` — the `runuser` call has no overall bound; the
  user's `systemctl --user stop` is bounded only by the units' stop timeout. A `timeout` around
  it, as install.sh does for the sender, would keep the uninstaller bounded.

## 5. Final Verdict

**VERDICT: APPROVED**
